//! Inline markdown in messages: links, bold, italic and code. A message is markdown source;
//! `spans` takes it apart and the voice reads its `spoken` words. Pure text handling.

use regex::Regex;
use std::sync::LazyLock;

#[derive(Debug, PartialEq)]
pub enum Span {
    Text(String),
    Bold(String),
    Italic(String),
    Code(String),
    /// `@name`, held without the `@`. Whether the name is anyone is for the window to say.
    Tag(String),
    /// A bare URL is a link whose label is the URL itself.
    Link {
        label: String,
        url: String,
    },
}

/// Underscores never mark emphasis: game tokens and ids are full of them. Only http and
/// https addresses become links.
static MARK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?x)
          \[([^\]\n]+)\]\((https?://[^\s)]+)\)
        | (https?://[^\s<>\]]+)
        | \*\*([^*\s](?:[^*]*[^*\s])?)\*\*
        | \*([^*\s](?:[^*]*[^*\s])?)\*
        | `([^`]+)`
        | \B@(\w+)",
    )
    .unwrap()
});

/// Split a message into what to draw. Marks that do not close stay as written.
pub fn spans(text: &str) -> Vec<Span> {
    let mut out: Vec<Span> = Vec::new();
    let plain = |out: &mut Vec<Span>, text: &str| match out.last_mut() {
        _ if text.is_empty() => {}
        Some(Span::Text(last)) => last.push_str(text),
        _ => out.push(Span::Text(text.to_string())),
    };
    let mut at = 0;
    for c in MARK.captures_iter(text) {
        let whole = c.get(0).unwrap();
        plain(&mut out, &text[at..whole.start()]);
        at = whole.end();
        let part = |i: usize| c.get(i).map(|m| m.as_str().to_string());
        if let (Some(label), Some(url)) = (part(1), part(2)) {
            out.push(Span::Link { label, url });
        } else if let Some(bare) = c.get(3) {
            // Punctuation that ends the sentence is not part of the address.
            let url = bare.as_str().trim_end_matches(['.', ',', '!', '?', ';', ':', ')', '\'', '"']);
            out.push(Span::Link { label: url.to_string(), url: url.to_string() });
            plain(&mut out, &bare.as_str()[url.len()..]);
        } else if let Some(bold) = part(4) {
            out.push(Span::Bold(bold));
        } else if let Some(italic) = part(5) {
            out.push(Span::Italic(italic));
        } else if let Some(code) = part(6) {
            out.push(Span::Code(code));
        } else if let Some(tag) = part(7) {
            out.push(Span::Tag(tag));
        }
    }
    plain(&mut out, &text[at..]);
    out
}

/// What the voice says: a link is its label, an address on its own is just "link", and
/// stray marks are dropped.
pub fn spoken(text: &str) -> String {
    let words: String = spans(text)
        .into_iter()
        .map(|span| match span {
            Span::Text(text) => text.chars().filter(|c| !matches!(c, '*' | '_' | '#' | '`')).collect(),
            Span::Link { label, url } if label == url => "link".to_string(),
            Span::Bold(text) | Span::Italic(text) | Span::Code(text) | Span::Tag(text) => text,
            Span::Link { label: text, .. } => text,
        })
        .collect();
    words.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The text less what is between single asterisks: in a scene with actions (`Turns::actions`)
/// that is what a character does, which is shown and not said. One not closed yet stays.
pub fn without_actions(text: &str) -> String {
    let mut out = String::new();
    let mut at = 0;
    for c in MARK.captures_iter(text).filter(|c| c.get(5).is_some()) {
        let whole = c.get(0).unwrap();
        out.push_str(&text[at..whole.start()]);
        at = whole.end();
        // A full stop after an action that stands by itself goes with it.
        if out.chars().next_back().is_none_or(char::is_whitespace) && text[at..].starts_with(['.', ',']) {
            at += 1;
        }
    }
    out + &text[at..]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(s: &str) -> Span {
        Span::Text(s.into())
    }
    fn link(label: &str, url: &str) -> Span {
        Span::Link { label: label.into(), url: url.into() }
    }

    #[test]
    fn actions_are_left_out_and_nothing_else() {
        assert_eq!(
            spoken(&without_actions("*Takes the blanket.* You'll get it back. *Walks off*.")),
            "You'll get it back."
        );
        assert_eq!(without_actions("**Now**, `a*b*c` and 2 * 3 * 4"), "**Now**, `a*b*c` and 2 * 3 * 4");
        assert_eq!(without_actions("Fine. *turns aw"), "Fine. *turns aw");
    }

    #[test]
    fn finds_the_marks() {
        assert_eq!(
            spans("Watch [the board](https://chess.example/g/a_b#x) **now**, *please*: `e2e4`."),
            vec![
                text("Watch "),
                link("the board", "https://chess.example/g/a_b#x"),
                text(" "),
                Span::Bold("now".into()),
                text(", "),
                Span::Italic("please".into()),
                text(": "),
                Span::Code("e2e4".into()),
                text("."),
            ]
        );
    }

    #[test]
    fn a_bare_address_is_a_link_without_the_full_stop() {
        let url = "https://chess.example/g/RCc_1";
        assert_eq!(spans(&format!("See {url}. Go")), vec![text("See "), link(url, url), text(". Go")]);
    }

    #[test]
    fn a_tag_is_a_name_after_an_at_sign() {
        assert_eq!(
            spans("@claude and @GPT."),
            vec![Span::Tag("claude".into()), text(" and "), Span::Tag("GPT".into()), text(".")]
        );
        assert_eq!(spans("mail me@example.org"), vec![text("mail me@example.org")]);
        assert_eq!(spoken("Your move, @grok."), "Your move, grok.");
    }

    #[test]
    fn what_is_not_a_mark_stays_as_written() {
        for plain in [
            "token jQgz_N3yw and my_other_token",
            "2 * 3 * 4",
            "an **open mark",
            "[click](javascript:alert(1))",
            "[file](file:///C:/x)",
        ] {
            assert_eq!(spans(plain), vec![text(plain)], "{plain}");
        }
    }

    #[test]
    fn the_voice_reads_labels_not_addresses() {
        assert_eq!(spoken("Here is [the board](https://x.example/a_b), **enjoy**."), "Here is the board, enjoy.");
        assert_eq!(spoken("https://x.example/a"), "link");
        assert_eq!(spoken("# Sure, `e4` it is_"), "Sure, e4 it is");
    }
}
