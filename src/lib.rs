//! Voice Roundtable: Kriss talks with Claude, GPT and Grok in one spoken call.
//!
//! Everything but the window. The rules of the call are in `turns`; `engine` wires them to
//! the microphone, the models and the voices.

pub mod audio;
pub mod backend;
pub mod check;
pub mod config;
pub mod engine;
pub mod history;
pub mod markdown;
pub mod stt;
pub mod tts;
pub mod turns;
