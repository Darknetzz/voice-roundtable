//! Voice Roundtable: Kriss talks with Claude and GPT in one spoken call.
//!
//! This file is the window and the wiring. The rules of the call are in `turns`.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio;
mod backend;
mod check;
mod config;
mod stt;
mod tts;
mod turns;

use backend::{Backend, Cli};
use config::Config;
use eframe::egui;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};
use stt::Heard;
use turns::{Action, Phase, Speaker, Turns, Who};

fn main() -> anyhow::Result<()> {
    let config = Config::load()?;
    if let Some(mode) = std::env::args().nth(1) {
        return check::run(&mode, &config, std::env::args().skip(2).collect());
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([820.0, 620.0]).with_min_inner_size([560.0, 380.0]),
        ..Default::default()
    };
    eframe::run_native("Voice Roundtable", options, Box::new(|cc| Ok(Box::new(App::new(config, cc.egui_ctx.clone())))))
        .map_err(|e| anyhow::anyhow!("{e}"))
}

enum Event {
    Mic(Heard),
    Reply { id: u64, result: Result<String, String> },
    Spoken { id: u64 },
    VoiceFailed { id: u64, why: String },
    VoicesReady,
}

struct Speech {
    id: u64,
    who: Who,
    text: String,
    cancel: Arc<AtomicBool>,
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
    claude: Result<Arc<dyn Backend>, String>,
    gpt: Result<Arc<dyn Backend>, String>,
    speech: Sender<Speech>,
    /// Set to abandon the request or speech in flight; replaced after every use.
    cancel: Arc<AtomicBool>,
    /// The microphone thread only listens while this is true.
    mic_open: Arc<AtomicBool>,
    mic_on: bool,
    mic: Mic,
    voices_ready: bool,
    /// The room keeps ringing briefly after playback; the mic stays shut until then.
    quiet_until: Instant,
    typed: String,
}

impl App {
    fn new(config: Config, ctx: egui::Context) -> App {
        let (send, events) = mpsc::channel();
        let mic_open = Arc::new(AtomicBool::new(false));

        let (notify, wake) = (send.clone(), ctx.clone());
        stt::listen(&config, mic_open.clone(), move |heard| {
            let _ = notify.send(Event::Mic(heard));
            wake.request_repaint();
        });

        let (speech, jobs) = mpsc::channel();
        let (notify, wake, settings) = (send.clone(), ctx.clone(), config.clone());
        std::thread::spawn(move || {
            speak(&settings, jobs, |event| {
                let _ = notify.send(event);
                wake.request_repaint();
            })
        });

        let backend =
            |cli: anyhow::Result<Cli>| cli.map(|c| Arc::new(c) as Arc<dyn Backend>).map_err(|e| format!("{e:#}"));
        let mut turns = Turns::new(config.reply_cap);
        let (claude, gpt) = (backend(Cli::claude(&config)), backend(Cli::codex(&config)));
        for problem in [&claude, &gpt].into_iter().filter_map(|b| b.as_ref().err()) {
            turns.note(problem);
        }
        App {
            turns,
            events,
            send,
            ctx,
            claude,
            gpt,
            speech,
            cancel: Arc::new(AtomicBool::new(false)),
            mic_open,
            mic_on: true,
            mic: Mic::Loading,
            voices_ready: false,
            quiet_until: Instant::now(),
            typed: String::new(),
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
                    let _ = self.speech.send(Speech { id, who, text, cancel: self.cancel.clone() });
                }
            }
        }
    }

    fn ask(&mut self, id: u64, who: Who, solo: bool) {
        let backend = match who {
            Who::Claude => &self.claude,
            Who::Gpt => &self.gpt,
        };
        let backend = match backend {
            Ok(backend) => backend.clone(),
            Err(why) => {
                let _ = self.send.send(Event::Reply { id, result: Err(why.clone()) });
                return;
            }
        };
        let system = backend::system_prompt(who, solo, &self.config.reply_language);
        let transcript = self.turns.transcript();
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
            Event::VoicesReady => self.voices_ready = true,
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

    fn status(&self) -> String {
        match self.turns.phase() {
            Phase::Thinking(who) => format!("{} is thinking…", who.name()),
            Phase::Speaking(who) => format!("{} is speaking · Esc cuts them off", who.name()),
            Phase::Idle if !self.voices_ready => "Loading voices…".into(),
            Phase::Idle => {
                let turn = if self.turns.capped() { "Reply cap reached · your turn" } else { "Your turn" };
                let mic = match self.mic {
                    Mic::Loading => "loading speech recognition…",
                    Mic::Broken => "mic unavailable, type below",
                    _ if !self.mic_on => "mic off, type below",
                    Mic::Hearing => "hearing you…",
                    Mic::Transcribing => "transcribing…",
                    Mic::Waiting => "listening",
                };
                format!("{turn} · {mic}")
            }
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        while let Ok(event) = self.events.try_recv() {
            self.handle(event);
        }
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            let actions = self.turns.cut();
            self.act(actions);
        }

        egui::Panel::top("bar").show(ui, |ui| {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.add_enabled_ui(self.mic != Mic::Broken, |ui| {
                    let label = if self.mic_on { "Mic on" } else { "Mic off" };
                    ui.toggle_value(&mut self.mic_on, label);
                });
                if ui.add_enabled(self.turns.phase() != Phase::Idle, egui::Button::new("Cut off (Esc)")).clicked() {
                    let actions = self.turns.cut();
                    self.act(actions);
                }
                if ui.button("Clear").clicked() {
                    let actions = self.turns.clear();
                    self.act(actions);
                }
                ui.separator();
                ui.label("Reply cap");
                ui.add(egui::DragValue::new(&mut self.turns.cap).range(1..=12))
                    .on_hover_text("Most model replies after one thing you say, before it is your turn again.");
            });
            ui.add_space(2.0);
            ui.label(egui::RichText::new(self.status()).strong());
            ui.add_space(6.0);
        });

        egui::Panel::bottom("entry").show(ui, |ui| {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let field = ui.add(
                    egui::TextEdit::singleline(&mut self.typed)
                        .desired_width(ui.available_width() - 64.0)
                        .hint_text("Type instead of talking · Enter to send"),
                );
                let send = ui.button("Send");
                let entered = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if (entered || send.clicked()) && !self.typed.trim().is_empty() {
                    let text = std::mem::take(&mut self.typed);
                    let actions = self.turns.heard(&text);
                    self.act(actions);
                    field.request_focus();
                }
            });
            ui.add_space(6.0);
        });

        egui::CentralPanel::default().show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink(false).stick_to_bottom(true).show(ui, |ui| {
                for line in &self.turns.lines {
                    let (name, colour) = match line.speaker {
                        Speaker::Kriss => ("Kriss", ui.visuals().strong_text_color()),
                        Speaker::Model(Who::Claude) => ("Claude", egui::Color32::from_rgb(224, 138, 92)),
                        Speaker::Model(Who::Gpt) => ("GPT", egui::Color32::from_rgb(64, 176, 140)),
                        Speaker::Note => ("", ui.visuals().warn_fg_color),
                    };
                    ui.horizontal_wrapped(|ui| {
                        if !name.is_empty() {
                            ui.label(egui::RichText::new(format!("{name}:")).color(colour).strong());
                        }
                        ui.label(egui::RichText::new(&line.text).color(colour));
                    });
                    ui.add_space(6.0);
                }
            });
        });

        // The mic is shut while an assistant speaks and for a moment after, so they never
        // hear themselves. It stays open while one is thinking so Kriss can keep talking.
        let now = Instant::now();
        let speaking = matches!(self.turns.phase(), Phase::Speaking(_));
        self.mic_open.store(self.mic_on && !speaking && now >= self.quiet_until, Ordering::Relaxed);
        if now < self.quiet_until {
            ui.ctx().request_repaint_after(self.quiet_until - now);
        }
    }
}

/// The voice thread: synthesises one sentence at a time and plays it, so speech starts before
/// the whole reply is ready and can be dropped between sentences.
fn speak(config: &Config, jobs: Receiver<Speech>, report: impl Fn(Event)) {
    let ready = tts::voices(config).and_then(|voices| Ok((voices, audio::Player::open()?)));
    let ((mut claude, mut gpt), player) = match ready {
        Ok(ready) => ready,
        Err(e) => {
            // Without voices the call still works as text: fail each job so turns move on.
            report(Event::VoicesReady);
            for job in jobs {
                report(Event::VoiceFailed { id: job.id, why: format!("no voice ({e:#})") });
            }
            return;
        }
    };
    report(Event::VoicesReady);
    for job in jobs {
        let cancelled = || job.cancel.load(Ordering::Relaxed);
        let mut failure = None;
        for sentence in tts::sentences(&job.text) {
            if cancelled() {
                break;
            }
            let voice = if job.who == Who::Claude { &mut claude } else { &mut gpt };
            match voice.say(&sentence) {
                Ok(audio) if !cancelled() => player.play(&audio),
                Ok(_) => {}
                Err(e) => {
                    failure = Some(format!("voice: {e:#}"));
                    break;
                }
            }
        }
        while !cancelled() && !player.idle() {
            std::thread::sleep(Duration::from_millis(20));
        }
        if cancelled() {
            player.stop();
        } else if let Some(why) = failure {
            report(Event::VoiceFailed { id: job.id, why });
        } else {
            report(Event::Spoken { id: job.id });
        }
    }
}
