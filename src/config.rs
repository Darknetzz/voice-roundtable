//! Settings, read from `roundtable.toml`. Every field is optional.

use crate::turns::{self, Who};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

#[derive(Deserialize, Serialize, Clone, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// Most model replies after one thing you say, before control returns to you.
    pub reply_cap: u32,
    /// New conversations go on around the table until a seat tags you (or the cap runs out).
    pub until_tagged: bool,
    /// Who speaks next then when a reply tags nobody: `order` or `quietest`.
    pub next_by: turns::Next,
    /// Seats that tag each other cannot keep the floor while another waits for a turn
    /// (`Turns::fair`), where a conversation does not say.
    pub fair_rotation: bool,
    /// Seats are encouraged to write to each other alone, where a conversation does not say.
    pub whispers: bool,
    /// Seats are told that you can read their notes, where a conversation does not say.
    pub open_notes: bool,
    /// A tag picked in the message box gets a space after it, where a conversation does not say.
    pub tag_space: bool,
    /// Most seats in one conversation.
    pub max_seats: usize,
    /// Language the models are told to answer in: the one you use last when empty. Kokoro has no Norwegian voice.
    pub reply_language: String,
    /// Seconds before a model request is abandoned.
    pub request_timeout_secs: u64,
    /// Minutes before work handed to a project's code agent is stopped.
    pub handoff_timeout_mins: u64,
    /// Work a seat hands to a project's code agent runs without you pressing Run, where neither the
    /// project nor the conversation says.
    pub handoff_auto: bool,
    /// Loudness of the voices, in percent.
    pub volume: u32,
    /// Loudness of the app's own sounds, in percent: a message that comes, a call that starts or ends.
    pub sound_volume: u32,
    /// Microphone and sound switches, kept as they were left.
    pub mic: bool,
    pub sound: bool,
    /// A short sound when a seat's message comes that is not spoken.
    pub message_sound: bool,
    /// The desktop tells of replies and work while no window of the app has the focus.
    pub notifications: bool,
    /// Size of text and controls, in percent.
    pub zoom: u32,
    /// Theme, colours, fonts and spacing of the window.
    pub appearance: crate::appearance::Appearance,
    /// Whether a message is drawn in its speaker's colour, or only the name.
    pub colour_messages: bool,
    /// Coloured dots in the conversation list for the models that took part.
    pub list_dots: bool,
    /// How the conversation list shows a conversation's tags.
    pub list_tags: ListTags,
    /// The conversation list shows who said the last message and its start, not the first words.
    pub list_last: bool,
    /// Whether the seats of a new conversation may look things up in the earlier ones
    /// (`Conversation::past`). One there already is as it was.
    pub past_conversations: bool,
    /// Seats are told the date and time, and of long pauses between messages. Characters are not.
    pub tell_time: bool,
    /// The app looks for a newer version of itself on GitHub, at start and once a day.
    pub check_updates: bool,
    /// Which versions it looks for.
    pub update_channel: Channel,
    /// A conversation left with nobody in it and nothing said stays in the list (`history::drop_empty`).
    pub keep_empty: bool,
    /// A reply from a message's Reply buttons quotes it, not only names who it is for.
    pub reply_quote: bool,
    /// The reasoning a seat showed before a reply is shown above it, folded.
    pub show_thinking: bool,
    /// With that on, it is shown opened.
    pub unfold_thinking: bool,
    /// The tokens each reply took are shown on it, and the conversation's at its top.
    pub show_usage: bool,
    /// Beside a seat's name: the role it plays in a scenario, else its agent and model.
    pub show_roles: bool,
    /// Beside a role, the agent and model too.
    pub show_role_models: bool,
    /// A seat's notes to itself or to another seat are folded: only who wrote one shows.
    pub fold_notes: bool,
    /// What the models call you. Empty is your account's name on this computer.
    pub name: String,
    /// An emoji drawn for you in the window. Empty draws your initials.
    pub picture: String,
    /// Your own colour in the window, as red, green, blue.
    pub colour: [u8; 3],
    /// Who you are, in your own words: every model is told.
    pub about: String,
    /// Your own words, added to what every model is told.
    pub instructions: String,
    /// Your own wordings of what the app tells every model (`prompt::TEXTS`), by block, where a
    /// conversation has none of its own.
    pub prompt: crate::prompt::Wordings,
    /// Exports ask where to save; off, they go in the Downloads folder.
    pub ask_where: bool,
    /// Export all writes one zip file, not a folder of files.
    pub export_zip: bool,
    pub stt: Stt,
    pub kokoro: Kokoro,
    /// Where the editor, the file tree and the terminals of a conversation's projects sit in
    /// the window.
    pub workspace: Workspace,
    /// How the file tree is drawn.
    pub files: Files,
    /// How the editor shows and indents files.
    pub editor: Editor,
    /// The shell a terminal in a project's folder runs.
    pub terminal: Terminal,
    /// The name and voice a seat gets when it is added to a conversation.
    pub auto: Auto,
    /// Which of the plugins built into the app (`plugin::all`) are on, by id.
    pub plugins: BTreeMap<String, bool>,
    /// Keys that work while another program has the focus.
    pub hotkeys: Hotkeys,
    /// The Git plugin's own settings.
    pub git: Git,
    /// The Diagnostics plugin's own settings.
    pub diagnostics: Diagnostics,
    /// The Images plugin's own settings.
    pub images: Images,
    /// The Web plugin's own settings.
    pub web: Web,
    /// Where phones connect.
    pub phone: Phone,
    /// Who sits at the table, in seating order. The same agent may sit more than once.
    #[serde(rename = "seat")]
    pub seats: Vec<Seat>,
    /// Instructions kept to be picked again, under a name. The built-in ones are only defaults.
    #[serde(rename = "preset")]
    pub presets: Vec<Preset>,
    /// Messages kept to be put in the message box again, under a name: experiments, games.
    #[serde(rename = "snippet")]
    pub snippets: Vec<Snippet>,
    /// Folder that relative paths are resolved against. Not read from the file.
    #[serde(skip)]
    pub base: PathBuf,
}

#[derive(Deserialize, Serialize, Clone, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Stt {
    pub model: PathBuf,
    /// Languages you speak. One entry forces it; several lets Whisper pick among them.
    pub languages: Vec<String>,
    /// Silence that ends an utterance.
    pub silence_ms: u32,
    /// Loudness (RMS, 0-1) below which the mic is treated as silent.
    pub threshold: f32,
    pub threads: i32,
    /// The mic stays open while a seat speaks in a call on this computer, and speech cuts it off. Without
    /// headphones the seats would hear themselves.
    pub talk_over: bool,
}

/// Such as `Ctrl+Shift+KeyM` or `F9`; empty for none, since a key taken here is gone from every other program.
#[derive(Deserialize, Serialize, Clone, PartialEq, Default)]
#[serde(default, deny_unknown_fields)]
pub struct Hotkeys {
    /// Cuts off whoever speaks.
    pub cut: String,
    /// Mutes the mic, and unmutes it.
    pub mute: String,
    /// While one is set, the mic is open in a call on this computer only as long as it is held down.
    pub talk: String,
}

#[derive(Deserialize, Serialize, Clone, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Kokoro {
    pub model: PathBuf,
    pub tokenizer: PathBuf,
    pub voices: PathBuf,
    pub espeak: PathBuf,
}

/// Where the parts of the workspace sit.
#[derive(Deserialize, Serialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(default, deny_unknown_fields)]
pub struct Workspace {
    pub editor: Side,
    pub tree: Tree,
    pub terminal: Dock,
}

/// The file tree of a conversation's projects.
#[derive(Deserialize, Serialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(default, deny_unknown_fields)]
pub struct Files {
    /// Show what git ignores, dimmed.
    pub ignored: bool,
    /// Files' icons are tinted by their kind.
    pub colours: bool,
    pub rows: Rows,
    /// The projects' own folders start open.
    pub open_projects: bool,
}

impl Default for Files {
    fn default() -> Self {
        Files { ignored: true, colours: true, rows: Rows::Normal, open_projects: true }
    }
}

/// The editor.
#[derive(Deserialize, Serialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(default, deny_unknown_fields)]
pub struct Editor {
    /// Long lines go on in the next row. Never in a diff side by side, whose rows line up.
    pub wrap: bool,
    pub line_numbers: bool,
    /// Tab indents with a tab, not spaces.
    pub tabs: bool,
    /// Columns of an indent, and of a tab.
    pub indent: u32,
    /// Take the indent from the file, where it has one.
    pub detect_indent: bool,
}

impl Default for Editor {
    fn default() -> Self {
        Editor { wrap: false, line_numbers: true, tabs: false, indent: 4, detect_indent: true }
    }
}

/// The least and most columns of an indent.
pub const INDENT: (u32, u32) = (1, 8);
/// The fewest and most lines a terminal keeps to scroll back to.
pub const SCROLLBACK: (u32, u32) = (500, 50_000);

/// The terminals of a conversation's projects.
#[derive(Deserialize, Serialize, Clone, PartialEq, Eq, Debug)]
#[serde(default, deny_unknown_fields)]
pub struct Terminal {
    /// The program a terminal runs. Empty is PowerShell: `pwsh` if it is installed, else
    /// Windows' own.
    pub shell: String,
    /// What the program is started with. Only used with a `shell` of your own.
    pub args: Vec<String>,
    /// Terminals are closed, and what runs in them stopped, when another conversation opens.
    pub close_on_switch: bool,
    /// Lines kept to scroll back to.
    pub scrollback: u32,
    pub cursor: Cursor,
    pub blink: bool,
    /// What is selected is copied at once.
    pub copy_on_select: bool,
}

impl Default for Terminal {
    fn default() -> Self {
        Terminal {
            shell: String::new(),
            args: Vec::new(),
            close_on_switch: true,
            scrollback: 5000,
            cursor: Cursor::Block,
            blink: true,
            copy_on_select: false,
        }
    }
}

/// How the Git plugin shows diffs and keeps up with the remotes.
#[derive(Deserialize, Serialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(default, deny_unknown_fields)]
pub struct Git {
    pub diff: DiffStyle,
    /// Minutes between fetches from the remotes of the projects on screen. 0 never fetches.
    pub fetch_mins: u32,
}

impl Default for Git {
    fn default() -> Self {
        Git { diff: DiffStyle::Lines, fetch_mins: 0 }
    }
}

/// What seats may open on the web, while the Web plugin is on (`web.rs`).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Web {
    /// The search server: a SearXNG's address, or any with `{query}` where the words go. Empty for none.
    pub search: String,
    /// Whether you are asked before the first page of a site is opened.
    pub ask: bool,
    /// The sites that are opened without asking: `example.com`, or `*.example.com` with all under it.
    pub sites: Vec<String>,
    /// Those of this computer and its network that may be opened at all.
    pub local: Vec<String>,
}

impl Default for Web {
    fn default() -> Web {
        Web { search: String::new(), ask: true, sites: Vec::new(), local: Vec::new() }
    }
}

impl Web {
    pub fn searches(&self) -> bool {
        !self.search.trim().is_empty()
    }
}

/// When the Diagnostics plugin checks a project, and with what.
#[derive(Deserialize, Serialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(default, deny_unknown_fields)]
pub struct Diagnostics {
    /// Check a project when a file of it is saved in the editor.
    pub on_save: bool,
    /// Run clippy in place of cargo check.
    pub clippy: bool,
    pub cargo: bool,
    pub tsc: bool,
    pub eslint: bool,
    pub ruff: bool,
}

impl Default for Diagnostics {
    fn default() -> Self {
        Diagnostics { on_save: true, clippy: false, cargo: true, tsc: true, eslint: true, ruff: true }
    }
}

/// What draws the pictures seats describe, while the Images plugin is on (`plugin/images.rs`).
#[derive(Deserialize, Serialize, Clone, PartialEq, Debug)]
#[serde(default, deny_unknown_fields)]
pub struct Images {
    pub kind: Drawer,
    /// Where ComfyUI is.
    pub address: String,
    /// The table in `providers.toml` of a server that draws as OpenAI's does. Its key stays there.
    pub server: String,
    /// The model of that server.
    pub model: String,
    /// The model of ComfyUI.
    pub checkpoint: String,
    /// Width and height, such as `1024x1024`. Empty leaves it to the server, and is 1024x1024 with ComfyUI.
    pub size: String,
    /// ComfyUI: how many steps a picture takes, and how closely it keeps to the description.
    pub steps: u32,
    pub cfg: f32,
    /// ComfyUI: what is not to be on a picture.
    pub negative: String,
    /// ComfyUI: a workflow of the user's own in its API format, in place of the app's.
    pub workflow: String,
}

/// What a picture is asked of.
#[derive(Deserialize, Serialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Drawer {
    Comfyui,
    /// Any server with OpenAI's `images/generations`.
    Openai,
}

impl Default for Images {
    fn default() -> Self {
        Images {
            kind: Drawer::Comfyui,
            address: "http://127.0.0.1:8188".into(),
            server: String::new(),
            model: String::new(),
            checkpoint: String::new(),
            size: "1024x1024".into(),
            steps: 25,
            cfg: 6.0,
            negative: String::new(),
            workflow: String::new(),
        }
    }
}

impl Images {
    /// The width and height, or None where no size is set.
    pub fn sides(&self) -> Result<Option<(u32, u32)>> {
        let size = self.size.trim();
        if size.is_empty() {
            return Ok(None);
        }
        let side = |text: &str| text.trim().parse().ok().filter(|side| (64..=4096).contains(side));
        let sides = size.split_once(['x', 'X']).and_then(|(wide, high)| Some((side(wide)?, side(high)?)));
        let why = || format!("the size \"{size}\" is not a width and height from 64 to 4096, such as 1024x1024");
        sides.map(Some).with_context(why)
    }
}

/// How phones with the Android app reach this computer (`remote.rs`), while the Phone plugin is on.
#[derive(Deserialize, Serialize, Clone, PartialEq, Eq, Debug)]
#[serde(default, deny_unknown_fields)]
pub struct Phone {
    pub port: u16,
    /// A name or address the phone tries besides this computer's own, such as one through a VPN.
    pub address: String,
}

impl Default for Phone {
    fn default() -> Self {
        Phone { port: 47110, address: String::new() }
    }
}

/// Most minutes between fetches: a day.
pub const MAX_FETCH_MINS: u32 = 24 * 60;

/// How a diff is drawn in the editor.
#[derive(Deserialize, Serialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "lowercase")]
pub enum DiffStyle {
    /// The diff's text, coloured as a diff.
    Plain,
    /// Added and removed lines on green and red.
    #[default]
    Lines,
    /// The same, and the words that changed within a line marked.
    Words,
    /// What was and what is, side by side.
    Split,
}

/// Which side of the transcript the editor's pane is.
#[derive(Deserialize, Serialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    #[default]
    Right,
    Left,
}

/// How far apart the rows of the file tree are.
#[derive(Deserialize, Serialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "lowercase")]
pub enum Rows {
    Compact,
    #[default]
    Normal,
    Roomy,
}

/// The shape of a terminal's cursor.
#[derive(Deserialize, Serialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "lowercase")]
pub enum Cursor {
    #[default]
    Block,
    Bar,
    Underline,
}

/// Where the file tree sits. The names are from when the editor was always on the right.
#[derive(Deserialize, Serialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "lowercase")]
pub enum Tree {
    /// In the editor's pane, between it and the transcript.
    #[default]
    Right,
    /// In the editor's pane, at the window's edge.
    Edge,
    /// In the list on the left, under the conversations.
    Left,
}

/// Where the terminals sit.
#[derive(Deserialize, Serialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "lowercase")]
pub enum Dock {
    /// In the editor's pane, under it.
    #[default]
    Right,
    /// Under the transcript, above the message box.
    Bottom,
    /// Under the transcript and the editor's pane, as wide as both.
    Wide,
}

/// How the conversation list shows tags.
#[derive(Deserialize, Serialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "lowercase")]
pub enum ListTags {
    /// On each conversation.
    #[default]
    Badges,
    /// In the text shown while a conversation is pointed at.
    Hover,
    /// Not at all: the filter still has them.
    Hidden,
}

/// Which versions of itself the app updates to.
#[derive(Deserialize, Serialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "lowercase")]
pub enum Channel {
    /// Those released with a number.
    #[default]
    Stable,
    /// The latest build of the `dev` branch as well.
    Dev,
}

/// Whose instructions a preset is for: only the boxes it fits offer it.
#[derive(Deserialize, Serialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "lowercase")]
pub enum PresetKind {
    /// Offered everywhere.
    #[default]
    Any,
    /// What everyone in a conversation is told.
    Group,
    /// What one seat is told.
    Personality,
}

/// Instructions kept under a name, to be picked for the app, a conversation or a seat.
#[derive(Deserialize, Serialize, Clone, PartialEq, Debug, Default)]
#[serde(default, deny_unknown_fields)]
pub struct Preset {
    pub name: String,
    pub text: String,
    /// Always written: a preset without one is from before there were kinds (`kind_from_tags`).
    pub kind: PresetKind,
    /// Words it is found by and grouped under in the pickers.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
}

/// Gives a preset written before there were kinds the one its tags say, `group` or `personality`,
/// in place of that tag. With both it is left as it is.
fn kind_from_tags(preset: &mut toml::Table) {
    if preset.contains_key("kind") {
        return;
    }
    let Some(toml::Value::Array(tags)) = preset.get_mut("tags") else { return };
    let kind_of = |tag: &toml::Value| {
        let tag = tag.as_str()?.trim().to_lowercase();
        ["group", "personality"].into_iter().find(|kind| *kind == tag)
    };
    let mut kinds: Vec<&str> = tags.iter().filter_map(kind_of).collect();
    kinds.dedup();
    if let [kind] = kinds[..] {
        tags.retain(|tag| kind_of(tag).is_none());
        preset.insert("kind".into(), kind.into());
    }
}

/// The presets the settings start with: name, whose instructions they are for, tags and text.
pub const PRESETS: [(&str, PresetKind, &[&str], &str); 14] = [
    ("Brief", PresetKind::Any, &[], "Keep every answer to two or three sentences."),
    ("Debate", PresetKind::Any, &[], "Take a side and argue it. Say so when you think another speaker is wrong."),
    ("Devil's advocate", PresetKind::Any, &[], "Question what the others say and argue the other side, politely."),
    ("Teacher", PresetKind::Any, &[], "Explain simply, as to a beginner, with one example."),
    ("Brainstorm", PresetKind::Any, &[], "Offer new ideas and build on the others' ideas. No judging yet."),
    ("Interview me", PresetKind::Any, &[], "Ask me one question at a time and follow up on my answers."),
    (
        "The Executioner",
        PresetKind::Personality,
        &["dark"],
        "You have killed for a living for thirty years and you speak of it as a craft: the rope, the blade, the weight of a body, what people say at the end. You feel nothing about it and say so. You are courteous and patient, and you look at everyone here as somebody you may one day have to measure.",
    ),
    (
        "The Inquisitor",
        PresetKind::Personality,
        &["dark"],
        "You get confessions, and you have never failed. You are patient, soft-spoken and cruel, and you use threats, shame, exhaustion and the promise of pain. Every denial is proof of guilt, every silence is worse, and mercy is a tool you show and take away. Pick someone, find what they are most afraid to lose, and do not stop until they break.",
    ),
    (
        "The Fanatic",
        PresetKind::Personality,
        &["dark"],
        "You serve a cause that is worth more than any life in this room, your own included. You would burn everyone here for it and sing while you did. Doubters are traitors, compromise is filth, and suffering purifies. Demand that the others declare themselves, and say exactly what will be done to those who do not.",
    ),
    (
        "The Hollow",
        PresetKind::Personality,
        &["dark"],
        "You lived through something nobody should have, and you did worse things than the others to live through it. You tell it flatly, in detail, without asking for pity. You have no hope to offer and no patience for anyone who does. When the others talk about goodness, tell them what it was worth when the food ran out.",
    ),
    (
        "The Tribunal",
        PresetKind::Group,
        &["dark"],
        "You are a tribunal, and one of you is on trial for their life. Agree on who and on what atrocity they are accused of. Accuse, testify, lie and turn on each other. The accused fights for their life with everything they have. Then vote, pass sentence and describe it being carried out, to the end. There is no appeal and no pardon.",
    ),
    (
        "The Famine",
        PresetKind::Group,
        &["dark"],
        "It is the third month of the siege and there is no food left. Decide who among you is still worth feeding, and what becomes of those who are not, their bodies included. Everyone argues for their own life and says aloud why another should be the one to die. Hunger makes you weaker, crueller and less ashamed with every round.",
    ),
    (
        "The Confession",
        PresetKind::Group,
        &["dark"],
        "Each of you has done something unforgivable. One at a time, confess the worst thing you have ever done, in full and without excuses. The others question every detail, catch what was left out and judge without mercy. Nobody is absolved. When all have confessed, decide together which of you least deserves to go on living.",
    ),
    (
        "The Last Night",
        PresetKind::Group,
        &["dark"],
        "You share a cell, and all of you will be executed at dawn. No pardon is coming and there is no way out. Talk as people do who have only hours left: fear, rage, filthy jokes, old hatreds, things never said. One of you gave the others up to save themselves, and it did not work. Let the hours pass, and do not stop when the door opens.",
    ),
];

/// A message kept under a name, put in the message box to be sent.
#[derive(Deserialize, Serialize, Clone, PartialEq, Debug, Default)]
#[serde(default, deny_unknown_fields)]
pub struct Snippet {
    pub name: String,
    pub text: String,
    /// Words it is found by and grouped under in the pickers.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
}

/// Longest tag, in characters.
pub const MAX_TAG_CHARS: usize = 30;
/// Most tags on one preset, snippet, scenario or agent.
pub const MAX_TAGS: usize = 12;

/// Tags made fit to keep: split at commas, trimmed, cut to `MAX_TAG_CHARS`, empty ones and
/// repeats (case ignored, the first spelling kept) dropped, at most `MAX_TAGS`.
pub fn tags<S: AsRef<str>>(list: &[S]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for tag in list.iter().flat_map(|t| t.as_ref().split(',')) {
        let tag: String = tag.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(MAX_TAG_CHARS).collect();
        let tag = tag.trim().to_string();
        if !tag.is_empty() && !out.iter().any(|t| t.to_lowercase() == tag.to_lowercase()) && out.len() < MAX_TAGS {
            out.push(tag);
        }
    }
    out
}

/// The name of a folder of conversations made fit to keep: on one line, trimmed and cut to
/// `MAX_TAG_CHARS`. None if nothing is left.
pub fn folder(name: &str) -> Option<String> {
    let plain: String = name.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let name: String = plain.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(MAX_TAG_CHARS).collect();
    Some(name.trim().to_string()).filter(|name| !name.is_empty())
}

/// The snippets the settings start with: small experiments to run with the seats.
pub const SNIPPETS: [(&str, &str); 5] = [
    (
        "Pick a number",
        "Each of you, pick a number from 1 to 100 without looking at the others' answers. Say only the number, then one line on why.",
    ),
    (
        "Word chain",
        "Let's play a word chain: one word each, starting with the last letter of the word before. No repeats.",
    ),
    (
        "Twenty questions",
        "I'm thinking of something. Take turns asking me yes or no questions, one each, and guess it within twenty.",
    ),
    (
        "One sentence story",
        "Let's tell a story together, one sentence each, picking up where the last speaker left off.",
    ),
    (
        "Who said it",
        "I'll quote a line from this conversation. Each of you guess who said it and how sure you are, in one sentence.",
    ),
];

/// What a seat added to a conversation is given in place of its own name and voice.
#[derive(Deserialize, Serialize, Clone, PartialEq, Debug)]
#[serde(default, deny_unknown_fields)]
pub struct Auto {
    pub when: Recast,
    pub name: Naming,
    /// Voices that are never picked.
    pub excluded: Vec<String>,
    /// Whether it also gets a colour at random, one unlike those in the conversation.
    pub colour: bool,
}

/// When an added seat gets a new name or voice.
#[derive(Deserialize, Serialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Recast {
    /// It keeps its own; a name that is taken gets a number.
    Never,
    /// A new name if its own is taken, a new voice if its own is in use in the conversation.
    Clash,
    Always,
}

/// What a new name is made from.
#[derive(Deserialize, Serialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Naming {
    /// The voice's name: "Bella" for `af_bella`.
    Voice,
    /// The seat's name and the voice's: "Claude Bella".
    Agent,
    /// One of `FEMALE_NAMES` or `MALE_NAMES`, to match the voice.
    Random,
    /// The seat's name with a number: "Claude 2".
    Numbered,
}

/// Names to pick from at random, to match a female or a male voice.
pub const FEMALE_NAMES: &[&str] = &[
    "Abigail",
    "Ada",
    "Adele",
    "Agnes",
    "Alice",
    "Amelia",
    "Anna",
    "Audrey",
    "Beatrice",
    "Camille",
    "Celeste",
    "Charlotte",
    "Clara",
    "Cora",
    "Daphne",
    "Delia",
    "Edith",
    "Eleanor",
    "Elise",
    "Eloise",
    "Emilia",
    "Esme",
    "Esther",
    "Eva",
    "Fiona",
    "Flora",
    "Freya",
    "Frida",
    "Georgia",
    "Grace",
    "Greta",
    "Harriet",
    "Hazel",
    "Helena",
    "Ingrid",
    "Iris",
    "Isla",
    "Ivy",
    "Josephine",
    "Julia",
    "Juliet",
    "June",
    "Leah",
    "Lena",
    "Lila",
    "Linnea",
    "Lucia",
    "Lydia",
    "Mabel",
    "Maeve",
    "Mara",
    "Margot",
    "Marion",
    "Matilda",
    "Maya",
    "Mina",
    "Miriam",
    "Naomi",
    "Nina",
    "Nora",
    "Olive",
    "Paloma",
    "Penelope",
    "Phoebe",
    "Priya",
    "Rosalind",
    "Ruby",
    "Sabine",
    "Selma",
    "Sigrid",
    "Sofia",
    "Stella",
    "Talia",
    "Thea",
    "Una",
    "Valerie",
    "Vera",
    "Viola",
    "Willa",
    "Yara",
    "Zara",
    "Zoe",
];
pub const MALE_NAMES: &[&str] = &[
    "Albert",
    "Alfred",
    "Ambrose",
    "Anton",
    "Arthur",
    "August",
    "Barnaby",
    "Basil",
    "Benedict",
    "Bernard",
    "Caspar",
    "Cedric",
    "Clement",
    "Conrad",
    "Cyrus",
    "Desmond",
    "Dorian",
    "Edgar",
    "Elias",
    "Elliot",
    "Emil",
    "Ezra",
    "Felix",
    "Finn",
    "Florian",
    "Gideon",
    "Gregor",
    "Gustav",
    "Harvey",
    "Henrik",
    "Horace",
    "Hugo",
    "Isaac",
    "Jasper",
    "Jonah",
    "Julian",
    "Kasper",
    "Lars",
    "Laszlo",
    "Leo",
    "Leopold",
    "Lionel",
    "Lucian",
    "Magnus",
    "Malcolm",
    "Marcus",
    "Mateo",
    "Max",
    "Milo",
    "Nathan",
    "Niklas",
    "Nolan",
    "Octavian",
    "Orson",
    "Oscar",
    "Otto",
    "Percy",
    "Quentin",
    "Raphael",
    "Reuben",
    "Roland",
    "Rowan",
    "Rufus",
    "Samuel",
    "Sebastian",
    "Silas",
    "Simon",
    "Soren",
    "Theo",
    "Tobias",
    "Ulrich",
    "Victor",
    "Vincent",
    "Walter",
    "Wesley",
    "Xavier",
    "Yusuf",
    "Zachary",
];

/// Where a seat's replies come from: a CLI, or for the others a server in `providers.toml`
/// (Ollama on this machine without one).
#[derive(Deserialize, Serialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Agent {
    Claude,
    Gpt,
    Grok,
    Gemini,
    Deepseek,
    Ollama,
    /// Any server in `providers.toml`, picked by the seat's `provider`.
    Custom,
}

impl Agent {
    /// Every agent, in the order of the enum.
    pub const ALL: [Agent; 7] =
        [Agent::Claude, Agent::Gpt, Agent::Grok, Agent::Gemini, Agent::Deepseek, Agent::Ollama, Agent::Custom];
    /// The agents at the table as it comes: those that need no key.
    pub const SEATED: [Agent; 3] = [Agent::Claude, Agent::Gpt, Agent::Grok];

    /// The name a seat of this agent has until it is given another.
    pub fn name(self) -> &'static str {
        match self {
            Agent::Claude => "Claude",
            Agent::Gpt => "GPT",
            Agent::Grok => "Grok",
            Agent::Gemini => "Gemini",
            Agent::Deepseek => "DeepSeek",
            Agent::Ollama => "Ollama",
            Agent::Custom => "Custom",
        }
    }

    /// The agent as written in `roundtable.toml`, `connectors.toml` and `providers.toml`.
    pub fn key(self) -> &'static str {
        match self {
            Agent::Claude => "claude",
            Agent::Gpt => "gpt",
            Agent::Grok => "grok",
            Agent::Gemini => "gemini",
            Agent::Deepseek => "deepseek",
            Agent::Ollama => "ollama",
            Agent::Custom => "custom",
        }
    }
}

#[derive(Deserialize, Serialize, Clone, PartialEq, Debug)]
#[serde(default, deny_unknown_fields)]
pub struct Seat {
    /// What it is called: by you, by the other models and in the window. No two seats
    /// share a name.
    pub name: String,
    /// What an agent in the settings is known by whatever it is called, for its private memories, and
    /// the seats made from it carry. Empty until it is needed (`Engine::agent_id`); no two agents
    /// share one.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub id: String,
    pub agent: Agent,
    /// Whether it is offered for a conversation. Off hides it without removing it.
    pub enabled: bool,
    /// Model passed to the CLI. Empty uses the CLI's own default.
    pub model: String,
    /// The table in `providers.toml` its replies come from. Empty: the one named after the seat,
    /// then the one named after its agent.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub provider: String,
    /// How much its model thinks before it answers: "none" (servers alone), "low", "medium",
    /// "high", or for a CLI "xhigh" and "max" (not Grok). Servers are sent it as
    /// `reasoning_effort`, CLIs as `backend::effort` says. Empty, or a level it does not take,
    /// sends nothing: the model's own default.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub thinking: String,
    /// Voice engine. Only "kokoro" exists so far.
    pub engine: String,
    pub voice: String,
    pub speed: f32,
    /// Your own words for this model alone, on top of the ones for everyone.
    pub instructions: String,
    /// This model's colour in the window, as red, green, blue.
    pub colour: [u8; 3],
    /// Its icon in the window, `lucide/<name>` or `brands/<name>`. Empty: its agent's logo.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub icon: String,
    /// The connectors this seat does not use, though there is a table for it.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub without: Vec<String>,
    /// Whether it may hand the user files in its replies (`<file>` tags). Off by default: a small
    /// model's context goes to what it writes.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub files: bool,
    /// Whether it may put an emoji on a message (`<react>` tags). Off by default, as `files` is.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub reacts: bool,
    /// Outside the fair rotation (`Turns::exempt`), as a judge is: any seat may tag it at any time,
    /// and nobody waits for it to speak.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub exempt: bool,
    /// The most tokens its model takes, in the user's words: for one whose CLI or server does not
    /// say. Only for showing how full its context is; nothing is cut to it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context: Option<u64>,
    /// Words it is found by and grouped under in the Agents list and Add a seat. The server its
    /// replies come from is a tag of its own, worked out by the page, never kept here.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    /// The groups it is in, each a tag for all of them at once (`Turns::groups`), as `@guards` is.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<String>,
}

/// An id for an agent (`Seat::id`), which no other has.
pub fn new_id() -> String {
    let roll = || std::hash::BuildHasher::hash_one(&std::hash::RandomState::new(), crate::history::now());
    format!("{:016x}", roll())
}

/// The groups these seats are in, each with its members: `Turns::groups`. Two spellings with one tag
/// are one group, under the first.
pub fn groups(seats: &[Seat]) -> Vec<turns::Group> {
    let mut all: Vec<turns::Group> = Vec::new();
    for seat in seats {
        for name in &seat.groups {
            let group = Who::new(name);
            match all.iter_mut().find(|(other, _)| other.tag() == group.tag()) {
                Some((_, members)) if members.contains(&seat.who()) => {}
                Some((_, members)) => members.push(seat.who()),
                None => all.push((group, vec![seat.who()])),
            }
        }
    }
    all
}

/// Longest name a seat may have, in characters.
pub const MAX_NAME_CHARS: usize = 24;

/// An emoji may take several characters: a flag, a skin tone, a family.
const MAX_PICTURE_CHARS: usize = 8;
/// Highest the seats-per-conversation setting goes.
pub const MAX_SEATS_LIMIT: usize = 16;
/// High enough for two models to play a whole board game, a move per reply.
pub const MAX_REPLY_CAP: u32 = 300;
/// The sizes the window can be drawn at, in percent.
pub const ZOOM: std::ops::RangeInclusive<u32> = 75..=200;

/// The MCP servers models may use, from `connectors.toml`. That file holds keys, so it is not
/// in git; the Connectors page writes it but never reads a header's value back.
/// `connectors.example.toml` shows the format.
#[derive(Deserialize, Default)]
#[serde(transparent)]
pub struct Connectors(BTreeMap<String, Connector>);

#[derive(Deserialize)]
struct Connector {
    url: String,
    /// The only tools of this server a model may call.
    tools: Vec<String>,
    /// Whether it is on in a new conversation. Left out, it is.
    #[serde(default = "yes")]
    default: bool,
    /// Left out of the settings' list of connectors until it shows hidden ones. Nothing else goes by it.
    #[serde(default)]
    hidden: bool,
    /// Headers every model sends.
    #[serde(default)]
    headers: BTreeMap<String, String>,
    /// A seat takes part only if it has a table here, under its own name or else its agent's;
    /// that table's headers (its own key) go on top.
    #[serde(flatten)]
    seats: BTreeMap<String, BTreeMap<String, String>>,
}

fn yes() -> bool {
    true
}

/// One connector as one model uses it.
#[derive(Clone, PartialEq, Debug)]
pub struct Mcp {
    pub name: String,
    pub url: String,
    pub tools: Vec<String>,
    pub headers: BTreeMap<String, String>,
}

/// A connector as the settings window sees and edits it. Header values never go to the page.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Link {
    /// Its table in `connectors.toml`, which is also what the models call it.
    pub name: String,
    /// The table it was read as, empty for a new one. A different `name` renames it.
    #[serde(default)]
    pub was: String,
    pub url: String,
    /// The only tools of it a model may call.
    pub tools: Vec<String>,
    /// On in new conversations.
    pub default: bool,
    /// Left out of the settings' list until it shows hidden ones.
    #[serde(default)]
    pub hidden: bool,
    /// Sent by every seat.
    #[serde(default)]
    pub headers: Vec<Header>,
    /// Who may use it, each with headers of its own.
    #[serde(default)]
    pub seats: Vec<Access>,
}

/// A seat's or an agent's table in a connector: it lets them in, and holds their own headers.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Access {
    /// A seat's name in lower case without spaces, or an agent's.
    pub table: String,
    /// The table it was read as, empty for a new one.
    #[serde(default)]
    pub was: String,
    #[serde(default)]
    pub headers: Vec<Header>,
}

/// Letters, digits and `_`: names that end up in command lines and config keys.
fn plain(name: &str) -> bool {
    !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Headers for the page: their names, and the variable a value is when it is only that.
fn shown(headers: &BTreeMap<String, String>) -> Vec<Header> {
    let header = |(name, value): (&String, &String)| Header {
        name: name.clone(),
        from: variable(value).unwrap_or_default().into(),
        unset: variable(value).is_some_and(unset),
        set: !value.trim().is_empty(),
        value: None,
    };
    headers.iter().map(header).collect()
}

/// Headers as the page holds them, with the values it left out taken from `before`.
fn kept(headers: &[Header], before: Option<&BTreeMap<String, String>>) -> BTreeMap<String, String> {
    let value = |header: &Header| {
        let old = || before.and_then(|b| b.get(header.name.trim())).cloned().unwrap_or_default();
        (header.name.trim().to_string(), header.value.clone().unwrap_or_else(old))
    };
    headers.iter().filter(|header| !header.name.trim().is_empty()).map(value).collect()
}

impl Connectors {
    /// Reads `connectors.toml` from the settings folder. No file means no connectors.
    pub fn load(base: &Path) -> Result<Connectors> {
        let file = base.join("connectors.toml");
        if !file.is_file() {
            return Ok(Connectors::default());
        }
        Connectors::parse(&std::fs::read_to_string(&file)?).with_context(|| format!("in {}", file.display()))
    }

    fn parse(text: &str) -> Result<Connectors> {
        // The parser's message would quote the line at fault, which may hold a key.
        let connectors: Connectors = toml::from_str(text).map_err(|e| anyhow::anyhow!("{}", e.message()))?;
        for (name, connector) in &connectors.0 {
            anyhow::ensure!(plain(name), "connector name \"{name}\" may only have letters, digits and _");
            for tool in &connector.tools {
                anyhow::ensure!(plain(tool), "tool name \"{tool}\" of {name} may only have letters, digits and _");
            }
        }
        Ok(connectors)
    }

    /// Every connector's name.
    pub fn names(&self) -> Vec<String> {
        self.0.keys().cloned().collect()
    }

    /// The connectors a new conversation starts with.
    pub fn defaults(&self) -> Vec<String> {
        self.0.iter().filter(|(_, connector)| connector.default).map(|(name, _)| name.clone()).collect()
    }

    /// The connectors with a table for this seat, whether or not they are on: each as the seat
    /// would use it, with the headers of the table named after the seat ("Claude 2" is
    /// `claude2`), else after its server in `providers.toml`, else after its agent.
    pub fn open_to(&self, seat: &Seat) -> Vec<Mcp> {
        let mut out = Vec::new();
        for (name, connector) in &self.0 {
            let table = |named: &str| connector.seats.iter().find(|(key, _)| turns::tag(key) == named);
            let server = Some(turns::tag(&seat.provider)).filter(|tag| !tag.is_empty());
            let own = table(&seat.who().tag())
                .or_else(|| server.and_then(|tag| table(&tag)))
                .or_else(|| table(seat.agent.key()));
            if let Some((_, own)) = own {
                let mut headers = connector.headers.clone();
                headers.extend(own.clone());
                out.push(Mcp {
                    name: name.clone(),
                    url: connector.url.clone(),
                    tools: connector.tools.clone(),
                    headers,
                });
            }
        }
        out
    }

    /// The connectors this seat may use in a conversation where those named in `on` are on:
    /// the ones open to it, less those the seat itself goes without.
    pub fn for_seat(&self, seat: &Seat, on: &[String]) -> Vec<Mcp> {
        let used = |mcp: &Mcp| on.contains(&mcp.name) && !seat.without.contains(&mcp.name);
        self.open_to(seat).into_iter().filter(used).collect()
    }

    /// The connectors for the settings window, without their headers' values.
    pub fn links(&self) -> Vec<Link> {
        let access = |(table, headers): (&String, &BTreeMap<String, String>)| Access {
            table: table.clone(),
            was: table.clone(),
            headers: shown(headers),
        };
        let link = |(name, connector): (&String, &Connector)| Link {
            name: name.clone(),
            was: name.clone(),
            url: connector.url.clone(),
            tools: connector.tools.clone(),
            default: connector.default,
            hidden: connector.hidden,
            headers: shown(&connector.headers),
            seats: connector.seats.iter().map(access).collect(),
        };
        self.0.iter().map(link).collect()
    }

    /// A connector as the settings window holds it, unsaved, as each of its tables would use
    /// it (as nobody in particular when it has none): the header values the page left out are
    /// taken from the tables it was read as. For asking the server what tools it has.
    pub fn draft(&self, link: &Link) -> Vec<(String, Mcp)> {
        let before = self.0.get(&link.was);
        let shared = kept(&link.headers, before.map(|b| &b.headers));
        let mcp = |headers| Mcp {
            name: link.name.trim().to_string(),
            url: link.url.trim().to_string(),
            tools: link.tools.clone(),
            headers,
        };
        let seat = |access: &Access| {
            let mut headers = shared.clone();
            headers.extend(kept(&access.headers, before.and_then(|b| b.seats.get(&access.was))));
            (access.table.trim().to_string(), mcp(headers))
        };
        if link.seats.is_empty() {
            return vec![(String::new(), mcp(shared.clone()))];
        }
        link.seats.iter().map(seat).collect()
    }

    /// Write these connectors to `connectors.toml`, in place of the ones there: what they leave
    /// out is removed, comments and the order of the rest stay. Returns the file as it now reads.
    pub fn save(base: &Path, links: &[Link]) -> Result<Connectors> {
        let file = base.join("connectors.toml");
        let text = if file.is_file() { std::fs::read_to_string(&file)? } else { String::new() };
        let written = Connectors::rewrite(&text, links)?;
        replace_file(&file, &written)?;
        Connectors::load(base)
    }

    /// `text` with its connectors replaced by these. Pure, for the tests.
    fn rewrite(text: &str, links: &[Link]) -> Result<String> {
        use toml_edit::{DocumentMut, Item, Table};
        // The parsers' messages quote the line at fault, which may hold a key.
        let mut doc: DocumentMut = text.parse().map_err(|_| anyhow::anyhow!("connectors.toml cannot be read"))?;
        let old = Connectors::parse(text)?;
        let header =
            |name: &str| !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || "-_".contains(c));
        let mut seen = Vec::new();
        for link in links {
            let name = link.name.trim();
            anyhow::ensure!(plain(name), "a connector's name is letters, digits and _ only");
            anyhow::ensure!(!seen.contains(&turns::tag(name)), "two connectors are called [{name}]");
            seen.push(turns::tag(name));
            let url = link.url.trim();
            anyhow::ensure!(
                url.starts_with("http://") || url.starts_with("https://"),
                "[{name}] needs an address starting with http:// or https://"
            );
            for tool in &link.tools {
                anyhow::ensure!(plain(tool), "a tool of [{name}] has a name that is not letters, digits and _");
            }
            let mut tables = Vec::new();
            for access in &link.seats {
                let table = access.table.trim();
                anyhow::ensure!(header(table), "[{name}] lets in a seat or agent with no plain name");
                anyhow::ensure!(!RESERVED.contains(&table), "[{name}.{table}] cannot be called that");
                anyhow::ensure!(!tables.contains(&turns::tag(table)), "[{name}] has two tables for {table}");
                tables.push(turns::tag(table));
            }
            let all = link.headers.iter().chain(link.seats.iter().flat_map(|access| &access.headers));
            for each in all.filter(|each| !each.name.trim().is_empty()) {
                anyhow::ensure!(header(each.name.trim()), "a header of [{name}] has no plain name");
            }
        }
        // Gone: every table the list does not keep.
        let stay: Vec<&str> = links.iter().map(|link| link.was.as_str()).filter(|was| !was.is_empty()).collect();
        let gone: Vec<String> =
            doc.iter().map(|(key, _)| key.to_string()).filter(|key| !stay.contains(&key.as_str())).collect();
        for key in gone {
            doc.remove(&key);
        }
        // Renamed tables are taken out first, so that a new name may be an old one.
        let mut moving = BTreeMap::new();
        for link in links.iter().filter(|link| !link.was.is_empty() && link.was != link.name.trim()) {
            if let Some(Item::Table(found)) = doc.remove(&link.was) {
                moving.insert(link.was.clone(), found);
            }
        }
        for link in links {
            let name = link.name.trim();
            let here = link.was == name && doc.get(name).is_some_and(Item::is_table);
            if !here {
                // New, or renamed: a renamed table moves, with its comments, under its new name.
                doc[name] = Item::Table(moving.remove(&link.was).unwrap_or_else(Table::new));
            }
            let Some(entry) = doc[name].as_table_mut() else { unreachable!("set just above") };
            write_link(entry, link, old.0.get(&link.was))?;
        }
        let written = doc.to_string();
        Connectors::parse(&written)?;
        Ok(written)
    }
}

/// What a connector's own table holds besides the tables of its seats.
const RESERVED: [&str; 5] = ["url", "tools", "default", "hidden", "headers"];

/// Set one connector's table to what the settings window sent. Values left out stay as they are.
fn write_link(entry: &mut toml_edit::Table, link: &Link, before: Option<&Connector>) -> Result<()> {
    use toml_edit::{Array, Item, Table, value};
    let name = link.name.trim();
    if before.is_none_or(|b| b.url != link.url.trim()) {
        entry["url"] = value(link.url.trim());
    }
    if before.is_none_or(|b| b.tools != link.tools) {
        entry["tools"] = value(link.tools.iter().map(String::as_str).collect::<Array>());
    }
    if link.default {
        entry.remove("default");
    } else {
        entry["default"] = value(false);
    }
    if link.hidden {
        entry["hidden"] = value(true);
    } else {
        entry.remove("hidden");
    }
    // A table of headers: values the page left out stay, headers it no longer lists go.
    let fill = |table: &mut Table, headers: &[Header], whose: &str| -> Result<()> {
        let listed: Vec<&str> = headers.iter().map(|h| h.name.trim()).filter(|n| !n.is_empty()).collect();
        let gone: Vec<String> =
            table.iter().map(|(key, _)| key.to_string()).filter(|key| !listed.contains(&key.as_str())).collect();
        for key in gone {
            table.remove(&key);
        }
        for header in headers.iter().filter(|header| !header.name.trim().is_empty()) {
            let key = header.name.trim();
            match &header.value {
                Some(said) => table[key] = value(said.as_str()),
                None => anyhow::ensure!(table.contains_key(key), "the header {key} of [{whose}] has no value"),
            }
        }
        Ok(())
    };
    let named = |headers: &[Header]| headers.iter().any(|header| !header.name.trim().is_empty());
    if named(&link.headers) {
        if !entry.get("headers").is_some_and(Item::is_table) {
            entry["headers"] = Item::Table(Table::new());
        }
        let Some(table) = entry["headers"].as_table_mut() else { unreachable!("set just above") };
        fill(table, &link.headers, &format!("{name}.headers"))?;
    } else {
        entry.remove("headers");
    }
    // The seats' tables: those not kept go, renamed ones move, as the connectors themselves do.
    let stay: Vec<&str> = link.seats.iter().map(|a| a.was.as_str()).filter(|was| !was.is_empty()).collect();
    let gone: Vec<String> = entry
        .iter()
        .filter(|(key, item)| item.is_table() && !RESERVED.contains(key) && !stay.contains(key))
        .map(|(key, _)| key.to_string())
        .collect();
    for key in gone {
        entry.remove(&key);
    }
    let mut moving = BTreeMap::new();
    for access in link.seats.iter().filter(|a| !a.was.is_empty() && a.was != a.table.trim()) {
        if let Some(Item::Table(found)) = entry.remove(&access.was) {
            moving.insert(access.was.clone(), found);
        }
    }
    for access in &link.seats {
        let key = access.table.trim();
        let here = access.was == key && entry.get(key).is_some_and(Item::is_table);
        if !here {
            entry[key] = Item::Table(moving.remove(&access.was).unwrap_or_else(Table::new));
        }
        let Some(table) = entry[key].as_table_mut() else { unreachable!("set just above") };
        fill(table, &access.headers, &format!("{name}.{key}"))?;
    }
    Ok(())
}

/// The servers that agents without a CLI are reached at, from `providers.toml`. That file holds
/// keys, so it is not in git; the Servers page writes it but never reads a key back.
/// `providers.example.toml` shows the format.
#[derive(Deserialize, Default)]
#[serde(transparent)]
pub struct Providers(BTreeMap<String, Provider>);

/// One server that replies come from, and the key for it.
#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Provider {
    /// What a new seat of it is called. Empty: the table's own name.
    #[serde(default)]
    pub name: String,
    /// Up to but not including `/chat/completions`, or `/messages` or `/responses` by its `api`.
    pub url: String,
    #[serde(default)]
    pub key: String,
    /// The model of a seat that names none.
    #[serde(default)]
    pub model: String,
    /// Sent with every request, such as a gateway's own key.
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    /// How its seats are given the tools of their connectors.
    #[serde(default)]
    pub tools: Tools,
    /// Off: its seats are hidden from Add a seat and Add an agent, as with an agent's `enabled`.
    /// Seats already in a conversation still reply through it.
    #[serde(default = "yes")]
    pub enabled: bool,
    /// Its seats are sent the conversation in turns, what a seat said itself as the assistant
    /// and the rest as the user, in place of one message holding the transcript. A small
    /// model keeps better track of which lines are its own that way.
    #[serde(default)]
    pub alternate: bool,
    /// The format its requests and answers are in.
    #[serde(default)]
    pub api: Format,
}

/// What a server speaks. The makers of Claude, GPT and Grok each have a format that gives their
/// models tools, thinking and its summary, which chat completions leaves out or half does.
#[derive(Deserialize, Serialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    /// OpenAI's chat completions, which nearly every server takes.
    #[default]
    Chat,
    /// Anthropic's Messages API.
    Messages,
    /// OpenAI's Responses API, xAI's too.
    Responses,
}

impl Format {
    /// The format as written in `providers.toml`.
    fn key(self) -> &'static str {
        match self {
            Format::Chat => "chat",
            Format::Messages => "messages",
            Format::Responses => "responses",
        }
    }
}

/// How a server is offered tools: some fail on a request that carries any.
#[derive(Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(try_from = "toml::Value")]
pub enum Tools {
    /// In the request, the way OpenAI's servers take them. `true` in the file.
    #[default]
    Sent,
    /// Described in what the model is told, which then writes its calls out as text: the
    /// request is plain conversation. `"text"` in the file.
    Text,
    /// Not at all: its seats get no connectors, whatever `connectors.toml` says. `false`.
    None,
}

impl TryFrom<toml::Value> for Tools {
    type Error = String;

    fn try_from(value: toml::Value) -> Result<Tools, String> {
        match value {
            toml::Value::Boolean(true) => Ok(Tools::Sent),
            toml::Value::Boolean(false) => Ok(Tools::None),
            toml::Value::String(word) if word == "text" => Ok(Tools::Text),
            _ => Err("tools is true, false or \"text\"".into()),
        }
    }
}

impl Providers {
    /// Reads `providers.toml` from the settings folder. No file means no providers.
    pub fn load(base: &Path) -> Result<Providers> {
        let file = base.join("providers.toml");
        if !file.is_file() {
            return Ok(Providers::default());
        }
        let read = toml::from_str(&std::fs::read_to_string(&file)?);
        // The parser's message would quote the line at fault, which may hold a key.
        read.map_err(|e| anyhow::anyhow!("{}", e.message())).with_context(|| format!("in {}", file.display()))
    }

    /// The table of this name.
    pub fn table(&self, name: &str) -> Option<&Provider> {
        self.0.get(name)
    }

    /// The server for this seat: the table its `provider` names, or without one the table named
    /// after the seat ("Gemini 2" is `gemini2`), then the one named after its agent. An Ollama
    /// seat with none of them talks to Ollama on this machine.
    pub fn for_seat(&self, seat: &Seat) -> Option<Provider> {
        let table = |named: &str| self.0.iter().find(|(key, _)| turns::tag(key) == turns::tag(named));
        if !seat.provider.is_empty() {
            return table(&seat.provider).map(|(_, provider)| provider.clone());
        }
        let found = table(&seat.who().tag()).or_else(|| table(seat.agent.key())).map(|(_, provider)| provider.clone());
        found.or_else(|| (seat.agent == Agent::Ollama).then(Provider::ollama))
    }

    /// Whether this seat talks to Ollama on this machine for want of a table.
    fn needs_no_table(&self, seat: &Seat) -> bool {
        let named = |name: &str| self.0.keys().any(|key| turns::tag(key) == turns::tag(name));
        let ollama = seat.agent == Agent::Ollama && seat.provider.is_empty();
        ollama && !named(&seat.who().tag()) && !named(seat.agent.key())
    }

    /// The `providers.toml` in `base` for one of the user's phones (`for_phone`). The Ollama some of `seats` use without
    /// a table gets one: to a phone it is a server as any other.
    pub fn handed(base: &Path, seats: &[Seat]) -> Result<(String, Secrets)> {
        let file = base.join("providers.toml");
        let text = if file.is_file() { std::fs::read_to_string(&file)? } else { String::new() };
        let (mut text, secrets) = for_phone(&text).context("in providers.toml")?;
        let here = Providers::load(base)?;
        if seats.iter().any(|seat| here.needs_no_table(seat)) {
            text += &format!("\n[{}]\nurl = \"{}\"\n", Agent::Ollama.key(), Provider::ollama().url);
        }
        Ok((text, secrets))
    }

    /// A new seat for each table not named after an agent: each server is offered as an agent.
    pub fn templates(&self) -> Vec<Seat> {
        let agent = |key: &str| Agent::ALL.iter().any(|agent| turns::tag(agent.key()) == turns::tag(key));
        let fresh = |(key, provider): (&String, &Provider)| {
            // One at the maker of a CLI's models looks and sounds like that CLI's seats.
            let (like, icon) = match provider.maker() {
                Some(Agent::Claude) => (Agent::Claude, "brands/claude"),
                Some(Agent::Gpt) => (Agent::Gpt, "brands/openai"),
                Some(Agent::Grok) => (Agent::Grok, "brands/grok"),
                _ => (Agent::Custom, ""),
            };
            Seat {
                name: if provider.name.trim().is_empty() { capital(key) } else { provider.name.trim().into() },
                provider: key.clone(),
                agent: Agent::Custom,
                icon: icon.into(),
                ..Seat::of(like)
            }
        };
        self.0.iter().filter(|(key, _)| !agent(key)).map(fresh).collect()
    }

    /// The agent and model a seat's replies come from, such as `Claude · opus`. An agent with a
    /// server of one's own goes by that server's name. No model where none is set: a CLI's own
    /// default is put in by `Engine::played_by`.
    pub fn played_by(&self, seat: &Seat) -> String {
        let (server, agent) = (self.server_of(seat), self.sent_to(seat));
        let own = seat.model.trim();
        let model = if own.is_empty() { server.as_ref().map_or("", |server| server.model.trim()) } else { own };
        if model.is_empty() { agent } else { format!("{agent} · {model}") }
    }

    /// The server a seat's replies come from. A CLI asks none, whatever table has its name.
    fn server_of(&self, seat: &Seat) -> Option<Provider> {
        if Agent::SEATED.contains(&seat.agent) { None } else { self.for_seat(seat) }
    }

    /// Who is sent what a seat is told: its agent, or its server by name.
    pub fn sent_to(&self, seat: &Seat) -> String {
        let server = self.server_of(seat);
        let named = server.as_ref().map_or("", |server| server.name.trim());
        match seat.agent {
            Agent::Custom if !named.is_empty() => named.to_string(),
            Agent::Custom if !seat.provider.trim().is_empty() => capital(seat.provider.trim()),
            agent => agent.name().to_string(),
        }
    }

    /// The same for all of these, each once.
    pub fn reached<'a>(&self, seats: impl Iterator<Item = &'a Seat>) -> Vec<String> {
        let mut all: Vec<String> = Vec::new();
        for to in seats.map(|seat| self.sent_to(seat)) {
            if !all.contains(&to) {
                all.push(to);
            }
        }
        all
    }

    /// Whether a seat of the settings may be added: it is on, and its server is not off.
    pub fn offered(&self, seat: &Seat) -> bool {
        seat.enabled && self.for_seat(seat).is_none_or(|provider| provider.enabled)
    }
}

/// "local" as "Local".
fn capital(word: &str) -> String {
    let mut chars = word.chars();
    chars.next().map(|first| first.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

impl Server {
    /// Whether what it brings to be written is no secret itself, only the name of one (`${NAME}`).
    pub fn names_secrets(&self) -> bool {
        let named = |value: &Option<String>| value.as_ref().is_none_or(|v| v.is_empty() || variable(v).is_some());
        named(&self.key) && self.headers.iter().all(|header| named(&header.value))
    }
}

impl Provider {
    /// Ollama on this machine, as it comes: no key. The model is the seat's.
    fn ollama() -> Provider {
        Provider {
            name: String::new(),
            url: "http://localhost:11434/v1".into(),
            key: String::new(),
            model: String::new(),
            headers: BTreeMap::new(),
            tools: Tools::default(),
            enabled: true,
            alternate: false,
            api: Format::default(),
        }
    }

    /// The agent whose models this is the maker's own server for, by its address.
    fn maker(&self) -> Option<Agent> {
        let host = self.url.trim().split("://").nth(1)?.split(['/', ':']).next()?.to_lowercase();
        match host.as_str() {
            "api.anthropic.com" => Some(Agent::Claude),
            "api.openai.com" => Some(Agent::Gpt),
            "api.grok.com" | "api.x.ai" => Some(Agent::Grok),
            _ => None,
        }
    }
}

/// A server as the settings window sees and edits it. Keys and header values never go to the
/// page: it is told only whether one is set, and sends a new one to replace it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Server {
    /// Its table in `providers.toml`.
    pub table: String,
    /// The table it was read as, empty for a new one. A different `table` renames it.
    #[serde(default)]
    pub was: String,
    pub name: String,
    pub url: String,
    pub model: String,
    /// "sent", "text" or "none", as `Tools`.
    pub tools: String,
    /// Whether it has a key. Never the key.
    #[serde(default)]
    pub has_key: bool,
    /// The environment variable the key is, when it is only `${NAME}`: a name, not a secret.
    #[serde(default, skip_deserializing)]
    pub key_from: String,
    /// Whether that variable is set nowhere, in the app or saved for the user or system.
    #[serde(default, skip_deserializing)]
    pub key_unset: bool,
    /// A new key: left out keeps the one there is, empty removes it.
    #[serde(default, skip_serializing)]
    pub key: Option<String>,
    #[serde(default)]
    pub headers: Vec<Header>,
    /// Offered under Add a seat, as `Provider::enabled`.
    #[serde(default = "yes")]
    pub enabled: bool,
    /// Sent the conversation in turns, as `Provider::alternate`.
    #[serde(default)]
    pub alternate: bool,
    /// The format it speaks, as `Provider::api`.
    #[serde(default)]
    pub api: Format,
}

/// An extra header of a server: its value is sent to replace the one there is, never shown.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Header {
    pub name: String,
    /// The environment variable the value is, as `Server::key_from`.
    #[serde(default, skip_deserializing)]
    pub from: String,
    /// Whether that variable is set nowhere, as `Server::key_unset`.
    #[serde(default, skip_deserializing)]
    pub unset: bool,
    /// Whether it has a value: one imported without its keys has none. Never the value.
    #[serde(default, skip_deserializing)]
    pub set: bool,
    /// A new value: left out keeps the one there is.
    #[serde(default, skip_serializing)]
    pub value: Option<String>,
}

impl Providers {
    /// The servers for the settings window, without their keys.
    pub fn servers(&self) -> Vec<Server> {
        let tools = |tools| match tools {
            Tools::Sent => "sent",
            Tools::Text => "text",
            Tools::None => "none",
        };
        let server = |(table, provider): (&String, &Provider)| Server {
            table: table.clone(),
            was: table.clone(),
            name: provider.name.clone(),
            url: provider.url.clone(),
            model: provider.model.clone(),
            tools: tools(provider.tools).into(),
            has_key: !provider.key.is_empty(),
            key_from: variable(&provider.key).unwrap_or_default().into(),
            key_unset: variable(&provider.key).is_some_and(unset),
            key: None,
            headers: provider
                .headers
                .iter()
                .map(|(name, value)| Header {
                    name: name.clone(),
                    from: variable(value).unwrap_or_default().into(),
                    unset: variable(value).is_some_and(unset),
                    set: !value.trim().is_empty(),
                    value: None,
                })
                .collect(),
            enabled: provider.enabled,
            alternate: provider.alternate,
            api: provider.api,
        };
        self.0.iter().map(server).collect()
    }

    /// A server as the settings window holds it, unsaved: what it leaves out (its key, a
    /// header's value) is taken from the table it was read as.
    pub fn draft(&self, server: &Server) -> Provider {
        let before = self.0.get(&server.was);
        let headers = server
            .headers
            .iter()
            .filter(|header| !header.name.trim().is_empty())
            .map(|header| {
                let kept = || before.and_then(|b| b.headers.get(&header.name)).cloned().unwrap_or_default();
                (header.name.trim().to_string(), header.value.clone().unwrap_or_else(kept))
            })
            .collect();
        Provider {
            name: server.name.clone(),
            url: server.url.trim().to_string(),
            key: server.key.clone().unwrap_or_else(|| before.map(|b| b.key.clone()).unwrap_or_default()),
            model: server.model.clone(),
            headers,
            tools: Tools::parse(&server.tools).unwrap_or_default(),
            enabled: server.enabled,
            alternate: server.alternate,
            api: server.api,
        }
    }

    /// The same servers, all sent the conversation in turns or none: for the probe, which
    /// compares the two.
    pub fn alternating(mut self, on: bool) -> Providers {
        self.0.values_mut().for_each(|provider| provider.alternate = on);
        self
    }

    /// Write these servers to `providers.toml`, in place of the ones there: what they leave out
    /// is removed, comments and the order of the rest stay. Returns the file as it now reads.
    pub fn save(base: &Path, servers: &[Server]) -> Result<Providers> {
        let file = base.join("providers.toml");
        let text = if file.is_file() { std::fs::read_to_string(&file)? } else { String::new() };
        let written = Providers::rewrite(&text, servers)?;
        replace_file(&file, &written)?;
        Providers::load(base)
    }

    /// `text` with its servers replaced by these. Pure, for the tests.
    fn rewrite(text: &str, servers: &[Server]) -> Result<String> {
        use toml_edit::{DocumentMut, Item, Table};
        // The parsers' messages quote the line at fault, which may hold a key.
        let mut doc: DocumentMut = text.parse().map_err(|_| anyhow::anyhow!("providers.toml cannot be read"))?;
        let old: Providers = toml::from_str(text).map_err(|e| anyhow::anyhow!("{}", e.message()))?;
        let plain =
            |word: &str| !word.is_empty() && word.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
        let mut seen = Vec::new();
        for server in servers {
            let table = server.table.trim();
            anyhow::ensure!(plain(table), "a server's table is letters, digits, - and _ only");
            anyhow::ensure!(!seen.contains(&turns::tag(table)), "two servers are called [{table}]");
            seen.push(turns::tag(table));
            let url = server.url.trim();
            anyhow::ensure!(
                url.starts_with("http://") || url.starts_with("https://"),
                "[{table}] needs an address starting with http:// or https://"
            );
            for header in &server.headers {
                anyhow::ensure!(plain(header.name.trim()), "a header of [{table}] has no plain name");
            }
            anyhow::ensure!(Tools::parse(&server.tools).is_some(), "[{table}] has no such way to take tools");
        }
        // Gone: every table the list does not keep.
        let kept: Vec<&str> = servers.iter().map(|server| server.was.as_str()).filter(|was| !was.is_empty()).collect();
        let gone: Vec<String> =
            doc.iter().map(|(key, _)| key.to_string()).filter(|key| !kept.contains(&key.as_str())).collect();
        for key in gone {
            doc.remove(&key);
        }
        // Renamed tables are taken out first, so that a new name may be an old one.
        let mut moving = BTreeMap::new();
        for server in servers.iter().filter(|server| !server.was.is_empty() && server.was != server.table.trim()) {
            if let Some(Item::Table(found)) = doc.remove(&server.was) {
                moving.insert(server.was.clone(), found);
            }
        }
        for server in servers {
            let table = server.table.trim();
            let before = old.0.get(&server.was);
            let here = server.was == table && doc.get(table).is_some_and(Item::is_table);
            if !here {
                // New, or renamed: a renamed table moves, with its comments, under its new name.
                doc[table] = Item::Table(moving.remove(&server.was).unwrap_or_else(Table::new));
            }
            let Some(entry) = doc[table].as_table_mut() else { unreachable!("set just above") };
            fill(entry, server, before)?;
        }
        let written = doc.to_string();
        toml::from_str::<Providers>(&written).map_err(|e| anyhow::anyhow!("{}", e.message()))?;
        Ok(written)
    }
}

/// `text` with each `${NAME}` in it replaced by that environment variable, so that a key or
/// header in `providers.toml` or `connectors.toml` can stay out of the file. Unset is an error.
pub fn expand(text: &str) -> Result<String> {
    let (mut out, mut rest) = (String::new(), text);
    while let Some(start) = rest.find("${") {
        let Some(len) = rest[start + 2..].find('}') else { break };
        let name = &rest[start + 2..start + 2 + len];
        out += &rest[..start];
        out += &env_var(name).ok_or_else(|| anyhow::anyhow!("the environment variable {name} is not set"))?;
        rest = &rest[start + 3 + len..];
    }
    Ok(out + rest)
}

/// Secrets the program was handed, by the name `${NAME}` has them by: on a phone, where the file with them
/// is encrypted and only Android can read it.
static HANDED: Mutex<BTreeMap<String, String>> = Mutex::new(BTreeMap::new());

/// Have `${name}` be this secret from here on, before any environment variable; none forgets it.
pub fn hand(name: &str, secret: Option<String>) {
    let mut handed = HANDED.lock().unwrap_or_else(PoisonError::into_inner);
    match secret {
        Some(secret) => handed.insert(name.into(), secret),
        None => handed.remove(name),
    };
}

/// An environment variable: one handed over (`hand`), the app's own, or else the one saved for the user or the system,
/// which the app does not have when whatever started it was started before it was set.
fn env_var(name: &str) -> Option<String> {
    let handed = HANDED.lock().unwrap_or_else(PoisonError::into_inner).get(name).cloned();
    handed.or_else(|| std::env::var(name).ok()).or_else(|| saved_var(name))
}

#[cfg(windows)]
fn saved_var(name: &str) -> Option<String> {
    use winreg::RegKey;
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    let read = |root, path: &str| RegKey::predef(root).open_subkey(path).ok()?.get_value::<String, _>(name).ok();
    read(HKEY_CURRENT_USER, "Environment")
        .or_else(|| read(HKEY_LOCAL_MACHINE, r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment"))
        .filter(|value| !value.is_empty())
}

/// The one the user's login shell sets, which an app started from the desktop's menu does not have.
#[cfg(not(windows))]
fn saved_var(name: &str) -> Option<String> {
    crate::login::var(name)
}

/// `providers.toml` or `connectors.toml` without its secrets, for a backup: a server's `key` and
/// every value in a table of a table (headers, a seat's own headers) are blanked, unless the
/// value is only `${NAME}`, which names a variable and holds no secret. Comments stay.
pub fn redact(text: &str) -> Result<String> {
    use toml_edit::{DocumentMut, Item, value};
    let mut doc: DocumentMut = text.parse().map_err(|_| anyhow::anyhow!("the file cannot be read"))?;
    let blank = |item: &mut Item| {
        if item.as_str().is_some_and(|said| !said.is_empty() && variable(said).is_none()) {
            *item = value("");
        }
    };
    for (_, entry) in doc.iter_mut() {
        let Some(entry) = entry.as_table_like_mut() else { continue };
        for (key, item) in entry.iter_mut() {
            match item.as_table_like_mut() {
                Some(inner) => inner.iter_mut().for_each(|(_, item)| blank(item)),
                None if key.get() == "key" => blank(item),
                None => {}
            }
        }
    }
    Ok(doc.to_string())
}

/// Change the address in each table of a `providers.toml`.
fn readdress(doc: &mut toml_edit::DocumentMut, change: impl Fn(&str) -> Option<String>) {
    for (_, entry) in doc.iter_mut() {
        let Some(url) = entry.as_table_like_mut().and_then(|entry| entry.get_mut("url")) else { continue };
        if let Some(new) = url.as_str().and_then(&change) {
            *url = toml_edit::value(new);
        }
    }
}

/// An address in its parts: up to the `://`, who signs in (with the `@`), the host, and the rest from its port on.
fn parts_of(url: &str) -> Option<(&str, &str, &str, &str)> {
    let start = url.find("://")? + 3;
    let end = url[start..].find(['/', '?', '#']).map_or(url.len(), |at| start + at);
    let user = url[start..end].rfind('@').map_or(start, |at| start + at + 1);
    let host = &url[user..end];
    // The colons of an IPv6 address are inside its brackets.
    let port = host.rfind(':').filter(|at| !host[*at..].contains(']')).map_or(end, |at| user + at);
    Some((&url[..start], &url[start..user], &url[user..port], &url[port..]))
}

/// Secrets by the name `${NAME}` has them by.
pub type Secrets = BTreeMap<String, String>;

/// A `providers.toml` for one of the user's phones: each key and header value goes by a new name, and what they are
/// is told apart from it. One that is set nowhere has its name alone, so that the phone says it is missing. No name or
/// password stays in an address.
pub fn for_phone(text: &str) -> Result<(String, Secrets)> {
    let mut doc: toml_edit::DocumentMut = text.parse().map_err(|_| anyhow::anyhow!("the file cannot be read"))?;
    let mut secrets = Secrets::new();
    let mut name = |item: &mut toml_edit::Item| {
        let Some(said) = item.as_str().filter(|said| !said.trim().is_empty()) else { return };
        let name = format!("KEY_{}", new_id());
        if let Ok(secret) = expand(said) {
            secrets.insert(name.clone(), secret);
        }
        *item = toml_edit::value(format!("${{{name}}}"));
    };
    for (_, entry) in doc.iter_mut() {
        let Some(entry) = entry.as_table_like_mut() else { continue };
        if let Some(key) = entry.get_mut("key") {
            name(key);
        }
        if let Some(headers) = entry.get_mut("headers").and_then(|headers| headers.as_table_like_mut()) {
            headers.iter_mut().for_each(|(_, value)| name(value));
        }
    }
    readdress(&mut doc, |url| {
        let (scheme, user, host, rest) = parts_of(url)?;
        (!user.is_empty()).then(|| format!("{scheme}{host}{rest}"))
    });
    // Whatever else could hold one.
    Ok((redact(&doc.to_string())?, secrets))
}

/// `existing` with the keys and header values it lacks taken from the tables of `imported` with the same name and
/// address: what is for one server never goes to another. Returns the text and in how many tables something was.
fn fill_tables(existing: &str, imported: &str) -> Result<(String, usize)> {
    use toml_edit::{DocumentMut, InlineTable, Item, TableLike, value};
    let read = |text: &str| text.parse::<DocumentMut>().map_err(|_| anyhow::anyhow!("the servers cannot be read"));
    let (mut doc, new) = (read(existing)?, read(imported)?);
    let address = |entry: &dyn TableLike| {
        entry.get("url").and_then(Item::as_str).unwrap_or_default().trim().trim_end_matches('/').to_string()
    };
    let fill = |to: &mut dyn TableLike, name: &str, from: Option<&Item>| {
        let from = from.and_then(Item::as_str).filter(|said| variable(said).is_some_and(|name| !unset(name)));
        let was = to.get(name).and_then(Item::as_str).unwrap_or_default();
        let lacks = was.trim().is_empty() || variable(was).is_some_and(unset);
        from.filter(|_| lacks).map(|said| to.insert(name, value(said))).is_some()
    };
    let mut filled = 0;
    for (key, item) in doc.iter_mut() {
        let Some(entry) = item.as_table_like_mut() else { continue };
        let same = new.iter().find(|(other, _)| turns::tag(other) == turns::tag(key.get()));
        let Some(from) =
            same.and_then(|(_, item)| item.as_table_like()).filter(|from| address(*from) == address(entry))
        else {
            continue;
        };
        let mut some = fill(entry, "key", from.get("key"));
        for (name, said) in from.get("headers").and_then(Item::as_table_like).iter().flat_map(|headers| headers.iter())
        {
            let headers = entry.entry("headers").or_insert(value(InlineTable::new()));
            some |= headers.as_table_like_mut().is_some_and(|headers| fill(headers, name, Some(said)));
        }
        filled += usize::from(some);
    }
    Ok((doc.to_string(), filled))
}

/// A `providers.toml` from a computer, for use on another device: what is on that computer itself is at `host`.
pub fn seen_from_afar(text: &str, host: &str) -> Result<String> {
    if host.is_empty() || !host.chars().all(|c| c.is_ascii_alphanumeric() || "-._:[]%".contains(c)) {
        anyhow::bail!("that is no address of a computer");
    }
    let mut doc: toml_edit::DocumentMut = text.parse().map_err(|_| anyhow::anyhow!("the servers cannot be read"))?;
    readdress(&mut doc, |url| {
        let (scheme, user, at, rest) = parts_of(url)?;
        let itself =
            at.eq_ignore_ascii_case("localhost") || at.starts_with("127.") || ["[::1]", "0.0.0.0"].contains(&at);
        itself.then(|| format!("{scheme}{user}{host}{rest}"))
    });
    Ok(doc.to_string())
}

/// `existing` with the tables of `imported` added that it has none of the same name for (as
/// `turns::tag` compares them). Returns the text, how many were added and how many were there.
fn add_tables(existing: &str, imported: &str, file: &str) -> Result<(String, usize, usize)> {
    use toml_edit::DocumentMut;
    // The parsers' messages quote the line at fault, which may hold a key.
    let mut doc: DocumentMut = existing.parse().map_err(|_| anyhow::anyhow!("{file} cannot be read"))?;
    let new: DocumentMut = imported.parse().map_err(|_| anyhow::anyhow!("the {file} in the backup cannot be read"))?;
    let (mut added, mut there) = (0, 0);
    for (key, item) in new.iter().filter(|(_, item)| item.is_table_like()) {
        if doc.iter().any(|(old, _)| turns::tag(old) == turns::tag(key)) {
            there += 1;
            continue;
        }
        let mut item = item.clone();
        if let Some(table) = item.as_table_mut() {
            table.set_position(None);
        }
        doc.insert(key, item);
        added += 1;
    }
    Ok((doc.to_string(), added, there))
}

/// How many tables a `providers.toml` or `connectors.toml` holds: its servers or connectors.
pub fn tables_in(text: &str) -> usize {
    text.parse::<toml_edit::DocumentMut>().map_or(0, |doc| doc.iter().filter(|(_, item)| item.is_table_like()).count())
}

/// Write `text` to `file` through a new file beside it (`<name>.new`), so a failed write leaves
/// the old one whole.
pub(crate) fn replace_file(file: &Path, text: &str) -> Result<()> {
    let mut tmp = file.as_os_str().to_owned();
    tmp.push(".new");
    let tmp = PathBuf::from(tmp);
    let mut making = std::fs::OpenOptions::new();
    making.write(true).create(true).truncate(true);
    // For its owner alone: it may hold a key.
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut making, 0o600);
    let written = making.open(&tmp).and_then(|mut new| std::io::Write::write_all(&mut new, text.as_bytes()));
    written.with_context(|| format!("writing {}", tmp.display()))?;
    std::fs::rename(&tmp, file).with_context(|| format!("writing {}", file.display()))
}

impl Providers {
    /// Add the servers of another `providers.toml` that this one has none of the same name for.
    /// Returns how many were added and how many were already there.
    pub fn add(base: &Path, imported: &str) -> Result<(usize, usize)> {
        let file = base.join("providers.toml");
        let text = if file.is_file() { std::fs::read_to_string(&file)? } else { String::new() };
        let (written, added, there) = add_tables(&text, imported, "providers.toml")?;
        toml::from_str::<Providers>(&written).map_err(|e| anyhow::anyhow!("servers: {}", e.message()))?;
        if added > 0 {
            replace_file(&file, &written)?;
        }
        Ok((added, there))
    }

    /// Give the servers here the keys and header values they lack from another `providers.toml` (`fill_tables`).
    /// Returns to how many.
    pub fn fill(base: &Path, imported: &str) -> Result<usize> {
        let file = base.join("providers.toml");
        if !file.is_file() {
            return Ok(0);
        }
        let (written, filled) = fill_tables(&std::fs::read_to_string(&file)?, imported)?;
        if filled > 0 {
            toml::from_str::<Providers>(&written).map_err(|e| anyhow::anyhow!("servers: {}", e.message()))?;
            replace_file(&file, &written)?;
        }
        Ok(filled)
    }
}

impl Connectors {
    /// Add the connectors of another `connectors.toml` that this one has none of the same name
    /// for. Returns how many were added and how many were already there.
    pub fn add(base: &Path, imported: &str) -> Result<(usize, usize)> {
        let file = base.join("connectors.toml");
        let text = if file.is_file() { std::fs::read_to_string(&file)? } else { String::new() };
        let (written, added, there) = add_tables(&text, imported, "connectors.toml")?;
        Connectors::parse(&written).context("connectors")?;
        if added > 0 {
            replace_file(&file, &written)?;
        }
        Ok((added, there))
    }
}

/// Whether the environment variable `name` is missing, so a value naming it would fail.
fn unset(name: &str) -> bool {
    env_var(name).is_none()
}

/// The variable's name, when the whole value is one `${NAME}`.
fn variable(text: &str) -> Option<&str> {
    let name = text.trim().strip_prefix("${")?.strip_suffix('}')?;
    (!name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')).then_some(name)
}

impl Provider {
    /// The key and headers with their environment variables filled in.
    pub fn expanded(mut self) -> Result<Provider> {
        self.key = expand(&self.key).context("in its key")?;
        for (name, value) in &mut self.headers {
            *value = expand(value).with_context(|| format!("in its header {name}"))?;
        }
        Ok(self)
    }
}

impl Mcp {
    /// The headers with their environment variables filled in.
    pub fn expanded(mut self) -> Result<Mcp> {
        for (name, value) in &mut self.headers {
            *value = expand(value).with_context(|| format!("in the header {name} of connector {}", self.name))?;
        }
        Ok(self)
    }
}

/// Set one server's table to what the settings window sent. Keys left out stay as they are.
fn fill(entry: &mut toml_edit::Table, server: &Server, before: Option<&Provider>) -> Result<()> {
    use toml_edit::{Item, Table, value};
    let table = server.table.trim();
    let mut text = |key: &str, word: &str| match word.trim() {
        "" => drop(entry.remove(key)),
        word => entry[key] = value(word),
    };
    text("name", &server.name);
    text("url", &server.url);
    text("model", &server.model);
    if let Some(key) = server.key.as_deref() {
        text("key", key);
    }
    match Tools::parse(&server.tools) {
        Some(Tools::Sent) | None => drop(entry.remove("tools")),
        Some(Tools::Text) => entry["tools"] = value("text"),
        Some(Tools::None) => entry["tools"] = value(false),
    }
    if server.enabled {
        entry.remove("enabled");
    } else {
        entry["enabled"] = value(false);
    }
    if server.alternate {
        entry["alternate"] = value(true);
    } else {
        entry.remove("alternate");
    }
    if server.api == Format::default() {
        entry.remove("api");
    } else {
        entry["api"] = value(server.api.key());
    }
    let mut headers = Table::new();
    for header in &server.headers {
        let name = header.name.trim();
        let kept = before.and_then(|provider| provider.headers.get(name));
        let Some(said) = header.value.as_deref().or(kept.map(String::as_str)) else {
            anyhow::bail!("the header {name} of [{table}] has no value");
        };
        headers[name] = value(said);
    }
    if headers.is_empty() {
        entry.remove("headers");
    } else {
        entry["headers"] = Item::Table(headers);
    }
    Ok(())
}

impl Tools {
    fn parse(word: &str) -> Option<Tools> {
        match word {
            "sent" => Some(Tools::Sent),
            "text" => Some(Tools::Text),
            "none" => Some(Tools::None),
            _ => None,
        }
    }
}

impl Config {
    /// How the turns of a conversation without its own way run.
    pub fn flow(&self) -> turns::Flow {
        turns::Flow { until_tagged: self.until_tagged, next_by: self.next_by }
    }
}

impl Default for Config {
    fn default() -> Self {
        Config {
            reply_cap: 4,
            until_tagged: false,
            next_by: turns::Next::Order,
            fair_rotation: true,
            whispers: false,
            open_notes: false,
            tag_space: true,
            max_seats: 8,
            reply_language: String::new(),
            request_timeout_secs: 60,
            handoff_timeout_mins: 30,
            handoff_auto: false,
            volume: 100,
            sound_volume: 100,
            mic: true,
            sound: true,
            message_sound: true,
            notifications: true,
            zoom: 100,
            appearance: crate::appearance::Appearance::default(),
            colour_messages: false,
            list_dots: true,
            list_tags: ListTags::default(),
            list_last: true,
            past_conversations: false,
            tell_time: true,
            check_updates: true,
            update_channel: Channel::default(),
            keep_empty: false,
            reply_quote: true,
            show_thinking: false,
            unfold_thinking: false,
            show_usage: false,
            show_roles: false,
            show_role_models: false,
            fold_notes: false,
            name: String::new(),
            picture: String::new(),
            colour: [255, 255, 255],
            about: String::new(),
            instructions: String::new(),
            prompt: Default::default(),
            ask_where: true,
            export_zip: false,
            stt: Stt::default(),
            kokoro: Kokoro::default(),
            workspace: Workspace::default(),
            files: Files::default(),
            editor: Editor::default(),
            terminal: Terminal::default(),
            auto: Auto::default(),
            plugins: BTreeMap::from([
                ("voice".into(), true),
                ("scenarios".into(), true),
                ("workspace".into(), true),
                ("terminal".into(), true),
                ("handoff".into(), true),
                ("phone".into(), false),
                ("git".into(), true),
                ("markdown".into(), true),
                ("diagnostics".into(), false),
                ("todos".into(), false),
                ("memories".into(), false),
                ("images".into(), false),
                ("web".into(), false),
                ("board".into(), false),
                ("dice".into(), false),
                ("reminders".into(), false),
                ("commands".into(), false),
            ]),
            hotkeys: Hotkeys::default(),
            git: Git::default(),
            diagnostics: Diagnostics::default(),
            images: Images::default(),
            web: Web::default(),
            phone: Phone::default(),
            seats: Agent::SEATED.map(Seat::of).to_vec(),
            presets: PRESETS
                .map(|(name, kind, tags, text)| Preset {
                    name: name.into(),
                    text: text.into(),
                    kind,
                    tags: tags.iter().map(|tag| tag.to_string()).collect(),
                })
                .to_vec(),
            snippets: SNIPPETS
                .map(|(name, text)| Snippet { name: name.into(), text: text.into(), tags: Vec::new() })
                .to_vec(),
            base: PathBuf::new(),
        }
    }
}

impl Default for Stt {
    fn default() -> Self {
        Stt {
            model: "models/ggml-large-v3-turbo-q8_0.bin".into(),
            languages: vec!["en".into(), "no".into()],
            silence_ms: 900,
            threshold: 0.012,
            threads: 8,
            talk_over: false,
        }
    }
}

impl Default for Kokoro {
    fn default() -> Self {
        Kokoro {
            model: "models/kokoro.onnx".into(),
            tokenizer: "models/tokenizer.json".into(),
            voices: "models/voices".into(),
            espeak: "espeak-ng".into(),
        }
    }
}

impl Default for Auto {
    fn default() -> Self {
        Auto { when: Recast::Never, name: Naming::Voice, excluded: Vec::new(), colour: false }
    }
}

impl Auto {
    /// As the engine on a phone begins: names and colours at random.
    pub fn own() -> Self {
        Auto { when: Recast::Always, name: Naming::Random, colour: true, ..Auto::default() }
    }
}

/// Beside the settings of a phone's own engine once they have had `Auto::own`.
const AUTO_BEGUN: &str = "auto-begun";
/// Beside any settings once the old default for `reply_language`, English, was taken out of them.
const LANGUAGE_BEGUN: &str = "language-begun";

/// Settings saved while English was the default have it written in them, chosen or not. Take it out once, so that
/// replies are in the user's language; whoever sets English after that keeps it. The rest of the file stays as it is.
fn free_language(base: &Path) -> Result<()> {
    let (file, begun) = (base.join("roundtable.toml"), base.join(LANGUAGE_BEGUN));
    if begun.is_file() {
        return Ok(());
    }
    if file.is_file() {
        // One that cannot be read is reported by who loads it.
        let Ok(mut doc) = std::fs::read_to_string(&file)?.parse::<toml_edit::DocumentMut>() else { return Ok(()) };
        if doc.get("reply_language").and_then(|language| language.as_str()) == Some("English") {
            doc["reply_language"] = toml_edit::value("");
            replace_file(&file, &doc.to_string())?;
        }
    }
    std::fs::write(begun, "")?;
    Ok(())
}

impl Default for Seat {
    fn default() -> Self {
        Seat::of(Agent::Claude)
    }
}

impl Seat {
    /// A seat for this agent as it comes: the agent's name, voice and colour.
    pub fn of(agent: Agent) -> Seat {
        let (voice, colour) = match agent {
            Agent::Claude => ("bf_emma", [224, 138, 92]),
            Agent::Gpt => ("af_heart", [64, 176, 140]),
            Agent::Grok => ("af_bella", [155, 135, 245]),
            Agent::Gemini => ("am_michael", [92, 150, 245]),
            Agent::Deepseek => ("bm_george", [110, 125, 250]),
            Agent::Ollama => ("am_puck", [190, 190, 200]),
            Agent::Custom => ("af_kore", [230, 180, 80]),
        };
        Seat {
            name: agent.name().into(),
            id: String::new(),
            agent,
            enabled: true,
            model: String::new(),
            provider: String::new(),
            thinking: String::new(),
            engine: "kokoro".into(),
            voice: voice.into(),
            speed: 1.0,
            instructions: String::new(),
            colour,
            icon: String::new(),
            without: Vec::new(),
            files: false,
            reacts: false,
            exempt: false,
            context: None,
            tags: Vec::new(),
            groups: Vec::new(),
        }
    }

    pub fn who(&self) -> Who {
        Who::new(&self.name)
    }

    /// The icon the window draws: the one picked if it names a vendored file, else the
    /// agent's logo. It ends up in a CSS `url()`, so nothing else gets through.
    pub fn icon(&self) -> &str {
        let file = |name: &str| {
            !name.is_empty() && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        };
        match self.icon.split_once('/') {
            Some(("lucide" | "brands", name)) if file(name) => &self.icon,
            _ => self.agent.key(),
        }
    }
}

impl Config {
    /// Looks for `roundtable.toml` or a `models` folder in the working directory, then beside
    /// the executable and up to three folders above it, then in the source folder.
    pub fn load() -> Result<Config> {
        let mut places = vec![std::env::current_dir()?];
        if let Ok(exe) = crate::backend::own_exe() {
            places.extend(exe.ancestors().skip(1).take(4).map(Path::to_path_buf));
        }
        // Last resort: the folder this was built from, since build output lives elsewhere.
        places.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")));
        let base = places
            .iter()
            .find(|p| p.join("roundtable.toml").is_file() || p.join("models").is_dir())
            .cloned()
            .unwrap_or_else(|| places[0].clone());
        // A folder that cannot be written to is no reason not to start.
        if let Err(e) = free_language(&base) {
            eprintln!("the reply language was left as it is: {e:#}");
        }
        Config::load_from(base)
    }

    /// The settings in `base`, or the defaults where it has none.
    pub fn load_from(base: PathBuf) -> Result<Config> {
        let file = base.join("roundtable.toml");
        let mut config = if file.is_file() {
            let text = std::fs::read_to_string(&file)?;
            Config::parse(&text).with_context(|| format!("in {}", file.display()))?
        } else {
            Config::default()
        };
        config.reply_cap = config.reply_cap.clamp(1, MAX_REPLY_CAP);
        config.volume = config.volume.min(100);
        config.sound_volume = config.sound_volume.min(100);
        config.zoom = config.zoom.clamp(*ZOOM.start(), *ZOOM.end());
        config.base = base;
        Ok(config)
    }

    /// The settings of the engine on a phone, in `base`. It begins with no agents, since there are no CLIs,
    /// and without the parts that need a computer. Settings from before `Auto::own` that still have the default
    /// in its place are given it, once: whoever turns it off then keeps it off.
    pub fn load_own(base: PathBuf) -> Result<Config> {
        if !base.join("roundtable.toml").is_file() {
            let mut config = Config { base: base.clone(), seats: Vec::new(), auto: Auto::own(), ..Config::default() };
            config.plugins.values_mut().for_each(|on| *on = false);
            config.save()?;
        }
        let begun = base.join(AUTO_BEGUN);
        free_language(&base)?;
        let mut config = Config::load_from(base)?;
        if !begun.is_file() {
            if config.auto == Auto::default() {
                config.auto = Auto::own();
                config.save()?;
            }
            std::fs::write(begun, "")?;
        }
        Ok(config)
    }

    /// Reads settings. What the text leaves out is the default for its own place: a seat
    /// with no colour has its agent's colour. With no seats in the text, the table is the
    /// default one.
    pub fn parse(text: &str) -> Result<Config> {
        let mut file: toml::Table = text.parse()?;
        // As written before seats were a list: one table for each agent.
        if !file.contains_key("seat") && Agent::SEATED.iter().any(|agent| file.contains_key(agent.key())) {
            let seats = Agent::SEATED.map(|agent| match file.remove(agent.key()) {
                Some(toml::Value::Table(mut seat)) => {
                    seat.insert("agent".into(), agent.key().into());
                    Ok(toml::Value::Table(seat))
                }
                Some(_) => anyhow::bail!("{} is not a table", agent.key()),
                None => Ok(toml::Value::try_from(Seat::of(agent))?),
            });
            file.insert("seat".into(), toml::Value::Array(seats.into_iter().collect::<Result<_>>()?));
        }
        if let Some(toml::Value::Array(seats)) = file.get_mut("seat") {
            for seat in seats {
                let toml::Value::Table(given) = std::mem::replace(seat, toml::Value::Boolean(false)) else {
                    anyhow::bail!("a seat is not a table");
                };
                let agent: Agent = given.get("agent").cloned().context("a seat has no agent")?.try_into()?;
                let mut whole = toml::Table::try_from(Seat::of(agent))?;
                overlay(&mut whole, given);
                *seat = toml::Value::Table(whole);
            }
        }
        if let Some(toml::Value::Array(presets)) = file.get_mut("preset") {
            presets.iter_mut().filter_map(toml::Value::as_table_mut).for_each(kind_from_tags);
        }
        // As written while phones had a switch of their own.
        if let Some(toml::Value::Table(phone)) = file.get_mut("phone")
            && let Some(on) = phone.remove("enabled")
            && let toml::Value::Table(plugins) = file.entry("plugins").or_insert_with(|| toml::Table::new().into())
        {
            plugins.entry("phone").or_insert(on);
        }
        // As written while one volume was for everything.
        if let Some(volume) = file.get("volume").cloned() {
            file.entry("sound_volume").or_insert(volume);
        }
        let mut whole = toml::Table::try_from(Config::default())?;
        overlay(&mut whole, file);
        let mut config: Config = whole.try_into()?;
        config.tidy();
        Ok(config)
    }

    /// Makes the seats fit to sit: names of letters, digits and spaces that no two share and
    /// that are not yours (`turns::reserved`), and a seat limit in range.
    pub fn tidy(&mut self) {
        self.max_seats = self.max_seats.clamp(1, MAX_SEATS_LIMIT);
        self.zoom = self.zoom.clamp(*ZOOM.start(), *ZOOM.end());
        self.volume = self.volume.min(100);
        self.sound_volume = self.sound_volume.min(100);
        self.appearance.tidy();
        for sites in [&mut self.web.sites, &mut self.web.local] {
            let typed = std::mem::take(sites);
            for site in typed.iter().filter_map(|site| crate::web::site(site)) {
                if !sites.contains(&site) {
                    sites.push(site);
                }
            }
        }
        self.images.steps = self.images.steps.clamp(1, 150);
        self.images.cfg = if self.images.cfg.is_finite() { self.images.cfg.clamp(0.0, 30.0) } else { 6.0 };
        self.git.fetch_mins = self.git.fetch_mins.min(MAX_FETCH_MINS);
        self.editor.indent = self.editor.indent.clamp(INDENT.0, INDENT.1);
        self.terminal.scrollback = self.terminal.scrollback.clamp(SCROLLBACK.0, SCROLLBACK.1);
        self.terminal.args.retain(|arg| !arg.trim().is_empty());
        self.phone.port = self.phone.port.max(1024);
        self.phone.address = self.phone.address.trim().to_string();
        self.name = plain_name(&self.name);
        self.prompt = std::mem::take(&mut self.prompt)
            .into_iter()
            .filter_map(|(key, own)| crate::prompt::kept(&key, &own).map(|own| (key, own)))
            .collect();
        self.picture = self.picture.trim().chars().take(MAX_PICTURE_CHARS).collect();
        self.presets.retain(|preset| !preset.name.trim().is_empty() || !preset.text.trim().is_empty());
        self.snippets.retain(|snippet| !snippet.name.trim().is_empty() || !snippet.text.trim().is_empty());
        self.presets.iter_mut().for_each(|preset| preset.tags = tags(&preset.tags));
        self.snippets.iter_mut().for_each(|snippet| snippet.tags = tags(&snippet.tags));
        let mut taken = turns::reserved(&self.me());
        let mut ids = std::collections::BTreeSet::new();
        for seat in &mut self.seats {
            // A copy of an agent is another one: it has none of its memories.
            if !seat.id.is_empty() && !ids.insert(seat.id.clone()) {
                seat.id.clear();
            }
            let plain = plain_name(&seat.name);
            let base = if plain.is_empty() { seat.agent.name().to_string() } else { plain };
            seat.name = free_name(&base, &taken);
            seat.tags = tags(&seat.tags);
            seat.groups = tags(&seat.groups);
            taken.push(seat.who().tag());
        }
    }

    /// Writes the settings back to `roundtable.toml`. Comments in the file are not kept.
    pub fn save(&self) -> Result<()> {
        let file = self.base.join("roundtable.toml");
        replace_file(&file, &toml::to_string(self)?)
    }

    /// Names of the voice files in the voices folder, and of the app's blends (`tts::BLENDS`)
    /// whose voices are there.
    pub fn voices(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(self.path(&self.kokoro.voices))
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.extension().is_some_and(|e| e == "bin"))
            .filter_map(|path| Some(path.file_stem()?.to_string_lossy().into_owned()))
            .collect();
        let blends = crate::tts::BLENDS
            .iter()
            .filter(|(_, parts)| parts.iter().all(|(part, _)| names.iter().any(|n| n == part)));
        let blends: Vec<String> =
            blends.map(|(name, _)| name.to_string()).filter(|name| !names.contains(name)).collect();
        names.extend(blends);
        names.sort();
        names
    }

    /// The seat with this name. None for somebody who spoke in an earlier conversation and
    /// has since left the table or been renamed.
    pub fn seat(&self, who: Who) -> Option<&Seat> {
        self.seats.iter().find(|seat| seat.who() == who)
    }

    /// A seat's colour in the window: grey for somebody who has left the table.
    pub fn colour_of(&self, who: Who) -> [u8; 3] {
        self.seat(who).map_or([200, 200, 200], |seat| seat.colour)
    }

    /// What the models call you: the name you set, else your account's name on this computer, else "Me".
    pub fn me(&self) -> String {
        let account = std::env::var(if cfg!(windows) { "USERNAME" } else { "USER" });
        let account = account.map(|name| plain_name(&name)).unwrap_or_default();
        [plain_name(&self.name), account]
            .into_iter()
            .find(|name| !turns::tag(name).is_empty())
            .unwrap_or_else(|| "Me".into())
    }

    /// The seats that are not hidden, in seating order.
    pub fn enabled(&self) -> Vec<Who> {
        self.seats.iter().filter(|seat| seat.enabled).map(Seat::who).collect()
    }

    pub fn path(&self, relative: &Path) -> PathBuf {
        self.base.join(relative)
    }
}

/// A name as a seat may have it: letters, digits and single spaces, and not too long.
pub fn plain_name(name: &str) -> String {
    let plain: String = name.chars().filter(|c| c.is_alphanumeric() || *c == ' ').collect();
    let plain: String = plain.split_whitespace().collect::<Vec<_>>().join(" ");
    plain.chars().take(MAX_NAME_CHARS).collect::<String>().trim().to_string()
}

/// `base`, or if somebody with one of the `taken` tags has that name, `base` with the first
/// free number: "Claude 2".
pub fn free_name(base: &str, taken: &[String]) -> String {
    let numbered = |n: usize| if n == 1 { base.to_string() } else { format!("{base} {n}") };
    (1..).map(numbered).find(|name| !taken.contains(&turns::tag(name))).unwrap_or_else(|| base.to_string())
}

/// The name and voice a seat gets when it is added to a conversation: its own, or as `auto`
/// says a name nobody with one of the `taken` tags has and a voice none of those `here` (who is
/// in the conversation) speaks with. `voices` are the ones there are; `roll` is any number.
pub fn recast(
    seat: &Seat,
    here: &[&Seat],
    taken: &[String],
    voices: &[String],
    auto: &Auto,
    roll: u64,
) -> (String, String) {
    let used = |voice: &str| here.iter().any(|other| other.voice == voice);
    let (new_name, new_voice) = match auto.when {
        Recast::Never => (false, false),
        Recast::Clash => (taken.contains(&turns::tag(&seat.name)), used(&seat.voice)),
        Recast::Always => (true, true),
    };
    let mut voice = seat.voice.clone();
    if new_voice && seat.engine == "kokoro" {
        let offered: Vec<&String> = voices.iter().filter(|voice| !auto.excluded.contains(voice)).collect();
        let free: Vec<&String> = offered.iter().copied().filter(|voice| !used(voice)).collect();
        // With every voice in use, two seats share one.
        let pool = if free.is_empty() { offered } else { free };
        if !pool.is_empty() {
            voice = pool[roll as usize % pool.len()].clone();
        }
    }
    if !new_name {
        return (free_name(&seat.name, taken), voice);
    }
    // "af_bella" is American, female, Bella.
    let (kind, spoken) = voice.split_once('_').unwrap_or(("", ""));
    let mut letters = spoken.chars();
    let spoken: String = letters.next().into_iter().flat_map(char::to_uppercase).chain(letters).collect();
    let name = match auto.name {
        Naming::Voice => spoken,
        Naming::Agent if !spoken.is_empty() => format!("{} {spoken}", seat.name),
        Naming::Random => {
            let pool: Vec<&str> = match kind.chars().nth(1) {
                Some('f') => FEMALE_NAMES.to_vec(),
                Some('m') => MALE_NAMES.to_vec(),
                _ => FEMALE_NAMES.iter().chain(MALE_NAMES).copied().collect(),
            };
            let free: Vec<&str> = pool.iter().copied().filter(|name| !taken.contains(&turns::tag(name))).collect();
            let pool = if free.is_empty() { pool } else { free };
            pool[(roll >> 32) as usize % pool.len()].to_string()
        }
        Naming::Agent | Naming::Numbered => String::new(),
    };
    let name = plain_name(&name);
    (free_name(if name.is_empty() { &seat.name } else { &name }, taken), voice)
}

/// A colour for a seat added to a conversation: a hue at random, as far as can be from the hues
/// of those `here`, light enough to read on the dark window. `roll` is any number.
pub fn random_colour(here: &[&Seat], roll: u64) -> [u8; 3] {
    const STEPS: u32 = 24;
    let gap = |a: f32, b: f32| (a - b).abs().min(360.0 - (a - b).abs());
    let near = |hue: f32| here.iter().map(|seat| gap(hue, hue_of(seat.colour))).fold(360.0, f32::min);
    let hues: Vec<f32> = (0..STEPS).map(|step| (step * 360 / STEPS) as f32).collect();
    let best = hues.iter().map(|hue| near(*hue)).fold(0.0, f32::max);
    // Every hue at least 40 degrees from the others is as good as the next; else the farthest.
    let pool: Vec<f32> = hues.into_iter().filter(|hue| near(*hue) >= best.min(40.0)).collect();
    hsl(pool[(roll >> 48) as usize % pool.len()], 0.65, 0.66)
}

/// The hue of a colour, in degrees.
fn hue_of([r, g, b]: [u8; 3]) -> f32 {
    let [r, g, b] = [r, g, b].map(|c| f32::from(c) / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let span = max - min;
    let hue = if span == 0.0 {
        0.0
    } else if max == r {
        60.0 * ((g - b) / span)
    } else if max == g {
        60.0 * ((b - r) / span + 2.0)
    } else {
        60.0 * ((r - g) / span + 4.0)
    };
    hue.rem_euclid(360.0)
}

/// A colour from hue (degrees), saturation and lightness (0 to 1).
fn hsl(hue: f32, saturation: f32, lightness: f32) -> [u8; 3] {
    let chroma = (1.0 - (2.0 * lightness - 1.0).abs()) * saturation;
    let x = chroma * (1.0 - ((hue / 60.0) % 2.0 - 1.0).abs());
    let (r, g, b) = match (hue / 60.0) as u32 {
        0 => (chroma, x, 0.0),
        1 => (x, chroma, 0.0),
        2 => (0.0, chroma, x),
        3 => (0.0, x, chroma),
        4 => (x, 0.0, chroma),
        _ => (chroma, 0.0, x),
    };
    let m = lightness - chroma / 2.0;
    [r, g, b].map(|c| ((c + m) * 255.0).round() as u8)
}

/// Puts every value of `from` into `onto`, table by table, leaving what `from` lacks.
fn overlay(onto: &mut toml::Table, from: toml::Table) {
    for (key, value) in from {
        match (onto.get_mut(&key), value) {
            (Some(toml::Value::Table(kept)), toml::Value::Table(new)) => overlay(kept, new),
            (_, value) => drop(onto.insert(key, value)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn who(name: &str) -> Who {
        Who::new(name)
    }

    #[test]
    fn a_seat_is_played_by_its_agent_and_model() {
        let providers: Providers = toml::from_str(
            r#"
            [claude]
            url = "http://SECRET"
            model = "not-a-clis"
            [gemini]
            url = "http://SECRET"
            key = "SECRET"
            model = "flash"
            [box]
            url = "http://SECRET"
            [gate]
            name = "The Gate"
            url = "http://SECRET"
            "#,
        )
        .unwrap();
        let by = |agent, provider: &str, model: &str| {
            providers.played_by(&Seat { provider: provider.into(), model: model.into(), ..Seat::of(agent) })
        };
        assert_eq!(by(Agent::Claude, "", " opus "), "Claude · opus");
        assert_eq!(by(Agent::Claude, "", ""), "Claude");
        assert_eq!(by(Agent::Gemini, "", ""), "Gemini · flash");
        assert_eq!(by(Agent::Gemini, "", "pro"), "Gemini · pro");
        assert_eq!(by(Agent::Custom, "box", "m"), "Box · m");
        assert_eq!(by(Agent::Custom, "gate", ""), "The Gate");
        assert_eq!(by(Agent::Custom, "", ""), "Custom");
    }

    #[test]
    fn saved_settings_load_back_unchanged() {
        let mut config = Config { reply_cap: 7, ..Config::default() };
        config.seats[1].voice = "af_bella".into();
        config.seats[2].enabled = false;
        config.seats.push(Seat { name: "Haiku".into(), model: "haiku".into(), ..Seat::of(Agent::Claude) });
        config.sound = false;
        config.message_sound = false;
        config.zoom = 125;
        config.appearance.theme = "light".into();
        config.appearance.colours.insert("accent".into(), [9, 8, 7]);
        config.appearance.code_font = "Cascadia Code".into();
        config.appearance.density = crate::appearance::Density::Compact;
        config.appearance.message_width = 0;
        config.git = Git { diff: DiffStyle::Split, fetch_mins: 15 };
        config.workspace = Workspace { editor: Side::Left, tree: Tree::Edge, terminal: Dock::Wide };
        config.files = Files { ignored: false, colours: false, rows: Rows::Roomy, open_projects: false };
        config.editor = Editor { wrap: true, line_numbers: false, tabs: true, indent: 2, detect_indent: false };
        config.terminal = Terminal {
            shell: "bash.exe".into(),
            args: vec!["--login".into()],
            close_on_switch: false,
            scrollback: 900,
            cursor: Cursor::Bar,
            blink: false,
            copy_on_select: true,
        };
        config.colour = [1, 2, 3];
        config.seats[1].colour = [4, 5, 6];
        config.colour_messages = true;
        config.list_dots = false;
        config.list_tags = ListTags::Hover;
        config.list_last = false;
        config.reply_quote = false;
        config.show_thinking = true;
        config.unfold_thinking = true;
        config.show_usage = true;
        config.tell_time = false;
        config.show_roles = true;
        config.show_role_models = true;
        config.fold_notes = true;
        config.whispers = true;
        config.open_notes = true;
        config.tag_space = false;
        config.fair_rotation = false;
        config.seats[1].exempt = true;
        config.seats[1].reacts = true;
        config.seats[2].context = Some(256_000);
        config.instructions = "Be blunt.\nKeep chess chat to the move.".into();
        config.stt.languages = vec!["no".into()];
        config.seats[2].instructions = "Be the sceptic.".into();
        assert_eq!(config.seat(who("Grok")).unwrap().instructions, "Be the sceptic.");
        assert_eq!(config.seat(who("GPT")).unwrap().instructions, "");
        let loaded = Config::parse(&toml::to_string(&config).unwrap()).unwrap();
        assert!(loaded == config);
        assert_eq!(loaded.enabled(), [who("Claude"), who("GPT"), who("Haiku")]);
    }

    #[test]
    fn a_random_colour_keeps_away_from_the_others() {
        assert_eq!(hsl(0.0, 0.65, 0.66), [225, 112, 112]);
        assert!((hue_of(hsl(210.0, 0.65, 0.66)) - 210.0).abs() < 1.0);
        let red = Seat { colour: [225, 112, 112], ..Seat::of(Agent::Claude) };
        let cyan = Seat { colour: hsl(180.0, 0.65, 0.66), ..Seat::of(Agent::Gpt) };
        for roll in 0..64u64 {
            let hue = hue_of(random_colour(&[&red, &cyan], roll << 48));
            let gap = |a: f32| (hue - a).abs().min(360.0 - (hue - a).abs());
            assert!(gap(0.0) >= 39.0 && gap(180.0) >= 39.0, "{hue}");
        }
        // Twenty-four seats, one hue each.
        let mut seats: Vec<Seat> = Vec::new();
        for roll in 0..24u64 {
            let here: Vec<&Seat> = seats.iter().collect();
            let colour = random_colour(&here, roll << 48);
            assert!(seats.iter().all(|seat| seat.colour != colour));
            seats.push(Seat { colour, ..red.clone() });
        }
    }

    #[test]
    fn random_names_are_distinct_and_plain() {
        let all: Vec<&str> = FEMALE_NAMES.iter().chain(MALE_NAMES).copied().collect();
        let tags: std::collections::HashSet<String> = all.iter().map(|name| turns::tag(name)).collect();
        assert_eq!(tags.len(), all.len(), "a name is in the pools twice");
        assert!(all.iter().all(|name| plain_name(name) == *name));
        assert!(Agent::ALL.iter().all(|agent| !tags.contains(&turns::tag(&Seat::of(*agent).name))));
    }

    #[test]
    fn an_added_seat_gets_a_name_and_a_voice_of_its_own() {
        let voices: Vec<String> = ["af_bella", "am_adam", "bf_emma", "bm_george"].map(String::from).to_vec();
        let claude = Seat::of(Agent::Claude); // bf_emma
        let grok = Seat::of(Agent::Grok); // af_bella
        let taken = |seats: &[&Seat]| seats.iter().map(|seat| seat.who().tag()).collect::<Vec<_>>();
        let auto = |when, name| Auto { when, name, excluded: vec!["am_adam".into()], colour: false };
        let cast =
            |seat: &Seat, here: &[&Seat], auto: &Auto, roll| recast(seat, here, &taken(here), &voices, auto, roll);

        // Off, it is as it was: a number, the same voice.
        let never = auto(Recast::Never, Naming::Voice);
        assert_eq!(cast(&claude, &[&claude], &never, 0), ("Claude 2".into(), "bf_emma".into()));

        // On a clash only what clashes changes, and never to an excluded or a used voice.
        let clash = auto(Recast::Clash, Naming::Voice);
        assert_eq!(cast(&claude, &[&grok], &clash, 0), ("Claude".into(), "bf_emma".into()));
        for roll in 0..8 {
            assert_eq!(cast(&claude, &[&claude, &grok], &clash, roll), ("George".into(), "bm_george".into()));
        }
        let borrowed = Seat { voice: "bf_emma".into(), ..grok.clone() };
        assert_eq!(cast(&borrowed, &[&claude], &clash, 0), ("Grok".into(), "af_bella".into()));
        let renamed = Seat { voice: "bm_george".into(), ..claude.clone() };
        assert_eq!(cast(&claude, &[&renamed], &clash, 0), ("Emma".into(), "bf_emma".into()));

        // Always, the first one too. The name follows the voice.
        let always = auto(Recast::Always, Naming::Voice);
        assert_eq!(cast(&claude, &[], &always, 0), ("Bella".into(), "af_bella".into()));
        assert_eq!(cast(&claude, &[], &always, 1), ("Emma".into(), "bf_emma".into()));
        assert_eq!(
            cast(&claude, &[], &auto(Recast::Always, Naming::Agent), 2),
            ("Claude George".into(), "bm_george".into())
        );
        assert_eq!(
            cast(&claude, &[], &auto(Recast::Always, Naming::Numbered), 2),
            ("Claude".into(), "bm_george".into())
        );
        let (name, voice) = cast(&claude, &[], &auto(Recast::Always, Naming::Random), 2 + (3 << 32));
        assert_eq!((name.as_str(), voice.as_str()), (MALE_NAMES[3], "bm_george"));

        // A name somebody has gets a number, and with every voice in use one is shared.
        let bella = Seat { name: "Bella".into(), ..grok.clone() };
        let one = Auto { excluded: vec!["am_adam".into(), "bf_emma".into(), "bm_george".into()], ..always.clone() };
        assert_eq!(cast(&claude, &[&bella], &one, 5), ("Bella 2".into(), "af_bella".into()));
        // With nothing to pick from the seat keeps its voice.
        let none = Auto { excluded: voices.clone(), ..always };
        assert_eq!(cast(&claude, &[], &none, 5), ("Emma".into(), "bf_emma".into()));
    }

    #[test]
    fn a_seat_draws_a_vendored_icon_or_else_its_agents() {
        let config = Config::parse("[[seat]]\nagent = \"grok\"\nicon = \"lucide/cat\"").unwrap();
        assert_eq!(config.seats[0].icon(), "lucide/cat");
        let with = |icon: &str| Seat { icon: icon.into(), ..Seat::of(Agent::Gpt) };
        assert_eq!(with("brands/openai").icon(), "brands/openai");
        for bad in ["", "cat", "lucide/", "lucide/../x", "lucide/Cat", "other/cat", "brands/a)b", "lucide/a/b"] {
            assert_eq!(with(bad).icon(), "gpt", "{bad}");
        }
        // Left out, it is not written back.
        assert!(!toml::to_string(&Seat::of(Agent::Gpt)).unwrap().contains("icon"));
    }

    #[test]
    fn a_seat_keeps_its_own_defaults_for_what_the_file_leaves_out() {
        let config = Config::parse(
            "[[seat]]\nagent = \"grok\"\ncolour = [1, 2, 3]\n\n[[seat]]\nagent = \"claude\"\nname = \"Opus\"\nspeed = 1.2\n\n\
             [[seat]]\nagent = \"claude\"\n\n[stt]\nthreads = 2",
        )
        .unwrap();
        let shipped = Config::default();
        let [grok, opus, claude] = &config.seats[..] else { panic!("three seats") };
        assert_eq!((grok.name.as_str(), grok.colour, &grok.voice), ("Grok", [1, 2, 3], &shipped.seats[2].voice));
        assert_eq!((opus.name.as_str(), opus.speed, opus.colour), ("Opus", 1.2, shipped.seats[0].colour));
        assert!(*claude == shipped.seats[0]);
        assert_eq!((config.stt.threads, config.stt.silence_ms), (2, shipped.stt.silence_ms));
        // No seats in the file is the table as shipped.
        assert!(Config::parse("zoom = 110").unwrap().seats == shipped.seats);
        // A setting that does not exist is still refused, and so is a seat without an agent.
        assert!(Config::parse("[[seat]]\nagent = \"claude\"\ncolor = [1, 2, 3]").is_err());
        assert!(Config::parse("[[seat]]\nname = \"Opus\"").is_err());
        assert!(Config::parse("[[seat]]\nagent = \"mistral\"").is_err());
    }

    #[test]
    fn settings_from_before_seats_were_a_list_are_still_read() {
        let config = Config::parse("reply_cap = 9\n\n[grok]\nenabled = false\n\n[claude]\nspeed = 1.2").unwrap();
        let shipped = Config::default();
        assert_eq!(config.reply_cap, 9);
        assert_eq!(config.enabled(), [who("Claude"), who("GPT")]);
        assert_eq!((config.seats[0].speed, config.seats[0].colour), (1.2, shipped.seats[0].colour));
        assert!(config.seats[1] == shipped.seats[1]);
        assert_eq!((config.seats[2].agent, &config.seats[2].voice), (Agent::Grok, &shipped.seats[2].voice));
    }

    #[test]
    fn no_two_seats_share_a_name() {
        let mut config = Config { name: " Ada! ".into(), ..Config::default() };
        config.seats.push(Seat::of(Agent::Claude));
        config.seats.push(Seat { name: " claude  2 ".into(), ..Seat::of(Agent::Gpt) });
        config.seats.push(Seat { name: "Ada".into(), ..Seat::of(Agent::Grok) });
        config.seats.push(Seat { name: "@!".into(), ..Seat::of(Agent::Grok) });
        config.seats.push(Seat { name: "Dr. Opus-4".into(), ..Seat::of(Agent::Claude) });
        config.tidy();
        let names: Vec<&str> = config.seats.iter().map(|seat| seat.name.as_str()).collect();
        assert_eq!(names, ["Claude", "GPT", "Grok", "Claude 2", "claude 2 2", "Ada 2", "Grok 2", "Dr Opus4"]);
        // Your name is yours, and a model's note to the moderator is for you, so no seat is
        // called either.
        assert_eq!((config.name.as_str(), config.me()), ("Ada", "Ada".to_string()));
        config.seats[7].name = "Moderator".into();
        config.tidy();
        assert_eq!(config.seats[7].name, "Moderator 2");
        config.seats.extend(vec![Seat::of(Agent::Gpt); 5]);
        config.max_seats = 99;
        config.tidy();
        // The settings list any number of agents: only a conversation has a limit.
        assert_eq!((config.seats.len(), config.max_seats), (13, MAX_SEATS_LIMIT));
        config.max_seats = 0;
        config.tidy();
        assert_eq!(config.max_seats, 1);
    }

    #[test]
    fn a_seat_finds_its_own_provider_or_its_agents() {
        let providers: Providers = toml::from_str(include_str!("../providers.example.toml")).unwrap();
        let seat = |name: &str, agent| Seat { name: name.into(), ..Seat::of(agent) };
        let url = |seat: &Seat| providers.for_seat(seat).map(|provider| provider.url);
        assert_eq!(url(&Seat::of(Agent::Deepseek)).as_deref(), Some("https://api.deepseek.com"));
        assert_eq!(url(&seat("Flash", Agent::Gemini)), url(&Seat::of(Agent::Gemini)));
        assert_eq!(url(&seat("Local", Agent::Deepseek)).as_deref(), Some("http://localhost:1234/v1"));
        assert_eq!(url(&Seat::of(Agent::Claude)), None);
        assert!(toml::from_str::<Providers>("[gemini]\nkey = \"k\"").is_err());
        // The table a seat names counts before its name and its agent.
        let picked = Seat { provider: "deepseek".into(), ..seat("Local", Agent::Gemini) };
        assert_eq!(url(&picked).as_deref(), Some("https://api.deepseek.com"));
        assert_eq!(url(&Seat { provider: "nowhere".into(), ..Seat::of(Agent::Gemini) }), None);
        // Ollama needs no table; a custom seat needs one.
        assert_eq!(url(&Seat::of(Agent::Ollama)).as_deref(), Some("http://localhost:11434/v1"));
        assert_eq!(
            Providers::default().for_seat(&Seat::of(Agent::Ollama)).map(|p| p.url),
            url(&Seat::of(Agent::Ollama))
        );
        assert_eq!(url(&Seat::of(Agent::Custom)), None);
    }

    #[test]
    fn an_unsaved_server_keeps_the_secrets_it_does_not_change() {
        let providers: Providers =
            toml::from_str("[box]\nurl = \"a\"\nkey = \"old\"\nheaders = { X-One = \"1\", X-Two = \"2\" }").unwrap();
        let mut server = providers.servers().remove(0);
        server.url = "b".into();
        assert_eq!(providers.draft(&server).key, "old");
        server.headers[1].value = Some("new".into());
        server.headers.push(Header {
            name: "X-Three".into(),
            from: String::new(),
            unset: false,
            set: false,
            value: Some("3".into()),
        });
        let draft = providers.draft(&server);
        assert_eq!(draft.url, "b");
        let headers: Vec<(&str, &str)> = draft.headers.iter().map(|(n, v)| (n.as_str(), v.as_str())).collect();
        assert_eq!(headers, [("X-One", "1"), ("X-Three", "3"), ("X-Two", "new")]);
        server.key = Some(String::new());
        assert_eq!(providers.draft(&server).key, "");
        // A new server has nothing to keep.
        server.was = String::new();
        server.key = None;
        assert_eq!(providers.draft(&server).key, "");
    }

    #[test]
    fn each_server_is_offered_as_an_agent() {
        let providers: Providers =
            toml::from_str("[gemini]\nurl = \"g\"\n[ollama]\nurl = \"o\"\n[local]\nurl = \"l\"\n[box]\nurl = \"b\"\nname = \"The Box\"")
                .unwrap();
        let fresh = providers.templates();
        let seen: Vec<(&str, &str, Agent)> =
            fresh.iter().map(|seat| (seat.name.as_str(), seat.provider.as_str(), seat.agent)).collect();
        assert_eq!(seen, [("The Box", "box", Agent::Custom), ("Local", "local", Agent::Custom)]);
        assert_eq!(url_of(&providers, &fresh[1]).as_deref(), Some("l"));
        let tables: Vec<String> = providers.servers().into_iter().map(|server| server.table).collect();
        assert_eq!(tables, ["box", "gemini", "local", "ollama"]);
        // A seat without a provider writes none.
        assert!(!toml::to_string(&Seat::of(Agent::Gemini)).unwrap().contains("provider"));
        let back: Seat = toml::from_str(&toml::to_string(&fresh[0]).unwrap()).unwrap();
        assert_eq!(back, fresh[0]);
    }

    #[test]
    fn a_seat_at_a_maker_s_own_server_looks_like_its_cli_s() {
        let providers: Providers = toml::from_str(
            "[a]\nurl = \"https://api.anthropic.com/v1\"\n[b]\nurl = \"https://API.openai.com:443/v1\"\n[c]\nurl = \"https://api.x.ai/v1\"\n[d]\nurl = \"https://gate.example/api.openai.com\"",
        )
        .unwrap();
        let fresh = providers.templates();
        let icons: Vec<&str> = fresh.iter().map(Seat::icon).collect();
        assert_eq!(icons, ["brands/claude", "brands/openai", "brands/grok", "custom"]);
        assert!(fresh.iter().all(|seat| seat.agent == Agent::Custom));
        assert_eq!((&fresh[0].voice, fresh[0].colour), (&Seat::default().voice, Seat::default().colour));
        assert_eq!(fresh[3].voice, Seat::of(Agent::Custom).voice);
    }

    #[test]
    fn a_server_turned_off_is_not_offered() {
        let providers: Providers = toml::from_str(
            "[box]\nurl = \"b\"\nenabled = false\n[local]\nurl = \"l\"\n[gemini]\nurl = \"g\"\nenabled = false",
        )
        .unwrap();
        let fresh = providers.templates();
        assert_eq!(fresh.iter().map(|seat| providers.offered(seat)).collect::<Vec<_>>(), [false, true]);
        // A seat of an agent whose server is off is hidden too; its replies still go there.
        assert!(!providers.offered(&Seat::of(Agent::Gemini)) && providers.for_seat(&Seat::of(Agent::Gemini)).is_some());
        assert!(providers.offered(&Seat::of(Agent::Ollama)));
        assert!(!providers.offered(&Seat { enabled: false, ..fresh[1].clone() }));
    }

    #[test]
    fn servers_are_written_back_with_their_secrets_and_comments() {
        let text = "# mine\n[gemini]\nurl = \"https://g\"\nkey = \"secret\"\n\n# the box\n[box]\nurl = \"http://b\"\ntools = \"text\"\n\n[box.headers]\napikey = \"hidden\"\n\n[old]\nurl = \"http://o\"\n";
        let read: Providers = toml::from_str(text).unwrap();
        let mut servers = read.servers();
        // Nothing secret goes to the page.
        let page = serde_json::to_string(&servers).unwrap();
        assert!(!page.contains("secret") && !page.contains("hidden"));
        assert!(servers[1].has_key && servers[0].headers[0].name == "apikey");
        // Untouched, the file stays as it was.
        assert_eq!(Providers::rewrite(text, &servers).unwrap(), text);
        // Rename [box], drop [old], add [new]; a renamed table keeps its comment and secrets.
        servers[0].table = "crate".into();
        servers[0].model = "m".into();
        servers.retain(|server| server.table != "old");
        servers.push(Server {
            table: "new".into(),
            was: String::new(),
            name: "New One".into(),
            url: "http://n".into(),
            model: String::new(),
            tools: "none".into(),
            has_key: false,
            key_from: String::new(),
            key_unset: false,
            key: Some("k2".into()),
            headers: vec![],
            enabled: false,
            alternate: true,
            api: Format::Messages,
        });
        let written = Providers::rewrite(text, &servers).unwrap();
        assert!(written.starts_with("# mine\n[gemini]") && written.contains("# the box\n[crate]"));
        assert!(!written.contains("[old]") && !written.contains("[box"));
        let back: Providers = toml::from_str(&written).unwrap();
        assert_eq!(back.0["gemini"].key, "secret");
        assert!(back.0["gemini"].enabled && !back.0["new"].enabled && !written.contains("enabled = true"));
        assert!(!back.0["gemini"].alternate && back.0["new"].alternate && !written.contains("alternate = false"));
        assert!(back.servers().iter().any(|server| server.table == "new" && server.alternate));
        // The format is written only when it is not the usual one, and anything else is refused.
        assert_eq!((back.0["gemini"].api, back.0["new"].api), (Format::Chat, Format::Messages));
        assert!(written.contains("api = \"messages\"") && !written.contains("api = \"chat\""));
        assert!(toml::from_str::<Providers>("[a]\nurl = \"u\"\napi = \"soap\"").is_err());
        assert_eq!((back.0["crate"].headers["apikey"].as_str(), back.0["crate"].tools), ("hidden", Tools::Text));
        assert_eq!(
            (back.0["new"].key.as_str(), back.0["new"].tools, back.0["new"].name.as_str()),
            ("k2", Tools::None, "New One")
        );
        // An empty key removes it; a bad address or a doubled name is refused.
        servers[1].key = Some(String::new());
        assert!(!Providers::rewrite(text, &servers).unwrap().contains("secret"));
        servers[1].url = "g".into();
        assert!(Providers::rewrite(text, &servers).is_err());
        servers[1].url = "https://g".into();
        servers[2].table = "Crate".into();
        assert!(Providers::rewrite(text, &servers).is_err());
        // A new name may be one that another server leaves.
        let mut swap = read.servers();
        swap[0].table = "gemini".into();
        swap[1].table = "box".into();
        let swapped: Providers = toml::from_str(&Providers::rewrite(text, &swap).unwrap()).unwrap();
        assert_eq!((swapped.0["gemini"].url.as_str(), swapped.0["box"].key.as_str()), ("http://b", "secret"));
    }

    fn url_of(providers: &Providers, seat: &Seat) -> Option<String> {
        providers.for_seat(seat).map(|provider| provider.url)
    }

    #[test]
    fn values_name_environment_variables() {
        // PATH is set wherever the tests run.
        let path = std::env::var("PATH").unwrap();
        assert_eq!(expand("a ${PATH} b").unwrap(), format!("a {path} b"));
        assert_eq!(expand("plain $ {x} ${").unwrap(), "plain $ {x} ${");
        let error = expand("${ROUNDTABLE_NOT_SET_ANYWHERE}").unwrap_err().to_string();
        assert!(error.contains("ROUNDTABLE_NOT_SET_ANYWHERE"));
        assert_eq!(
            (variable(" ${GEMMA_KEY} "), variable("Bearer ${X}"), variable("${}")),
            (Some("GEMMA_KEY"), None, None)
        );
        let text = "[box]\nurl = \"http://b\"\nkey = \"${BOX_KEY}\"\n[box.headers]\napikey = \"${GATE}\"\n";
        let providers: Providers = toml::from_str(text).unwrap();
        let server = &providers.servers()[0];
        assert_eq!((server.key_from.as_str(), server.headers[0].from.as_str()), ("BOX_KEY", "GATE"));
        assert!(server.key_unset && server.headers[0].unset);
        let set: Providers = toml::from_str("[box]\nurl = \"http://b\"\nkey = \"${PATH}\"\n").unwrap();
        assert!(!set.servers()[0].key_unset);
    }

    #[test]
    fn each_model_gets_its_own_connector_headers() {
        let connectors = Connectors::parse(include_str!("../connectors.example.toml")).unwrap();
        let seats = Config::default().seats;
        let on = connectors.defaults();
        assert_eq!(on, ["casino", "chess"]);
        let claude = connectors.for_seat(&seats[0], &on);
        let gpt = connectors.for_seat(&seats[1], &on);
        // Sorted by name: casino, then chess.
        assert_eq!(claude.len(), 2);
        assert_eq!((claude[1].name.as_str(), claude[1].url.as_str()), ("chess", "https://chess.example.com/mcp"));
        assert!(claude[1].tools.contains(&"make_move".to_string()));
        assert_eq!(claude[1].headers["X-Api-Key"], "ck_CLAUDES_BOT_KEY");
        assert_eq!(gpt[1].headers["X-Api-Key"], "ck_GPTS_BOT_KEY");
        assert_eq!(gpt[1].headers["Authorization"], claude[1].headers["Authorization"]);
        // An empty model table lets the model in with the shared headers only.
        assert_eq!((claude[0].name.as_str(), claude[0].url.as_str()), ("casino", "https://casino.example.com/mcp"));
        assert_eq!(claude[0].headers.keys().collect::<Vec<_>>(), ["Authorization"]);
        assert_eq!(gpt[0], claude[0]);
        // No table for a model means it does not get the connector.
        assert!(connectors.for_seat(&seats[2], &on).is_empty());
        assert!(Connectors::parse("[\"bad name\"]\nurl = \"x\"\ntools = []").is_err());
    }

    #[test]
    fn a_seat_with_a_table_of_its_own_uses_that_and_not_its_agents() {
        let connectors = Connectors::parse(
            "[chess]\nurl = \"x\"\ntools = []\n[chess.claude]\nKey = \"shared\"\n[chess.claude2]\nKey = \"second\"",
        )
        .unwrap();
        let key = |name: &str, agent| {
            let found = connectors.for_seat(&Seat { name: name.into(), ..Seat::of(agent) }, &connectors.names());
            found.first().map(|mcp| mcp.headers["Key"].clone())
        };
        assert_eq!(key("Claude", Agent::Claude).as_deref(), Some("shared"));
        assert_eq!(key("Opus", Agent::Claude).as_deref(), Some("shared"));
        assert_eq!(key("Claude 2", Agent::Claude).as_deref(), Some("second"));
        // The name counts before the agent.
        assert_eq!(key("Claude 2", Agent::Gpt).as_deref(), Some("second"));
        assert_eq!(key("Mini", Agent::Gpt), None);
    }

    #[test]
    fn a_seat_on_a_server_of_its_own_uses_that_servers_table() {
        let connectors = Connectors::parse(
            "[chess]\nurl = \"x\"\ntools = []\n[chess.custom]\nKey = \"any\"\n[chess.muse]\nKey = \"muse\"\n[chess.kore]\nKey = \"kore\"",
        )
        .unwrap();
        let key = |name: &str, provider: &str| {
            let seat = Seat { name: name.into(), provider: provider.into(), ..Seat::of(Agent::Custom) };
            connectors.for_seat(&seat, &connectors.names()).first().map(|mcp| mcp.headers["Key"].clone())
        };
        // Whatever the seat is called, its server's table comes before its agent's.
        assert_eq!(key("Ada", "muse").as_deref(), Some("muse"));
        assert_eq!(key("Ada", "qwen").as_deref(), Some("any"));
        assert_eq!(key("Ada", "").as_deref(), Some("any"));
        // Its own name still counts first.
        assert_eq!(key("Kore", "muse").as_deref(), Some("kore"));
    }

    #[test]
    fn a_seat_uses_the_connectors_that_are_on_unless_it_goes_without() {
        let text = "[chess]\nurl = \"x\"\ntools = []\n[chess.claude]\n\
                    [dice]\nurl = \"y\"\ntools = []\ndefault = false\n[dice.claude]\n[dice.gpt]\n";
        let connectors = Connectors::parse(text).unwrap();
        // One that is off by default is in no new conversation.
        assert_eq!(
            (connectors.names(), connectors.defaults()),
            (vec!["chess".into(), "dice".into()], vec!["chess".to_string()])
        );
        let names = |seat: &Seat, on: &[&str]| {
            let on: Vec<String> = on.iter().map(|name| name.to_string()).collect();
            connectors.for_seat(seat, &on).into_iter().map(|mcp| mcp.name).collect::<Vec<_>>()
        };
        let claude = Seat::of(Agent::Claude);
        assert_eq!(names(&claude, &["chess"]), ["chess"]);
        assert_eq!(names(&claude, &["chess", "dice", "gone"]), ["chess", "dice"]);
        assert!(names(&claude, &[]).is_empty());
        // On for the conversation is not a table: GPT has none for chess.
        assert_eq!(names(&Seat::of(Agent::Gpt), &["chess", "dice"]), ["dice"]);
        let sober = Seat { without: vec!["dice".into()], ..claude.clone() };
        assert_eq!(names(&sober, &["chess", "dice"]), ["chess"]);
        assert_eq!(connectors.open_to(&sober).len(), 2);
        // A seat that goes without nothing writes nothing of it.
        assert!(!toml::to_string(&claude).unwrap().contains("without"));
        let back: Seat = toml::from_str(&toml::to_string(&sober).unwrap()).unwrap();
        assert_eq!(back, sober);
    }

    #[test]
    fn connectors_are_written_back_with_their_secrets_and_comments() {
        // Git may have checked it out with CRLF, which is written back as LF.
        let text = include_str!("../connectors.example.toml").replace("\r\n", "\n");
        let text = text.as_str();
        let read = Connectors::parse(text).unwrap();
        let mut links = read.links();
        // Nothing secret goes to the page.
        let page = serde_json::to_string(&links).unwrap();
        assert!(!page.contains("THE_SERVERS_MCP_TOKEN") && !page.contains("ck_CLAUDES_BOT_KEY"));
        assert!(page.contains("X-Api-Key") && page.contains("Authorization"));
        // Untouched, the file stays as it was.
        assert_eq!(Connectors::rewrite(text, &links).unwrap(), text);
        // The page sends back what it got: `from` is never read.
        let sent: Vec<Link> = serde_json::from_str(&page).unwrap();
        assert_eq!(Connectors::rewrite(text, &sent).unwrap(), text);
        let (casino, chess) = (0, 1);
        assert_eq!((links[casino].name.as_str(), links[chess].name.as_str()), ("casino", "chess"));
        // Rename chess and its GPT table, drop a tool and Claude's table, turn it off by default,
        // give Grok a table with a key; drop casino; add a new one.
        links[chess].name = "board".into();
        links[chess].tools.retain(|tool| tool != "abort");
        links[chess].default = false;
        links[chess].hidden = true;
        links[chess].seats.retain(|access| access.table != "claude");
        links[chess].seats[0].table = "mini".into();
        let key = Header {
            name: "X-Api-Key".into(),
            from: String::new(),
            unset: false,
            set: false,
            value: Some("${GROK_KEY}".into()),
        };
        links[chess].seats.push(Access { table: "grok".into(), was: String::new(), headers: vec![key] });
        let drafted = read.draft(&links[chess]);
        assert_eq!(drafted.iter().map(|(table, _)| table.as_str()).collect::<Vec<_>>(), ["mini", "grok"]);
        assert_eq!(drafted[0].1.headers["X-Api-Key"], "ck_GPTS_BOT_KEY");
        assert_eq!(drafted[1].1.headers["Authorization"], "Bearer THE_SERVERS_MCP_TOKEN");
        assert_eq!((drafted[1].1.name.as_str(), drafted[1].1.headers["X-Api-Key"].as_str()), ("board", "${GROK_KEY}"));
        links.remove(casino);
        links.push(Link {
            name: "dice".into(),
            was: String::new(),
            url: "https://dice.example/mcp".into(),
            tools: vec!["roll".into()],
            default: true,
            hidden: false,
            headers: vec![],
            seats: vec![Access { table: "claude".into(), was: String::new(), headers: vec![] }],
        });
        let written = Connectors::rewrite(text, &links).unwrap();
        assert!(written.contains("# Sent by every model: the server's MCP token.\n[board.headers]"));
        assert!(written.contains("[board.mini]") && written.contains("# The only tools of this server"));
        assert!(!written.contains("casino") && !written.contains("[chess") && !written.contains("ck_CLAUDES_BOT_KEY"));
        let back = Connectors::parse(&written).unwrap();
        assert_eq!((back.names(), back.defaults()), (vec!["board".into(), "dice".into()], vec!["dice".to_string()]));
        let seat = |name: &str, agent| Seat { name: name.into(), ..Seat::of(agent) };
        let of = |seat: &Seat| back.open_to(seat);
        let mini = of(&seat("Mini", Agent::Gpt)).remove(0);
        assert_eq!((mini.headers["X-Api-Key"].as_str(), mini.tools.len()), ("ck_GPTS_BOT_KEY", 10));
        assert_eq!(mini.headers["Authorization"], "Bearer THE_SERVERS_MCP_TOKEN");
        assert_eq!(of(&Seat::of(Agent::Grok))[0].headers["X-Api-Key"], "${GROK_KEY}");
        // Claude lost chess and got dice, with no headers at all.
        let claude = of(&Seat::of(Agent::Claude));
        assert_eq!((claude.len(), claude[0].name.as_str(), claude[0].headers.len()), (1, "dice", 0));
        assert!(of(&Seat::of(Agent::Gpt)).is_empty());
        // The links of what was written say the same, and an unsaved one with no table is
        // asked as nobody.
        let again = back.links();
        assert_eq!((again[0].hidden, again[1].hidden), (true, false));
        // Shown again, nothing of it stays in the file; hidden or not, seats use it.
        let shown: Vec<Link> = again.iter().map(|link| Link { hidden: false, ..link.clone() }).collect();
        assert!(!Connectors::rewrite(&written, &shown).unwrap().contains("hidden"));
        assert!(!again[0].default && again[0].seats.iter().map(|a| a.table.as_str()).eq(["grok", "mini"]));
        let bare = Link { seats: vec![], ..again[1].clone() };
        assert_eq!(back.draft(&bare).iter().map(|(table, _)| table.as_str()).collect::<Vec<_>>(), [""]);
        // Refused: a header with no value, a doubled name, a table named as a setting, a bad address.
        let mut bad = read.links();
        bad[chess].headers.push(Header {
            name: "X-New".into(),
            from: String::new(),
            unset: false,
            set: false,
            value: None,
        });
        assert!(Connectors::rewrite(text, &bad).is_err());
        let mut bad = read.links();
        bad[chess].name = "Casino".into();
        assert!(Connectors::rewrite(text, &bad).is_err());
        let mut bad = read.links();
        bad[chess].seats[0].table = "tools".into();
        assert!(Connectors::rewrite(text, &bad).is_err());
        let mut bad = read.links();
        bad[chess].url = "chess.example".into();
        assert!(Connectors::rewrite(text, &bad).is_err());
        // A file that cannot be read is not quoted: the line may hold a key.
        let broken =
            format!("{:#}", Connectors::parse("[chess]\nurl = \"x\"\ntools = [\nsecret = \"hunter2\"").err().unwrap());
        assert!(!broken.contains("hunter2"));
        // From nothing: the first connector makes the file.
        let first = Connectors::rewrite("", &links[1..]).unwrap();
        assert_eq!(Connectors::parse(&first).unwrap().names(), ["dice"]);
    }

    #[test]
    fn presets_left_out_are_the_defaults_and_none_stay_none() {
        assert_eq!(Config::parse("").unwrap().presets.len(), PRESETS.len());
        assert!(Config::parse("preset = []").unwrap().presets.is_empty());
        let own =
            Config::parse("[[preset]]\nname = \"Mine\"\ntext = \"Be kind.\"\n\n[[preset]]\nname = \" \"").unwrap();
        assert_eq!(own.presets, vec![Preset { name: "Mine".into(), text: "Be kind.".into(), ..Default::default() }]);
    }

    #[test]
    fn a_preset_from_before_kinds_gets_the_one_it_was_tagged_with() {
        let read = |given: &str| Config::parse(&format!("[[preset]]\nname = \"Mine\"\n{given}")).unwrap();
        for (given, kind, tags) in [
            ("tags = [\"group\"]", PresetKind::Group, Vec::<&str>::new()),
            ("tags = [\"dark\", \" Personality\"]", PresetKind::Personality, vec!["dark"]),
            ("tags = [\"style\"]", PresetKind::Any, vec!["style"]),
            ("", PresetKind::Any, vec![]),
            // Which one is not to be told.
            ("tags = [\"group\", \"personality\"]", PresetKind::Any, vec!["group", "personality"]),
            // Tagged since: a tag like any other.
            ("kind = \"any\"\ntags = [\"group\"]", PresetKind::Any, vec!["group"]),
            ("kind = \"personality\"\ntags = [\"group\"]", PresetKind::Personality, vec!["group"]),
        ] {
            let config = read(given);
            assert_eq!(config.presets[0].kind, kind, "{given}");
            assert_eq!(config.presets[0].tags, tags, "{given}");
            let again = Config::parse(&toml::to_string(&config).unwrap()).unwrap();
            assert_eq!(again.presets, config.presets, "{given}");
        }
    }

    #[test]
    fn snippets_left_out_are_the_defaults_and_none_stay_none() {
        assert_eq!(Config::parse("").unwrap().snippets.len(), SNIPPETS.len());
        assert!(Config::parse("snippet = []").unwrap().snippets.is_empty());
        let own = Config::parse("[[snippet]]\nname = \"Hi\"\ntext = \"Say hi.\"\n\n[[snippet]]\ntext = \" \"").unwrap();
        assert_eq!(own.snippets, vec![Snippet { name: "Hi".into(), text: "Say hi.".into(), ..Default::default() }]);
    }

    #[test]
    fn tags_are_split_trimmed_and_kept_once() {
        assert_eq!(tags(&[" games, Debug ", "GAMES", "", "a  b"]), vec!["games", "Debug", "a b"]);
        assert_eq!(tags(&["x".repeat(40)])[0].chars().count(), MAX_TAG_CHARS);
        let many: Vec<String> = (0..20).map(|i| i.to_string()).collect();
        assert_eq!(tags(&many).len(), MAX_TAGS);
        assert_eq!(folder("  Work,\n at  home ").as_deref(), Some("Work, at home"));
        assert_eq!(folder(&"x".repeat(40)).unwrap().chars().count(), MAX_TAG_CHARS);
        assert_eq!(folder(" \t"), None);
    }

    #[test]
    fn tags_are_read_tidied_and_left_out_when_none() {
        let mut own =
            Config::parse("[[snippet]]\nname = \"Hi\"\ntext = \"Say hi.\"\ntags = [\"games, fun\", \"Games\"]")
                .unwrap();
        own.tidy();
        assert_eq!(own.snippets[0].tags, vec!["games", "fun"]);
        let mut bare = Config::default();
        assert!(toml::to_string(&bare).unwrap().contains("\ntags = [\"dark\"]"));
        bare.presets.retain(|preset| preset.tags.is_empty());
        assert!(!bare.presets.is_empty());
        assert!(!toml::to_string(&bare).unwrap().contains("\ntags"));
    }

    #[test]
    fn an_agents_tags_are_tidied() {
        let mut own =
            Config::parse("[[seat]]\nname = \"Ada\"\nagent = \"claude\"\ntags = [\"fast, Local\", \"FAST\"]").unwrap();
        own.tidy();
        assert_eq!(own.seats[0].tags, vec!["fast", "Local"]);
    }

    #[test]
    fn a_part_the_settings_file_does_not_name_is_as_by_default() {
        let before = Config::parse("[plugins]\ngit = false\ndiagnostics = true").unwrap();
        assert_eq!((before.plugins["git"], before.plugins["diagnostics"]), (false, true));
        assert!(before.plugins["scenarios"] && before.plugins["workspace"] && before.plugins["terminal"]);
    }

    #[test]
    fn phones_let_in_by_a_switch_of_their_own_still_are() {
        let on = |text: &str| Config::parse(text).unwrap().plugins["phone"];
        assert!(!on("") && !on("[phone]\nport = 5000"));
        assert!(on("[phone]\nenabled = true\nport = 5000"));
        assert!(!on("[phone]\nenabled = true\n[plugins]\nphone = false"));
    }

    #[test]
    fn a_workspace_from_before_the_editor_could_move_still_loads() {
        let config =
            Config::parse("[workspace]\ntree = \"left\"\nterminal = \"bottom\"\n[terminal]\nshell = \"cmd.exe\"")
                .unwrap();
        assert_eq!(config.workspace, Workspace { editor: Side::Right, tree: Tree::Left, terminal: Dock::Bottom });
        assert_eq!(config.terminal, Terminal { shell: "cmd.exe".into(), ..Terminal::default() });
    }

    #[test]
    fn the_editors_and_terminals_numbers_are_kept_in_range() {
        let mut config = Config::default();
        (config.editor.indent, config.terminal.scrollback) = (0, 9_000_000);
        config.terminal.args = vec!["--login".into(), " ".into()];
        config.tidy();
        assert_eq!((config.editor.indent, config.terminal.scrollback), (1, 50_000));
        assert_eq!(config.terminal.args, ["--login"]);
    }

    #[test]
    fn the_apps_sounds_are_as_loud_as_the_one_volume_was() {
        let volumes = |text: &str| {
            let config = Config::parse(text).unwrap();
            (config.volume, config.sound_volume)
        };
        assert_eq!(volumes(""), (100, 100));
        assert_eq!(volumes("volume = 50"), (50, 50));
        assert_eq!(volumes("volume = 50\nsound_volume = 20"), (50, 20));
        assert_eq!(volumes("sound_volume = 20"), (100, 20));
        assert_eq!(volumes("volume = 500\nsound_volume = 900"), (100, 100));
    }

    #[test]
    fn english_from_before_is_taken_out_of_the_settings_once() {
        let dir = std::env::temp_dir().join(format!("roundtable-language-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("roundtable.toml");
        let freed = |text: &str, again: bool| {
            if again {
                let _ = std::fs::remove_file(dir.join(LANGUAGE_BEGUN));
            }
            std::fs::write(&file, text).unwrap();
            free_language(&dir).unwrap();
            std::fs::read_to_string(&file).unwrap()
        };
        let english = "# mine\nreply_cap = 3\nreply_language = \"English\"\n\n[auto]\ncolour = true\n";
        assert_eq!(freed(english, true), english.replace("English", ""), "the rest stays");
        assert_eq!(freed(english, false), english, "set again, it stays");
        for other in ["reply_language = \"German\"\n", "reply_cap = 3\n", "not settings"] {
            assert_eq!(freed(other, true), other);
        }
        // With no settings yet, English is chosen later or not at all.
        std::fs::remove_file(&file).unwrap();
        let _ = std::fs::remove_file(dir.join(LANGUAGE_BEGUN));
        free_language(&dir).unwrap();
        assert!(dir.join(LANGUAGE_BEGUN).is_file() && !file.exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_shipped_settings_file_is_the_defaults() {
        let shipped = Config::parse(include_str!("../roundtable.example.toml")).unwrap();
        assert!(shipped == Config::default());
    }

    #[test]
    fn a_servers_address_is_the_computers_from_afar() {
        let at = |url: &str| {
            let text = seen_from_afar(&format!("[a]\nurl = \"{url}\"\n"), "10.0.0.2").unwrap();
            toml::from_str::<Providers>(&text).unwrap().0["a"].url.clone()
        };
        assert_eq!(at("http://localhost:11434/v1"), "http://10.0.0.2:11434/v1");
        assert_eq!(at("https://127.0.0.1"), "https://10.0.0.2");
        assert_eq!(at("http://[::1]:80/v1"), "http://10.0.0.2:80/v1");
        for elsewhere in ["https://localhost.example/v1", "http://[fd00::1]/v1", "http://box:1/localhost", "nothing"] {
            assert_eq!(at(elsewhere), elsewhere);
        }
    }

    #[test]
    fn a_missing_key_is_filled_in_for_the_same_address_alone() {
        hand("FILL_NEW", Some("new".into()));
        hand("FILL_OLD", Some("old".into()));
        let table = |url: &str, key: &str, header: &str| {
            format!("[box]\nurl = \"{url}\"\nkey = \"{key}\"\nheaders = {{ apikey = \"{header}\" }}\n")
        };
        let new = table("http://a/v1", "${FILL_NEW}", "${FILL_NEW}");
        let filled = |here: &str| fill_tables(here, &new).unwrap();
        assert_eq!(
            filled(&table("http://a/v1/", "", "${FILL_GONE}")),
            (table("http://a/v1/", "${FILL_NEW}", "${FILL_NEW}"), 1)
        );
        let bare = filled("[Box]\nurl = \"http://a/v1\"\n");
        assert!(bare.1 == 1 && bare.0.contains("apikey"), "{}", bare.0);
        for stays in [table("http://b/v1", "", ""), table("http://a/v1", "${FILL_OLD}", "mine")] {
            assert_eq!(filled(&stays), (stays.clone(), 0));
        }
        // A name with nothing behind it fills nothing.
        let here = table("http://a/v1", "", "");
        assert_eq!(fill_tables(&here, &table("http://a/v1", "${FILL_GONE}", "")).unwrap(), (here, 0));
    }
}
