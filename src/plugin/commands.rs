//! Commands: a seat asks for one in a project's folder by a tag in its reply, and it runs once the user lets it, or by
//! itself where they said so (`Engine::may_command`). `commands.rs` runs it. No tools.

use super::Plugin;

pub const ID: &str = "commands";

pub struct Commands;

impl Plugin for Commands {
    fn id(&self) -> &'static str {
        ID
    }

    fn name(&self) -> &'static str {
        "Commands"
    }

    fn about(&self) -> &'static str {
        "Seats ask to run a command in a project, such as its tests, and read what it printed."
    }

    fn icon(&self) -> &'static str {
        "lucide/terminal"
    }

    fn tags(&self) -> &'static [&'static str] {
        &["code"]
    }

    fn since(&self) -> &'static str {
        "0.27.0"
    }

    fn features(&self) -> &'static [&'static str] {
        &[
            "The command is shown as it is, and runs when you press Run. The seat reads what it printed, and tells you.",
            "Always allow this lets that very command run by itself in that project, in this conversation. Any other still asks.",
            "Under Projects in a conversation's settings, one can be set to run every command without asking. A page or a file a seat reads could then trick it into running something harmful as you.",
            "After ten since your last message they wait for you either way, and one ends after ten minutes.",
            "A command runs as you, and is not held to the project's folder. What it prints, keys too, goes to the seats' models.",
            "Your own terminals stay yours: no seat sees or types in one.",
        ]
    }
}
