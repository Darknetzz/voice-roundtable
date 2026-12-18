//! Plugins: parts of the app built into it, each turned on or off in the settings
//! (`Config::plugins`). A plugin may give seats tools, which only read and name their paths as
//! `project.rs`' do, and may take commands from the page, which are the user's and go through
//! `workspace::allowed`. Nothing is loaded from outside the exe.

use crate::config::Config;
use crate::project::Project;
use anyhow::{Result, bail};
use serde::Serialize;
use serde_json::Value;

pub mod diagnostics;
pub mod git;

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
    /// The programs it runs, which the app does not bring.
    fn needs(&self) -> &'static str;
    /// What it does, a line for each thing, for its page in the settings.
    fn features(&self) -> &'static [&'static str];
    /// The tools a seat gets from it, named without the plugin's id: their descriptions and the
    /// JSON Schema of their arguments. They only read.
    fn tools(&self) -> Vec<(&'static str, &'static str, Value)> {
        Vec::new()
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
pub fn all() -> [&'static dyn Plugin; 2] {
    [&git::Git, &diagnostics::Diagnostics]
}

pub fn by_id(id: &str) -> Option<&'static dyn Plugin> {
    all().into_iter().find(|plugin| plugin.id() == id)
}

/// The ids of the plugins that are on.
pub fn on(config: &Config) -> Vec<String> {
    all().iter().filter(|p| config.plugins.get(p.id()).copied().unwrap_or(false)).map(|p| p.id().to_string()).collect()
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
    pub features: &'static [&'static str],
    /// The app's own version, which is the plugin's.
    pub version: &'static str,
    /// Whether it is on until the user says otherwise.
    pub by_default: bool,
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
            features: p.features(),
            version: env!("CARGO_PKG_VERSION"),
            by_default: defaults.iter().any(|id| id == p.id()),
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
    fn git_is_on_by_default() {
        assert_eq!(on(&Config::default()), ["git"]);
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
            assert!(number(plugin.since) <= number(plugin.version), "{id} came in a later version than this");
            assert!(!plugin.needs.is_empty() && !plugin.features.is_empty(), "{id}");
            assert_eq!(plugin.by_default, id == "git", "{id}");
            assert!(plugin.tools.iter().all(|(name, _)| name.starts_with(&format!("{id}_"))), "{id}");
        }
    }
}
