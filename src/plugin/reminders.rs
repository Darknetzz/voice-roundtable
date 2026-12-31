//! Reminders: a seat or you name a time, and a seat speaks up when it has come. The times are read by `reminders.rs`,
//! `turns.rs` keeps each on a line, and the engine rings them (`Engine::ring`). It gives no tools: seats write a tag.

use super::Plugin;

pub const ID: &str = "reminders";

pub struct Reminders;

impl Plugin for Reminders {
    fn id(&self) -> &'static str {
        ID
    }

    fn name(&self) -> &'static str {
        "Reminders"
    }

    fn about(&self) -> &'static str {
        "Say \"remind us in 20 minutes\", and a seat speaks up when it is time."
    }

    fn icon(&self) -> &'static str {
        "lucide/alarm-clock"
    }

    fn tags(&self) -> &'static [&'static str] {
        &["conversations"]
    }

    fn since(&self) -> &'static str {
        "0.27.0"
    }

    fn features(&self) -> &'static [&'static str] {
        &[
            "Ask a seat for one, or type /remind 20m check the oven. It is a line in the conversation, with Cancel.",
            "When it is due, the seat that set it tells you; for one of yours, whoever spoke last. In a call you hear it.",
            "It goes off also when its conversation is closed. If the app was closed, it does when you start it again, and says that it is late.",
            "One set in a private answer is told to you alone.",
            "Seats can set five since your last message, so they cannot go on by themselves. Characters set none.",
        ]
    }

    fn with_projects(&self) -> bool {
        false
    }
}
