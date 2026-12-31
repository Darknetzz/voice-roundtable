//! Board: one document in a conversation that everyone in it writes on. The work is `board.rs`' and `turns.rs`';
//! here is what it is called, and whether it is on. It gives no tools: seats write a tag in their reply, so it works
//! with every model.

use super::Plugin;

pub const ID: &str = "board";

pub struct Board;

impl Plugin for Board {
    fn id(&self) -> &'static str {
        ID
    }

    fn name(&self) -> &'static str {
        "Board"
    }

    fn about(&self) -> &'static str {
        "One document in each conversation that you and the seats write together: plans, decisions, drafts."
    }

    fn icon(&self) -> &'static str {
        "lucide/clipboard-list"
    }

    fn tags(&self) -> &'static [&'static str] {
        &["conversations"]
    }

    fn since(&self) -> &'static str {
        "0.27.0"
    }

    fn features(&self) -> &'static [&'static str] {
        &[
            "It opens beside the messages, by its button at the top of the conversation. You can edit it there.",
            "Seats change it as they answer, a section at a time. Each change is a line in the conversation, where you see what it did and can undo it.",
            "Everyone in the conversation is sent all of it with every reply, up to 8,000 characters, so a long one costs tokens. It stays when older messages are no longer sent.",
            "A change made in a private answer is not carried out, since everyone would see it.",
            "It can be turned off in a conversation, under Instructions in its settings. Turning the plugin off deletes nothing.",
        ]
    }

    fn with_projects(&self) -> bool {
        false
    }
}
