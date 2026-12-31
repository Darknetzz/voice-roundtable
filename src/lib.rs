//! Voice Roundtable: you talk with Claude, GPT and Grok in one spoken call.
//!
//! Everything but the window. The rules of the call are in `turns`; `engine` wires them to
//! the microphone, the models and the voices.

/// Shown in Settings: version, the commit it was built from, and that commit's date.
pub const BUILD: &str = concat!(
    "Voice Roundtable ",
    env!("CARGO_PKG_VERSION"),
    " · build ",
    env!("BUILD_COMMIT"),
    " · ",
    env!("BUILD_DATE")
);

pub mod api;
pub mod appearance;
pub mod attach;
pub mod audio;
pub mod backend;
pub mod backup;
pub mod board;
#[cfg(all(feature = "voice", feature = "phones"))]
pub mod check;
pub mod command;
pub mod commands;
pub mod config;
pub mod door;
pub mod engine;
pub mod handoff;
pub mod history;
pub mod line;
pub mod login;
pub mod markdown;
pub mod mcp;
pub mod memories;
pub mod news;
pub mod place;
pub mod plugin;
pub mod project;
pub mod prompt;
pub mod reminders;
#[cfg(feature = "phones")]
pub mod remote;
pub mod scenario;
pub mod stt;
pub mod summary;
pub mod sums;
#[cfg(feature = "desk")]
pub mod terminal;
pub mod tts;
pub mod turns;
pub mod update;
pub mod view;
pub mod votes;
pub mod web;
pub mod workspace;
