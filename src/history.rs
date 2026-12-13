//! Saved conversations: one JSON file each in the `conversations` folder.

use crate::turns::{Line, Speaker};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const TITLE_CHARS: usize = 60;

#[derive(Serialize, Deserialize)]
struct Conversation {
    id: u64,
    title: String,
    lines: Vec<Line>,
}

/// What the list shows of a conversation. `id` is when it started, in milliseconds since
/// 1970, and names its file.
#[derive(Deserialize, Clone, PartialEq, Debug)]
pub struct Summary {
    pub id: u64,
    pub title: String,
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
        .filter_map(|path| serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok())
        .collect();
    all.sort_by_key(|s| std::cmp::Reverse(s.id));
    all
}

pub fn load(dir: &Path, id: u64) -> Result<Vec<Line>> {
    let path = file(dir, id);
    let text = std::fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
    let conversation: Conversation = serde_json::from_str(&text).with_context(|| format!("in {}", path.display()))?;
    Ok(conversation.lines)
}

/// Writes the conversation, without the app's own notes. Titled by the first thing Kriss said.
/// Returns `None`, writing nothing, while nobody has said anything.
pub fn save(dir: &Path, id: u64, lines: &[Line]) -> Result<Option<Summary>> {
    let lines: Vec<Line> = lines.iter().filter(|l| l.speaker != Speaker::Note).cloned().collect();
    let Some(first) = lines.iter().find(|l| l.speaker == Speaker::Kriss).or(lines.first()) else {
        return Ok(None);
    };
    let mut title: String = first.text.chars().take(TITLE_CHARS).collect();
    if first.text.chars().count() > TITLE_CHARS {
        title.push('…');
    }
    std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    let path = file(dir, id);
    let conversation = Conversation { id, title: title.clone(), lines };
    std::fs::write(&path, serde_json::to_string_pretty(&conversation)?)
        .with_context(|| format!("writing {}", path.display()))?;
    Ok(Some(Summary { id, title }))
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

        assert_eq!(save(&dir, 1, &said[..1]).unwrap(), None);
        assert!(list(&dir).is_empty());

        let first = save(&dir, 1, &said).unwrap().unwrap();
        assert_eq!(first.title.chars().count(), TITLE_CHARS + 1);
        let second = save(&dir, 2, &[line(Speaker::Kriss, "hello")]).unwrap().unwrap();
        assert_eq!(second.title, "hello");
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
