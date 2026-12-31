# Plugins

A plugin is a part of the app that can be turned off: Settings → Plugins has a switch for each,
and a page of its own with what it does, its settings and its facts. Plugins are built into the exe. Nothing is loaded from
outside it, so a new plugin is a change to this repository, compiled in like any other.

Eleven are whole plugins: Git (`src/plugin/git.rs`, `tauri/ui/plugins/git.js`), the example to copy,
Diagnostics (`src/plugin/diagnostics.rs`, `tauri/ui/plugins/diagnostics.js`), TODOs
(`src/plugin/todos.rs`, `tauri/ui/plugins/todos.js`), the smallest, Markdown (`src/plugin/markdown.rs`,
`tauri/ui/plugins/markdown.js`), which draws previews in the editor, Memories (`src/plugin/memories.rs`,
`tauri/ui/memories.js`), which is not about projects, Web (`src/plugin/web.rs`, `src/web.rs`, `tauri/ui/web.js`),
whose tools the app runs itself once you allow the site, Board (`src/plugin/board.rs`, `src/board.rs`,
`tauri/ui/board.js`), which seats change by a tag in a reply, without a tool, Dice & calculator
(`src/plugin/dice.rs`, `src/sums.rs`), Reminders (`src/plugin/reminders.rs`, `src/reminders.rs`) and Commands
(`src/plugin/commands.rs`, `src/commands.rs`), by a tag as well, and Images (`src/plugin/images.rs`), which draws what seats
describe in their replies: its page is all in `settings.js`.

The others are parts of the app that can be turned off (`src/plugin/parts.rs`): only their names and
descriptions are there, and their code is where it always was. See [A part of the app](#a-part-of-the-app).

A plugin can have up to three parts, all optional:

| Part | Where | Who uses it | What it may do |
|---|---|---|---|
| Seat tools | `Plugin::tools`, `Plugin::call` | the seats, beside `project list`, `read` and `search` | read only |
| Commands | `Plugin::command` | the page, for the user | anything `workspace::allowed` lets the user do |
| Page part | `tauri/ui/plugins/<id>.js` | the user | draw through the `work` hooks |

## The Rust side

`src/plugin.rs` holds the trait and the list:

```rust
pub trait Plugin: Send + Sync {
    fn id(&self) -> &'static str;      // key in the settings, in commands, in tool names
    fn name(&self) -> &'static str;    // shown in the settings
    fn about(&self) -> &'static str;   // one line, shown in the settings
    fn icon(&self) -> &'static str;    // "lucide/<name>", on its tile
    fn tags(&self) -> &'static [&'static str]; // its kind, such as "core"
    fn since(&self) -> &'static str;   // the app version it first came in
    fn needs(&self) -> &'static str { "" } // the programs it runs, which the app does not bring
    fn with_projects(&self) -> bool { true } // false: its tools need no project, and it offers them by itself
    fn requires(&self) -> Option<&'static str> { None } // the plugin it is part of, by id
    fn features(&self) -> &'static [&'static str]; // what it does, a line each, on its page
    fn tools(&self) -> Vec<(&'static str, &'static str, Value)> { Vec::new() }
    fn call(&self, projects: &[Project], tool: &str, arguments: &Value) -> Result<String> { .. }
    fn command(&self, config: &Config, projects: &[Project], name: &str, arguments: Value) -> Result<Value> { .. }
}

pub fn all() -> [&'static dyn Plugin; 17] {
    [&parts::Scenarios, /* the app's other parts, */ &git::Git, &markdown::Markdown, &diagnostics::Diagnostics, &todos::Todos, &memories::Memories, &images::Images, &web::Web, &board::Board, &dice::Dice, &reminders::Reminders, &commands::Commands]
}
```

A plugin is a unit struct in `src/plugin/<id>.rs`, declared with `pub mod <id>;` in
`plugin.rs` and added to `all()` (the array's length with it).

The functions around it:

| Function | Does |
|---|---|
| `plugin::all()` | Every plugin there is |
| `plugin::by_id(id)` | One of them |
| `plugin::is_on(&config, id)` | Whether one is on, and the one it `requires` too |
| `plugin::on(&config)` | The ids of those that are on (`[plugins]` in `roundtable.toml`; one not listed there is as in `Config::default()`) |
| `plugin::for_seats(&config)` | Those of them that have tools: what a seat's backend is given |
| `plugin::listed()` | What the settings window shows of each (`meta.plugins`): the above, the app's version, whether it is on by default, and its seat tools |
| `plugin::tools(on)` | The tools of the plugins that are on, each named `<id>_<tool>` |
| `plugin::call(projects, on, name, args)` | Runs `<id>_<tool>` if a plugin that is on has it; `None` otherwise |

### The id

Lower case, no `_`: a tool's name is split at its first `_` to find the plugin
(`git_status` is tool `status` of `git`). The id is also the key under `[plugins]`, the
`id` of the `plugin` command and the plugin's settings page (`plugin-<id>`).

### Its page in the settings

Most of the page comes from the trait: the icon, `tags`, `about`, `features`, `needs`, `since` and the
seat tools. A plugin has no version of its own, since it is updated with the app: the page shows
the app's. `since` is the version the plugin is released in, never a later one than the app's
(a test checks), so a new plugin's is set when that release is made, and is the current version
until then.

`tags` are the plugin's own, set in code and shown beside its name; the user does not edit them.
`core` marks the plugins that belong to working on a project's code and are kept up with the app,
as Git and Diagnostics are.

The drawing on the page is a function in `settings.js`, listed in `PLUGIN_ART` by id: a piece of
the window made of plain elements (`artwork`, `part`, `bar`), coloured by the theme's variables.
A plugin not listed there has none.

### Seat tools

`tools()` returns each tool's name (without the id), a one-line description for the model and
the JSON Schema of its arguments. `call()` runs one. An `Err` is not a failure of the reply: its
text is the tool's answer, for the model to read, so say what was wrong and what to try instead.

A plugin whose tools are not about projects says so with `with_projects()`: `for_seats` leaves it out, and what
its tools need goes in a field of `project::Reach`, as Memories does with `Reach::memories`.

A tool that has to ask the user, or needs the settings, cannot do it where it runs. Web's tools leave what they want in
a folder (`web::Asker`), which `Engine::surf` looks through; the app does the work and writes the answer there. The whole
of it has to be done within a minute (`web::LIMIT`), after which the CLIs give up on a tool.

The tools are offered with the projects' own, only while the plugin is on and the conversation
has projects, and never to a seat whose server has `tools = false`:

- The CLIs (Claude, GPT, Grok) reach them through the project MCP server: the exe started with
  `--serve-project`, a `--plugin <id>` for each plugin that is on, the other conversations where
  those are open to seats, and the projects (`project::command`). The CLIs are allowed the tools by name (`project::tool_names`), so a new
  tool needs no change in `backend.rs`.
- The API seats (`api.rs`) get them from `project::tools` and run them through
  `project::call`, in the app itself.

Either way `call` is given the projects and the arguments, not the settings, and for a CLI it runs in
a process of its own: nothing the plugin holds in memory in the window is there. What a command finds
and a seat should read is kept in a file, as Diagnostics keeps its last report in the temp folder
(`keep`, `cached`).

Rules for a seat tool:

- **It only reads.** A seat changes no file and runs nothing that does; that is
  `workspace::allowed`'s policy (`Seat` may only `List` and `Read`). A tool that would write is
  not a seat tool: make it a command, or change `allowed` first, deliberately.
- Paths start with the project's name, as in `project.rs` (`myapp/src/main.rs`), and stay
  inside the project, with nothing `project::denied` (`.git`, `.env`, keys, `providers.toml`,
  ...). Git does this with `named` and `checked`; a plugin that reads files goes through
  `project::resolve`, which also leaves out what git ignores.
- Cap the answer: `git.rs` cuts it at 20,000 characters, as `project.rs` does.
- A program it runs is started with `backend::quiet` (no console window) and without
  `backend::withheld()` (the `CLAUDE*` variables), and must never stop to ask for anything:
  stdin from null, prompts off (`GIT_TERMINAL_PROMPT=0`, `GCM_INTERACTIVE=never` for git).
- Secrets never go on a command line or into an answer.

Each tool a seat uses becomes a line in the conversation ("Claude used git status"), as with
connectors.

### Commands

`command()` does what the page asks, and is always the user's doing. The window has one Tauri
command for every plugin, `plugin` (`tauri/src/workspace.rs`):

```js
invoke("plugin", { id: "git", name: "status", args: { project: 0 } })
```

It refuses a plugin that is off, takes the projects of the conversation on screen, and runs
`command` off the window's thread without holding the engine's lock, so a slow push does not
freeze the call. What `command` returns is sent back as JSON; an `Err` is its message.

Rules for a command:

- Start each one with `workspace::allowed(Actor::User, op)` for what it does: `Op::Read` or
  `List` to look, `Write`, `Create`, `Rename`, `Delete` for files, and a new `Op` for anything
  else (Git added `Stage`, `Commit`, `Push`, `Fetch`, `Pull`; Diagnostics added `Check`). Those are the user's alone, and the one
  policy is where that is written down.
- The page names a project by its index in `Engine::projects` (`args.project`) and a path
  inside it, never by a path of the disk. Check the path as a seat's would be checked.
- Take only plain values in `args` and check their size (a commit message is capped at
  10,000 characters).
- Do not add a Tauri command of the plugin's own: `plugin` is the one door, so the page needs
  no new permission.

### Settings

`[plugins]` in `roundtable.toml` turns each on or off (`Config::plugins`, a map from id to
bool). A plugin that is on by default is put in that map in `Config::default()` and in
`roundtable.example.toml`; the test `the_shipped_settings_file_is_the_defaults` checks they
agree. One that is off by default goes in both too, as `false`. The test
`the_parts_there_always_were_are_on_by_default` in `plugin.rs` names those that are on: add another
that is.

A plugin with settings of its own gets a table of its own (Git's is `[git]`, `config::Git`):

1. A struct in `config.rs` with `#[serde(default, deny_unknown_fields)]` and a `Default`, as a
   field of `Config`. Keep what the settings window could send in range in `Config::tidy`
   (as `fetch_mins` at `MAX_FETCH_MINS`).
2. The same in `Config::default()` and, commented, in `roundtable.example.toml`.
3. The page that edits them: a function in `settings.js`, listed in `PLUGIN_PAGES` by id. It
   is drawn on the plugin's own page, under Settings. The button in the list counts
   its rows (`settingCount`), so drawing it must ask the app nothing. A plugin not in `PLUGIN_PAGES` is said to
   have no settings.
4. If the page needs them, a field in the window's state (`View` in `src/view.rs`, as
   `git: config.git`), read there as `view.<id>`.

## The page side

The plugin's script is `tauri/ui/plugins/<id>.js`, loaded in `index.html` after `workspace.js`,
`editor.js` and `terminal.js` (which set up the hooks it uses) and before `settings.js`. It is
one function that runs once:

```js
(() => {
  const work = window.work;
  const ID = "git";
  const on = () => pluginOn(ID) && pluginOn("workspace");
  const call = (name, args) => invoke("plugin", { id: ID, name, args });
  // push onto the hooks below
})();
```

`view` is the window's latest state; `view.plugins` holds the ids of the plugins that are on, which
`pluginOn(id)` looks in. The hooks draw in the pane of Files & editor (`workspace`), which can be off too:
a plugin of no use without it `requires` it, as Diagnostics does; one with seat tools of its own, as Git,
asks for both here.
The script runs whether its plugin is on or not, so every hook checks `on()` and draws nothing
while it is off.

### Hooks on `window.work`

| Hook | Called | With | Returns |
|---|---|---|---|
| `states` | after every new state, once the tree is drawn | nothing (read `view`) | nothing |
| `resets` | when the conversation or its projects change: what was known is of other folders | nothing | nothing |
| `changes` | when files changed on disk | `[project, folder]` pairs | nothing |
| `moved` | when the user renamed something in the tree | `(project, from, to)` | nothing |
| `gone` | when the user deleted something in the tree | `(project, path)` | nothing |
| `marks` | for each row of the tree as it is drawn | `(project, path, dir)` | `{ className, letter, title }` or nothing |
| `saved` | when a file was saved in the editor | `(project, path)` | nothing |
| `lints` | for each file open in the editor, to mark its problems | `(project, path)` | `[{ line, col, end_line, end_col, severity, message, source }]`, counted from 1; `severity` is `error`, `warning` or `info` |
| `previews` | holds how kinds of files are drawn as they read, beside their text or in its place. The editor has the button, the layout and the wait for a pause in the typing | `draw(box, { project, path, text })`, with the text as typed | `{ id, on(), takes(language), draw }`; `language` is a name in `LANGUAGES` in `editor.js` |
| `panels` | holds panels, not functions: each is a tab over the tree beside Files | | `{ id, name, icon, element, on() }` |

And what a plugin can call:

| Call | Does |
|---|---|
| `work.repaint()` | Draw the tree again, as when the plugin's marks changed |
| `work.relint()` | Ask `lints` again for the open files, as when a check is done |
| `work.repreview()` | Draw the preview on show again, as when a picture in it changed |
| `work.showSide(id)` | Show the tree (`"files"`) or a panel by its id |
| `work.openFile(project, path, line, col)` | Open a project's file in the editor, at a line and column if given |
| `work.openTerminal(project, path)` | Open a terminal in a folder of a project, for the user |
| `work.openText(key, project, title, text, language, focus)` | Show text read-only in an editor tab of its own; `key` finds it again, `language` is a file name its colours are told by (`"x.diff"`). An open tab gets the new text, and is shown only if `focus` |
| `work.openDiff(key, project, title, text, path, focus)` | The same for a `git diff`, drawn as the Git settings say (`view.git.diff`) |
| `work.textOpen(key)` | Whether such a tab is still open |
| `make`, `el`, `symbol`, `squareButton`, `leaf`, `folderOf`, `plural`, `ask`, `askDelete`, `toast` | Global, from `dom.js`: an element with a class or with properties, an icon element, a square icon button, the last part of a path and its folder, "3 errors", a question with buttons, the question before something is deleted, a note that something went wrong |

The `files` event (`listen("files", ...)`) says files changed in the projects' folders. The
watch reports changes to `.git/HEAD`, `index` and `refs` as the folder `.git`, so a commit made
in a terminal reaches a plugin too.

Rules for the page part:

- Text from a project, from git or from a model reaches the page as `textContent` or in the
  editor (`openText`, `openDiff`), never as HTML. A preview that must be HTML goes through what
  `draw` in `markdown.js` does: DOMPurify, then a document that fetches nothing, and only then the page.
- No paths of the disk: projects by index, paths inside them.
- No new Tauri permission and no change to the content security policy. Colours are the
  theme's CSS variables, styles go in `style.css`.
- Icons are vendored files: `lucide/<name>` or `brands/<name>`.

## Adding a plugin

1. `src/plugin/<id>.rs`: a unit struct implementing `Plugin`, with unit tests of its tools
   and commands (see `git.rs`, which makes a repository in a temp folder).
2. `src/plugin.rs`: `pub mod <id>;` and an entry in `all()`.
3. `roundtable.example.toml` and `Config::default()`: its line under `[plugins]`, and a table
   of its own if it has settings.
4. A new `Op` in `workspace.rs` for each kind of change its commands make, with its place in
   `guard`'s match. `allowed` already lets only the user do what is not `List` or `Read`.
5. `tauri/ui/plugins/<id>.js`, a `<script>` for it in `index.html`, styles in `style.css`.
6. In `settings.js`, its settings (`PLUGIN_PAGES`), if it has any, and its drawing (`PLUGIN_ART`).
7. `CHANGELOG.md`, the plugin's section in `README.md`, and the layout table in `AGENTS.md`.
8. `cargo check --workspace --all-targets` and the plugin's own tests, then push: CI runs clippy and the full
   suite ("Testing a change" in `AGENTS.md`).

## A part of the app

Something the app always had can be made one to turn off without moving its code:

1. A unit struct in `src/plugin/parts.rs` with its name and what it does, in `all()`, on by default. Phone is off, since it opens a port: such a
   part also keeps this computer's own choice when a backup is imported (`merged` in `src/backup.rs`).
2. Where the part is entered, ask whether it is on: `plugin::is_on(&config, id)` in Rust, `pluginOn(id)`
   in the page (what the window was last told) and `pluginSet(id)` in `settings.js` (the settings
   being edited). Its Tauri commands start with `call.needs(id)?`, so a page that is behind gets an
   error, not the part.
3. A settings page of its own goes in `PLUGIN_OWNS` in `settings.js`: it leaves the sidebar and the search
   while the part is off.
4. Nothing the user made with it is deleted or hidden for good, and it comes back without a restart.

## Git, as a worked example

| Part | Git |
|---|---|
| Seat tools | `git_status` (branch and changed files of each project), `git_log` (latest commits of a project, file or folder), `git_diff` (unstaged, staged, or a commit's changes) |
| Commands | `status`, `diff` (also of an untracked file), `stage`, `unstage`, `commit`, `push`, `fetch`, `sync` |
| Settings | `[git]`: `diff` (`plain`, `lines`, `words` or `split`), `fetch_mins` (0 never) |
| Page | marks on changed files in the tree, a Changes panel, diffs in the editor, a periodic fetch |

How it keeps to the rules:

- Every git run has `-c core.fsmonitor=false`, no pager, no colour, no prompt, and reads with
  `--no-optional-locks`, so a status never touches the index and wakes the watch.
- Every pathspec leaves out the names `project::denied` refuses (`excluded`); the two lists
  are kept together. A path is taken literally (`:(literal)`), never as a pattern.
- A project in a folder of a larger repository sees only its own files
  (`rev-parse --show-prefix`), and paths are given inside the project.
- `commit` reads its message from stdin (`-F -`), never from the command line.
- `fetch` runs with `GCM_INTERACTIVE=never` and `--no-write-fetch-head`: a remote that needs a
  password fails and says so, under the project in the Changes panel.
- `sync` only goes forward: a fetch, then `merge --ff-only` or `push`, and neither when both
  ends have commits of their own.
