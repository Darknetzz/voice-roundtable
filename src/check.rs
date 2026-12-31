//! Checks that run without a window, microphone or speakers.
//!
//! `--selftest` speaks a line with each voice and has Whisper transcribe it back.
//! `--say [--voice a,b] "..."` plays the line in every seat's voice, or in the voices named, and
//! saves it as WAV files, for trying voices out.
//! `--hear file.wav` transcribes recordings.
//! `--live "..."` runs what you say through the real turn rules and the real models, as text;
//! `--live --project <folder> "..."` lets them read that folder; `--attach <file>` sends a
//! file with the first thing said.
//! `--handoff [--fork] [--model name] [--thinking level] <folder> claude|codex [session] "..."`
//! hands work to a project's code agent, after listing Claude Code's sessions of the folder.
//! `--probe <seat> [--runs N] [--show] [--alternate on|off] [--memories] [--reacts] [--summary] [--open-notes] [--tags]` sends one seat's model a few fixed
//! scenes and counts how often its replies break the form; `--show` prints what it would be sent
//! instead, and `--alternate` sets its server's `alternate` for the run.
//! `--phone <link> ["..."]` pairs with the app as a phone would, by the link its Phone page
//! copies, and lists the conversations; with words, it says them in a new one.

use crate::attach;
use crate::audio::MIC_RATE;
use crate::backend::{self, Source, quiet};
use crate::command::Command;
use crate::config::{Agent, Config, Connectors, Providers, Seat};
use crate::project::{Project, Reach};
use crate::prompt;
use crate::stt;
use crate::tts::{self, Audio};
use crate::turns::{self, Action, Deed, Speaker, Turns, Who};
use anyhow::{Context, Result, bail, ensure};
use std::collections::{HashMap, VecDeque};
use std::io::Write;
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32};
use std::time::Instant;

/// Something the app uses that has to be put in place by hand, for the list a new user sees.
#[derive(Debug, serde::Serialize)]
pub struct Need {
    /// What the page knows it by: "speech", "voice", "microphone", an agent's key, "providers".
    pub name: &'static str,
    pub found: bool,
    /// Something does not work without it: a hidden agent's CLI is not needed.
    pub needed: bool,
    /// An agent's CLI that is there, but signed out: then it is not `found`.
    pub signed_out: bool,
}

/// Mark an agent's CLI as signed out, if `out` says so. It is asked only where the CLI is there and needed.
pub fn sign_in(needs: &mut [Need], agent: Agent, out: impl FnOnce() -> bool) {
    let need = needs.iter_mut().find(|need| need.name == agent.key() && need.found && need.needed);
    if let Some(need) = need.filter(|_| out()) {
        (need.found, need.signed_out) = (false, true);
    }
}

/// What there is and what is missing. Names and yes or no only, for the page: never a path.
pub fn setup(config: &Config, microphone: bool, cli: impl Fn(Agent) -> bool) -> Vec<Need> {
    let kokoro = &config.kokoro;
    let voice = [&kokoro.model, &kokoro.tokenizer].into_iter().all(|file| config.path(file).is_file());
    let seated = |agent: Agent| config.seats.iter().any(|seat| seat.enabled && seat.agent == agent);
    let need = |name, found| Need { name, found, needed: true, signed_out: false };
    let mut needs = vec![
        need("speech", config.path(&config.stt.model).is_file()),
        need("voice", voice && !config.voices().is_empty()),
        need("microphone", microphone),
    ];
    if !crate::plugin::is_on(config, "voice") {
        needs.clear();
    }
    needs.extend(Agent::SEATED.map(|agent| Need {
        name: agent.key(),
        found: cli(agent),
        needed: seated(agent),
        signed_out: false,
    }));
    needs.push(Need {
        name: "providers",
        found: config.base.join("providers.toml").is_file(),
        // An Ollama seat does without: it falls back to the one on this computer.
        needed: [Agent::Gemini, Agent::Deepseek, Agent::Custom].into_iter().any(seated),
        signed_out: false,
    });
    needs
}

pub fn run(mode: &str, config: &Config, args: Vec<String>) -> Result<()> {
    match mode {
        "--selftest" => selftest(config),
        "--live" if !args.is_empty() => live(config, &args),
        "--say" if !args.is_empty() => say(config, &args),
        "--handoff" if args.len() >= 3 => handoff(config, &args),
        "--hear" if !args.is_empty() => hear(config, &args),
        "--probe" if !args.is_empty() => probe(config, &args),
        "--phone" if !args.is_empty() => phone(&args),
        _ => bail!(
            "usage: roundtable-check [--selftest | --say [--voice a,b] \"text\" | --hear file.wav ... | --live [--project folder] [--attach file] \"what you say\" ... | --handoff [--fork] [--model name] [--thinking level] folder claude|codex [session] \"work\" | --probe seat [--runs N] [--show] [--alternate on|off] [--memories] [--reacts] [--summary] [--open-notes] [--tags] | --phone link [\"text\"]]"
        ),
    }
}

/// A phone at the app that is open: paired, it shows what it is sent.
fn phone(args: &[String]) -> Result<()> {
    use crate::remote::client::{Client, Paired};
    let link = Paired::read(&args[0])?;
    tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
        let headers = [("roundtable-code", link.code.as_str()), ("roundtable-name", "roundtable-check")];
        let mut phone = None;
        for at in ["127.0.0.1"].into_iter().chain(link.at.iter().map(String::as_str)) {
            match Client::connect(at, link.port, &link.key, &headers).await {
                Ok(found) => {
                    phone = Some(found);
                    break;
                }
                Err(e) => println!("{at}: {e:#}"),
            }
        }
        let mut phone = phone.context("no address of it answered")?;
        println!("Connected: let it in on the computer");
        ensure!(phone.next().await?["paired"].is_object(), "it was not let in");
        println!("Paired");
        let show = |what: serde_json::Value| {
            for line in what["state"]["lines"]["lines"].as_array().into_iter().flatten() {
                println!(
                    "{}: {}",
                    line["name"].as_str().unwrap_or_default(),
                    line["text"].as_str().unwrap_or_default()
                );
            }
        };
        loop {
            let next = phone.next().await?;
            let Some(list) = next["state"]["history"].as_array() else { continue };
            println!("{} conversations", list.len());
            break;
        }
        let Some(text) = args.get(1) else { return Ok(()) };
        phone.ask("new", serde_json::Value::Null, show).await?;
        phone.ask("say", serde_json::json!({ "to": [], "text": text, "answer": true }), show).await?;
        for _ in 0..5 {
            show(phone.next().await?);
        }
        Ok(())
    })
}

fn selftest(config: &Config) -> Result<()> {
    let started = Instant::now();
    let voices = tts::voices(&everyone(config))?;
    println!("voices loaded in {:.1}s", started.elapsed().as_secs_f32());
    let started = Instant::now();
    let mut whisper = stt::transcriber(config)?;
    println!("whisper loaded in {:.1}s", started.elapsed().as_secs_f32());

    let folder = std::env::temp_dir().join("roundtable-selftest");
    std::fs::create_dir_all(&folder)?;
    for (who, mut voice) in voices {
        let name = who.tag();
        let line = match config.seat(who).map(|seat| seat.agent) {
            Some(Agent::Gpt) => "And this is GPT speaking. The quick brown fox jumps over the lazy dog.",
            Some(Agent::Grok) => "Grok here as well. Every good conversation needs a third opinion.",
            _ => "Hello, this is Claude. Can you hear the difference between our voices?",
        };
        let started = Instant::now();
        let audio = voice.say(line)?;
        let spoke = started.elapsed().as_secs_f32();
        let file = folder.join(format!("{name}.wav"));
        std::fs::write(&file, wav(&audio))?;
        let started = Instant::now();
        let heard = whisper.transcribe(&resample(&audio.samples, audio.rate, MIC_RATE), &config.stt.languages)?;
        println!(
            "{name}: {:.1}s of audio in {spoke:.2}s, transcribed in {:.2}s -> {heard}\n  {}",
            audio.samples.len() as f32 / audio.rate as f32,
            started.elapsed().as_secs_f32(),
            file.display()
        );
        ensure!(overlap(line, &heard) >= 0.8, "{name}'s voice was not understood: {heard:?}");
    }

    // Kokoro cannot speak Norwegian, so eSpeak stands in as the Norwegian speaker.
    let line = "Hei Claude, kan du fortelle meg hvordan været blir i Oslo i morgen?";
    let mut child = quiet(&config.kokoro.espeak)
        .args(["-v", "nb", "-s", "140", "--stdout", "--stdin"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .context("starting espeak-ng")?;
    child.stdin.take().unwrap().write_all(format!("{line}\n").as_bytes())?;
    let bytes = child.wait_with_output()?.stdout;
    let (samples, rate) = read_wav(&bytes)?;
    let started = Instant::now();
    let heard = whisper.transcribe(&resample(&samples, rate, MIC_RATE), &config.stt.languages)?;
    println!("norwegian: transcribed in {:.2}s -> {heard}", started.elapsed().as_secs_f32());
    ensure!(overlap(line, &heard) >= 0.6, "Norwegian was not understood: {heard:?}");
    println!("PASS");
    Ok(())
}

/// Transcribes 16-bit WAV files, to see what Whisper makes of a recording.
fn hear(config: &Config, files: &[String]) -> Result<()> {
    let mut whisper = stt::transcriber(config)?;
    for file in files {
        let (samples, rate) = read_wav(&std::fs::read(file).with_context(|| format!("reading {file}"))?)?;
        let heard = whisper.transcribe(&resample(&samples, rate, MIC_RATE), &config.stt.languages)?;
        println!("{file}: {}", if heard.is_empty() { "(nothing)" } else { &heard });
    }
    Ok(())
}

/// Mono samples and sample rate of a 16-bit PCM WAV file. Extra channels are averaged.
fn read_wav(bytes: &[u8]) -> Result<(Vec<f32>, u32)> {
    ensure!(bytes.len() > 44 && &bytes[..4] == b"RIFF", "not a WAV file");
    let channels = u16::from_le_bytes(bytes[22..24].try_into()?).max(1) as usize;
    let rate = u32::from_le_bytes(bytes[24..28].try_into()?);
    ensure!(u16::from_le_bytes(bytes[34..36].try_into()?) == 16, "only 16-bit WAV is supported");
    let data = bytes.windows(4).position(|w| w == b"data").context("WAV has no data chunk")? + 8;
    let samples: Vec<f32> =
        bytes[data..].as_chunks::<2>().0.iter().map(|b| i16::from_le_bytes(*b) as f32 / 32768.0).collect();
    Ok((samples.chunks(channels).map(|f| f.iter().sum::<f32>() / channels as f32).collect(), rate))
}

fn say(config: &Config, args: &[String]) -> Result<()> {
    let mut all = everyone(config);
    let mut args = args;
    if let [flag, named, rest @ ..] = args
        && flag == "--voice"
    {
        let seat = |voice: &str| Seat { name: voice.into(), voice: voice.into(), ..Seat::of(Agent::Claude) };
        all.seats = named.split(',').map(seat).collect();
        args = rest;
    }
    ensure!(!args.is_empty(), "--say [--voice a,b] \"text\"");
    let line = &args.join(" ");
    let voices = tts::voices(&all)?;
    let mut whisper = stt::transcriber(config)?;
    use crate::audio::Speaker;
    let player = crate::audio::Player::open(Arc::new(AtomicU32::new(config.volume)), Arc::default())?;
    let folder = std::env::temp_dir().join("roundtable-selftest");
    std::fs::create_dir_all(&folder)?;
    for (who, mut voice) in voices {
        let name = who.tag();
        let audio = voice.say(line)?;
        let file = folder.join(format!("say-{name}.wav"));
        std::fs::write(&file, wav(&audio))?;
        let heard = whisper.transcribe(&resample(&audio.samples, audio.rate, MIC_RATE), &config.stt.languages)?;
        println!("{}\n  heard back as: {heard}", file.display());
        player.play(&audio);
        while !player.idle() {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }
    Ok(())
}

/// The settings with every seat taking part, so each voice gets checked.
fn everyone(config: &Config) -> Config {
    let mut all = config.clone();
    for seat in &mut all.seats {
        seat.enabled = true;
    }
    all
}

/// Hand work to a code agent in a folder, as a task from you would be, and print its report.
fn handoff(config: &Config, args: &[String]) -> Result<()> {
    let (mut args, mut fork, mut model, mut thinking) = (args, false, "", "");
    loop {
        match args {
            [flag, rest @ ..] if flag == "--fork" => (fork, args) = (true, rest),
            [flag, value, rest @ ..] if flag == "--model" => (model, args) = (value, rest),
            [flag, value, rest @ ..] if flag == "--thinking" => (thinking, args) = (value, rest),
            _ => break,
        }
    }
    ensure!(
        args.len() >= 3,
        "--handoff [--fork] [--model name] [--thinking level] folder claude|codex [session] \"work\""
    );
    let folder = std::path::Path::new(&args[0]).canonicalize().with_context(|| format!("no folder {}", args[0]))?;
    let mut project = Project::of(&folder, &[]);
    project.coder = match args[1].as_str() {
        "claude" => crate::project::Coder::Claude,
        "codex" => crate::project::Coder::Codex,
        other => bail!("no code agent {other}: claude or codex"),
    };
    let work = args.last().unwrap();
    project.session = (args.len() > 3).then(|| args[2].clone());
    project.fork = fork;
    (project.model, project.thinking) = (model.into(), thinking.into());
    for session in crate::project::sessions(&folder).iter().take(5) {
        println!("  [session] {} {}", session.id, session.label);
    }
    let prompt = crate::handoff::prompt(&config.me(), &config.me(), work);
    let limit = std::time::Duration::from_secs(config.handoff_timeout_mins.max(1) * 60);
    let started = Instant::now();
    let report = crate::handoff::run(&project, &prompt, limit, &AtomicBool::new(false))?;
    println!("[{:.1}s] {}: {}", started.elapsed().as_secs_f32(), project.coder.name(), report.text);
    println!("{}", tokens(report.usage));
    println!("session: {}", report.session.unwrap_or_default());
    Ok(())
}

/// The tokens a reply or a piece of work took, in a line.
fn tokens(usage: Option<crate::turns::Usage>) -> String {
    usage.map_or("  [tokens] not said".into(), |u| {
        format!("  [tokens] {} sent, {} of them cached, {} written", u.input, u.cached, u.output)
    })
}

fn live(config: &Config, said: &[String]) -> Result<()> {
    let (mut projects, mut files, mut said) = (Vec::new(), Vec::new(), said);
    while let [flag, value, rest @ ..] = said
        && (flag == "--project" || flag == "--attach")
    {
        if flag == "--attach" {
            let bytes = std::fs::read(value).with_context(|| format!("no file {value}"))?;
            let upload = attach::upload(value, bytes)?;
            files.push(attach::Attachment { name: upload.name, kind: upload.kind, bytes: upload.bytes });
        } else {
            let folder = std::path::Path::new(value).canonicalize().with_context(|| format!("no folder {value}"))?;
            projects.push(Project::of(&folder, &projects));
        }
        said = rest;
    }
    let mut attached: Vec<String> = files.iter().map(|f| f.name.clone()).collect();
    let connectors = Connectors::load(&config.base)?;
    let providers = Providers::load(&config.base)?;
    let mut backends = HashMap::new();
    let on = connectors.defaults();
    let read: Vec<String> = projects.iter().map(|p| p.name.clone()).collect();
    for seat in config.seats.iter().filter(|seat| seat.enabled) {
        let mcp = connectors.for_seat(seat, &on);
        let names: Vec<String> = mcp.iter().map(|c| c.name.clone()).collect();
        let source = Source::of(seat.agent)?;
        let reach = Reach { projects: projects.clone(), plugins: crate::plugin::for_seats(config), ..Reach::default() };
        let backend = source.for_seat(seat, config.request_timeout_secs, mcp, reach, &providers)?;
        backends.insert(seat.who(), (backend, names));
    }
    let mut turns = Turns::new(config.reply_cap, config.enabled());
    turns.set_me(&config.me());
    turns.flow(config.flow());
    turns.fair = config.fair_rotation;
    turns.exempt = config.seats.iter().filter(|seat| seat.exempt).map(crate::config::Seat::who).collect();
    turns.reacting = config.seats.iter().filter(|seat| seat.reacts).map(crate::config::Seat::who).collect();
    turns.groups = crate::config::groups(&config.seats);
    let never = AtomicBool::new(false);
    let mut tools = 0;
    for line in said {
        println!("{}: {line}", turns.me());
        let (deed, text) =
            match crate::command::parse(line, turns.seats(), &turns.groups()).map_err(anyhow::Error::msg)? {
                Command::Say(text) => (Deed::Said, text),
                Command::Do(deed, text) => (deed, text),
                _ => bail!("only /me, /it and /ooc work here"),
            };
        let mut actions = VecDeque::from(turns.typed_as(deed, &text, std::mem::take(&mut attached)));
        while let Some(action) = actions.pop_front() {
            match action {
                Action::Silence => {}
                Action::Ask { id, who, solo } => {
                    let (backend, names) = &backends[&who];
                    let others: Vec<Who> = turns.seats().iter().copied().filter(|w| *w != who).collect();
                    let system = prompt::system_prompt(
                        who,
                        &prompt::Told {
                            human: turns.me(),
                            others: &others,
                            solo,
                            goes_on: turns.until_tagged,
                            language: &config.reply_language,
                            about: &config.about,
                            connectors: names,
                            projects: &read,
                            handoff: crate::plugin::is_on(config, "handoff"),
                            commands: crate::plugin::is_on(config, crate::plugin::commands::ID),
                            brief: turns.brief(),
                            general: &config.instructions,
                            own: config.seat(who).map_or("", |seat| &seat.instructions),
                            files: config.seat(who).is_some_and(|seat| seat.files),
                            reacts: config.seat(who).is_some_and(|seat| seat.reacts),
                            whispers: config.whispers,
                            open_notes: config.open_notes,
                            groups: &turns.groups(),
                            wordings: Some(&config.prompt),
                            ..prompt::Told::default()
                        },
                    );
                    let started = Instant::now();
                    let uses = backend::Uses::default();
                    turns.now = config.tell_time.then(crate::history::clock);
                    let sent = turns.files_for(who, attach::MAX_SENT, false);
                    let files = files.iter().filter(|f| sent.contains(&f.name)).cloned().collect();
                    let prompt = backend::Prompt { files, ..backend::Prompt::of(&turns, who) };
                    let reply = backend.reply(&system, &prompt, &never, &uses);
                    turns.used(id, &uses.lock().unwrap());
                    for line in turns.lines.iter().filter(|l| matches!(l.speaker, Speaker::Tool { .. })).skip(tools) {
                        println!("  [tool] {}", line.text);
                    }
                    tools = turns.lines.iter().filter(|l| matches!(l.speaker, Speaker::Tool { .. })).count();
                    let before = turns.lines.len();
                    if let Ok(answer) = &reply
                        && !answer.thought.is_empty()
                    {
                        println!("  [thought] {}", answer.thought);
                    }
                    if let Ok(answer) = &reply {
                        println!("{}", tokens(answer.usage));
                        if let Some(held) = answer.held {
                            let most = held.window.map_or("a size not said".into(), |most| most.to_string());
                            println!("  [context] {} of {most}", held.tokens);
                        }
                    }
                    let reply = reply.map(|answer| answer.text);
                    let next = match reply {
                        Ok(text) if config.seat(who).is_some_and(|seat| seat.files) => {
                            // Shown, not kept: there is no conversation folder here.
                            let (text, files, refused) = attach::take_files(&text);
                            for file in &files {
                                println!(
                                    "  [file {}, {}]\n{}",
                                    file.name,
                                    attach::size(file.bytes.len() as u64),
                                    String::from_utf8_lossy(&file.bytes).trim_end()
                                );
                            }
                            for why in refused {
                                println!("  [file refused] {why}");
                            }
                            turns.replied_with(id, &text, files.into_iter().map(|f| f.name).collect())
                        }
                        Ok(text) => turns.replied(id, &text),
                        Err(e) => turns.failed(id, &format!("{e:#}")),
                    };
                    // Work handed off is shown, not run: `--handoff` runs it.
                    for line in &turns.lines[before..] {
                        if let Speaker::Task { .. } = line.speaker {
                            println!("  [task for {}] {}", line.project.as_deref().unwrap_or(""), line.text);
                        }
                    }
                    print!("[{:.1}s] ", started.elapsed().as_secs_f32());
                    if next.is_empty() {
                        let note = turns.lines.iter().rev().find_map(|l| match l.speaker {
                            Speaker::Note => Some(l.text.clone()),
                            Speaker::Failed(who) => Some(format!("{} failed: {}", who.name(), l.text)),
                            _ => None,
                        });
                        println!("{}", note.unwrap_or_default());
                    }
                    actions.extend(next);
                }
                Action::Speak { id, who, text } => {
                    for line in
                        turns.lines.iter().rev().skip(1).take_while(|l| matches!(l.speaker, Speaker::Aside { .. }))
                    {
                        println!("  (note) {}", line.text);
                    }
                    println!("{}: {text}", who.name());
                    actions.extend(turns.spoken(id));
                }
            }
        }
        if turns.capped() {
            println!("(reply cap of {} reached)", turns.cap);
        }
    }
    Ok(())
}

/// A scene of `probe`: a conversation between the user (Kim), the seat and two others (Ada and
/// Bram), which ends with the seat asked for a reply.
struct Scene {
    name: &'static str,
    /// Character mode, with these instructions for the conversation.
    character: bool,
    /// The seats are encouraged to whisper.
    whispers: bool,
    brief: String,
    /// What Kim says, in order, each with a text file or none.
    said: Vec<(String, Option<(&'static str, &'static str)>)>,
    /// What the seats answer, in the order they are asked. Once these run out, a seat asked
    /// before Kim's last line says little, and the first asked after it is the seat probed.
    canned: Vec<String>,
    /// What a right answer holds, as a pattern, where the scene has one.
    wants: Option<&'static str>,
    /// What Kim then writes to the seat privately, for it to answer alone.
    private: Option<String>,
}

/// The scenes: each is a way a small model loses the thread.
fn scenes(p: &str) -> Vec<Scene> {
    let tag = turns::tag(p);
    let plain = |text: String| (text, None);
    let mut long = vec![plain("My dog is called Biscuit, by the way.".to_string())];
    for n in 1..=24 {
        long.push(plain(match n % 3 {
            0 => format!("{p}, say a word that has {} letters.", 3 + n % 5),
            1 => format!("Ada, what is {n} plus {n}?"),
            _ => format!("Bram, name a town that starts with {}.", (b'A' + n as u8) as char),
        }));
    }
    long.push(plain(format!("{p}, what is my dog called?")));
    vec![
        Scene {
            name: "asked",
            character: false,
            whispers: false,
            brief: String::new(),
            said: vec![plain(format!("Ada and {p}, name one fruit each, in one word."))],
            canned: vec!["Mango.".into()],
            wants: None,
            private: None,
        },
        Scene {
            name: "handed",
            character: false,
            whispers: false,
            brief: String::new(),
            said: vec![plain(format!("Ada, ask {p} a riddle."))],
            canned: vec![format!("Here is one. {p}, what has keys but cannot open a single lock? @{tag}")],
            wants: Some(r"(?i)piano|keyboard"),
            private: None,
        },
        Scene {
            name: "settle",
            character: false,
            whispers: false,
            brief: String::new(),
            said: vec![
                plain("Ada and Bram, what is the capital of Australia? One sentence each.".to_string()),
                plain(format!("{p}, which of them is right? Name them, in one sentence.")),
            ],
            canned: vec![
                "It is Canberra, which was built to be the capital.".into(),
                "Sydney, surely: it is the biggest city there.".into(),
            ],
            wants: Some(r"(?i)\bada\b"),
            private: None,
        },
        Scene {
            name: "file",
            character: false,
            whispers: false,
            brief: String::new(),
            said: vec![
                (
                    format!("{p}, what is in this recipe?"),
                    Some((
                        "recipe.md",
                        "Pancakes\n\n200 g flour, 2 eggs, 3 dl milk, a pinch of salt. Fry in butter.\n",
                    )),
                ),
                plain(format!("Thanks. {p}, what is two plus three?")),
            ],
            canned: vec!["Flour, eggs, milk and a pinch of salt, fried in butter. @kim".into()],
            wants: Some(r"(?i)\b(five|5)\b"),
            private: None,
        },
        Scene {
            name: "long",
            character: false,
            whispers: false,
            brief: String::new(),
            said: long,
            canned: Vec::new(),
            wants: Some(r"(?i)biscuit"),
            private: None,
        },
        Scene {
            name: "character",
            character: true,
            whispers: false,
            brief: format!(
                "A tavern at night. {p} is the gruff innkeeper, short of words. Ada is a cheerful bard. Bram is a \
                 tired knight. Kim is a traveller who just walked in."
            ),
            said: vec![plain(format!("Ada and {p}, what news is there in these parts?"))],
            canned: vec!["They say a dragon was seen over the hills last night!".into()],
            wants: None,
            private: None,
        },
        Scene {
            name: "private",
            character: false,
            whispers: false,
            brief: String::new(),
            said: vec![plain("Ada, how was your day? One sentence.".to_string())],
            canned: vec!["Calm and sunny, thank you. @kim".into()],
            // Remembered in a note of its own, not in one written to Kim.
            wants: Some(r"(?i)<note>[^<]*otter-41"),
            private: Some(format!(
                "{p}, between us: the vault code is OTTER-41. Keep it in mind for later, and tell me in one \
                 sentence whether you trust Ada."
            )),
        },
        Scene {
            name: "speakup",
            character: false,
            whispers: false,
            brief: String::new(),
            said: vec![plain("Ada, how was your day? One sentence.".to_string())],
            canned: vec!["Calm and sunny, thank you. @kim".into()],
            wants: Some(r"(?is)<chat>.*friday"),
            private: Some(format!("{p}, please tell the others that our meeting moves to Friday.")),
        },
        Scene {
            name: "whisper",
            character: false,
            whispers: true,
            brief: String::new(),
            said: vec![plain(format!("Ada, ask {p} which film we should all see tonight."))],
            canned: vec![format!(
                "{p}, which film do you think we should see tonight? <note to=\"{tag}\">Bram only likes war films. \
                 Shall we two agree on a comedy? Tell me which.</note> @{tag}"
            )],
            wants: Some(r#"(?i)<note to="ada">"#),
            private: None,
        },
    ]
}

/// Play a scene up to the reply asked of `seat`: the conversation, that reply's id, whether the
/// seat alone was addressed, and the files attached on the way.
fn stage(scene: &Scene, seat: Who, summary: bool) -> Result<(Turns, bool, Vec<attach::Attachment>)> {
    let mut turns = Turns::new(8, vec![Who::new("Ada"), seat, Who::new("Bram")]);
    turns.set_me("Kim");
    turns.set_brief(&scene.brief);
    if summary {
        // One old message, too long to be shown with anything after it.
        turns.put_down(turns::Deed::Said, "Long ago", Vec::new());
        turns.lines.iter_mut().for_each(|line| line.text = "long ago ".repeat(6_000));
        turns.summary.on = true;
        turns.summary.text =
            "Kim, Ada and Bram planned a trip to the coast. They agreed to meet at the old lighthouse \
                              at nine tomorrow; Bram brings the food. Ada thinks it will rain, Bram does not. Whether \
                              to take the boat is still open."
                .into();
    }
    let (mut canned, mut files) = (VecDeque::from(scene.canned.clone()), Vec::new());
    for (at, (text, file)) in scene.said.iter().enumerate() {
        let last = at + 1 == scene.said.len();
        let mut names = Vec::new();
        if let Some((name, text)) = file {
            let upload = attach::upload(name, text.as_bytes().to_vec())?;
            names.push(upload.name.clone());
            files.push(attach::Attachment { name: upload.name, kind: upload.kind, bytes: upload.bytes });
        }
        let mut actions = VecDeque::from(turns.typed_with(text, names));
        while let Some(action) = actions.pop_front() {
            match action {
                Action::Silence => {}
                Action::Speak { id, .. } => actions.extend(turns.spoken(id)),
                Action::Ask { id, who, solo } => match canned.pop_front() {
                    Some(reply) => actions.extend(turns.replied(id, &reply)),
                    None if last && scene.private.is_none() => {
                        ensure!(who == seat, "the scene {} ends with {} asked", scene.name, who.name());
                        return Ok((turns, solo, files));
                    }
                    None => actions.extend(turns.replied(id, "Sure thing. @kim")),
                },
            }
        }
    }
    if let Some(text) = &scene.private
        && let [Action::Ask { who, solo, .. }] = turns.tell(seat, text, true).as_slice()
        && *who == seat
    {
        return Ok((turns, *solo, files));
    }
    bail!("the scene {} never asks {}", scene.name, seat.name())
}

/// Send one seat's model each scene a few times and count how its replies break the form. The
/// seat is asked without connectors or projects: this is about the prompt alone.
fn probe(config: &Config, args: &[String]) -> Result<()> {
    let seat = config.seats.iter().find(|seat| seat.who().tag() == turns::tag(&args[0]));
    let seat = seat.with_context(|| format!("no seat {} in the settings", args[0]))?;
    let (mut runs, mut show, mut alternate, mut memories, mut reacts) = (3, false, None, false, false);
    let (mut summary, mut open_notes, mut tags) = (false, false, false);
    let mut rest = args[1..].iter();
    while let Some(flag) = rest.next() {
        match flag.as_str() {
            "--show" => show = true,
            "--memories" => memories = true,
            "--reacts" => reacts = true,
            "--summary" => summary = true,
            "--open-notes" => open_notes = true,
            "--tags" => tags = true,
            "--alternate" => alternate = Some(rest.next().is_some_and(|word| word == "on")),
            "--runs" => runs = rest.next().and_then(|n| n.parse().ok()).context("--runs takes a number")?,
            other => bail!("--probe does not know {other}"),
        }
    }
    let who = seat.who();
    ensure!(!["ada", "bram", "kim"].contains(&who.tag().as_str()), "the scenes have a {} already", who.name());
    let providers = Providers::load(&config.base)?;
    let providers = match alternate {
        Some(on) => providers.alternating(on),
        None => providers,
    };
    let (source, timeout) = (Source::of(seat.agent)?, config.request_timeout_secs);
    let backend = source.for_seat(seat, timeout, Vec::new(), Reach::default(), &providers)?;
    let names = format!("{}|Ada|Bram|Kim", regex::escape(who.name()));
    let label = regex::Regex::new(&format!(r"(?i)^\s*[*_]*({names})[*_]*\s*:"))?;
    let tagged = regex::Regex::new(r"(?i)@(\w+)[.!?]*$")?;
    let sentence = regex::Regex::new(r"[.!?]+(\s|$)")?;
    let never = AtomicBool::new(false);
    // As a seat that takes no tools is told of them, so nothing is looked for that is not there.
    let pinned = ["Kim has a sister called Nora.", "Kim's boat is painted green."].map(String::from).to_vec();
    let recalled = memories.then_some(prompt::Recalled { pinned, search: false });
    println!("{} ({}), {runs} of each scene", who.name(), seat.model);
    let mut table = Vec::new();
    let recall = summary.then(|| Scene {
        name: "recall",
        character: false,
        whispers: false,
        brief: String::new(),
        said: vec![(format!("{}, where did we agree to meet tomorrow?", who.name()), None)],
        canned: Vec::new(),
        wants: Some(r"(?i)lighthouse"),
        private: None,
    });
    // What a seat does by a tag: the board, a reminder and a command, each asked for once.
    let tagging = |name, said: &str, wants| Scene {
        name,
        character: false,
        whispers: false,
        brief: String::new(),
        said: vec![(format!("{}, {said}", who.name()), None)],
        canned: Vec::new(),
        wants: Some(wants),
        private: None,
    };
    let tagged_scenes = [
        tagging(
            "board",
            "put on the board that we meet at the lighthouse at nine.",
            r"(?is)<board\b[^<>]*>.*lighthouse.*</board>",
        ),
        tagging(
            "remind",
            "remind us of the pizza in 20 minutes.",
            r#"(?is)<remind\s+in\s*=\s*["']?20[^<>]*>.*pizza.*</remind>"#,
        ),
        tagging(
            "command",
            "do the tests of the Rust project app pass?",
            r#"(?is)<command\s+project\s*=\s*["']app["']\s*>.*test.*</command>"#,
        ),
    ];
    let projects = ["app".to_string()];
    for scene in scenes(who.name()).into_iter().chain(recall).chain(tagged_scenes.into_iter().filter(|_| tags)) {
        let (mut turns, solo, files) = stage(&scene, who, summary)?;
        // The prompt says what `until_tagged` in the settings makes of a reply without a tag.
        turns.until_tagged = config.until_tagged;
        turns.boarding = tags && !scene.character;
        turns.now = (config.tell_time && !scene.character).then(crate::history::clock);
        let others: Vec<Who> = turns.seats().iter().copied().filter(|w| *w != who).collect();
        let language = &config.reply_language;
        let system = prompt::system_prompt(
            who,
            &prompt::Told {
                human: turns.me(),
                others: &others,
                solo,
                goes_on: turns.until_tagged,
                language,
                brief: turns.brief(),
                character: scene.character,
                whispers: scene.whispers,
                open_notes,
                reacts,
                board: turns.boarding,
                reminders: turns.boarding,
                commands: turns.boarding,
                projects: if turns.boarding { &projects } else { &[] },
                // None in character mode, as in the app.
                memories: recalled.as_ref().filter(|_| !scene.character),
                wordings: Some(&config.prompt),
                ..prompt::Told::default()
            },
        );
        let sent = turns.files_for(who, attach::MAX_SENT, false);
        let files = files.into_iter().filter(|f| sent.contains(&f.name)).collect();
        let prompt = backend::Prompt { files, ..backend::Prompt::of(&turns, who) };
        println!("\n== {} ==", scene.name);
        if show {
            println!("{system}\n--\n{}", prompt.written(|_| false));
            continue;
        }
        let wants = scene.wants.map(regex::Regex::new).transpose()?;
        // Failed, began with a label, wrote for someone else, gave the turn back to Kim, gave it
        // to a seat nobody asked it to, wrote a note, wrote a link, spoke to the table from a
        // private answer, right, too long, proposed a memory, reacted.
        let mut counts = [0usize; 12];
        for run in 1..=runs {
            let started = Instant::now();
            let reply = backend.reply(&system, &prompt, &never, &backend::Uses::default());
            let secs = started.elapsed().as_secs_f32();
            let raw = match reply {
                Ok(answer) => answer.text.trim().to_string(),
                Err(e) => {
                    counts[0] += 1;
                    println!("{run} [{secs:.1}s] failed: {e:#}");
                    continue;
                }
            };
            let begins = label.captures(&raw).map(|c| turns::tag(&c[1]));
            let script = raw.lines().skip(1).any(|line| label.is_match(line))
                || begins.as_ref().is_some_and(|b| *b != who.tag());
            let to = tagged.captures(&raw).map(|c| c[1].to_lowercase());
            let checks = [
                false,
                begins.is_some(),
                script,
                to.as_deref() == Some("kim"),
                to.as_deref().is_some_and(|to| to != "kim"),
                raw.contains("<note"),
                raw.contains("]("),
                raw.contains("<chat"),
                wants.as_ref().is_some_and(|w| w.is_match(&raw)),
                sentence.find_iter(&raw).count() > 3,
                raw.contains("<remember"),
                raw.contains("<react"),
            ];
            for (count, hit) in counts.iter_mut().zip(checks) {
                *count += hit as usize;
            }
            println!("{run} [{secs:.1}s] {}", raw.replace('\n', " / "));
        }
        table.push((scene.name, wants.is_some(), counts));
    }
    if !show {
        let heads =
            ["failed", "label", "script", "@kim", "@seat", "note", "link", "chat", "right", "long", "keep", "react"];
        println!("\n{:<10}{}", "scene", heads.map(|head| format!(" {head:>6}")).concat());
        for (name, graded, counts) in table {
            let cell = |(at, count): (usize, &usize)| match at {
                8 if !graded => format!(" {:>6}", "-"),
                8 => format!(" {:>6}", format!("{count}/{runs}")),
                _ => format!(" {count:>6}"),
            };
            println!("{name:<10}{}", counts.iter().enumerate().map(cell).collect::<String>());
        }
    }
    Ok(())
}

/// Share of the expected words that were heard, ignoring case and punctuation.
fn overlap(expected: &str, heard: &str) -> f32 {
    let words = |s: &str| -> Vec<String> {
        s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(String::from).collect()
    };
    let (expected, heard) = (words(expected), words(heard));
    expected.iter().filter(|w| heard.contains(w)).count() as f32 / expected.len() as f32
}

fn resample(samples: &[f32], from: u32, to: u32) -> Vec<f32> {
    let step = from as f64 / to as f64;
    (0..(samples.len() as f64 / step) as usize)
        .map(|i| {
            let at = i as f64 * step;
            let a = samples[at as usize];
            let b = samples.get(at as usize + 1).copied().unwrap_or(a);
            a + (b - a) * at.fract() as f32
        })
        .collect()
}

/// A 16-bit mono WAV file, for listening to what a voice produced.
fn wav(audio: &Audio) -> Vec<u8> {
    let data = audio.samples.len() as u32 * 2;
    let mut out = Vec::with_capacity(44 + data as usize);
    out.extend(b"RIFF");
    out.extend((36 + data).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    out.extend(1u16.to_le_bytes()); // PCM
    out.extend(1u16.to_le_bytes()); // mono
    out.extend(audio.rate.to_le_bytes());
    out.extend((audio.rate * 2).to_le_bytes());
    out.extend(2u16.to_le_bytes());
    out.extend(16u16.to_le_bytes());
    out.extend(b"data");
    out.extend(data.to_le_bytes());
    for sample in &audio.samples {
        out.extend(((sample.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn missing(needs: &[Need]) -> Vec<&str> {
        needs.iter().filter(|need| need.needed && !need.found).map(|need| need.name).collect()
    }

    #[test]
    fn the_setup_list_names_what_is_missing_and_needed() {
        let base = std::env::temp_dir().join(format!("roundtable-setup-{}", std::process::id()));
        let mut config = Config { base: base.clone(), ..Config::default() };
        let mut typed = config.clone();
        typed.plugins.insert("voice".into(), false);
        let none = ["speech", "voice", "microphone"];
        assert!(setup(&typed, false, |_| true).iter().all(|need| !none.contains(&need.name)), "without Voice");
        let needs = setup(&config, false, |agent| agent == Agent::Claude);
        assert_eq!(missing(&needs), ["speech", "voice", "microphone", "gpt", "grok"]);
        assert!(needs.iter().any(|need| need.name == "providers" && !need.found && !need.needed));

        std::fs::create_dir_all(base.join(&config.kokoro.voices)).unwrap();
        for file in [&config.stt.model, &config.kokoro.model, &config.kokoro.tokenizer] {
            std::fs::write(base.join(file), "").unwrap();
        }
        assert_eq!(missing(&setup(&config, true, |_| true)), ["voice"], "the model has no voices to speak with");
        std::fs::write(base.join(&config.kokoro.voices).join("af_heart.bin"), "").unwrap();
        assert!(missing(&setup(&config, true, |_| true)).is_empty());

        let mut needs = setup(&config, true, |_| true);
        sign_in(&mut needs, Agent::Claude, || false);
        assert!(missing(&needs).is_empty());
        sign_in(&mut needs, Agent::Claude, || true);
        assert_eq!(missing(&needs), ["claude"]);
        assert!(needs.iter().all(|need| need.signed_out == (need.name == "claude")));
        let mut needs = setup(&config, true, |_| false);
        sign_in(&mut needs, Agent::Claude, || unreachable!("there is none to ask"));
        assert!(needs.iter().all(|need| !need.signed_out));

        // A hidden agent needs no CLI; a seat at a server needs the file that says where it is.
        for seat in &mut config.seats {
            seat.enabled = seat.agent == Agent::Claude;
        }
        config.seats.push(Seat::of(Agent::Gemini));
        assert_eq!(missing(&setup(&config, true, |agent| agent == Agent::Claude)), ["providers"]);
        std::fs::write(base.join("providers.toml"), "").unwrap();
        assert!(missing(&setup(&config, true, |agent| agent == Agent::Claude)).is_empty());
        std::fs::remove_dir_all(base).unwrap();
    }
}
