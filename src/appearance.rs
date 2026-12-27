//! How the window looks: theme, colours of one's own, fonts, spacing. The page draws it all
//! (`tauri/ui/appearance.js`); this keeps the settings in range and lists the fonts.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The themes `style.css` has, by the name in `data-theme`. The first is the default.
pub const THEMES: [&str; 16] = [
    "dark",
    "black",
    "dim",
    "light",
    "sepia",
    "contrast",
    "github-light",
    "github-dark",
    "dracula",
    "nord",
    "solarized-light",
    "solarized-dark",
    "catppuccin-latte",
    "catppuccin-mocha",
    "one-dark",
    "gruvbox-dark",
];

/// The theme of one's own: `Appearance::base` with the colours set by hand.
pub const CUSTOM: &str = "custom";

/// The colours of a theme that may be set by hand, by their CSS variable without `--`.
pub const COLOURS: [&str; 10] =
    ["accent", "back", "panel", "edge", "text", "weak", "button", "select", "voice", "warn"];

pub const MESSAGE_SIZE: std::ops::RangeInclusive<u32> = 11..=24;
pub const CODE_SIZE: std::ops::RangeInclusive<u32> = 10..=22;
/// Line height of messages and code, in percent of the font size.
pub const LINE_SPACING: std::ops::RangeInclusive<u32> = 110..=200;
/// Width of the transcript's column in pixels. 0 is the whole width.
pub const MESSAGE_WIDTH: std::ops::RangeInclusive<u32> = 560..=1600;
/// Longest font name kept.
const MAX_FONT_CHARS: usize = 64;

#[derive(Deserialize, Serialize, Clone, PartialEq, Eq, Debug)]
#[serde(default, deny_unknown_fields)]
pub struct Appearance {
    /// One of `THEMES`, or `CUSTOM`.
    pub theme: String,
    /// The one of `THEMES` that `CUSTOM` starts from. Empty until it is first picked.
    pub base: String,
    /// Colours set by hand, by name in `COLOURS`, as red, green, blue. The accent goes with
    /// every theme, the others with `CUSTOM` alone.
    pub colours: BTreeMap<String, [u8; 3]>,
    /// Font of the window. Empty is Segoe UI.
    pub ui_font: String,
    /// Font of the messages. Empty is the window's.
    pub message_font: String,
    /// Size of the messages' text, in pixels before the zoom.
    pub message_size: u32,
    /// Font of the editor, the terminals and code in messages. Empty is Consolas.
    pub code_font: String,
    pub code_size: u32,
    /// Line height of messages and code, in percent.
    pub line_spacing: u32,
    pub density: Density,
    /// No animations or transitions.
    pub reduce_motion: bool,
    /// Width of the transcript's column in pixels; 0 is the whole width.
    pub message_width: u32,
}

/// How close together rows, messages and buttons sit.
#[derive(Deserialize, Serialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "lowercase")]
pub enum Density {
    #[default]
    Comfortable,
    Compact,
}

impl Default for Appearance {
    fn default() -> Self {
        Appearance {
            theme: THEMES[0].into(),
            base: String::new(),
            colours: BTreeMap::new(),
            ui_font: String::new(),
            message_font: String::new(),
            message_size: 15,
            code_font: String::new(),
            code_size: 13,
            line_spacing: 150,
            density: Density::Comfortable,
            reduce_motion: false,
            message_width: 860,
        }
    }
}

impl Appearance {
    /// Puts everything in range: a theme there is, colours by known names, font names that
    /// cannot break out of a CSS string.
    pub fn tidy(&mut self) {
        if self.theme != CUSTOM && !THEMES.contains(&self.theme.as_str()) {
            self.theme = THEMES[0].into();
        }
        self.colours.retain(|name, _| COLOURS.contains(&name.as_str()));
        if !self.base.is_empty() && !THEMES.contains(&self.base.as_str()) {
            self.base = THEMES[0].into();
        }
        if self.base.is_empty() {
            if self.theme == CUSTOM {
                self.base = THEMES[0].into();
            } else if self.colours.keys().any(|name| name != "accent") {
                // From before there was `CUSTOM`, when any theme took colours set by hand.
                self.base = std::mem::replace(&mut self.theme, CUSTOM.into());
            }
        }
        for font in [&mut self.ui_font, &mut self.message_font, &mut self.code_font] {
            *font = font_name(font);
        }
        self.message_size = self.message_size.clamp(*MESSAGE_SIZE.start(), *MESSAGE_SIZE.end());
        self.code_size = self.code_size.clamp(*CODE_SIZE.start(), *CODE_SIZE.end());
        self.line_spacing = self.line_spacing.clamp(*LINE_SPACING.start(), *LINE_SPACING.end());
        if self.message_width != 0 {
            self.message_width = self.message_width.clamp(*MESSAGE_WIDTH.start(), *MESSAGE_WIDTH.end());
        }
    }
}

/// A font name as typed, without what a CSS string or declaration could be ended by.
fn font_name(typed: &str) -> String {
    let kept: String =
        typed.chars().filter(|c| !c.is_control() && !"\"'\\;{}<>".contains(*c)).take(MAX_FONT_CHARS).collect();
    kept.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The font families installed, for yourself and for everyone, sorted.
pub fn fonts() -> Vec<String> {
    let mut families = installed();
    families.sort_by_key(|name| name.to_lowercase());
    families.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
    families
}

/// From the value names under the registry's Fonts keys, such as "Arial Bold (TrueType)".
#[cfg(windows)]
fn installed() -> Vec<String> {
    use winreg::RegKey;
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    const FONTS: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Fonts";
    [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER]
        .into_iter()
        .filter_map(|root| RegKey::predef(root).open_subkey(FONTS).ok())
        .flat_map(|key| key.enum_values().filter_map(Result::ok).map(|(name, _)| name).collect::<Vec<_>>())
        .filter_map(|entry| family(&entry))
        .collect()
}

/// From fontconfig, which every desktop has.
#[cfg(target_os = "linux")]
fn installed() -> Vec<String> {
    let mut list = crate::backend::quiet(std::path::Path::new("fc-list"));
    let printed = list.args(["--format", "%{family[0]}\\n"]).output().map(|out| out.stdout).unwrap_or_default();
    listed(&String::from_utf8_lossy(&printed))
}

#[cfg(not(any(windows, target_os = "linux")))]
fn installed() -> Vec<String> {
    Vec::new()
}

/// The families `fc-list` printed, one to a line. Those that begin with a dot are the system's own.
#[cfg(any(target_os = "linux", test))]
fn listed(printed: &str) -> Vec<String> {
    printed.lines().map(font_name).filter(|name| !name.is_empty() && !name.starts_with('.')).collect()
}

/// The family of a font file's registry name: without the format in brackets and the style
/// words at the end. A collection ("Cambria & Cambria Math") is its first family.
#[cfg(any(windows, test))]
fn family(entry: &str) -> Option<String> {
    const STYLES: [&str; 22] = [
        "regular",
        "bold",
        "italic",
        "oblique",
        "light",
        "semilight",
        "semibold",
        "demibold",
        "extrabold",
        "ultrabold",
        "black",
        "heavy",
        "thin",
        "extralight",
        "ultralight",
        "medium",
        "condensed",
        "semicondensed",
        "narrow",
        "book",
        "demi",
        "semi",
    ];
    let name = entry.split(" (").next()?;
    let name = name.split(" & ").next()?;
    let mut words: Vec<&str> = name.split_whitespace().collect();
    while words.len() > 1 && words.last().is_some_and(|word| STYLES.contains(&word.to_lowercase().as_str())) {
        words.pop();
    }
    let family = font_name(&words.join(" "));
    (!family.is_empty()).then_some(family)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_registry_name_gives_its_family() {
        assert_eq!(family("Arial Bold Italic (TrueType)").as_deref(), Some("Arial"));
        assert_eq!(family("Segoe UI Variable (TrueType)").as_deref(), Some("Segoe UI Variable"));
        assert_eq!(family("Cambria & Cambria Math (TrueType)").as_deref(), Some("Cambria"));
        assert_eq!(family("Cascadia Code SemiLight (TrueType)").as_deref(), Some("Cascadia Code"));
        assert_eq!(family("Arial Black (TrueType)").as_deref(), Some("Arial"));
        assert_eq!(family("Bold (TrueType)").as_deref(), Some("Bold"));
        assert_eq!(family(" (TrueType)"), None);
    }

    #[test]
    fn fontconfig_names_families_whole() {
        assert_eq!(listed("Arial Black\n\n.LastResort\nNoto  Sans\n"), ["Arial Black", "Noto Sans"]);
    }

    #[test]
    fn appearance_is_kept_in_range() {
        let mut look = Appearance {
            theme: "neon".into(),
            colours: BTreeMap::from([("accent".into(), [1, 2, 3]), ("font".into(), [4, 5, 6])]),
            ui_font: "Fira\"; } body { color: red".into(),
            message_size: 99,
            code_size: 1,
            line_spacing: 0,
            message_width: 20,
            ..Appearance::default()
        };
        look.tidy();
        assert_eq!(look.theme, "dark");
        assert_eq!(look.colours.keys().collect::<Vec<_>>(), ["accent"]);
        assert_eq!(look.ui_font, "Fira body color: red");
        assert_eq!((look.message_size, look.code_size, look.line_spacing), (24, 10, 110));
        assert_eq!(look.message_width, 560);
        let mut full = Appearance { message_width: 0, ..Appearance::default() };
        full.tidy();
        assert_eq!(full.message_width, 0);
    }

    #[test]
    fn colours_set_by_hand_are_the_custom_themes() {
        let look = |theme: &str, base: &str, names: &[&str]| {
            let colours = names.iter().map(|name| (name.to_string(), [1, 2, 3])).collect();
            let mut look = Appearance { theme: theme.into(), base: base.into(), colours, ..Appearance::default() };
            look.tidy();
            (look.theme, look.base, look.colours.len())
        };
        // From before: they stay in sight.
        assert_eq!(look("light", "", &["accent", "back"]), ("custom".into(), "light".into(), 2));
        assert_eq!(look("black", "", &["accent"]), ("black".into(), String::new(), 1));
        // Kept for the next time Custom is picked.
        assert_eq!(look("nord", "light", &["back"]), ("nord".into(), "light".into(), 1));
        assert_eq!(look("custom", "", &[]), ("custom".into(), "dark".into(), 0));
        assert_eq!(look("custom", "custom", &["back"]), ("custom".into(), "dark".into(), 1));
    }

    /// Each theme has its block in the page's style sheet, and its card in the settings.
    #[test]
    fn every_theme_is_in_the_style_sheet() {
        let css = include_str!("../tauri/ui/style.css");
        let page = include_str!("../tauri/ui/settings.js");
        for theme in THEMES {
            assert!(page.contains(&format!("  [\"{theme}\", \"")), "{theme}");
        }
        for theme in THEMES.iter().skip(1) {
            assert!(css.contains(&format!("[data-theme=\"{theme}\"] {{")), "{theme}");
        }
        for name in COLOURS {
            assert!(css.contains(&format!("--{name}:")), "{name}");
        }
    }
}
