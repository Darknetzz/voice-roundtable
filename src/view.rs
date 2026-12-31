//! What a window or a phone is sent of the conversation it shows, and how it is built.

use crate::config::{self, ListTags, Seat};
use crate::engine::{Engine, Key, Mic, Reached};
use crate::turns::{self, HUMAN, Phase, Speaker, Who};
use crate::{attach, history, plugin, scenario};
use serde::Serialize;

/// The summary as the settings show it.
#[derive(Serialize, Clone, PartialEq)]
struct Summed {
    on: bool,
    /// The agent that writes it, by name.
    by: Option<String>,
    text: String,
    /// It accounts for the lines before this one.
    covers: usize,
    edited: bool,
    writing: bool,
    /// Why it was not written.
    wrong: Option<String>,
    /// There is something to sum up. Only looked at while it is on.
    needed: bool,
}

impl Summed {
    fn of(engine: &Engine) -> Summed {
        let summary = &engine.here.turns.summary;
        Summed {
            on: summary.on,
            by: engine.summed_by().map(|seat| seat.name.clone()),
            text: summary.text.clone(),
            covers: summary.covers,
            edited: summary.edited,
            writing: engine.summing(),
            wrong: engine.here.unsummed.as_ref().map(|(why, _)| why.clone()),
            needed: summary.on && engine.here.turns.outgrown(),
        }
    }
}

/// Everything the page shows but the activity bars.
#[derive(Serialize, Clone, PartialEq)]
pub struct View {
    pub status: String,
    /// The seat the status begins with, and its colour.
    about: Option<(&'static str, [u8; 3])>,
    live: bool,
    /// The name of the phone its call is on, if it is on one.
    call_place: Option<String>,
    mic_on: bool,
    sound_on: bool,
    /// The volume of the voices and of the app's own sounds, while they are this computer's.
    volumes: Option<(u32, u32)>,
    mic_broken: bool,
    mic_loading: bool,
    /// A model is thinking or speaking.
    busy: bool,
    /// The seat that is, by name.
    holder: Option<&'static str>,
    /// The model that is, as its icon and colour.
    floor: Option<(Option<String>, [u8; 3])>,
    /// Colour the whole message, not only the name.
    whole: bool,
    /// Reply buttons quote the message.
    reply_quote: bool,
    /// Seats' notes are folded.
    fold_notes: bool,
    /// Show a seat's reasoning opened.
    unfold_thinking: bool,
    /// What the page calls the seat whose voice preview is playing.
    previewing: Option<String>,
    /// Who an `@tag` in a message names, lower case, and their colour.
    tags: Vec<(String, Option<[u8; 3]>)>,
    /// The groups of those here, each with their names: `@guards` is all of its.
    groups: Vec<(String, Vec<String>)>,
    /// What the models call you, and your colour.
    me: (String, [u8; 3]),
    /// The emoji drawn for you, or nothing for your initials.
    picture: String,
    lines: Vec<Shown>,
    /// Goes with every place in `lines` the page names (`Turns::edition`).
    edition: u64,
    /// What you typed that waits for the reply in progress to end.
    queued: Vec<String>,
    /// The files attached to the message being typed: name, kind and size.
    attached: Vec<(String, &'static str, String)>,
    /// The saved conversations, newest first.
    history: Vec<Listed>,
    /// The models in the conversation on screen, in seating order.
    cast: Vec<Cast>,
    /// Those who left it, and so can come back.
    absent: Vec<Cast>,
    /// What each seat of it plays, and as which agent and model, by name: empty with the setting off.
    titles: Vec<(&'static str, String)>,
    /// The seats in the settings: each can be copied into it as a seat of its own.
    templates: Vec<Cast>,
    /// It holds as many seats as a conversation may.
    full: bool,
    /// Dots in the conversation list for who took part.
    dots: bool,
    /// How that list shows a conversation's tags.
    list_tags: ListTags,
    /// The conversation list shows the last message and who said it.
    last: bool,
    /// The conversation on screen, once it has been given a file.
    current: Option<u64>,
    /// The app's own number for it while it is open, which it has from the start.
    key: Key,
    /// The instructions for it, which every seat in it is given.
    brief: String,
    /// Character mode: its seats play characters in a scene.
    character: bool,
    /// Its seats may look things up in the other conversations, but in character mode.
    past: bool,
    /// Its seats know and propose memories where the plugin is on, but in character mode.
    memories: bool,
    /// Where they do: who is sent one for everyone, and each seat's name, whether it can have its
    /// own, and who is sent those.
    remembers: Option<Remembers>,
    /// Its seats have the web where the plugin is on.
    web: bool,
    /// Whether its seats have the board where the plugin is on, and what is on it.
    board: (bool, String),
    /// The sites its seats wait to open: a number for each, who, the site and the whole address.
    asks: Vec<(u64, Cast, String, String)>,
    /// The summary of what its seats are no longer shown.
    summary: Summed,
    /// Its own wordings of what its seats are told, by block: null for the app's.
    wordings: crate::prompt::OwnWordings,
    /// Its characters show what they do, between asterisks and not spoken.
    actions: bool,
    /// How its turns run, where it does not follow the settings.
    flow: Option<turns::Flow>,
    /// Whether its seats are encouraged to whisper, where it does not follow the settings.
    whispers: Option<bool>,
    /// Whether its seats are told that the user can read their notes, where it does not follow the settings.
    open_notes: Option<bool>,
    /// Whether tags leave the floor to whoever waits, where it does not follow the settings.
    fair: Option<bool>,
    /// Whether a tag picked gets a space after it, where it does not follow the settings.
    tag_space: Option<bool>,
    /// Whether work handed off in it runs without Run, where it does not follow the settings.
    auto_run: Option<bool>,
    /// Whether it gets one here.
    spaced: bool,
    /// Every connector, and how it stands in the conversation on screen.
    connectors: Vec<Plug>,
    /// The code projects its seats may read.
    projects: Vec<Shelf>,
    /// Where the file tree and the terminals of those sit in the window.
    layout: config::Workspace,
    /// How the file tree, the editor and the terminals look and behave.
    files: config::Files,
    editor: config::Editor,
    terminal: config::Terminal,
    /// The ids of the plugins that are on.
    plugins: Vec<String>,
    /// How Git draws diffs and how often it fetches.
    git: config::Git,
    /// When Diagnostics checks.
    diagnostics: config::Diagnostics,
    /// The tokens it used, when the setting is on.
    usage: Option<Spent>,
}

/// The tokens a conversation used: each seat's, and those of the work handed to each project,
/// by who did it and where.
#[derive(Serialize, Clone, PartialEq)]
pub struct Spent {
    seats: Vec<(Cast, turns::Usage)>,
    handed: Vec<(String, turns::Usage)>,
    /// How full each seat's context was at its last reply, by its name.
    held: Vec<(&'static str, turns::Held)>,
}

/// A project as the page shows it: its name and folder, who does the work handed to it, with
/// which model and how much thinking, and the session that work goes on in, if there is one.
#[derive(Serialize, Clone, PartialEq)]
pub struct Shelf {
    name: String,
    path: String,
    coder: crate::project::Coder,
    model: String,
    thinking: String,
    session: Option<String>,
    fork: bool,
    /// Whether work handed off here runs without Run: what the project says, if it does, and what holds.
    auto: Option<bool>,
    alone: bool,
    /// The commands seats run here without Run, and whether that is all of them.
    commands: Vec<String>,
    commands_auto: bool,
}

/// A connector in the conversation on screen: whether it is on, and each seat with a table for
/// it by name, with whether that seat uses it.
#[derive(Serialize, Clone, PartialEq)]
pub struct Plug {
    name: String,
    on: bool,
    seats: Vec<(&'static str, bool)>,
}

#[derive(Serialize, Clone, PartialEq)]
pub struct Listed {
    id: u64,
    title: String,
    /// How long ago it started.
    age: String,
    archived: bool,
    /// Kept from the seats of other conversations.
    withheld: bool,
    /// Its messages come without a sound.
    muted: bool,
    /// Listed above the others.
    pinned: bool,
    /// The folder of the list it is in.
    folder: Option<String>,
    tags: Vec<String>,
    /// The models that spoke in it, and their colours.
    cast: Vec<Cast>,
    /// The title was typed in.
    named: bool,
    /// How long ago its last message was said, short.
    ago: String,
    /// Who said its last message, and the start of it.
    last: Option<(Cast, String)>,
    /// When it last changed, Unix milliseconds: the page marks it unread by this.
    changed: u64,
    /// Its last message is a seat's, to you or everyone.
    from_seat: bool,
    /// Its projects' names.
    projects: Vec<String>,
    /// Character mode: its seats play a scenario's characters.
    character: bool,
    /// The agents its seats are of, once each, for the list's filter.
    agents: Vec<&'static str>,
    /// Something goes on in it: a reply, seats answering each other, a task.
    working: bool,
    /// It is in the call.
    calling: bool,
    /// Another window shows it.
    elsewhere: bool,
}

/// A model by name, its colour, and its icon: none for one nobody knows.
pub type Cast = (&'static str, [u8; 3], Option<String>);

/// `Engine::reached`.
type Remembers = (Vec<String>, Vec<Reached>);

#[derive(Serialize, Clone, PartialEq)]
pub struct Shown {
    /// `me`, `model`, `aside`, `note`, `joined` or `left` for somebody coming or going,
    /// `brief` for new instructions for the conversation, or `tool` for a tool a model used.
    kind: &'static str,
    /// A private message between you and one model.
    locked: bool,
    name: String,
    /// What stands beside a seat's name, its role or agent and model, and all of it for the tooltip.
    title: Option<(String, String)>,
    /// What stands after the name of a note or a private message (`notes for`, `→`), and who it
    /// is for with their colour: none for a note to oneself.
    link: &'static str,
    other: Option<(String, [u8; 3])>,
    /// The icon that goes before the name.
    icon: Option<String>,
    colour: Option<[u8; 3]>,
    text: String,
    /// What a line of yours is when it was not said in the scene: `did`, `happened`, `ooc` or `vote`.
    deed: turns::Deed,
    /// The tag the reply ended on, and its colour.
    to: Option<(String, Option<[u8; 3]>)>,
    /// When it was said, Unix milliseconds: none in files from before lines kept one.
    at: Option<u64>,
    /// The seat a reply to it goes to, by name and tag: one still in the conversation.
    who: Option<(&'static str, String)>,
    /// The seat the line is from, in the conversation or gone: its name opens its settings.
    seat: Option<&'static str>,
    /// For `task`, work handed to a project's code agent: how far it got (`asked`, `running`,
    /// `done`, `failed`, `dropped`). `worked` is what the code agent reported.
    job: Option<turns::Job>,
    /// For a `task` that is `asked`: it runs by itself once the one before it is done.
    queued: bool,
    /// For `remember`, a memory a seat proposes: whether it is for everyone, and what became of it.
    proposed: Option<(bool, turns::Fate)>,
    /// For `board`, what a seat did to the board: what became of it.
    boarded: Option<crate::board::Fate>,
    /// For `remind` and `due`: when it is or was due, whether it is private, and how far one got.
    reminder: Option<(u64, bool, Option<turns::Ring>)>,
    /// The project a task or report is about.
    project: Option<String>,
    /// The files attached to it, by name.
    files: Vec<String>,
    /// A failed turn that may be tried again.
    retry: bool,
    /// A message of yours that was only just sent: it can be taken back.
    fresh: bool,
    /// You changed its text.
    edited: bool,
    /// You may put an emoji on it.
    reactable: bool,
    /// The emoji on it, each with who put it there, and whether you did.
    reactions: Vec<(String, Vec<String>, bool)>,
    /// The reasoning shown before it, when the setting is on.
    thought: Option<String>,
    /// The tokens it took, when the setting is on.
    usage: Option<turns::Usage>,
}

/// What stands beside the name of a seat with this `role` (empty: none) and written `by` this agent
/// and model, and all of it for the tooltip. None when the name says it already.
fn titled(name: &str, role: &str, by: &str, models: bool) -> Option<(String, String)> {
    let join = |a: &str, b: &str| [a, b].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
    // A seat called Claude need not say so twice.
    let rest = if by == name { "" } else { by.strip_prefix(&format!("{name} · ")).unwrap_or(by) };
    let title = if role.is_empty() || models { join(role, rest) } else { role.to_string() };
    (!title.is_empty()).then(|| (title, join(role, by)))
}

/// The emoji on a line, each once, in the order they came.
fn reactions_of(line: &turns::Line) -> Vec<(String, Vec<String>, bool)> {
    let mut all: Vec<(String, Vec<String>, bool)> = Vec::new();
    for turns::Reaction { by, emoji } in &line.reactions {
        let name = if *by == HUMAN { "You" } else { by.name() }.to_string();
        match all.iter_mut().find(|(other, ..)| other == emoji) {
            Some((_, names, mine)) => {
                names.push(name);
                *mine |= *by == HUMAN;
            }
            None => all.push((emoji.clone(), vec![name], *by == HUMAN)),
        }
    }
    all
}

/// The saved conversations for the list. `elsewhere` are those other windows show.
pub fn listed(engine: &Engine, elsewhere: &[Key]) -> Vec<Listed> {
    let config = &engine.config;
    let now = history::now();
    let drawn = |seat: &Seat| (seat.who().name(), seat.colour, Some(seat.icon().to_owned()));
    // Each conversation in the list is drawn with its own seats.
    let listed = |s: &history::Summary| {
        let one = |who: &Who| s.cast.iter().find(|seat| seat.who() == *who).or(config.seat(*who));
        let one = |who: &Who| one(who).map_or((who.name(), [200, 200, 200], None), drawn);
        let sender = |speaker| match speaker {
            Speaker::Model(who) | Speaker::Aside { from: who, .. } if who != HUMAN => one(&who),
            _ => ("You", config.colour, None),
        };
        Listed {
            id: s.id,
            title: s.title.clone(),
            age: history::age(s.id, now),
            archived: s.archived,
            withheld: s.withheld,
            muted: s.muted,
            pinned: s.pinned,
            folder: s.folder.clone(),
            tags: s.tags.clone(),
            cast: s.who.iter().map(one).collect(),
            named: s.named,
            ago: history::short_age(s.changed, now),
            last: s.last.as_ref().map(|(speaker, text)| (sender(*speaker), text.clone())),
            changed: s.changed,
            from_seat: match s.last {
                Some((Speaker::Model(_), _)) => true,
                Some((Speaker::Aside { to, .. }, _)) => to == HUMAN,
                _ => false,
            },
            projects: s.projects.clone(),
            character: s.character,
            agents: {
                let mut agents: Vec<&'static str> = Vec::new();
                for who in &s.who {
                    let name = s
                        .cast
                        .iter()
                        .find(|seat| seat.who() == *who)
                        .or(config.seat(*who))
                        .map(|seat| seat.agent.name());
                    if let Some(name) = name.filter(|name| !agents.contains(name)) {
                        agents.push(name);
                    }
                }
                agents
            },
            working: engine.going(s.id).0,
            calling: engine.going(s.id).1,
            elsewhere: elsewhere.iter().any(|key| engine.conversation(*key).is_some_and(|c| c.current == Some(s.id))),
        }
    };
    engine.history.iter().map(listed).collect()
}

/// The view of the conversation the engine is working on, for its window. `elsewhere` are the
/// conversations other windows show.
pub fn view(engine: &Engine, elsewhere: &[Key]) -> View {
    let config = &engine.config;
    let agent = |who| engine.seat_of(who).map(|seat| seat.icon().to_owned());
    let colour_of = |who| engine.colour_of(who);
    // Each seat's role and what plays it now. A role is only looked for where characters are played.
    let role = |seat: &Seat| if engine.here.character { scenario::role(&seat.instructions) } else { "" }.to_string();
    let played = |seat: &Seat| (seat.who(), role(seat), engine.played_by(seat));
    let played: Vec<(Who, String, String)> =
        if config.show_roles { engine.here.cast.iter().map(played).collect() } else { Vec::new() };
    let title = |who: Who, by: &str| {
        let (_, role, now) = played.iter().find(|(seat, ..)| *seat == who)?;
        titled(who.name(), role, if by.is_empty() { now } else { by }, config.show_role_models)
    };
    let coder = |project: Option<&String>| {
        let project = engine.here.projects.iter().find(|p| Some(&p.name) == project);
        project.map_or("The code agent", |p| p.coder.name())
    };
    let lines = engine.here.turns.lines.iter().enumerate().map(|(index, line)| {
        let (kind, name, colour) = match line.speaker {
            Speaker::Human => ("me", engine.here.turns.me().to_string(), Some(config.colour)),
            Speaker::Model(who) => ("model", who.name().to_string(), Some(colour_of(who))),
            Speaker::Note => ("note", String::new(), None),
            Speaker::Failed(who) => ("note", String::new(), Some(colour_of(who))),
            Speaker::Joined(who) => ("joined", who.name().to_string(), Some(colour_of(who))),
            Speaker::Left(who) => ("left", who.name().to_string(), Some(colour_of(who))),
            Speaker::Brief => ("brief", String::new(), None),
            Speaker::Tool { by, .. } => ("tool", by.name().to_string(), Some(colour_of(by))),
            Speaker::Remind { by, .. } if by == HUMAN => ("remind", "You".to_string(), Some(config.colour)),
            Speaker::Remind { by, .. } => ("remind", by.name().to_string(), Some(colour_of(by))),
            Speaker::Due { .. } => ("due", String::new(), None),
            Speaker::Command { by, .. } => ("command", by.name().to_string(), Some(colour_of(by))),
            Speaker::Output(by) => ("output", by.name().to_string(), Some(colour_of(by))),
            Speaker::Vote(by) => ("vote", by.name().to_string(), Some(colour_of(by))),
            Speaker::Tally => ("tally", String::new(), None),
            Speaker::Roll { by, .. } => ("roll", by.name().to_string(), Some(colour_of(by))),
            Speaker::Task { by, .. } if by == HUMAN => ("task", "You".to_string(), Some(config.colour)),
            Speaker::Task { by, .. } => ("task", by.name().to_string(), Some(colour_of(by))),
            Speaker::Remember { by, .. } => ("remember", by.name().to_string(), Some(colour_of(by))),
            Speaker::Board { by, .. } => ("board", by.name().to_string(), Some(colour_of(by))),
            Speaker::Worked(_) => ("worked", coder(line.project.as_ref()).to_string(), None),
            Speaker::Aside { from, .. } if from == HUMAN => ("me", "You".to_string(), Some(config.colour)),
            Speaker::Aside { from, to } if to == HUMAN => ("model", from.name().to_string(), Some(colour_of(from))),
            Speaker::Aside { from, .. } => ("aside", from.name().to_string(), Some(colour_of(from))),
        };
        let (link, other) = match line.speaker {
            Speaker::Aside { to, .. } if to == HUMAN => ("→", Some(("You".to_string(), config.colour))),
            Speaker::Aside { from, to } if from == HUMAN => ("→", Some((to.name().to_string(), colour_of(to)))),
            Speaker::Aside { from, to } if from == to => ("notes", None),
            Speaker::Aside { to, .. } => ("notes for", Some((to.name().to_string(), colour_of(to)))),
            _ => ("", None),
        };
        let to = line.to.map(|to| (to.tag(), engine.seat_of(to).map(|seat| seat.colour)));
        let icon = match line.speaker {
            Speaker::Model(who) | Speaker::Aside { from: who, .. } | Speaker::Tool { by: who, .. } => agent(who),
            Speaker::Task { by, .. } if by != HUMAN => agent(by),
            Speaker::Remember { by, .. } | Speaker::Board { by, .. } | Speaker::Roll { by, .. } => agent(by),
            Speaker::Vote(by) => agent(by),
            Speaker::Remind { .. } | Speaker::Due { .. } | Speaker::Command { .. } | Speaker::Output(_) => None,
            Speaker::Task { .. } | Speaker::Worked(_) => None,
            Speaker::Human
            | Speaker::Note
            | Speaker::Tally
            | Speaker::Failed(_)
            | Speaker::Joined(_)
            | Speaker::Left(_)
            | Speaker::Brief => None,
        };
        let locked = matches!(line.speaker, Speaker::Aside { from, to } if from == HUMAN || to == HUMAN);
        let text = match line.speaker {
            Speaker::Failed(who) => format!("{} failed: {}", who.name(), line.text),
            _ => line.text.clone(),
        };
        let who = match line.speaker {
            Speaker::Model(who) | Speaker::Aside { from: who, .. } if who != HUMAN => Some(who),
            _ => None,
        };
        let title = who.and_then(|who| title(who, &line.by));
        let seat = match line.speaker {
            Speaker::Tool { by: who, .. } | Speaker::Joined(who) | Speaker::Left(who) | Speaker::Failed(who) => {
                Some(who.name())
            }
            Speaker::Task { by: who, .. } if who != HUMAN => Some(who.name()),
            Speaker::Remember { by, .. } | Speaker::Board { by, .. } | Speaker::Roll { by, .. } => Some(by.name()),
            Speaker::Vote(by) => Some(by.name()),
            Speaker::Remind { by, .. } if by != HUMAN => Some(by.name()),
            Speaker::Command { by, .. } | Speaker::Output(by) => Some(by.name()),
            _ => who.map(|who| who.name()),
        };
        let who = who.filter(|who| engine.here.turns.seats().contains(who)).map(|who| (who.name(), who.tag()));
        let job = match line.speaker {
            Speaker::Task { job, .. } | Speaker::Command { job, .. } => Some(job),
            _ => None,
        };
        let proposed = match line.speaker {
            Speaker::Remember { shared, fate, .. } => Some((shared, fate)),
            _ => None,
        };
        let boarded = match line.speaker {
            Speaker::Board { fate, .. } => Some(fate),
            _ => None,
        };
        let reminder = match line.speaker {
            Speaker::Remind { due, private, fate, .. } => Some((due, private, Some(fate))),
            Speaker::Due { due, private, .. } => Some((due, private, None)),
            _ => None,
        };
        let (project, files) = (line.project.clone(), line.files.clone());
        let retry = engine.here.turns.retryable(index);
        let thought = (config.show_thinking && !line.thought.is_empty()).then(|| line.thought.clone());
        Shown {
            kind,
            locked,
            name,
            title,
            link,
            other,
            icon,
            colour,
            text,
            deed: line.deed,
            to,
            at: line.at,
            who,
            seat,
            job,
            queued: engine.here.turns.queued.contains(&index),
            project,
            files,
            retry,
            fresh: engine.here.turns.fresh(index),
            edited: line.edited,
            reactable: line.reactable(),
            reactions: reactions_of(line),
            proposed,
            boarded,
            reminder,
            thought,
            usage: line.usage.filter(|_| config.show_usage),
        }
    });
    let drawn = |seat: &Seat| (seat.who().name(), seat.colour, Some(seat.icon().to_owned()));
    let cast = |who: &[Who]| who.iter().map(|w| (w.name(), colour_of(*w), agent(*w))).collect::<Vec<_>>();
    let seated = engine.here.turns.seats();
    let absent: Vec<Who> = engine.here.cast.iter().map(Seat::who).filter(|who| !seated.contains(who)).collect();
    let mut tags: Vec<_> = engine.here.cast.iter().map(|seat| (seat.who().tag(), Some(seat.colour))).collect();
    tags.push((turns::tag(engine.here.turns.me()), Some(config.colour)));
    // A group has no colour, as everyone has none.
    let groups = engine.here.turns.groups();
    tags.extend(groups.iter().map(|(name, _)| (name.tag(), None)));
    let named = |them: &[Who]| them.iter().map(|who| who.name().to_string()).collect();
    let groups = groups.iter().map(|(name, them)| (name.name().to_string(), named(them))).collect();
    View {
        status: engine.status(),
        about: engine.status_about().map(|who| (who.name(), colour_of(who))),
        live: engine.calling(),
        call_place: engine.call_place(),
        mic_on: engine.mic_on,
        sound_on: engine.sound(),
        volumes: engine.volumes(),
        mic_broken: engine.mic == Mic::Broken,
        mic_loading: engine.mic == Mic::Loading,
        busy: engine.here.turns.phase() != Phase::Idle,
        holder: match engine.here.turns.phase() {
            Phase::Thinking(who) | Phase::Speaking(who) => Some(who.name()),
            Phase::Idle => None,
        },
        floor: match engine.here.turns.phase() {
            Phase::Thinking(who) | Phase::Speaking(who) => Some((agent(who), colour_of(who))),
            Phase::Idle => None,
        },
        whole: config.colour_messages,
        reply_quote: config.reply_quote,
        fold_notes: config.fold_notes,
        unfold_thinking: config.unfold_thinking,
        previewing: engine.previewing.as_ref().map(|(_, key)| key.clone()),
        tags,
        groups,
        me: (engine.here.turns.me().to_owned(), config.colour),
        picture: config.picture.clone(),
        lines: lines.collect(),
        edition: engine.here.turns.edition,
        queued: engine.here.turns.held(),
        attached: engine
            .here
            .attached
            .iter()
            .map(|file| (file.name.clone(), file.kind.label(), attach::size(file.bytes.len() as u64)))
            .collect(),
        history: listed(engine, elsewhere),
        cast: cast(seated),
        absent: cast(&absent),
        titles: seated.iter().filter_map(|who| Some((who.name(), title(*who, "")?.1))).collect(),
        templates: config.seats.iter().filter(|seat| engine.offered(seat)).map(drawn).collect(),
        full: seated.len() >= config.max_seats,
        dots: config.list_dots,
        list_tags: config.list_tags,
        last: config.list_last,
        current: engine.here.current,
        key: engine.here.key,
        brief: engine.here.turns.brief().to_string(),
        character: engine.here.character,
        past: engine.here.past,
        memories: engine.here.own.memories != Some(false),
        web: engine.here.own.web != Some(false),
        board: (engine.here.own.board != Some(false), engine.here.turns.board.text.clone()),
        asks: engine
            .here
            .asks
            .iter()
            .map(|ask| {
                let who = Who::new(&ask.seat);
                (ask.id, (who.name(), colour_of(who), agent(who)), ask.site.clone(), ask.url.clone())
            })
            .collect(),
        remembers: engine.remembers().then(|| engine.reached()),
        summary: Summed::of(engine),
        wordings: engine.here.wordings.clone(),
        actions: engine.here.turns.actions,
        flow: engine.here.own.flow,
        whispers: engine.here.own.whispers,
        open_notes: engine.here.own.open_notes,
        fair: engine.here.own.fair,
        tag_space: engine.here.own.tag_space,
        auto_run: engine.here.own.auto_run,
        spaced: engine.here.own.tag_space.unwrap_or(config.tag_space),
        connectors: engine
            .connected()
            .into_iter()
            .map(|c| Plug {
                name: c.name,
                on: c.on,
                seats: c.seats.into_iter().map(|(who, uses)| (who.name(), uses)).collect(),
            })
            .collect(),
        projects: engine
            .here
            .projects
            .iter()
            .map(|p| Shelf {
                name: p.name.clone(),
                path: p.path.display().to_string(),
                coder: p.coder,
                model: p.model.clone(),
                thinking: p.thinking.clone(),
                session: p.session.clone(),
                fork: p.fork,
                auto: p.auto,
                alone: engine.runs_alone(p),
                commands: p.commands.clone(),
                commands_auto: p.commands_auto,
            })
            .collect(),
        layout: config.workspace,
        files: config.files,
        editor: config.editor,
        terminal: config.terminal.clone(),
        plugins: plugin::on(config),
        git: config.git,
        diagnostics: config.diagnostics,
        usage: config.show_usage.then(|| {
            let spent = engine.here.turns.spent();
            let seat = |who: Who| (who.name(), colour_of(who), agent(who));
            let named = |project: String| format!("{} in {project}", coder(Some(&project)));
            Spent {
                seats: spent.seats.into_iter().map(|(who, usage)| (seat(who), usage)).collect(),
                handed: spent.handed.into_iter().map(|(project, usage)| (named(project), usage)).collect(),
                held: engine.held().into_iter().map(|(who, held)| (who.name(), held)).collect(),
            }
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::titled;

    #[test]
    fn a_title_says_the_role_or_else_the_agent_and_model() {
        let of = |name, role, by, models| titled(name, role, by, models).unwrap_or_default();
        let pair = |title: &str, about: &str| (title.to_string(), about.to_string());
        let both = "Guard · Claude · opus";
        assert_eq!(of("Iris", "", "Claude · opus", false), pair("Claude · opus", "Claude · opus"));
        assert_eq!(of("Harlan", "Guard", "Claude · opus", false), pair("Guard", both));
        assert_eq!(of("Harlan", "Guard", "Claude · opus", true), pair(both, both));
        assert_eq!(of("Claude", "", "Claude · opus", false), pair("opus", "Claude · opus"));
        assert_eq!(of("Iris", "", "Claude", false), pair("Claude", "Claude"));
        assert_eq!(titled("Claude", "", "Claude", true), None);
    }
}
