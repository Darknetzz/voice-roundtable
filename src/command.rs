//! Commands typed in the message box: `/me`, `/it`, `/ooc`, `/roll`, `/vote`, `/remind`, `/to` and `/next`. Pure:
//! it reads what was typed, and `Engine::command` carries it out. Speech is never read for one.

use crate::turns::{Deed, Group, Who};

/// What a typed message asks for.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    /// No command: said as written.
    Say(String),
    /// `/me`, `/it` and `/ooc`: something done, that happens, or said outside the scene.
    Do(Deed, String),
    /// `/roll`: dice, and what they are for.
    Roll(Dice, String),
    /// `/vote`: a question that all of them answer before they see each other's.
    Vote(String),
    /// `/remind`: when, and of what, as it was typed: what time it is, is not known here.
    Remind(String),
    /// `/to`: a message to one seat alone, or to each of a group's.
    To(Vec<Who>, String),
    /// `/next`: the table goes on, or one seat does.
    Next(Option<Who>),
}

/// Dice to roll: `2d6+1`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dice {
    count: u32,
    sides: u32,
    plus: i32,
}

/// Read what was typed, among these seats and their groups. Only `/` and letters at the very start are a command,
/// so a path such as `/etc/hosts` is none, and a space in front sends anything as written. The
/// error is for the user: nothing is sent then.
pub fn parse(typed: &str, seats: &[Who], groups: &[Group]) -> Result<Command, String> {
    let say = || Ok(Command::Say(typed.to_string()));
    let Some(after) = typed.strip_prefix('/') else { return say() };
    let (name, rest) = after.split_once(char::is_whitespace).unwrap_or((after, ""));
    if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphabetic()) {
        return say();
    }
    let rest = rest.trim();
    let needs = |why: &str| if rest.is_empty() { Err(why.to_string()) } else { Ok(rest.to_string()) };
    match name.to_lowercase().as_str() {
        "me" => Ok(Command::Do(Deed::Did, needs("Write what you do: /me takes a step back")?)),
        "it" => Ok(Command::Do(Deed::Happened, needs("Write what happens: /it the lights go out")?)),
        "ooc" => Ok(Command::Do(Deed::Ooc, needs("Write what you say out of character: /ooc a break?")?)),
        "roll" => {
            let (dice, what) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
            let dice = if dice.is_empty() { Some(Dice { count: 1, sides: 6, plus: 0 }) } else { Dice::parse(dice) };
            let dice = dice.ok_or("Write the dice as 2d6, d20 or 3d8+2: up to 100 dice of 2 to 1000 sides")?;
            Ok(Command::Roll(dice, what.trim().to_string()))
        }
        "vote" => {
            crate::votes::read(rest)?;
            Ok(Command::Vote(rest.to_string()))
        }
        "remind" => Ok(Command::Remind(needs("Write when and of what: /remind 20m check the oven")?)),
        "to" => {
            let rest = needs("Write who it is for, then the message: /to name message")?;
            let named: Vec<Group> = seats.iter().map(|who| (*who, vec![*who])).chain(groups.iter().cloned()).collect();
            let names: Vec<Who> = named.iter().map(|(name, _)| *name).collect();
            let (who, text) = seat_at(&rest, &names)?;
            if text.is_empty() {
                return Err(format!("Write the message to {} after the name", who.name()));
            }
            let them = named.into_iter().find(|(name, _)| *name == who).map(|(_, them)| them).unwrap_or_default();
            Ok(Command::To(them, text.to_string()))
        }
        "next" if rest.is_empty() => Ok(Command::Next(None)),
        "next" => match seat_at(rest, seats)? {
            (who, "") => Ok(Command::Next(Some(who))),
            _ => Err("Write one name alone after /next, or none".into()),
        },
        _ => Err(format!("There is no command /{name}. With a space in front it is sent as written")),
    }
}

/// The seat whose name opens the text, written as a name or a tag, and what follows it. The
/// longest name wins: "Claude 2" is not "Claude".
fn seat_at<'a>(text: &'a str, seats: &[Who]) -> Result<(Who, &'a str), String> {
    let ends = text.char_indices().map(|(at, c)| at + c.len_utf8());
    let found = ends
        .filter(|end| !text[*end..].starts_with(char::is_alphanumeric))
        .filter_map(|end| {
            let tag = crate::turns::tag(&text[..end]);
            let who = seats.iter().find(|who| who.tag() == tag)?;
            text[..end].ends_with(char::is_alphanumeric).then_some((*who, end))
        })
        .next_back();
    let Some((who, end)) = found else {
        let name = text.split_whitespace().next().unwrap_or_default().trim_start_matches('@');
        return Err(format!("There is nobody called {name} here"));
    };
    Ok((who, text[end..].trim_start_matches([',', ':']).trim()))
}

impl Dice {
    /// `2d6`, `d20`, `3d8+2`, `d6-1`.
    pub fn parse(text: &str) -> Option<Dice> {
        let text = text.to_lowercase();
        let (count, rest) = text.split_once('d')?;
        let at = rest.find(['+', '-']).unwrap_or(rest.len());
        let (sides, plus) = rest.split_at(at);
        let number = |text: &str| text.chars().all(|c| c.is_ascii_digit()).then(|| text.parse::<u32>().ok())?;
        let count = if count.is_empty() { 1 } else { number(count)? };
        let sides = number(sides)?;
        let plus = match plus.split_at_checked(1) {
            Some((sign, size)) => {
                let size = i32::try_from(number(size)?).ok().filter(|size| *size <= 10_000)?;
                if sign == "-" { -size } else { size }
            }
            None => 0,
        };
        ((1..=100).contains(&count) && (2..=1000).contains(&sides)).then_some(Dice { count, sides, plus })
    }

    /// What is told of the roll: `Kim rolls 2d6+1 for luck: 4 + 2 + 1 = 7`. `random` gives the
    /// number each die is made from.
    pub fn roll(self, who: &str, what: &str, mut random: impl FnMut() -> u64) -> String {
        let Dice { count, sides, plus } = self;
        let rolled: Vec<u64> = (0..count).map(|_| random() % u64::from(sides) + 1).collect();
        let sign = if plus < 0 { '-' } else { '+' };
        let size = plus.unsigned_abs();
        let added = if plus == 0 { String::new() } else { format!("{sign}{size}") };
        let what = if what.is_empty() { String::new() } else { format!(" {what}") };
        let mut sum = rolled.iter().map(u64::to_string).collect::<Vec<_>>().join(" + ");
        if plus != 0 {
            sum += &format!(" {sign} {size}");
        }
        if count > 1 || plus != 0 {
            sum += &format!(" = {}", rolled.iter().sum::<u64>() as i64 + i64::from(plus));
        }
        format!("{who} rolls {count}d{sides}{added}{what}: {sum}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seats() -> Vec<Who> {
        ["Ada", "Claude", "Claude 2", "Old Tom"].map(Who::new).to_vec()
    }

    fn read(typed: &str) -> Result<Command, String> {
        parse(typed, &seats(), &[])
    }

    #[test]
    fn what_is_done_and_what_happens() {
        assert_eq!(read("/me takes a step back"), Ok(Command::Do(Deed::Did, "takes a step back".into())));
        assert_eq!(read("/IT the lights\ngo out "), Ok(Command::Do(Deed::Happened, "the lights\ngo out".into())));
        assert_eq!(read("/ooc a break?"), Ok(Command::Do(Deed::Ooc, "a break?".into())));
        assert_eq!(read("/vote Go? | yes | no"), Ok(Command::Vote("Go? | yes | no".into())));
        assert_eq!(read("/remind 5m tea"), Ok(Command::Remind("5m tea".into())));
        assert!(read("/remind").is_err() && read("/vote").is_err() && read("/vote Go? | yes").is_err());
        assert!(read("/me").is_err() && read("/ooc").is_err() && read("/it  ").is_err());
    }

    #[test]
    fn what_is_no_command_is_said_as_written() {
        for text in ["hello", "/etc/hosts is odd", "/", "/ me", " /me waves", "and /me", "//me", "/2"] {
            assert_eq!(read(text), Ok(Command::Say(text.into())), "{text}");
        }
        assert!(read("/mee waves").unwrap_err().contains("/mee"));
    }

    #[test]
    fn a_message_to_one_seat() {
        let to = |name, text: &str| Ok(Command::To(vec![Who::new(name)], text.into()));
        assert_eq!(read("/to ada psst, Claude lies"), to("Ada", "psst, Claude lies"));
        assert_eq!(read("/to @Claude2: hi"), to("Claude 2", "hi"));
        assert_eq!(read("/to claude 2 hi"), to("Claude 2", "hi"));
        assert_eq!(read("/to Claude 20 of them"), to("Claude", "20 of them"));
        assert_eq!(read("/to old tom, hi"), to("Old Tom", "hi"));
        assert!(read("/to Adam hi").unwrap_err().contains("Adam"));
        assert!(read("/to Ada").is_err() && read("/to").is_err());
    }

    #[test]
    fn a_message_to_each_of_a_group() {
        let (ada, claude) = (Who::new("Ada"), Who::new("Claude"));
        let groups = [(Who::new("Night Shift"), vec![ada, claude])];
        let read = |typed: &str| parse(typed, &[ada, claude], &groups);
        assert_eq!(read("/to @nightshift, wake up"), Ok(Command::To(vec![ada, claude], "wake up".into())));
        assert_eq!(read("/to ada wake up"), Ok(Command::To(vec![ada], "wake up".into())));
        assert!(read("/to night shift").unwrap_err().contains("Night Shift"));
        assert!(read("/next nightshift").is_err());
    }

    #[test]
    fn the_table_goes_on() {
        assert_eq!(read("/next"), Ok(Command::Next(None)));
        assert_eq!(read("/next @oldtom"), Ok(Command::Next(Some(Who::new("Old Tom")))));
        assert!(read("/next Ada please").is_err() && read("/next Bob").is_err());
    }

    #[test]
    fn dice_are_read_and_rolled() {
        let roll = |typed: &str| match read(typed).unwrap() {
            Command::Roll(dice, what) => {
                let mut next = 2;
                dice.roll("Kim", &what, || {
                    next += 1;
                    next
                })
            }
            other => panic!("{other:?}"),
        };
        assert_eq!(roll("/roll"), "Kim rolls 1d6: 4");
        assert_eq!(roll("/roll D20"), "Kim rolls 1d20: 4");
        assert_eq!(roll("/roll 2d6+1 for luck"), "Kim rolls 2d6+1 for luck: 4 + 5 + 1 = 10");
        assert_eq!(roll("/roll d6-2"), "Kim rolls 1d6-2: 4 - 2 = 2");
        for bad in ["6", "0d6", "101d6", "d1", "d1001", "2d", "d6+", "-1d6", "dice", "d6+99999999999", "d+6"] {
            assert!(read(&format!("/roll {bad}")).is_err(), "{bad}");
        }
    }
}
