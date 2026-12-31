//! Saved conversations: one JSON file each in the `conversations` folder.

use crate::board::{Board, Fate as Fated};
use crate::config::Seat;
use crate::project::{MAX_CHARS, Project};
use crate::prompt::OwnWordings;
use crate::scenario::Origin;
use crate::summary::Summary as Earlier;
use crate::turns::{Deed, Fate, Flow, HUMAN, Line, Ring, Speaker, Who};
use crate::{attach, markdown};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const TITLE_CHARS: usize = 60;

/// The title of a conversation listed before anything was said in it.
pub const UNTITLED: &str = "New conversation";

/// What a conversation has its own say on: each is `None` where it follows the settings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Own {
    /// How its turns run (`Config::flow`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flow: Option<Flow>,
    /// Whether its seats are encouraged to whisper to each other (`Config::whispers`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub whispers: Option<bool>,
    /// Whether its seats are told that the user can read their notes (`Config::open_notes`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open_notes: Option<bool>,
    /// Whether tags leave the floor to whoever waits (`Turns::fair`, `Config::fair_rotation`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fair: Option<bool>,
    /// Whether a tag picked in the message box gets a space after it (`Config::tag_space`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag_space: Option<bool>,
    /// Whether its seats know and propose memories: only ever `Some(false)`, since with the plugin
    /// off there are none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memories: Option<bool>,
    /// Whether its seats have the web: only ever `Some(false)`, as `memories`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub web: Option<bool>,
    /// Whether its seats are shown the board and may change it: only ever `Some(false)`, as `memories`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub board: Option<bool>,
    /// Whether work its seats hand off runs without you pressing Run, where the project does not
    /// say (`Project::auto`, `Config::handoff_auto`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_run: Option<bool>,
}

#[derive(Serialize, Deserialize)]
struct Conversation {
    id: u64,
    title: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    archived: bool,
    /// Kept from the seats of other conversations, which may otherwise look things up in it (`Past`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    withheld: bool,
    /// Its messages come without a sound (`Config::message_sound`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    muted: bool,
    /// Listed above the others.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pinned: bool,
    /// The folder of the list it is in, if any: one is there while a conversation names it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    folder: Option<String>,
    /// The user's tags for it. No seat is told of these or of the folder.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    tags: Vec<String>,
    /// The title was typed in, so saving leaves it alone.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    named: bool,
    /// Who is in it, in seating order. Not in files from before a conversation had its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    seats: Option<Vec<Who>>,
    /// Everyone who is or was in it, as they are in this conversation: name, agent, model,
    /// voice, colour and instructions. Not in files from before a conversation kept its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    cast: Option<Vec<Seat>>,
    /// The connectors that are on in it. Not in files from before a conversation chose its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    connectors: Option<Vec<String>>,
    /// The code projects its seats may read.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    projects: Vec<Project>,
    /// Character mode: its seats play characters in a scene (an imported scenario).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    character: bool,
    /// Its characters show what they do, between asterisks and not spoken.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    actions: bool,
    /// Its seats may look things up in the other conversations (`Past`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    past: bool,
    /// What it has its own say on, each beside the rest in the file.
    #[serde(flatten)]
    own: Own,
    /// The user's own wordings of what its seats are told (`prompt::TEXTS`).
    #[serde(default, skip_serializing_if = "OwnWordings::is_empty")]
    prompt: OwnWordings,
    /// The scenario it came from and what was picked as it started.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    origin: Option<Origin>,
    /// The summary of what its seats are no longer shown.
    #[serde(default, skip_serializing_if = "Earlier::is_empty")]
    summary: Earlier,
    /// What its seats and the user write together.
    #[serde(default, skip_serializing_if = "Board::is_empty")]
    board: Board,
    /// When its last message was said, in milliseconds since 1970. Files from before it was
    /// kept take the time the conversation started.
    #[serde(default)]
    changed: u64,
    lines: Vec<Line>,
}

impl Conversation {
    fn summary(&self) -> Summary {
        Summary {
            id: self.id,
            title: self.title.clone(),
            archived: self.archived,
            withheld: self.withheld,
            muted: self.muted,
            pinned: self.pinned,
            folder: self.folder.clone(),
            tags: self.tags.clone(),
            named: self.named,
            who: self.seats.clone().unwrap_or_else(|| participants(&self.lines)),
            cast: self.cast.clone().unwrap_or_default(),
            changed: self.changed,
            last: last(&self.lines).map(|line| (line.speaker, cut(&markdown::spoken(&line.text)))),
            projects: self.projects.iter().map(|p| p.name.clone()).collect(),
            character: self.character,
            due: if self.character { None } else { self.lines.iter().filter_map(waits).min() },
        }
    }
}

/// When a line's reminder is due, while it waits.
fn waits(line: &Line) -> Option<u64> {
    match line.speaker {
        Speaker::Remind { due, fate: Ring::Waiting, .. } => Some(due),
        _ => None,
    }
}

/// Lines from elsewhere: what they wait for is not to go off here.
fn stilled(lines: &mut [Line]) {
    for line in lines {
        if let Speaker::Remind { fate: fate @ Ring::Waiting, .. } = &mut line.speaker {
            *fate = Ring::Dropped;
        }
    }
}

impl Conversation {
    /// Nothing was put in it: nobody is in it, nothing was said, it is not pinned, and it has no name,
    /// folder, tag, project, board or wording of its own.
    fn empty(&self) -> bool {
        let listed = self.archived || self.pinned || self.folder.is_some();
        let marked = self.named || listed || !self.tags.is_empty();
        let seated = self.seats.as_ref().is_some_and(|seats| !seats.is_empty());
        let bare = self.projects.is_empty() && self.prompt.is_empty() && self.board.is_empty();
        !marked && !seated && !said(&self.lines) && bare
    }
}

/// What the list shows of a conversation. `id` is when it started, in milliseconds since
/// 1970, and names its file.
#[derive(Clone, PartialEq, Debug)]
pub struct Summary {
    pub id: u64,
    pub title: String,
    /// Kept, but out of the main list.
    pub archived: bool,
    /// Kept from the seats of other conversations.
    pub withheld: bool,
    /// Its messages come without a sound.
    pub muted: bool,
    /// Listed above the others.
    pub pinned: bool,
    /// The folder of the list it is in, if any.
    pub folder: Option<String>,
    pub tags: Vec<String>,
    /// The title was typed in, not taken from what was said.
    pub named: bool,
    /// Who is in it, in seating order; for files from before it kept them, the models that
    /// said something.
    pub who: Vec<Who>,
    /// The conversation's own seats, for their colours and icons.
    pub cast: Vec<Seat>,
    /// When its last message was said.
    pub changed: u64,
    /// Who said the last message and its start, without markdown.
    pub last: Option<(Speaker, String)>,
    /// The names of its projects, for a mark in the list.
    pub projects: Vec<String>,
    /// Character mode: started from a scenario, for a mark in the list.
    pub character: bool,
    /// When the next of its reminders is due.
    pub due: Option<u64>,
}

/// The last thing the user or a model said, privately to each other too: not notes, briefs,
/// comings and goings or what a model noted for itself or another model.
fn last(lines: &[Line]) -> Option<&Line> {
    lines.iter().rev().find(|line| match line.speaker {
        Speaker::Human | Speaker::Model(_) => true,
        Speaker::Aside { from, to } => from != to && (from == HUMAN || to == HUMAN),
        Speaker::Note
        | Speaker::Failed(_)
        | Speaker::Joined(_)
        | Speaker::Left(_)
        | Speaker::Brief
        | Speaker::Tool { .. }
        | Speaker::Roll { .. }
        | Speaker::Remind { .. }
        | Speaker::Due { .. }
        | Speaker::Command { .. }
        | Speaker::Output(_)
        | Speaker::Vote(_)
        | Speaker::Tally
        | Speaker::Task { .. }
        | Speaker::Remember { .. }
        | Speaker::Board { .. }
        | Speaker::Worked(_) => false,
    })
}

/// Text on one line, cut short with "…".
fn cut(text: &str) -> String {
    let mut short: String = text.replace('\n', " ").chars().take(TITLE_CHARS).collect();
    if text.chars().count() > TITLE_CHARS {
        short.push('…');
    }
    short
}

/// The models that said something in these lines, in the order they first did.
pub fn participants(lines: &[Line]) -> Vec<Who> {
    let mut spoke = Vec::new();
    for line in lines {
        if let Speaker::Model(who) = line.speaker
            && !spoke.contains(&who)
        {
            spoke.push(who);
        }
    }
    spoke
}

fn read(path: &Path) -> Result<Conversation> {
    let text = std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    let mut conversation: Conversation =
        serde_json::from_str(&text).with_context(|| format!("in {}", path.display()))?;
    if conversation.changed == 0 {
        conversation.changed = conversation.id;
    }
    Ok(conversation)
}

fn write(path: &Path, conversation: &Conversation) -> Result<()> {
    crate::config::replace_file(path, &serde_json::to_string_pretty(conversation)?)
}

fn file(dir: &Path, id: u64) -> PathBuf {
    dir.join(format!("{id}.json"))
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// Every saved conversation, read one at a time in no order. Files that cannot be read are left out.
fn saved(dir: &Path) -> impl Iterator<Item = Conversation> {
    let files = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|entry| entry.path());
    files.filter(|path| path.extension().is_some_and(|e| e == "json")).filter_map(|path| read(&path).ok())
}

/// Every saved conversation, newest first. Files that cannot be read are left out.
pub fn list(dir: &Path) -> Vec<Summary> {
    let mut all: Vec<Summary> = saved(dir).map(|conversation| conversation.summary()).collect();
    all.sort_by_key(|s| std::cmp::Reverse(s.id));
    all
}

/// A conversation that a search found, with the words around the first place a message has it.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct Hit {
    pub id: u64,
    /// None when only its title or a seat's name has it.
    pub snippet: Option<String>,
}

/// How much of a message a search shows around what it found.
const SNIPPET_CHARS: usize = 80;

/// The saved conversations with every word typed, case ignored, in their title, their seats'
/// names, their tags and folder or what was said in them; newest first. Not tools' lines, briefs or reasoning.
pub fn search(dir: &Path, typed: &str) -> Vec<Hit> {
    let words: Vec<String> = typed.split_whitespace().map(str::to_lowercase).collect();
    if words.is_empty() {
        return Vec::new();
    }
    // Not tools' lines and briefs.
    let looked = |line: &&Line| !matches!(line.speaker, Speaker::Tool { .. } | Speaker::Brief);
    // The tags and the folder are looked through here and not in `found`, which the seats' search uses too.
    let labelled = |one: &Conversation| {
        let marks = one.folder.iter().chain(&one.tags);
        marks.fold(one.title.clone(), |all, mark| all + "\n" + mark)
    };
    let hit = |one: Conversation| found(&one, &labelled(&one), one.lines.iter().filter(looked), &words);
    let mut hits: Vec<Hit> = saved(dir).filter_map(hit).collect();
    hits.sort_by_key(|hit| std::cmp::Reverse(hit.id));
    hits
}

/// Whether every word is in this title, the seats' names or these lines of a conversation.
fn found<'a>(
    conversation: &Conversation,
    title: &str,
    lines: impl Iterator<Item = &'a Line>,
    words: &[String],
) -> Option<Hit> {
    let said: Vec<String> = lines
        .map(|line| markdown::spoken(&line.text).replace('\n', " "))
        .filter(|text| !text.trim().is_empty())
        .collect();
    let lower: Vec<String> = said.iter().map(|text| text.to_lowercase()).collect();
    let mut names = title.to_lowercase();
    for seat in conversation.cast.iter().flatten() {
        names.push('\n');
        names.push_str(&seat.name.to_lowercase());
    }
    for who in conversation.seats.iter().flatten() {
        names.push('\n');
        names.push_str(&who.name().to_lowercase());
    }
    let has = |word: &String| names.contains(word.as_str()) || lower.iter().any(|text| text.contains(word.as_str()));
    if !words.iter().all(has) {
        return None;
    }
    let snippet = words.iter().find_map(|word| {
        let at = lower.iter().position(|text| text.contains(word.as_str()))?;
        Some(around(&said[at], &lower[at], word))
    });
    Some(Hit { id: conversation.id, snippet })
}

/// Some of `text` around the first place `lower`, its lower case, has `word`, cut with "…".
fn around(text: &str, lower: &str, word: &str) -> String {
    // Counted in characters, since lower case may change a character's length in bytes.
    let before = lower.find(word).map_or(0, |at| lower[..at].chars().count());
    let chars: Vec<char> = text.chars().collect();
    let start = before.saturating_sub(SNIPPET_CHARS / 4).min(chars.len());
    let end = (start + SNIPPET_CHARS).min(chars.len());
    let mut short: String = chars[start..end].iter().collect();
    short = short.trim().to_owned();
    if start > 0 {
        short.insert(0, '…');
    }
    if end < chars.len() {
        short.push('…');
    }
    short
}

/// What was said in a conversation, and who is in it. A file from before a conversation had
/// its own seats gets the models that spoke in it, and none if nobody did.
pub fn load(dir: &Path, id: u64) -> Result<Loaded> {
    let conversation = read(&file(dir, id))?;
    let spoke = || Some(participants(&conversation.lines)).filter(|who| !who.is_empty());
    let seats = conversation.seats.clone().or_else(spoke);
    let cast = conversation.cast.unwrap_or_default();
    let (lines, connectors, projects) = (conversation.lines, conversation.connectors, conversation.projects);
    let (character, actions, past) = (conversation.character, conversation.actions, conversation.past);
    let (own, wordings, summary) = (conversation.own, conversation.prompt, conversation.summary);
    let (origin, board) = (conversation.origin, conversation.board);
    Ok(Loaded {
        lines,
        seats,
        cast,
        connectors,
        projects,
        character,
        actions,
        past,
        own,
        wordings,
        origin,
        summary,
        board,
    })
}

/// A conversation as it is opened.
pub struct Loaded {
    pub lines: Vec<Line>,
    /// Who is in it, if it says.
    pub seats: Option<Vec<Who>>,
    /// Its own seats.
    pub cast: Vec<Seat>,
    /// The connectors that are on in it, if it says.
    pub connectors: Option<Vec<String>>,
    pub projects: Vec<Project>,
    pub character: bool,
    pub actions: bool,
    pub past: bool,
    pub own: Own,
    pub wordings: OwnWordings,
    /// The scenario it came from, if any.
    pub origin: Option<Origin>,
    pub summary: Earlier,
    pub board: Board,
}

/// Everybody a conversation names: who is in it, then who spoke, came or went.
fn named(conversation: &Conversation) -> Vec<Who> {
    let mut all = conversation.seats.clone().unwrap_or_default();
    for line in &conversation.lines {
        if let Speaker::Model(who) | Speaker::Joined(who) | Speaker::Left(who) = line.speaker
            && !all.contains(&who)
        {
            all.push(who);
        }
    }
    all
}

/// Give every conversation from before they kept their own seats a copy of the seats it names,
/// as the settings have them now, and every one from before they chose their connectors the
/// ones a new conversation starts with (`connectors`). Says how many were given either.
pub fn adopt(dir: &Path, settings: &[Seat], connectors: &[String]) -> usize {
    let files = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|entry| entry.path());
    let mut adopted = 0;
    for path in files.filter(|path| path.extension().is_some_and(|e| e == "json")) {
        let Ok(mut conversation) = read(&path) else { continue };
        if conversation.cast.is_some() && conversation.connectors.is_some() {
            continue;
        }
        if conversation.cast.is_none() {
            let seat = |who: Who| settings.iter().find(|seat| seat.who() == who).cloned();
            conversation.cast = Some(named(&conversation).into_iter().filter_map(seat).collect());
        }
        conversation.connectors.get_or_insert_with(|| connectors.to_vec());
        adopted += usize::from(write(&path, &conversation).is_ok());
    }
    adopted
}

/// The title a conversation gets by itself: the first thing the user said, cut short. One with
/// private messages, instructions or a reminder alone is kept too, under the first of them.
fn titled(lines: &[Line]) -> Option<String> {
    let spoken = |l: &&Line| matches!(l.speaker, Speaker::Model(_));
    let told = |l: &&Line| matches!(l.speaker, Speaker::Aside { from, .. } if from == HUMAN);
    let briefed = |l: &&Line| l.speaker == Speaker::Brief && !l.text.is_empty();
    let reminds = |l: &&Line| matches!(l.speaker, Speaker::Remind { .. });
    let said = lines.iter().find(|l| l.speaker == Speaker::Human).or(lines.iter().find(spoken));
    let first = said.or(lines.iter().find(told)).or(lines.iter().find(briefed)).or(lines.iter().find(reminds))?;
    Some(cut(&first.text))
}

/// What a conversation's file is written from: what was said, who is in it (`seats`), what
/// they are there (`cast`), the connectors that are on in it and the projects its seats may read.
pub struct Kept<'a> {
    pub lines: &'a [Line],
    pub seats: &'a [Who],
    pub cast: &'a [Seat],
    pub connectors: &'a [String],
    pub projects: &'a [Project],
    /// Character mode.
    pub character: bool,
    /// Its characters show what they do.
    pub actions: bool,
    /// Its seats may look things up in the other conversations.
    pub past: bool,
    /// What it has its own say on.
    pub own: Own,
    /// The user's own wordings of what its seats are told.
    pub wordings: &'a OwnWordings,
    /// The scenario it came from, if any.
    pub origin: Option<&'a Origin>,
    /// The summary of what its seats are no longer shown.
    pub summary: &'a Earlier,
    pub board: &'a Board,
}

/// What the list knows of a conversation that its file is written with: whether it is archived,
/// whether it is kept from other conversations, whether it is muted, whether it is pinned, its folder
/// and tags, and the title typed in for it, if one was.
#[derive(Clone, Copy, Default)]
pub struct Marks<'a> {
    pub archived: bool,
    pub withheld: bool,
    pub muted: bool,
    pub pinned: bool,
    pub folder: Option<&'a str>,
    pub tags: &'a [String],
    pub name: Option<&'a str>,
}

/// Whether anything was said in these lines that would title a conversation.
pub fn said(lines: &[Line]) -> bool {
    titled(lines).is_some()
}

/// Lists a conversation before anything is said in it, under `UNTITLED`.
pub fn create(dir: &Path, id: u64, kept: Kept) -> Result<Summary> {
    std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    let path = file(dir, id);
    if !path.exists() {
        write(&path, &Conversation { title: UNTITLED.into(), ..blank(id) })?;
    }
    save(dir, id, kept, Marks::default())?.with_context(|| format!("writing {}", path.display()))
}

/// A conversation with nothing in it, for `create` to fill.
fn blank(id: u64) -> Conversation {
    let (title, archived, named, changed) = (String::new(), false, false, id);
    let (seats, cast, connectors, projects, lines) = (None, None, None, Vec::new(), Vec::new());
    let (withheld, muted, pinned, character, actions, past) = (false, false, false, false, false, false);
    let (own, prompt) = (Own::default(), OwnWordings::new());
    let (folder, tags, origin, summary, board) = (None, Vec::new(), None, Earlier::default(), Board::default());
    Conversation {
        id,
        title,
        archived,
        withheld,
        muted,
        pinned,
        folder,
        tags,
        named,
        seats,
        cast,
        connectors,
        projects,
        character,
        actions,
        past,
        own,
        prompt,
        origin,
        summary,
        board,
        changed,
        lines,
    }
}

/// Writes the conversation without the app's own notes. Titled `marks.name` if it was given one, and
/// by the first thing the user said otherwise. Returns `None`, writing nothing, while nobody
/// has said anything, unless it is listed already (`create`): then it is `UNTITLED`.
pub fn save(dir: &Path, id: u64, kept: Kept, marks: Marks) -> Result<Option<Summary>> {
    let Marks { archived, withheld, muted, pinned, folder, tags, name } = marks;
    let (folder, tags) = (folder.map(str::to_string), tags.to_vec());
    let lines: Vec<Line> = kept.lines.iter().filter(|l| l.speaker != Speaker::Note).cloned().collect();
    let path = file(dir, id);
    let listed = || path.exists().then(|| UNTITLED.to_string());
    let Some(title) = name.map(str::to_string).or_else(|| titled(&lines)).or_else(listed) else {
        return Ok(None);
    };
    std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    // A change of seats or title is not a message: the time of the last one stays.
    let said = |lines: &[Line]| last(lines).map(|line| (line.speaker, line.text.clone()));
    let before = read(&path).ok().filter(|before| said(&before.lines) == said(&lines));
    let changed = before.map_or_else(now, |before| before.changed);
    let (seats, cast) = (Some(kept.seats.to_vec()), Some(kept.cast.to_vec()));
    let (connectors, projects) = (Some(kept.connectors.to_vec()), kept.projects.to_vec());
    let (named, character, actions, past) = (name.is_some(), kept.character, kept.actions, kept.past);
    let (own, prompt, summary) = (kept.own, kept.wordings.clone(), kept.summary.clone());
    let (origin, board) = (kept.origin.cloned(), kept.board.clone());
    let conversation = Conversation {
        id,
        title,
        archived,
        withheld,
        muted,
        pinned,
        folder,
        tags,
        named,
        seats,
        cast,
        connectors,
        projects,
        character,
        actions,
        past,
        own,
        prompt,
        origin,
        summary,
        board,
        changed,
        lines,
    };
    write(&path, &conversation)?;
    Ok(Some(conversation.summary()))
}

/// Give a conversation a title. An empty one gives it back the title it had by itself.
pub fn rename(dir: &Path, id: u64, title: &str) -> Result<Summary> {
    let path = file(dir, id);
    let mut conversation = read(&path)?;
    let title = title.trim();
    conversation.named = !title.is_empty();
    conversation.title =
        if conversation.named { title.into() } else { titled(&conversation.lines).unwrap_or(UNTITLED.into()) };
    write(&path, &conversation)?;
    Ok(conversation.summary())
}

/// Move a conversation out of the main list, or back into it.
pub fn archive(dir: &Path, id: u64, archived: bool) -> Result<()> {
    let path = file(dir, id);
    let mut conversation = read(&path)?;
    conversation.archived = archived;
    write(&path, &conversation)
}

/// Keep a conversation from the seats of other ones, or let them look things up in it again.
pub fn withhold(dir: &Path, id: u64, withheld: bool) -> Result<()> {
    let path = file(dir, id);
    let mut conversation = read(&path)?;
    conversation.withheld = withheld;
    write(&path, &conversation)
}

/// Let a conversation's messages come without a sound, or with one again.
pub fn mute(dir: &Path, id: u64, muted: bool) -> Result<()> {
    let path = file(dir, id);
    let mut conversation = read(&path)?;
    conversation.muted = muted;
    write(&path, &conversation)
}

/// List a conversation above the others, or among them again.
pub fn pin(dir: &Path, id: u64, pinned: bool) -> Result<()> {
    let path = file(dir, id);
    let mut conversation = read(&path)?;
    conversation.pinned = pinned;
    write(&path, &conversation)
}

/// Put a conversation in a folder of the list, or in none.
pub fn file_under(dir: &Path, id: u64, folder: Option<&str>) -> Result<()> {
    let path = file(dir, id);
    let mut conversation = read(&path)?;
    conversation.folder = folder.map(str::to_string);
    write(&path, &conversation)
}

/// Give a conversation these tags in place of those it has.
pub fn tag(dir: &Path, id: u64, tags: &[String]) -> Result<()> {
    let path = file(dir, id);
    let mut conversation = read(&path)?;
    conversation.tags = tags.to_vec();
    write(&path, &conversation)
}

pub fn delete(dir: &Path, id: u64) -> Result<()> {
    let path = file(dir, id);
    std::fs::remove_file(&path).with_context(|| format!("deleting {}", path.display()))?;
    // Its attached files go with it.
    let _ = std::fs::remove_dir_all(crate::attach::folder(dir, id));
    Ok(())
}

/// Delete a conversation if nothing was put in it. Whether it was.
pub fn drop_empty(dir: &Path, id: u64) -> bool {
    read(&file(dir, id)).is_ok_and(|conversation| conversation.empty()) && delete(dir, id).is_ok()
}

/// Delete every conversation nothing was put in, such as one on screen as the app was closed.
pub fn sweep(dir: &Path) {
    // Read to the end first: the folder changes as they go.
    let empty: Vec<u64> = saved(dir).filter(Conversation::empty).map(|conversation| conversation.id).collect();
    for id in empty {
        let _ = delete(dir, id);
    }
}

/// Every conversation's attached files: the name each has in an export, under
/// `files/<id>/`, and where it is kept.
pub fn attachments(dir: &Path) -> Vec<(String, PathBuf)> {
    let mut found = Vec::new();
    for summary in list(dir) {
        let folder = crate::attach::folder(dir, summary.id);
        for path in std::fs::read_dir(folder).into_iter().flatten().flatten().map(|entry| entry.path()) {
            if let Some(name) = path.file_name().and_then(|n| n.to_str()).filter(|_| path.is_file()) {
                found.push((format!("files/{}/{name}", summary.id), path.clone()));
            }
        }
    }
    found
}

/// What a conversation can be exported as: a transcript to read, or the file it is kept in.
#[derive(Clone, Copy, PartialEq, Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Markdown,
    Json,
}

impl Format {
    pub fn label(self) -> &'static str {
        match self {
            Format::Markdown => "Markdown",
            Format::Json => "JSON",
        }
    }

    pub fn ext(self) -> &'static str {
        match self {
            Format::Markdown => "md",
            Format::Json => "json",
        }
    }
}

/// The day a conversation started, in UTC: `2026-12-13`.
pub fn day(id: u64) -> String {
    // Days since 1970 to a date, after Howard Hinnant's `civil_from_days`.
    let z = id / 86_400_000 + 719_468;
    let (era, doe) = (z / 146_097, z % 146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + u64::from(month <= 2);
    format!("{year:04}-{month:02}-{:02}", doy - (153 * mp + 2) / 5 + 1)
}

/// Today, in UTC: `2026-12-16`.
pub fn today() -> String {
    day(now())
}

/// The time now as the seats are told it, in this computer's time zone: `Tuesday 29 December 2026, 14:32`.
pub fn clock() -> crate::turns::Now {
    let now = jiff::ZonedDateTime::now();
    // With no time zone to be found it is UTC, and says so.
    let zone = if now.time_zone().is_unknown() { " UTC" } else { "" };
    let said = format!("{}{zone}", now.strftime("%A %-d %B %Y, %H:%M"));
    crate::turns::Now { at: now.timestamp().as_millisecond().max(0) as u64, said }
}

/// The file name an exported conversation gets: the day it started and its title, without
/// what Windows does not take in a name.
pub fn export_name(summary: &Summary, format: Format) -> String {
    file_name(summary.id, &summary.title, format)
}

fn file_name(id: u64, title: &str, format: Format) -> String {
    let plain = |c: char| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { ' ' } else { c };
    let title: String = title.chars().map(plain).collect();
    let title: String = title.split_whitespace().collect::<Vec<_>>().join(" ");
    format!("{} {title}", day(id)).trim_end_matches(['.', ' ']).to_string() + "." + format.ext()
}

/// The start of a conversation written out: its title, the day it started and who is in it.
fn heading(conversation: &Conversation, title: &str) -> String {
    let who = conversation.seats.clone().unwrap_or_else(|| participants(&conversation.lines));
    let names: Vec<&str> = who.iter().map(|w| w.name()).collect();
    let mut text = format!("# {title}\n\n{}", day(conversation.id));
    if !names.is_empty() {
        text += &format!(" · {}", names.join(", "));
    }
    text.push('\n');
    text
}

fn markdown(conversation: &Conversation, me: &str) -> String {
    let mut text = heading(conversation, &conversation.title);
    for line in &conversation.lines {
        let Some(said) = entry(line, me) else { continue };
        text += &said;
        // Not in `entry`, which other conversations' seats are given.
        if !line.reactions.is_empty() {
            let name = |who: Who| if who == HUMAN { me } else { who.name() };
            let all: Vec<String> = line.reactions.iter().map(|r| format!("{} {}", r.emoji, name(r.by))).collect();
            text += &format!("\n*Reactions: {}*\n", all.join(", "));
        }
        // A seat's reasoning, folded away under its reply; a closing tag in it would end the fold early.
        if !line.thought.is_empty() {
            let thought = line.thought.replace("</details>", "&lt;/details>");
            text += &format!("\n<details><summary>Thought</summary>\n\n{thought}\n\n</details>\n");
        }
    }
    text
}

/// One line as Markdown, with an empty line before it and without its reasoning. None for the
/// app's own notes.
fn entry(line: &Line, me: &str) -> Option<String> {
    let said = match line.speaker {
        Speaker::Human => match line.deed {
            Deed::Said => format!("**{me}:** {}", line.text),
            Deed::Did => format!("*{me} {}*", line.text),
            Deed::Happened => format!("*{}*", line.text),
            Deed::Ooc => format!("**{me} (out of character):** {}", line.text),
            Deed::Vote => format!("**{me} (to a vote):** {}", line.text),
        },
        Speaker::Model(who) => format!("**{}:** {}", who.name(), line.text),
        Speaker::Note => return None,
        Speaker::Aside { from, to } if from == HUMAN => {
            let text = match line.deed {
                Deed::Said | Deed::Vote => line.text.clone(),
                Deed::Did => format!("*{me} {}*", line.text),
                Deed::Happened => format!("*{}*", line.text),
                Deed::Ooc => format!("(out of character) {}", line.text),
            };
            format!("*🔒 {me} to {}, private:* {text}", to.name())
        }
        Speaker::Aside { from, to } if to == HUMAN => {
            format!("*🔒 {} to {me}, private:* {}", from.name(), line.text)
        }
        Speaker::Aside { from, to } if from == to => format!("*{} notes:* {}", from.name(), line.text),
        Speaker::Aside { from, to } => format!("*{} notes for {}:* {}", from.name(), to.name(), line.text),
        Speaker::Joined(who) => format!("*{} joined.*", who.name()),
        Speaker::Left(who) => format!("*{} left.*", who.name()),
        Speaker::Failed(who) => format!("*{} did not answer: {}*", who.name(), line.text),
        Speaker::Brief if line.text.is_empty() => "*Instructions taken away.*".to_string(),
        Speaker::Brief => format!("*Instructions for everyone:* {}", line.text),
        Speaker::Tool { by, .. } => format!("*{} used {}.*", by.name(), line.text),
        Speaker::Remind { by, due, fate, .. } => {
            let by = if by == HUMAN { me } else { by.name() };
            let fate = if fate == Ring::Dropped { ", cancelled" } else { "" };
            format!("*{by} set a reminder for {}{fate}:* {}", crate::reminders::told(due), line.text)
        }
        Speaker::Due { .. } => format!("*Reminder:* {}", line.text),
        Speaker::Command { by, job } => {
            let project = line.project.as_deref().unwrap_or("");
            format!("*{} asked to run in {project} ({job:?}):*\n\n{}", by.name(), fenced(&line.text))
        }
        Speaker::Output(_) => {
            let project = line.project.as_deref().unwrap_or("");
            format!("*What the command in {project} printed:*\n\n{}", fenced(&line.text))
        }
        Speaker::Vote(who) => format!("*{} voted* {}", who.name(), line.text.replacen('\n', ": ", 1)),
        Speaker::Tally => format!("**The votes:** {}", line.text),
        Speaker::Roll { by, .. } => format!("*{} {}.*", by.name(), line.text),
        Speaker::Task { by, job } => {
            let by = if by == HUMAN { me } else { by.name() };
            let project = line.project.as_deref().unwrap_or("");
            format!("*{by} handed to the code agent of {project} ({job:?}):* {}", line.text)
        }
        Speaker::Remember { by, fate, .. } => {
            let fate = match fate {
                Fate::Asked => "waiting",
                Fate::Kept => "kept",
                Fate::Dismissed => "dismissed",
            };
            format!("*{} proposed to remember ({fate}):* {}", by.name(), line.text)
        }
        Speaker::Board { by, fate, .. } => match fate {
            Fated::Made => format!("*{} {} on the board.*", by.name(), line.text),
            Fated::Undone => format!("*{} {} on the board, which was undone.*", by.name(), line.text),
            Fated::Refused => format!("*{} could not change the board: {}.*", by.name(), line.text),
        },
        Speaker::Worked(_) => {
            format!("*The code agent of {} reported:* {}", line.project.as_deref().unwrap_or(""), line.text)
        }
    };
    let to = line.to.map(|to| format!(" @{}", to.tag())).unwrap_or_default();
    Some(format!("\n{said}{to}\n"))
}

/// A text as it is, between fences longer than any in it.
fn fenced(text: &str) -> String {
    let longest = text.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let fence = "`".repeat(longest.max(2) + 1);
    format!("{fence}\n{text}\n{fence}")
}

/// Whether a seat of another conversation may be given this line: what was said and done in the
/// open. Never what was private or noted, memories, tools, failures, or instructions meant for the seats
/// that were there. Whatever hands a conversation to a seat goes through this.
pub(crate) fn shareable(line: &Line) -> bool {
    match line.speaker {
        Speaker::Human
        | Speaker::Model(_)
        | Speaker::Joined(_)
        | Speaker::Left(_)
        | Speaker::Task { .. }
        | Speaker::Roll { private: false, .. }
        | Speaker::Vote(_)
        | Speaker::Tally
        | Speaker::Worked(_) => true,
        Speaker::Aside { .. }
        | Speaker::Tool { .. }
        | Speaker::Roll { .. }
        | Speaker::Remind { .. }
        | Speaker::Due { .. }
        | Speaker::Command { .. }
        | Speaker::Output(_)
        | Speaker::Failed(_)
        | Speaker::Note
        | Speaker::Remember { .. }
        | Speaker::Board { .. }
        | Speaker::Brief => false,
    }
}

/// The most characters of a conversation that are shared: room is left under what a prompt takes
/// of files (`attach::MAX_TEXT_CHARS`), which leaves out whole a file that is longer.
const SHARED_CHARS: usize = 90_000;
const _: () = assert!(SHARED_CHARS + 1_000 < attach::MAX_TEXT_CHARS);

/// Said under the heading of a conversation that was too long to share whole.
const CUT: &str = "*The start of this conversation was cut: only its end is here.*";

/// The lines of a conversation a seat of another may be given (`shareable`), and the title it has
/// for that one. None if nobody spoke in the open.
fn opened(conversation: &Conversation) -> Option<(Vec<Line>, String)> {
    let lines: Vec<Line> = conversation.lines.iter().filter(|line| shareable(line)).cloned().collect();
    // The title it gave itself may be from a private message: then it is another.
    let own = titled(&lines)?;
    let title = if conversation.named { conversation.title.clone() } else { own };
    Some((lines, title))
}

/// What of a conversation a seat of another may read (`opened`), as Markdown without any
/// reasoning, and the file name it gets. A long one keeps its end. None if nobody spoke in the open.
fn shared(conversation: &Conversation, me: &str) -> Option<(String, String)> {
    let (lines, title) = opened(conversation)?;
    let title = title.as_str();
    let head = heading(conversation, title);
    let entries: Vec<String> = lines.iter().filter_map(|line| entry(line, me)).collect();

    let spare = head.len() + CUT.len() + 2;
    let (mut chars, mut bytes) = (SHARED_CHARS.saturating_sub(spare), attach::MAX_TEXT_BYTES.saturating_sub(spare));
    let mut from = entries.len();
    while from > 0 {
        let next = &entries[from - 1];
        let long = next.chars().count();
        if long > chars || next.len() > bytes {
            break;
        }
        (chars, bytes, from) = (chars - long, bytes - next.len(), from - 1);
    }
    if from == 0 {
        return Some((file_name(conversation.id, title, Format::Markdown), head + &entries.concat()));
    }
    let mut kept = entries[from..].concat();
    if kept.is_empty() {
        // The last message alone is too long: its end.
        let last = &entries[from - 1];
        let (mut left, mut at) = (bytes, last.len());
        for (i, c) in last.char_indices().rev().take(chars) {
            if c.len_utf8() > left {
                break;
            }
            (left, at) = (left - c.len_utf8(), i);
        }
        kept = last[at..].to_owned();
    }
    Some((file_name(conversation.id, title, Format::Markdown), format!("{head}\n{CUT}\n{kept}")))
}

/// A conversation as a seat of another one may read it: the file name it gets and its text.
/// None if nobody spoke in the open. `me` is what the user is called.
pub fn shared_text(dir: &Path, id: u64, me: &str) -> Result<Option<(String, String)>> {
    Ok(shared(&read(&file(dir, id))?, me))
}

/// How many bytes `shared_text` gives for each saved conversation that has something to share.
pub fn shared_sizes(dir: &Path, me: &str) -> Vec<(u64, u64)> {
    saved(dir).filter_map(|one| shared(&one, me).map(|(_, text)| (one.id, text.len() as u64))).collect()
}

/// The most conversations a seat's search lists.
const MAX_PAST: usize = 20;

/// The saved conversations as the seats of one may look things up in them: what was said in the
/// open (`shareable`), never of those kept from others or of scenarios, which hold secrets.
#[derive(Clone, Debug, PartialEq)]
pub struct Past {
    pub folder: PathBuf,
    /// The conversation the seats are in, which is left out.
    pub current: Option<u64>,
    /// What the user is called.
    pub me: String,
}

impl Past {
    /// Whether these seats may know of a conversation. Both the search and the reading ask it.
    fn readable(&self, conversation: &Conversation) -> bool {
        Some(conversation.id) != self.current && !conversation.character && !conversation.withheld
    }

    /// The conversations with every word typed, newest first, or the newest ones for no words.
    pub fn search(&self, typed: &str) -> String {
        let words: Vec<String> = typed.split_whitespace().map(str::to_lowercase).collect();
        let mut hits: Vec<(u64, String)> = saved(&self.folder)
            .filter(|one| self.readable(one))
            .filter_map(|one| {
                let (lines, title) = opened(&one)?;
                let hit = found(&one, &title, lines.iter(), &words)?;
                let who = one.seats.clone().unwrap_or_else(|| participants(&one.lines));
                let who = who.iter().map(|who| who.name()).collect::<Vec<_>>().join(", ");
                let mut text = format!("{} · {} · {title}", one.id, day(one.id));
                if !who.is_empty() {
                    text += &format!(" · with {who}");
                }
                if one.archived {
                    text += " (archived)";
                }
                if let Some(snippet) = hit.snippet {
                    text += &format!("\n    {snippet}");
                }
                Some((one.id, text))
            })
            .collect();
        if hits.is_empty() {
            return "Nothing found.".into();
        }
        hits.sort_by_key(|(id, _)| std::cmp::Reverse(*id));
        let more = hits.len() > MAX_PAST;
        let mut out: Vec<String> = hits.into_iter().take(MAX_PAST).map(|(_, text)| text).collect();
        if more {
            out.push("… and older ones: search for more words".into());
        }
        out.join("\n")
    }

    /// What was said in one conversation, from message `from` (1 is the first) on, as much as a
    /// tool's answer holds. One that may not be read is not told from one that is not there.
    pub fn read(&self, id: u64, from: usize) -> Result<String> {
        let one = read(&file(&self.folder, id)).ok().filter(|one| one.id == id && self.readable(one));
        let open = one.and_then(|one| opened(&one).map(|open| (one, open)));
        let (one, (lines, title)) = open.with_context(|| format!("there is no conversation {id}"))?;
        let entries: Vec<String> = lines.iter().filter_map(|line| entry(line, &self.me)).collect();
        let (from, total) = (from.max(1), entries.len());
        anyhow::ensure!(from <= total, "it has only {total} messages");
        let mut out = heading(&one, &title);
        let mut left = MAX_CHARS.saturating_sub(out.chars().count());
        let mut next = from;
        for said in &entries[from - 1..] {
            let long = said.chars().count();
            if long > left && next > from {
                break;
            }
            next += 1;
            if long > left {
                // This one alone is too long.
                out.extend(said.chars().take(left));
                out.push_str("… (this message is cut short)\n");
                break;
            }
            out.push_str(said);
            left -= long;
        }
        if next <= total {
            out.push_str(&format!("\n… {total} messages in all: read on from message {next}\n"));
        }
        Ok(out)
    }
}

fn exported(conversation: &Conversation, format: Format, me: &str) -> Result<String> {
    Ok(match format {
        Format::Markdown => markdown(conversation, me),
        Format::Json => serde_json::to_string_pretty(conversation)?,
    })
}

/// A conversation as it is exported, for the clipboard. `me` is what the user is called.
pub fn export_text(dir: &Path, id: u64, format: Format, me: &str) -> Result<String> {
    exported(&read(&file(dir, id))?, format, me)
}

/// Write a conversation to a file of its own, somewhere else. `me` is what the user is called.
pub fn export(dir: &Path, id: u64, to: &Path, format: Format, me: &str) -> Result<()> {
    let text = export_text(dir, id, format, me)?;
    std::fs::write(to, text).with_context(|| format!("writing {}", to.display()))
}

/// Every conversation as it is exported, with the file name it gets. Two with the same day
/// and title get a number after the name.
pub fn export_files(dir: &Path, format: Format, me: &str) -> Result<Vec<(String, String)>> {
    let mut taken = std::collections::BTreeSet::new();
    let mut files = Vec::new();
    for summary in &list(dir) {
        let name = export_name(summary, format);
        let stem = name.strip_suffix(&format!(".{}", format.ext())).unwrap_or(&name);
        let mut name = name.clone();
        let mut n = 1;
        while !taken.insert(name.to_lowercase()) {
            n += 1;
            name = format!("{stem} ({n}).{}", format.ext());
        }
        files.push((name, export_text(dir, summary.id, format, me)?));
    }
    Ok(files)
}

/// Write every conversation into a folder, one file each, and say how many.
pub fn export_all(dir: &Path, into: &Path, format: Format, me: &str) -> Result<usize> {
    let files = export_files(dir, format, me)?;
    for (name, text) in &files {
        let to = into.join(name);
        std::fs::write(&to, text).with_context(|| format!("writing {}", to.display()))?;
    }
    Ok(files.len())
}

/// Write every conversation into one zip file, one file each inside, and say how many.
pub fn export_zip(dir: &Path, to: &Path, format: Format, me: &str) -> Result<usize> {
    let files = export_files(dir, format, me)?;
    let out = std::fs::File::create(to).with_context(|| format!("writing {}", to.display()))?;
    let mut zip = zip::ZipWriter::new(std::io::BufWriter::new(out));
    let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (name, text) in &files {
        zip.start_file(name.as_str(), options)?;
        std::io::Write::write_all(&mut zip, text.as_bytes())?;
    }
    if format == Format::Json {
        for (name, path) in attachments(dir) {
            zip.start_file(name.as_str(), options)?;
            std::io::Write::write_all(&mut zip, &std::fs::read(&path)?)?;
        }
    }
    zip.finish().with_context(|| format!("writing {}", to.display()))?;
    Ok(files.len())
}

/// What an import did: conversations added, ones already there, and files that were not one.
#[derive(Default, Debug, PartialEq)]
pub struct Imported {
    pub added: usize,
    pub skipped: usize,
    pub failed: usize,
}

impl Imported {
    /// One short line for the window: "Imported 3. 1 was already there."
    pub fn line(&self) -> String {
        let mut line = format!("Imported {}.", self.added);
        match self.skipped {
            0 => {}
            1 => line += " 1 was already there.",
            n => line += &format!(" {n} were already there."),
        }
        match self.failed {
            0 => {}
            1 => line += " 1 file was not a conversation.",
            n => line += &format!(" {n} files were not conversations."),
        }
        line
    }

    /// Put one exported conversation among the others. The same one already there is left
    /// alone; another with its id is added under a free one.
    /// Returns the id it had and the one it was added under.
    fn take(&mut self, dir: &Path, text: &str) -> Option<(u64, u64)> {
        let Ok(mut conversation) = serde_json::from_str::<Conversation>(text) else {
            self.failed += 1;
            return None;
        };
        let was = conversation.id;
        if conversation.changed == 0 {
            conversation.changed = conversation.id;
        }
        // A file from elsewhere does not let the seats into folders here.
        conversation.projects.clear();
        // Nor into the conversations here.
        conversation.past = false;
        // Nor to the memories here.
        conversation.own.memories = Some(false);
        // Nor to the web.
        conversation.own.web = Some(false);
        // Nor does work its seats hand off run by itself.
        conversation.own.auto_run = None;
        // Nor does it have an agent here write on.
        conversation.summary.on = false;
        conversation.board = conversation.board.bare();
        stilled(&mut conversation.lines);
        conversation.folder = conversation.folder.as_deref().and_then(crate::config::folder);
        conversation.tags = crate::config::tags(&conversation.tags);
        let same = |id| {
            let mut there = read(&file(dir, id)).ok()?;
            stilled(&mut there.lines);
            let own = Own { memories: Some(false), web: Some(false), auto_run: None, ..there.own };
            let summary = Earlier { on: false, ..there.summary.clone() };
            let board = there.board.bare();
            let there = Conversation { projects: Vec::new(), past: false, own, summary, board, ..there };
            Some(serde_json::to_value(there).ok())
        };
        let mine = serde_json::to_value(&conversation).ok();
        while let Some(there) = same(conversation.id) {
            if there == mine {
                self.skipped += 1;
                return None;
            }
            conversation.id += 1;
        }
        // A file there that cannot be read is not overwritten either.
        while file(dir, conversation.id).exists() {
            conversation.id += 1;
        }
        match write(&file(dir, conversation.id), &conversation) {
            Ok(()) => {
                self.added += 1;
                Some((was, conversation.id))
            }
            Err(_) => {
                self.failed += 1;
                None
            }
        }
    }
}

/// Add conversations exported as JSON: `.json` files, or `.zip` files with them inside.
pub fn import(dir: &Path, paths: &[PathBuf]) -> Result<Imported> {
    std::fs::create_dir_all(dir).with_context(|| format!("making {}", dir.display()))?;
    let mut imported = Imported::default();
    for path in paths {
        let zipped = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip"));
        if !zipped {
            match std::fs::read_to_string(path) {
                Ok(text) => {
                    imported.take(dir, &text);
                }
                Err(_) => imported.failed += 1,
            }
            continue;
        }
        let Ok(mut zip) =
            std::fs::File::open(path).map_err(anyhow::Error::from).and_then(|f| Ok(zip::ZipArchive::new(f)?))
        else {
            imported.failed += 1;
            continue;
        };
        // The id each conversation had in the export, and the one it has here.
        let mut ids = Vec::new();
        for i in 0..zip.len() {
            let Ok(mut entry) = zip.by_index(i) else {
                imported.failed += 1;
                continue;
            };
            if !entry.is_file() || !entry.name().is_ok_and(|n| n.to_lowercase().ends_with(".json")) {
                continue;
            }
            let mut text = String::new();
            match std::io::Read::read_to_string(&mut entry, &mut text) {
                Ok(_) => ids.extend(imported.take(dir, &text)),
                Err(_) => imported.failed += 1,
            }
        }
        for i in 0..zip.len() {
            let Ok(mut entry) = zip.by_index(i) else { continue };
            let Some((from, name)) = entry.name().ok().and_then(|n| attached_entry(&n)) else { continue };
            let Some((_, to)) = ids.iter().find(|(was, _)| *was == from) else { continue };
            let folder = crate::attach::folder(dir, *to);
            let path = folder.join(crate::attach::clean_name(&name));
            let mut bytes = Vec::new();
            if entry.is_file() && !path.exists() && std::io::Read::read_to_end(&mut entry, &mut bytes).is_ok() {
                let _ = std::fs::create_dir_all(&folder).and_then(|()| std::fs::write(&path, bytes));
            }
        }
    }
    Ok(imported)
}

/// The conversation id and file name of an attached file in an export: `.../files/<id>/<name>`.
fn attached_entry(entry: &str) -> Option<(u64, String)> {
    let mut parts = entry.rsplit('/');
    let name = parts.next().filter(|name| !name.is_empty())?;
    let id = parts.next()?.parse().ok()?;
    (parts.next()? == "files").then(|| (id, name.to_string()))
}

/// How long ago a conversation started: "just now", "5 min ago", "3 h ago", "12 d ago".
pub fn age(id: u64, now: u64) -> String {
    match now.saturating_sub(id) / 60_000 {
        0 => "just now".into(),
        minutes @ 1..60 => format!("{minutes} min ago"),
        minutes @ 60..1440 => format!("{} h ago", minutes / 60),
        minutes => format!("{} d ago", minutes / 1440),
    }
}

/// How long ago, for a narrow list: "now", "5m", "2h", "3d".
pub fn short_age(at: u64, now: u64) -> String {
    match now.saturating_sub(at) / 60_000 {
        0 => "now".into(),
        minutes @ 1..60 => format!("{minutes}m"),
        minutes @ 60..1440 => format!("{}h", minutes / 60),
        minutes => format!("{}d", minutes / 1440),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::turns::{Reaction, Who};

    #[test]
    fn the_clock_is_told_in_words() {
        let before = now();
        let told = clock();
        assert!((before..=now()).contains(&told.at));
        let form = regex::Regex::new(r"^[A-Z][a-z]+day \d{1,2} [A-Z][a-z]+ \d{4}, \d\d:\d\d( UTC)?$").unwrap();
        assert!(form.is_match(&told.said), "{}", told.said);
    }

    /// `save` with no connectors on.
    fn save(
        dir: &Path,
        id: u64,
        lines: &[Line],
        seats: &[Who],
        cast: &[Seat],
        archived: bool,
        name: Option<&str>,
    ) -> Result<Option<Summary>> {
        super::save(
            dir,
            id,
            Kept {
                lines,
                seats,
                cast,
                connectors: &[],
                projects: &[],
                character: false,
                actions: false,
                past: false,
                own: Own::default(),
                wordings: &OwnWordings::new(),
                origin: None,
                summary: &Earlier::default(),
                board: &Board::default(),
            },
            Marks { archived, name, ..Marks::default() },
        )
    }

    #[test]
    fn what_a_conversation_has_its_own_say_on_is_kept_beside_the_rest() {
        let own = Own { fair: Some(false), tag_space: Some(true), ..Own::default() };
        let json = serde_json::to_value(Conversation { own, ..blank(1) }).unwrap();
        assert_eq!((json["fair"].as_bool(), json["tag_space"].as_bool()), (Some(false), Some(true)));
        for absent in ["own", "flow", "whispers", "open_notes"] {
            assert!(json.get(absent).is_none(), "{absent}");
        }
        // A file from before they were held together.
        let old = r#"{"id":1,"title":"t","whispers":true,"lines":[]}"#;
        let read: Conversation = serde_json::from_str(old).unwrap();
        assert_eq!(read.own, Own { whispers: Some(true), ..Own::default() });
    }

    #[test]
    fn a_search_finds_every_word_in_what_was_said_names_and_titles() {
        let dir = std::env::temp_dir().join(format!("roundtable-search-{}", now()));
        std::fs::create_dir_all(&dir).unwrap();
        let first = r#"{"id":1,"title":"Ships","seats":["Finch"],"lines":[
            {"speaker":"Human","text":"Tell me about **Harbour** cranes."},
            {"speaker":{"Model":"Finch"},"text":"They lift containers."},
            {"speaker":{"Tool":{"by":"Finch","private":false}},"text":"secretword"},
            {"speaker":"Brief","text":"briefword"}]}"#;
        let second = r#"{"id":2,"title":"Apples","lines":[{"speaker":"Human","text":"I like pears."}]}"#;
        std::fs::write(file(&dir, 1), first).unwrap();
        std::fs::write(file(&dir, 2), second).unwrap();
        let ids = |typed: &str| search(&dir, typed).into_iter().map(|hit| hit.id).collect::<Vec<_>>();
        // Words from two lines, any case, markdown left out.
        let hits = search(&dir, "harbour CONTAINERS");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].snippet.as_deref(), Some("Tell me about Harbour cranes."));
        // A seat's name or the title alone: no snippet.
        assert_eq!(search(&dir, "finch"), [Hit { id: 1, snippet: None }]);
        assert_eq!(ids("apples pears"), [2]);
        assert_eq!(ids("e"), [2, 1]);
        // Tools' lines and briefs are not searched; nothing typed finds nothing.
        assert!(ids("secretword").is_empty() && ids("briefword").is_empty() && ids("  ").is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_snippet_is_cut_around_what_was_found() {
        let text = format!("{}Needle{}", "a ".repeat(60), " b".repeat(60));
        let short = around(&text, &text.to_lowercase(), "needle");
        assert!(short.starts_with('…') && short.ends_with('…') && short.contains("Needle"));
        assert_eq!(around("Ä needle", "ä needle", "needle"), "Ä needle");
    }

    #[test]
    fn an_older_conversation_is_given_the_seats_it_names() {
        use crate::config::Agent;
        let dir = std::env::temp_dir().join(format!("roundtable-adopt-{}", now()));
        std::fs::create_dir_all(&dir).unwrap();
        let old = r#"{"id":5,"title":"hello","seats":["Ash"],"lines":[
            {"speaker":"Human","text":"hello"},{"speaker":{"Model":"Finch"},"text":"Hi."},
            {"speaker":{"Model":"Gone"},"text":"Bye."}]}"#;
        std::fs::write(file(&dir, 5), old).unwrap();
        let seat = |name: &str, agent| Seat { name: name.into(), model: "m".into(), ..Seat::of(agent) };
        let settings = [seat("Finch", Agent::Grok), seat("Other", Agent::Gpt), seat("Ash", Agent::Claude)];
        assert_eq!(adopt(&dir, &settings, &["chess".to_string()]), 1);
        // Who is in it, then who spoke; nobody for a name the settings do not know.
        let cast = load(&dir, 5).unwrap().cast;
        assert_eq!(cast, [settings[2].clone(), settings[0].clone()]);
        assert_eq!(list(&dir)[0].cast, cast);
        // Its seats are its own from then on.
        assert_eq!(adopt(&dir, &[seat("Ash", Agent::Gpt)], &[]), 0);
        assert_eq!(load(&dir, 5).unwrap().cast, cast);
        assert_eq!(load(&dir, 5).unwrap().connectors.as_deref(), Some(&["chess".to_string()][..]));
        // One that has its seats but not its connectors is given those alone.
        let seated = r#"{"id":6,"title":"hi","seats":[],"cast":[],"lines":[{"speaker":"Human","text":"hi"}]}"#;
        std::fs::write(file(&dir, 6), seated).unwrap();
        assert_eq!(load(&dir, 6).unwrap().connectors, None);
        assert_eq!(adopt(&dir, &settings, &[]), 1);
        assert_eq!((load(&dir, 6).unwrap().cast, load(&dir, 6).unwrap().connectors), (vec![], Some(vec![])));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn conversations_are_saved_listed_loaded_and_deleted() {
        let dir = std::env::temp_dir().join(format!("roundtable-test-{}", now()));
        let gpt = Who::new("GPT");
        let line = |speaker, text: &str| Line {
            speaker,
            text: text.into(),
            to: None,
            at: None,
            project: None,
            files: Vec::new(),
            thought: String::new(),
            deed: Deed::Said,
            usage: None,
            held: None,
            by: String::new(),
            edited: false,
            reactions: Vec::new(),
            readers: Vec::new(),
        };
        let long = "word ".repeat(40);
        let said =
            [line(Speaker::Note, "Grok cannot join"), line(Speaker::Human, &long), line(Speaker::Model(gpt), "Hi.")];

        let seats = [gpt, Who::new("Haiku")];
        let joined = [line(Speaker::Joined(gpt), "")];
        assert_eq!(save(&dir, 1, &said[..1], &seats, &[], false, None).unwrap(), None);
        assert_eq!(save(&dir, 1, &joined, &seats, &[], false, None).unwrap(), None);
        assert!(list(&dir).is_empty());

        let mut first = save(&dir, 1, &said, &seats, &[], false, None).unwrap().unwrap();
        assert_eq!(first.title.chars().count(), TITLE_CHARS + 1);
        assert_eq!(first.who, seats);
        let second = save(&dir, 2, &[line(Speaker::Human, "hello")], &[], &[], false, None).unwrap().unwrap();
        assert_eq!(second.title, "hello");
        let private = [line(Speaker::Aside { from: HUMAN, to: gpt }, "psst")];
        assert_eq!(save(&dir, 4, &private, &seats, &[], false, None).unwrap().unwrap().title, "psst");
        delete(&dir, 4).unwrap();
        let briefed = [line(Speaker::Brief, ""), line(Speaker::Brief, "Speak as pirates.")];
        assert_eq!(save(&dir, 4, &briefed[..1], &seats, &[], false, None).unwrap(), None);
        assert_eq!(save(&dir, 4, &briefed, &seats, &[], false, None).unwrap().unwrap().title, "Speak as pirates.");
        delete(&dir, 4).unwrap();
        assert!(second.who.is_empty());
        assert_eq!(list(&dir), [second.clone(), first.clone()]);

        archive(&dir, 1, true).unwrap();
        first.archived = true;
        assert_eq!(list(&dir), [second.clone(), first.clone()]);

        let named = rename(&dir, 2, "  Greetings ").unwrap();
        assert_eq!((named.title.as_str(), named.named), ("Greetings", true));
        let kept =
            save(&dir, 2, &[line(Speaker::Human, "hello")], &[], &[], false, Some("Greetings")).unwrap().unwrap();
        assert_eq!(kept, named);
        assert_eq!(list(&dir), [named, first]);
        assert_eq!(rename(&dir, 2, " ").unwrap(), second);

        // Renaming and archiving keep who is in it.
        let Loaded { lines, seats: kept, .. } = load(&dir, 1).unwrap();
        assert_eq!(kept.as_deref(), Some(&seats[..]));
        assert_eq!(lines.len(), 2);
        std::fs::write(file(&dir, 3), r#"{"id":3,"title":"old","lines":[]}"#).unwrap();
        assert_eq!(load(&dir, 3).unwrap().seats, None);
        // A file from before conversations had their own seats: the ones that spoke.
        let old = r#"{"id":3,"title":"old","lines":[{"speaker":"Human","text":"hi"},{"speaker":{"Model":"GPT"},"text":"Hi."}]}"#;
        std::fs::write(file(&dir, 3), old).unwrap();
        assert_eq!(load(&dir, 3).unwrap().seats.as_deref(), Some(&[gpt][..]));
        delete(&dir, 3).unwrap();
        assert_eq!((lines[1].speaker, lines[1].text.as_str()), (Speaker::Model(gpt), "Hi."));

        delete(&dir, 1).unwrap();
        assert_eq!(list(&dir).len(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_new_conversation_is_listed_before_anything_is_said() {
        let dir = std::env::temp_dir().join(format!("roundtable-create-{}", now()));
        let gpt = Who::new("GPT");
        let line = |speaker, text: &str| Line {
            speaker,
            text: text.into(),
            to: None,
            at: None,
            project: None,
            files: Vec::new(),
            thought: String::new(),
            deed: Deed::Said,
            usage: None,
            held: None,
            by: String::new(),
            edited: false,
            reactions: Vec::new(),
            readers: Vec::new(),
        };
        let made = create(
            &dir,
            7,
            Kept {
                lines: &[],
                seats: &[],
                cast: &[],
                connectors: &[],
                projects: &[],
                character: false,
                actions: false,
                past: false,
                own: Own::default(),
                wordings: &OwnWordings::new(),
                origin: None,
                summary: &Earlier::default(),
                board: &Board::default(),
            },
        )
        .unwrap();
        assert_eq!((made.title.as_str(), made.named, made.changed), (UNTITLED, false, 7));
        assert_eq!(list(&dir), [made]);
        // A seat coming in is kept, under the same title.
        let joined = [line(Speaker::Joined(gpt), "")];
        let seated = save(&dir, 7, &joined, &[gpt], &[], false, None).unwrap().unwrap();
        assert_eq!((seated.title.as_str(), seated.who.as_slice()), (UNTITLED, &[gpt][..]));
        assert!(!said(&joined));
        // The first thing said titles it.
        let hello = [joined[0].clone(), line(Speaker::Human, "hello")];
        assert_eq!(save(&dir, 7, &hello, &[gpt], &[], false, None).unwrap().unwrap().title, "hello");
        assert!(said(&hello));
        assert_eq!(rename(&dir, 7, "").unwrap().title, "hello");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_list_shows_the_last_message_and_when_it_was_said() {
        let dir = std::env::temp_dir().join(format!("roundtable-last-{}", now()));
        let (gpt, claude) = (Who::new("GPT"), Who::new("Claude"));
        let line = |speaker, text: &str| Line {
            speaker,
            text: text.into(),
            to: None,
            at: None,
            project: None,
            files: Vec::new(),
            thought: String::new(),
            deed: Deed::Said,
            usage: None,
            held: None,
            by: String::new(),
            edited: false,
            reactions: Vec::new(),
            readers: Vec::new(),
        };
        let mut said = vec![line(Speaker::Human, "hello"), line(Speaker::Model(gpt), "**Hi** there,\nAda.")];
        // Notes, briefs, comings and goings and a model's own notes are not messages.
        said.extend([
            line(Speaker::Note, "oops"),
            line(Speaker::Brief, "Be brief."),
            line(Speaker::Left(gpt), ""),
            line(Speaker::Aside { from: claude, to: gpt }, "psst"),
        ]);
        let summary = save(&dir, 1, &said, &[], &[], false, None).unwrap().unwrap();
        assert_eq!(summary.last, Some((Speaker::Model(gpt), "Hi there, Ada.".into())));
        assert_eq!(list(&dir), [summary]);

        // A change that is not a message keeps the time; a new one moves it.
        let mut old = read(&file(&dir, 1)).unwrap();
        old.changed = 5;
        write(&file(&dir, 1), &old).unwrap();
        assert_eq!(save(&dir, 1, &said, &[gpt], &[], false, None).unwrap().unwrap().changed, 5);
        said.push(line(Speaker::Aside { from: claude, to: HUMAN }, &"long ".repeat(30)));
        let moved = save(&dir, 1, &said, &[gpt], &[], false, None).unwrap().unwrap();
        assert!(moved.changed > 5);
        let (speaker, text) = moved.last.unwrap();
        assert_eq!((speaker, text.chars().count()), (Speaker::Aside { from: claude, to: HUMAN }, TITLE_CHARS + 1));

        // A file from before the time was kept takes the time it started.
        std::fs::write(file(&dir, 2), r#"{"id":2,"title":"old","lines":[]}"#).unwrap();
        assert_eq!(read(&file(&dir, 2)).unwrap().changed, 2);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn ages_are_short() {
        let minute = 60_000;
        let ages: Vec<_> = [0, minute, 59 * minute, 60 * minute, 1439 * minute, 1440 * minute]
            .map(|ago| short_age(10_000 * minute - ago, 10_000 * minute))
            .into();
        assert_eq!(ages, ["now", "1m", "59m", "1h", "23h", "1d"]);
    }

    #[test]
    fn conversations_are_exported() {
        let dir = std::env::temp_dir().join(format!("roundtable-export-{}", now()));
        let out = dir.join("out");
        std::fs::create_dir_all(&out).unwrap();
        let (gpt, claude) = (Who::new("GPT"), Who::new("Claude"));
        let line = |speaker, text: &str, to| Line {
            speaker,
            text: text.into(),
            to,
            at: None,
            project: None,
            files: Vec::new(),
            thought: String::new(),
            deed: Deed::Said,
            usage: None,
            held: None,
            by: String::new(),
            edited: false,
            reactions: Vec::new(),
            readers: Vec::new(),
        };
        let mut thinking = line(Speaker::Model(gpt), "A test.", Some(claude));
        thinking.thought = "They want a test.".into();
        thinking.reactions = vec![Reaction { by: HUMAN, emoji: "👍".into() }];
        let said = [
            line(Speaker::Human, "What: is <this>?", None),
            thinking,
            line(Speaker::Aside { from: claude, to: claude }, "Remember it.", None),
            line(Speaker::Aside { from: HUMAN, to: claude }, "You are the spy.", None),
            line(Speaker::Aside { from: claude, to: HUMAN }, "Understood.", None),
            line(Speaker::Left(gpt), "", None),
        ];
        let id = 1_765_584_000_000;
        let summary = save(&dir, id, &said, &[gpt, claude], &[], false, None).unwrap().unwrap();
        // The same day and title again.
        save(&dir, id + 1, &said[..1], &[], &[], false, None).unwrap();

        assert_eq!(export_name(&summary, Format::Markdown), "2025-12-13 What is this.md");
        assert_eq!(day(0), "1970-01-01");
        assert_eq!(day(951_782_400_000), "2000-02-29");

        let to = out.join("one.md");
        export(&dir, id, &to, Format::Markdown, "Ada").unwrap();
        let text = std::fs::read_to_string(&to).unwrap();
        let expected = "# What: is <this>?\n\n2025-12-13 · GPT, Claude\n\n**Ada:** What: is <this>?\n\n\
                        **GPT:** A test. @claude\n\n*Reactions: 👍 Ada*\n\n<details><summary>Thought</summary>\n\nThey want a test.\n\n</details>\n\n*Claude notes:* Remember it.\n\n*🔒 Ada to Claude, private:* You are the spy.\n\n\
                        *🔒 Claude to Ada, private:* Understood.\n\n*GPT left.*\n";
        assert_eq!(text, expected);

        assert_eq!(export_all(&dir, &out, Format::Json, "Ada").unwrap(), 2);
        // What is exported as JSON can be put back among the conversations.
        let copy = read(&out.join("2025-12-13 What is this.json")).unwrap();
        let again = read(&out.join("2025-12-13 What is this (2).json")).unwrap();
        assert_eq!((copy.id.min(again.id), copy.id.max(again.id)), (id, id + 1));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_line_keeps_its_time() {
        let dir = std::env::temp_dir().join(format!("roundtable-time-{}", now()));
        let line = |text: &str, at| Line {
            speaker: Speaker::Human,
            text: text.into(),
            to: None,
            at,
            project: None,
            files: Vec::new(),
            thought: String::new(),
            deed: Deed::Said,
            usage: None,
            held: None,
            by: String::new(),
            edited: false,
            reactions: Vec::new(),
            readers: Vec::new(),
        };
        let said = [line("before times", None), line("now", Some(1_765_584_000_000))];
        save(&dir, 1, &said, &[], &[], false, None).unwrap();
        let times: Vec<_> = load(&dir, 1).unwrap().lines.iter().map(|line| line.at).collect();
        assert_eq!(times, [None, Some(1_765_584_000_000)]);
        let text = std::fs::read_to_string(file(&dir, 1)).unwrap();
        assert_eq!(text.matches("\"at\"").count(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_summary_is_kept_and_an_imported_one_is_not_written_on() {
        let base = std::env::temp_dir().join(format!("roundtable-summary-{}", now()));
        let (from, to) = (base.join("from"), base.join("to"));
        let mut conversation = blank(7);
        conversation.title = "Boats".into();
        let bare = serde_json::to_string(&conversation).unwrap();
        assert!(!bare.contains("summary"), "nothing of it in a file without one");
        assert!(serde_json::from_str::<Conversation>(&bare).unwrap().summary.is_empty());
        conversation.summary = Earlier { on: true, text: "Kim sails.".into(), covers: 3, ..Earlier::default() };
        std::fs::create_dir_all(&from).unwrap();
        write(&file(&from, 7), &conversation).unwrap();
        assert_eq!(load(&from, 7).unwrap().summary, conversation.summary);
        let mut again = Imported::default();
        let text = serde_json::to_string(&conversation).unwrap();
        std::fs::create_dir_all(&to).unwrap();
        assert_eq!(again.take(&to, &text), Some((7, 7)));
        assert_eq!(load(&to, 7).unwrap().summary, Earlier { on: false, ..conversation.summary.clone() });
        assert_eq!(again.take(&to, &text), None);
        // Nor is it another one once it is written on here.
        let mut there = read(&file(&to, 7)).unwrap();
        there.summary.on = true;
        write(&file(&to, 7), &there).unwrap();
        assert_eq!((again.take(&to, &text), again.added, again.skipped), (None, 1, 2));
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn conversations_are_imported() {
        let base = std::env::temp_dir().join(format!("roundtable-import-{}", now()));
        let (from, into) = (base.join("from"), base.join("into"));
        let said = [Line {
            speaker: Speaker::Human,
            text: "Hello there".into(),
            to: None,
            at: None,
            project: None,
            files: Vec::new(),
            thought: String::new(),
            deed: Deed::Said,
            usage: None,
            held: None,
            by: String::new(),
            edited: false,
            reactions: Vec::new(),
            readers: Vec::new(),
        }];
        let (a, b) = (1_765_584_000_000, 1_765_584_000_500);
        save(&from, a, &said, &[], &[], false, None).unwrap();
        save(&from, b, &said[..], &[], &[], true, Some("Kept")).unwrap();
        let zip = base.join("all.zip");
        assert_eq!(export_zip(&from, &zip, Format::Json, "Ada").unwrap(), 2);

        let broken = base.join("broken.json");
        std::fs::write(&broken, "not a conversation").unwrap();
        let done = import(&into, &[zip.clone(), broken]).unwrap();
        assert_eq!(done, Imported { added: 2, skipped: 0, failed: 1 });
        let ids = |dir| list(dir).into_iter().map(|s| (s.id, s.title)).collect::<Vec<_>>();
        assert_eq!(ids(&into), ids(&from));

        // The same again is left alone; one with the same id that differs is added as a copy.
        assert_eq!(import(&into, std::slice::from_ref(&zip)).unwrap(), Imported { skipped: 2, ..Default::default() });
        rename(&from, a, "Changed").unwrap();
        let one = base.join("one.json");
        export(&from, a, &one, Format::Json, "Ada").unwrap();
        assert_eq!(import(&into, &[one]).unwrap(), Imported { added: 1, ..Default::default() });
        assert_eq!(read(&file(&into, a + 1)).unwrap().title, "Changed");
        assert_eq!(read(&file(&into, a)).unwrap().title, "Hello there");
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn attached_files_travel_with_an_exported_conversation() {
        let base = std::env::temp_dir().join(format!("roundtable-files-{}", now()));
        let (from, into) = (base.join("from"), base.join("into"));
        let said = [Line {
            speaker: Speaker::Human,
            text: "Look".into(),
            to: None,
            at: None,
            project: None,
            files: vec!["shot.png".into()],
            thought: String::new(),
            deed: Deed::Said,
            usage: None,
            held: None,
            by: String::new(),
            edited: false,
            reactions: Vec::new(),
            readers: Vec::new(),
        }];
        let a = 1_765_584_000_000;
        save(&from, a, &said, &[], &[], false, None).unwrap();
        let upload = crate::attach::upload("shot.png", b"\x89PNG\r\n\x1a\nimage".to_vec()).unwrap();
        crate::attach::store(&crate::attach::folder(&from, a), &[upload]).unwrap();
        // Another conversation already has the id here, so this one is added under the next.
        save(&into, a, &said[..0], &[], &[], false, Some("Other")).unwrap();
        let zip = base.join("all.zip");
        export_zip(&from, &zip, Format::Json, "Ada").unwrap();
        assert_eq!(import(&into, std::slice::from_ref(&zip)).unwrap().added, 1);
        let moved = crate::attach::folder(&into, a + 1).join("shot.png");
        assert_eq!(std::fs::read(moved).unwrap(), b"\x89PNG\r\n\x1a\nimage");
        assert!(!crate::attach::folder(&into, a).exists());
        delete(&from, a).unwrap();
        assert!(!crate::attach::folder(&from, a).exists());
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn ages() {
        let minute = 60_000;
        assert_eq!(age(1000, 500), "just now");
        assert_eq!(age(0, 5 * minute), "5 min ago");
        assert_eq!(age(0, 150 * minute), "2 h ago");
        assert_eq!(age(0, 3 * 1440 * minute), "3 d ago");
    }

    #[test]
    fn what_is_done_and_what_happens_are_exported() {
        let mut t = crate::turns::Turns::new(1, vec![Who::new("Ada")]);
        t.put_down(Deed::Did, "sits down", Vec::new());
        t.put_down(Deed::Happened, "It rains.", Vec::new());
        let kept = serde_json::json!({ "id": 1, "title": "Rain", "lines": t.lines });
        let text = markdown(&serde_json::from_value(kept).unwrap(), "Kim");
        assert!(text.contains("\n*Kim sits down*\n") && text.contains("\n*It rains.*\n"), "{text}");
    }

    /// A conversation as its file holds it, for what is shared of it.
    fn holding(title: &str, named: bool, lines: Vec<Line>) -> Conversation {
        Conversation { title: title.into(), named, lines, ..blank(1_765_584_000_000) }
    }

    fn line(speaker: Speaker, text: &str) -> Line {
        serde_json::from_value(serde_json::json!({ "speaker": speaker, "text": text })).unwrap()
    }

    #[test]
    fn only_what_was_said_in_the_open_is_shared() {
        let (gpt, claude) = (Who::new("GPT"), Who::new("Claude"));
        let mut thinking = line(Speaker::Model(gpt), "A test.");
        thinking.thought = "SECRET thought".into();
        let lines = vec![
            line(Speaker::Brief, "SECRET brief"),
            line(Speaker::Aside { from: HUMAN, to: claude }, "SECRET to one"),
            line(Speaker::Human, "What is this?"),
            thinking,
            line(Speaker::Aside { from: claude, to: HUMAN }, "SECRET answer"),
            line(Speaker::Aside { from: claude, to: claude }, "SECRET note"),
            line(Speaker::Aside { from: claude, to: gpt }, "SECRET whisper"),
            line(Speaker::Tool { by: gpt, private: false }, "SECRET tool"),
            line(Speaker::Tool { by: gpt, private: true }, "SECRET private tool"),
            line(Speaker::Failed(gpt), "SECRET failure"),
            line(Speaker::Note, "SECRET app note"),
            line(Speaker::Left(gpt), ""),
        ];
        let (name, text) = shared(&holding("What is this?", false, lines), "Ada").unwrap();
        assert_eq!(name, "2025-12-13 What is this.md");
        assert_eq!(
            text,
            "# What is this?\n\n2025-12-13 · GPT\n\n**Ada:** What is this?\n\n**GPT:** A test.\n\n*GPT left.*\n"
        );
    }

    #[test]
    fn a_title_from_a_private_message_is_not_shared() {
        let ada = Who::new("Ada");
        let whisper = || line(Speaker::Aside { from: HUMAN, to: ada }, "You are the spy");
        // Titled by the private message, before anything was said aloud.
        let lines = vec![whisper(), line(Speaker::Joined(ada), ""), line(Speaker::Model(ada), "Good evening.")];
        let (name, text) = shared(&holding("You are the spy", false, lines.clone()), "Kim").unwrap();
        assert!(!name.contains("spy") && !text.contains("spy"), "{name}: {text}");
        assert!(text.starts_with("# Good evening."), "{text}");
        // One the user typed is theirs to share.
        assert_eq!(shared(&holding("Dinner", true, lines), "Kim").unwrap().0, "2025-12-13 Dinner.md");
        assert_eq!(shared(&holding("You are the spy", false, vec![whisper()]), "Kim"), None);
        assert_eq!(shared(&holding("Empty", true, vec![line(Speaker::Joined(ada), "")]), "Kim"), None);
    }

    #[test]
    fn a_long_conversation_is_shared_by_its_end_and_reaches_a_prompt_whole() {
        let fits = |text: &str| {
            assert!(text.contains(CUT), "it says it was cut");
            assert!(text.chars().count() <= SHARED_CHARS && text.len() <= attach::MAX_TEXT_BYTES);
            let bytes = attach::upload("long.md", text.into()).unwrap().bytes;
            let file = attach::Attachment { name: "long.md".into(), kind: attach::Kind::Text, bytes };
            assert!(attach::written(&[file], |_| false).contains(text.trim_end()), "not left out as too much text");
        };
        // One byte a letter, then three: the first runs out of characters, the second of bytes.
        for letter in ["a", "語"] {
            let lines = (0..400).map(|n| line(Speaker::Human, &format!("{n}. {}", letter.repeat(1000)))).collect();
            let (_, text) = shared(&holding("Long", true, lines), "Kim").unwrap();
            fits(&text);
            assert!(text.starts_with("# Long\n") && text.contains("**Kim:** 399. ") && !text.contains("**Kim:** 0. "));
            // Whole messages: the first one kept has its name.
            assert!(text.split(CUT).nth(1).unwrap().starts_with("\n\n**Kim:** "));

            let one = vec![line(Speaker::Human, &(letter.repeat(300_000) + " the end"))];
            let (_, text) = shared(&holding("One", true, one), "Kim").unwrap();
            fits(&text);
            assert!(text.ends_with("the end\n"));
        }
    }

    /// A folder with these conversations in it, looked at from number 9.
    fn past(name: &str, all: Vec<Conversation>) -> Past {
        let folder = std::env::temp_dir().join(format!("roundtable-past-{name}-{}", now()));
        std::fs::create_dir_all(&folder).unwrap();
        for one in all {
            write(&file(&folder, one.id), &one).unwrap();
        }
        Past { folder, current: Some(9), me: "Kim".into() }
    }

    #[test]
    fn a_seat_finds_and_reads_what_was_said_in_the_open_elsewhere() {
        let ada = Who::new("Ada");
        let mut thinking = line(Speaker::Model(ada), "SQLite it is.");
        thinking.thought = "secret thought".into();
        let lines = vec![
            line(Speaker::Brief, "secret brief"),
            line(Speaker::Aside { from: HUMAN, to: ada }, "secret question"),
            line(Speaker::Human, "Which database?"),
            thinking,
            line(Speaker::Aside { from: ada, to: ada }, "secret note"),
            line(Speaker::Tool { by: ada, private: false }, "secret tool"),
        ];
        let one = |id, title: &str| Conversation { id, seats: Some(vec![ada]), ..holding(title, false, lines.clone()) };
        let past = past(
            "open",
            vec![
                // Titled by the private message.
                one(1, "secret question"),
                Conversation { archived: true, ..one(2, "Which database?") },
                Conversation { withheld: true, ..one(3, "Which database?") },
                Conversation { character: true, ..one(4, "Which database?") },
                Conversation { id: 5, ..holding("secret", false, lines[..2].to_vec()) },
                one(9, "Which database?"),
            ],
        );
        assert_eq!(
            past.search("sqlite DATABASE"),
            "2 · 1970-01-01 · Which database? · with Ada (archived)\n    SQLite it is.\n\
             1 · 1970-01-01 · Which database? · with Ada\n    SQLite it is."
        );
        // No words: the newest.
        assert_eq!(past.search(" ").lines().count(), 2);
        for word in ["secret", "note", "nowhere"] {
            assert_eq!(past.search(word), "Nothing found.", "{word}");
        }
        let text = past.read(1, 1).unwrap();
        assert_eq!(
            text,
            "# Which database?\n\n1970-01-01 · Ada\n\n**Kim:** Which database?\n\n**Ada:** SQLite it is.\n"
        );
        // Kept from others, a scenario, nothing in the open, the current one, none: all alike.
        for id in [3, 4, 5, 9, 77] {
            assert_eq!(past.read(id, 1).unwrap_err().to_string(), format!("there is no conversation {id}"));
        }
        std::fs::remove_dir_all(&past.folder).unwrap();
    }

    #[test]
    fn a_long_conversation_is_read_in_pages_and_a_long_list_is_cut() {
        let lines = (1..=50).map(|n| line(Speaker::Human, &format!("{n}. {}", "語".repeat(1000)))).collect();
        let mut all = vec![Conversation { id: 1, ..holding("Long", true, lines) }];
        let huge = vec![line(Speaker::Human, &"a".repeat(MAX_CHARS * 2)), line(Speaker::Human, "After.")];
        all.push(Conversation { id: 2, ..holding("Huge", true, huge) });
        all.extend((100..130).map(|id| Conversation { id, ..holding("Many", true, vec![line(Speaker::Human, "x")]) }));
        let past = past("long", all);
        let (mut from, mut seen) = (1, 0);
        loop {
            let text = past.read(1, from).unwrap();
            assert!(text.chars().count() < MAX_CHARS + 100);
            assert!(text.contains(&format!("**Kim:** {from}. ")), "a page starts with a whole message");
            seen += text.matches("**Kim:**").count();
            let Some((_, next)) = text.split_once("read on from message ") else { break };
            from = next.trim().parse().unwrap();
        }
        assert_eq!(seen, 50);
        assert_eq!(past.read(1, 51).unwrap_err().to_string(), "it has only 50 messages");
        let huge = past.read(2, 1).unwrap();
        assert!(huge.contains("cut short") && huge.ends_with("read on from message 2\n"));
        assert!(past.read(2, 2).unwrap().ends_with("**Kim:** After.\n"));
        let found = past.search("many");
        assert!(found.starts_with("129 ·") && found.contains("… and older ones"));
        assert_eq!(found.matches("Many").count(), MAX_PAST);
        std::fs::remove_dir_all(&past.folder).unwrap();
    }

    #[test]
    fn a_pinned_conversation_is_not_swept_away_though_empty() {
        let dir = std::env::temp_dir().join(format!("roundtable-pinned-{}", now()));
        std::fs::create_dir_all(&dir).unwrap();
        for id in [1, 2] {
            // As written before there were pins.
            std::fs::write(file(&dir, id), format!(r#"{{"id":{id},"title":"T","seats":[],"lines":[]}}"#)).unwrap();
        }
        assert!(list(&dir).iter().all(|one| !one.pinned));
        pin(&dir, 1, true).unwrap();
        sweep(&dir);
        assert_eq!(list(&dir).iter().map(|one| (one.id, one.pinned)).collect::<Vec<_>>(), [(1, true)]);
        pin(&dir, 1, false).unwrap();
        assert!(drop_empty(&dir, 1));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_folder_and_tags_are_kept_and_no_seat_finds_by_them() {
        let dir = std::env::temp_dir().join(format!("roundtable-folders-{}", now()));
        let said = [line(Speaker::Human, "Hello")];
        save(&dir, 1, &said, &[], &[], false, None).unwrap();
        file_under(&dir, 1, Some("Harbour")).unwrap();
        tag(&dir, 1, &["Lantern".into()]).unwrap();
        let labels = || {
            let one = list(&dir).remove(0);
            (one.folder, one.tags)
        };
        let both = (Some("Harbour".to_string()), vec!["Lantern".to_string()]);
        assert_eq!(labels(), both);
        rename(&dir, 1, "Mine").unwrap();
        archive(&dir, 1, true).unwrap();
        assert_eq!(labels(), both);
        // The user finds it by them; a seat of another conversation does not, nor reads them.
        for typed in ["harbour", "lantern hello"] {
            assert_eq!(search(&dir, typed).len(), 1, "{typed}");
        }
        let past = Past { folder: dir.clone(), current: Some(9), me: "Kim".into() };
        assert!(past.search("hello").contains("Mine"));
        for typed in ["hello", "harbour", "lantern"] {
            let told = past.search(typed);
            assert!(!told.contains("Mine") || typed == "hello", "{typed}");
            assert!(!told.contains("Harbour") && !told.contains("Lantern"), "{told}");
        }
        let (_, text) = shared_text(&dir, 1, "Kim").unwrap().unwrap();
        assert!(!text.contains("Harbour") && !text.contains("Lantern"));
        // One from elsewhere comes with them, made fit to keep.
        let mut wild = read(&file(&dir, 1)).unwrap();
        (wild.folder, wild.tags) = (Some(" a\n b ".into()), vec!["x, y".into(), "X".into(), " ".into()]);
        let into = dir.join("into");
        std::fs::create_dir_all(&into).unwrap();
        let text = serde_json::to_string(&wild).unwrap();
        let mut imported = Imported::default();
        imported.take(&into, &text);
        imported.take(&into, &text);
        assert_eq!((imported.added, imported.skipped), (1, 1));
        let there = list(&into).remove(0);
        assert_eq!((there.folder.as_deref(), there.tags), (Some("a b"), vec!["x".to_string(), "y".to_string()]));
        file_under(&dir, 1, None).unwrap();
        assert_eq!(labels().0, None);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn what_opens_a_conversation_to_others_or_others_to_it_is_kept() {
        let dir = std::env::temp_dir().join(format!("roundtable-withheld-{}", now()));
        let said = [line(Speaker::Human, "Hello")];
        assert!(!save(&dir, 1, &said, &[], &[], false, None).unwrap().unwrap().withheld);
        withhold(&dir, 1, true).unwrap();
        assert!(list(&dir)[0].withheld);
        assert!(rename(&dir, 1, "Mine").unwrap().withheld);
        archive(&dir, 1, true).unwrap();
        assert!(list(&dir)[0].withheld);
        // Files from before are off.
        let old: Conversation = serde_json::from_str(r#"{"id":1,"title":"t","lines":[]}"#).unwrap();
        assert!(!old.past && !old.withheld);
        // An imported conversation's seats are not let into those here, and it is known again.
        let mut open = read(&file(&dir, 1)).unwrap();
        open.past = true;
        open.own.auto_run = Some(true);
        let text = serde_json::to_string(&open).unwrap();
        let into = dir.join("into");
        std::fs::create_dir_all(&into).unwrap();
        let mut imported = Imported::default();
        assert!(imported.take(&into, &text).is_some() && !load(&into, 1).unwrap().past);
        let own = load(&into, 1).unwrap().own;
        assert_eq!((own.memories, own.web), (Some(false), Some(false)), "nor to the memories or the web");
        assert_eq!(load(&into, 1).unwrap().own.auto_run, None, "and no work runs by itself");

        assert!(imported.take(&into, &text).is_none());
        assert_eq!((imported.added, imported.skipped), (1, 1));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn sizes_are_those_of_what_is_shared() {
        let dir = std::env::temp_dir().join(format!("roundtable-sizes-{}", now()));
        std::fs::create_dir_all(&dir).unwrap();
        let ada = Who::new("Ada");
        save(&dir, 1, &[line(Speaker::Human, "Hello")], &[ada], &[], false, None).unwrap();
        save(&dir, 2, &[line(Speaker::Aside { from: HUMAN, to: ada }, "Psst")], &[ada], &[], false, None).unwrap();
        let text = shared_text(&dir, 1, "Kim").unwrap().unwrap().1;
        assert_eq!(shared_sizes(&dir, "Kim"), [(1, text.len() as u64)]);
        assert_eq!(shared_text(&dir, 2, "Kim").unwrap(), None);
        assert!(shared_text(&dir, 3, "Kim").is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
