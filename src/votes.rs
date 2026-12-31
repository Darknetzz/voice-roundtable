//! A vote (`/vote`): a question every seat answers before it is shown what the others chose, and the count. Pure:
//! `turns.rs` asks them one after the other and holds the ballots back until all are in.

use crate::turns::{Took, Who};
use std::collections::VecDeque;

const MAX_OPTIONS: usize = 10;
const MAX_OPTION_CHARS: usize = 80;
const MAX_WHY_CHARS: usize = 600;

/// A vote going on.
#[derive(Clone, Debug)]
pub struct Poll {
    pub question: String,
    /// What there is to choose from; none for whatever they come up with.
    pub options: Vec<String>,
    /// Who has still to vote.
    pub left: VecDeque<Who>,
    pub ballots: Vec<Ballot>,
}

#[derive(Clone, Debug)]
pub struct Ballot {
    pub by: Who,
    pub choice: String,
    pub why: String,
    pub thought: String,
    pub took: Took,
}

/// `Where to eat? | pizza | sushi`: the question and its options, if it names any.
pub fn read(text: &str) -> Result<(String, Vec<String>), &'static str> {
    let mut parts = text.split('|').map(str::trim);
    let question = parts.next().unwrap_or_default().to_string();
    let mut options: Vec<String> = Vec::new();
    for option in parts.filter(|option| !option.is_empty()) {
        if !options.iter().any(|had| key(had) == key(option)) {
            options.push(option.chars().take(MAX_OPTION_CHARS).collect());
        }
    }
    match (question.is_empty(), options.len()) {
        (true, _) => Err("Write what to vote on: /vote Where to eat? | pizza | sushi"),
        (_, 1) => Err("A vote takes two choices or more, or none for an open question"),
        (_, n) if n > MAX_OPTIONS => Err("A vote takes 10 choices at most"),
        _ => Ok((question, options)),
    }
}

/// What two ways to write the same choice have in common.
fn key(choice: &str) -> String {
    let letters: String = choice.chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect();
    let words = letters.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    // One of signs alone, such as + and -.
    if words.is_empty() { choice.trim().to_string() } else { words }
}

/// A seat's reply read as its vote: the first line is the choice, the rest why. Its choice is one of the options
/// where it can only mean that one. None for an empty reply.
pub fn ballot(text: &str, options: &[String]) -> Option<(String, String)> {
    let text = text.trim();
    let (first, why) = text.split_once('\n').unwrap_or((text, ""));
    let bare = |text: &str| text.trim_matches(|c: char| c.is_whitespace() || "*_`\"'“”.:#".contains(c)).to_string();
    let mut first = bare(first);
    for lead in ["my vote:", "vote:", "choice:", "i vote for ", "i vote "] {
        if first.get(..lead.len()).is_some_and(|start| start.eq_ignore_ascii_case(lead)) {
            first = bare(&first[lead.len()..]);
        }
    }
    let said = format!(" {} ", key(&first));
    let named = |option: &&String| said.contains(&format!(" {} ", key(option)));
    // The whole of it counts before a part, and the longest before one it holds: "red wine" is not "red".
    let whole = options.iter().find(|option| key(option) == key(&first));
    let held = || {
        let mut named: Vec<&String> = options.iter().filter(named).collect();
        named.sort_by_key(|option| std::cmp::Reverse(key(option).len()));
        let longest = key(named.first()?);
        named.iter().all(|option| longest.contains(&key(option))).then(|| named[0])
    };
    let (choice, mut why) = match whole.or_else(held) {
        Some(option) if key(option) == key(&first) => (option.clone(), why.trim().to_string()),
        // It wrote all on one line: that says why.
        Some(option) => (option.clone(), format!("{first} {}", why.trim()).trim().to_string()),
        None => (first.chars().take(MAX_OPTION_CHARS).collect(), why.trim().to_string()),
    };
    if whole.is_none() && options.is_empty() && first.chars().count() > MAX_OPTION_CHARS {
        why = text.to_string();
    }
    let why: String = why.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(MAX_WHY_CHARS).collect();
    (!choice.is_empty()).then_some((choice, why))
}

/// The count, most votes first: `pizza 2 (Ada, Bo), sushi 1 (Cy), tacos 0`.
pub fn count(options: &[String], ballots: &[Ballot]) -> String {
    let mut counts: Vec<(&str, Vec<&str>)> = options.iter().map(|option| (&option[..], Vec::new())).collect();
    for ballot in ballots {
        match counts.iter_mut().find(|(choice, _)| key(choice) == key(&ballot.choice)) {
            Some((_, by)) => by.push(ballot.by.name()),
            None => counts.push((&ballot.choice, vec![ballot.by.name()])),
        }
    }
    counts.sort_by_key(|(_, by)| std::cmp::Reverse(by.len()));
    let one = |(choice, by): &(&str, Vec<&str>)| match by.len() {
        0 => format!("{choice} 0"),
        n => format!("{choice} {n} ({})", by.join(", ")),
    };
    counts.iter().map(one).collect::<Vec<_>>().join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options(all: &[&str]) -> Vec<String> {
        all.iter().map(|one| one.to_string()).collect()
    }

    #[test]
    fn a_question_is_read_with_or_without_choices() {
        assert_eq!(read(" Where to eat? "), Ok(("Where to eat?".into(), Vec::new())));
        assert_eq!(read("Where? | pizza | Sushi || pizza."), Ok(("Where?".into(), options(&["pizza", "Sushi"]))));
        assert!(read("").is_err() && read("| a | b").is_err() && read("Which? | a").is_err());
        assert!(read(&format!("Which?{}", (0..11).map(|n| format!("|{n}")).collect::<String>())).is_err());
    }

    #[test]
    fn a_ballot_is_the_choice_it_can_only_mean() {
        let food = options(&["pizza", "sushi", "sushi to go"]);
        let of = |text: &str| ballot(text, &food).unwrap();
        assert_eq!(of("**Pizza.**\nIt is quick,\nand cheap."), ("pizza".into(), "It is quick, and cheap.".into()));
        assert_eq!(of("My vote: sushi"), ("sushi".into(), String::new()));
        assert_eq!(of("Sushi to go!"), ("sushi to go".into(), String::new()));
        assert_eq!(of("I'd take pizza, it is quick"), ("pizza".into(), "I'd take pizza, it is quick".into()));
        assert_eq!(of("Pizza over sushi").0, "Pizza over sushi", "two are named: it is left as it is");
        assert_eq!(of("Tacos\nbetter"), ("Tacos".into(), "better".into()));
        assert_eq!(ballot(" \n", &food), None);
        assert_eq!(ballot("Go home", &[]), Some(("Go home".into(), String::new())));
        let long = "word ".repeat(40);
        let (choice, why) = ballot(&long, &[]).unwrap();
        assert!(choice.chars().count() <= MAX_OPTION_CHARS && why.len() > 100);
    }

    #[test]
    fn the_count_puts_the_most_first_and_names_who() {
        let one = |by: &str, choice: &str| Ballot {
            by: Who::new(by),
            choice: choice.into(),
            why: String::new(),
            thought: String::new(),
            took: Took::default(),
        };
        let ballots = [one("Ada", "sushi"), one("Bo", "pizza"), one("Cy", "Pizza"), one("Di", "tacos")];
        let all = options(&["soup", "sushi", "pizza"]);
        assert_eq!(count(&all, &ballots), "pizza 2 (Bo, Cy), sushi 1 (Ada), tacos 1 (Di), soup 0");
        assert_eq!(count(&[], &ballots[..1]), "sushi 1 (Ada)");
    }
}
