//! Voice Roundtable: Kriss talks with Claude and GPT in one spoken call.
//!
//! This file is the window and the wiring. The rules of the call are in `turns`.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio;
mod backend;
mod check;
mod config;
mod history;
mod markdown;
mod stt;
mod tts;
mod turns;

use backend::{Backend, Cli};
use config::{Config, Connectors};
use eframe::egui;
use history::Summary;
use lucide_icons::Icon;
use markdown::Span;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};
use stt::Heard;
use turns::{Action, Phase, Speaker, Turns, Who};

fn main() -> anyhow::Result<()> {
    let config = Config::load()?;
    let mode = std::env::args().nth(1);
    // `--settings` opens the window with the settings showing; any other argument is a check.
    let settings = mode.as_deref() == Some("--settings");
    if let Some(mode) = mode.filter(|_| !settings) {
        return check::run(&mode, &config, std::env::args().skip(2).collect());
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1040.0, 780.0])
            .with_min_inner_size([560.0, 380.0])
            .with_icon(
                eframe::icon_data::from_png_bytes(include_bytes!("../assets/logo.png")).expect("the logo is a PNG"),
            ),
        ..Default::default()
    };
    eframe::run_native(
        "Voice Roundtable",
        options,
        Box::new(move |cc| {
            let mut app = App::new(config, cc.egui_ctx.clone());
            app.draft = settings.then(|| app.config.clone());
            Ok(Box::new(app))
        }),
    )
    .map_err(|e| anyhow::anyhow!("{e}"))
}

enum Event {
    Mic(Heard),
    Reply {
        id: u64,
        result: Result<String, String>,
    },
    Spoken {
        id: u64,
    },
    VoiceFailed {
        id: u64,
        why: String,
    },
    /// A voice preview ended; `problem` is why it could not be played.
    Previewed {
        id: u64,
        problem: Option<String>,
    },
    /// The voices finished loading; `Some` carries why they could not.
    Voices(Option<String>),
}

/// Work for the voice thread.
enum Voicing {
    Say {
        id: u64,
        who: Who,
        text: String,
        cancel: Arc<AtomicBool>,
    },
    /// Play a sample of a voice being tried out in Settings, even with sound muted.
    Preview {
        id: u64,
        who: Who,
        seat: config::Seat,
        cancel: Arc<AtomicBool>,
    },
    /// Settings changed: load the voices again.
    Reload(Box<Config>),
}

/// A page of the settings window.
#[derive(Clone, Copy, PartialEq)]
enum Page {
    General,
    Appearance,
    Call,
    Listening,
    /// Every model in one list.
    Agents,
    Seat(Who),
}

#[derive(PartialEq)]
enum Mic {
    Loading,
    Waiting,
    Hearing,
    Transcribing,
    Broken,
}

struct App {
    config: Config,
    turns: Turns,
    events: Receiver<Event>,
    send: Sender<Event>,
    ctx: egui::Context,
    /// The CLIs as found at startup; `backends` are these with the current model settings.
    clis: [Result<Cli, String>; 3],
    backends: [Result<Arc<dyn Backend>, String>; 3],
    /// Names of the MCP servers each model may use, indexed like `Who::ALL`.
    connectors: [Vec<String>; 3],
    voicing: Sender<Voicing>,
    listening: Sender<config::Stt>,
    /// Set to abandon the request or speech in flight; replaced after every use.
    cancel: Arc<AtomicBool>,
    /// True during a call. The microphone is only opened while it is.
    live: Arc<AtomicBool>,
    /// Within a call, the microphone thread only listens while this is true.
    mic_open: Arc<AtomicBool>,
    mic_on: bool,
    /// The mic was muted by muting sound, not by hand.
    mic_follows_sound: bool,
    mic: Mic,
    /// Off means replies appear as text only.
    sound_on: Arc<AtomicBool>,
    /// Speaker volume in percent, read by the player as it plays.
    volume: Arc<AtomicU32>,
    voices_ready: bool,
    /// The room keeps ringing briefly after playback; the mic stays shut until then.
    quiet_until: Instant,
    /// Loudness at the microphone, written by the listening thread (the bits of an `f32`).
    mic_level: Arc<AtomicU32>,
    /// `mic_level` eased for drawing: rises at once, falls slowly.
    meter: f32,
    typed: String,
    /// The settings being edited while the settings window is open.
    draft: Option<Config>,
    /// The settings page on show; kept when the window is closed and opened again.
    settings_page: Page,
    /// When the draft last changed, until that change has been applied.
    edited: Option<Instant>,
    /// When the settings were last written, for the confirmation in the settings window.
    settings_saved: Option<Instant>,
    /// The voice preview that is playing, and whose seat it is; the mic stays shut until it ends.
    previewing: Option<(u64, Who)>,
    previews: u64,
    /// Set to stop the preview; replaced for each one.
    preview_cancel: Arc<AtomicBool>,
    /// The saved conversations, newest first.
    history: Vec<Summary>,
    /// The conversation on screen, once it has been given a file.
    current: Option<u64>,
    /// Line count and last line's length when the conversation was last written.
    saved: (usize, usize),
    /// The conversation whose delete button is waiting for a second click.
    deleting: Option<u64>,
}

/// Indexed like `Who::ALL`.
fn backends(clis: &[Result<Cli, String>; 3], config: &Config) -> [Result<Arc<dyn Backend>, String>; 3] {
    Who::ALL.map(|who| {
        let cli = clis[who as usize].clone()?;
        Ok(Arc::new(cli.tuned(&config.seat(who).model, config.request_timeout_secs)) as Arc<dyn Backend>)
    })
}

/// Shown in Settings: version, the commit it was built from, and that commit's date.
const BUILD: &str = concat!(
    "Voice Roundtable ",
    env!("CARGO_PKG_VERSION"),
    " · build ",
    env!("BUILD_COMMIT"),
    " · ",
    env!("BUILD_DATE")
);

impl App {
    fn new(config: Config, ctx: egui::Context) -> App {
        // Lucide icons as a fallback font: its glyphs sit in a private range no text uses.
        ctx.add_font(egui::FontInsert::new(
            "lucide",
            egui::FontData::from_static(lucide_icons::LUCIDE_FONT_BYTES),
            vec![egui::InsertFontFamily {
                family: egui::FontFamily::Proportional,
                priority: egui::FontPriority::Lowest,
            }],
        ));

        let (send, events) = mpsc::channel();
        let live = Arc::new(AtomicBool::new(false));
        let mic_open = Arc::new(AtomicBool::new(false));
        let sound_on = Arc::new(AtomicBool::new(config.sound));
        let volume = Arc::new(AtomicU32::new(config.volume));
        let mic_level = Arc::new(AtomicU32::new(0));

        let (listening, changes) = mpsc::channel();
        ctx.set_zoom_factor(config.zoom as f32 / 100.0);
        let (notify, wake) = (send.clone(), ctx.clone());
        stt::listen(&config, live.clone(), mic_open.clone(), mic_level.clone(), changes, move |heard| {
            let _ = notify.send(Event::Mic(heard));
            wake.request_repaint();
        });

        let (voicing, jobs) = mpsc::channel();
        let (notify, wake, settings, sound, loudness) =
            (send.clone(), ctx.clone(), config.clone(), sound_on.clone(), volume.clone());
        std::thread::spawn(move || {
            speak(settings, jobs, &sound, loudness, |event| {
                let _ = notify.send(event);
                wake.request_repaint();
            })
        });

        let mut turns = Turns::new(config.reply_cap, config.enabled());
        let connectors = Connectors::load(&config.base).unwrap_or_else(|e| {
            turns.note(&format!("Connectors are off: {e:#}"));
            Connectors::default()
        });
        let clis =
            Who::ALL.map(|who| Cli::for_seat(who, &config, connectors.for_seat(who)).map_err(|e| format!("{e:#}")));
        for who in config.enabled() {
            if let Err(problem) = &clis[who as usize] {
                turns.note(&format!("{} cannot join: {problem}", who.name()));
            }
        }
        App {
            history: history::list(&config.path("conversations".as_ref())),
            current: None,
            saved: written(&turns),
            deleting: None,
            edited: None,
            settings_saved: None,
            previewing: None,
            previews: 0,
            preview_cancel: Arc::new(AtomicBool::new(false)),
            live,
            turns,
            events,
            send,
            ctx,
            backends: backends(&clis, &config),
            connectors: Who::ALL.map(|who| clis[who as usize].as_ref().map(Cli::connectors).unwrap_or_default()),
            clis,
            voicing,
            listening,
            cancel: Arc::new(AtomicBool::new(false)),
            mic_open,
            mic_on: config.mic,
            // Both off at start: take it that muting sound muted the mic.
            mic_follows_sound: !config.mic && !config.sound,
            mic: Mic::Loading,
            sound_on,
            volume,
            voices_ready: false,
            quiet_until: Instant::now(),
            mic_level,
            meter: 0.0,
            typed: String::new(),
            draft: None,
            settings_page: Page::General,
            config,
        }
    }

    fn act(&mut self, actions: Vec<Action>) {
        for action in actions {
            match action {
                Action::Silence => {
                    self.cancel.store(true, Ordering::Relaxed);
                    self.cancel = Arc::new(AtomicBool::new(false));
                }
                Action::Ask { id, who, solo } => self.ask(id, who, solo),
                Action::Speak { id, who, text } => {
                    let _ = self.voicing.send(Voicing::Say { id, who, text, cancel: self.cancel.clone() });
                }
            }
        }
    }

    fn ask(&mut self, id: u64, who: Who, solo: bool) {
        let backend = match &self.backends[who as usize] {
            Ok(backend) => backend.clone(),
            Err(why) => {
                let _ = self.send.send(Event::Reply { id, result: Err(why.clone()) });
                return;
            }
        };
        let others: Vec<Who> = self.turns.seats().iter().copied().filter(|w| *w != who).collect();
        let system = backend::system_prompt(
            who,
            &others,
            solo,
            &self.config.reply_language,
            &self.connectors[who as usize],
            &self.config.instructions_for(who),
        );
        let transcript = self.turns.prompt(who);
        let (send, ctx, cancel) = (self.send.clone(), self.ctx.clone(), self.cancel.clone());
        std::thread::spawn(move || {
            let result = backend.reply(&system, &transcript, &cancel).map_err(|e| format!("{e:#}"));
            if !cancel.load(Ordering::Relaxed) {
                let _ = send.send(Event::Reply { id, result });
                ctx.request_repaint();
            }
        });
    }

    fn handle(&mut self, event: Event) {
        match event {
            Event::Reply { id, result: Ok(text) } => {
                let actions = self.turns.replied(id, &text);
                self.act(actions);
            }
            Event::Reply { id, result: Err(why) } | Event::VoiceFailed { id, why } => {
                let actions = self.turns.failed(id, &why);
                self.act(actions);
            }
            Event::Spoken { id } => {
                self.quiet_until = Instant::now() + Duration::from_millis(400);
                let actions = self.turns.spoken(id);
                self.act(actions);
            }
            Event::Previewed { id, problem } => {
                if self.previewing.is_some_and(|(playing, _)| playing == id) {
                    self.hush();
                }
                if let Some(why) = problem {
                    self.turns.note(&format!("Voice preview failed: {why}"));
                }
            }
            Event::Voices(problem) => {
                self.voices_ready = true;
                if let Some(why) = problem {
                    self.turns.note(&format!("No voices, replies will be text only: {why}"));
                }
            }
            Event::Mic(heard) => match heard {
                Heard::Ready | Heard::Nothing => self.mic = Mic::Waiting,
                Heard::Speaking => self.mic = Mic::Hearing,
                Heard::Working => self.mic = Mic::Transcribing,
                Heard::Text(text) => {
                    self.mic = Mic::Waiting;
                    // Checked again here: the mic may have been shut while this was transcribing.
                    if self.mic_open.load(Ordering::Relaxed) {
                        let actions = self.turns.heard(&text);
                        self.act(actions);
                    }
                }
                Heard::Failed(why) => {
                    self.mic = Mic::Broken;
                    self.mic_on = false;
                    self.turns.note(&format!("Microphone unavailable, typing still works: {why}"));
                }
            },
        }
    }

    /// Play a sample of a voice as set up in the settings window, in place of any other preview.
    fn preview(&mut self, who: Who, seat: config::Seat) {
        self.hush();
        self.previews += 1;
        self.previewing = Some((self.previews, who));
        let job = Voicing::Preview { id: self.previews, who, seat, cancel: self.preview_cancel.clone() };
        let _ = self.voicing.send(job);
    }

    /// Stop the voice preview, if one is playing.
    fn hush(&mut self) {
        self.preview_cancel.store(true, Ordering::Relaxed);
        self.preview_cancel = Arc::new(AtomicBool::new(false));
        if self.previewing.take().is_some() {
            self.quiet_until = Instant::now() + Duration::from_millis(400);
        }
    }

    fn folder(&self) -> PathBuf {
        self.config.path("conversations".as_ref())
    }

    fn end_call(&mut self) {
        self.live.store(false, Ordering::Relaxed);
        let actions = self.turns.cut();
        self.act(actions);
    }

    /// Write the conversation to its file if it changed since it was last written.
    fn keep(&mut self) {
        let now = written(&self.turns);
        if now == self.saved {
            return;
        }
        self.saved = now;
        let id = self.current.unwrap_or_else(history::now);
        match history::save(&self.folder(), id, &self.turns.lines) {
            Ok(Some(summary)) => {
                self.current = Some(id);
                match self.history.iter_mut().find(|s| s.id == id) {
                    Some(listed) => *listed = summary,
                    None => self.history.insert(0, summary),
                }
            }
            Ok(None) => {}
            Err(e) => {
                self.turns.note(&format!("This conversation was not saved: {e:#}"));
                self.saved = written(&self.turns);
            }
        }
    }

    /// Start afresh. A call that is running carries on in the new conversation.
    fn new_conversation(&mut self) {
        let actions = self.turns.clear();
        self.act(actions);
        self.current = None;
        self.saved = written(&self.turns);
    }

    /// Show a saved conversation. Any call ends: resuming it takes Start call.
    fn open(&mut self, id: u64) {
        self.end_call();
        match history::load(&self.folder(), id) {
            Ok(lines) => {
                let actions = self.turns.load(lines);
                self.act(actions);
                self.current = Some(id);
            }
            Err(e) => self.turns.note(&format!("{e:#}")),
        }
        self.saved = written(&self.turns);
    }

    fn delete(&mut self, id: u64) {
        if let Err(e) = history::delete(&self.folder(), id) {
            self.turns.note(&format!("{e:#}"));
            return;
        }
        self.history.retain(|s| s.id != id);
        if self.current == Some(id) {
            self.end_call();
            self.new_conversation();
        }
    }

    /// The list of saved conversations down the left side.
    fn sidebar(&mut self, ui: &mut egui::Ui) {
        ui.add_space(6.0);
        ui.vertical_centered_justified(|ui| {
            if ui.button(labelled(Icon::Plus, "New conversation")).clicked() {
                self.new_conversation();
            }
        });
        ui.add_space(6.0);
        let now = history::now();
        let (mut open, mut delete, mut asked) = (None, None, self.deleting);
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            for listed in &self.history {
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if self.deleting == Some(listed.id) {
                            let sure = egui::RichText::new(labelled(Icon::Trash2, "Delete?")).color(MUTED);
                            let button = ui.button(sure);
                            if button.clicked() {
                                delete = Some(listed.id);
                            } else if button.clicked_elsewhere() {
                                asked = None;
                            }
                        } else if ui.button(Icon::Trash2.unicode().to_string()).on_hover_text("Delete").clicked() {
                            asked = Some(listed.id);
                        }
                        ui.with_layout(egui::Layout::top_down_justified(egui::Align::LEFT), |ui| {
                            let selected = self.current == Some(listed.id);
                            let row = egui::Button::selectable(selected, listed.title.as_str()).truncate();
                            if ui.add(row).on_hover_text(history::age(listed.id, now)).clicked() && !selected {
                                open = Some(listed.id);
                            }
                        });
                    });
                });
            }
            if self.history.is_empty() {
                ui.weak("Conversations are kept here.");
            }
        });
        self.deleting = asked;
        if let Some(id) = delete {
            self.deleting = None;
            self.delete(id);
        } else if let Some(id) = open {
            self.open(id);
        }
    }

    /// Put edited settings into effect and write them to `roundtable.toml`.
    fn apply(&mut self, mut new: Config) {
        self.edited = None;
        new.reply_cap = new.reply_cap.clamp(1, config::MAX_REPLY_CAP);
        self.ctx.set_zoom_factor(new.zoom as f32 / 100.0);
        new.stt.languages.retain(|l| !l.is_empty());
        // The switches may have moved while the settings were open.
        (new.mic, new.sound) = (self.config.mic, self.config.sound);
        let old = std::mem::replace(&mut self.config, new);
        let seats = self.config.enabled();
        for who in seats.iter().filter(|who| !old.seat(**who).enabled) {
            if let Err(problem) = &self.clis[*who as usize] {
                self.turns.note(&format!("{} cannot join: {problem}", who.name()));
            }
        }
        let actions = self.turns.set_seats(seats);
        self.act(actions);
        let new = &self.config;
        self.turns.cap = new.reply_cap;
        self.backends = backends(&self.clis, new);
        if new.stt != old.stt {
            let _ = self.listening.send(new.stt.clone());
        }
        // Only what the voices are made from: new instructions do not load them again.
        let voiced = |c: &Config| {
            (
                Who::ALL.map(|who| c.seat(who)).map(|s| (s.enabled, s.engine.clone(), s.voice.clone(), s.speed)),
                c.kokoro.clone(),
            )
        };
        if voiced(new) != voiced(&old) {
            self.voices_ready = false;
            let _ = self.voicing.send(Voicing::Reload(Box::new(new.clone())));
        }
        match new.save() {
            Ok(()) => self.settings_saved = Some(Instant::now()),
            Err(e) => {
                self.settings_saved = None;
                self.turns.note(&format!("Settings are in effect but were not saved: {e:#}"));
            }
        }
    }

    /// Keep the mic and sound switches in `roundtable.toml` for next time.
    fn remember_switches(&mut self) {
        self.config.mic = self.mic_on;
        self.config.sound = self.sound_on.load(Ordering::Relaxed);
        if let Err(e) = self.config.save() {
            self.turns.note(&format!("Mute switches were not saved: {e:#}"));
        }
    }

    /// Why the models stopped talking, if they did since Kriss last spoke.
    fn ended(&self) -> Option<String> {
        if self.turns.capped() {
            Some("Reply cap reached · your turn".into())
        } else {
            self.turns.handed_back().map(|who| format!("{} handed back to you", who.name()))
        }
    }

    fn status(&self) -> String {
        match self.turns.phase() {
            Phase::Thinking(who) => format!("{} is thinking…", who.name()),
            Phase::Speaking(who) => format!("{} is speaking · Esc cuts them off", who.name()),
            Phase::Idle if self.turns.seats().is_empty() => "No models enabled · see Settings".into(),
            Phase::Idle if !self.voices_ready => "Loading voices…".into(),
            Phase::Idle if !self.live.load(Ordering::Relaxed) && self.ended().is_some() => {
                format!("{} · not in a call, type below", self.ended().unwrap_or_default())
            }
            Phase::Idle if !self.live.load(Ordering::Relaxed) => match self.mic {
                Mic::Loading => "Not in a call · loading speech recognition…".into(),
                Mic::Broken => "Not in a call · mic unavailable, type below".into(),
                _ => "Not in a call · Start call to talk, or type below".into(),
            },
            Phase::Idle => {
                let turn = self.ended().unwrap_or_else(|| "Your turn".into());
                let mic = match self.mic {
                    Mic::Loading => "loading speech recognition…",
                    Mic::Broken => "mic unavailable, type below",
                    _ if !self.mic_on => "mic muted, type below",
                    Mic::Hearing => "hearing you…",
                    Mic::Transcribing => "transcribing…",
                    Mic::Waiting => "listening",
                };
                format!("{turn} · {mic}")
            }
        }
    }

    /// Five bars that move with whoever is talking: Kriss's voice at the microphone, or the
    /// assistant that has the floor.
    fn activity(&mut self, ui: &mut egui::Ui) {
        const BARS: [f32; 5] = [0.55, 0.8, 1.0, 0.8, 0.55];
        let time = ui.input(|i| i.time) as f32;
        let open = self.mic_open.load(Ordering::Relaxed);
        // Full height at eight times the level that counts as sound; the square root keeps
        // quiet speech visible.
        let loudness = f32::from_bits(self.mic_level.load(Ordering::Relaxed));
        let level = (loudness / (self.config.stt.threshold * 8.0)).min(1.0).sqrt();
        self.meter = if open { level.max(self.meter * 0.85) } else { 0.0 };

        let idle = ui.visuals().weak_text_color();
        let (colour, moving, height): (_, bool, f32) = match self.turns.phase() {
            Phase::Speaking(who) if self.sound_on.load(Ordering::Relaxed) => {
                (rgb(self.config.seat(who).colour), true, 0.75)
            }
            Phase::Speaking(who) | Phase::Thinking(who) => (rgb(self.config.seat(who).colour), true, 0.2),
            Phase::Idle if !open => (if self.mic_on { idle } else { MUTED }, false, 0.0),
            Phase::Idle => match self.mic {
                Mic::Hearing => (egui::Color32::from_rgb(90, 170, 255), true, self.meter.max(0.35)),
                Mic::Transcribing => (egui::Color32::from_rgb(90, 170, 255), true, 0.2),
                _ => (idle, false, self.meter * 0.5),
            },
        };

        let (rect, _) = ui.allocate_exact_size(egui::vec2(42.0, 22.0), egui::Sense::hover());
        for (i, weight) in BARS.iter().enumerate() {
            let wobble = if moving { 0.65 + 0.35 * (time * 9.0 + i as f32 * 1.7).sin() } else { 1.0 };
            let tall = 4.0 + (rect.height() - 4.0) * (height * weight * wobble).clamp(0.0, 1.0);
            let centre = egui::pos2(rect.left() + 3.0 + i as f32 * 8.0, rect.center().y);
            ui.painter().rect_filled(egui::Rect::from_center_size(centre, egui::vec2(4.0, tall)), 2.0, colour);
        }
        if open || moving {
            ui.ctx().request_repaint_after(Duration::from_millis(33));
        }
    }

    fn bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if self.live.load(Ordering::Relaxed) {
                let end = egui::RichText::new(labelled(Icon::PhoneOff, "End call")).color(MUTED);
                if ui.button(end).on_hover_text("Stop listening").clicked() {
                    self.end_call();
                }
            } else if ui
                .add_enabled(self.mic != Mic::Broken, egui::Button::new(labelled(Icon::Phone, "Start call")))
                .on_hover_text("Open the microphone")
                .clicked()
            {
                self.live.store(true, Ordering::Relaxed);
            }
            ui.separator();

            let label = switch(self.mic_on, (Icon::Mic, "Mic"), (Icon::MicOff, "Mic muted"));
            ui.add_enabled_ui(self.mic != Mic::Broken, |ui| {
                if ui.toggle_value(&mut self.mic_on, label).on_hover_text("Mute or unmute the microphone").changed() {
                    self.mic_follows_sound = false;
                    self.remember_switches();
                }
            });

            let mut sound = self.sound_on.load(Ordering::Relaxed);
            let label = switch(sound, (Icon::Volume2, "Sound"), (Icon::VolumeX, "Sound muted"));
            let hint = "Muted: replies appear as text only, and the microphone is muted too";
            if ui.toggle_value(&mut sound, label).on_hover_text(hint).changed() {
                self.sound_on.store(sound, Ordering::Relaxed);
                // Muting sound mutes the mic with it; sound coming back unmutes the mic only
                // if that is what muted it.
                if !sound && self.mic_on {
                    self.mic_on = false;
                    self.mic_follows_sound = true;
                } else if sound && self.mic_follows_sound {
                    self.mic_on = self.mic != Mic::Broken;
                    self.mic_follows_sound = false;
                }
                self.remember_switches();
            }

            ui.separator();
            let busy = self.turns.phase() != Phase::Idle;
            if ui
                .add_enabled(busy, egui::Button::new(labelled(Icon::OctagonX, "Cut off")))
                .on_hover_text("Esc")
                .clicked()
            {
                let actions = self.turns.cut();
                self.act(actions);
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button(labelled(Icon::Settings, "Settings")).clicked() && self.draft.is_none() {
                    self.draft = Some(self.config.clone());
                }
            });
        });
    }

    fn settings(&mut self, ui: &egui::Ui) {
        let Some(mut draft) = self.draft.take() else { return };
        let before = draft.clone();
        let voices = self.config.voices();
        let (mut open, mut close) = (true, false);
        // The confirmation stays for a moment after a save, then fades.
        let saved = self.settings_saved.map(|at| at.elapsed()).filter(|age| *age < SAVED_SHOWN);
        let mut preview = None;
        let mut stop_preview = false;
        let previewing = self.previewing.map(|(_, who)| who);
        // A preview waits its turn behind a reply being spoken, so it is only offered in between.
        let quiet = self.turns.phase() == Phase::Idle;
        egui::Window::new(labelled(Icon::Settings, "Settings"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .min_width(620.0)
            .max_width(620.0)
            .show(ui.ctx(), |ui| {
                // Every page gets the same height, so the window keeps its size between pages.
                let room = (ui.ctx().content_rect().height() - 190.0).clamp(120.0, 340.0);
                let body = egui::vec2(ui.available_width(), room);
                ui.allocate_ui_with_layout(body, egui::Layout::left_to_right(egui::Align::Min), |ui| {
                    ui.set_height(room);
                    // The nav buttons fill its width.
                    ui.allocate_ui_with_layout(
                        egui::vec2(130.0, 0.0),
                        egui::Layout::top_down_justified(egui::Align::LEFT),
                        |ui| {
                            ui.set_width(130.0);
                            let page = &mut self.settings_page;
                            ui.label(egui::RichText::new("App").small().weak());
                            ui.selectable_value(page, Page::General, labelled(Icon::SlidersHorizontal, "General"));
                            ui.selectable_value(page, Page::Appearance, labelled(Icon::Palette, "Appearance"));
                            ui.selectable_value(page, Page::Call, labelled(Icon::Phone, "Call"));
                            ui.selectable_value(page, Page::Listening, labelled(Icon::Mic, "Listening"));
                            ui.add_space(10.0);
                            ui.label(egui::RichText::new("Agents").small().weak());
                            ui.selectable_value(page, Page::Agents, labelled(Icon::Users, "Overview"));
                            for who in Who::ALL {
                                let name = if draft.seat(who).enabled {
                                    egui::RichText::new(labelled(Icon::Bot, who.name()))
                                        .color(rgb(draft.seat(who).colour))
                                } else {
                                    egui::RichText::new(labelled(Icon::BotOff, &format!("{} · off", who.name()))).weak()
                                };
                                ui.selectable_value(page, Page::Seat(who), name);
                            }
                        },
                    );
                    ui.separator();
                    ui.vertical(|ui| {
                        let page = self.settings_page;
                        egui::ScrollArea::vertical().max_height(room).show(ui, |ui| match page {
                            Page::Call => {
                                ui.heading("Call");
                                egui::Grid::new("call").num_columns(2).spacing([16.0, 8.0]).show(ui, |ui| {
                                    ui.label("Reply cap").on_hover_text("Most model replies after one thing you say.");
                                    ui.add(
                                        egui::Slider::new(&mut draft.reply_cap, 1..=config::MAX_REPLY_CAP)
                                            .logarithmic(true),
                                    );
                                    ui.end_row();
                                    ui.label("Give up on a reply after");
                                    ui.add(egui::Slider::new(&mut draft.request_timeout_secs, 10..=180).suffix(" s"));
                                    ui.end_row();
                                });
                            }
                            Page::Appearance => {
                                ui.heading("Appearance");
                                egui::Grid::new("appearance").num_columns(2).spacing([16.0, 8.0]).show(ui, |ui| {
                                    ui.label("Size").on_hover_text("Text and controls. Changes when you let go.");
                                    ui.add(egui::Slider::new(&mut draft.zoom, config::ZOOM).step_by(5.0).suffix("%"));
                                    ui.end_row();
                                    ui.label("Your colour").on_hover_text("Your name, and @kriss in a message.");
                                    ui.color_edit_button_srgb(&mut draft.colour);
                                    ui.end_row();
                                    ui.label("Messages");
                                    ui.checkbox(&mut draft.colour_messages, "Colour the whole message")
                                        .on_hover_text("Off colours only the name.");
                                    ui.end_row();
                                });
                            }
                            Page::Agents => {
                                ui.heading("Agents");
                                let on = draft.enabled().len();
                                ui.label(
                                    egui::RichText::new(format!("{on} of {} take part in the call", Who::ALL.len()))
                                        .weak(),
                                );
                                ui.add_space(6.0);
                                egui::Grid::new("agents").num_columns(4).spacing([16.0, 8.0]).show(ui, |ui| {
                                    for who in Who::ALL {
                                        let seat = draft.seat_mut(who);
                                        let name = egui::RichText::new(labelled(
                                            if seat.enabled { Icon::Bot } else { Icon::BotOff },
                                            who.name(),
                                        ));
                                        let name =
                                            if seat.enabled { name.color(rgb(seat.colour)) } else { name.weak() };
                                        ui.checkbox(&mut seat.enabled, name)
                                            .on_hover_text("Whether this model takes part in the call");
                                        if seat.enabled {
                                            ui.label(egui::RichText::new("On").color(SAVED));
                                            ui.label(voice_label(&seat.voice));
                                        } else {
                                            ui.label(egui::RichText::new("Off").color(MUTED));
                                            ui.label(egui::RichText::new("Not in the call").weak());
                                        }
                                        if ui
                                            .button(labelled(Icon::Settings, "Settings"))
                                            .on_hover_text(format!("Voice, speed and model for {}", who.name()))
                                            .clicked()
                                        {
                                            self.settings_page = Page::Seat(who);
                                        }
                                        ui.end_row();
                                    }
                                });
                            }
                            Page::General => {
                                ui.heading("General");
                                egui::Grid::new("general").num_columns(2).spacing([16.0, 8.0]).show(ui, |ui| {
                                    ui.label("Volume");
                                    ui.add(egui::Slider::new(&mut draft.volume, 0..=100).suffix("%"));
                                    ui.end_row();
                                    ui.label("Reply language");
                                    ui.text_edit_singleline(&mut draft.reply_language)
                                        .on_hover_text("The Kokoro voices only speak English well.");
                                    ui.end_row();
                                    ui.label("Instructions").on_hover_text("Added to what every model is told.");
                                    ui.add(
                                        egui::TextEdit::multiline(&mut draft.instructions)
                                            .desired_width(f32::INFINITY)
                                            .desired_rows(3)
                                            .hint_text("Such as: keep it brief, or who you are"),
                                    );
                                    ui.end_row();
                                });
                            }
                            Page::Seat(who) => {
                                // As asked when Kriss names nobody; naming one model changes the tag rule.
                                let others: Vec<Who> = draft.enabled().into_iter().filter(|w| *w != who).collect();
                                let told = backend::system_prompt(
                                    who,
                                    &others,
                                    false,
                                    &draft.reply_language,
                                    &self.connectors[who as usize],
                                    &draft.instructions_for(who),
                                );
                                let seat = draft.seat_mut(who);
                                let name = egui::RichText::new(who.name()).heading();
                                let name = if seat.enabled { name.color(rgb(seat.colour)) } else { name };
                                ui.horizontal(|ui| {
                                    ui.checkbox(&mut seat.enabled, name)
                                        .on_hover_text("Whether this model takes part in the call");
                                    if seat.enabled {
                                        ui.label(egui::RichText::new("On").color(SAVED));
                                    } else {
                                        ui.label(egui::RichText::new("Off · not in the call").color(MUTED));
                                    }
                                });
                                ui.add_enabled_ui(seat.enabled, |ui| {
                                    egui::Grid::new(who.name()).num_columns(2).spacing([16.0, 8.0]).show(ui, |ui| {
                                        ui.label("Voice");
                                        ui.horizontal(|ui| {
                                            egui::ComboBox::from_id_salt((who.name(), "voice"))
                                                .selected_text(voice_label(&seat.voice))
                                                .show_ui(ui, |ui| {
                                                    for voice in &voices {
                                                        ui.selectable_value(
                                                            &mut seat.voice,
                                                            voice.clone(),
                                                            voice_label(voice),
                                                        );
                                                    }
                                                });
                                            if previewing == Some(who) {
                                                if ui
                                                    .button(Icon::Square.unicode().to_string())
                                                    .on_hover_text("Stop the preview")
                                                    .clicked()
                                                {
                                                    stop_preview = true;
                                                }
                                            } else if ui
                                                .add_enabled(quiet, egui::Button::new(Icon::Play.unicode().to_string()))
                                                .on_hover_text("Hear this voice at this speed")
                                                .clicked()
                                            {
                                                preview = Some((who, seat.clone()));
                                            }
                                        });
                                        ui.end_row();
                                        ui.label("Speed");
                                        ui.add(
                                            egui::Slider::new(&mut seat.speed, 0.7..=1.5)
                                                .step_by(0.05)
                                                .fixed_decimals(2)
                                                .suffix("×"),
                                        );
                                        ui.end_row();
                                        ui.label("Model");
                                        ui.add(
                                            egui::TextEdit::singleline(&mut seat.model)
                                                .desired_width(f32::INFINITY)
                                                .hint_text("the CLI's default"),
                                        );
                                        ui.end_row();
                                        ui.label("Colour").on_hover_text("Its name, and its tag in a message.");
                                        ui.color_edit_button_srgb(&mut seat.colour);
                                        ui.end_row();
                                        ui.label("Instructions")
                                            .on_hover_text("For this model alone, after the ones under General.");
                                        ui.add(
                                            egui::TextEdit::multiline(&mut seat.instructions)
                                                .desired_width(f32::INFINITY)
                                                .desired_rows(3)
                                                .hint_text("Such as: play the sceptic, or be the funny one"),
                                        );
                                        ui.end_row();
                                    });
                                });
                                ui.add_space(6.0);
                                egui::CollapsingHeader::new(format!("What {} is told", who.name()))
                                    .id_salt((who.name(), "told"))
                                    .show(ui, |ui| {
                                        ui.label(
                                            egui::RichText::new(
                                                "Built in, with your instructions at the end. Naming one model \
                                                 changes the sentence about tags.",
                                            )
                                            .small()
                                            .weak(),
                                        );
                                        ui.add(egui::Label::new(told).wrap().selectable(true));
                                    });
                            }
                            Page::Listening => {
                                ui.heading("Listening");
                                egui::Grid::new("listening").num_columns(2).spacing([16.0, 8.0]).show(ui, |ui| {
                                    ui.label("Languages you speak");
                                    let mut languages = draft.stt.languages.join(", ");
                                    if ui
                                        .text_edit_singleline(&mut languages)
                                        .on_hover_text("Codes such as en, no")
                                        .changed()
                                    {
                                        draft.stt.languages =
                                            languages.split(',').map(|l| l.trim().to_lowercase()).collect();
                                    }
                                    ui.end_row();
                                    ui.label("Pause that ends your turn");
                                    ui.add(
                                        egui::Slider::new(&mut draft.stt.silence_ms, 400..=2500)
                                            .step_by(50.0)
                                            .suffix(" ms"),
                                    );
                                    ui.end_row();
                                    ui.label("Mic threshold")
                                        .on_hover_text("Raise if background noise keeps opening the mic.");
                                    ui.add(egui::Slider::new(&mut draft.stt.threshold, 0.003..=0.08).logarithmic(true));
                                    ui.end_row();
                                });
                            }
                        });
                    });
                });

                ui.add_space(12.0);
                let anyone = !draft.enabled().is_empty();
                ui.horizontal(|ui| {
                    close = ui.button("Close").clicked();
                    if ui.button("Defaults").clicked() {
                        draft = Config { base: draft.base.clone(), ..Config::default() };
                    }
                    if !anyone {
                        ui.label(egui::RichText::new("Enable at least one model").color(MUTED));
                    } else if let Some(age) = saved {
                        let left = (SAVED_SHOWN - age).as_secs_f32();
                        ui.label(
                            egui::RichText::new(labelled(Icon::Check, "Saved"))
                                .color(SAVED.gamma_multiply(left.min(1.0))),
                        );
                        ui.ctx().request_repaint_after(Duration::from_millis(33));
                    }
                });
                ui.add_space(6.0);
                ui.label(egui::RichText::new(BUILD).small().weak());
            });
        if draft != before {
            self.edited = Some(Instant::now());
        }
        // Changes are saved once they have settled, so a slider being dragged or a name being
        // typed is not applied at every step. Settings with nobody enabled are never applied.
        let anyone = !draft.enabled().is_empty();
        let closing = !open || close;
        if let Some(waited) = self.edited.map(|at| at.elapsed()).filter(|_| anyone) {
            // Not while a slider is held: a new size would move it under the pointer.
            let held = ui.input(|i| i.pointer.any_down());
            if closing || (waited >= SETTLE && !held) {
                self.apply(draft.clone());
            } else {
                ui.ctx().request_repaint_after(SETTLE.saturating_sub(waited));
            }
        }
        if closing {
            self.hush();
            self.edited = None;
            self.settings_saved = None;
        } else {
            self.draft = Some(draft);
            if stop_preview {
                self.hush();
            }
            if let Some((who, seat)) = preview {
                self.preview(who, seat);
            }
        }
        // Volume is heard while the slider moves, before the change is saved.
        let volume = self.draft.as_ref().map_or(self.config.volume, |draft| draft.volume);
        self.volume.store(volume, Ordering::Relaxed);
    }
}

/// What `App::saved` compares: changes whenever a line is added or cut off.
fn written(turns: &Turns) -> (usize, usize) {
    (turns.lines.len(), turns.lines.last().map_or(0, |line| line.text.len()))
}

fn rgb([r, g, b]: [u8; 3]) -> egui::Color32 {
    egui::Color32::from_rgb(r, g, b)
}

/// The label of an on/off button: red while it is off.
fn switch(on: bool, when_on: (Icon, &str), when_off: (Icon, &str)) -> egui::RichText {
    let (icon, text) = if on { when_on } else { when_off };
    let label = egui::RichText::new(labelled(icon, text));
    if on { label } else { label.color(MUTED) }
}

const MUTED: egui::Color32 = egui::Color32::from_rgb(240, 84, 84);
const SAVED: egui::Color32 = egui::Color32::from_rgb(88, 196, 120);
/// How long an edited setting is left alone before it is applied and saved.
const SETTLE: Duration = Duration::from_millis(500);
/// How long the settings window says "Saved".
const SAVED_SHOWN: Duration = Duration::from_millis(2500);

/// An icon followed by its label.
fn labelled(icon: Icon, text: &str) -> String {
    format!("{}  {text}", icon.unicode())
}

/// "bf_emma" as "Emma · British female", pink for a female voice and blue for a male one.
fn voice_label(voice: &str) -> egui::RichText {
    let plain = || egui::RichText::new(voice);
    let Some((kind, name)) = voice.split_once('_') else { return plain() };
    let accent = match kind.chars().next() {
        Some('a') => "American",
        Some('b') => "British",
        _ => return plain(),
    };
    let (gender, colour) = match kind.chars().nth(1) {
        Some('f') => ("female", egui::Color32::from_rgb(244, 143, 177)),
        Some('m') => ("male", egui::Color32::from_rgb(100, 170, 255)),
        _ => return plain(),
    };
    let mut name = name.to_string();
    name[..1].make_ascii_uppercase();
    egui::RichText::new(format!("{name} · {accent} {gender}")).color(colour)
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        while let Ok(event) = self.events.try_recv() {
            self.handle(event);
        }
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            if self.draft.is_some() {
                self.draft = None;
                self.hush();
            } else {
                let actions = self.turns.cut();
                self.act(actions);
            }
        }

        self.keep();

        egui::Panel::top("bar").show(ui, |ui| {
            ui.add_space(6.0);
            self.bar(ui);
            ui.add_space(6.0);
        });

        egui::Panel::bottom("entry").show(ui, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                self.activity(ui);
                ui.label(egui::RichText::new(self.status()).strong());
            });
            ui.add_space(2.0);
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Max), |ui| {
                // Enter sends; with Shift it reaches the field and makes a new line.
                let id = ui.make_persistent_id("typed");
                let entered = ui.memory(|m| m.has_focus(id))
                    && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
                let field = ui.add(
                    egui::TextEdit::multiline(&mut self.typed)
                        .id(id)
                        .desired_rows(2)
                        .desired_width(ui.available_width() - 84.0)
                        .hint_text("Type instead of talking · Enter to send, Shift+Enter for a new line"),
                );
                let send = ui.button(labelled(Icon::SendHorizontal, "Send"));
                if (entered || send.clicked()) && !self.typed.trim().is_empty() {
                    let text = std::mem::take(&mut self.typed);
                    let actions = self.turns.heard(&text);
                    self.act(actions);
                    field.request_focus();
                }
            });
            ui.add_space(6.0);
        });

        egui::Panel::left("history").default_size(230.0).size_range(150.0..=420.0).show(ui, |ui| self.sidebar(ui));

        egui::CentralPanel::default().show(ui, |ui| {
            if self.turns.lines.is_empty() && !self.live.load(Ordering::Relaxed) && self.mic != Mic::Broken {
                ui.add_space(ui.available_height() * 0.4);
                ui.vertical_centered(|ui| {
                    let start = egui::RichText::new(labelled(Icon::Phone, "Start call")).size(22.0);
                    if ui.add_enabled(self.mic != Mic::Loading, egui::Button::new(start)).clicked() {
                        self.live.store(true, Ordering::Relaxed);
                    }
                });
                return;
            }
            egui::ScrollArea::vertical().auto_shrink(false).stick_to_bottom(true).show(ui, |ui| {
                let whole = self.config.colour_messages;
                for line in &self.turns.lines {
                    let (name, colour) = match line.speaker {
                        Speaker::Kriss => ("Kriss".to_string(), rgb(self.config.colour)),
                        Speaker::Model(who) => (who.name().to_string(), rgb(self.config.seat(who).colour)),
                        Speaker::Note => (String::new(), ui.visuals().warn_fg_color),
                        Speaker::Aside { from, to } if from == to => {
                            (format!("{} notes", from.name()), ui.visuals().weak_text_color())
                        }
                        Speaker::Aside { from, to } => {
                            (format!("{} notes for {}", from.name(), to.name()), ui.visuals().weak_text_color())
                        }
                    };
                    ui.horizontal_wrapped(|ui| {
                        // The pieces of a message join up; the spaces are in the text.
                        ui.spacing_mut().item_spacing.x = 0.0;
                        if !name.is_empty() {
                            ui.label(egui::RichText::new(format!("{name}:  ")).color(colour).strong());
                        }
                        // A speaker's colour is for the name alone, unless the setting says otherwise.
                        let colour = match line.speaker {
                            Speaker::Kriss | Speaker::Model(_) if !whole => ui.visuals().strong_text_color(),
                            _ => colour,
                        };
                        // The app's own messages carry error text and paths: shown as they are.
                        if line.speaker == Speaker::Note {
                            ui.label(egui::RichText::new(&line.text).color(colour));
                            return;
                        }
                        for span in markdown::spans(&line.text) {
                            let plain = |text: String| egui::RichText::new(text).color(colour);
                            match span {
                                Span::Text(text) => ui.label(plain(text)),
                                Span::Bold(text) => ui.label(plain(text).strong()),
                                Span::Italic(text) => ui.label(plain(text).italics()),
                                Span::Code(text) => ui.label(plain(text).code()),
                                Span::Link { label, url } => ui.hyperlink_to(label, url),
                                // A tag takes the colour of whoever it names.
                                Span::Tag(name) => {
                                    let tagged = match Who::ALL.iter().find(|w| w.tag().eq_ignore_ascii_case(&name)) {
                                        Some(who) => Some(self.config.seat(*who).colour),
                                        None if name.eq_ignore_ascii_case("kriss") => Some(self.config.colour),
                                        None => None,
                                    };
                                    let tag = plain(format!("@{name}"));
                                    ui.label(match tagged {
                                        Some(colour) => tag.color(rgb(colour)).strong(),
                                        None => tag,
                                    })
                                }
                            };
                        }
                        // The tag a reply ended on was taken out of its text: shown here instead.
                        if let Some(to) = line.to {
                            let tag = egui::RichText::new(format!(" @{}", to.tag()));
                            ui.label(tag.color(rgb(self.config.seat(to).colour)).strong());
                        }
                    });
                    ui.add_space(6.0);
                }
            });
        });

        self.settings(ui);

        // The mic is shut while an assistant speaks and for a moment after, so they never
        // hear themselves. It stays open while one is thinking so Kriss can keep talking.
        let now = Instant::now();
        let speaking = matches!(self.turns.phase(), Phase::Speaking(_));
        let live = self.live.load(Ordering::Relaxed);
        let clear = !speaking && self.previewing.is_none() && now >= self.quiet_until;
        self.mic_open.store(live && self.mic_on && clear, Ordering::Relaxed);
        if now < self.quiet_until {
            ui.ctx().request_repaint_after(self.quiet_until - now);
        }
    }
}

/// The voice thread: synthesises one sentence at a time and plays it, so speech starts before
/// the whole reply is ready and can be dropped between sentences. With sound muted a reply
/// counts as spoken at once.
fn speak(
    mut config: Config,
    jobs: Receiver<Voicing>,
    sound_on: &AtomicBool,
    volume: Arc<AtomicU32>,
    report: impl Fn(Event),
) {
    let mut engines = tts::Engines::default();
    let load = |engines: &mut tts::Engines, config: &Config| {
        let voices = engines.voices(config);
        report(Event::Voices(voices.as_ref().err().map(|e| format!("{e:#}"))));
        voices
    };
    let mut voices = load(&mut engines, &config);
    let player = audio::Player::open(volume);
    for job in jobs {
        match job {
            Voicing::Reload(new) => {
                if new.kokoro != config.kokoro {
                    engines = tts::Engines::default();
                }
                config = *new;
                voices = load(&mut engines, &config);
            }
            Voicing::Preview { id, who, seat, cancel } => {
                let text = format!("Hello Kriss, this is {}. This is how I sound.", who.name());
                let stop = || cancel.load(Ordering::Relaxed);
                let problem = match (engines.voice(&config, &seat), &player) {
                    _ if stop() => None,
                    (Ok(mut voice), Ok(player)) => play(voice.as_mut(), player, &text, &stop),
                    (Err(e), _) => Some(format!("{e:#}")),
                    (_, Err(e)) => Some(format!("no speaker ({e:#})")),
                };
                report(Event::Previewed { id, problem });
            }
            Voicing::Say { id, who, text, cancel } => {
                let stop = || cancel.load(Ordering::Relaxed) || !sound_on.load(Ordering::Relaxed);
                let mut failure = None;
                if !stop() {
                    let voice =
                        voices.as_mut().map(|all| all.iter_mut().find(|(seat, _)| *seat == who).map(|(_, v)| v));
                    failure = match (voice, &player) {
                        (Ok(None), _) => Some("it has no voice loaded".to_string()),
                        (Ok(Some(voice)), Ok(player)) => play(voice.as_mut(), player, &text, &stop),
                        (Err(e), _) => Some(format!("no voice ({e:#})")),
                        (_, Err(e)) => Some(format!("no speaker ({e:#})")),
                    };
                }
                if cancel.load(Ordering::Relaxed) {
                    continue;
                }
                report(match failure {
                    Some(why) => Event::VoiceFailed { id, why },
                    None => Event::Spoken { id },
                });
            }
        }
    }
}

/// Speaks `text` and waits for it to finish playing, or for `stop`. Returns why it could not.
fn play(voice: &mut dyn tts::Voice, player: &audio::Player, text: &str, stop: &dyn Fn() -> bool) -> Option<String> {
    let mut failure = None;
    for sentence in tts::sentences(text) {
        if stop() {
            break;
        }
        match voice.say(&sentence) {
            Ok(audio) if !stop() => player.play(&audio),
            Ok(_) => {}
            Err(e) => {
                failure = Some(format!("voice: {e:#}"));
                break;
            }
        }
    }
    while !stop() && !player.idle() {
        std::thread::sleep(Duration::from_millis(20));
    }
    player.stop();
    failure
}
