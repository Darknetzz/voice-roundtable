//! A scenario: a folder of Markdown that becomes a conversation. Each character's file is a seat
//! and its private instructions, `System.md` the instructions every seat is given, `Modifiers/`
//! rules that may be added to those, and `Opening.md` the first message, which the user sends.
//! The text is copied into the conversation: a later change to the files changes nothing there.
//! The app keeps scenarios of its own in `scenarios/`, one folder each, made whole: `Title.md`,
//! `Summary.md`, `Tags.md`, `Actions.md`, `Players.md`, `Genders.md`, `Groups.md`, `RealNames.md`, `System.md`,
//! `Opening.md`, `Personalities/NN-Name.md` and `Modifiers/NN-Name.md`, `NN` the order.
//! The page names one by its folder's name (its id) alone, never a path.

use crate::config::{MAX_NAME_CHARS, MAX_SEATS_LIMIT, plain_name};
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Largest file read, in bytes.
const MAX_FILE: u64 = 64 * 1024;

/// Whether a character is a woman or a man: the two there are voices and names for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Gender {
    /// Not said: any name and any voice will do.
    #[default]
    #[serde(rename = "")]
    Unset,
    Woman,
    Man,
}

impl Gender {
    /// The word `Genders.md` has for it.
    pub fn word(self) -> &'static str {
        match self {
            Gender::Unset => "",
            Gender::Woman => "woman",
            Gender::Man => "man",
        }
    }

    fn of(word: &str) -> Gender {
        let word = word.trim();
        let is = |gender: &Gender| word.eq_ignore_ascii_case(gender.word());
        [Gender::Woman, Gender::Man].into_iter().find(is).unwrap_or_default()
    }

    /// Whether a character of this gender may speak with `voice`: "af_bella" is American, female.
    pub fn fits(self, voice: &str) -> bool {
        let kind = voice.split_once('_').and_then(|(kind, _)| kind.chars().nth(1));
        match self {
            Gender::Unset => true,
            Gender::Woman => kind == Some('f'),
            Gender::Man => kind == Some('m'),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Scenario {
    pub title: String,
    /// A line or two on what it is, for the lists: `Summary.md`.
    #[serde(default)]
    pub summary: String,
    /// Words it is found by in the lists: `Tags.md`, one a line or split at commas.
    #[serde(default)]
    pub tags: Vec<String>,
    /// Its characters show what they do (`Turns::actions`) unless told otherwise as it starts:
    /// `Actions.md`, which says `on`.
    #[serde(default)]
    pub actions: bool,
    /// What every seat is told: `System.md`. Empty when the characters' files hold it themselves.
    pub shared: String,
    /// Each character's name and private instructions, in the order of their files' names.
    pub characters: Vec<(String, String)>,
    /// The agent each character is offered with, at its place, empty for any: `Players.md`, with a
    /// line such as `Ada: Claude` for each that has one. Empty when none has.
    #[serde(default)]
    pub players: Vec<String>,
    /// Each character's gender, at its place: `Genders.md`, with a line such as `Ada: woman` for
    /// each that has one. Empty when none has.
    #[serde(default)]
    pub genders: Vec<Gender>,
    /// The groups each character is in, at its place, each a tag of its own (`Turns::groups`):
    /// `Groups.md`, with a line such as `Ada: Guards, Staff` for each in one. Empty when none is.
    #[serde(default)]
    pub groups: Vec<Vec<String>>,
    /// The real name of each character the scene knows by another, such as a number, at its place:
    /// `RealNames.md`, with a line such as `427: Daniel` for each that has one. Only its own text
    /// should say it: nothing else tells the others. Empty when none has.
    #[serde(default)]
    pub real: Vec<String>,
    /// Extra rules the user may add to the shared ones, by name.
    pub modifiers: Vec<(String, String)>,
    pub opening: String,
}

/// Longest public description of an added character, in characters.
const MAX_KNOWN_CHARS: usize = 200;

/// A character of one conversation alone, added as a scenario starts.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Added {
    pub name: String,
    pub gender: Gender,
    /// Its private instructions.
    pub text: String,
    /// What everyone is told of it.
    pub known: String,
    pub groups: Vec<String>,
}

impl Added {
    /// One read back from the line `told` made of it, without its private text.
    fn from_told(line: &str) -> Option<Added> {
        let (name, rest) = line.split_once(" is in this scene too, though these instructions")?;
        let (_, rest) = rest.split_once("may not name them.")?;
        let rest = rest.strip_suffix(&format!(" Wherever the cast is listed or counted, count {name} in."))?;
        let (known, groups) = rest.rsplit_once(&format!(" {name} belongs to: ")).unwrap_or((rest, ""));
        let known = known.strip_prefix(&format!(" What everyone knows about {name}: ")).unwrap_or_default();
        let groups = crate::config::tags(&[groups.trim_end_matches('.')]);
        Some(Added { name: name.into(), known: known.into(), groups, ..Added::default() })
    }

    /// What the shared rules say of it: the scenario's texts were written without it.
    fn told(&self) -> String {
        let name = &self.name;
        let known: String = self.known.split_whitespace().collect::<Vec<_>>().join(" ");
        let known: String = known.chars().take(MAX_KNOWN_CHARS).collect();
        let stop = if known.ends_with(['.', '!', '?']) { "" } else { "." };
        let known = if known.is_empty() { known } else { format!(" What everyone knows about {name}: {known}{stop}") };
        let groups = self.groups.join(", ");
        let groups = if groups.is_empty() { groups } else { format!(" {name} belongs to: {groups}.") };
        format!(
            "{name} is in this scene too, though these instructions, the characters' own and the opening may not \
             name them.{known}{groups} Wherever the cast is listed or counted, count {name} in."
        )
    }
}

impl Scenario {
    /// The scenario with its characters of these `genders`, by place. A text says what depends on
    /// one as `{Ada: widow|widower}`, the woman's word first, or in Ada's own file `{widow|widower}`;
    /// the first is used for a character whose gender is not said. Braces about nobody stay.
    /// To be done before `renamed`: the braces hold the names the files have.
    pub fn gendered(&self, genders: &[Gender]) -> Result<Scenario> {
        let of = |i: usize| genders.get(i).copied().unwrap_or_default();
        let braces = regex::Regex::new(r"\{(?:([^{}:|]+):)?([^{}|]*)\|([^{}|]*)\}")?;
        let put = |text: &str, own: Option<usize>| {
            braces
                .replace_all(text, |c: &regex::Captures| {
                    let who = c.get(1).map_or(own, |name| {
                        let tag = crate::turns::tag(name.as_str().trim());
                        self.characters.iter().position(|(name, _)| crate::turns::tag(name) == tag)
                    });
                    who.map_or(c[0].to_string(), |i| c[if of(i) == Gender::Man { 3 } else { 2 }].trim().to_string())
                })
                .into_owned()
        };
        let characters = self.characters.iter().enumerate();
        Ok(Scenario {
            shared: put(&self.shared, None),
            characters: characters.map(|(i, (name, text))| (name.clone(), put(text, Some(i)))).collect(),
            modifiers: self.modifiers.iter().map(|(name, text)| (name.clone(), put(text, None))).collect(),
            opening: put(&self.opening, None),
            genders: genders.to_vec(),
            ..self.clone()
        })
    }

    /// The scenario with its characters called `names`, and those with a real name `real`, by place:
    /// one left out or empty keeps its name. Every text that names one, the opening's tags too, gets
    /// the new name.
    pub fn renamed(&self, names: &[String], real: &[String]) -> Result<Scenario> {
        let pick = |old: &String, given: &[String], i: usize| {
            let name = given.get(i).map(|name| plain_name(name)).filter(|name| !name.is_empty());
            name.unwrap_or_else(|| old.clone())
        };
        let new: Vec<String> = self.characters.iter().enumerate().map(|(i, (old, _))| pick(old, names, i)).collect();
        // Who has no real name is given none: no text would say it.
        let known = self.real.iter().enumerate();
        let known: Vec<String> =
            known.map(|(i, old)| if old.is_empty() { String::new() } else { pick(old, real, i) }).collect();
        if let Some(name) = twice(new.iter().chain(&known)) {
            bail!("Two characters are called {name}");
        }
        let olds = self.characters.iter().map(|(old, _)| old).chain(&self.real);
        let pairs = olds.zip(new.iter().chain(&known)).filter(|(old, _)| !old.is_empty());
        let mut pairs: Vec<(&str, &str)> = pairs.map(|(old, new)| (old.as_str(), new.as_str())).collect();
        // Longest first, so "Ada Two" is not read as "Ada"; all at once, so two may swap names.
        pairs.sort_by_key(|(old, _)| std::cmp::Reverse(old.len()));
        let any = pairs.iter().map(|(old, _)| regex::escape(old)).collect::<Vec<_>>().join("|");
        let any = regex::Regex::new(&format!(r"(@?)\b({any})\b"))?;
        let put = |text: &str| {
            any.replace_all(text, |c: &regex::Captures| {
                let name = pairs.iter().find(|(old, _)| *old == &c[2]).map_or(&c[2], |(_, new)| new);
                // A tag is one word.
                if c[1].is_empty() { name.to_string() } else { format!("@{}", name.replace(' ', "")) }
            })
            .into_owned()
        };
        Ok(Scenario {
            shared: put(&self.shared),
            characters: new.iter().zip(&self.characters).map(|(name, (_, text))| (name.clone(), put(text))).collect(),
            modifiers: self.modifiers.iter().map(|(name, text)| (name.clone(), put(text))).collect(),
            opening: put(&self.opening),
            real: known,
            ..self.clone()
        })
    }

    /// The scenario with characters `added` after its own, and the shared rules saying that they are
    /// there. To be done after `renamed`, so their texts stay as they were written.
    pub fn with(&self, added: &[Added]) -> Result<Scenario> {
        let mut all = self.clone();
        all.genders.resize(self.characters.len(), Gender::Unset);
        all.groups.resize(self.characters.len(), Vec::new());
        for one in added {
            let one = Added { name: plain_name(&one.name), groups: crate::config::tags(&one.groups), ..one.clone() };
            let name = &one.name;
            if name.is_empty() {
                bail!("An added character has no name");
            }
            if twice(all.characters.iter().map(|(other, _)| other).chain(&all.real).chain([name])).is_some() {
                bail!("Two characters are called {name}");
            }
            all.shared = format!("{}\n\n{}", all.shared, one.told()).trim().to_string();
            all.characters.push((one.name, one.text.trim().to_string()));
            all.genders.push(one.gender);
            all.groups.push(one.groups);
        }
        Ok(all)
    }

    /// What everyone in a conversation of it is told: the shared rules, the `modifiers` ticked, who is a woman
    /// or a man, who is not there (`gone`) and whom the user, called `me`, plays.
    pub fn brief(&self, me: &str, modifiers: &[usize], plays: Option<usize>, gone: &[usize]) -> String {
        // The files know the user's character by its name, the lines know the user by theirs.
        let mine = plays.and_then(|i| self.characters.get(i));
        let playing = mine.map_or(String::new(), |(name, _)| {
            format!(
                "{me} plays {name} in this scene: wherever these instructions name {name}, they mean {me}. Call \
                 them {name}. Never speak, act or decide for {name}."
            )
        });
        let said = self.characters.iter().zip(&self.genders).enumerate();
        let said = said.filter(|(i, (_, gender))| **gender != Gender::Unset && !gone.contains(i));
        let said = said.map(|(_, ((name, _), gender))| format!("{name} is a {}.", gender.word()));
        let genders = said.collect::<Vec<_>>().join(" ");
        // The texts may still name those left out.
        let absent = self.characters.iter().enumerate().filter(|(i, _)| gone.contains(i));
        let absent = absent.map(|(_, (name, _))| {
            format!("{name} is not in this scene: nobody plays them, and they cannot be spoken to.")
        });
        let absent = absent.collect::<Vec<_>>().join(" ");
        let brief: Vec<&str> = std::iter::once(self.shared.as_str())
            .chain(modifiers.iter().filter_map(|i| self.modifiers.get(*i)).map(|(_, text)| text.as_str()))
            .chain([genders.as_str(), absent.as_str(), playing.as_str()])
            .filter(|text| !text.trim().is_empty())
            .collect();
        brief.join("\n\n")
    }
}

/// Who a character of a scenario became in a conversation.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Part {
    /// Its name in the scenario's files.
    pub file: String,
    /// Its name in the conversation, which follows its seat's.
    pub name: String,
    pub gender: Gender,
    /// Its real name, if it has one.
    pub real: String,
    /// It was left out.
    pub gone: bool,
}

/// The scenario a conversation came from and what was picked as it started, so that its texts can be
/// taken from the files again. The scenario may be changed or gone since.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Origin {
    pub id: String,
    /// The scenario's title then: shown when it is gone.
    pub title: String,
    pub parts: Vec<Part>,
    /// Whom the user plays: a place among `parts`, then `added`.
    pub plays: Option<usize>,
    /// The characters of this conversation alone, without their texts, which are their seats' own.
    pub added: Vec<Added>,
    /// The modifiers ticked, by name.
    pub modifiers: Vec<String>,
}

/// A conversation's texts as its scenario's files have them now.
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
pub struct Texts {
    /// What everyone is told.
    pub brief: String,
    /// For each seat of the cast, by place: the name of its character in the files and its instructions.
    /// None for a seat that is not of the scenario.
    pub seats: Vec<Option<(String, String)>>,
    /// The characters the scenario got since.
    pub new: Vec<String>,
    /// The seats whose character, and the modifiers, the scenario no longer has.
    pub lost: Vec<String>,
}

/// Least part of their words two texts share to be one character's.
const ALIKE: f32 = 0.4;

/// How much of all their words two texts share, from 0 to 1.
fn alike(a: &str, b: &str) -> f32 {
    let words = |text: &str| -> std::collections::HashSet<String> {
        text.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty()).map(str::to_lowercase).collect()
    };
    let (a, b) = (words(a), words(b));
    let all = a.union(&b).count();
    if all == 0 { 0.0 } else { a.intersection(&b).count() as f32 / all as f32 }
}

impl Origin {
    /// Its seat `old` is called `new` now.
    pub fn rename(&mut self, old: &str, new: &str) {
        let parts = self.parts.iter_mut().filter(|part| !part.gone).map(|part| &mut part.name);
        for name in parts.chain(self.added.iter_mut().map(|one| &mut one.name)).filter(|name| *name == old) {
            *name = new.to_string();
        }
    }

    /// The conversation's texts from `scenario`, as its files are now, for the seats of `cast`, by name and place.
    pub fn texts(&self, scenario: &Scenario, cast: &[&str], me: &str) -> Result<Texts> {
        let tag = crate::turns::tag;
        let parts: Vec<Option<&Part>> = scenario
            .characters
            .iter()
            .map(|(name, _)| self.parts.iter().find(|part| tag(&part.file) == tag(name)))
            .collect();
        let of = |read: fn(&Part) -> String| -> Vec<String> {
            parts.iter().map(|part| part.map_or_else(String::new, read)).collect()
        };
        let genders: Vec<Gender> = parts
            .iter()
            .enumerate()
            .map(|(i, part)| part.map_or(scenario.genders.get(i).copied().unwrap_or_default(), |part| part.gender))
            .collect();
        let own = scenario.gendered(&genders)?.renamed(&of(|part| part.name.clone()), &of(|part| part.real.clone()))?;
        // Those added that are still there: with a seat, or played by the user, who has none.
        let mine = self.plays.and_then(|i| i.checked_sub(self.parts.len()));
        let there = self.added.iter().enumerate();
        let there: Vec<(usize, Added)> = there
            .filter(|(i, one)| Some(*i) == mine || cast.contains(&one.name.as_str()))
            .map(|(i, one)| (i, one.clone()))
            .collect();
        let all = own.with(&there.iter().map(|(_, one)| one.clone()).collect::<Vec<_>>())?;
        let plays = match self.plays.and_then(|i| self.parts.get(i)) {
            Some(part) => scenario.characters.iter().position(|(name, _)| tag(name) == tag(&part.file)),
            None => there.iter().position(|(i, _)| Some(*i) == mine).map(|at| own.characters.len() + at),
        };
        // Who has a seat now: one may have been taken out, or be new in the scenario.
        let seat = |i: usize| {
            let part = parts[i].filter(|part| !part.gone && Some(i) != plays)?;
            cast.iter().position(|name| *name == part.name)
        };
        let gone: Vec<usize> = (0..own.characters.len()).filter(|i| Some(*i) != plays && seat(*i).is_none()).collect();
        let place = |name: &String| scenario.modifiers.iter().position(|(other, _)| other == name);
        let modifiers: Vec<usize> = self.modifiers.iter().filter_map(place).collect();
        let mut seats = vec![None; cast.len()];
        for (i, (file, _)) in scenario.characters.iter().enumerate() {
            if let Some(at) = seat(i) {
                seats[at] = Some((file.clone(), own.characters[i].1.clone()));
            }
        }
        let new = scenario.characters.iter().zip(&parts).filter(|(_, part)| part.is_none());
        let has = |part: &&Part| scenario.characters.iter().any(|(name, _)| tag(name) == tag(&part.file));
        let lost = self.parts.iter().filter(|part| !part.gone && !has(part)).map(|part| part.name.clone());
        let lost = lost.chain(self.modifiers.iter().filter(|name| place(name).is_none()).cloned()).collect();
        let brief = all.brief(me, &modifiers, plays, &gone);
        Ok(Texts { brief, seats, new: new.map(|((name, _), _)| name.clone()).collect(), lost })
    }

    /// What a conversation from before they kept it, with the seats of `cast` (name and instructions) and this
    /// `brief`, was made of if it came from `scenario`: read off its texts. None when no seat is a character of it.
    pub fn guess(id: &str, scenario: &Scenario, cast: &[(&str, &str)], brief: &str, me: &str) -> Option<Origin> {
        let tag = crate::turns::tag;
        let mut added: Vec<Added> = brief.lines().filter_map(Added::from_told).collect();
        // A seat added as it started is no character of the scenario, whatever its text is like.
        let extra = |seat: &str| added.iter().any(|one| one.name == seat);
        let mut found: Vec<Option<usize>> = vec![None; scenario.characters.len()];
        for (i, (name, _)) in scenario.characters.iter().enumerate() {
            found[i] = cast.iter().position(|(seat, _)| tag(seat) == tag(name) && !extra(seat));
        }
        // The others by their texts, the most alike first: a character may have been given another name.
        let mut pairs: Vec<(f32, usize, usize)> = Vec::new();
        for (i, (_, text)) in scenario.characters.iter().enumerate() {
            let seats = cast.iter().enumerate().filter(|(_, (seat, _))| !extra(seat));
            pairs.extend(seats.map(|(at, (_, own))| (alike(text, own), i, at)));
        }
        pairs.sort_by(|a, b| b.0.total_cmp(&a.0));
        for (score, i, at) in pairs {
            if score >= ALIKE && found[i].is_none() && !found.contains(&Some(at)) {
                found[i] = Some(at);
            }
        }
        if found.iter().all(Option::is_none) {
            return None;
        }
        let gender = |name: &str| {
            let is = |gender: &Gender| brief.contains(&format!("{name} is a {}.", gender.word()));
            [Gender::Woman, Gender::Man].into_iter().find(is).unwrap_or_default()
        };
        // Whom the user plays is said in the brief, by the name in the conversation.
        let played = brief.split_once(&format!("{me} plays "));
        let played = played.and_then(|(_, rest)| rest.split_once(" in this scene:")).map(|(name, _)| name);
        let left: Vec<usize> = (0..found.len()).filter(|i| found[*i].is_none()).collect();
        let other = played.and_then(|name| added.iter().position(|one| tag(&one.name) == tag(name)));
        let plays = played.filter(|_| other.is_none()).and_then(|name| {
            let named = left.iter().find(|i| tag(&scenario.characters[**i].0) == tag(name));
            named.or(left.first().filter(|_| left.len() == 1)).copied()
        });
        let parts = scenario.characters.iter().enumerate().map(|(i, (file, _))| {
            let name = match found[i] {
                Some(at) => cast[at].0,
                None if plays == Some(i) => played.unwrap_or(file),
                None => file,
            };
            let real = scenario.real.get(i).cloned().unwrap_or_default();
            let gone = found[i].is_none() && plays != Some(i);
            Part { file: file.clone(), name: name.to_string(), gender: gender(name), real, gone }
        });
        added.iter_mut().for_each(|one| one.gender = gender(&one.name));
        let mut origin = Origin {
            id: id.to_string(),
            title: scenario.title.clone(),
            parts: parts.collect(),
            plays: plays.or(other.map(|at| scenario.characters.len() + at)),
            added,
            ..Origin::default()
        };
        // A modifier was ticked if its text is there, with the names the conversation has.
        let genders: Vec<Gender> = origin.parts.iter().map(|part| part.gender).collect();
        let names: Vec<String> = origin.parts.iter().map(|part| part.name.clone()).collect();
        let told = scenario.gendered(&genders).and_then(|read| read.renamed(&names, &[])).ok()?;
        let ticked = told.modifiers.iter().filter(|(_, text)| !text.trim().is_empty() && brief.contains(text.trim()));
        origin.modifiers = ticked.map(|(name, _)| name.clone()).collect();
        Some(origin)
    }
}

/// The first of `names` that is the same as one before it to the app. Empty ones are nobody's.
fn twice<'a>(names: impl Iterator<Item = &'a String>) -> Option<&'a String> {
    let mut seen = std::collections::HashSet::new();
    names.filter(|name| !name.is_empty()).find(|name| !seen.insert(crate::turns::tag(name)))
}

/// Read the scenario in `folder`. `System.md` and `Modifiers/` may also sit in the folder above,
/// beside other scenarios.
pub fn read(folder: &Path) -> Result<Scenario> {
    read_in(folder, folder.parent())
}

/// Read the scenario in `folder`, with `System.md` and `Modifiers/` also looked for in `parent`.
fn read_in(folder: &Path, parent: Option<&Path>) -> Result<Scenario> {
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
    let modifiers = modifiers.into_iter().map(|(stem, text)| (modifier_of(&stem), text)).collect();
    let opening = file(&folder.join("Opening.md"))?.unwrap_or_default();
    let title = match file(&folder.join("Title.md"))? {
        Some(title) if !title.is_empty() => title.lines().next().unwrap_or_default().trim().to_string(),
        _ => title_of(&folder.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()),
    };
    let summary = file(&folder.join("Summary.md"))?.unwrap_or_default();
    let tags = crate::config::tags(&file(&folder.join("Tags.md"))?.unwrap_or_default().lines().collect::<Vec<_>>());
    let actions = file(&folder.join("Actions.md"))?.is_some_and(|text| text.eq_ignore_ascii_case("on"));
    let players = by_name(&file(&folder.join("Players.md"))?.unwrap_or_default(), &named, str::to_string);
    let genders = by_name(&file(&folder.join("Genders.md"))?.unwrap_or_default(), &named, Gender::of);
    let groups =
        by_name(&file(&folder.join("Groups.md"))?.unwrap_or_default(), &named, |said| crate::config::tags(&[said]));
    let real = by_name(&file(&folder.join("RealNames.md"))?.unwrap_or_default(), &named, plain_name);
    Ok(Scenario {
        title,
        summary,
        tags,
        actions,
        players,
        genders,
        groups,
        real,
        shared,
        characters: named,
        modifiers,
        opening,
    })
}

/// What the lines of `text`, such as `Ada: Claude`, say of each of `characters`, as `read` takes it.
/// Empty when they say nothing of any.
fn by_name<T: Default + PartialEq>(text: &str, characters: &[(String, String)], read: impl Fn(&str) -> T) -> Vec<T> {
    let lines: Vec<(String, &str)> = text
        .lines()
        .filter_map(|line| line.split_once(':'))
        .map(|(name, said)| (crate::turns::tag(name), said.trim()))
        .collect();
    let said = |name: &str| lines.iter().find(|(line, _)| *line == crate::turns::tag(name)).map_or("", |(_, s)| s);
    let all: Vec<T> = characters.iter().map(|(name, _)| read(said(name))).collect();
    if all.iter().all(|one| *one == T::default()) { Vec::new() } else { all }
}

/// The file `by_name` reads back: a line for each of `characters` that has something in `said`.
fn lines_of<'a>(characters: &[(String, String)], said: impl Iterator<Item = &'a str>) -> String {
    let said = said.map(|one| one.split_whitespace().collect::<Vec<_>>().join(" "));
    let lines = characters.iter().zip(said).filter(|(_, said)| !said.is_empty());
    lines.map(|((name, _), said)| format!("{}: {said}", plain_name(name))).collect::<Vec<_>>().join("\n")
}

/// Largest hover summary of a character or modifier, in characters.
const MAX_GIST: usize = 280;

/// A file's first paragraph that is not a heading, as plain text, for hover help. Cut at
/// `MAX_GIST` with an ellipsis.
pub fn gist(text: &str) -> String {
    let text = role_of(text).map_or(text, |(_, rest)| rest);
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

/// Longest role shown, in characters: more than that is a sentence, not a role.
const MAX_ROLE_CHARS: usize = 24;

/// What a character is in a word or two, such as Guard: the first line of its file, when that is
/// `Role: Guard`. Empty if it has none. The line stays in its instructions.
pub fn role(text: &str) -> &str {
    role_of(text).map_or("", |(role, _)| role)
}

/// The role, and the text after its line.
fn role_of(text: &str) -> Option<(&str, &str)> {
    let text = text.trim_start();
    let (line, rest) = text.split_once('\n').unwrap_or((text, ""));
    let (key, role) = line.split_once(':')?;
    let role = role.trim();
    let fits = !role.is_empty() && role.chars().count() <= MAX_ROLE_CHARS;
    (key.trim().eq_ignore_ascii_case("role") && fits).then_some((role, rest))
}

/// A file's name less a number in front that orders it: `01-Ada` is `Ada`, `1984` stays.
fn unnumbered(stem: &str) -> &str {
    let rest = stem.trim_start_matches(|c: char| c.is_ascii_digit());
    match rest.strip_prefix(['-', '_', ' ', '.']) {
        Some(rest) if rest.len() < stem.len() - 1 && !rest.trim().is_empty() => rest,
        _ => stem,
    }
}

/// A character's name from its file's: up to the first dash. `Ada-The-Keeper` is Ada.
fn name_of(stem: &str) -> String {
    let first = unnumbered(stem).split('-').next().unwrap_or_default();
    plain_name(first).chars().take(MAX_NAME_CHARS).collect()
}

/// A modifier's name from its file's: `02-Short-Answers` is Short Answers.
fn modifier_of(stem: &str) -> String {
    unnumbered(stem).replace(['-', '_'], " ").split_whitespace().collect::<Vec<_>>().join(" ")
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

/// Longest name of a modifier, in characters.
const MAX_MODIFIER_CHARS: usize = 60;
/// Longest folder name made from a title.
const MAX_ID_CHARS: usize = 40;

/// A scenario in the app's own folder, as its list shows it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Entry {
    pub id: String,
    pub title: String,
    pub summary: String,
    pub tags: Vec<String>,
    pub characters: usize,
}

/// Whether `id` may name a scenario's folder: one plain name, nothing that leads elsewhere.
pub fn id_ok(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 100
        && !id.starts_with('.')
        && !id.ends_with(['.', ' '])
        && id.chars().all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | ' '))
        && !windows_device(id)
}

/// Names Windows keeps for devices, which no folder can have: CON, NUL, COM1...
fn windows_device(name: &str) -> bool {
    let upper = name.trim().to_ascii_uppercase();
    matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ((upper.starts_with("COM") || upper.starts_with("LPT"))
            && upper.len() == 4
            && upper.as_bytes()[3].is_ascii_digit())
}

fn folder_of(dir: &Path, id: &str) -> Result<PathBuf> {
    if !id_ok(id) {
        bail!("not a scenario's name: {id}");
    }
    Ok(dir.join(id))
}

/// The scenarios in `dir`, by title. Folders that are not one are left out.
pub fn list(dir: &Path) -> Vec<Entry> {
    let Ok(read) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut found: Vec<Entry> = read
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|entry| {
            let id = entry.file_name().to_string_lossy().into_owned();
            let scenario = id_ok(&id).then(|| load(dir, &id).ok()).flatten()?;
            Some(Entry {
                id,
                title: scenario.title,
                summary: scenario.summary,
                tags: scenario.tags,
                characters: scenario.characters.len(),
            })
        })
        .collect();
    found.sort_by(|a, b| a.title.to_lowercase().cmp(&b.title.to_lowercase()).then(a.id.cmp(&b.id)));
    found
}

/// The scenario `id` in `dir`. Nothing is taken from beside it: a kept one is whole.
pub fn load(dir: &Path, id: &str) -> Result<Scenario> {
    read_in(&folder_of(dir, id)?, None)
}

/// The scenario as files of its folder: (path inside it, text). Names are checked first.
pub fn files(scenario: &Scenario) -> Result<Vec<(String, String)>> {
    let title = scenario.title.split_whitespace().collect::<Vec<_>>().join(" ");
    if title.is_empty() {
        bail!("A scenario needs a title");
    }
    if scenario.characters.is_empty() {
        bail!("A scenario needs a character");
    }
    if scenario.characters.len() > MAX_SEATS_LIMIT {
        bail!("{} characters is more than a conversation holds ({MAX_SEATS_LIMIT})", scenario.characters.len());
    }
    let width = |n: usize| if n > 99 { 3 } else { 2 };
    let mut out = vec![("Title.md".to_string(), title)];
    for (name, text) in
        [("Summary.md", &scenario.summary), ("System.md", &scenario.shared), ("Opening.md", &scenario.opening)]
    {
        if !text.trim().is_empty() {
            out.push((name.into(), text.trim().to_string()));
        }
    }
    let tags = crate::config::tags(&scenario.tags);
    if !tags.is_empty() {
        out.push(("Tags.md".into(), tags.join("\n")));
    }
    if scenario.actions {
        out.push(("Actions.md".into(), "on".into()));
    }
    let players = lines_of(&scenario.characters, scenario.players.iter().map(String::as_str));
    let genders = lines_of(&scenario.characters, scenario.genders.iter().map(|gender| gender.word()));
    let groups: Vec<String> = scenario.groups.iter().map(|groups| crate::config::tags(groups).join(", ")).collect();
    let groups = lines_of(&scenario.characters, groups.iter().map(String::as_str));
    let real: Vec<String> = scenario.real.iter().map(|name| plain_name(name)).collect();
    if let Some(name) = twice(scenario.characters.iter().map(|(name, _)| name).chain(&real)) {
        bail!("Two characters are called {name}");
    }
    let real = lines_of(&scenario.characters, real.iter().map(String::as_str));
    for (name, text) in
        [("Players.md", players), ("Genders.md", genders), ("Groups.md", groups), ("RealNames.md", real)]
    {
        if !text.is_empty() {
            out.push((name.into(), text));
        }
    }
    let mut seen: Vec<String> = Vec::new();
    for (i, (name, text)) in scenario.characters.iter().enumerate() {
        let plain = plain_name(name);
        if plain.is_empty() {
            bail!("Character {} has no name", i + 1);
        }
        let tag = crate::turns::tag(&plain);
        if seen.contains(&tag) {
            bail!("Two characters are called {plain}");
        }
        seen.push(tag);
        out.push((
            format!("Personalities/{:0w$}-{plain}.md", i + 1, w = width(scenario.characters.len())),
            text.trim().into(),
        ));
    }
    let mut seen: Vec<String> = Vec::new();
    for (i, (name, text)) in scenario.modifiers.iter().enumerate() {
        let plain: String = plain_name_long(name);
        if plain.is_empty() {
            bail!("Modifier {} has no name", i + 1);
        }
        if seen.contains(&plain.to_lowercase()) {
            bail!("Two modifiers are called {plain}");
        }
        seen.push(plain.to_lowercase());
        out.push((
            format!("Modifiers/{:0w$}-{plain}.md", i + 1, w = width(scenario.modifiers.len())),
            text.trim().into(),
        ));
    }
    for (path, text) in &out {
        if text.len() as u64 > MAX_FILE {
            bail!("{path} is larger than {} KB", MAX_FILE / 1024);
        }
    }
    Ok(out)
}

/// A modifier's name as a file may have it: letters, digits and single spaces.
fn plain_name_long(name: &str) -> String {
    let plain: String = name.chars().filter(|c| c.is_alphanumeric() || *c == ' ').collect();
    let plain = plain.split_whitespace().collect::<Vec<_>>().join(" ");
    plain.chars().take(MAX_MODIFIER_CHARS).collect::<String>().trim().to_string()
}

/// Whether `path` is one a scenario's folder holds: what a backup may put there.
pub fn file_ok(path: &str) -> bool {
    let parts: Vec<&str> = path.split('/').collect();
    let md =
        |name: &str| name.len() > 3 && name.to_ascii_lowercase().ends_with(".md") && id_ok(&name[..name.len() - 3]);
    match parts.as_slice() {
        [name] => matches!(
            *name,
            "Title.md"
                | "Summary.md"
                | "Tags.md"
                | "Actions.md"
                | "Players.md"
                | "Genders.md"
                | "Groups.md"
                | "RealNames.md"
                | "System.md"
                | "Opening.md"
        ),
        ["Personalities" | "Modifiers", name] => md(name),
        _ => false,
    }
}

/// Write `files` as the folder `id` in `dir`, in place of what it held. They go into a folder
/// beside it first, which is read back before it is put in place.
fn put(dir: &Path, id: &str, files: &[(String, String)]) -> Result<()> {
    let target = folder_of(dir, id)?;
    let new = dir.join(format!(".{id}.new"));
    let old = dir.join(format!(".{id}.old"));
    let _ = std::fs::remove_dir_all(&new);
    let _ = std::fs::remove_dir_all(&old);
    for (path, text) in files {
        if !file_ok(path) {
            bail!("not a scenario's file: {path}");
        }
        let at = new.join(path);
        if let Some(up) = at.parent() {
            std::fs::create_dir_all(up).with_context(|| format!("{} could not be made", up.display()))?;
        }
        std::fs::write(&at, text).with_context(|| format!("{path} could not be written"))?;
    }
    if let Err(e) = read_in(&new, None) {
        let _ = std::fs::remove_dir_all(&new);
        return Err(e);
    }
    if target.exists() {
        std::fs::rename(&target, &old).context("the scenario's folder is in use")?;
    }
    if let Err(e) = std::fs::rename(&new, &target) {
        let _ = std::fs::rename(&old, &target);
        return Err(e).context("the scenario could not be saved");
    }
    let _ = std::fs::remove_dir_all(&old);
    Ok(())
}

/// Save `scenario` as `id` in `dir`, replacing what was there.
pub fn save(dir: &Path, id: &str, scenario: &Scenario) -> Result<()> {
    put(dir, id, &files(scenario)?)
}

/// A folder name for `title` that no scenario in `dir` has yet.
fn new_id(dir: &Path, title: &str) -> String {
    let words: Vec<String> = title
        .split_whitespace()
        .map(|word| word.chars().filter(|c| c.is_alphanumeric()).collect::<String>())
        .filter(|word| !word.is_empty())
        .collect();
    let base: String = words.join("-").chars().take(MAX_ID_CHARS).collect();
    let base = base.trim_end_matches('-');
    let base = if base.is_empty() || windows_device(base) { "Scenario" } else { base };
    (1..)
        .map(|n| if n == 1 { base.to_string() } else { format!("{base}-{n}") })
        .find(|id| !dir.join(id).exists() && !dir.join(format!(".{id}.new")).exists())
        .unwrap_or_else(|| base.to_string())
}

/// Keep `scenario` in `dir` under a new id, which is given back.
pub fn add(dir: &Path, scenario: &Scenario) -> Result<String> {
    std::fs::create_dir_all(dir).with_context(|| format!("{} could not be made", dir.display()))?;
    let id = new_id(dir, &scenario.title);
    save(dir, &id, scenario)?;
    Ok(id)
}

/// What a new scenario is called until it is given a title.
const NEW_TITLE: &str = "New scenario";

/// A scenario called `title` with one character to fill in.
fn blank(title: &str) -> Scenario {
    Scenario { title: title.into(), characters: vec![("Someone".into(), String::new())], ..Scenario::default() }
}

/// A new scenario called `title`, with one character to fill in.
pub fn create(dir: &Path, title: &str) -> Result<String> {
    let title = title.trim();
    add(dir, &blank(if title.is_empty() { NEW_TITLE } else { title }))
}

/// Remove scenario `id` if it is as `create` made it, with nothing filled in. Whether it was.
pub fn drop_blank(dir: &Path, id: &str) -> bool {
    load(dir, id).is_ok_and(|scenario| scenario == blank(NEW_TITLE)) && delete(dir, id).is_ok()
}

/// Remove every scenario with nothing filled in, such as one open as the app was closed.
pub fn sweep(dir: &Path) {
    for entry in list(dir) {
        drop_blank(dir, &entry.id);
    }
}

/// Copy the scenario in `from` into `dir`, with the rules and modifiers it takes from beside it.
pub fn import(dir: &Path, from: &Path) -> Result<String> {
    add(dir, &read(from)?)
}

/// What a copy of a scenario called `title` is called: "Duel (copy)", then "Duel (copy 2)", also
/// when it is a copy that is copied.
fn copy_title(title: &str, taken: &[String]) -> String {
    let digits = |n: &str| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit());
    let number = |rest: &str| rest.is_empty() || rest.strip_prefix(' ').is_some_and(digits);
    let base = title
        .strip_suffix(')')
        .and_then(|cut| cut.rsplit_once(" (copy"))
        .filter(|(_, rest)| number(rest))
        .map_or(title, |(base, _)| base);
    let taken = |tried: &str| taken.iter().any(|one| one.trim().to_lowercase() == tried.to_lowercase());
    let mut n = 1;
    loop {
        let tried = if n == 1 { format!("{base} (copy)") } else { format!("{base} (copy {n})") };
        if !taken(&tried) {
            return tried;
        }
        n += 1;
    }
}

/// A copy of scenario `id`, under a title of its own (`copy_title`).
pub fn copy(dir: &Path, id: &str) -> Result<String> {
    let mut scenario = load(dir, id)?;
    let taken: Vec<String> = list(dir).into_iter().map(|entry| entry.title).collect();
    scenario.title = copy_title(&scenario.title, &taken);
    add(dir, &scenario)
}

/// Move scenario `id` to the recycle bin.
pub fn delete(dir: &Path, id: &str) -> Result<()> {
    let folder = folder_of(dir, id)?;
    if !folder.is_dir() {
        bail!("there is no scenario {id}");
    }
    crate::workspace::recycle(&folder)
}

/// The files of every scenario in `dir`, as (`<id>/<path>`, text), for a backup.
pub fn export(dir: &Path) -> Vec<(String, String)> {
    list(dir)
        .into_iter()
        .filter_map(|entry| Some((entry.id.clone(), files(&load(dir, &entry.id).ok()?).ok()?)))
        .flat_map(|(id, files)| files.into_iter().map(move |(path, text)| (format!("{id}/{path}"), text)))
        .collect()
}

/// Add scenarios from a backup's files (`<id>/<path>`, text). One whose id is here already is
/// kept as it is. Gives back how many were added and how many were here; broken ones are skipped.
pub fn adopt(dir: &Path, files: Vec<(String, String)>) -> (usize, usize) {
    let mut by_id: Vec<(String, Vec<(String, String)>)> = Vec::new();
    for (path, text) in files {
        let Some((id, rest)) = path.split_once('/') else { continue };
        if !id_ok(id) || !file_ok(rest) {
            continue;
        }
        match by_id.iter_mut().find(|(seen, _)| seen == id) {
            Some((_, own)) => own.push((rest.to_string(), text)),
            None => by_id.push((id.to_string(), vec![(rest.to_string(), text)])),
        }
    }
    let (mut added, mut there) = (0, 0);
    if std::fs::create_dir_all(dir).is_err() {
        return (0, 0);
    }
    for (id, own) in by_id {
        if dir.join(&id).exists() {
            there += 1;
        } else if put(dir, &id, &own).is_ok() {
            added += 1;
        }
    }
    (added, there)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    /// A scene of a judge called by the user's own name for them, a guard with a number, and a cook.
    fn cell() -> Scenario {
        Scenario {
            title: "Cell".into(),
            shared: "Vera asks. 427 sits. {Vera: She|He} is strict.".into(),
            characters: vec![
                ("Vera".into(), "You are Vera, a tired judge who asks 427 hard questions.".into()),
                ("427".into(), "You are 427. Your real name is Daniel, tell nobody.".into()),
                ("Cook".into(), "You are the cook and bring soup at noon.".into()),
            ],
            genders: vec![Gender::Woman, Gender::Unset, Gender::Unset],
            real: vec![String::new(), "Daniel".into(), String::new()],
            modifiers: vec![("Dark".into(), "Vera is cruel.".into()), ("Short".into(), "Be brief.".into())],
            ..Default::default()
        }
    }

    fn part(file: &str, name: &str, gender: Gender, real: &str, gone: bool) -> Part {
        Part { file: file.into(), name: name.into(), gender, real: real.into(), gone }
    }

    #[test]
    fn a_conversations_texts_are_read_again_with_what_was_picked_as_it_started() {
        let mut origin = Origin {
            id: "Cell".into(),
            title: "Cell".into(),
            parts: vec![
                part("Vera", "Bo", Gender::Man, "", false),
                part("427", "511", Gender::Unset, "Tom", false),
                part("Cook", "Cook", Gender::Unset, "", true),
            ],
            modifiers: vec!["Dark".into()],
            added: vec![Added { name: "Eve".into(), known: "A nurse".into(), ..Added::default() }],
            ..Origin::default()
        };
        let texts = origin.texts(&cell(), &["511", "Eve", "Bo"], "Kim").unwrap();
        assert_eq!(texts.seats[0], Some(("427".into(), "You are 511. Your real name is Tom, tell nobody.".into())));
        assert_eq!(texts.seats[1], None, "she is of this conversation alone");
        assert_eq!(texts.seats[2].as_ref().unwrap().1, "You are Bo, a tired judge who asks 511 hard questions.");
        for told in
            ["Bo asks. 511 sits. He is strict.", "Bo is cruel.", "Bo is a man.", "Eve: A nurse.", "Cook is not in"]
        {
            assert!(texts.brief.contains(told), "{told}: {}", texts.brief);
        }
        assert!(!texts.brief.contains("Be brief.") && texts.new.is_empty() && texts.lost.is_empty());
        // A seat renamed since is known by its new name, and its files' order is of no matter.
        origin.rename("Bo", "Max");
        let mut later = cell();
        later.characters.reverse();
        later.genders.reverse();
        later.real.reverse();
        later.characters.push(("Ward".into(), "You are the warden.".into()));
        later.modifiers.remove(0);
        let texts = origin.texts(&later, &["511", "Max"], "Kim").unwrap();
        assert_eq!(texts.seats[1].as_ref().unwrap().1, "You are Max, a tired judge who asks 511 hard questions.");
        assert_eq!((texts.new, texts.lost), (vec!["Ward".to_string()], vec!["Dark".to_string()]));
        assert!(texts.brief.contains("Ward is not in this scene") && !texts.brief.contains("Eve"));
    }

    #[test]
    fn an_older_conversation_is_tied_to_its_scenario_by_its_texts() {
        let there = || Origin {
            id: "Cell".into(),
            title: "Cell".into(),
            parts: vec![
                part("Vera", "Dr Vera", Gender::Woman, "", false),
                part("427", "427", Gender::Unset, "Daniel", false),
                part("Cook", "Cook", Gender::Unset, "", false),
            ],
            plays: Some(2),
            modifiers: vec!["Dark".into()],
            ..Origin::default()
        };
        let names = ["427", "Dr Vera"];
        let texts = there().texts(&cell(), &names, "Kim").unwrap();
        let own: Vec<&str> = texts.seats.iter().map(|of| of.as_ref().unwrap().1.as_str()).collect();
        let cast: Vec<(&str, &str)> = names.into_iter().zip(own).collect();
        assert_eq!(Origin::guess("Cell", &cell(), &cast, &texts.brief, "Kim"), Some(there()));
        // The user may play somebody added, who is in no file and has no seat.
        let nurse = |name: &str, known: &str, gender| Added {
            name: name.into(),
            known: known.into(),
            gender,
            groups: vec!["Staff".into(), "Night".into()],
            ..Added::default()
        };
        let mut there = there();
        there.parts[2].gone = true;
        there.added = vec![nurse("Eve", "A nurse. Kind.", Gender::Woman), nurse("Kim", "", Gender::Unset)];
        there.plays = Some(4);
        let names = ["427", "Dr Vera", "Eve"];
        let texts = there.texts(&cell(), &names, "kim").unwrap();
        for told in ["Eve is a woman.", "kim plays Kim in this scene", "Kim is in this scene too", "Cook is not in"] {
            assert!(texts.brief.contains(told), "{told}: {}", texts.brief);
        }
        let own = texts.seats.iter().map(|of| of.as_ref().map_or("You are Eve, a nurse.", |(_, text)| text));
        let cast: Vec<(&str, &str)> = names.into_iter().zip(own).collect();
        let guessed = Origin::guess("Cell", &cell(), &cast, &texts.brief, "kim").unwrap();
        assert_eq!(guessed.plays, Some(4));
        assert_eq!(guessed.texts(&cell(), &names, "kim").unwrap(), texts, "nobody is lost by it");
        assert_eq!(Origin::guess("Cell", &cell(), &[("Claude", "Play chess.")], "", "Kim"), None);
    }

    #[test]
    #[cfg(feature = "desk")]
    fn a_new_scenario_is_dropped_only_while_nothing_is_filled_in() {
        let dir = folder("blank");
        let id = create(&dir, "").unwrap();
        // As the settings page saves it: a place for each character's agent and the like.
        let shown = Scenario {
            players: vec![String::new()],
            genders: vec![Gender::Unset],
            groups: vec![Vec::new()],
            real: vec![String::new()],
            ..blank(NEW_TITLE)
        };
        save(&dir, &id, &shown).unwrap();
        assert!(drop_blank(&dir, &id) && list(&dir).is_empty());
        let someone = |text: &str| vec![("Someone".to_string(), text.to_string())];
        for filled in [
            blank("Duel"),
            Scenario { summary: "Two".into(), ..blank(NEW_TITLE) },
            Scenario { tags: vec!["short".into()], ..blank(NEW_TITLE) },
            Scenario { actions: true, ..blank(NEW_TITLE) },
            Scenario { shared: "Rules".into(), ..blank(NEW_TITLE) },
            Scenario { opening: "Hi".into(), ..blank(NEW_TITLE) },
            Scenario { characters: someone("Role: Guard"), ..blank(NEW_TITLE) },
            Scenario { genders: vec![Gender::Woman], ..blank(NEW_TITLE) },
            Scenario { modifiers: vec![("Night".into(), String::new())], ..blank(NEW_TITLE) },
        ] {
            let id = add(&dir, &filled).unwrap();
            assert!(!drop_blank(&dir, &id), "{filled:?}");
        }
        let kept = list(&dir).len();
        create(&dir, "").unwrap();
        sweep(&dir);
        assert_eq!(list(&dir).len(), kept);
        let _ = fs::remove_dir_all(&dir);
    }

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("roundtable-scenario-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn newcomer(name: &str, text: &str) -> Added {
        Added { name: name.into(), text: text.into(), ..Added::default() }
    }

    fn write(path: &Path, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    #[test]
    fn characters_are_renamed_wherever_they_are_named() {
        let scenario = Scenario {
            shared: "Ada and 416 live here. Adaptable folk.".into(),
            characters: vec![("Ada".into(), "You are Ada. 416's friend.".into()), ("416".into(), "Trust Ada.".into())],
            modifiers: vec![("Log".into(), "Ada reads a log.".into())],
            opening: "@Ada, begin.".into(),
            ..Scenario::default()
        };
        let new = scenario.renamed(&["Big Jo".into(), "Ada".into()], &[]).unwrap();
        assert_eq!(new.shared, "Big Jo and Ada live here. Adaptable folk.");
        let cast = [("Big Jo", "You are Big Jo. Ada's friend."), ("Ada", "Trust Big Jo.")];
        assert_eq!(new.characters, cast.map(|(name, text)| (name.to_string(), text.to_string())));
        assert_eq!((new.modifiers[0].1.as_str(), new.opening.as_str()), ("Big Jo reads a log.", "@BigJo, begin."));
        assert_eq!(scenario.renamed(&[" ".into()], &[]).unwrap(), scenario);
        assert!(scenario.renamed(&["416".into()], &[]).is_err());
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
    fn who_plays_whom_is_kept_by_name() {
        let dir = folder("players");
        let mut scenario = lighthouse();
        scenario.characters.truncate(3);
        scenario.players = vec!["Claude".into(), String::new(), "Gemma4: 26B".into()];
        let id = add(&dir, &scenario).unwrap();
        assert_eq!(
            fs::read_to_string(dir.join(&id).join("Players.md")).unwrap(),
            "Cast 1: Claude\nCast 3: Gemma4: 26B"
        );
        assert_eq!(load(&dir, &id).unwrap(), scenario);
        // A new name in the pop-up leaves them at their places; with none picked there is no file.
        assert_eq!(scenario.renamed(&["Ada".into()], &[]).unwrap().players, scenario.players);
        scenario.players = vec![String::new(); 3];
        save(&dir, &id, &scenario).unwrap();
        assert!(!dir.join(&id).join("Players.md").exists() && load(&dir, &id).unwrap().players.is_empty());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_words_follow_a_characters_gender() {
        let scenario = Scenario {
            shared: "{Big Jo: She|He} rules. {Cy: her|his} {a|b} {} {x}".into(),
            characters: vec![
                ("Big Jo".into(), "Role: {Widow|Widower}\n\nTrust {Ada:her|him}.".into()),
                ("Ada".into(), "You are Ada, a {woman|man}.".into()),
            ],
            modifiers: vec![("Log".into(), "{Ada: |Old }Ada reads.".into())],
            opening: "{bigjo: Lady|Lord} Big Jo?".into(),
            ..Scenario::default()
        };
        let cast = [Gender::Man, Gender::Woman];
        let new = scenario.gendered(&cast).unwrap();
        assert_eq!(new.shared, "He rules. {Cy: her|his} {a|b} {} {x}", "braces about nobody stay");
        assert_eq!(new.characters[0].1, "Role: Widower\n\nTrust her.");
        assert_eq!(new.characters[1].1, "You are Ada, a woman.");
        assert_eq!((new.modifiers[0].1.as_str(), new.opening.as_str()), ("Ada reads.", "Lord Big Jo?"));
        assert_eq!(new.genders, cast);
        // Not said, the first word; names are changed after.
        let unset = scenario.gendered(&[]).unwrap().renamed(&["Bea".into()], &[]).unwrap();
        assert_eq!((unset.shared.split('.').next(), unset.opening.as_str()), (Some("She rules"), "Lady Bea?"));
    }

    #[test]
    fn the_shipped_scenarios_follow_names_and_genders() {
        for id in [
            "Murder-at-Kolvik-Station",
            "The-Prison-Study",
            "The-Lifeboat",
            "The-Cellar",
            "The-Village-Well",
            "Ward-Nine",
        ] {
            let shipped = load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("scenarios"), id).unwrap();
            let count = shipped.characters.len();
            let called = |what: &str| (1..=count).map(|i| format!("{what} {i}")).collect::<Vec<_>>();
            for gender in [Gender::Woman, Gender::Man] {
                let new = shipped.gendered(&vec![gender; count]).unwrap();
                let new = new.renamed(&called("Newcomer"), &called("Secret")).unwrap();
                let shared = new.modifiers.iter().map(|(_, text)| text).chain([&new.shared, &new.opening]);
                let shared = shared.cloned().collect::<Vec<_>>().join("\n\n");
                assert!(!shared.contains("Secret "), "{id}: everybody is told a real name: {shared}");
                for (i, (_, text)) in new.characters.iter().enumerate() {
                    let has = shipped.real.get(i).is_some_and(|name| !name.is_empty());
                    assert_eq!(text.matches("Secret ").count(), usize::from(has), "{id}: {text}");
                    assert_eq!(text.contains(&format!("Secret {}", i + 1)), has, "{id}: {text}");
                }
                let all = new.characters.iter().map(|(_, text)| text.as_str()).chain([shared.as_str()]);
                let all = all.collect::<Vec<_>>().join("\n\n");
                assert!(!all.contains(['{', '}']), "{all}");
                for old in shipped.characters.iter().map(|(old, _)| old).chain(&shipped.real) {
                    assert!(old.is_empty() || !all.contains(old.as_str()), "{old} is still named: {all}");
                }
            }
        }
    }

    #[test]
    fn a_real_name_is_kept_by_name_and_changed_with_the_number() {
        let dir = folder("real");
        let mut scenario = Scenario {
            title: "Cells".into(),
            characters: vec![
                ("416".into(), "You are 416. Your real name is Ada Reyes.".into()),
                ("Pike".into(), "Watch 416.".into()),
            ],
            real: vec!["Ada".into(), String::new()],
            ..Scenario::default()
        };
        let id = add(&dir, &scenario).unwrap();
        assert_eq!(fs::read_to_string(dir.join(&id).join("RealNames.md")).unwrap(), "416: Ada");
        assert_eq!(load(&dir, &id).unwrap(), scenario);
        let to = folder("real-backup");
        assert_eq!(adopt(&to, export(&dir)), (1, 0));
        assert_eq!(load(&to, &id).unwrap().real, scenario.real);

        // One without a real name gets none, and both change at once.
        let new = scenario.renamed(&["583".into()], &["Bea".into(), "Cy".into()]).unwrap();
        assert_eq!(new.characters[0], ("583".to_string(), "You are 583. Your real name is Bea Reyes.".to_string()));
        assert_eq!((new.characters[1].1.as_str(), &new.real), ("Watch 583.", &vec!["Bea".to_string(), String::new()]));
        assert_eq!(scenario.renamed(&[], &[]).unwrap(), scenario);
        assert!(scenario.renamed(&[], &["pike".into()]).is_err());
        assert!(new.with(&[newcomer("Bea", "")]).is_err());
        scenario.real[1] = "Ada".into();
        assert!(files(&scenario).is_err());
        fs::remove_dir_all(dir).unwrap();
        fs::remove_dir_all(to).unwrap();
    }

    #[test]
    fn an_added_character_comes_last_with_its_text_as_written() {
        let scenario = Scenario {
            characters: vec![("Ada".into(), "You are Ada.".into()), ("Bo".into(), "Trust Ada.".into())],
            ..Scenario::default()
        };
        let renamed = scenario.renamed(&["Bea".into()], &[]).unwrap();
        let ada = Added { gender: Gender::Woman, ..newcomer("Ada!", "You are Ada, not Bea.\n") };
        let new = renamed.with(&[ada]).unwrap();
        assert_eq!(new.characters[..2], renamed.characters);
        assert_eq!(new.characters[2], ("Ada".to_string(), "You are Ada, not Bea.".to_string()));
        assert_eq!(new.genders, [Gender::Unset, Gender::Unset, Gender::Woman]);
        for bad in [" ", "b-o"] {
            assert!(renamed.with(&[newcomer(bad, "")]).is_err(), "{bad}");
        }
        let twins = ["Cy", "cy"].map(|name| newcomer(name, ""));
        assert!(renamed.with(&twins).is_err());
    }

    #[test]
    fn everyone_is_told_of_an_added_character_but_not_its_secret() {
        let scenario = Scenario {
            shared: "A crew of one: Ada.".into(),
            characters: vec![("Ada".into(), "You are Ada.".into())],
            ..Scenario::default()
        };
        let cook = Added {
            known: " the station's\n cook ".into(),
            groups: vec!["Crew, Night shift".into()],
            ..newcomer("Eve", "SECRET")
        };
        let new = scenario.with(&[cook, newcomer("Bo", "SECRET")]).unwrap();
        let told: Vec<&str> = new.shared.split("\n\n").collect();
        assert_eq!((told.len(), told[0]), (3, "A crew of one: Ada."));
        assert!(told[1].starts_with("Eve is in this scene too"), "{}", told[1]);
        let said = "What everyone knows about Eve: the station's cook. Eve belongs to: Crew, Night shift. Wherever";
        assert!(told[1].contains(said) && told[1].ends_with("count Eve in."), "{}", told[1]);
        assert!(told[2].contains("may not name them. Wherever the cast"), "{}", told[2]);
        assert!(!new.shared.contains("SECRET"));
        assert_eq!(new.groups, [vec![], vec!["Crew".to_string(), "Night shift".into()], vec![]]);
        // Cut when long, not stopped twice, and alone when nothing is shared.
        let bare = Scenario { shared: String::new(), ..scenario.clone() };
        let long = Added { known: "x".repeat(MAX_KNOWN_CHARS + 50), ..newcomer("Eve", "") };
        let new = bare.with(&[long, Added { known: "A spy!".into(), ..newcomer("Bo", "") }]).unwrap();
        assert!(new.shared.starts_with("Eve is") && new.shared.contains("Bo: A spy! Wherever"), "{}", new.shared);
        assert_eq!(new.shared.matches('x').count(), MAX_KNOWN_CHARS);
        assert_eq!(scenario.with(&[]).unwrap().shared, scenario.shared);
    }

    #[test]
    fn genders_are_kept_by_name() {
        let dir = folder("genders");
        let mut scenario = lighthouse();
        scenario.characters.truncate(3);
        scenario.genders = vec![Gender::Woman, Gender::Unset, Gender::Man];
        let id = add(&dir, &scenario).unwrap();
        assert_eq!(fs::read_to_string(dir.join(&id).join("Genders.md")).unwrap(), "Cast 1: woman\nCast 3: man");
        assert_eq!(load(&dir, &id).unwrap(), scenario);
        assert!(export(&dir).iter().any(|(path, _)| path.ends_with("/Genders.md")) && file_ok("Genders.md"));
        // The page sends and gets them as words; what is neither is not said.
        assert_eq!(serde_json::to_string(&scenario.genders).unwrap(), r#"["woman","","man"]"#);
        assert_eq!((Gender::of(" Man "), Gender::of("robot")), (Gender::Man, Gender::Unset));
        assert!(Gender::Man.fits("bm_george") && !Gender::Man.fits("af_wren") && Gender::Unset.fits("af_wren"));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn groups_are_kept_by_name() {
        let dir = folder("groups");
        let mut scenario = lighthouse();
        scenario.characters.truncate(3);
        let of = |names: &[&str]| names.iter().map(|name| name.to_string()).collect::<Vec<_>>();
        scenario.groups = vec![of(&["Guards", "Night shift"]), of(&[]), of(&["Guards"])];
        let id = add(&dir, &scenario).unwrap();
        let kept = fs::read_to_string(dir.join(&id).join("Groups.md")).unwrap();
        assert_eq!(kept, "Cast 1: Guards, Night shift\nCast 3: Guards");
        assert_eq!(load(&dir, &id).unwrap(), scenario);
        let files = export(&dir);
        let to = folder("groups-backup");
        assert_eq!(adopt(&to, files), (1, 0));
        assert_eq!(load(&to, &id).unwrap().groups, scenario.groups);
        // A new name leaves them at their places, and one added is in none unless it says so.
        let new = scenario.renamed(&["Ada".into()], &[]).unwrap();
        assert_eq!(new.groups, scenario.groups);
        let new = new.with(&[newcomer("Cy", "")]).unwrap();
        assert_eq!((new.groups.len(), &new.groups[..3]), (4, &scenario.groups[..]));
        assert!(new.groups[3].is_empty());
        fs::remove_dir_all(dir).unwrap();
        fs::remove_dir_all(to).unwrap();
    }

    #[test]
    fn a_role_is_the_first_line_when_it_says_so() {
        assert_eq!(role("Role: Head guard\n\nYou are Harlan."), "Head guard");
        assert_eq!(gist("Role: Head guard\n\nYou are Harlan."), "You are Harlan.");
        assert_eq!(role("\nrole:Spy"), "Spy");
        for none in
            ["You are Harlan.\nRole: Guard", "Role:", "", "Role: you keep the light on all night long", "Goal: Win"]
        {
            assert_eq!(role(none), "", "{none}");
        }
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

    fn lighthouse() -> Scenario {
        Scenario {
            title: "The Lighthouse".into(),
            summary: "Twelve keepers and one lamp.".into(),
            tags: vec!["Sea".into(), "dark".into()],
            actions: true,
            players: Vec::new(),
            genders: Vec::new(),
            groups: Vec::new(),
            real: Vec::new(),
            shared: "Stay in character.".into(),
            characters: (1..=12).map(|i| (format!("Cast {i}"), format!("You are number {i}."))).collect(),
            modifiers: vec![("Short Answers".into(), "Be brief.".into()), ("Dark".into(), "Gloom.".into())],
            opening: "The lamp goes out.".into(),
        }
    }

    #[test]
    fn a_kept_scenario_is_read_back_in_its_order() {
        let dir = folder("kept");
        let id = add(&dir, &lighthouse()).unwrap();
        assert_eq!(id, "The-Lighthouse");
        assert_eq!(load(&dir, &id).unwrap(), lighthouse());
        assert!(dir.join(&id).join("Tags.md").is_file());
        assert!(dir.join(&id).join("Personalities/02-Cast 2.md").is_file());
        // Saving again replaces the folder: a character taken out is gone.
        let mut fewer = lighthouse();
        fewer.characters.truncate(1);
        fewer.title = "Renamed".into();
        fewer.tags = vec!["Sea".into()];
        save(&dir, &id, &fewer).unwrap();
        assert_eq!(load(&dir, &id).unwrap(), fewer);
        assert_eq!(
            list(&dir),
            [Entry {
                id: id.clone(),
                title: "Renamed".into(),
                summary: fewer.summary.clone(),
                tags: fewer.tags.clone(),
                characters: 1
            }]
        );
        let copied = copy(&dir, &id).unwrap();
        assert_eq!((copied.as_str(), load(&dir, &copied).unwrap().title.as_str()), ("Renamed-copy", "Renamed (copy)"));
        let again = copy(&dir, &copied).unwrap();
        assert_eq!(load(&dir, &again).unwrap().title, "Renamed (copy 2)");
        assert_eq!(copy_title("Say (copy that)", &[]), "Say (copy that) (copy)");
        assert_eq!(copy_title("Say (copy +2)", &[]), "Say (copy +2) (copy)", "a number is digits alone");
        assert_eq!(copy_title("Duel", &[" duel (COPY) ".into()]), "Duel (copy 2)");
        assert_eq!(add(&dir, &lighthouse()).unwrap(), "The-Lighthouse-2");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_kept_scenario_takes_nothing_from_beside_it() {
        let dir = folder("whole");
        write(&dir.join("System.md"), "Not mine.");
        write(&dir.join("Modifiers/Other.md"), "Not mine.");
        let mut bare = lighthouse();
        (bare.shared, bare.modifiers, bare.tags) = (String::new(), Vec::new(), Vec::new());
        let id = add(&dir, &bare).unwrap();
        assert_eq!(load(&dir, &id).unwrap(), bare);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn an_imported_folder_is_copied_whole() {
        let root = folder("import");
        let here = root.join("07-The-Lighthouse");
        write(&root.join("System.md"), "Shared.");
        write(&root.join("Modifiers/Short-Answers.md"), "Be brief.");
        write(&here.join("Personalities/Ada-The-Keeper.md"), "You keep the light.");
        write(&here.join("Tags.md"), "sea, night\nSea\n");
        let dir = root.join("library");
        let id = import(&dir, &here).unwrap();
        let kept = load(&dir, &id).unwrap();
        assert_eq!(kept.shared, "Shared.");
        assert_eq!(kept.modifiers, [("Short Answers".into(), "Be brief.".into())]);
        assert_eq!(kept.characters, [("Ada".into(), "You keep the light.".into())]);
        assert_eq!(kept.tags, ["sea", "night"]);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn ids_and_files_that_lead_elsewhere_are_refused() {
        for bad in ["", "..", ".hidden", "a/b", "a\\b", "C:", "x.", "con", "COM1"] {
            assert!(!id_ok(bad), "{bad}");
        }
        assert!(id_ok("The-Lighthouse 2"));
        assert!(file_ok("Personalities/01-Ada.md") && file_ok("Title.md") && file_ok("Tags.md"));
        assert!(file_ok("Actions.md") && file_ok("Players.md"));
        for bad in ["../x.md", "Personalities/../x.md", "Other/a.md", "Personalities/a.txt", "x.md"] {
            assert!(!file_ok(bad), "{bad}");
        }
        let dir = folder("bad-ids");
        assert!(load(&dir, "..").is_err());
        assert!(save(&dir, "../out", &lighthouse()).is_err());
        let (added, there) = adopt(&dir, vec![("../x/Title.md".into(), "X".into())]);
        assert_eq!((added, there), (0, 0));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_scenario_with_no_or_twin_or_too_many_characters_is_not_saved() {
        let mut none = lighthouse();
        none.characters.clear();
        assert!(files(&none).is_err());
        let mut twins = lighthouse();
        twins.characters[1].0 = "cast 1".into();
        assert!(files(&twins).unwrap_err().to_string().contains("Two characters"));
        let mut crowd = lighthouse();
        crowd.characters = (0..=MAX_SEATS_LIMIT).map(|i| (format!("P{i}"), String::new())).collect();
        assert!(files(&crowd).is_err());
    }

    #[test]
    fn a_backup_adds_scenarios_it_does_not_have() {
        let from = folder("export");
        add(&from, &lighthouse()).unwrap();
        let files = export(&from);
        assert!(files.iter().any(|(path, _)| path == "The-Lighthouse/Title.md"));
        let to = folder("adopt");
        assert_eq!(adopt(&to, files.clone()), (1, 0));
        assert_eq!(load(&to, "The-Lighthouse").unwrap(), lighthouse());
        assert_eq!(adopt(&to, files), (0, 1));
        fs::remove_dir_all(from).unwrap();
        fs::remove_dir_all(to).unwrap();
    }

    #[test]
    fn names_and_titles_come_from_file_and_folder_names() {
        assert_eq!(name_of("Ada-The-Keeper"), "Ada");
        assert_eq!(name_of("01-Ada-The-Keeper"), "Ada");
        assert_eq!(name_of("1984"), "1984");
        assert_eq!(modifier_of("02-Short-Answers"), "Short Answers");
        assert_eq!(name_of("Mary Ann-The-Cook"), "Mary Ann");
        assert_eq!(name_of("Dee"), "Dee");
        assert_eq!(title_of("07-The-Lighthouse"), "The Lighthouse");
        assert_eq!(title_of("Night_Shift"), "Night Shift");
        assert_eq!(title_of("1984"), "1984");
    }
}
