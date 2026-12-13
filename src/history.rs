//! Saved conversations: one JSON file each in the `conversations` folder.

use crate::turns::{Line, Speaker, Who};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const TITLE_CHARS: usize = 60;

#[derive(Serialize, Deserialize)]
struct Conversation {
    id: u64,
    title: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    archived: bool,
    lines: Vec<Line>,
}

impl Conversation {
    fn summary(&self) -> Summary {
        Summary { id: self.id, title: self.title.clone(), archived: self.archived, who: participants(&self.lines) }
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
    /// The models that said something, in seating order.
    pub who: Vec<Who>,
}

/// The models that said something in these lines, in seating order.
pub fn participants(lines: &[Line]) -> Vec<Who> {
    Who::ALL.into_iter().filter(|who| lines.iter().any(|l| l.speaker == Speaker::Model(*who))).collect()
}

fn read(path: &Path) -> Result<Conversation> {
    let text = std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    serde_json::from_str(&text).with_context(|| format!("in {}", path.display()))
}

fn write(path: &Path, conversation: &Conversation) -> Result<()> {
    std::fs::write(path, serde_json::to_string_pretty(conversation)?)
        .with_context(|| format!("writing {}", path.display()))
}

fn file(dir: &Path, id: u64) -> PathBuf {
    dir.join(format!("{id}.json"))
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// Every saved conversation, newest first. Files that cannot be read are left out.
pub fn list(dir: &Path) -> Vec<Summary> {
    let mut all: Vec<Summary> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|e| e == "json"))
        .filter_map(|path| read(&path).ok())
        .map(|conversation| conversation.summary())
        .collect();
    all.sort_by_key(|s| std::cmp::Reverse(s.id));
    all
}

pub fn load(dir: &Path, id: u64) -> Result<Vec<Line>> {
    Ok(read(&file(dir, id))?.lines)
}

/// Writes the conversation, without the app's own notes. Titled by the first thing Kriss said.
/// Returns `None`, writing nothing, while nobody has said anything.
pub fn save(dir: &Path, id: u64, lines: &[Line], archived: bool) -> Result<Option<Summary>> {
    let lines: Vec<Line> = lines.iter().filter(|l| l.speaker != Speaker::Note).cloned().collect();
    let Some(first) = lines.iter().find(|l| l.speaker == Speaker::Kriss).or(lines.first()) else {
        return Ok(None);
    };
    let mut title: String = first.text.chars().take(TITLE_CHARS).collect();
    if first.text.chars().count() > TITLE_CHARS {
        title.push('…');
    }
    std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    let conversation = Conversation { id, title, archived, lines };
    write(&file(dir, id), &conversation)?;
    Ok(Some(conversation.summary()))
}

/// Move a conversation out of the main list, or back into it.
pub fn archive(dir: &Path, id: u64, archived: bool) -> Result<()> {
    let path = file(dir, id);
    let mut conversation = read(&path)?;
    conversation.archived = archived;
    write(&path, &conversation)
}

pub fn delete(dir: &Path, id: u64) -> Result<()> {
    let path = file(dir, id);
    std::fs::remove_file(&path).with_context(|| format!("deleting {}", path.display()))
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::turns::Who;

    #[test]
    fn conversations_are_saved_listed_loaded_and_deleted() {
        let dir = std::env::temp_dir().join(format!("roundtable-test-{}", now()));
        let line = |speaker, text: &str| Line { speaker, text: text.into(), to: None };
        let long = "word ".repeat(40);
        let said = [
            line(Speaker::Note, "Grok cannot join"),
            line(Speaker::Kriss, &long),
            line(Speaker::Model(Who::Gpt), "Hi."),
        ];

        assert_eq!(save(&dir, 1, &said[..1], false).unwrap(), None);
        assert!(list(&dir).is_empty());

        let mut first = save(&dir, 1, &said, false).unwrap().unwrap();
        assert_eq!(first.title.chars().count(), TITLE_CHARS + 1);
        assert_eq!(first.who, [Who::Gpt]);
        let second = save(&dir, 2, &[line(Speaker::Kriss, "hello")], false).unwrap().unwrap();
        assert_eq!(second.title, "hello");
        assert!(second.who.is_empty());
        assert_eq!(list(&dir), [second.clone(), first.clone()]);

        archive(&dir, 1, true).unwrap();
        first.archived = true;
        assert_eq!(list(&dir), [second, first]);

        let lines = load(&dir, 1).unwrap();
        assert_eq!(lines.len(), 2);
        assert_eq!((lines[1].speaker, lines[1].text.as_str()), (Speaker::Model(Who::Gpt), "Hi."));

        delete(&dir, 1).unwrap();
        assert_eq!(list(&dir).len(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn ages() {
        let minute = 60_000;
        assert_eq!(age(1000, 500), "just now");
        assert_eq!(age(0, 5 * minute), "5 min ago");
        assert_eq!(age(0, 150 * minute), "2 h ago");
        assert_eq!(age(0, 3 * 1440 * minute), "3 d ago");
    }
}
