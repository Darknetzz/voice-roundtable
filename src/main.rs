//! Voice Roundtable: Kriss talks with Claude, GPT and Grok in one spoken call.
//!
//! This file is the egui window. The call itself is in `engine`, its rules in `turns`.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use eframe::egui;
use lucide_icons::Icon;
use roundtable::config::{self, Config};
use roundtable::engine::{Engine, Mic, Tone};
use roundtable::markdown::{self, Span};
use roundtable::turns::{Phase, Speaker, Who};
use roundtable::{backend, check, history};
use std::sync::Arc;
use std::time::{Duration, Instant};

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
            app.draft = settings.then(|| app.engine.config.clone());
            Ok(Box::new(app))
        }),
    )
    .map_err(|e| anyhow::anyhow!("{e}"))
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

struct App {
    engine: Engine,
    ctx: egui::Context,
    /// The loudness at the microphone, eased for drawing.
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
    /// The conversation whose delete button is waiting for a second click.
    deleting: Option<u64>,
}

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
        ctx.set_zoom_factor(config.zoom as f32 / 100.0);
        let wake = ctx.clone();
        App {
            engine: Engine::new(config, Arc::new(move || wake.request_repaint())),
            ctx,
            meter: 0.0,
            typed: String::new(),
            draft: None,
            settings_page: Page::General,
            edited: None,
            settings_saved: None,
            deleting: None,
        }
    }

    /// The list of saved conversations down the left side.
    fn sidebar(&mut self, ui: &mut egui::Ui) {
        ui.add_space(6.0);
        ui.vertical_centered_justified(|ui| {
            if ui.button(labelled(Icon::Plus, "New conversation")).clicked() {
                self.engine.new_conversation();
            }
        });
        ui.add_space(6.0);
        let now = history::now();
        let (mut open, mut delete, mut asked) = (None, None, self.deleting);
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            for listed in self.engine.history.iter().filter(|s| !s.archived) {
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
                            let selected = self.engine.current == Some(listed.id);
                            let row = egui::Button::selectable(selected, listed.title.as_str()).truncate();
                            if ui.add(row).on_hover_text(history::age(listed.id, now)).clicked() && !selected {
                                open = Some(listed.id);
                            }
                        });
                    });
                });
            }
            if self.engine.history.is_empty() {
                ui.weak("Conversations are kept here.");
            }
        });
        self.deleting = asked;
        if let Some(id) = delete {
            self.deleting = None;
            self.engine.delete(id);
        } else if let Some(id) = open {
            self.engine.open(id);
        }
    }

    /// Put edited settings into effect and write them to `roundtable.toml`.
    fn apply(&mut self, new: Config) {
        self.edited = None;
        self.ctx.set_zoom_factor(new.zoom as f32 / 100.0);
        self.settings_saved = self.engine.apply(new).then(Instant::now);
    }

    /// Five bars that move with whoever is talking: Kriss's voice at the microphone, or the
    /// assistant that has the floor.
    fn activity(&mut self, ui: &mut egui::Ui) {
        const BARS: [f32; 5] = [0.55, 0.8, 1.0, 0.8, 0.55];
        let time = ui.input(|i| i.time) as f32;
        self.meter = self.engine.meter(self.meter);
        let activity = self.engine.activity(self.meter);
        let colour = match activity.tone {
            Tone::Seat(colour) => rgb(colour),
            Tone::Voice => egui::Color32::from_rgb(90, 170, 255),
            Tone::Idle => ui.visuals().weak_text_color(),
            Tone::Muted => MUTED,
        };

        let (rect, _) = ui.allocate_exact_size(egui::vec2(42.0, 22.0), egui::Sense::hover());
        for (i, weight) in BARS.iter().enumerate() {
            let wobble = if activity.moving { 0.65 + 0.35 * (time * 9.0 + i as f32 * 1.7).sin() } else { 1.0 };
            let tall = 4.0 + (rect.height() - 4.0) * (activity.height * weight * wobble).clamp(0.0, 1.0);
            let centre = egui::pos2(rect.left() + 3.0 + i as f32 * 8.0, rect.center().y);
            ui.painter().rect_filled(egui::Rect::from_center_size(centre, egui::vec2(4.0, tall)), 2.0, colour);
        }
        if self.engine.mic_open() || activity.moving {
            ui.ctx().request_repaint_after(Duration::from_millis(33));
        }
    }

    fn bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let broken = self.engine.mic == Mic::Broken;
            if self.engine.live() {
                let end = egui::RichText::new(labelled(Icon::PhoneOff, "End call")).color(MUTED);
                if ui.button(end).on_hover_text("Stop listening").clicked() {
                    self.engine.end_call();
                }
            } else if ui
                .add_enabled(!broken, egui::Button::new(labelled(Icon::Phone, "Start call")))
                .on_hover_text("Open the microphone")
                .clicked()
            {
                self.engine.start_call();
            }
            ui.separator();

            let mut mic = self.engine.mic_on;
            let label = switch(mic, (Icon::Mic, "Mic"), (Icon::MicOff, "Mic muted"));
            ui.add_enabled_ui(!broken, |ui| {
                if ui.toggle_value(&mut mic, label).on_hover_text("Mute or unmute the microphone").changed() {
                    self.engine.set_mic(mic);
                }
            });

            let mut sound = self.engine.sound();
            let label = switch(sound, (Icon::Volume2, "Sound"), (Icon::VolumeX, "Sound muted"));
            let hint = "Muted: replies appear as text only, and the microphone is muted too";
            if ui.toggle_value(&mut sound, label).on_hover_text(hint).changed() {
                self.engine.set_sound(sound);
            }

            ui.separator();
            let busy = self.engine.turns.phase() != Phase::Idle;
            if ui
                .add_enabled(busy, egui::Button::new(labelled(Icon::OctagonX, "Cut off")))
                .on_hover_text("Esc")
                .clicked()
            {
                self.engine.cut();
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button(labelled(Icon::Settings, "Settings")).clicked() && self.draft.is_none() {
                    self.draft = Some(self.engine.config.clone());
                }
            });
        });
    }

    fn settings(&mut self, ui: &egui::Ui) {
        let Some(mut draft) = self.draft.take() else { return };
        let before = draft.clone();
        let voices = self.engine.config.voices();
        let (mut open, mut close) = (true, false);
        // The confirmation stays for a moment after a save, then fades.
        let saved = self.settings_saved.map(|at| at.elapsed()).filter(|age| *age < SAVED_SHOWN);
        let mut preview = None;
        let mut stop_preview = false;
        let previewing = self.engine.previewing.map(|(_, who)| who);
        // A preview waits its turn behind a reply being spoken, so it is only offered in between.
        let quiet = self.engine.turns.phase() == Phase::Idle;
        egui::Window::new(labelled(Icon::Settings, "Settings"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .min_width(820.0)
            .max_width(820.0)
            .show(ui.ctx(), |ui| {
                // Every page gets the same height, so the window keeps its size between pages.
                let room = (ui.ctx().content_rect().height() - 190.0).clamp(120.0, 560.0);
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
                                            .font(egui::TextStyle::Monospace)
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
                                    &self.engine.connectors[who as usize],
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
                                                .font(egui::TextStyle::Monospace)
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
                                        ui.add(
                                            egui::TextEdit::multiline(&mut told.as_str())
                                                .font(egui::TextStyle::Monospace)
                                                .desired_width(f32::INFINITY),
                                        );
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
                ui.label(egui::RichText::new(roundtable::BUILD).small().weak());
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
            self.engine.hush();
            self.edited = None;
            self.settings_saved = None;
        } else {
            self.draft = Some(draft);
            if stop_preview {
                self.engine.hush();
            }
            if let Some((who, seat)) = preview {
                self.engine.preview(who, seat);
            }
        }
        // Volume is heard while the slider moves, before the change is saved.
        let volume = self.draft.as_ref().map_or(self.engine.config.volume, |draft| draft.volume);
        self.engine.set_volume(volume);
    }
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
        self.engine.drain();
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            if self.draft.is_some() {
                self.draft = None;
                self.engine.hush();
            } else {
                self.engine.cut();
            }
        }

        self.engine.keep();

        egui::Panel::top("bar").show(ui, |ui| {
            ui.add_space(6.0);
            self.bar(ui);
            ui.add_space(6.0);
        });

        egui::Panel::bottom("entry").show(ui, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                self.activity(ui);
                ui.label(egui::RichText::new(self.engine.status()).strong());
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
                    self.engine.say(&text);
                    field.request_focus();
                }
            });
            ui.add_space(6.0);
        });

        egui::Panel::left("history").default_size(230.0).size_range(150.0..=420.0).show(ui, |ui| self.sidebar(ui));

        egui::CentralPanel::default().show(ui, |ui| {
            let engine = &mut self.engine;
            if engine.turns.lines.is_empty() && !engine.live() && engine.mic != Mic::Broken {
                ui.add_space(ui.available_height() * 0.4);
                ui.vertical_centered(|ui| {
                    let start = egui::RichText::new(labelled(Icon::Phone, "Start call")).size(22.0);
                    if ui.add_enabled(engine.mic != Mic::Loading, egui::Button::new(start)).clicked() {
                        engine.start_call();
                    }
                });
                return;
            }
            let config = &engine.config;
            egui::ScrollArea::vertical().auto_shrink(false).stick_to_bottom(true).show(ui, |ui| {
                let whole = config.colour_messages;
                for line in &engine.turns.lines {
                    let (name, colour) = match line.speaker {
                        Speaker::Kriss => ("Kriss".to_string(), rgb(config.colour)),
                        Speaker::Model(who) => (who.name().to_string(), rgb(config.seat(who).colour)),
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
                                        Some(who) => Some(config.seat(*who).colour),
                                        None if name.eq_ignore_ascii_case("kriss") => Some(config.colour),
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
                            ui.label(tag.color(rgb(config.seat(to).colour)).strong());
                        }
                    });
                    ui.add_space(6.0);
                }
            });
        });

        self.settings(ui);

        if let Some(wait) = self.engine.gate() {
            ui.ctx().request_repaint_after(wait);
        }
    }
}
