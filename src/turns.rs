//! Turn-taking rules. A pure state machine: no audio, no processes, no clocks.
//!
//! The rest of the app feeds it events (`heard`, `replied`, `spoken`, `failed`, `cut`)
//! and carries out the `Action`s it returns. Every rule the call depends on lives here:
//! who answers, in what order, and when control goes back to Kriss.

use regex::Regex;
use std::collections::VecDeque;
use std::sync::LazyLock;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Who {
    Claude,
    Gpt,
}

impl Who {
    pub fn name(self) -> &'static str {
        match self {
            Who::Claude => "Claude",
            Who::Gpt => "GPT",
        }
    }

    pub fn other(self) -> Who {
        match self {
            Who::Claude => Who::Gpt,
            Who::Gpt => Who::Claude,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Speaker {
    Kriss,
    Model(Who),
    /// App messages such as errors. Shown in the window, never sent to the models.
    Note,
}

#[derive(Clone, Debug)]
pub struct Line {
    pub speaker: Speaker,
    pub text: String,
}

#[derive(Debug, PartialEq)]
pub enum Action {
    /// Drop whatever request or speech is in flight.
    Silence,
    /// Ask this model for its next reply. `solo` means Kriss addressed only this model.
    Ask {
        id: u64,
        who: Who,
        solo: bool,
    },
    Speak {
        id: u64,
        who: Who,
        text: String,
    },
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Phase {
    Idle,
    Thinking(Who),
    Speaking(Who),
}

struct Current {
    id: u64,
    who: Who,
    speaking: bool,
    hands_to: Option<Who>,
}

pub struct Turns {
    pub lines: Vec<Line>,
    /// Most model replies allowed after one thing Kriss says.
    pub cap: u32,
    left: u32,
    queue: VecDeque<Who>,
    solo: bool,
    current: Option<Current>,
    next_id: u64,
    opener: Who,
    capped: bool,
}

const MAX_PROMPT_LINES: usize = 40;
const MAX_PROMPT_CHARS: usize = 12_000;
const MAX_INPUT_CHARS: usize = 2_000;
const MAX_REPLY_CHARS: usize = 1_200;

impl Turns {
    pub fn new(cap: u32) -> Self {
        Turns {
            lines: Vec::new(),
            cap: cap.max(1),
            left: 0,
            queue: VecDeque::new(),
            solo: false,
            current: None,
            next_id: 1,
            opener: Who::Claude,
            capped: false,
        }
    }

    pub fn phase(&self) -> Phase {
        match &self.current {
            None => Phase::Idle,
            Some(c) if c.speaking => Phase::Speaking(c.who),
            Some(c) => Phase::Thinking(c.who),
        }
    }

    /// True when the last exchange ended because the reply cap ran out.
    pub fn capped(&self) -> bool {
        self.capped
    }

    /// Kriss said or typed something. This is the only place the reply budget is refilled.
    pub fn heard(&mut self, text: &str) -> Vec<Action> {
        let text: String = squash(text).chars().take(MAX_INPUT_CHARS).collect();
        if text.is_empty() {
            return Vec::new();
        }
        // A pause mid-sentence arrives as two pieces. If the second lands while the first is
        // still being answered and names nobody, it inherits who the first was addressed to.
        let continues = matches!(self.phase(), Phase::Thinking(_))
            && self.lines.last().is_some_and(|l| l.speaker == Speaker::Kriss);
        let mut out = self.cut();
        let mut to = addressed(&text);
        if to == Addressed::Nobody && continues {
            let earlier = &self.lines.last().unwrap().text;
            to = addressed(&format!("{earlier} {text}"));
        }
        self.lines.push(Line { speaker: Speaker::Kriss, text });

        match to {
            Addressed::One(who) => {
                self.queue = VecDeque::from([who]);
                self.solo = true;
            }
            Addressed::Both(first) => {
                self.queue = VecDeque::from([first, first.other()]);
                self.solo = false;
            }
            Addressed::Nobody => {
                self.queue = VecDeque::from([self.opener, self.opener.other()]);
                self.opener = self.opener.other();
                self.solo = false;
            }
        }
        self.left = self.cap;
        self.capped = false;
        out.extend(self.next());
        out
    }

    /// A model's reply arrived.
    pub fn replied(&mut self, id: u64, raw: &str) -> Vec<Action> {
        let Some(cur) = self.current.as_mut().filter(|c| c.id == id && !c.speaking) else {
            return Vec::new();
        };
        let (text, hands_to) = parse_reply(raw, cur.who);
        if text.is_empty() {
            return self.failed(id, "empty reply");
        }
        cur.speaking = true;
        cur.hands_to = hands_to;
        let who = cur.who;
        self.left = self.left.saturating_sub(1);
        self.lines.push(Line { speaker: Speaker::Model(who), text: text.clone() });
        vec![Action::Speak { id, who, text }]
    }

    /// The reply finished playing.
    pub fn spoken(&mut self, id: u64) -> Vec<Action> {
        let Some(cur) = self.current.take_if(|c| c.id == id && c.speaking) else {
            return Vec::new();
        };
        if !self.solo
            && let Some(to) = cur.hands_to
            && to != cur.who
            && self.queue.front() != Some(&to)
        {
            self.queue.push_front(to);
        }
        self.next()
    }

    /// The request or the voice failed. The other model, if queued, still gets its turn.
    pub fn failed(&mut self, id: u64, why: &str) -> Vec<Action> {
        let Some(cur) = self.current.take_if(|c| c.id == id) else {
            return Vec::new();
        };
        self.lines.push(Line { speaker: Speaker::Note, text: format!("{} failed: {}", cur.who.name(), squash(why)) });
        self.next()
    }

    /// Kriss cut the speaker off (or is about to speak). Control returns to Kriss.
    pub fn cut(&mut self) -> Vec<Action> {
        let busy = self.current.is_some();
        if let Some(cur) = self.current.take()
            && cur.speaking
            && let Some(line) = self.lines.last_mut()
        {
            line.text.push_str(" [cut off by Kriss]");
        }
        self.queue.clear();
        if busy { vec![Action::Silence] } else { Vec::new() }
    }

    pub fn clear(&mut self) -> Vec<Action> {
        let out = self.cut();
        self.lines.clear();
        self.capped = false;
        out
    }

    /// Add an app message to the window.
    pub fn note(&mut self, text: &str) {
        self.lines.push(Line { speaker: Speaker::Note, text: squash(text) });
    }

    /// What the models are shown: the recent conversation, bounded in lines and characters.
    pub fn transcript(&self) -> String {
        let mut kept: Vec<String> = Vec::new();
        let mut chars = 0;
        for line in self.lines.iter().rev() {
            let name = match line.speaker {
                Speaker::Kriss => "Kriss",
                Speaker::Model(who) => who.name(),
                Speaker::Note => continue,
            };
            let entry = format!("{name}: {}", line.text);
            chars += entry.len();
            if kept.len() == MAX_PROMPT_LINES || (chars > MAX_PROMPT_CHARS && !kept.is_empty()) {
                break;
            }
            kept.push(entry);
        }
        kept.reverse();
        kept.join("\n")
    }

    fn next(&mut self) -> Vec<Action> {
        if self.left == 0 {
            self.capped = !self.queue.is_empty();
            self.queue.clear();
        }
        let Some(who) = self.queue.pop_front() else {
            return Vec::new();
        };
        let id = self.next_id;
        self.next_id += 1;
        self.current = Some(Current { id, who, speaking: false, hands_to: None });
        vec![Action::Ask { id, who, solo: self.solo }]
    }
}

fn squash(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[derive(Debug, PartialEq)]
enum Addressed {
    One(Who),
    Both(Who),
    Nobody,
}

static CLAUDE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\b(claude|claud|clawed)\b").unwrap());
static GPT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\b(chat ?gpt|gpt|g\.p\.t\.?|g p t|codex)\b").unwrap());
static EVERYONE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(both of you|you both|you two|each of you|dere begge|begge to|alle sammen)\b").unwrap()
});
/// The two names side by side: "Claude and GPT", "GPT, Claude".
static PAIRED: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\b(claude|gpt)[\s,]*(and|og|&)?[\s,]*(claude|gpt)\b").unwrap());
/// Words that may come before a name that opens a sentence: "Hey Claude", "Ok, GPT".
static LEAD_IN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(^|[.!?])\s*((hey|hei|hi|ok|okay|so|and|but|well|yes|no|og|så|men|ja|nei)[\s,]+)*$").unwrap()
});

/// Who Kriss is talking to. One name means only that model. With both names, a name used
/// to address someone ("Claude, ...", "..., GPT?") wins over a name that is only mentioned.
fn addressed(text: &str) -> Addressed {
    let find = |re: &Regex| -> Option<(usize, bool, bool)> {
        let mut first = None;
        let (mut opens, mut closes) = (false, false);
        for m in re.find_iter(text) {
            first.get_or_insert(m.start());
            opens |= LEAD_IN.is_match(&text[..m.start()]);
            closes |= text[m.end()..].chars().all(|c| !c.is_alphanumeric());
        }
        first.map(|at| (at, opens, closes))
    };
    let (claude, gpt) = (find(&CLAUDE), find(&GPT));
    if EVERYONE.is_match(text) {
        let first = match (claude, gpt) {
            (Some(c), Some(g)) if g.0 < c.0 => Who::Gpt,
            (None, Some(_)) => Who::Gpt,
            (Some(_), _) => Who::Claude,
            (None, None) => return Addressed::Nobody,
        };
        return Addressed::Both(first);
    }
    match (claude, gpt) {
        (None, None) => Addressed::Nobody,
        (Some(_), None) => Addressed::One(Who::Claude),
        (None, Some(_)) => Addressed::One(Who::Gpt),
        (Some(c), Some(g)) => {
            let first = if c.0 < g.0 { Who::Claude } else { Who::Gpt };
            if PAIRED.is_match(text) {
                return Addressed::Both(first);
            }
            match (c.1, g.1, c.2, g.2) {
                (true, false, _, _) => Addressed::One(Who::Claude),
                (false, true, _, _) => Addressed::One(Who::Gpt),
                (false, false, true, false) => Addressed::One(Who::Claude),
                (false, false, false, true) => Addressed::One(Who::Gpt),
                _ => Addressed::Both(first),
            }
        }
    }
}

static HANDOFF: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)@\s*(claude|gpt|kriss)\b").unwrap());
static LABEL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^\s*(claude|gpt)\s*:\s*").unwrap());

/// Split a raw model reply into the words to speak and who it hands the floor to.
/// The last `@name` tag decides; no tag, or `@kriss`, hands back to Kriss.
fn parse_reply(raw: &str, from: Who) -> (String, Option<Who>) {
    let hands_to = HANDOFF.captures_iter(raw).last().and_then(|c| match c[1].to_lowercase().as_str() {
        "claude" => Some(Who::Claude),
        "gpt" => Some(Who::Gpt),
        _ => None,
    });
    let text = HANDOFF.replace_all(raw, "");
    let text = LABEL.replace(&text, "");
    let text: String = text.chars().filter(|c| !matches!(c, '*' | '_' | '#' | '`')).collect();
    let mut text = squash(&text);
    if text.chars().count() > MAX_REPLY_CHARS {
        let head: String = text.chars().take(MAX_REPLY_CHARS).collect();
        let end = head.rfind(['.', '!', '?']).map(|i| i + 1).unwrap_or(head.len());
        text = head[..end].to_string();
    }
    (text, hands_to.filter(|to| *to != from))
}

#[cfg(test)]
mod tests {
    use super::*;
    use Who::{Claude, Gpt};

    fn ask(id: u64, who: Who, solo: bool) -> Vec<Action> {
        vec![Action::Ask { id, who, solo }]
    }

    /// Reply and finish speaking; returns what happens after the speech ends.
    fn say(t: &mut Turns, id: u64, raw: &str) -> Vec<Action> {
        let spoke = t.replied(id, raw);
        assert!(matches!(spoke[..], [Action::Speak { .. }]), "expected speech, got {spoke:?}");
        t.spoken(id)
    }

    #[test]
    fn naming_one_model_silences_the_other() {
        let mut t = Turns::new(4);
        assert_eq!(t.heard("Claude, what do you think?"), ask(1, Claude, true));
        // Even if Claude tries to pull GPT in, a solo question gets one answer.
        assert_eq!(say(&mut t, 1, "I think it's fine. @gpt"), vec![]);
        assert_eq!(t.phase(), Phase::Idle);
        assert!(!t.capped());

        assert_eq!(t.heard("and GPT?"), ask(2, Gpt, true));
        assert_eq!(say(&mut t, 2, "Agreed. @kriss"), vec![]);
    }

    #[test]
    fn no_name_gets_one_reply_each_and_the_opener_alternates() {
        let mut t = Turns::new(4);
        assert_eq!(t.heard("hello"), ask(1, Claude, false));
        assert_eq!(say(&mut t, 1, "Hi Kriss."), ask(2, Gpt, false));
        assert_eq!(say(&mut t, 2, "Hello!"), vec![]);
        assert_eq!(t.heard("what's new"), ask(3, Gpt, false));
    }

    #[test]
    fn models_can_hand_to_each_other_until_the_cap() {
        let mut t = Turns::new(3);
        assert_eq!(t.heard("discuss tabs versus spaces"), ask(1, Claude, false));
        assert_eq!(say(&mut t, 1, "Tabs. Do you agree? @gpt"), ask(2, Gpt, false));
        assert_eq!(say(&mut t, 2, "No, spaces. Why tabs? @claude"), ask(3, Claude, false));
        // Third reply uses the last of the budget; the hand-off is refused.
        assert_eq!(say(&mut t, 3, "Because. And you? @GPT"), vec![]);
        assert!(t.capped());
        assert_eq!(t.phase(), Phase::Idle);
    }

    #[test]
    fn only_kriss_refills_the_cap() {
        let mut t = Turns::new(2);
        t.heard("go");
        say(&mut t, 1, "one @gpt");
        assert_eq!(say(&mut t, 2, "two @claude"), vec![]);
        // Nothing but `heard` can start another turn.
        assert_eq!(t.spoken(2), vec![]);
        assert_eq!(t.replied(2, "three @claude"), vec![]);
        assert_eq!(t.failed(2, "x"), vec![]);
        assert_eq!(t.cut(), vec![]);
        assert_eq!(t.heard(""), vec![]);
        assert_eq!(t.heard("   "), vec![]);
        assert_eq!(t.phase(), Phase::Idle);
        assert_eq!(t.heard("again"), ask(3, Gpt, false));
    }

    #[test]
    fn stale_replies_are_ignored() {
        let mut t = Turns::new(4);
        t.heard("Claude, first");
        assert_eq!(t.heard("actually GPT, second"), vec![Action::Silence, Action::Ask { id: 2, who: Gpt, solo: true }]);
        assert_eq!(t.replied(1, "late"), vec![]);
        assert_eq!(t.spoken(1), vec![]);
        assert_eq!(t.failed(1, "late"), vec![]);
        assert!(!t.transcript().contains("late"));
        assert_eq!(t.phase(), Phase::Thinking(Gpt));
    }

    #[test]
    fn a_pause_mid_sentence_is_still_one_utterance() {
        let mut t = Turns::new(4);
        assert_eq!(t.heard("Claude"), ask(1, Claude, true));
        // The rest arrives while Claude is thinking: Claude is still the only one addressed.
        assert_eq!(t.heard("what is a monad"), vec![Action::Silence, Action::Ask { id: 2, who: Claude, solo: true }]);
    }

    #[test]
    fn an_error_lets_the_other_model_continue() {
        let mut t = Turns::new(4);
        t.heard("hello");
        assert_eq!(t.failed(1, "timed out"), ask(2, Gpt, false));
        assert_eq!(say(&mut t, 2, "Hi."), vec![]);
        assert!(t.lines.iter().any(|l| l.speaker == Speaker::Note && l.text == "Claude failed: timed out"));
        assert!(!t.transcript().contains("failed"));
        // An empty reply counts as a failure, not as a spoken turn.
        t.heard("GPT?");
        assert_eq!(t.replied(3, " @kriss "), vec![]);
        assert_eq!(t.phase(), Phase::Idle);
    }

    #[test]
    fn cutting_off_marks_the_line_and_returns_control() {
        let mut t = Turns::new(4);
        t.heard("hello");
        t.replied(1, "A long answer.");
        assert_eq!(t.phase(), Phase::Speaking(Claude));
        assert_eq!(t.cut(), vec![Action::Silence]);
        assert_eq!(t.phase(), Phase::Idle);
        assert!(t.transcript().ends_with("Claude: A long answer. [cut off by Kriss]"));
        // GPT was queued but does not start after a cut.
        assert_eq!(t.spoken(1), vec![]);
    }

    #[test]
    fn addressing() {
        use Addressed::*;
        for (text, want) in [
            ("what time is it", Nobody),
            ("Claude, what do you think?", One(Claude)),
            ("what do you think Claude", One(Claude)),
            ("I liked what Claude said earlier", One(Claude)),
            ("chat GPT what about you", One(Gpt)),
            ("Hei GPT, hva synes du?", One(Gpt)),
            ("Codex, go", One(Gpt)),
            // Both named, one addressed and one mentioned.
            ("GPT, do you agree with Claude?", One(Gpt)),
            ("Claude, is GPT right about that", One(Claude)),
            ("That's wrong. Claude, tell GPT why.", One(Claude)),
            ("Do you agree with GPT on this, Claude?", One(Claude)),
            // Both addressed.
            ("Claude and GPT, introduce yourselves", Both(Claude)),
            ("GPT, Claude, go", Both(Gpt)),
            ("I want Claude to argue with GPT about it now", Both(Claude)),
            ("Claude, both of you answer this", Both(Claude)),
            ("both of you, say hi", Nobody),
            ("the cloud is down", Nobody),
        ] {
            assert_eq!(addressed(text), want, "{text}");
        }
    }

    #[test]
    fn reply_parsing() {
        assert_eq!(parse_reply("Sure thing. @kriss", Claude), ("Sure thing.".into(), None));
        assert_eq!(parse_reply("Claude: **Sure**.\n@GPT", Claude), ("Sure.".into(), Some(Gpt)));
        assert_eq!(parse_reply("Over to me? @claude", Claude), ("Over to me?".into(), None));
        assert_eq!(parse_reply("No tag here", Gpt), ("No tag here".into(), None));
        let long = "word ".repeat(400) + ". tail";
        assert!(parse_reply(&long, Gpt).0.chars().count() <= MAX_REPLY_CHARS);
    }

    #[test]
    fn transcript_is_bounded() {
        let mut t = Turns::new(1);
        for i in 0..100 {
            t.heard(&format!("Claude {i} {}", "x".repeat(500)));
        }
        let shown = t.transcript();
        assert!(shown.len() <= MAX_PROMPT_CHARS + 600, "{}", shown.len());
        assert!(shown.contains("Claude 99 ") && !shown.contains("Claude 1 "));
    }
}
