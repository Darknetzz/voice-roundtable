//! Voices. `Voice` is the seam: each seat at the table gets its own boxed voice, so one can
//! move to ElevenLabs and the other to OpenAI by adding an engine here and naming it in the config.

#[cfg(feature = "voice")]
mod kokoro;

use crate::config::{Config, Seat};
use crate::turns::Who;
use anyhow::{Result, bail};

pub struct Audio {
    pub samples: Vec<f32>,
    pub rate: u32,
}

pub trait Voice: Send {
    /// Turn one sentence into mono audio.
    fn say(&mut self, sentence: &str) -> Result<Audio>;
}

/// The loaded voice models. Voices built from the same `Engines` share them.
#[derive(Default)]
pub struct Engines {
    #[cfg(feature = "voice")]
    kokoro: Option<std::sync::Arc<kokoro::Kokoro>>,
}

impl Engines {
    #[cfg(not(feature = "voice"))]
    pub fn voice(&mut self, _: &Config, _: &Seat) -> Result<Box<dyn Voice>> {
        bail!("this build has no voices")
    }

    /// Builds one voice, loading its model if this is the first to need it.
    #[cfg(feature = "voice")]
    pub fn voice(&mut self, config: &Config, seat: &Seat) -> Result<Box<dyn Voice>> {
        match seat.engine.as_str() {
            "kokoro" => {
                let model = match &self.kokoro {
                    Some(model) => model.clone(),
                    None => self.kokoro.insert(std::sync::Arc::new(kokoro::Kokoro::load(config)?)).clone(),
                };
                Ok(Box::new(kokoro::KokoroVoice::new(model, config, seat)?))
            }
            other => bail!("unknown voice engine \"{other}\" (available: kokoro)"),
        }
    }

    /// Builds the voice of each model taking part.
    pub fn voices(&mut self, config: &Config) -> Result<Vec<(Who, Box<dyn Voice>)>> {
        let taking_part = config.seats.iter().filter(|seat| seat.enabled);
        taking_part.map(|seat| Ok((seat.who(), self.voice(config, seat)?))).collect()
    }
}

/// Builds the voice of each model taking part.
pub fn voices(config: &Config) -> Result<Vec<(Who, Box<dyn Voice>)>> {
    Engines::default().voices(config)
}

/// Split a reply into sentences so speech can start before the whole reply is synthesised.
pub fn sentences(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        current.push(c);
        let ends = matches!(c, '.' | '!' | '?') && chars.peek().is_none_or(|n| n.is_whitespace());
        // Very short pieces ("Yes.") sound clipped on their own; let them join the next one.
        if ends && current.trim().chars().count() >= 12 {
            out.push(current.trim().to_string());
            current.clear();
        }
    }
    if !current.trim().is_empty() {
        out.push(current.trim().to_string());
    }
    out
}

/// Voices of the app's own, mixed from two of Kokoro's: the name, then each voice with its share.
/// Offered beside Kokoro's when both are in the voices folder and no file has the name.
pub const BLENDS: &[(&str, &[(&str, f32)])] = &[
    ("af_wren", &[("af_heart", 0.5), ("af_bella", 0.5)]),
    ("af_poppy", &[("af_bella", 0.6), ("af_sky", 0.4)]),
    ("af_meadow", &[("af_heart", 0.6), ("af_nicole", 0.4)]),
    ("af_autumn", &[("af_kore", 0.5), ("af_aoede", 0.5)]),
    ("af_harper", &[("af_sarah", 0.6), ("af_nova", 0.4)]),
    ("af_sage", &[("af_aoede", 0.6), ("af_nicole", 0.4)]),
    ("af_tessa", &[("af_nova", 0.5), ("af_kore", 0.5)]),
    ("af_quinn", &[("af_heart", 0.5), ("af_sarah", 0.5)]),
    ("af_marlo", &[("af_bella", 0.5), ("af_kore", 0.5)]),
    ("af_lark", &[("af_sky", 0.5), ("af_heart", 0.5)]),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_sentences_but_keeps_short_ones_attached() {
        assert_eq!(
            sentences("Yes. I think that works well. Version 2.5 is out! What about you?"),
            ["Yes. I think that works well.", "Version 2.5 is out!", "What about you?"]
        );
        assert_eq!(sentences("  no punctuation  "), ["no punctuation"]);
        assert!(sentences("").is_empty());
    }
}
