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
    /// The title was typed in, so saving leaves it alone.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    named: bool,
    /// Who is in it, in seating order. Not in files from before a conversation had its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    seats: Option<Vec<Who>>,
    lines: Vec<Line>,
}

impl Conversation {
    fn summary(&self) -> Summary {
        Summary {
            id: self.id,
            title: self.title.clone(),
            archived: self.archived,
            named: self.named,
            who: participants(&self.lines),
        }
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
    /// The title was typed in, not taken from what was said.
    pub named: bool,
    /// The models that said something, in the order they first did.
    pub who: Vec<Who>,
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

/// What was said in a conversation, and who is in it. A file from before a conversation had
/// its own seats gets the models that spoke in it, and none if nobody did.
pub fn load(dir: &Path, id: u64) -> Result<(Vec<Line>, Option<Vec<Who>>)> {
    let conversation = read(&file(dir, id))?;
    let spoke = || Some(participants(&conversation.lines)).filter(|who| !who.is_empty());
    let seats = conversation.seats.clone().or_else(spoke);
    Ok((conversation.lines, seats))
}

/// The title a conversation gets by itself: the first thing Kriss said, cut short.
fn titled(lines: &[Line]) -> Option<String> {
    let spoken = |l: &&Line| matches!(l.speaker, Speaker::Model(_));
    let first = lines.iter().find(|l| l.speaker == Speaker::Kriss).or(lines.iter().find(spoken))?;
    let mut title: String = first.text.chars().take(TITLE_CHARS).collect();
    if first.text.chars().count() > TITLE_CHARS {
        title.push('…');
    }
    Some(title)
}

/// Writes the conversation and who is in it (`seats`), without the app's own notes. Titled `name` if it was given one,
/// and by the first thing Kriss said otherwise. Returns `None`, writing nothing, while nobody
/// has said anything.
pub fn save(
    dir: &Path,
    id: u64,
    lines: &[Line],
    seats: &[Who],
    archived: bool,
    name: Option<&str>,
) -> Result<Option<Summary>> {
    let lines: Vec<Line> = lines.iter().filter(|l| l.speaker != Speaker::Note).cloned().collect();
    let Some(title) = name.map(str::to_string).or_else(|| titled(&lines)) else {
        return Ok(None);
    };
    std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    let conversation = Conversation { id, title, archived, named: name.is_some(), seats: Some(seats.to_vec()), lines };
    write(&file(dir, id), &conversation)?;
    Ok(Some(conversation.summary()))
}

/// Give a conversation a title. An empty one gives it back the title it had by itself.
pub fn rename(dir: &Path, id: u64, title: &str) -> Result<Summary> {
    let path = file(dir, id);
    let mut conversation = read(&path)?;
    let title = title.trim();
    conversation.named = !title.is_empty();
    conversation.title =
        if conversation.named { title.into() } else { titled(&conversation.lines).unwrap_or_default() };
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
        let gpt = Who::new("GPT");
        let line = |speaker, text: &str| Line { speaker, text: text.into(), to: None };
        let long = "word ".repeat(40);
        let said =
            [line(Speaker::Note, "Grok cannot join"), line(Speaker::Kriss, &long), line(Speaker::Model(gpt), "Hi.")];

        let seats = [gpt, Who::new("Haiku")];
        let joined = [line(Speaker::Joined(gpt), "")];
        assert_eq!(save(&dir, 1, &said[..1], &seats, false, None).unwrap(), None);
        assert_eq!(save(&dir, 1, &joined, &seats, false, None).unwrap(), None);
        assert!(list(&dir).is_empty());

        let mut first = save(&dir, 1, &said, &seats, false, None).unwrap().unwrap();
        assert_eq!(first.title.chars().count(), TITLE_CHARS + 1);
        assert_eq!(first.who, [gpt]);
        let second = save(&dir, 2, &[line(Speaker::Kriss, "hello")], &[], false, None).unwrap().unwrap();
        assert_eq!(second.title, "hello");
        assert!(second.who.is_empty());
        assert_eq!(list(&dir), [second.clone(), first.clone()]);

        archive(&dir, 1, true).unwrap();
        first.archived = true;
        assert_eq!(list(&dir), [second.clone(), first.clone()]);

        let named = rename(&dir, 2, "  Greetings ").unwrap();
        assert_eq!((named.title.as_str(), named.named), ("Greetings", true));
        let kept = save(&dir, 2, &[line(Speaker::Kriss, "hello")], &[], false, Some("Greetings")).unwrap().unwrap();
        assert_eq!(kept, named);
        assert_eq!(list(&dir), [named, first]);
        assert_eq!(rename(&dir, 2, " ").unwrap(), second);

        // Renaming and archiving keep who is in it.
        let (lines, kept) = load(&dir, 1).unwrap();
        assert_eq!(kept.as_deref(), Some(&seats[..]));
        assert_eq!(lines.len(), 2);
        std::fs::write(file(&dir, 3), r#"{"id":3,"title":"old","lines":[]}"#).unwrap();
        assert_eq!(load(&dir, 3).unwrap().1, None);
        // A file from before conversations had their own seats: the ones that spoke.
        let old = r#"{"id":3,"title":"old","lines":[{"speaker":"Kriss","text":"hi"},{"speaker":{"Model":"GPT"},"text":"Hi."}]}"#;
        std::fs::write(file(&dir, 3), old).unwrap();
        assert_eq!(load(&dir, 3).unwrap().1.as_deref(), Some(&[gpt][..]));
        delete(&dir, 3).unwrap();
        assert_eq!((lines[1].speaker, lines[1].text.as_str()), (Speaker::Model(gpt), "Hi."));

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
