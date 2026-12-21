//! Phones: the server the Android app talks to. One TLS WebSocket for each phone, with a
//! certificate of the app's own that the phone was shown when it was paired.
//!
//! This file knows who may connect and moves messages; what a phone may ask for is the
//! `Host`'s to say (`tauri/src/phone.rs`). `docs/phone.md` describes what goes over the line.
//!
//! It runs on Tokio, unlike the rest of the app: a blocking socket cannot read and write at
//! once under TLS, and Windows makes a short read timeout half a second long.

pub mod client;

use crate::config::{self, replace_file};
use crate::place::Out;
use anyhow::{Context, Result};
use base64::Engine as _;
use base64::prelude::BASE64_URL_SAFE_NO_PAD as BASE64;
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Notify, Semaphore, mpsc, oneshot};
use tokio::time::timeout;
use tokio_rustls::TlsAcceptor;
use tokio_rustls::rustls::pki_types::pem::PemObject;
use tokio_rustls::rustls::pki_types::{CertificateDer, PrivateKeyDer};
use tokio_rustls::rustls::{ServerConfig, crypto, version};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};
use tokio_tungstenite::tungstenite::http::{HeaderMap, StatusCode};
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;

/// Raised when an app and a phone of different versions would not understand each other.
pub const PROTOCOL: u32 = 1;

/// The file with the certificate's key and the phones, beside the settings. Never in a backup.
const FILE: &str = "phones.toml";
/// How long a pairing code may be used.
const CODE_LASTS: Duration = Duration::from_secs(120);
/// Wrong codes before the right one is thrown away.
const TRIES: u32 = 5;
/// How long the user has to let a phone in.
const ALLOW_WITHIN: Duration = Duration::from_secs(60);
/// How long a phone has to get through the handshakes.
const HANDSHAKE: Duration = Duration::from_secs(10);
/// How often a phone is pinged, and how long it may be silent.
const PING: Duration = Duration::from_secs(5);
const SILENT: Duration = Duration::from_secs(15);
/// Connections at once, paired or not.
const CONNECTIONS: usize = 16;
/// Messages waiting to go to a phone before it is taken for gone.
const WAITING: usize = 4096;
/// The largest message from a phone: a PDF (`attach.rs`) and its name.
const LARGEST: usize = 21 * 1024 * 1024;
const MAX_NAME: usize = 40;

/// What the first byte of a binary message says it holds: sound from the phone's microphone and to
/// its speaker, a file and bytes that were asked for, and how much of the sound was played.
const HEARD: u8 = 1;
const SPOKEN: u8 = 2;
const FILE_SENT: u8 = 3;
const BYTES_ASKED: u8 = 4;
const PLAYED: u8 = 5;

/// What the app does for the phones. Called from the server's threads, never with its lock held.
pub trait Host: Send + Sync {
    /// A phone is connected, and is written to through `link`.
    fn came(&self, phone: &Phone, link: Link);
    /// That connection ended. The phone may have a newer one: `session` tells them apart.
    fn gone(&self, phone: u64, session: u64);
    /// A phone asks for something by name.
    fn asked(&self, phone: &Phone, what: &str, args: Value) -> Result<Answer, String>;
    /// Whether carrying this out may take seconds. It is then done beside what is asked next, which
    /// may be the sound of a call.
    fn slow(&self, _what: &str) -> bool {
        false
    }
    /// A phone sent a file for the message being written.
    fn file(&self, phone: &Phone, name: &str, bytes: Vec<u8>) -> Result<(), String>;
    /// Something about a call on this phone. On the thread that reads: it must not wait.
    fn sound(&self, phone: u64, sound: Sound);
    /// What the settings page shows (`Remote::shown`) changed.
    fn changed(&self);
}

/// What a phone sends while in a call.
pub enum Sound<'a> {
    /// Its microphone's 16-bit samples (`Far::heard`).
    Heard(&'a [u8]),
    /// How many samples it has played of a run (`Far::played`).
    Played(u32, u32),
}

fn sound_in(bytes: &[u8]) -> Option<Sound<'_>> {
    match bytes.split_first()? {
        (&HEARD, pcm) => Some(Sound::Heard(pcm)),
        (&PLAYED, rest) => {
            let (run, samples) = rest.split_first_chunk::<4>()?;
            Some(Sound::Played(u32::from_be_bytes(*run), u32::from_be_bytes(samples.try_into().ok()?)))
        }
        _ => None,
    }
}

pub enum Answer {
    Value(Value),
    Bytes(Vec<u8>),
}

/// A paired phone.
#[derive(Clone, Debug, PartialEq)]
pub struct Phone {
    pub id: u64,
    pub name: String,
    /// It may start work handed to a code agent.
    pub tasks: bool,
    /// It may change the app's settings.
    pub settings: bool,
}

/// The way to one connected phone.
#[derive(Clone)]
pub struct Link {
    pub session: u64,
    out: mpsc::Sender<Message>,
    /// Sound goes after everything else, and is left out once it is not to be played any more.
    sound: mpsc::UnboundedSender<Out>,
    stop: Arc<Notify>,
}

impl Link {
    /// Send a message. A phone that has stopped taking them is let go: it would miss this one.
    pub fn send(&self, message: &Value) {
        self.put(Message::text(message.to_string()));
    }

    fn put(&self, message: Message) {
        if self.out.try_send(message).is_err() {
            self.close();
        }
    }

    /// The way of a call's sound to this phone.
    pub fn way(&self) -> crate::place::Way {
        let link = self.clone();
        Box::new(move |out| match out {
            Out::Hush(run) => link.send(&json!({ "hush": run })),
            sound => drop(link.sound.send(sound)),
        })
    }

    pub fn close(&self) {
        self.stop.notify_one();
    }
}

/// `phones.toml`.
#[derive(Serialize, Deserialize, Clone)]
struct Book {
    /// The certificate and its key, as PEM.
    certificate: String,
    key: String,
    #[serde(default, rename = "phone")]
    phones: Vec<Known>,
}

#[derive(Serialize, Deserialize, Clone)]
struct Known {
    id: u64,
    name: String,
    /// The SHA-256 of its token: the token itself is on the phone alone.
    hash: String,
    #[serde(default)]
    tasks: bool,
    #[serde(default)]
    settings: bool,
    /// When it was last connected, in Unix milliseconds.
    #[serde(default)]
    seen: u64,
}

impl Known {
    fn phone(&self) -> Phone {
        Phone { id: self.id, name: self.name.clone(), tasks: self.tasks, settings: self.settings }
    }
}

impl Book {
    fn load(base: &Path) -> Result<Book> {
        let file = base.join(FILE);
        if file.is_file() {
            let text = std::fs::read_to_string(&file).with_context(|| format!("reading {FILE}"))?;
            // Without the parser's own words: they quote the line at fault, which may be the key.
            return toml::from_str(&text).map_err(|_| anyhow::anyhow!("{FILE} cannot be read"));
        }
        let made = rcgen::generate_simple_self_signed(vec!["roundtable".to_string()])?;
        let book = Book { certificate: made.cert.pem(), key: made.signing_key.serialize_pem(), phones: Vec::new() };
        book.save(base)?;
        Ok(book)
    }

    fn save(&self, base: &Path) -> Result<()> {
        replace_file(&base.join(FILE), &toml::to_string(self)?)
    }

    fn der(&self) -> Result<CertificateDer<'static>> {
        CertificateDer::from_pem_slice(self.certificate.as_bytes())
            .map_err(|_| anyhow::anyhow!("no certificate in {FILE}"))
    }

    fn tls(&self) -> Result<TlsAcceptor> {
        let key =
            PrivateKeyDer::from_pem_slice(self.key.as_bytes()).map_err(|_| anyhow::anyhow!("no key in {FILE}"))?;
        let config = ServerConfig::builder_with_provider(Arc::new(crypto::aws_lc_rs::default_provider()))
            .with_protocol_versions(&[&version::TLS13])?
            .with_no_client_auth()
            .with_single_cert(vec![self.der()?], key)?;
        Ok(TlsAcceptor::from(Arc::new(config)))
    }

    /// What the phone knows the certificate by.
    fn fingerprint(&self) -> Result<String> {
        Ok(BASE64.encode(Sha256::digest(self.der()?.as_ref())))
    }

    fn by_token(&self, token: &str) -> Option<&Known> {
        let hash = hashed(token);
        self.phones.iter().find(|phone| phone.hash == hash)
    }
}

fn hashed(token: &str) -> String {
    BASE64.encode(Sha256::digest(token.as_bytes()))
}

/// Random letters nobody can guess, for a token or a code.
fn secret() -> Result<String> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).map_err(|e| anyhow::anyhow!("no random numbers: {e}"))?;
    Ok(BASE64.encode(bytes))
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// A code a phone may be paired with once, until it is too old or guessed at too often.
struct Code {
    text: String,
    link: String,
    since: Instant,
    wrong: u32,
}

impl Code {
    fn good(&self) -> bool {
        self.since.elapsed() < CODE_LASTS && self.wrong < TRIES
    }
}

/// Whether `code` is the one shown. The right one is used up by it.
fn take_code(held: &mut Option<Code>, code: &str) -> bool {
    let Some(shown) = held.as_mut().filter(|shown| shown.good()) else {
        *held = None;
        return false;
    };
    if shown.text != code {
        shown.wrong += 1;
        return false;
    }
    *held = None;
    true
}

/// A phone that had the right code and waits to be let in.
struct Knock {
    name: String,
    from: IpAddr,
    answer: oneshot::Sender<bool>,
}

#[derive(Default)]
struct State {
    book: Option<Book>,
    code: Option<Code>,
    knock: Option<Knock>,
    links: HashMap<u64, Link>,
    sessions: u64,
    /// What it serves, and why it does not.
    serving: Option<config::Phone>,
    problem: Option<String>,
}

struct Shared {
    base: PathBuf,
    host: Arc<dyn Host>,
    state: Mutex<State>,
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Change the phones and write them down.
    fn change<T>(&self, change: impl FnOnce(&mut Book) -> T) -> Result<T> {
        let mut state = self.state();
        let book = state.book.as_mut().context("phones are off")?;
        let mut new = book.clone();
        let out = change(&mut new);
        new.save(&self.base)?;
        *book = new;
        Ok(out)
    }

    fn phone(&self, id: u64) -> Option<Phone> {
        self.state().book.as_ref()?.phones.iter().find(|phone| phone.id == id).map(Known::phone)
    }
}

/// What the settings page shows. No token, hash or key.
#[derive(Serialize)]
pub struct Shown {
    on: bool,
    problem: Option<String>,
    /// The link a phone is paired with, as text and as a picture (SVG), and how long it lasts.
    link: Option<String>,
    picture: Option<String>,
    seconds: u64,
    /// The phone that waits to be let in: its name for itself, and its address.
    waiting: Option<(String, String)>,
    phones: Vec<ShownPhone>,
}

#[derive(Serialize)]
struct ShownPhone {
    id: u64,
    name: String,
    tasks: bool,
    settings: bool,
    seen: u64,
    connected: bool,
}

/// The server, on or off.
pub struct Remote {
    shared: Arc<Shared>,
    runtime: Mutex<Option<tokio::runtime::Runtime>>,
}

impl Remote {
    /// `base` is the settings' folder.
    pub fn new(base: &Path, host: Arc<dyn Host>) -> Remote {
        let shared = Shared { base: base.to_path_buf(), host, state: Mutex::default() };
        Remote { shared: Arc::new(shared), runtime: Mutex::new(None) }
    }

    /// Follow the settings: start, stop or move to another port. With None no port is open. Not to be
    /// called with anything locked that the host needs: connections that end tell it so.
    pub fn serve(&self, config: Option<&config::Phone>) {
        let mut runtime = self.runtime.lock().unwrap_or_else(PoisonError::into_inner);
        {
            let mut state = self.shared.state();
            if state.serving.as_ref() == config && state.problem.is_none() {
                return;
            }
            let was = std::mem::replace(&mut state.serving, config.cloned());
            // Another address is only for the next link that is shown.
            let stays = was.zip(config).is_some_and(|(was, now)| was.port == now.port);
            if stays && state.problem.is_none() {
                state.code = None;
                return;
            }
        }
        if let Some(old) = runtime.take() {
            old.shutdown_timeout(Duration::from_secs(1));
        }
        let started = config.map(|config| self.start(config.port)).transpose();
        {
            let mut state = self.shared.state();
            (state.code, state.knock) = (None, None);
            match started {
                Ok(started) => (*runtime, state.problem) = (started, None),
                Err(e) => state.problem = Some(format!("{e:#}")),
            }
        }
        self.shared.host.changed();
    }

    fn start(&self, port: u16) -> Result<tokio::runtime::Runtime> {
        let book = Book::load(&self.shared.base)?;
        let tls = book.tls()?;
        self.shared.state().book = Some(book);
        let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build()?;
        // The tests stay on this computer: each build of theirs is a new program to the firewall, which would ask.
        let on = if cfg!(test) { Ipv4Addr::LOCALHOST } else { Ipv4Addr::UNSPECIFIED };
        let listener =
            runtime.block_on(TcpListener::bind((on, port))).with_context(|| format!("port {port} cannot be used"))?;
        runtime.spawn(listen(self.shared.clone(), listener, tls));
        Ok(runtime)
    }

    /// Show a new code to pair a phone with.
    pub fn pair(&self) -> Result<()> {
        let mut state = self.shared.state();
        let config = state.serving.clone().context("phones are off")?;
        let fingerprint = state.book.as_ref().context("phones are off")?.fingerprint()?;
        let text = secret()?;
        let link = pair_link(&reach(&config.address), config.port, &fingerprint, &text, &computer());
        state.code = Some(Code { text, link, since: Instant::now(), wrong: 0 });
        Ok(())
    }

    /// Put the code away.
    pub fn unpair(&self) {
        self.shared.state().code = None;
    }

    /// Let the phone that waits in, or not.
    pub fn allow(&self, yes: bool) {
        let knock = self.shared.state().knock.take();
        if let Some(knock) = knock {
            let _ = knock.answer.send(yes);
        }
    }

    /// Forget a phone: its token is worth nothing from here on, and its connection ends.
    pub fn forget(&self, id: u64) -> Result<()> {
        self.shared.change(|book| book.phones.retain(|phone| phone.id != id))?;
        if let Some(link) = self.shared.state().links.remove(&id) {
            link.close();
        }
        self.shared.host.changed();
        Ok(())
    }

    /// Whether a phone may start work handed to a code agent.
    pub fn let_run(&self, id: u64, tasks: bool) -> Result<()> {
        self.let_do(id, |phone| phone.tasks = tasks, json!({ "tasks": tasks }))
    }

    /// Whether a phone may change the app's settings.
    pub fn let_set(&self, id: u64, settings: bool) -> Result<()> {
        self.let_do(id, |phone| phone.settings = settings, json!({ "settings": settings }))
    }

    /// Change what a phone may do, and tell it.
    fn let_do(&self, id: u64, change: impl Fn(&mut Known), told: Value) -> Result<()> {
        self.shared.change(|book| book.phones.iter_mut().filter(|phone| phone.id == id).for_each(&change))?;
        if let Some(link) = self.shared.state().links.get(&id) {
            link.send(&told);
        }
        self.shared.host.changed();
        Ok(())
    }

    pub fn shown(&self) -> Shown {
        let mut state = self.shared.state();
        state.code.take_if(|code| !code.good());
        let code = state.code.as_ref();
        let phones = state.book.iter().flat_map(|book| &book.phones).map(|phone| ShownPhone {
            id: phone.id,
            name: phone.name.clone(),
            tasks: phone.tasks,
            settings: phone.settings,
            seen: phone.seen,
            connected: state.links.contains_key(&phone.id),
        });
        Shown {
            on: state.serving.is_some() && state.problem.is_none(),
            problem: state.problem.clone(),
            link: code.map(|code| code.link.clone()),
            picture: code.and_then(|code| picture(&code.link)),
            seconds: code.map_or(0, |code| CODE_LASTS.saturating_sub(code.since.elapsed()).as_secs()),
            waiting: state.knock.as_ref().map(|knock| (knock.name.clone(), knock.from.to_string())),
            phones: phones.collect(),
        }
    }
}

/// What this computer is called.
fn computer() -> String {
    std::env::var("COMPUTERNAME").unwrap_or_default()
}

/// The link as a QR code: dark on light, with its margin, whatever the theme.
fn picture(link: &str) -> Option<String> {
    let code = qrcode::QrCode::with_error_correction_level(link, qrcode::EcLevel::L).ok()?;
    Some(code.render::<qrcode::render::svg::Color>().min_dimensions(240, 240).build())
}

/// Where a phone may find this computer: the address of one's own first, then those of its
/// networks.
fn reach(own: &str) -> Vec<String> {
    let mut found: Vec<Ipv4Addr> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|each| match each.ip() {
            IpAddr::V4(ip) if near(IpAddr::V4(ip)) && !ip.is_loopback() && !ip.is_link_local() => Some(ip),
            _ => None,
        })
        .collect();
    // Home networks are mostly 192.168; 172.16 is mostly WSL and the like.
    found.sort_by_key(|ip| (ip.octets()[0] == 172, ip.octets()[0] != 192));
    let plain = |own: &&str| !own.is_empty() && own.chars().all(|c| c.is_ascii_alphanumeric() || ".-".contains(c));
    let own = Some(own).filter(plain).map(str::to_string);
    let mut all: Vec<String> = own.into_iter().chain(found.iter().map(Ipv4Addr::to_string)).collect();
    all.dedup();
    all.truncate(6);
    all
}

fn pair_link(at: &[String], port: u16, fingerprint: &str, code: &str, computer: &str) -> String {
    let name: String = computer.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').collect();
    format!("roundtable://pair?v={PROTOCOL}&at={}&port={port}&key={fingerprint}&code={code}&pc={name}", at.join(","))
}

/// An address of a home network, a VPN or this computer: nobody else gets an answer.
fn near(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(ip) => {
            let [a, b, ..] = ip.octets();
            // 100.64.0.0/10 is what Tailscale and the like hand out.
            ip.is_private() || ip.is_loopback() || ip.is_link_local() || (a == 100 && (64..128).contains(&b))
        }
        IpAddr::V6(ip) => ip.is_loopback() || ip.is_unique_local() || ip.is_unicast_link_local(),
    }
}

async fn listen(shared: Arc<Shared>, listener: TcpListener, tls: TlsAcceptor) {
    let places = Arc::new(Semaphore::new(CONNECTIONS));
    loop {
        let Ok((stream, from)) = listener.accept().await else {
            // Out of sockets, say: it passes.
            tokio::time::sleep(Duration::from_millis(200)).await;
            continue;
        };
        if !near(from.ip()) {
            continue;
        }
        let Ok(place) = places.clone().try_acquire_owned() else { continue };
        let (shared, tls) = (shared.clone(), tls.clone());
        tokio::spawn(async move {
            // What goes wrong with one connection is the phone's to tell.
            let _ = serve(shared, stream, from, tls).await;
            drop(place);
        });
    }
}

/// Who is at the door, by the headers of its request.
#[derive(Debug, PartialEq)]
enum Caller {
    Known(Phone),
    /// It had the code: its name for itself.
    New(String),
}

/// Look at the request's headers. A refusal is an HTTP status the app tells the user about.
fn admit(state: &mut State, headers: &HeaderMap) -> Result<Caller, StatusCode> {
    let header = |name: &str| headers.get(name).and_then(|value| value.to_str().ok());
    if header("roundtable-protocol") != Some(&PROTOCOL.to_string()) {
        return Err(StatusCode::UPGRADE_REQUIRED);
    }
    if let Some(code) = header("roundtable-code") {
        // One at the door at a time.
        if state.knock.is_some() {
            return Err(StatusCode::CONFLICT);
        }
        if !take_code(&mut state.code, code) {
            return Err(StatusCode::FORBIDDEN);
        }
        let name = header("roundtable-name").unwrap_or_default().chars();
        let name: String = name.filter(|c| c.is_ascii_graphic() || *c == ' ').take(MAX_NAME).collect();
        let name = name.trim();
        return Ok(Caller::New(if name.is_empty() { "Phone".into() } else { name.into() }));
    }
    let token = header("authorization").and_then(|value| value.strip_prefix("Bearer "));
    let known = token.and_then(|token| state.book.as_ref()?.by_token(token));
    known.map(|known| Caller::Known(known.phone())).ok_or(StatusCode::UNAUTHORIZED)
}

/// Ask the user about a phone that had the code, and write it down if they let it in. Returns it
/// with its token.
async fn let_in(shared: &Shared, name: String, from: IpAddr) -> Result<(Phone, String)> {
    /// Nobody waits any more, whichever way it ended.
    struct Door<'a>(&'a Shared);
    impl Drop for Door<'_> {
        fn drop(&mut self) {
            self.0.state().knock = None;
            self.0.host.changed();
        }
    }
    let (answer, answered) = oneshot::channel();
    shared.state().knock = Some(Knock { name: name.clone(), from, answer });
    let door = Door(shared);
    shared.host.changed();
    let yes = timeout(ALLOW_WITHIN, answered).await.is_ok_and(|answer| answer == Ok(true));
    drop(door);
    anyhow::ensure!(yes, "not let in");
    let token = secret()?;
    let hash = hashed(&token);
    let phone = shared.change(|book| {
        let id = book.phones.iter().map(|phone| phone.id).max().unwrap_or(0) + 1;
        let known = Known { id, name, hash, tasks: false, settings: false, seen: now() };
        let phone = known.phone();
        book.phones.push(known);
        phone
    })?;
    Ok((phone, token))
}

/// Says that a connection ended, however it did: also when the server is stopped.
struct Session {
    shared: Arc<Shared>,
    phone: u64,
    session: u64,
}

impl Drop for Session {
    fn drop(&mut self) {
        {
            let mut state = self.shared.state();
            if state.links.get(&self.phone).is_some_and(|link| link.session == self.session) {
                state.links.remove(&self.phone);
            }
        }
        self.shared.host.gone(self.phone, self.session);
        self.shared.host.changed();
    }
}

async fn serve(shared: Arc<Shared>, stream: TcpStream, from: SocketAddr, tls: TlsAcceptor) -> Result<()> {
    stream.set_nodelay(true)?;
    let mut caller = None;
    // The library's own type for a refusal.
    #[allow(clippy::result_large_err)]
    let look = |request: &Request, response: Response| -> Result<Response, ErrorResponse> {
        match admit(&mut shared.state(), request.headers()) {
            Ok(who) => {
                caller = Some(who);
                Ok(response)
            }
            Err(status) => {
                let mut refusal = ErrorResponse::new(None);
                *refusal.status_mut() = status;
                Err(refusal)
            }
        }
    };
    let limits = WebSocketConfig::default().max_message_size(Some(LARGEST)).max_frame_size(Some(LARGEST));
    let opened = async {
        let stream = tls.accept(stream).await?;
        anyhow::Ok(tokio_tungstenite::accept_hdr_async_with_config(stream, look, Some(limits)).await?)
    };
    let mut socket = timeout(HANDSHAKE, opened).await??;
    let phone = match caller.context("no caller")? {
        Caller::Known(phone) => phone,
        Caller::New(name) => match let_in(&shared, name, from.ip()).await {
            Ok((phone, token)) => {
                socket.send(Message::text(json!({ "paired": { "token": token } }).to_string())).await?;
                phone
            }
            Err(e) => {
                socket.send(Message::text(json!({ "refused": e.to_string() }).to_string())).await?;
                return Ok(socket.close(None).await?);
            }
        },
    };

    let (out, mut waiting) = mpsc::channel(WAITING);
    let (sound, mut sounds) = mpsc::unbounded_channel();
    let stop = Arc::new(Notify::new());
    let link = {
        let mut state = shared.state();
        // It may have been forgotten since it was let through the door.
        let known = state.book.as_mut().and_then(|book| book.phones.iter_mut().find(|known| known.id == phone.id));
        known.context("no longer paired")?.seen = now();
        state.sessions += 1;
        let link = Link { session: state.sessions, out, sound, stop: stop.clone() };
        // A phone has one connection: the old one is most likely dead and does not know it.
        if let Some(old) = state.links.insert(phone.id, link.clone()) {
            old.close();
        }
        link
    };
    let _session = Session { shared: shared.clone(), phone: phone.id, session: link.session };
    // Written, so it is known when it was last here. Not worth ending the connection over.
    let _ = shared.change(|_| ());
    let (tasks, settings) = (phone.tasks, phone.settings);
    let version = env!("CARGO_PKG_VERSION");
    link.send(&json!({ "welcome": { "pc": computer(), "tasks": tasks, "settings": settings, "version": version } }));
    let (host, who, line) = (shared.host.clone(), phone.clone(), link.clone());
    tokio::task::spawn_blocking(move || host.came(&who, line)).await?;
    shared.host.changed();

    let (mut sink, mut source) = socket.split();
    let writing = async {
        let mut ping = tokio::time::interval(PING);
        loop {
            let message = tokio::select! {
                biased;
                _ = ping.tick() => Some(Message::Ping(Default::default())),
                message = waiting.recv() => message,
                Some(sound) = sounds.recv() => match sound {
                    Out::Sound { run, now, pcm } if now.load(Ordering::Relaxed) == run => {
                        Some(Message::binary([&[SPOKEN][..], &run.to_be_bytes(), &pcm].concat()))
                    }
                    _ => continue,
                },
            };
            let Some(message) = message else { return };
            // A phone that takes nothing for this long is gone.
            if !matches!(timeout(SILENT, sink.send(message)).await, Ok(Ok(()))) {
                return;
            }
        }
    };
    let reading = async {
        // What takes long, one after another.
        let mut slow: Option<tokio::task::JoinHandle<()>> = None;
        while let Ok(Some(Ok(message))) = timeout(SILENT, source.next()).await {
            // As it is now: what it may do can change while it is connected.
            let Some(phone) = shared.phone(phone.id) else { return };
            if let Message::Binary(bytes) = &message
                && let Some(sound) = sound_in(bytes)
            {
                shared.host.sound(phone.id, sound);
                continue;
            }
            let (host, link) = (shared.host.clone(), link.clone());
            if let Message::Text(text) = &message
                && let Ok(asked) = serde_json::from_str::<Asked>(text.as_str())
                && host.slow(&asked.what)
            {
                let before = slow.take();
                slow = Some(tokio::spawn(async move {
                    if let Some(before) = before {
                        let _ = before.await;
                    }
                    let _ = tokio::task::spawn_blocking(move || answer(host.as_ref(), &phone, &link, asked)).await;
                }));
                continue;
            }
            // One at a time, in the order they were sent.
            let done = tokio::task::spawn_blocking(move || match message {
                Message::Text(text) => {
                    if let Ok(asked) = serde_json::from_str(text.as_str()) {
                        answer(host.as_ref(), &phone, &link, asked);
                    }
                }
                Message::Binary(bytes) => take(host.as_ref(), &phone, &link, &bytes),
                _ => {}
            });
            if done.await.is_err() {
                return;
            }
        }
    };
    tokio::select! {
        _ = writing => {}
        _ = reading => {}
        _ = stop.notified() => {}
    }
    Ok(())
}

/// `{"id": 1, "do": "say", "args": {...}}`: answered with the same id.
#[derive(Deserialize)]
struct Asked {
    id: u32,
    #[serde(rename = "do")]
    what: String,
    #[serde(default)]
    args: Value,
}

fn answer(host: &dyn Host, phone: &Phone, link: &Link, Asked { id, what, args }: Asked) {
    match host.asked(phone, &what, args) {
        Ok(Answer::Value(value)) => link.send(&json!({ "id": id, "ok": value })),
        Ok(Answer::Bytes(bytes)) => {
            let head = [&[BYTES_ASKED][..], &id.to_be_bytes()].concat();
            link.put(Message::binary([head, bytes].concat()));
        }
        Err(why) => link.send(&json!({ "id": id, "error": why })),
    }
}

fn take(host: &dyn Host, phone: &Phone, link: &Link, bytes: &[u8]) {
    let Some((id, name, file)) = file_in(bytes) else { return };
    match host.file(phone, name, file.to_vec()) {
        Ok(()) => link.send(&json!({ "id": id, "ok": null })),
        Err(why) => link.send(&json!({ "id": id, "error": why })),
    }
}

/// A file as a phone sends it: `FILE_SENT`, the request's id, the length of its name, the name
/// and the bytes.
fn file_in(bytes: &[u8]) -> Option<(u32, &str, &[u8])> {
    let rest = bytes.strip_prefix(&[FILE_SENT])?;
    let (id, rest) = rest.split_first_chunk::<4>()?;
    let (length, rest) = rest.split_first_chunk::<2>()?;
    let (name, file) = rest.split_at_checked(u16::from_be_bytes(*length) as usize)?;
    Some((u32::from_be_bytes(*id), std::str::from_utf8(name).ok()?, file))
}

/// What changed from `was` to `now`, two objects, for a phone that has the first: the fields that
/// are new or other, null for those that went, and of `lines` those from the first that differs.
/// None when nothing did.
pub fn changes(was: &Value, now: &Value) -> Option<Value> {
    let nothing = serde_json::Map::new();
    let (was, now) = (was.as_object().unwrap_or(&nothing), now.as_object().unwrap_or(&nothing));
    let mut out = serde_json::Map::new();
    for (key, value) in now {
        let old = was.get(key);
        if old == Some(value) {
            continue;
        }
        let changed = match value.as_array().filter(|_| key == "lines") {
            Some(new) => {
                let old = old.and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
                let same = old.iter().zip(new).take_while(|(a, b)| a == b).count();
                json!({ "from": same, "lines": new[same..] })
            }
            None => value.clone(),
        };
        out.insert(key.clone(), changed);
    }
    for key in was.keys().filter(|key| !now.contains_key(*key)) {
        out.insert(key.clone(), Value::Null);
    }
    (!out.is_empty()).then_some(Value::Object(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headers(list: &[(&'static str, &str)]) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert("roundtable-protocol", PROTOCOL.to_string().parse().unwrap());
        for (name, value) in list {
            headers.insert(*name, value.parse().unwrap());
        }
        headers
    }

    fn code(text: &str, since: Instant) -> Option<Code> {
        Some(Code { text: text.into(), link: String::new(), since, wrong: 0 })
    }

    fn known(id: u64, token: &str) -> Known {
        Known { id, name: "Pixel".into(), hash: hashed(token), tasks: false, settings: false, seen: 0 }
    }

    #[test]
    fn a_code_works_once() {
        let mut held = code("right", Instant::now());
        assert!(!take_code(&mut held, "wrong"));
        assert!(take_code(&mut held, "right"));
        assert!(!take_code(&mut held, "right"));
    }

    #[test]
    fn a_code_ends_with_time_or_guesses() {
        if let Some(long_ago) = Instant::now().checked_sub(CODE_LASTS) {
            assert!(!take_code(&mut code("right", long_ago), "right"));
        }
        let mut held = code("right", Instant::now());
        (0..TRIES).for_each(|_| assert!(!take_code(&mut held, "wrong")));
        assert!(!take_code(&mut held, "right"));
    }

    #[test]
    fn only_a_paired_phone_gets_in() {
        let book = Book { certificate: String::new(), key: String::new(), phones: vec![known(1, "mine")] };
        let mut state = State { book: Some(book), ..State::default() };
        let admitted = |state: &mut State, list: &[_]| admit(state, &headers(list));
        let pixel = Phone { id: 1, name: "Pixel".into(), tasks: false, settings: false };
        assert_eq!(admitted(&mut state, &[("authorization", "Bearer mine")]), Ok(Caller::Known(pixel)));
        let hash = format!("Bearer {}", hashed("mine"));
        for wrong in ["Bearer other", "mine", "Bearer ", &hash] {
            assert_eq!(admitted(&mut state, &[("authorization", wrong)]), Err(StatusCode::UNAUTHORIZED));
        }
        assert_eq!(admitted(&mut state, &[]), Err(StatusCode::UNAUTHORIZED));
        // Removed, its token is worth nothing.
        state.book.as_mut().unwrap().phones.clear();
        assert_eq!(admitted(&mut state, &[("authorization", "Bearer mine")]), Err(StatusCode::UNAUTHORIZED));
        // No code is shown.
        assert_eq!(admitted(&mut state, &[("roundtable-code", "")]), Err(StatusCode::FORBIDDEN));
        state.code = code("right", Instant::now());
        let asked = [("roundtable-code", "right"), ("roundtable-name", " My phone ")];
        assert_eq!(admitted(&mut state, &asked), Ok(Caller::New("My phone".into())));
        assert_eq!(admit(&mut state, &HeaderMap::new()), Err(StatusCode::UPGRADE_REQUIRED));
    }

    #[test]
    fn only_near_addresses_are_answered() {
        for ip in ["192.168.1.4", "10.8.0.2", "172.20.0.1", "100.100.1.1", "127.0.0.1", "fd00::1", "::ffff:10.0.0.1"] {
            assert!(near(ip.parse().unwrap()), "{ip}");
        }
        for ip in ["8.8.8.8", "100.128.0.1", "172.32.0.1", "2001:db8::1", "::ffff:8.8.8.8"] {
            assert!(!near(ip.parse().unwrap()), "{ip}");
        }
    }

    #[test]
    fn a_file_is_read_as_it_was_sent() {
        let sent = [&[FILE_SENT, 0, 0, 1, 2, 0, 5][..], b"a.txt", b"hello"].concat();
        assert_eq!(file_in(&sent), Some((258, "a.txt", &b"hello"[..])));
        assert_eq!(file_in(&sent[..9]), None);
        assert_eq!(file_in(&[1, 2]), None);
    }

    /// As the phone does it.
    fn applied(mut has: Value, changed: Value) -> Value {
        for (key, value) in changed.as_object().unwrap() {
            if key == "lines" && !value.is_null() {
                let mut lines = has["lines"].as_array().cloned().unwrap_or_default();
                lines.truncate(value["from"].as_u64().unwrap() as usize);
                lines.extend(value["lines"].as_array().unwrap().iter().cloned());
                has["lines"] = lines.into();
            } else if value.is_null() {
                has.as_object_mut().unwrap().remove(key);
            } else {
                has[key] = value.clone();
            }
        }
        has
    }

    #[test]
    fn changes_make_the_old_state_the_new_one() {
        let states = [
            json!({}),
            json!({ "history": [1, 2] }),
            json!({ "history": [1, 2], "key": 3, "lines": ["a", "b", "c"] }),
            json!({ "history": [1, 2], "key": 3, "lines": ["a", "b", "c", "d"] }),
            json!({ "history": [2], "key": 3, "lines": ["a", "x"] }),
            json!({ "history": [2], "key": 3, "lines": [] }),
        ];
        for was in &states {
            for now in &states {
                match changes(was, now) {
                    Some(changed) => assert_eq!(applied(was.clone(), changed), *now),
                    None => assert_eq!(was, now),
                }
            }
        }
        assert_eq!(changes(&states[2], &states[3]), Some(json!({ "lines": { "from": 3, "lines": ["d"] } })));
    }

    #[test]
    fn sound_is_told_from_other_messages() {
        assert!(matches!(sound_in(&[1, 7, 8]), Some(Sound::Heard([7, 8]))));
        assert!(matches!(sound_in(&[5, 0, 0, 0, 2, 0, 0, 1, 0]), Some(Sound::Played(2, 256))));
        assert!(sound_in(&[5, 0, 0]).is_none() && sound_in(&[3, 0]).is_none() && sound_in(&[]).is_none());
    }

    const PASSED: u64 = 999;

    /// Lets a few words through and nothing else, and counts the phones that left.
    #[derive(Default)]
    struct Quiet(Mutex<Vec<u64>>);
    impl Host for Quiet {
        fn came(&self, _: &Phone, link: Link) {
            link.send(&json!({ "state": {} }));
        }
        fn gone(&self, phone: u64, _: u64) {
            self.0.lock().unwrap().push(phone);
        }
        fn asked(&self, phone: &Phone, what: &str, args: Value) -> Result<Answer, String> {
            match what {
                "hello" => Ok(Answer::Value(json!([phone.name, phone.tasks, args]))),
                "may_set" => Ok(Answer::Value(phone.settings.into())),
                // Until something else was asked: for ever, were it not done beside this.
                "wait" => {
                    while !self.0.lock().unwrap().contains(&PASSED) {
                        std::thread::sleep(Duration::from_millis(2));
                    }
                    Ok(Answer::Value(Value::Null))
                }
                "pass" => {
                    self.0.lock().unwrap().push(PASSED);
                    Ok(Answer::Value(Value::Null))
                }
                _ => Err(format!("no {what}")),
            }
        }
        fn slow(&self, what: &str) -> bool {
            what == "wait"
        }
        fn file(&self, _: &Phone, _: &str, _: Vec<u8>) -> Result<(), String> {
            Ok(())
        }
        fn sound(&self, phone: u64, sound: Sound) {
            let what = match sound {
                Sound::Heard(pcm) => 100 + pcm.len() as u64,
                Sound::Played(run, samples) => (run + samples).into(),
            };
            self.0.lock().unwrap().extend([phone, what]);
        }
        fn changed(&self) {}
    }

    #[test]
    fn phones_and_the_certificate_are_kept() {
        let base = std::env::temp_dir().join(format!("roundtable-phones-{}", std::process::id()));
        std::fs::create_dir_all(&base).unwrap();
        let first = Book::load(&base).unwrap();
        first.tls().unwrap();
        let remote = Remote::new(&base, Arc::new(Quiet::default()));
        assert!(remote.pair().is_err(), "no code while phones are off");
        remote.shared.state().book = Some(first.clone());
        remote.shared.change(|book| book.phones.push(known(7, "secret-token"))).unwrap();
        remote.let_run(7, true).unwrap();
        let again = Book::load(&base).unwrap();
        assert_eq!(again.fingerprint().unwrap(), first.fingerprint().unwrap());
        assert!(again.by_token("secret-token").unwrap().tasks);
        assert!(!again.by_token("secret-token").unwrap().settings);
        remote.let_set(7, true).unwrap();
        assert!(Book::load(&base).unwrap().by_token("secret-token").unwrap().settings);
        assert!(!std::fs::read_to_string(base.join(FILE)).unwrap().contains("secret-token"));
        remote.forget(7).unwrap();
        assert!(Book::load(&base).unwrap().phones.is_empty());
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn a_phone_from_before_may_not_change_settings() {
        let old: Known = toml::from_str("id = 1\nname = \"Pixel\"\nhash = \"x\"\ntasks = true").unwrap();
        assert!(old.tasks && !old.settings);
    }

    /// A port nobody has, for a moment at least.
    fn free_port() -> u16 {
        std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
    }

    #[test]
    fn a_phone_is_paired_asks_and_is_forgotten() {
        let base = std::env::temp_dir().join(format!("roundtable-pairing-{}", std::process::id()));
        std::fs::create_dir_all(&base).unwrap();
        let host = Arc::new(Quiet::default());
        let remote = Remote::new(&base, host.clone());
        let config = config::Phone { port: free_port(), address: String::new() };
        remote.serve(Some(&config));
        assert_eq!(remote.shown().problem, None);
        remote.pair().unwrap();
        let link = client::Paired::read(&remote.shown().link.unwrap()).unwrap();
        let connect = async |headers: &[(&'static str, &str)]| {
            client::Client::connect("127.0.0.1", link.port, &link.key, headers).await
        };
        let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap();
        runtime.block_on(async {
            let code = [("roundtable-code", link.code.as_str()), ("roundtable-name", "Pixel")];
            let mut phone = connect(&code).await.unwrap();
            while remote.shown().waiting.is_none() {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            assert!(remote.shown().phones.is_empty(), "nobody is in before the user says so");
            remote.allow(true);
            let token = phone.next().await.unwrap()["paired"]["token"].as_str().unwrap().to_string();
            assert!(phone.next().await.unwrap()["welcome"].is_object());
            let said = phone.ask("hello", json!({ "a": 1 }), |_| {}).await.unwrap();
            assert_eq!(said, json!(["Pixel", false, { "a": 1 }]));
            assert!(phone.ask("apply_settings", json!({}), |_| {}).await.is_err());
            assert!(connect(&code).await.is_err(), "the code is used up");
            assert!(connect(&[("authorization", "Bearer wrong")]).await.is_err());
            let other = BASE64.encode([7; 32]);
            let elsewhere = client::Client::connect("127.0.0.1", link.port, &other, &code).await;
            assert!(elsewhere.is_err(), "not the computer it was paired with");

            // Again with its token, and what it may do changes under it.
            let bearer = format!("Bearer {token}");
            let mut phone = connect(&[("authorization", &bearer)]).await.unwrap();
            assert!(phone.next().await.unwrap()["welcome"].is_object());
            remote.let_run(1, true).unwrap();
            assert_eq!(phone.ask("hello", Value::Null, |_| {}).await.unwrap()[1], true);
            assert_eq!(phone.ask("may_set", Value::Null, |_| {}).await.unwrap(), false);
            remote.let_set(1, true).unwrap();
            assert_eq!(phone.ask("may_set", Value::Null, |_| {}).await.unwrap(), true);
            // What takes long does not hold up what is asked after it.
            let mut early = Vec::new();
            let waits = phone.send("wait", Value::Null).await.unwrap();
            phone.ask("pass", Value::Null, |seen| early.push(seen)).await.unwrap();
            while early.iter().all(|seen| seen["id"] != waits) {
                early.push(phone.next().await.unwrap());
            }
            remote.forget(1).unwrap();
            while phone.next().await.is_ok() {}
            assert!(connect(&[("authorization", &bearer)]).await.is_err());
        });
        // Off, nothing answers.
        remote.serve(None);
        assert!(std::net::TcpStream::connect(("127.0.0.1", link.port)).is_err());
        let ended = host.0.lock().unwrap().iter().filter(|id| **id != PASSED).count();
        assert_eq!(ended, 2, "each connection is seen to end");
        std::fs::remove_dir_all(&base).unwrap();
    }
}
