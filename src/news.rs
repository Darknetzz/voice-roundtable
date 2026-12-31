//! What there is to tell of a conversation nobody is looking at: seats that answered, work that waits
//! for the user, work that ended. Pure: the engine shows it each conversation as it stands, once a round.

use crate::engine::Key;
use crate::turns::{HUMAN, Job, Line, Speaker, Who};

/// Something that happened in a conversation, for a notification.
#[derive(Clone, Debug, PartialEq)]
pub struct News {
    pub key: Key,
    /// The conversation's file, to find it by once it is closed.
    pub id: Option<u64>,
    pub title: String,
    pub what: What,
}

#[derive(Clone, Debug, PartialEq)]
pub enum What {
    /// Everybody who was to answer has: those who did, once each.
    Replied(Vec<Who>),
    /// A reminder went off, and nobody told of it.
    Due,
    /// Nobody did, since this one failed.
    Silent(Who),
    /// Work for this project waits for the user to let it run.
    Waits(Who, String),
    /// A command in this project waits for the user to let it run.
    Asks(Who, String),
    /// Work in this project ended, well or not.
    Worked(String, bool),
}

impl What {
    /// Who and what, but nothing of what was said: it may be shown on a locked screen.
    pub fn told(&self) -> String {
        match self {
            What::Replied(who) => {
                let names: Vec<&str> = who.iter().map(|who| who.name()).collect();
                match names.split_last() {
                    Some((last, rest)) if !rest.is_empty() => format!("{} and {last} replied", rest.join(", ")),
                    _ => format!("{} replied", names.concat()),
                }
            }
            What::Due => "A reminder is due".into(),
            What::Silent(who) => format!("{} could not reply", who.name()),
            What::Waits(who, project) => format!("{} has work for {project}, waiting for you to run it", who.name()),
            What::Asks(who, project) => format!("{} asks to run a command in {project}", who.name()),
            What::Worked(project, true) => format!("The work in {project} is done"),
            What::Worked(project, false) => format!("The work in {project} failed"),
        }
    }
}

/// How far a conversation has been told of.
#[derive(Default)]
pub struct Told {
    edition: u64,
    /// The lines before this one have been.
    lines: usize,
    jobs: Vec<(usize, Job)>,
}

impl Told {
    /// All of a conversation as it is now.
    pub fn all(lines: &[Line], queued: &[usize], edition: u64) -> Told {
        Told { edition, lines: lines.len(), jobs: jobs(lines, queued) }
    }

    /// What is new since the last time, the most pressing of it alone. Replies are told of once the
    /// floor is `free`, all at once.
    pub fn news(&mut self, lines: &[Line], queued: &[usize], edition: u64, free: bool) -> Option<What> {
        // A line was taken out or changed: places are not what they were.
        if edition != self.edition || lines.len() < self.lines {
            *self = Told::all(lines, queued, edition);
            return None;
        }
        let now = jobs(lines, queued);
        let project = |at: usize| lines[at].project.clone().unwrap_or_default();
        let before = |at: usize| self.jobs.iter().find(|(was, _)| *was == at).map(|(_, job)| *job);
        let changed = now.iter().rev().filter(|(at, job)| before(*at) != Some(*job));
        let mut worked = None;
        let mut waits = None;
        for (at, job) in changed {
            match (job, lines[*at].speaker) {
                (Job::Asked, Speaker::Task { by, .. }) if by != HUMAN => waits = Some(What::Waits(by, project(*at))),
                (Job::Asked, Speaker::Command { by, .. }) => waits = Some(What::Asks(by, project(*at))),
                // Who asked for it tells what came of it.
                (_, Speaker::Command { .. }) => {}
                (Job::Done | Job::Failed, _) => worked = Some(What::Worked(project(*at), *job == Job::Done)),
                _ => {}
            }
        }
        self.jobs = now;
        let replied = if free { replied(&lines[std::mem::replace(&mut self.lines, lines.len())..]) } else { None };
        waits.or(worked).or(replied)
    }
}

/// The tasks and commands, but for those that run by themselves once it is their turn (`queued`): they wait for nobody.
fn jobs(lines: &[Line], queued: &[usize]) -> Vec<(usize, Job)> {
    let job = |(at, line): (usize, &Line)| match line.speaker {
        Speaker::Task { job, .. } | Speaker::Command { job, .. } if !queued.contains(&at) => Some((at, job)),
        _ => None,
    };
    lines.iter().enumerate().filter_map(job).collect()
}

fn replied(lines: &[Line]) -> Option<What> {
    let (mut who, mut failed, mut due) = (Vec::new(), None, false);
    for line in lines {
        match line.speaker {
            Speaker::Model(from) | Speaker::Vote(from) if !who.contains(&from) => who.push(from),
            Speaker::Aside { from, to } if from != HUMAN && to == HUMAN && !who.contains(&from) => who.push(from),
            Speaker::Failed(from) => failed = Some(from),
            Speaker::Due { .. } => due = true,
            _ => {}
        }
    }
    match who.is_empty() {
        true if due => Some(What::Due),
        true => failed.map(What::Silent),
        false => Some(What::Replied(who)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(speaker: Speaker) -> Line {
        Line {
            speaker,
            text: "secret words".into(),
            to: None,
            at: None,
            project: Some("app".into()),
            files: Vec::new(),
            thought: String::new(),
            deed: crate::turns::Deed::Said,
            usage: None,
            held: None,
            by: String::new(),
            edited: false,
            reactions: Vec::new(),
            readers: Vec::new(),
        }
    }

    fn who(name: &str) -> Who {
        Who::new(name)
    }

    #[test]
    fn replies_are_told_of_once_when_the_floor_is_free() {
        let (claude, gpt) = (who("Claude"), who("GPT"));
        let mut lines = vec![line(Speaker::Human), line(Speaker::Model(claude))];
        let mut told = Told::all(&lines, &[], 0);
        assert_eq!(told.news(&lines, &[], 0, true), None, "what was there already is no news");
        lines.extend([Speaker::Human, Speaker::Model(claude)].map(line));
        assert_eq!(told.news(&lines, &[], 0, false), None);
        lines.extend([Speaker::Model(gpt), Speaker::Model(claude)].map(line));
        let news = told.news(&lines, &[], 0, true).unwrap();
        assert_eq!(news, What::Replied(vec![claude, gpt]));
        assert_eq!(news.told(), "Claude and GPT replied");
        assert_eq!(told.news(&lines, &[], 0, true), None);
    }

    #[test]
    fn only_what_is_for_the_user_is_told_of() {
        let (claude, gpt) = (who("Claude"), who("GPT"));
        let mut lines = Vec::new();
        let mut told = Told::all(&lines, &[], 0);
        lines.extend([Speaker::Human, Speaker::Aside { from: claude, to: gpt }].map(line));
        assert_eq!(told.news(&lines, &[], 0, true), None);
        lines.push(line(Speaker::Aside { from: gpt, to: HUMAN }));
        assert_eq!(told.news(&lines, &[], 0, true), Some(What::Replied(vec![gpt])));
        lines.push(line(Speaker::Failed(gpt)));
        assert_eq!(told.news(&lines, &[], 0, true), Some(What::Silent(gpt)));
    }

    #[test]
    fn work_is_told_of_when_it_waits_and_when_it_ends() {
        let claude = who("Claude");
        let mut lines = Vec::new();
        let mut told = Told::all(&lines, &[], 0);
        let task = |by, job| line(Speaker::Task { by, job });
        lines.extend([line(Speaker::Model(claude)), task(claude, Job::Asked)]);
        assert_eq!(told.news(&lines, &[], 0, true), Some(What::Waits(claude, "app".into())));
        lines[1] = task(claude, Job::Running);
        assert_eq!(told.news(&lines, &[], 0, true), None);
        lines[1] = task(claude, Job::Failed);
        assert_eq!(told.news(&lines, &[], 0, true), Some(What::Worked("app".into(), false)));
        lines.push(task(claude, Job::Asked));
        told.news(&lines, &[], 0, true);
        lines[2] = task(claude, Job::Dropped);
        assert_eq!(told.news(&lines, &[], 0, true), None, "the user did that");
        lines.push(task(HUMAN, Job::Asked));
        assert_eq!(told.news(&lines, &[], 0, true), None);
    }

    #[test]
    fn work_that_runs_by_itself_waits_for_nobody() {
        let task = |job| line(Speaker::Task { by: who("Claude"), job });
        let mut lines = Vec::new();
        let mut told = Told::all(&lines, &[], 0);
        lines.push(task(Job::Asked));
        assert_eq!(told.news(&lines, &[0], 0, true), None);
        let waits = Some(What::Waits(who("Claude"), "app".into()));
        assert_eq!(told.news(&lines, &[], 0, true), waits, "until it is not to run by itself after all");
        lines.push(task(Job::Asked));
        assert_eq!(told.news(&lines, &[1], 0, true), None);
        lines[1] = task(Job::Running);
        assert_eq!(told.news(&lines, &[], 0, true), None);
        lines[1] = task(Job::Done);
        assert_eq!(told.news(&lines, &[], 0, true), Some(What::Worked("app".into(), true)));
    }

    #[test]
    fn a_line_taken_out_is_no_news() {
        let claude = who("Claude");
        let mut lines = vec![line(Speaker::Human), line(Speaker::Task { by: claude, job: Job::Done })];
        let mut told = Told::all(&lines, &[], 0);
        lines.remove(0);
        assert_eq!(told.news(&lines, &[], 1, true), None);
        lines.push(line(Speaker::Model(claude)));
        assert_eq!(told.news(&lines, &[], 1, true), Some(What::Replied(vec![claude])));
    }
}
