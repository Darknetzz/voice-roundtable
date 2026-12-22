//! Notifications to a phone that is not connected, by UnifiedPush: an app on the phone such as ntfy
//! gives an address that whatever is posted to it reaches the phone by. The server it goes through reads
//! none of it: it is encrypted for the phone, as Web Push is (RFC 8291).

use crate::news::News;
use anyhow::{Context, Result, ensure};
use aws_lc_rs::aead::{AES_128_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use aws_lc_rs::agreement::{ECDH_P256, PrivateKey, UnparsedPublicKey, agree};
use aws_lc_rs::hkdf::{HKDF_SHA256, KeyType, Salt};
use base64::Engine as _;
use base64::prelude::BASE64_URL_SAFE_NO_PAD as BASE64;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::time::Duration;

/// How long the server has to take one.
const WITHIN: Duration = Duration::from_secs(15);
/// How long it keeps one for a phone that is off, in seconds: a day.
const KEPT: &str = "86400";
/// The size a longer message would be cut in: these are all in one piece.
const RECORD: u32 = 4096;
const MAX_URL: usize = 1000;
const MAX_TITLE: usize = 200;

/// Where a phone is reached, and what it is encrypted with. Whoever has the address can post to it, so
/// it is shown nowhere.
#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct Push {
    url: String,
    /// The phone's public key: a point on P-256, uncompressed.
    key: String,
    /// A secret it shares with who may write to it.
    auth: String,
}

/// What came of sending one.
#[derive(Debug, PartialEq)]
pub enum Sent {
    Taken,
    /// The address is no more.
    Gone,
}

impl Push {
    /// Whether it can be used at all. A phone wrote it, so it may hold anything.
    pub fn check(&self) -> Result<()> {
        ensure!(self.url.starts_with("https://"), "the push server must be reached over https");
        ensure!(self.url.len() <= MAX_URL && self.url.chars().all(|c| c.is_ascii_graphic()), "that is no push address");
        self.keys().map(drop)
    }

    fn keys(&self) -> Result<(Vec<u8>, Vec<u8>)> {
        let read = |text: &str| BASE64.decode(text).ok();
        let key = read(&self.key).filter(|key| key.len() == 65 && key[0] == 4);
        let auth = read(&self.auth).filter(|auth| auth.len() == 16);
        key.zip(auth).context("those are no push keys")
    }

    /// Post what is new. An error names no address.
    pub fn send(&self, news: &News) -> Result<Sent> {
        self.check()?;
        let title: String = news.title.chars().take(MAX_TITLE).collect();
        let text = json!({ "id": news.id, "title": title, "told": news.what.told() }).to_string();
        // Redirects are not followed: the address is the one the phone gave, or none.
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(WITHIN))
            .http_status_as_error(false)
            .https_only(true)
            .max_redirects(0)
            .build()
            .into();
        let answer = agent
            .post(&self.url)
            .header("content-encoding", "aes128gcm")
            .header("content-type", "application/octet-stream")
            .header("ttl", KEPT)
            .header("urgency", "high")
            .send(&self.sealed(text.as_bytes())?[..])
            .map_err(crate::api::plain)?;
        came(answer.status().as_u16())
    }

    fn sealed(&self, text: &[u8]) -> Result<Vec<u8>> {
        let mut salt = [0; 16];
        getrandom::fill(&mut salt).map_err(|e| anyhow::anyhow!("no random numbers: {e}"))?;
        self.sealed_with(text, &PrivateKey::generate(&ECDH_P256)?, salt)
    }

    /// `own` and `salt` are for this one message alone.
    fn sealed_with(&self, text: &[u8], own: &PrivateKey, salt: [u8; 16]) -> Result<Vec<u8>> {
        let (theirs, auth) = self.keys()?;
        let public = own.compute_public_key()?;
        let public = public.as_ref();
        let bad = || anyhow::anyhow!("those are no push keys");
        let shared = agree(own, UnparsedPublicKey::new(&ECDH_P256, &theirs), bad(), |secret| {
            derived(&auth, secret, &[b"WebPush: info\0", &theirs, public], 32)
        })?;
        let key = derived(&salt, &shared, &[b"Content-Encoding: aes128gcm\0"], 16)?;
        let nonce = derived(&salt, &shared, &[b"Content-Encoding: nonce\0"], 12)?;
        // The mark of the last piece, with nothing after it.
        let mut sealed = [text, &[2]].concat();
        LessSafeKey::new(UnboundKey::new(&AES_128_GCM, &key)?).seal_in_place_append_tag(
            Nonce::try_assume_unique_for_key(&nonce)?,
            Aad::empty(),
            &mut sealed,
        )?;
        Ok([&salt[..], &RECORD.to_be_bytes(), &[public.len() as u8], public, &sealed].concat())
    }
}

fn came(status: u16) -> Result<Sent> {
    match status {
        200..300 => Ok(Sent::Taken),
        404 | 410 => Ok(Sent::Gone),
        _ => anyhow::bail!("the push server answered with {status}"),
    }
}

/// So many bytes made of a secret, by HKDF.
fn derived(salt: &[u8], secret: &[u8], info: &[&[u8]], length: usize) -> Result<Vec<u8>> {
    struct Length(usize);
    impl KeyType for Length {
        fn len(&self) -> usize {
            self.0
        }
    }
    let mut out = vec![0; length];
    Salt::new(HKDF_SHA256, salt).extract(secret).expand(info, Length(length))?.fill(&mut out)?;
    Ok(out)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// The phone of the example in RFC 8291, section 5.
    pub fn example() -> Push {
        Push {
            url: "https://push.example.net/push/JzLQ3raZJfFBR0aqvOMsLrt54w4rJUsV".into(),
            key: "BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4".into(),
            auth: "BTBZMqHH6r4Tts7J_aSIgg".into(),
        }
    }

    #[test]
    fn a_message_is_sealed_as_the_standard_has_it() {
        let own = BASE64.decode("yfWPiYE-n46HLnH0KqZOF1fJJU3MYrct3AELtAQ-oRw").unwrap();
        let own = PrivateKey::from_private_key(&ECDH_P256, &own).unwrap();
        let salt = BASE64.decode("DGv6ra1nlYgDCS1FRnbzlw").unwrap().try_into().unwrap();
        let sealed = example().sealed_with(b"When I grow up, I want to be a watermelon", &own, salt).unwrap();
        assert_eq!(
            BASE64.encode(sealed),
            "DGv6ra1nlYgDCS1FRnbzlwAAEABBBP4z9KsN6nGRTbVYI_c7VJSPQTBtkgcy27mlmlMoZIIgDll6e3vCYLocInmYWAmS6TlzAC8w\
             EqKK6PBru3jl7A_yl95bQpu6cVPTpK4Mqgkf1CXztLVBSt2Ks3oZwbuwXPXLWyouBWLVWGNWQexSgSxsj_Qulcy4a-fN"
        );
        assert_ne!(example().sealed(b"a").unwrap(), example().sealed(b"a").unwrap(), "no two are alike");
    }

    #[test]
    fn an_address_that_is_none_is_refused() {
        assert!(example().check().is_ok());
        let with = |change: fn(&mut Push)| {
            let mut push = example();
            change(&mut push);
            push.check().is_err()
        };
        assert!(with(|push| push.url = "http://192.168.1.5/up".into()));
        assert!(with(|push| push.url = "file:///etc/passwd".into()));
        assert!(with(|push| push.url += "\r\nx: y"));
        assert!(with(|push| push.url += &"a".repeat(MAX_URL)));
        assert!(with(|push| push.key.truncate(40)));
        assert!(with(|push| push.auth.clear()));
    }

    #[test]
    fn an_address_that_is_gone_is_told_from_a_server_in_trouble() {
        assert_eq!((came(201).unwrap(), came(410).unwrap(), came(404).unwrap()), (Sent::Taken, Sent::Gone, Sent::Gone));
        assert!(came(302).is_err() && came(429).is_err() && came(500).is_err());
    }
}
