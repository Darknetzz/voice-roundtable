//! Markdown: `.md` files drawn as they read, beside their text in the editor or in its place.
//! The page draws them (`tauri/ui/plugins/markdown.js`); here is only what it cannot do itself,
//! read the project's pictures they show. Nothing is fetched from the web.

use super::Plugin;
use crate::backend;
use crate::config::Config;
use crate::project::Project;
use crate::workspace::{self, Actor};
use anyhow::{Context, Result, bail};
use serde_json::{Value, json};

pub struct Markdown;

impl Plugin for Markdown {
    fn id(&self) -> &'static str {
        "markdown"
    }

    fn name(&self) -> &'static str {
        "Markdown"
    }

    fn about(&self) -> &'static str {
        "Shows Markdown files in the editor as they read, beside their text or in its place."
    }

    fn icon(&self) -> &'static str {
        "lucide/book-open-text"
    }

    fn tags(&self) -> &'static [&'static str] {
        &["core"]
    }

    fn since(&self) -> &'static str {
        "0.25.0"
    }

    fn requires(&self) -> Option<&'static str> {
        Some("workspace")
    }

    fn features(&self) -> &'static [&'static str] {
        &[
            "A button over a Markdown file, or Ctrl+Shift+V, goes from its text to text and preview side by side, then to the preview alone.",
            "The preview follows what you type, saved or not.",
            "Links to other files of the project open in the editor, and those to the web in your browser.",
            "Pictures in the project are shown. Those on the web are left as links, so opening a file contacts no server.",
        ]
    }

    fn command(&self, _: &Config, projects: &[Project], name: &str, arguments: Value) -> Result<Value> {
        if name != "picture" {
            bail!("there is no command {name}");
        }
        let project = arguments["project"].as_u64().context("which project?")? as usize;
        let path = arguments["path"].as_str().context("which picture?")?;
        let (kind, bytes) = workspace::picture(projects, Actor::User, project, path)?;
        Ok(json!({ "type": kind, "data": backend::base64(&bytes) }))
    }
}
