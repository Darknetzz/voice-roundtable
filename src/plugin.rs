//! Plugins: parts of the app built into it, each turned on or off in the settings
//! (`Config::plugins`). A plugin may give seats tools, which only read and name their paths as
//! `project.rs`' do, and may take commands from the page, which are the user's and go through
//! `workspace::allowed`. Nothing is loaded from outside the exe.

use crate::config::Config;
use crate::project::Project;
use anyhow::{Result, bail};
use serde::Serialize;
use serde_json::Value;

pub mod board;
pub mod commands;
pub mod diagnostics;
pub mod dice;
pub mod git;
pub mod images;
pub mod markdown;
pub mod memories;
pub mod parts;
pub mod reminders;
pub mod todos;
pub mod web;

pub trait Plugin: Send + Sync {
    /// Its key in the settings, in commands from the page and in its tools' names.
    fn id(&self) -> &'static str;
    fn name(&self) -> &'static str;
    /// What it does, in a line, for the settings.
    fn about(&self) -> &'static str;
    /// The picture beside its name: `lucide/<name>`, as in `tauri/ui/icons/`.
    fn icon(&self) -> &'static str;
    /// What kind of plugin it is, in a word each, such as `core`.
    fn tags(&self) -> &'static [&'static str];
    /// The version of the app it first came in. It has none of its own: it is built in.
    fn since(&self) -> &'static str;
    /// The programs it runs, which the app does not bring. Empty for none.
    fn needs(&self) -> &'static str {
        ""
    }
    /// The plugin it is part of, by id: with that one off, it is off too.
    fn requires(&self) -> Option<&'static str> {
        None
    }
    /// What it does, a line for each thing, for its page in the settings.
    fn features(&self) -> &'static [&'static str];
    /// The tools a seat gets from it, named without the plugin's id: their descriptions and the
    /// JSON Schema of their arguments. They only read.
    fn tools(&self) -> Vec<(&'static str, &'static str, Value)> {
        Vec::new()
    }
    /// Whether its tools look at projects, and are offered with theirs. One whose tools do not is
    /// offered them in a way of its own (`project::Reach`).
    fn with_projects(&self) -> bool {
        true
    }
    /// Run one of its tools for a seat. An error is the tool's answer.
    fn call(&self, projects: &[Project], tool: &str, arguments: &Value) -> Result<String> {
        let _ = (projects, arguments);
        bail!("there is no tool {tool}")
    }
    /// Do what the page asks: always the user's doing.
    fn command(&self, config: &Config, projects: &[Project], name: &str, arguments: Value) -> Result<Value> {
        let _ = (config, projects, arguments);
        bail!("there is no command {name}")
    }
}

/// Every plugin there is.
pub fn all() -> [&'static dyn Plugin; 17] {
    [
        &parts::Voice,
        &parts::Scenarios,
        &parts::Workspace,
        &parts::Terminal,
        &parts::Handoff,
        &parts::Phone,
        &git::Git,
        &markdown::Markdown,
        &diagnostics::Diagnostics,
        &todos::Todos,
        &memories::Memories,
        &images::Images,
        &web::Web,
        &board::Board,
        &dice::Dice,
        &reminders::Reminders,
        &commands::Commands,
    ]
}

pub fn by_id(id: &str) -> Option<&'static dyn Plugin> {
    all().into_iter().find(|plugin| plugin.id() == id)
}

/// Whether what a plugin is made of is in this build: the phone's has no sound, windows or server.
fn is_built(id: &str) -> bool {
    let left_out = [
        ("voice", cfg!(feature = "voice")),
        ("workspace", cfg!(feature = "desk")),
        ("terminal", cfg!(feature = "desk")),
        ("phone", cfg!(feature = "phones")),
        ("web", cfg!(feature = "desk")),
        ("commands", cfg!(feature = "desk")),
    ];
    !left_out.contains(&(id, false))
}

/// Whether a plugin is on, and the one it is part of too.
pub fn is_on(config: &Config, id: &str) -> bool {
    let ticked = is_built(id) && config.plugins.get(id).copied().unwrap_or(false);
    ticked && by_id(id).is_some_and(|plugin| plugin.requires().is_none_or(|whole| is_on(config, whole)))
}

/// The ids of the plugins that are on.
pub fn on(config: &Config) -> Vec<String> {
    all().iter().map(|p| p.id()).filter(|id| is_on(config, id)).map(String::from).collect()
}

/// The ids of those that are on and have tools for seats that look at projects: all a seat's
/// backend is to know of.
pub fn for_seats(config: &Config) -> Vec<String> {
    let offers = |plugin: &dyn Plugin| plugin.with_projects() && !plugin.tools().is_empty();
    on(config).into_iter().filter(|id| by_id(id).is_some_and(offers)).collect()
}

/// A plugin as the settings show it.
#[derive(Serialize, Clone, PartialEq)]
pub struct Listed {
    pub id: &'static str,
    pub name: &'static str,
    pub about: &'static str,
    pub icon: &'static str,
    pub tags: &'static [&'static str],
    pub since: &'static str,
    pub needs: &'static str,
    /// The plugin it is part of, by id.
    pub requires: Option<&'static str>,
    pub features: &'static [&'static str],
    /// The app's own version, which is the plugin's.
    pub version: &'static str,
    /// Whether it is on until the user says otherwise.
    pub by_default: bool,
    /// Whether its tools need a project in the conversation.
    pub with_projects: bool,
    /// The tools seats get from it: `<id>_<tool>`, and what each does.
    pub tools: Vec<(String, &'static str)>,
}

pub fn listed() -> Vec<Listed> {
    let defaults = on(&Config::default());
    all()
        .iter()
        .map(|p| Listed {
            id: p.id(),
            name: p.name(),
            about: p.about(),
            icon: p.icon(),
            tags: p.tags(),
            since: p.since(),
            needs: p.needs(),
            requires: p.requires(),
            features: p.features(),
            version: env!("CARGO_PKG_VERSION"),
            by_default: defaults.iter().any(|id| id == p.id()),
            with_projects: p.with_projects(),
            tools: tools(&[p.id().to_string()]).into_iter().map(|(name, about, _)| (name, about)).collect(),
        })
        .collect()
}

/// The tools of the plugins named, each as `<id>_<tool>`.
pub fn tools(on: &[String]) -> Vec<(String, &'static str, Value)> {
    let plugins = on.iter().filter_map(|id| by_id(id));
    plugins
        .flat_map(|p| {
            p.tools().into_iter().map(move |(tool, about, schema)| (format!("{}_{tool}", p.id()), about, schema))
        })
        .collect()
}

/// Run a tool named `<id>_<tool>` of a plugin that is on. None if no plugin that is on has it.
pub fn call(projects: &[Project], on: &[String], name: &str, arguments: &Value) -> Option<Result<String>> {
    let (id, tool) = name.split_once('_')?;
    let plugin = on.iter().any(|on| on == id).then(|| by_id(id)).flatten()?;
    plugin.tools().iter().any(|(own, ..)| *own == tool).then(|| plugin.call(projects, tool, arguments))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plugins_tools_are_offered_only_while_it_is_on() {
        assert!(tools(&[]).is_empty());
        let names: Vec<String> = tools(&["git".into()]).into_iter().map(|(name, ..)| name).collect();
        assert!(names.contains(&"git_status".to_string()), "{names:?}");
        assert!(call(&[], &[], "git_status", &Value::Null).is_none());
        assert!(call(&[], &["git".into()], "git_push", &Value::Null).is_none());
        assert!(call(&[], &["git".into()], "git_status", &Value::Null).is_some());
    }

    #[test]
    fn the_parts_there_always_were_are_on_by_default() {
        let config = Config::default();
        assert_eq!(on(&config), ["voice", "scenarios", "workspace", "terminal", "handoff", "git", "markdown"]);
        // Only those with tools for projects are named to a seat's backend.
        assert_eq!(for_seats(&config), ["git"]);
        let config = Config { plugins: [("git".into(), true), (memories::ID.into(), true)].into(), ..config };
        assert_eq!((on(&config).len(), for_seats(&config)), (2, vec!["git".to_string()]));
    }

    #[test]
    fn what_is_part_of_a_plugin_is_off_with_it() {
        let mut config = Config::default();
        config.plugins.insert("diagnostics".into(), true);
        assert!(is_on(&config, "terminal") && is_on(&config, "diagnostics"));
        config.plugins.insert("workspace".into(), false);
        assert_eq!(on(&config), ["voice", "scenarios", "handoff", "git"]);
        assert!(!is_on(&config, "nothing"));
    }

    #[test]
    fn every_plugin_is_in_the_default_settings() {
        let config = Config::default();
        assert_eq!(config.plugins.len(), all().len());
        assert!(all().iter().all(|plugin| config.plugins.contains_key(plugin.id())));
    }

    #[test]
    fn every_plugin_has_what_its_page_shows() {
        let number = |version: &str| -> Vec<u32> { version.split('.').map(|n| n.parse().unwrap()).collect() };
        let icons = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tauri/ui/icons");
        for plugin in listed() {
            let id = plugin.id;
            assert!(icons.join(format!("{}.svg", plugin.icon)).is_file(), "{id}: no icon {}", plugin.icon);
            assert!(!plugin.tags.is_empty(), "{id}: no tags");
            assert_eq!(crate::config::tags(plugin.tags), plugin.tags, "{id}: tags not tidy");
            assert_eq!(number(plugin.since).len(), 3, "{id}");
            // One not released yet comes with the next version.
            let now = number(plugin.version);
            assert!(number(plugin.since) <= vec![now[0], now[1] + 1, 0], "{id} came in a later version than this");
            assert!(!plugin.features.is_empty(), "{id}");
            assert!(plugin.requires.is_none_or(|whole| whole != id && by_id(whole).is_some()), "{id}");
            assert!(plugin.tools.iter().all(|(name, _)| name.starts_with(&format!("{id}_"))), "{id}");
        }
    }
}
