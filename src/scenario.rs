//! A scenario: a folder of Markdown that becomes a conversation. Each character's file is a seat
//! and its private instructions, `System.md` the instructions every seat is given, `Modifiers/`
//! rules that may be added to those, and `Opening.md` the first message, which the user sends.
//! The text is copied into the conversation: a later change to the files changes nothing there.

use crate::config::{MAX_NAME_CHARS, MAX_SEATS_LIMIT, plain_name};
use anyhow::{Context, Result, bail};
use std::path::Path;

/// Largest file read, in bytes.
const MAX_FILE: u64 = 64 * 1024;

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Scenario {
    pub title: String,
    /// What every seat is told: `System.md`. Empty when the characters' files hold it themselves.
    pub shared: String,
    /// Each character's name and private instructions, in the order of their files' names.
    pub characters: Vec<(String, String)>,
    /// Extra rules the user may add to the shared ones, by name.
    pub modifiers: Vec<(String, String)>,
    pub opening: String,
}

/// Read the scenario in `folder`. `System.md` and `Modifiers/` may also sit in the folder above,
/// beside other scenarios.
pub fn read(folder: &Path) -> Result<Scenario> {
    let parent = folder.parent();
    let (characters, own) = match texts(&folder.join("Personalities"))? {
        found if !found.is_empty() => (found, false),
        _ => (texts(&folder.join("Agents"))?, true),
    };
    if characters.is_empty() {
        bail!("No characters there: pick one scenario's folder, with a Personalities or Agents folder in it");
    }
    if characters.len() > MAX_SEATS_LIMIT {
        bail!("{} characters is more than a conversation holds ({MAX_SEATS_LIMIT})", characters.len());
    }
    let mut named: Vec<(String, String)> = Vec::new();
    for (stem, text) in characters {
        let name = name_of(&stem);
        if name.is_empty() {
            bail!("{stem}: no name in the file's name");
        }
        if named.iter().any(|(other, _)| crate::turns::tag(other) == crate::turns::tag(&name)) {
            bail!("Two characters are called {name}");
        }
        named.push((name, text));
    }
    let near = |name: &str| -> Result<Option<String>> {
        match file(&folder.join(name))? {
            Some(text) => Ok(Some(text)),
            None => parent.map_or(Ok(None), |up| file(&up.join(name))),
        }
    };
    let shared = if own { String::new() } else { near("System.md")?.unwrap_or_default() };
    let mut modifiers = texts(&folder.join("Modifiers"))?;
    if modifiers.is_empty()
        && let Some(up) = parent
    {
        modifiers = texts(&up.join("Modifiers"))?;
    }
    let modifiers = modifiers.into_iter().map(|(stem, text)| (stem.replace(['-', '_'], " "), text)).collect();
    let opening = file(&folder.join("Opening.md"))?.unwrap_or_default();
    let title = title_of(&folder.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
    Ok(Scenario { title, shared, characters: named, modifiers, opening })
}

/// Largest hover summary of a character or modifier, in characters.
const MAX_GIST: usize = 280;

/// A file's first paragraph that is not a heading, as plain text, for hover help. Cut at
/// `MAX_GIST` with an ellipsis.
pub fn gist(text: &str) -> String {
    let lines = text.lines().map(str::trim).skip_while(|l| l.is_empty() || l.starts_with('#'));
    let first: Vec<&str> = lines.take_while(|l| !l.is_empty() && !l.starts_with('#')).collect();
    let plain = crate::markdown::spoken(&first.join(" "));
    let plain = plain.trim_start_matches(['-', '>', ' ']);
    if plain.chars().count() <= MAX_GIST {
        return plain.to_string();
    }
    let cut: String = plain.chars().take(MAX_GIST).collect();
    let cut = cut.rsplit_once(' ').map_or(cut.as_str(), |(head, _)| head);
    format!("{}…", cut.trim_end_matches([',', ';', ':', '.', ' ']))
}

/// A character's name from its file's: up to the first dash. `Ada-The-Keeper` is Ada.
fn name_of(stem: &str) -> String {
    let first = stem.split('-').next().unwrap_or_default();
    plain_name(first).chars().take(MAX_NAME_CHARS).collect()
}

/// A title from the folder's name, less a number in front: `07-The-Lighthouse` is The Lighthouse.
fn title_of(folder: &str) -> String {
    let rest = folder.trim_start_matches(|c: char| c.is_ascii_digit()).trim_start_matches(['-', '_', ' ', '.']);
    let rest = if rest.is_empty() { folder } else { rest };
    rest.replace(['-', '_'], " ").split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The `.md` and `.txt` files directly in `folder`, by name, as (stem, text). None if no folder.
fn texts(folder: &Path) -> Result<Vec<(String, String)>> {
    let Ok(meta) = std::fs::symlink_metadata(folder) else { return Ok(Vec::new()) };
    if !meta.is_dir() {
        return Ok(Vec::new());
    }
    let mut paths: Vec<_> = std::fs::read_dir(folder)
        .with_context(|| format!("{} could not be read", folder.display()))?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|e| e.eq_ignore_ascii_case("md") || e.eq_ignore_ascii_case("txt")))
        .collect();
    paths.sort();
    let mut found = Vec::new();
    for path in paths {
        if let Some(text) = file(&path)? {
            let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            found.push((stem, text));
        }
    }
    Ok(found)
}

/// A file's text, trimmed. None if there is none, or it is a link or a folder.
fn file(path: &Path) -> Result<Option<String>> {
    let Ok(meta) = std::fs::symlink_metadata(path) else { return Ok(None) };
    if !meta.is_file() {
        return Ok(None);
    }
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    if meta.len() > MAX_FILE {
        bail!("{name} is larger than {} KB", MAX_FILE / 1024);
    }
    let bytes = std::fs::read(path).with_context(|| format!("{name} could not be read"))?;
    let text = String::from_utf8(bytes).map_err(|_| anyhow::anyhow!("{name} is not UTF-8 text"))?;
    Ok(Some(text.trim().to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("roundtable-scenario-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write(path: &Path, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    #[test]
    fn a_scenario_takes_the_rules_and_modifiers_from_the_folder_above() {
        let root = folder("above");
        let here = root.join("07-The-Lighthouse");
        write(&root.join("System.md"), "Stay in character.\n");
        write(&root.join("Modifiers/Short-Answers.md"), "Be brief.");
        write(&here.join("Personalities/Ada-The-Keeper.md"), "You keep the light.");
        write(&here.join("Personalities/Bo-The-Sailor.md"), "You are shipwrecked.");
        write(&here.join("Agents/Ada-The-Keeper.md"), "Stay in character.\n\nYou keep the light.");
        write(&here.join("Opening.md"), "The lamp goes out.\n");
        let read = read(&here).unwrap();
        assert_eq!(read.title, "The Lighthouse");
        assert_eq!(read.shared, "Stay in character.");
        assert_eq!(
            read.characters,
            [("Ada".into(), "You keep the light.".into()), ("Bo".into(), "You are shipwrecked.".into())]
        );
        assert_eq!(read.modifiers, [("Short Answers".into(), "Be brief.".into())]);
        assert_eq!(read.opening, "The lamp goes out.");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn without_personalities_each_agent_file_is_whole_and_nothing_is_shared() {
        let root = folder("agents");
        let here = root.join("Duel");
        write(&root.join("System.md"), "Rules.");
        write(&here.join("Agents/Cy.md"), "Rules.\n\nYou are Cy.");
        let read = read(&here).unwrap();
        assert_eq!(read.shared, "");
        assert_eq!(read.characters, [("Cy".into(), "Rules.\n\nYou are Cy.".into())]);
        assert_eq!(read.title, "Duel");
        assert_eq!(read.opening, "");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_gist_is_the_first_paragraph_less_headings_and_marks() {
        assert_eq!(gist("# Eve\n\nYou are **Eve**, a\nclever spy.\n\nMore."), "You are Eve, a clever spy.");
        assert_eq!(gist(""), "");
        let long = gist(&"word ".repeat(100));
        assert!(long.ends_with("word…") && long.chars().count() <= MAX_GIST + 1);
    }

    #[test]
    fn a_folder_without_characters_or_with_two_of_a_name_is_refused() {
        let root = folder("refused");
        write(&root.join("README.md"), "Many scenarios.");
        assert!(read(&root).unwrap_err().to_string().contains("pick one scenario's folder"));
        write(&root.join("Personalities/Dee-One.md"), "a");
        write(&root.join("Personalities/dee-Two.md"), "b");
        assert!(read(&root).unwrap_err().to_string().contains("Two characters"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn names_and_titles_come_from_file_and_folder_names() {
        assert_eq!(name_of("Ada-The-Keeper"), "Ada");
        assert_eq!(name_of("Mary Ann-The-Cook"), "Mary Ann");
        assert_eq!(name_of("Dee"), "Dee");
        assert_eq!(title_of("07-The-Lighthouse"), "The Lighthouse");
        assert_eq!(title_of("Night_Shift"), "Night Shift");
        assert_eq!(title_of("1984"), "1984");
    }
}
