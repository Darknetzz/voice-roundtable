//! TODOs: the comments left in the projects' files for later (`TODO`, `FIXME`, `HACK`, `XXX`),
//! listed for the user in a panel and for seats by a tool. Reads what seats may read, and
//! changes nothing.

use super::Plugin;
use crate::config::Config;
use crate::project::{self, Project};
use crate::workspace::{self, Actor, Op};
use anyhow::{Context, Result, bail};
use regex::Regex;
use serde::Serialize;
use serde_json::{Value, json};
use std::sync::LazyLock;

/// The most listed for one project in the panel, and for a seat before its answer is cut.
const MOST: usize = 1_000;
/// The most characters of a line that are kept.
const LINE: usize = 200;

/// In capitals and as whole words only, as they are written when meant as a mark.
static MARK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b(TODO|FIXME|HACK|XXX)\b").unwrap());

pub struct Todos;

/// A comment found.
#[derive(Serialize, Debug, PartialEq)]
struct Todo {
    /// Its file inside the project.
    path: String,
    /// Counted from 1.
    line: usize,
    /// Which of the words it is.
    mark: String,
    /// The line from that word on.
    text: String,
}

/// What a line says from its first mark on, if it has one.
fn marked(line: &str) -> Option<(&str, String)> {
    let mark = MARK.find(line)?;
    let text = line[mark.start()..].trim_end().trim_end_matches("*/").trim_end_matches("-->").trim_end();
    Some((mark.as_str(), text.chars().take(LINE).collect()))
}

/// The comments in a place of a project, and whether there are more than `MOST`.
fn found(root: &std::path::Path, place: &std::path::Path) -> (Vec<Todo>, bool) {
    let mut todos = Vec::new();
    for (file, text) in project::texts(place) {
        let path = file.strip_prefix(root).unwrap_or(&file).to_string_lossy().replace('\\', "/");
        for (n, line) in text.lines().enumerate() {
            let Some((mark, text)) = marked(line) else { continue };
            if todos.len() == MOST {
                return (todos, true);
            }
            todos.push(Todo { path: path.clone(), line: n + 1, mark: mark.into(), text });
        }
    }
    // As the folders are read is no order to show them in.
    todos.sort_by(|a, b| (&a.path, a.line).cmp(&(&b.path, b.line)));
    (todos, false)
}

impl Plugin for Todos {
    fn id(&self) -> &'static str {
        "todos"
    }

    fn name(&self) -> &'static str {
        "TODOs"
    }

    fn about(&self) -> &'static str {
        "Lists the TODO, FIXME, HACK and XXX comments in a conversation's projects, for you and for seats."
    }

    fn icon(&self) -> &'static str {
        "lucide/list-todo"
    }

    fn tags(&self) -> &'static [&'static str] {
        &["code"]
    }

    fn since(&self) -> &'static str {
        "0.11.0"
    }

    fn features(&self) -> &'static [&'static str] {
        &[
            "A TODOs tab beside Files lists them by file, with Files & editor on. A click opens the line.",
            "The list follows the files as they change.",
            "Seats can list them too, whether Files & editor is on or not.",
            "Files git ignores, .env files and keys are never read.",
        ]
    }

    fn tools(&self) -> Vec<(&'static str, &'static str, Value)> {
        vec![(
            "list",
            "Lists the TODO, FIXME, HACK and XXX comments in the projects, each with its file and line.",
            json!({ "type": "object", "properties": {
                "path": { "type": "string", "description": "Project, file or folder, such as myapp or myapp/src; empty for every project" },
            } }),
        )]
    }

    fn call(&self, projects: &[Project], tool: &str, arguments: &Value) -> Result<String> {
        if tool != "list" {
            bail!("there is no tool {tool}");
        }
        let mut lines = Vec::new();
        for (project, root, place) in project::places(projects, arguments["path"].as_str().unwrap_or(""))? {
            let (todos, more) = found(&root, &place);
            lines.extend(
                todos.iter().map(|todo| format!("{}/{}:{}: {}", project.name, todo.path, todo.line, todo.text)),
            );
            if more {
                lines.push(format!("… and more in {}: list a folder further down", project.name));
            }
        }
        Ok(if lines.is_empty() { "None found.".into() } else { project::cut(lines.join("\n")) })
    }

    fn command(&self, _: &Config, projects: &[Project], name: &str, arguments: Value) -> Result<Value> {
        if name != "list" {
            bail!("there is no command {name}");
        }
        workspace::allowed(Actor::User, Op::Read)?;
        let project =
            projects.get(arguments["project"].as_u64().unwrap_or(u64::MAX) as usize).context("that project is gone")?;
        let root = project.path.canonicalize().with_context(|| format!("{} is gone", project.name))?;
        let (todos, more) = found(&root, &root);
        Ok(json!({ "todos": todos, "more": more }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mark_is_a_word_in_capitals() {
        let text = |line| marked(line).map(|(mark, text)| format!("{mark}|{text}"));
        assert_eq!(text("    // TODO: tidy this").as_deref(), Some("TODO|TODO: tidy this"));
        assert_eq!(text("x(); /* FIXME later */").as_deref(), Some("FIXME|FIXME later"));
        assert_eq!(text("<!-- HACK -->").as_deref(), Some("HACK|HACK"));
        assert_eq!(text("# TODO(ada) é").as_deref(), Some("TODO|TODO(ada) é"));
        for line in ["let todo = 1;", "TODOS", "MY_TODO", "xXXXx", ""] {
            assert_eq!(text(line), None, "{line}");
        }
        assert_eq!(marked(&format!("TODO {}", "é".repeat(500))).unwrap().1.chars().count(), LINE);
    }

    #[test]
    fn comments_are_found_but_not_in_what_may_not_be_read() {
        let root = std::env::temp_dir().join(format!("roundtable-todos-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::create_dir_all(root.join("built")).unwrap();
        let write = |path: &str, text: &str| std::fs::write(root.join(path), text).unwrap();
        write(".gitignore", "built/\n");
        write("src/b.rs", "fn b() {}\n// TODO: second\n");
        write("a.rs", "// FIXME first\n\n// XXX and this\n");
        write("built/out.rs", "// TODO not this\n");
        write(".env", "# TODO nor this\n");
        write("picture.bin", "TODO\0");
        let projects = [Project::new("app", &root)];

        let all = Todos.call(&projects, "list", &json!({})).unwrap();
        assert_eq!(all, "app/a.rs:1: FIXME first\napp/a.rs:3: XXX and this\napp/src/b.rs:2: TODO: second");
        let some = Todos.call(&projects, "list", &json!({ "path": "app/src" })).unwrap();
        assert_eq!(some, "app/src/b.rs:2: TODO: second");
        assert_eq!(Todos.call(&projects, "list", &json!({ "path": "app/src/b.rs" })).unwrap(), some);
        for path in ["app/built", "app/.env", "app/..", "other"] {
            assert!(Todos.call(&projects, "list", &json!({ "path": path })).is_err(), "{path}");
        }

        let shown = Todos.command(&Config::default(), &projects, "list", json!({ "project": 0 })).unwrap();
        assert_eq!(shown["more"], false);
        assert_eq!(shown["todos"][2], json!({ "path": "src/b.rs", "line": 2, "mark": "TODO", "text": "TODO: second" }));
        assert!(Todos.command(&Config::default(), &projects, "list", json!({ "project": 1 })).is_err());
        let _ = std::fs::remove_dir_all(&root);
    }
}
