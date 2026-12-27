//! The parts of the app that were there before plugins were, and can be turned off like one:
//! what each is called and does. Their code is where it always was; what asks whether one is on
//! (`plugin::is_on`, `pluginOn` in the page) is the few places it is entered by.

use super::Plugin;

pub struct Scenarios;

impl Plugin for Scenarios {
    fn id(&self) -> &'static str {
        "scenarios"
    }

    fn name(&self) -> &'static str {
        "Scenarios"
    }

    fn about(&self) -> &'static str {
        "Characters, the rules they share and an opening, kept to start conversations from."
    }

    fn icon(&self) -> &'static str {
        "lucide/drama"
    }

    fn tags(&self) -> &'static [&'static str] {
        &["roleplay"]
    }

    fn since(&self) -> &'static str {
        "0.7.0"
    }

    fn features(&self) -> &'static [&'static str] {
        &[
            "The masks button beside New conversation starts a scenario or imports a folder of characters.",
            "Settings, Scenarios is where they are made and changed.",
            "Turned off, the scenarios you have are kept, and conversations started from one go on as they were.",
        ]
    }
}

pub struct Workspace;

impl Plugin for Workspace {
    fn id(&self) -> &'static str {
        "workspace"
    }

    fn name(&self) -> &'static str {
        "Files & editor"
    }

    fn about(&self) -> &'static str {
        "The files of a conversation's projects as a tree, and an editor to work on them."
    }

    fn icon(&self) -> &'static str {
        "lucide/folder-tree"
    }

    fn tags(&self) -> &'static [&'static str] {
        &["core"]
    }

    fn since(&self) -> &'static str {
        "0.6.0"
    }

    fn features(&self) -> &'static [&'static str] {
        &[
            "The files open beside the conversation, by a click on its projects or with Ctrl+B.",
            "A click on a file opens it in the editor, in tabs, with syntax colours.",
            "Git's Changes, Diagnostics' Problems and the terminals sit in the same pane, so they go with it.",
            "Turned off, the seats can still read the projects.",
        ]
    }
}

pub struct Terminal;

impl Plugin for Terminal {
    fn id(&self) -> &'static str {
        "terminal"
    }

    fn name(&self) -> &'static str {
        "Terminal"
    }

    fn about(&self) -> &'static str {
        "A shell of yours in a project's folder, in tabs under the editor or the conversation."
    }

    fn icon(&self) -> &'static str {
        "lucide/square-terminal"
    }

    fn tags(&self) -> &'static [&'static str] {
        &["core"]
    }

    fn since(&self) -> &'static str {
        "0.6.0"
    }

    fn requires(&self) -> Option<&'static str> {
        Some("workspace")
    }

    fn features(&self) -> &'static [&'static str] {
        &[
            "Open terminal here, on a folder in the tree, starts one there.",
            "It is yours alone: no seat types in it or is sent what it prints.",
            "Turning it off closes the terminals that are open, and stops what runs in them.",
        ]
    }
}

pub struct Handoff;

impl Plugin for Handoff {
    fn id(&self) -> &'static str {
        "handoff"
    }

    fn name(&self) -> &'static str {
        "Code hand-off"
    }

    fn about(&self) -> &'static str {
        "Work on a project's code, handed by you or a seat to Claude Code or Codex."
    }

    fn icon(&self) -> &'static str {
        "lucide/hammer"
    }

    fn tags(&self) -> &'static [&'static str] {
        &["code"]
    }

    fn since(&self) -> &'static str {
        "0.5.0"
    }

    fn needs(&self) -> &'static str {
        "The claude or codex CLI, signed in"
    }

    fn features(&self) -> &'static [&'static str] {
        &[
            "A seat writes down the work, and it runs once you press Run, or by itself where you say so. You can hand over work yourself under Projects.",
            "The code agent works in the project's folder with your own settings for it, and its report comes back to the conversation.",
            "Turned off, seats are not told they can hand work over. Work that is running finishes.",
        ]
    }
}

pub struct Voice;

impl Plugin for Voice {
    fn id(&self) -> &'static str {
        "voice"
    }

    fn name(&self) -> &'static str {
        "Voice"
    }

    fn about(&self) -> &'static str {
        "Calls: you talk, and the seats answer out loud."
    }

    fn icon(&self) -> &'static str {
        "lucide/audio-lines"
    }

    fn tags(&self) -> &'static [&'static str] {
        &["core"]
    }

    fn since(&self) -> &'static str {
        "0.2.0"
    }

    fn needs(&self) -> &'static str {
        "A microphone, and the speech model and voices in the models folder"
    }

    fn features(&self) -> &'static [&'static str] {
        &[
            "Start call opens the microphone. What you say is written down on this computer, and replies are spoken in each seat's own voice.",
            "Turned off, everything is typed and read. There is no call button, and seats have no voice or speed to set.",
            "The speech model and the voices are not loaded then, which leaves their graphics memory to local models.",
        ]
    }
}

pub struct Phone;

impl Plugin for Phone {
    fn id(&self) -> &'static str {
        "phone"
    }

    fn name(&self) -> &'static str {
        "Phone"
    }

    fn about(&self) -> &'static str {
        "Your conversations and calls on a phone, over your own network or a VPN into it."
    }

    fn icon(&self) -> &'static str {
        "lucide/smartphone"
    }

    fn tags(&self) -> &'static [&'static str] {
        &["network"]
    }

    fn since(&self) -> &'static str {
        "0.13.0"
    }

    fn needs(&self) -> &'static str {
        "The Android app on the phone"
    }

    fn features(&self) -> &'static [&'static str] {
        &[
            "Read and write in your conversations, attach files, and hold a call with the phone as microphone and loudspeaker.",
            "Settings, Phone is where phones are paired and removed. This computer has to be on, with this app open.",
            "It opens a port that answers paired phones only. A firewall may have to let it through (Windows asks): allow private networks.",
            "Turned off, the port is closed and phones are cut off. Those that are paired are kept for when it is on again.",
        ]
    }
}
