//! Memories: short facts the user approved, given to seats in later conversations. Shared ones are
//! every seat's, a private one is one agent's alone (`Seat::id`). They are kept in `memories.json`
//! beside the settings, and only the user changes it. A seat gets at them through `Known` alone.

use crate::config::{Config, replace_file};
use crate::history;
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub const FILE: &str = "memories.json";
/// The longest one may be, and the pinned ones a seat is told of together, in characters.
pub const MAX_CHARS: usize = 300;
pub const MAX_PINNED_CHARS: usize = 4_000;
/// The most that are kept.
const MOST: usize = 2_000;

/// What one that is here already is refused with.
const THERE: &str = "that is remembered already";

/// One change at a time: each reads the file, changes it and writes it back.
static CHANGING: Mutex<()> = Mutex::new(());

/// The agent a private memory belongs to.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Owner {
    pub id: String,
    /// What it was called, for when it is gone from the settings.
    pub name: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Memory {
    pub id: u64,
    pub text: String,
    /// None for a shared one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner: Option<Owner>,
    /// It is in the prompt of each seat it belongs to, not only found by a search.
    #[serde(default)]
    pub pinned: bool,
    /// When it was added, Unix milliseconds, by whom, and in which conversation.
    pub at: u64,
    pub by: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conversation: Option<u64>,
}

/// One to be added.
#[derive(Clone, Debug, Default)]
pub struct New {
    pub text: String,
    pub owner: Option<Owner>,
    pub pinned: bool,
    pub by: String,
    pub conversation: Option<u64>,
}

/// What makes two memories the same one: their words, whatever the case, spacing and punctuation.
pub fn key(text: &str) -> String {
    let words = text.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty());
    words.map(str::to_lowercase).collect::<Vec<_>>().join(" ")
}

/// On one line, as it is kept.
pub fn plain(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Whether a memory is given to this agent: a shared one, or its own. The one place that decides.
fn given(memory: &Memory, agent: Option<&str>) -> bool {
    memory.owner.as_ref().is_none_or(|owner| Some(owner.id.as_str()) == agent)
}

/// All of them, for the user alone.
pub fn all(base: &Path) -> Result<Vec<Memory>> {
    read(&base.join(FILE))
}

fn read(file: &Path) -> Result<Vec<Memory>> {
    if !file.is_file() {
        return Ok(Vec::new());
    }
    let text = std::fs::read_to_string(file).with_context(|| format!("reading {FILE}"))?;
    // Without the parser's words: they may quote a memory.
    serde_json::from_str(&text).map_err(|e| anyhow::anyhow!("{FILE} cannot be read: line {}", e.line()))
}

/// Change them. Nothing is written if the change is refused, or if the file cannot be read.
fn change<T>(base: &Path, change: impl FnOnce(&mut Vec<Memory>) -> Result<T>) -> Result<T> {
    let _one = CHANGING.lock().unwrap_or_else(|broken| broken.into_inner());
    let mut memories = all(base)?;
    let done = change(&mut memories)?;
    replace_file(&base.join(FILE), &serde_json::to_string_pretty(&memories)?)?;
    Ok(done)
}

/// Whether there is room for the pinned ones each agent is told of.
fn fits(memories: &[Memory]) -> bool {
    let chars = |agent: Option<&str>| {
        let pinned = memories.iter().filter(|memory| memory.pinned && given(memory, agent));
        pinned.map(|memory| memory.text.chars().count()).sum::<usize>()
    };
    let owners = memories.iter().filter_map(|memory| memory.owner.as_ref());
    owners.map(|owner| Some(owner.id.as_str())).chain([None]).all(|agent| chars(agent) <= MAX_PINNED_CHARS)
}

/// Refuse what `memories` came to with the one at `at` added or changed.
fn check(memories: &[Memory], at: usize) -> Result<()> {
    let one = &memories[at];
    let same = key(&one.text);
    ensure!(!same.is_empty(), "there is nothing to remember in that");
    ensure!(one.text.chars().count() <= MAX_CHARS, "a memory may be {MAX_CHARS} characters long at most");
    let owner = one.owner.as_ref().map(|owner| owner.id.as_str());
    let there = memories.iter().enumerate().any(|(i, old)| i != at && given(old, owner) && key(&old.text) == same);
    ensure!(!there, THERE);
    ensure!(!one.pinned || fits(memories), "the pinned memories are full: unpin one, or do not pin this one");
    Ok(())
}

fn put(memories: &mut Vec<Memory>, new: New) -> Result<u64> {
    ensure!(memories.len() < MOST, "there are {MOST} memories already: delete some first");
    let at = history::now();
    // Two may come in the same millisecond.
    let id = memories.iter().map(|memory| memory.id + 1).max().unwrap_or(0).max(at);
    let New { text, owner, pinned, by, conversation } = new;
    memories.push(Memory { id, text: plain(&text), owner, pinned, at, by, conversation });
    check(memories, memories.len() - 1)?;
    Ok(id)
}

/// Remember something. Returns its id.
pub fn add(base: &Path, new: New) -> Result<u64> {
    change(base, |memories| put(memories, new))
}

/// What of one is changed: the text, whose it is (`Some(None)` for everyone's), whether it is pinned.
#[derive(Clone, Debug, Default)]
pub struct Change {
    pub text: Option<String>,
    pub owner: Option<Option<Owner>>,
    pub pinned: Option<bool>,
}

/// Change one, all at once or not at all.
pub fn alter(base: &Path, id: u64, new: Change) -> Result<()> {
    change(base, |memories| {
        let at = memories.iter().position(|memory| memory.id == id).context("that memory is gone")?;
        let one = &mut memories[at];
        if let Some(text) = new.text {
            one.text = plain(&text);
        }
        if let Some(owner) = new.owner {
            one.owner = owner;
        }
        one.pinned = new.pinned.unwrap_or(one.pinned);
        check(memories, at)
    })
}

pub fn delete(base: &Path, id: u64) -> Result<()> {
    change(base, |memories| {
        let was = memories.len();
        memories.retain(|memory| memory.id != id);
        if memories.len() == was { bail!("that memory is gone") } else { Ok(()) }
    })
}

/// How many a backup's file holds.
pub fn held(text: &str) -> usize {
    serde_json::from_str::<Vec<Memory>>(text).map_or(0, |memories| memories.len())
}

/// Take in those of a backup's file that are not here. An owner is the agent here with its id, else
/// the one of its name, which is given the id if it has none; else it stays an agent that is not
/// here. Returns how many were added and how many were here.
pub fn adopt(config: &mut Config, text: &str) -> Result<(usize, usize)> {
    let read: Vec<Memory> = serde_json::from_str(text).map_err(|_| anyhow::anyhow!("the memories cannot be read"))?;
    let mut seats = config.seats.clone();
    let done = change(&config.base, |memories| {
        let (mut added, mut there) = (0, 0);
        for mut one in read {
            if let Some(owner) = &mut one.owner
                && !seats.iter().any(|seat| seat.id == owner.id)
                && let Some(seat) =
                    seats.iter_mut().find(|seat| crate::turns::tag(&seat.name) == crate::turns::tag(&owner.name))
            {
                if seat.id.is_empty() {
                    seat.id = owner.id.clone();
                }
                owner.id = seat.id.clone();
            }
            let new = New {
                text: one.text,
                owner: one.owner,
                pinned: one.pinned,
                by: one.by,
                conversation: one.conversation,
            };
            // One there is no room for among the pinned comes unpinned.
            let mut refused = None;
            for pinned in [new.pinned, false] {
                let was = memories.len();
                match put(memories, New { pinned, ..new.clone() }) {
                    Ok(_) => {
                        memories[was].at = one.at;
                        refused = None;
                        break;
                    }
                    Err(why) => {
                        memories.truncate(was);
                        refused = Some(why.to_string());
                    }
                }
            }
            // One that cannot be kept at all, too long or past the most, is neither.
            match refused {
                None => added += 1,
                Some(why) if why == THERE => there += 1,
                Some(_) => {}
            }
        }
        Ok((added, there))
    })?;
    config.seats = seats;
    Ok(done)
}

/// The memories as one seat gets at them: the shared ones and its agent's own. The agent comes from
/// the app, never from what a model says.
#[derive(Clone, Debug, PartialEq)]
pub struct Known {
    pub file: PathBuf,
    /// Its agent's id. None for a seat without one, which gets the shared ones alone.
    pub agent: Option<String>,
}

impl Known {
    pub fn of(base: &Path, agent: &str) -> Known {
        Known { file: base.join(FILE), agent: (!agent.is_empty()).then(|| agent.to_string()) }
    }

    /// Those it may know, oldest first. Every look at them goes through here.
    fn memories(&self) -> Result<Vec<Memory>> {
        let mut memories = read(&self.file)?;
        memories.retain(|memory| given(memory, self.agent.as_deref()));
        Ok(memories)
    }

    /// The pinned ones, as many as its prompt has room for. None of a file that cannot be read: its
    /// page says so.
    pub fn pinned(&self) -> Vec<String> {
        let mut left = MAX_PINNED_CHARS;
        let pinned = self.memories().unwrap_or_default().into_iter().filter(|memory| memory.pinned);
        let fits = |memory: Memory| {
            left = left.checked_sub(memory.text.chars().count())?;
            Some(memory.text)
        };
        pinned.filter_map(fits).collect()
    }

    /// Each it knows as `key` has it, and whether it is a shared one: not to be proposed again.
    pub fn keys(&self) -> Vec<(bool, String)> {
        let memories = self.memories().unwrap_or_default();
        memories.iter().map(|memory| (memory.owner.is_none(), key(&memory.text))).collect()
    }

    /// Those with every word typed, newest first, or the newest ones for no words.
    pub fn search(&self, typed: &str) -> Result<String> {
        let words: Vec<String> = typed.split_whitespace().map(str::to_lowercase).collect();
        let memories = self.memories()?;
        let has = |text: &str| words.iter().all(|word| text.to_lowercase().contains(word));
        let found = memories.iter().rev().filter(|memory| has(&memory.text));
        let found: Vec<String> = found.map(|m| format!("- {} ({})", m.text, history::day(m.at))).collect();
        Ok(if found.is_empty() { "Nothing found.".into() } else { found.join("\n") })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Seat;

    fn folder(name: &str) -> PathBuf {
        let base = std::env::temp_dir().join(format!("roundtable-memories-{name}-{}", history::now()));
        std::fs::create_dir_all(&base).unwrap();
        base
    }

    fn owner(id: &str) -> Option<Owner> {
        Some(Owner { id: id.into(), name: id.to_uppercase() })
    }

    fn new(text: &str, whose: &str, pinned: bool) -> New {
        let owner = if whose.is_empty() { None } else { owner(whose) };
        New { text: text.into(), owner, pinned, by: "Kim".into(), conversation: Some(7) }
    }

    fn give(base: &Path, id: u64, owner: Option<Owner>) -> Result<()> {
        alter(base, id, Change { owner: Some(owner), ..Change::default() })
    }

    fn edit(base: &Path, id: u64, text: &str) -> Result<()> {
        alter(base, id, Change { text: Some(text.into()), ..Change::default() })
    }

    fn pin(base: &Path, id: u64, pinned: bool) -> Result<()> {
        alter(base, id, Change { pinned: Some(pinned), ..Change::default() })
    }

    #[test]
    fn a_private_memory_is_its_agents_alone() {
        let base = folder("private");
        add(&base, new("Kim likes  Rust.", "", true)).unwrap();
        add(&base, new("Kim fears boats.", "ada", true)).unwrap();
        add(&base, new("Kim owns a boat.", "bo", false)).unwrap();
        let (ada, bo, none) = (Known::of(&base, "ada"), Known::of(&base, "bo"), Known::of(&base, ""));
        assert_eq!(ada.pinned(), ["Kim likes Rust.", "Kim fears boats."]);
        assert_eq!(bo.pinned(), ["Kim likes Rust."]);
        assert_eq!(none.pinned(), ["Kim likes Rust."]);
        assert!(ada.search("BOAT kim").unwrap().starts_with("- Kim fears boats. ("));
        assert!(!ada.search("").unwrap().contains("owns"));
        assert!(bo.search("boat").unwrap().starts_with("- Kim owns a boat."));
        assert_eq!(none.search("boat").unwrap(), "Nothing found.");
        assert_eq!(bo.keys(), [(true, "kim likes rust".into()), (false, "kim owns a boat".into())]);
        // Moved, it is the other's.
        let id = all(&base).unwrap()[1].id;
        give(&base, id, owner("bo")).unwrap();
        assert_eq!((ada.pinned().len(), bo.pinned().len()), (1, 2));
        give(&base, id, None).unwrap();
        assert_eq!(none.pinned().len(), 2);
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn one_is_kept_once_and_short() {
        let base = folder("limits");
        let id = add(&base, new("Kim prefers Rust", "", false)).unwrap();
        let refused = |new: New| add(&base, new).unwrap_err().to_string();
        assert_eq!(refused(new(" kim  PREFERS rust! ", "", false)), "that is remembered already");
        assert_eq!(refused(new("Kim prefers Rust.", "ada", false)), "that is remembered already");
        assert!(refused(new("...", "", false)).contains("nothing"));
        assert!(refused(new(&"x".repeat(301), "", false)).contains("300"));
        // What one agent knows is no reason to refuse it to another, or to everyone.
        add(&base, new("Kim sings", "ada", false)).unwrap();
        add(&base, new("Kim sings", "bo", false)).unwrap();
        assert!(edit(&base, id, "").is_err() && edit(&base, 1, "x").is_err() && delete(&base, 1).is_err());
        edit(&base, id, "Kim prefers\nRust 2024").unwrap();
        assert_eq!(all(&base).unwrap()[0].text, "Kim prefers Rust 2024");
        delete(&base, id).unwrap();
        assert_eq!(all(&base).unwrap().len(), 2);
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn the_pinned_ones_have_a_limit() {
        let base = folder("pinned");
        let long = |n: usize| format!("{n} {}", "x".repeat(298 - n.to_string().len()));
        for n in 0..13 {
            add(&base, new(&long(n), "", true)).unwrap();
        }
        assert!(add(&base, new(&long(13), "", true)).unwrap_err().to_string().contains("full"));
        assert!(add(&base, new(&long(14), "ada", true)).is_err(), "with the shared ones it is too much");
        let id = add(&base, new(&long(15), "", false)).unwrap();
        assert!(pin(&base, id, true).is_err());
        pin(&base, all(&base).unwrap()[0].id, false).unwrap();
        pin(&base, id, true).unwrap();
        assert_eq!(Known::of(&base, "").pinned().len(), 13);
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn a_file_that_cannot_be_read_is_left_alone() {
        let base = folder("broken");
        std::fs::write(base.join(FILE), "[{\"text\": \"secret\"").unwrap();
        let why = add(&base, new("Kim sings", "", false)).unwrap_err().to_string();
        assert!(why.contains(FILE) && !why.contains("secret"), "{why}");
        assert!(Known::of(&base, "").pinned().is_empty() && Known::of(&base, "").search("").is_err());
        assert_eq!(std::fs::read_to_string(base.join(FILE)).unwrap(), "[{\"text\": \"secret\"");
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn imported_ones_find_their_agents() {
        let (from, to) = (folder("from"), folder("to"));
        add(&from, new("Shared", "", true)).unwrap();
        for whose in ["ada", "bo", "cy", "di"] {
            add(&from, new(&format!("Private of {whose}"), whose, false)).unwrap();
        }
        add(&to, new("shared!", "", false)).unwrap();
        let seat = |name: &str, id: &str| Seat { name: name.into(), id: id.into(), ..Seat::default() };
        let seats = vec![seat("Renamed", "ada"), seat("Bo", "other"), seat("Cy", "")];
        let mut config = Config { base: to.clone(), seats, ..Config::default() };
        let text = std::fs::read_to_string(from.join(FILE)).unwrap();
        assert_eq!((held(&text), adopt(&mut config, &text).unwrap()), (5, (4, 1)));
        let knows = |id: &str, whose: &str| Known::of(&to, id).search(whose).unwrap().contains("Private");
        assert!(knows("ada", "ada") && knows("other", "bo") && knows("cy", "cy") && knows("di", "di"));
        assert!(!knows("other", "ada"));
        assert_eq!(config.seats[2].id, "cy", "one without an id is given it");
        assert_eq!(adopt(&mut config, &text).unwrap(), (0, 5));
        // One that cannot be kept is neither added nor here.
        let mut long = all(&from).unwrap();
        long.truncate(1);
        long[0].text = "x".repeat(MAX_CHARS + 1);
        assert_eq!(adopt(&mut config, &serde_json::to_string(&long).unwrap()).unwrap(), (0, 0));
        assert_eq!(all(&to).unwrap().len(), 5);
        [from, to].iter().for_each(|base| std::fs::remove_dir_all(base).unwrap());
    }
}
