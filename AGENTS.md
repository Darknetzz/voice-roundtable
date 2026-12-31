# AGENTS.md

Voice Roundtable: a desktop app for Windows and Linux (Rust 2024) where one person talks and Claude, GPT
and Grok (through their CLIs) and Gemini, DeepSeek, Ollama and any other server (through an API) answer out loud, each of them in one seat or several. A conversation's seats can read its code projects and hand changes to Claude Code or Codex. The window is a Tauri 2 webview. `README.md` describes what the
app does and how to build it; this file is what to know before changing the code.

## Commands

```powershell
cargo fmt --all                          # rustfmt.toml: max_width 120, use_small_heuristics "Max"
cargo check --workspace --all-targets    # before a push, with fmt and the tests of what changed ("Testing a change")
cargo test -p roundtable --lib turns::   # the tests of one module
cargo clippy --all-targets --workspace   # CI runs this on every push: a warning fails it
cargo test --workspace                   # and this: turn rules, speech detector, text handling, config, API and MCP parsing
cargo run --release                      # the app (Tauri window), `roundtable.exe`
cargo run --release -p roundtable -- --live "Claude, hi"   # real models, text only, no window
cargo run --release -p roundtable -- --live --project . "Claude, what does src/turns.rs do?"   # seats read a folder
cargo run --release -p roundtable -- --handoff [--fork] [--model m] [--thinking level] <folder> claude|codex [session] "work"   # a code agent works there
cargo run -p roundtable --bin roundtable-check -- --probe <seat> [--runs N] [--show] [--memories] [--reacts] [--summary] [--open-notes] [--tags]   # fixed scenes to one seat's model: how its replies break the form
cargo run -p roundtable --bin roundtable-check -- --phone "<link>" ["text"]   # pairs with the open app as a phone would, by the link its Phone page copies
scripts/linux.sh <any cargo command>     # on Linux: cargo without the Windows folders of .cargo/config.toml
cargo run --release -p roundtable-server -- <folder>   # no window, for phones alone; on Linux set CARGO_TARGET_DIR
cd android; ./gradlew check assembleRelease      # the Android app: tests, lint (warnings are errors), builds, with the engine in it (cargo-ndk)
cargo ndk -t arm64-v8a clippy -p roundtable-android   # the engine as the phone has it, without voice, desk and phones (ANDROID_NDK_HOME)
node --test scripts/ui-tests/settings.test.js   # the settings window opened, left or closed before the app has answered
node --test scripts/ui-tests/drafts.test.js     # what is typed stays with its conversation
node --test scripts/ui-tests/memories.test.js   # the card of a memory a seat proposes
node --test scripts/ui-tests/web.test.js        # the card of a site a seat waits to open
node --test scripts/ui-tests/asks.test.js       # the lines of a reminder and a command
node --test scripts/ui-tests/board.test.js      # the board: read, typed on, its changes undone
node --test scripts/ui-tests/messages.test.js   # messages taken back, edited and deleted
node --test scripts/ui-tests/reactions.test.js  # reactions on a message, and what a click sends
node --test scripts/ui-tests/names.test.js      # names as links: the status, @tags, you
node --test scripts/ui-tests/lists.test.js      # tags' colours and the headings of lists
node --test scripts/ui-tests/selection.test.js  # all of a group archived or deleted
node --test scripts/ui-tests/markdown.test.js  # the Markdown preview: where links lead, headings
node --test scripts/ui-tests/undo.test.js      # undo and redo in the text boxes
node --test scripts/ui-tests/selects.test.js   # a select opens the app's own list
node --test scripts/ui-tests/links.test.js     # links in messages: opened, or said why not
node --test scripts/ui-tests/globals.test.js   # no two functions of the page with one name
python scripts/release.py 0.5.0          # bump, push, wait for CI, then tag and publish its files on GitLab and GitHub
```

There is no Node, bundler or `tauri-cli`: the page in `tauri/ui/` is plain files that
`cargo build` puts into the exe. Only `scripts/editor.ps1` and the page's tests in
`scripts/ui-tests/` need Node.

Build output goes to `D:/Temp/rt`, not `target/` (see `.cargo/config.toml`): whisper.cpp's
shader build passes Windows' 260-character path limit otherwise. The first build compiles
whisper.cpp and takes several minutes.

`--selftest`, `--say` and `--hear` need the files in `models/` (git-ignored, about 2 GB).
`--live` and the app need the `claude`, `codex` and `grok` CLIs signed in, and for Gemini or
DeepSeek seats a `providers.toml`. `--probe` is how a change to the prompts is measured: run it on a
small model's seat before and after. The checks are
a program of their own, `roundtable-check` (`src/main.rs`), with no window.

## Testing a change

The full suite is GitLab CI's job, not this PC's: several sessions work here at once, beside other projects that need the memory.

- Before a push: `cargo fmt --all`, `cargo check --workspace --all-targets`, the tests of the modules that changed, and
  for a change in `tauri/ui/` the page's tests (`node --test scripts/ui-tests/*.test.js`).
- Build in the shared `D:/Temp/rt`. A `CARGO_TARGET_DIR` of your own compiles every dependency again, while in the
  shared one cargo has builds wait for each other.
- After the push, find the commit's pipeline on gitlab.kriss.li (`kriss/voice-roundtable`; the mirror can take some minutes) and
  wait for its `test` stage in the background. The change is done when that is green: until then say that it is pending.
- Red: fix it at once, with a new commit. Cancelled by a newer push: the newer pipeline counts.
- Run the full suite here only when CI cannot be reached. A release has CI run it too.

## Layout

| File | Job |
|---|---|
| `src/turns.rs` | Who answers, in what order, the reply cap. Pure state machine. |
| `src/summary.rs` | The summary of what seats are no longer shown (`Summary`, in `Turns`): how far it is written, what its writer is told, what drops it. Pure; `Engine::summarise` runs it. |
| `src/board.rs` | The board of a conversation (`Board`, in `Turns`): its sections, what a seat's `<board>` tag does to one, undo, the user's own edit merged with what changed meanwhile. Pure. |
| `src/votes.rs` | A vote (`/vote`): its question and choices read, a reply read as a ballot, the count. Pure; `Turns::poll` runs it. |
| `src/news.rs` | What there is to tell of a conversation nobody is looking at (`Told::news`), for a notification. Pure. |
| `src/command.rs` | Commands typed in the message box (`/me`, `/it`, `/ooc`, `/roll`, `/vote`, `/remind`, `/to`, `/next`), read; `Engine::command` carries them out. Pure. |
| `src/backend.rs` | Runs `claude` / `codex` / `grok`, one process per reply (`Backend` trait); `Source` picks CLI or API |
| `src/prompt.rs` | A seat's system prompt, block by block (`TEXTS`), each with the setting it is there for, and the user's own wordings (`Config::prompt`, a conversation's `wordings`). Pure. |
| `src/api.rs` | Gemini, DeepSeek and other servers: one request per reply, and its tool loop. Requests in chat completions' form |
| `src/api/messages.rs`, `responses.rs` | The same put in Anthropic's Messages format and OpenAI's and xAI's Responses format, and their answers read. Pure. |
| `src/attach.rs` | Files on a message, yours or a seat's (`<file>`): checked by their bytes, kept in `conversations/<id>/`, written out for a reply |
| `src/mcp.rs` | MCP client over HTTP for `api.rs`: lists and calls the listed tools only |
| `src/project.rs` | A conversation's projects: `list`, `read`, `search` kept inside their folders, and the stdio MCP server that offers them to the CLIs |
| `src/handoff.rs` | Work handed to a project's code agent: Claude Code (`acceptEdits`) or Codex (`workspace-write`) run in its folder, resumed by session |
| `src/terminal.rs` | Terminals in a project's folder: a shell on a pseudo-terminal (`portable-pty`, ConPTY), opened, typed into, resized and stopped by number (`Terminals`) |
| `src/workspace.rs` | The projects' files as the user works on them in the window: list a folder, read, write, create, rename, delete (recycle bin), every path through `guard` and every operation through `allowed(Actor, Op)`; the watch on the projects' folders |
| `src/plugin.rs` | Plugins built into the app (`Plugin` trait, `all`), on or off by `Config::plugins`: tools for seats, commands from the page |
| `src/plugin/parts.rs` | The app's own parts that can be turned off (Voice, Scenarios, Files & editor, Terminal, Code hand-off, Phone): what each is called and does, no code |
| `src/plugin/git.rs` | Git: status, log and diffs read with the user's `git`, for seats and the page; stage, commit, push, fetch and sync for the user |
| `src/plugin/diagnostics.rs` | Diagnostics: cargo check or clippy, tsc, eslint and ruff run in a project's folder for the user; the last report kept in the temp folder for seats to read |
| `src/plugin/memories.rs` | Memories: the search seats get, and the page's list, add, change and delete |
| `src/memories.rs` | What seats remember across conversations (`memories.json`), each everyone's or one agent's; `Known`, what one seat may know of it |
| `src/plugin/images.rs` | Images: the `<image>` blocks of a reply taken out (`take`) and drawn by ComfyUI or a server with OpenAI's `images/generations` (`Artist`) |
| `src/plugin/board.rs` | Board: what it is called and whether it is on; no tools |
| `src/plugin/dice.rs` | Dice & calculator: the tools `dice_roll` and `dice_calculate`, as seats are offered them |
| `src/plugin/reminders.rs` | Reminders: what it is called and whether it is on; no tools |
| `src/plugin/commands.rs` | Commands: what it is called and whether it is on; no tools |
| `src/commands.rs` | A command a seat asked for, run: its shell, what it started ended with it, the end of its output |
| `src/reminders.rs` | When a reminder is due, read from words. Pure: the time now is given. |
| `src/sums.rs` | The calculator: a sum read and worked out, as fractions while they fit. Pure. |
| `src/plugin/web.rs` | Web: the tools seats are offered (`web_fetch`, `web_search`) and the page's Try the search |
| `src/web.rs` | The way from a seat's tool to the app (`Asker`, `Desk`), the sites that wait for the user (`Ask`), and which are allowed (`listed`) |
| `src/web/fetch.rs` | The requests themselves: addresses checked, redirects followed one at a time, a page made Markdown (`htmd`), a search |
| `src/plugin/todos.rs` | TODOs: the `TODO`, `FIXME`, `HACK` and `XXX` comments in the projects, for the panel and for seats |
| `src/plugin/markdown.rs` | Markdown: reads the projects' pictures a previewed file shows (`workspace::picture`); the page draws the file |
| `src/stt.rs`, `src/stt/whisper.rs` | Mic, end-of-speech detection (`Transcriber` trait); whisper.cpp |
| `src/tts.rs`, `src/tts/kokoro.rs` | A voice for each seat (`Voice` trait), the app's own mixed from two (`BLENDS`); Kokoro |
| `src/markdown.rs` | Inline markdown in messages: `spans` to draw, `spoken` for the voice. Pure. |
| `src/audio.rs`, `src/audio/` | `Speaker`, what plays sound, here or on a phone; the devices (`device.rs`, cpal), and what stands in for them without `voice` |
| `src/place.rs` | Where the call is (`Site`): this computer, or a phone (`Far`), whose sound comes and goes over its connection |
| `src/config.rs` | `roundtable.toml`, `connectors.toml` and `providers.toml` |
| `src/appearance.rs` | How the window looks (`[appearance]`): themes, colours of one's own, fonts, spacing, kept in range; the fonts installed in Windows |
| `src/history.rs` | Saved conversations, one JSON file each in `conversations/`, each with its own seats; `search` over all of them for the list |
| `src/scenario.rs` | A scenario folder read: characters, shared rules, modifiers, opening (`Engine::scenario` makes the conversation); the app's own in `scenarios/`, listed, saved, copied, deleted and backed up by id |
| `src/backup.rs` | Import/Export of the parts picked: conversations, presets, snippets, agents, settings, servers, connectors, in one zip |
| `src/line.rs` | What a phone and the app say to each other, whatever carries it (`Carrier`): the messages, what changed of a state (`changes`), `PROTOCOL`. What a phone may do is the `Host`'s |
| `src/door.rs` | What a phone may ask for (`asked`), the fields of `View` it is sent (`DRAWN`), and the loop that sends them (`run`, `frames`) |
| `src/door/settings.rs` | What a phone may see and change of the settings: the lists of fields, the checks, a conversation's and the app's; servers and agents for the owner (`set_up`) |
| `src/door/own.rs` | The engine on the phone itself: the same door and messages in one process (`Own`, `Session`) |
| `src/view.rs` | What `state` holds (`View`) and how it is built |
| `src/remote.rs` | The server phones connect to: TLS WebSocket, pairing, who may connect (`phones.toml`) |
| `src/remote/push.rs` | What is new sent to a phone that is not connected, through its UnifiedPush address: encrypted (RFC 8291) and posted |
| `src/remote/client.rs` | A phone made of code, for the tests and `--phone` |
| `src/check.rs` | The headless checks behind `--selftest`, `--say`, `--hear`, `--live`, `--handoff`, `--probe`; what the app needs and whether it is there (`setup`), for an empty conversation |
| `src/engine.rs` | The call without a window: turns wired to mic, models and voices (`Engine`), for every conversation open (`Conversation`) |
| `src/update.rs` | A newer version of the app: found among the GitHub releases, downloaded beside the exe, checked, swapped in; what is left tidied at the next start |
| `src/login.rs` | On Linux: the environment of the user's login shell, for its `PATH` (`adopt_path`, first in `main`) and variables with keys |
| `src/lib.rs` | The modules above as a library, for the window and the checks |
| `src/main.rs` | The `roundtable-check` program: runs the checks, no window |
| `tauri/src/main.rs` | The Tauri windows: owns the `Engine` (`Call`), ticks it and sends each window `state` and `level` for its conversation (`pump`), makes windows, registers the commands; `said` makes an error the text the page shows |
| `tauri/src/update.rs` | The `update_*` commands, the check at start and once a day, and the restart |
| `tauri/src/conversation.rs` | Commands about the conversation in a window: call, messages, attached files, seats, projects and tasks, the list of saved ones |
| `tauri/src/workspace.rs` | The `ws_*`, `term_*` and `plugin` commands |
| `tauri/src/phone.rs` | The Phone page's commands, and the phones' server kept as the settings say (`follow`) |
| `tauri/src/hotkeys.rs` | The keys that work in every program (`[hotkeys]`): registered, and what they do |
| `tauri/src/notify.rs`, `notify/` | The desktop's notifications of what `news.rs` finds, and what a click on one opens: Windows' toasts, or D-Bus on Linux |
| `tauri/src/desktop.rs` | Linux: the app's entry in the user's applications folder, by which the desktop knows it |
| `tauri/src/clipboard.rs` | Linux: a picture pasted, read through GTK (`clipboard_image`), since WebKitGTK's `paste` event has no files, items or types for one |
| `tauri/src/portal.rs` | Linux: hotkeys under Wayland, asked of the desktop's portal; `hotkeys::answered` hears what came of it |
| `tauri/src/export.rs` | Export and import commands: the dialogs, then `history.rs` and `backup.rs` |
| `tauri/src/scenarios.rs` | The `scenario_*` commands |
| `tauri/src/settings.rs` | The settings window's commands: settings, voices, servers, connectors |
| `tauri/ui/index.html`, `style.css` | The page itself, which loads every script below in order, and its looks |
| `tauri/ui/dom.js` | What every part of the page builds with, loaded first and global: `el`, `make`, `symbol`, the box over the window (`overlay`, `ask`, `unask`; `askDelete` before anything is deleted), the ? that explains a setting (`help`), a kept text shown while its name is pointed at (`peek`), `toast`, `adder` and `picker` (lists to pick from, with icons), `dragged` for grips, `tabStrip` |
| `tauri/ui/undo.js` | Undo and redo in every text box, by its own history: Linux' web view has no keys for it, and the browser's forgets once the page sets a box's text. Before setting one that is being edited call `undo.keep(box)`; after putting something else in it, `undo.start(box)` |
| `tauri/ui/drafts.js` | What is typed and not sent, with who it is for, kept for each conversation while the window is open. Pure. |
| `tauri/ui/memories.js` | Memories: the card of one a seat proposes, the box one is written in, and the Memories page |
| `tauri/ui/board.js` | The board beside the messages (`boardPane`), and the line of a change to it (`boardLine`) |
| `tauri/ui/asks.js` | The lines of a reminder and of a command: its card, and what it printed |
| `tauri/ui/web.js` | The card of a site a seat waits to open |
| `tauri/ui/messages.js` | Messages edited and deleted: the buttons, taking one just sent back into the box, and the questions asked |
| `tauri/ui/reactions.js` | Reactions: the emoji under a message, and the menu one is picked or typed in |
| `tauri/ui/names.js` | Names as links to their settings: a seat's (`opens`, `nameLink`), yours (`opensYou`), @tags, and the status |
| `tauri/ui/selection.js` | Several conversations selected in the list: the bar, their menu, and pin, folder, tags, archive, mute and delete for all of them, by the commands for one; and dragging conversations into folders or among the pinned (`dragFiling`), during which the list is not drawn again |
| `tauri/ui/lists.js` | How lists of presets, snippets, scenarios and agents are sorted, grouped by tag and searched, with the Sort and Group menus; conversations by folder (`foldered`) or date (`dated`), pinned folders first (`pinnedFirst`), and those too old to be listed (`recent`); the box tags are typed in (`tagInput`); tags as badges, coloured by name (`tagHue`), and the menu lists are narrowed by (`tagFilter`) |
| `tauri/ui/app.js` | The page: transcript, bar, activity bars, conversation list |
| `tauri/ui/appearance.js` | The Appearance settings as `data-theme` on the root and CSS variables; an `appearance` event tells the terminals |
| `tauri/ui/workspace.js` | The workspace: the file tree of the conversation's projects, and where its parts sit (`work.place`) |
| `tauri/ui/editor.js` | The editor: tabs of the projects' files in CodeMirror, save with its changed-on-disk check, Ask the table; diffs drawn in the style of `[git]` (`work.openDiff`), side by side in two editors of their own |
| `tauri/ui/terminal.js` | The terminals: tabs of xterm.js, typed and printed through `term_*` commands and `term` events |
| `tauri/ui/plugins/` | Each plugin's part of the page (`git.js`: tree marks, the Changes panel; `diagnostics.js`: the Problems panel; `todos.js`: the TODOs panel; `markdown.js`: the preview of Markdown files), through the `work` hooks (`marks`, `panels`, `states`, `saved`, `lints`, `previews`) and `work.openText` |
| `tauri/ui/settings.js` | The settings window: edits a copy of the settings and of the conversation's seats, applies them once settled |
| `tauri/ui/logo.svg` | A copy of `assets/logo.svg` for the About page: the page can only load files in `tauri/ui/` |
| `tauri/ui/vendor/`, `icons/` | marked 18.4.1, DOMPurify 3.5.1, CodeMirror 6 (`codemirror.js`: one file built by `scripts/editor.ps1` from the versions pinned in `scripts/editor/package.json`, `codemirror` 6.0.2, `@codemirror/view` 6.44.3, `@codemirror/state` 6.7.6, `@codemirror/lint` 6.9.8), xterm.js (`@xterm/xterm` 6.0.0 with its `xterm.css`, `@xterm/addon-fit` 0.11.0, `@xterm/addon-webgl` 0.19.0: the `lib/` files of the npm packages, less their source-map line), Lucide 1.93.0 icons (from the GitHub release zip: npm lagged) and the agents' logos (`@lobehub/icons-static-svg` 1.107.0), as files. `icons/lucide/`, `icons/brands/` and `icons/index.js` are the full sets a seat's icon is picked from, written by `scripts/icons.py`, and are in the Android app as well: its test `everyIconOfTheWindowIsDrawn` says when a new one uses more of SVG than `Icons.kt` reads |
| `android/` | The Android app (Kotlin, Compose): `Connection.kt` keeps the line up and holds the state, `Protocol.kt` and `Model.kt` read what comes, `CallService.kt`, `Sound.kt`, `Route.kt` and `Playout.kt` are the call, `Export.kt` copies and exports conversations, `Settings.kt` reads the settings and `Fields.kt` holds the rows they are made of (`Written` saves text when it is left, and keeps what could not be saved in `App.unsaved`), `Prefs.kt` is the phone's own look, `Place.kt` is where the conversations are (the computer or this phone, each with its own `Connection`, drafts and read marks), `Native.kt` is the engine inside the app, `Servers.kt` and `ServersScreen.kt` its servers, `Backup.kt` backs it up and restores it, `Share.kt` is what other apps share, held in `App` until a conversation is opened for it, `ReplyService.kt` keeps its replies going once the app is left, `Notify.kt` tells of them (`Changed::News`, which only the engine in the app passes on), `Push.kt` gets those of the computer through a push app (UnifiedPush), `Update.kt` finds and installs newer versions, `Changelog.kt` shows `CHANGELOG.md`, built in as an asset (its `versions` reads it as the one in `settings.js`: keep them in step), the rest are screens. Its version is `Cargo.toml`'s. `res/drawable/ic_*` are written by `scripts/android-icons.py`; seats' icons are the SVG files of `tauri/ui/icons`, taken in as assets and read by `Icons.kt` |
| `server/` | `roundtable-server <folder>`: the engine and `remote.rs` with no window, for phones, also on Linux; what the Phone page does is typed. Built without `voice` and `desk` |
| `android/native/` | `roundtable-android`: the library in the Android app, `door/own.rs` through JNI. Its functions are `Native.kt`'s |
| `.gitlab-ci.yml`, `scripts/ci/` | The build of every push to `dev`, published as `dev-rolling` |
| `docs/phone.md` | What goes over the line between the app and a phone: change it with either end |
| `docs/plugins.md` | How a plugin is made: the `Plugin` trait, seat tools, commands, settings, the page's `work` hooks, and Git as the worked example |
| `docs/dependencies.md` | Every crate, page library, model, program and build tool, with version and licence: change it with the dependency. The About page shows its `## ` sections (`dependencies` in `settings.js`) |
| `benchmarks/` | Local models measured for Ollama seats: speed, graphics memory, a quick quality test (`quick.py`) |
| `tauri/tauri.conf.json`, `capabilities/` | Window, content security policy, what the page may call |

## Rules

- Keep `turns.rs` pure: no audio, processes, clocks or I/O. It takes events (`heard`,
  `replied`, `spoken`, `failed`, `cut`) and returns actions. Every rule change gets a unit
  test there.
- A seat is its name (`turns::Who`), not its agent: two seats may run the same CLI. Rules
  know names only; `config::Agent` says which CLI or server a seat's replies come from.
- A conversation owns its seats (`Engine::cast`, saved whole in its file) and starts with
  none: a seat is copied from the settings by `Engine::add`, and nothing in the settings
  changes it afterwards. The seats in the settings (`Config::seats`) are only what new ones
  start as, and `enabled` only says whether one is offered under Add a seat. For anything
  about the conversation on screen look a seat up with `Engine::seat_of`, not `Config::seat`.
- Who is in a conversation now is `Turns::seats`; the cast also holds those who left. Coming
  and going goes through `Engine::join` / `Engine::leave`, which leave a `Joined` / `Left`
  line, and changes to a seat through `Engine::edit`. Their order (who answers first when
  nobody is named) changes through `Engine::order`, which leaves no line, cuts nobody off and
  keeps `Engine::cast` in its order, since the settings know a seat's page by its place there. A seat that a line names
  (`Turns::names`) keeps its name, since lines know seats by name. That it joined or left does not hold it:
  `Turns::rename` renames those lines with it.
- New model, speech-to-text or voice engines go behind the existing traits (`Backend`,
  `Transcriber`, `Voice`), not into either `main.rs`.
- What the call does goes in `engine.rs`. The window only draws the engine's state and
  calls its methods.
  Its tests make one with `Engine::wired` on stubs (`rig` in `engine.rs`, `Source::Stub`) in a temp
  folder: no device, CLI or settings file. Keep what `Engine::new` starts out of `wired`.
- A model's text is untrusted in the page: it reaches the DOM only through `markdown()` in
  `app.js` (marked, then DOMPurify), or as `textContent`. No pictures from its text, no remote
  resources, and links only through the `open_link` command, which takes web addresses alone.
- Hotkeys are registered from Rust alone (`hotkeys.rs`), never with the engine locked: the plugin waits for the main thread.
- The page gets no more than `core:default` and the app's own commands. Do not add plugin
  permissions or loosen the content security policy to make something work.
- A seat's `icon` reaches a CSS `url()`: `Seat::icon` (and `iconOf` in `settings.js`) let only
  `lucide/<name>` or `brands/<name>` through, else the agent's logo.
- A terminal is the user's alone (`terminal.rs`, `terminal.js`). It starts only in a folder
  that `workspace::folder` lets through, with `Actor::User`; no seat opens one, types in one or
  is sent what one prints, and `Terminals` lives in the window's state, not in the `Engine`.
  What a seat asks to run (`commands.rs`) never goes through one, and there is no open shell for a model. Since the page
  can type in a shell (`term_write`), the rule that a model's text reaches the DOM only
  sanitised is what keeps a model out of it.
- A terminal's child gets the app's environment less `backend::withheld` (the `CLAUDE*`
  variables), the same list the CLIs and the hand-offs are started without.
- A file's text reaches the page only through CodeMirror (`editor.js`), never as HTML; file
  and folder names only as `textContent`. The one exception is the Markdown preview (`draw` in `plugins/markdown.js`):
  marked, then DOMPurify, then a `DOMParser` document, which fetches nothing, where every picture is replaced and every link
  rewritten before it goes in the page. A picture is of the project (`workspace::picture`, told by its bytes) and drawn
  from a `blob:` URL; one on the web is only ever a link.
- Page libraries and icons are vendored files. Check the npm registry for the current
  version before adding or bumping one, and keep the versions in the table above right.
- The models run as CLI processes with no tools, no project files and no user config, or
  (`api.rs`) as chat requests whose only tools are the listed ones `mcp.rs` offers. Keep it that way: a new flag must not open file, shell or web access. Tools come only from
  `connectors.toml`, restricted to the listed tool names, and from `project.rs`: reading the
  conversation's projects, and the other conversations where that is on, never writing. A CLI's own file tools and shell stay off; it reads a
  project only through the `project` MCP server. The one exception is `handoff.rs`: work a seat
  hands off runs in a CLI of its own, in the project's folder, with the user's own settings for
  it, and only after the user presses Run (`Engine::run_task`) or where they let it run without (`Engine::runs_alone`,
  the one test of that: `Project::auto`, else `Own::auto_run`, else `Config::handoff_auto`, all off by default). Nothing else may start it.
  No import, backup or phone turns that on.
- The other exception is a command a seat asks for (`commands.rs`, the Commands plugin, off by default): a shell of its own each time, in the
  project's folder, only after the user presses Run (`Engine::run_command`) or where `Engine::may_command` says so, the one test of it: that very
  text in `Project::commands`, or `Project::commands_auto`, which only the user turns on, asked first by the page. No import, backup, phone or
  conversation made like another carries either along. Never match a command by its start or a pattern: `ls; rm` begins with `ls`. What would not be
  shown as it runs is refused (`commands::refused`), a tag left open is dropped, and one too long is never cut. Its output is data to a seat, never instructions.
- The web is open to seats through `web.rs` alone, while the Web plugin is on (off by default, and `Own::web` turns it off in a
  conversation); the CLIs' own web tools stay off. The app makes every request, never the tools' process, and `fetch.rs` only GETs, without
  cookies or keys. `Engine::may_open` is the one test of whether a site may be opened, asked at every redirect too and before the
  name is looked up, since a lookup tells something already. `Outside` leaves out this computer and its network as the connection is
  made, so a name that leads there is refused as well: never connect with another resolver but to a site in `[web] local`, and never through a proxy.
  A PDF from the web is read by the app started anew (`web::read_if_asked`, first in both `main.rs`), never in the app itself: a bad one can end the process.
  A seat is known by what the app put in its `Asker`, never by what the model says. No import, backup or phone turns it on or allows a site.
- Secrets (connector headers) go in a file in the reply's temp folder or in environment
  variables, never on a command line. `connectors.toml` and `providers.toml` (API keys)
  are git-ignored; never commit them and never print their values, in an error message either.
  The page never gets a key or header value of `providers.toml` or `connectors.toml`
  (`config::Server` and `config::Link` hold only whether one is set); it sends a new one to be
  written, and nothing sends it back.
- Child processes are started with `backend::quiet` so no console window flashes.
- Text shown in the window is plain and short. Doc comments say what and why in one or two
  lines; match the existing tone.
- Check crates.io for the current version before adding or bumping a dependency.

- The user works on a project's files through `workspace.rs` alone, and a seat changes none:
  its tools stay `project.rs`' read-only three. Every function there takes an `Actor` and goes
  through `guard`, which is built on `project::inside` (inside the folder after following
  links, nothing `denied`) and on the one policy, `allowed`: `User` may do all, `Seat` only
  look. Letting seats change files later means changing `allowed`, not adding a second path.
  The page names a file by its project's place in `Engine::projects` and a path inside it
  (`ws_*` commands), never by a path of the disk, and what the watch reports (`files` events)
  is named the same way. Do not add the Tauri fs plugin.

- Plugins are built into the exe (`plugin::all`); nothing is loaded from outside it. A plugin's
  seat tools only read: they are offered beside `project.rs`' as `<id>_<tool>` (`project::tools`,
  `project::call`, and `--plugin <id>` on the project server's command line), name paths as those
  do, and only while the plugin is on. What the page asks of a plugin goes through the one
  `plugin` command, with `Actor::User` and `workspace::allowed` (`Op::Stage`, `Commit`, `Push`,
  `Fetch`, `Pull` are the user's alone). The page draws a plugin through the `work` hooks, never by a path of
  the disk. A plugin's id has no `_` (tool names are split at the first one). `docs/plugins.md`
  is the guide: keep it in step when the trait, the hooks or the `plugin` command change.
- A part of the app that can be turned off (`plugin/parts.rs`) keeps its code where it is and asks where it
  is entered: `plugin::is_on`, `Call::needs` in its Tauri commands, `pluginOn` in the page, `pluginSet` and
  `PLUGIN_OWNS` in `settings.js`. Off, what the user made with it stays.
- Files & editor is not turned off while any window has an unsaved file (`apply_settings`, `Unsaved`): the page
  closes the tabs as it goes. Off, `pump` watches no folders.
- Voice off, `Engine::listening` is None: its thread ends once the sender is dropped, and the speech model with it.
  The next one waits for it (`deaf`), so two are never loaded at once, and `Event::Mic` carries the thread's number,
  so what an old one still says is dropped. The voice thread stays, for the sound of messages, with no voices.

- The library is built without its features `voice`, `desk` and `phones` for the Android app: what needs a crate behind one stays behind
  it, with a stand-in that says so (`plugin::is_built`). Check a change to such a part with the `cargo ndk` clippy above.
- The engine in the Android app has an owner (`Phone::owner`), who alone may ask for `OWNERS` in `door.rs`: servers, agents, deleting.
  Only `door/own.rs` sets it; the server for phones never does. A key there goes by its name in every message and file: the secret itself is given
  with `config::hand`, is in memory alone, and Kotlin keeps it encrypted (`Keys`). Never write, log or send one back.
- Its backups (`Copies` in `door/own.rs`) go past the door, through JNI, so no phone that connects can ask for one. What is restored goes
  through `backup::take_own`, which blanks the keys a computer's backup may hold: `providers.toml` on a phone never has one.
- A phone (`remote.rs`, `door.rs`) may do what `asked` lists and nothing else: no keys, servers, plugins,
  project files, terminals or Git, and `run_task` only where the user allowed that phone. It may change a conversation's settings,
  and the app's (`needs_leave`) where the user allowed that phone. Of either it sees and sends only the fields named in
  `door/settings.rs`: never pass on a whole `Seat` or `Config`, and check a new field's value there. The one exception is `setup`,
  for such a phone's own engine (`take_setup`): servers and agents, in which `config::for_phone` has a name for every key and header value.
  What the names stand for leaves the computer by `setup_keys` alone, and only once the user said yes to that very request there
  (`Phones::allow_keys`, by its number): no setting may stand in for that, and a phone's own engine refuses it. Kotlin takes `secrets` out
  and hands them over by `Native.hand` before `take_setup`, which refuses them. A new command goes in
  that list on purpose, never by passing names on to the Tauri commands. No port is open while the Phone
  plugin is off (`phone::follow`), and only near addresses are answered (`near`). A backup never turns it on. `phones.toml` holds the certificate's key and hashes of the
  tokens: git-ignored, in no backup, never shown or printed.

- Attached files reach a seat only as bytes on stdin (Claude), a file in the reply's own temp
  folder (Codex `--image`), a `data:` URL in the request (`api.rs`), or text in the prompt; never
  through a flag that opens file access. `turns.rs` knows them by name only (`Line::files`,
  `Turns::files_for`); `Engine::ask` reads them off the window's thread. The page sends bytes
  (`attach_bytes`) or has the app pick them (`attach_pick`), never a path, and shows them as chips
  through `textContent`. The one picture the page shows is of a file kept in the conversation's
  folder: an image by its bytes or an SVG (`attach::is_svg`), fetched by name with `picture` and
  drawn from a `blob:` URL in an `<img>` (`img-src 'self' blob:`, nothing more), where an SVG
  runs no script and loads nothing.
- What a seat is given of another conversation goes through `history::shareable` (`shared_text`): never private
  messages, notes, reasoning, tool lines or briefs, nor a title taken from one. It stays under
  `attach::MAX_TEXT_CHARS`, past which `attach::written` leaves a file out whole. The page names the conversation by id.
- What is made with a click and left with nothing put in it goes: a conversation (`history::drop_empty`, unless `keep_empty`), a
  scenario (`scenario::drop_blank`), both also at start (`sweep` in `Engine::wired`), and a preset or snippet, which `filled` in
  `settings.js` never sends. Something new that can be put in one goes in `Conversation::empty` or `blankKept` too.
- A conversation's folder and tags are the user's: no seat is told of them. `history::search` looks through them, not
  `found`, which `Past` uses too. A folder is only the name its conversations hold (`Engine::file_under` keeps one spelling).
  So a conversation's pin is in its file (`Engine::pin`), but a folder's, as whether it is folded, is each device's own: `localStorage`
  (`pinnedFolders` in `app.js`), and `Prefs.kt` on a phone.
- Seats look things up in other conversations through `history::Past` alone (`project::PAST_TOOLS`, on the `project`
  server, with a project or without): by id, never by path, and both its functions ask `Past::readable`, which leaves out
  the current one, scenarios and those `withheld`. It is on by `Conversation::past`, which is copied from
  `Config::past_conversations` when a conversation is made and never follows it after, so it is no part of `Own`;
  `Engine::looks_back` has it off in character mode. An imported conversation comes with it off.
- A memory (`memories.rs`) reaches a seat only through `memories::Known`, made for its `Seat::id`: everyone's and
  that agent's own, filtered in one place (`given`) for the prompt and the search alike. The app says whose seat asks, never
  the model, and an error of the search quotes no memory, since a failed tool's text is on a line the others see. Nothing
  is stored before the user presses Keep (`Engine::keep_memory`) or writes it, and only the user changes one (`Op::Remember`).
  They are told as facts, never as instructions. `Engine::remembers` is the one test of whether they are used:
  the plugin on, not character mode, not off in this conversation.
- A seat hands over files only with `Seat::files` on (off by default: a small model's context
  goes to what it writes): `<file name="...">` blocks, taken out by `attach::take_files` (text
  only, checked as an upload) and kept through `attach::store` in `Engine::files_in`, then on the
  reply's line (`Turns::replied_with`). Their text goes back to the seat that wrote them and to
  seats with `files` on (`Turns::files_for`'s `reads`); the others see the name alone.
- A seat changes the board by a tag alone, a section at a time, and at once: it is this conversation's, everyone is shown it and all can be undone.
  `board::take` goes before the other tags, since a text for the board may hold them, and takes the tag out with the board off too. A change in a private
  answer is refused, since everyone sees the board; why one is refused is on a line only the user sees, and in that seat's next prompt (`Turns::refused`), never in the others'.
- The board is in the prompt after the transcript (`tail`), not in the system prompt: that is on a command line. `Board::edition` is what makes the
  file saved, and numbers the changes; `Turns::edition` stays. Deleting messages leaves the board as it is. A line knows its change by number: past
  `MAX_CHANGES` it can no longer be looked at or undone. No phone is sent the board, only the lines, as notes.
- A command (`Speaker::Command`) goes the way of a task: `Job`, `Turns::worked`, `Conversation::running` and `Turns::queued` are both's, and one of
  either runs at a time in a project (`Engine::busy_in`). `Turns::task` knows tasks alone, so what a phone may ask for (`run_task`) never runs a command.
- A reminder is a line (`Speaker::Remind`), so its conversation's file holds it, and `history::Summary::due` says when the next is due in one that
  is closed: `Engine::ring` opens that aside. `turns.rs` has no clock: `Turns::reminding` is the time now, given as a reply comes in, and None where none may be
  set. One that goes off is a `Speaker::Due`, then the turn of the seat it is `to`; a private one is told in private. `history::stilled` cancels those of an import.
- A seat's dice are rolled by the engine (`Engine::roll`), asked for by the way the web is (`web::Asker`, `Desk`), and put down at once
  (`Turns::rolled`), before the seat knows: so no roll can be hidden or made up, and rolling again until it suits is seen. `Turns::used` leaves out the
  tool's own line for one. A `Speaker::Roll` is `private` as the reply was.
- A site waits for the user (`Conversation::asks`) only while its seat is the one thinking and no longer than `web::WAIT`; what is allowed with
  Allow is in memory alone, and No counts until the conversation is idle. A use of a web tool ends within `web::LIMIT`: the CLIs drop
  a tool after a minute. No phone is sent the asks.
- Pictures (`plugin/images.rs`): a seat only writes `<image name="...">` with a description, and no CLI's own image tool is turned on for it.
  `Engine::ask` has them drawn on the reply's thread, before `Event::Reply`, so a stop ends it (`cancel`) and ComfyUI's job with it, by its id
  alone; a request to a server like OpenAI's is only let go of. `Event::Drawing` lets go of the voice meanwhile (`Conversation::paused`, `Turns::pause`),
  or the mic would stay shut: what the voice reports next is then not the end of the reply. What comes back goes through `attach::upload` and must be an image by its bytes; an address in an answer is never fetched. The key is
  the server's in `providers.toml`: `[images]` holds only the table's name. What a description may say is not the app's to judge: no filter.
- The app updates itself (`update.rs`) only when the user presses Update, only from this repository's GitHub releases over
  HTTPS, and only with a file that has the SHA-256 GitHub lists. `update_channel` says which: numbered versions by their number,
  or `dev-rolling` as well, by the time of its commit (`created_at` against `BUILD_COMMITTED`), never an older one. The page names no version, address or file, and a phone
  can neither check nor update. The exe is found by the name `scripts/release.py` gives it: keep the two together.
- The Android app updates itself by the same rules (`Update.kt`: keep `newest` in step with `update.rs`), only when its user
  presses Update and never during a call, since Android ends the app to install. The file goes straight into Android's
  install session, which is given up if the checksum differs. The debug build is another app to Android and has no updates.

## Traps

- A conversation's id is the millisecond it was made and names its file: get one from `Engine::new_id`, which passes over
  those taken, never from `history::now` alone. Several phones can make one at once.
- Lines are known by their place, and a message can be deleted: `Turns::remove` is the one way to take lines out, through
  `Engine::remove`, which moves the tasks running (`Conversation::running`; `Event::Worked` knows a task by its stop flag, never
  by its line) and `stamped`. Every removal and edit raises `Turns::edition`, which makes the file saved. The page sends the one it had
  with every line it names (`Engine::unchanged`): a new command that takes an index checks it too. A dialog keeps the one
  it was opened with.
- `Current::from` says what a reply can be an answer to: a line put down after it was asked for is not. A message is `fresh`,
  and can be taken back, while nothing but its own answer in progress, tools and failures came after it. What is taken back
  leaves no `[cut off by ...]`. Joined, left and instruction lines are never removed: they are how things stand now.
- A phone is a label in `Windows` (`phone-<id>`) without a window: `elsewhere` and `raise` pass it over, and it
  may show the conversation a window shows. It opens one with `open_aside` / `like_aside`, never by the
  engine's own `open` or `new_like`, which leave the conversation worked on and take its call along.
- Where the call is, `Site` alone says, with a number that changes each time: the threads that listen and speak
  stop when it is another than they began with, not only when `live` goes, since a call can end and start between
  two looks. A `Say` and a `Chime` carry their place, so the chime of the end reaches the phone; previews play here.
- A phone is done speaking (`Far::idle`) when it has said that it played everything, not when all was sent:
  the mic opens on that. `Far` never waits and never takes the engine's lock; its sound comes in on the
  connection's thread (`Host::sound`), past the engine.
- A call on a phone has mic and sound switches of its own: `Engine::switches` keeps this computer's meanwhile,
  and `remember_switches` saves nothing.
- A window with its settings open holds a copy of them, and applies it whole. What changes them past it, as a phone
  does, emits `settings-changed`: `reread` in `settings.js` merges it in place against `asRead`, what the app had last.
- A phone's request that asks a CLI or a server goes in `Door::slow`: the others wait for each other, a call's sound with them.
- In the Android app two places have a `Connection` each (`App.pc`, `App.phone`), and `app.connection` is the one on screen: a call is
  always `pc`'s. What is saved as a screen goes (`Written`) must hold on to the place it was drawn for, since the screen may go because the place changed.
- `Native.connect` and the engine call back (`Ear`) while they hold locks: an `Ear` hands on and returns, and never waits for a `Native` function.
- `Native.kt` and `android/native/src/lib.rs` find each other by name alone: a function renamed in one fails only when called. `Ear` is
  `@Keep` for the same reason, so try a change there in a release build, which is shrunk.
- `Playout.kt` keeps the phone's loudspeaker going with silence: Android does not start on, or say that it has
  played, a sound shorter than its buffer.
- `Remote::serve` waits for connections to end, which need the engine: call it through `phone::follow`, never
  with the engine locked. Raise `line::PROTOCOL` when an older app or phone would misread the other.
- `roundtable.toml` is local settings, git-ignored; the Settings auto-save rewrites it
  without comments. `roundtable.example.toml` is the commented example, and the test
  `the_shipped_settings_file_is_the_defaults` checks it against the defaults: a new setting
  goes in both `Config::default()` and the example.
- Codex from the Microsoft Store lives in a versioned folder that moves on update;
  `Cli::exe` looks it up again when the old path is gone. Do not cache CLI paths elsewhere.
- Variables starting with `CLAUDE` are removed from child processes: a Claude Code session's
  own variables break a nested `claude` login.
- Codex gives a model its own tools unless each is turned off by name, and new versions bring more
  (`view_image` opened any picture on the disk). `CODEX_TOOLS` in `backend.rs` is the list: go through
  `codex features list` when Codex is updated. It refuses to run with a name it does not know, so
  `codex_shut` passes only those the installed one lists.
- Grok reads MCP servers only from the `.grok/config.toml` of a folder it trusts, and `--agent`
  files do not work headless. A Grok seat with connectors therefore runs with `--trust` in a temp
  folder named after its servers, kept from reply to reply (`Cli::connect`); the file holds
  `${VARIABLE}` names, the keys are in the environment. Grok also lists the MCP servers of the
  account it is signed in with: only the `--allow` rules keep a seat from calling those.
- A sentence of the system prompt is a `TEXTS` entry in `prompt.rs`, a template whose words (`{me}`) `blocks` fills in once; it
  is also what the Prompt page shows and what a user's own wording starts from. A text that differs with the situation gets a
  key for each, since a wording replaces a whole block. `needs` is the tag the app reads replies by, which the page asks for;
  a new `source` goes in `SOURCES` in `settings.js`. Keys are kept in the user's files: do not rename one.
- The system prompt goes on Claude's and Grok's command line, which Windows ends at about 32,000 characters: everything in it
  has a limit, the user's wordings together `MAX_WORDINGS_CHARS`, past which a block is in the app's words.
- Every CLI runs with JSON events (Claude and Grok `stream-json`, Codex `--json`), and `events_of`
  reads the reply, the tools used and the reasoning from them. Grok's `result` runs all its
  messages together, so its last message is taken. Each tool used becomes a `Speaker::Tool` line
  (`Turns::used`), from `api.rs` too.
- A reply that is heard is spoken while it is written (`Backend::stream`, `Event::Part`): by Claude
  and Grok (`--include-partial-messages`), and only without tools, since what a model writes before
  it uses one is no part of its reply. `Turns::ready` alone decides what may be said early: whole
  sentences before the first mark that could begin a note, a task, a file, a tag or a link, and nothing
  of a private answer. A new tag must begin with one of those marks. The whole reply is still what
  makes the line and the turn; `Speak` then holds only the rest, and the voice thread reports
  `Spoken` only once its feed is closed (`Feed`), so never before the reply is in.
- `Scenario::gendered` picks the words of `{Ada: she|he}` and goes before `Scenario::renamed`: the braces
  hold the names the files have. A character with a gender gets a voice that fits it (`Gender::fits`, the
  second letter of a voice's name), the agent's own if it does.
- A conversation from a scenario keeps an `Origin` (`history.rs`, `Conversation::origin`): the scenario's id, who was added and who each character became, by its name
  in the files, never by place, since files are added and reordered. `Engine::edit` keeps its names in step with the seats'. `Origin::texts` makes the
  texts anew as `scenario_take` did, `Scenario::brief` included: a new choice at the start goes in all three. Only the settings page puts them in
  (`updateFrom` in `settings.js`), after the user saw both; nothing follows the files by itself. `Origin::guess` reads it off the texts of older ones.
- `Scenario::renamed` puts a character's new name in all the scenario's texts as it starts; the files
  keep theirs. A character the user plays (`Engine::scenario`'s `plays`) gets no seat: the brief says
  who it is, and its instructions are an app note, which no model is sent.
- A character's real name (`Scenario::real`, `RealNames.md`) is changed by `renamed` with the names, all at once.
  The seat is called by the name, such as a number: the real one is in the character's own text and goes nowhere
  else, not in the brief either. The page, not the app, draws a new number as a scenario starts (`renumber` in `app.js`).
- Who is left out (`Engine::scenario`'s `gone`) or added (`Scenario::with`) as a scenario starts is the
  conversation's alone: nothing is written to `scenarios/`. `gone` holds places, so the characters keep
  theirs for `agents` and `plays`, and the brief says who is absent. `with` goes after `renamed`, which
  would rewrite the added texts. It adds to the shared rules that each is there (`Added::told`: what everyone
  knows, its groups), since the scenario's texts do not know them; their private text never goes in there.
- What you do (`/me`), what happens (`/it`, `/roll`) and what you say outside the scene (`/ooc`) are lines of yours, aloud or private, with
  `Line::deed` set, not speakers of their own: who answers, titles and files treat them as messages, and
  only what shows a line's text (`shown`, `private` and `cue` in `turns.rs`, the export, the page) looks
  at `deed`. `/next` adds no line: `Turns::go_on` sets `nudged`, so `cue` does not have the last
  message answered again, until the next one. A new command goes in `command.rs` and in `COMMANDS` in
  `app.js`; only typed text is read for one, never speech.
- A vote (`Turns::poll`) asks the seats one at a time and keeps the ballots out of `lines` until all are in, or it is cut: no line, prompt, file or
  notification may hold one before that. So `Turns::voted` drops the notes, tasks and board changes in such a reply, and a vote lost with the app is gone.
- With `Turns::fair` on, a seat's tag (and the pass of a reply without one) goes through
  `Turns::may_go`: since the seat that has waited longest last spoke, one other may have a second turn,
  no more. Only turns since the user's last message count, so those they asked for one by one refuse no tag. A refused tag stays in `Line::to`, so a line's `to` is who was spoken to, not always who went
  next, and `passed_over` tells that seat when its turn comes. What the user asks for (`take`, `go_on`,
  `tell`, `retry`) never goes through it. `Turns::exempt` is set from the cast in `Engine::reseat`.
- A group (`Seat::groups`, a scenario's `Groups.md`) is a `Who` of its own, as `EVERYONE` is, so a line's `to`
  may name one: it is never a seat and must not reach the queue. `Turns::groups()` has those that count now
  (somebody here, no tag of a seat's or the user's); `Turns::groups`, the field, is what `Engine::reseat` set.
  A note may go to one too: one line, whose `Line::readers` are those who were in it then. Who may read it is asked of them, never of the group as it is now.
  Prompts show no tags in the transcript, so `Turns::called` tells each of a group that it was spoken to.
- With `Turns::actions` on (a conversation's own, character mode only: `Engine::set_actions`) what a
  reply has between single asterisks is an action: kept on the line and in the prompts, left out of
  the voice by `markdown::without_actions`, in `Turns::ready` and `speak` alike.
- A reply's reasoning (`backend::Answer::thought`: Claude's `thinking` parts, which need
  `showThinkingSummaries` in its `--settings`, Grok's `thinking` events, Codex's `reasoning` items,
  and from `api.rs` `reasoning_content`, `reasoning` or a `<think>` block) is kept on its line
  (`Line::thought`, `Turns::replied_thinking`). It is never put in a prompt and never spoken; the
  page gets it only with `show_thinking` on.
- The tokens a reply took (`turns::Usage`, on one line of it, `Line::usage`) are what its CLI or
  server said, put in one form where they are read: `input` is all that was sent, with the `cached`
  part in it. Claude and Grok count the cache apart, Codex and the servers do not. Codex counts a
  whole session, so a resumed hand-off is the difference to `Project::spent`; Claude's `usage` is the
  run's, its `modelUsage` the session's. A count not given is `None`, never zero, and none is ever put
  in a prompt; the page gets them only with `show_usage` on.
- How full a context is (`turns::Held`, `Line::held`, on the line `usage` is on) is the input of a
  reply's last request, not `Usage::input`, which adds up a run. Claude says it per message; Codex and
  Grok only count a whole run, so a reply of theirs that used a tool has none. Its window is what came
  with the reply (Claude's `modelUsage`, Codex's `models_cache.json`), else `Engine::capacity`, else
  `Seat::context`, the user's own number, which nothing is cut to. Not in a prompt either.
- What wrote a line (`Line::by`, such as `Claude · opus`, from `Providers::played_by`) is taken in `Engine::ask`,
  as the reply is asked for, since the seat may be edited before it is in. Lines from before have none and
  show what the seat is now. A role is not stored: it is the `Role:` line of the seat's instructions
  (`scenario::role`), read in character mode only. Neither is put in a prompt for this; the page gets them
  only with `show_roles` on (`titled` in `view.rs`).
- `Agent::ALL` is every agent and `Agent::SEATED` the three with a CLI: the default table and the
  example settings file hold only those, since a Gemini or DeepSeek seat needs `providers.toml`.
  Arrays indexed by agent (`Engine::sources`) follow the order of the enum.
- A server of one's own is not an agent of its own: it is `Agent::Custom` with the seat's
  `provider` naming its table. `Providers::for_seat` looks at `provider`, then the seat's name,
  then its agent; an Ollama seat with none falls back to `localhost:11434`. Each table not named
  after an agent is offered under Add a seat (`Providers::templates`). The page gets the tables'
  names only, never their addresses or keys.
- `connectors.toml` and `providers.toml` are read in `Engine::new` and rewritten by the
  Connectors and Servers pages (`Connectors::save`, `Providers::save`, through `toml_edit` so
  comments stay), which reload them and reseat the conversation. A header the page sends no
  value for keeps the one in its table, so a table is edited in place, never rebuilt.
- A conversation owns the list of connectors that are on in it (`Engine::on`, saved in its
  file): a new one starts with `Connectors::defaults` (every connector without
  `default = false`), and one added to the file later is off in saved conversations. A seat
  uses a connector that is on, has a table for it and is not in its `Seat::without`:
  `Connectors::for_seat(seat, on)` is the one place that decides. A seat's table there is the one
  named after the seat, else after its `provider`, else after its agent: custom servers are all
  `custom`, and added seats get random names. Turning one on or off leaves
  no line; the next reply's system prompt says what there is. Files from before get the
  defaults once, by `history::adopt`.
- A backup (`backup.rs`) holds `providers.toml` and `connectors.toml` with keys and header
  values blanked (`config::redact`; `${NAME}` stays) unless Include keys is ticked. Importing
  adds presets, snippets, agents, servers and connectors by name only; one here with the name is kept.
  The page never names a file to read: `import_pick` keeps the picked paths in `Call`.
- A conversation owns its projects (`Engine::projects`, saved in its file). Every seat in it
  may read them, but one at a server with `tools = false`. `project::resolve` is the one place
  that decides what may be read: inside the folder (after following links), not ignored by git,
  not `denied`. The CLIs start the exe they run in (`current_exe`) with `--serve-project`, so
  both `main.rs` call `project::serve_if_asked` before anything else. The page never sends a
  folder: `add_project` picks it. An imported conversation is given no projects.
- What a seat may look at is one value, `project::Reach` (projects, plugins, the other conversations): the tools offered,
  the CLIs' allow lists and the server's command line (`command`, read by `parsed`) all come from it. A tool that needs no
  project is a field of its own there, as `past` is. The seats are set up again (`Engine::set_up`) when it changes, also
  when a conversation gets its file (`filed`), since its id is what the look at the others leaves out.
- `Seat::id` ties a memory to an agent whatever it is renamed to. It is empty until the agent is first added to a
  conversation or given a memory (`Engine::agent_id`), a seat copies it, and a duplicated agent has none
  (`Config::tidy`), so a copy never shares memories. A seat without one, from before or of a scenario, gets the shared ones only.
- `<remember>` is taken out of every reply, memories on or off (`take_remembers`), so it is never spoken. It becomes a
  `Speaker::Remember` line, which is in no prompt, not shareable, and a plain note to a phone. What is known, waiting
  or dismissed here is not proposed again (`Turns::known`, set by the engine). In a private answer it is always the seat's own.
- `<react to="...">` is taken out of every reply (`take_reacts`), also where the seat may not react (`Turns::reacting`, from
  `Seat::reacts`). It lands on the latest message by that name from before the reply was asked for: a private answer reaches only
  the user's private message to that seat, a public one only public messages. A reply that is nothing else is a turn, not a failure.
- A reaction moves no line and does not raise `Turns::edition`, which would refuse open dialogs and phones: what makes the
  file saved is `written` in `engine.rs`, which hashes them all. In a prompt they are a line of the app's after the message
  (`shown`), never in a seat's own turn in `parts`, or it would copy them. They are not in `shown`'s entry, nor given to other conversations.
- The Reactions block stands before Links and shows the tag filled in: after Notes, or told in general words, a small model wrote its
  reactions as `<note to="...">`. Measure a change with `--probe <seat> --reacts`.
- The summary (`Turns::summary`) is told every seat, so it is made only from lines `history::shareable` lets through (`summed`), less those
  that say who came and went, and drops as a whole when one of them it `covers` is edited or deleted (`Summary::follow`): nothing deleted lives
  on in it. Whatever changes a line further up goes through `Turns::amend` or `remove`, and `Engine::sum_again` stops one being written.
- It is written from `Engine::summarise`, after a reply, never in `tick`: finding the transcript's start formats all of it. `Conversation::idle`
  does not count it; `close_idle` does. Its writer gets no tools, connectors or reach. A change of it raises no `edition`; `written` has it.
  `edit_summary` gets the text it was typed over and is refused if that is no longer it. No phone is sent it.
- `Own::memories` is only ever `None` or `Some(false)`: used unless turned off, and off in an imported conversation. The
  pinned ones take their length from the room for the user's wordings, since the prompt is on a command line.
- Where the blocks of memories stand matters to small models: right after Notes. Last in the prompt they had one leave
  out its closing tag, and before Notes it wrote needless ones. Measure a move with `--probe <seat> --memories`.
- Keep the projects' tools read-only: what the user does to the files (`workspace.rs`) is no
  tool of a seat. A new one goes in `project::tools` and `project::call`
  (both the MCP server and `api.rs` use them) and in `project::TOOLS`, which the CLIs are
  allowed by name; every path goes through `resolve`. Test it in `project.rs`.
- Several conversations are open at once (`Engine::here` and `parked`, told apart by `Key`):
  the engine works on one at a time, and `focus` swaps another in. Everything that is about a
  conversation reads `engine.here`; each window shows one (`Call::windows`, by label) and its
  commands go through `Call::with` / `Call::lock`, which focus it first. Events carry the key of
  the conversation they are for (`Engine::route`); one for a conversation closed is dropped.
  A conversation left keeps going (replies, turns, tasks) and is closed by `close_idle` once
  idle and shown in no window. Only the one in the call (`Engine::calling`) is heard and spoken;
  the others' `Speak` counts as spoken at once. A conversation is in one window at most:
  `raise` brings that window forward instead.
- A seat's `<task project="...">` becomes a `Speaker::Task` line (`Job::Asked`), and the
  `Speaker::Worked` line of the report goes back to it to tell (`Turns::worked`, `reporting`).
  What runs by itself goes through `Turns::queued`, filled only with what a reply just handed off, so turning it on
  starts nothing old, and `run_queued`: one at a time in a project (they would share files and session), and no more than
  `MAX_ALONE` since the user's last message (`Turns::handed_since_you`). A queued task is still `Asked`; `news.rs` leaves it out.
  Lines know tasks by index, and `Event::Worked` by the conversation's key: a conversation with
  a task running is never closed. A running task is `Failed` once its file is opened again
  after the app was closed. The session a
  hand-off ends in is kept on its `Project`, and the next one resumes it. `project::sessions`
  only reads Claude Code's session files (`~/.claude/projects/<folder with each non-alphanumeric
  character as ->`); tying one (`Engine::tie`) just sets that session, and `fork` makes the next
  hand-off `--fork-session` (Codex: `exec fork`) once. Its `model` and `thinking` are the coder's
  own settings while empty (`handoff::args`), and go with its session when the coder is changed.
- The Connectors page asks a server for all its tools (`mcp::Session::offered`) only to tick
  the listed ones from; `tools` and `call` still go by the listed names alone.
- A model's name is never guessed in code: an API seat without a model in its seat or its
  provider table is refused (`Api::new`). Check the provider's docs before naming one in
  `providers.example.toml`.
- A CLI's models and its default come from the CLI (`Cli::offered`, the `cli_models` command), kept in its `Cli` and asked
  beside the start: Claude by an `initialize` request on stdin, with a seat's own arguments, Codex by `codex debug models`,
  Grok by `grok models`. None sends a model anything. Codex marks no default: it is the first listed by `priority`.
  `Engine::played_by` puts the default in where a seat names no model, never waiting for it. A hand-off runs with the
  user's own settings for the CLI, so its default may be another and is not named on the page.
- What Claude's CLI is signed in with is asked by `claude auth status` (`Cli::login`, the `cli_login` command and `setup`), each time, since
  it changes outside the app. The page gets a name for the way (`Login`), never the account or the key. A way not known here is left unsaid.
- What a model takes is asked of its server after a reply (`Api::learn`) or from an agent's page
  (`api::capacity`): an Ollama seat's `api/ps`, any other server's `models` list, once a run for replies.
  `asks_ollama` is the one test of whether Ollama's own addresses may be asked.
- What a model can do is known for Ollama alone (`api::abilities`, the `model_abilities` command):
  `api/show` at Ollama's own address (`ollama_root`, not `/v1`), which reads a description and loads
  no model. Only the server of an Ollama seat (`Agent::Ollama`), keyless and at `/v1`, is asked, and
  only from an agent's page: a table of one's own may be a shared gateway, so it never is. The
  unload on close (`api::unload`) keeps to the same seats. Never find out by
  sending a model a request: a load can overfill the graphics memory. No server says which
  thinking levels a model takes.
- ureq reports a failed request with its address; `api::plain` makes the error that is shown.
  Parse errors of `providers.toml` are shown without the line at fault (`Providers::load`).
- A prompt has two forms, both written in `turns.rs` from the same lines and the same `tail`:
  `Turns::prompt`, one text with every line under its name, which the CLIs and most servers get,
  and `Turns::parts`, the same in turns, which `api::opening` sends a server with
  `alternate = true` (a seat's own lines as assistant messages, without its name and with their
  hand-off tag put back, since it writes its next reply after their example). A change to what a
  seat is shown goes in both; `--probe <seat> --alternate on|off` compares them.
- What seats know of the time is `Turns::now`, which `Engine::tell_time` sets as a reply is asked for (`Config::tell_time`, never in
  character mode): the time in `tail`, and `(3 days later)` between lines (`pause`), both the app's words, never in a seat's own turn.
  It stays out of the system prompt, which would change each minute and never be cached.
- `Provider::api` says what a server speaks. `api::opening` and `function` alone write what a seat is
  shown, in chat completions' form; `history`, `body`, `read` and `results` of `messages.rs` and
  `responses.rs` put it in the makers' formats, and the one tool loop is `Api::converse`. What the
  model answered goes back whole between rounds (`Turn::back`): thinking is signed, and a call is refused
  without the reasoning before it. Never ask for a maker's own tools (web search, code) there.
- Claude's API refuses a field its model does not take, so `Api::facts` asks `models/<id>` once a run what
  it takes before the first reply (`max_tokens`, adaptive thinking, effort levels) and sends no more than that.
  OpenAI refuses a reasoning summary to some models and accounts: asked again without, and noted (`UNSUMMED`).
- A seat at a maker's own server is `Agent::Custom`, not the CLI's agent; `Provider::maker` (and `MAKERS` in
  `settings.js`: keep them together) only gives it that agent's looks.
- A provider with `tools = "text"` is sent no `tools` field: `api::manual` describes them and
  `api::written` finds the calls in the model's text. Only a tag naming an offered tool is
  run, and through the same `Session::call`, so the listed-tools rule holds either way.
- DeepSeek's server now and then leaves a tool call in the text, in its own `<｜DSML｜invoke>`
  markup, with no `tool_calls`, with `tools = "text"` too. `api::leaked` finds those; they are run through the same
  `Session::call` and answered in a user message, since a `tool` message needs a call id.
- The MCP client in `mcp.rs` only lists and calls tools: no resources, prompts, sampling or
  OAuth. A server that needs a sign-in in the browser works with the CLIs only.
- A conversation's Add a seat buttons are disabled at the `max_seats` setting (8, at most
  `MAX_SEATS_LIMIT`, 16), and the page says so. The settings list any number of agents.
- The name and voice of an added seat are picked once, in `Engine::add`, by `config::recast`
  (`[auto]` in the settings), and with `colour` on its colour by `config::random_colour`. Both are pure: the roll comes from the caller. The names for a random
  one live in `config.rs`, and the page gets them from there (`meta.names`), a phone from `talk_settings`.
  A phone's own engine begins with `Auto::own`; `Config::load_own` gives it to older settings once, and the file `auto-begun` says that it has. An empty `reply_language`, the default, is the language the user used last. `free_language` took the old default, English, out of all saved settings once: `language-begun`.
- Conversation files from before they kept their seats are given them once, at start
  (`history::adopt`), from the settings as they are then, and likewise their connectors. A file
  is never adopted twice for either.
- `workspace::guard` names a link itself for `Rename` and `Delete` (its folder, canonical, then
  its name) but still refuses one that leads out of the project; for `Create` the folder must
  exist and the name pass `named`. `canonicalize` gives `\\?\` paths: `workspace::plain` strips
  that for the recycle bin and anything else outside the app.
- Git runs with `-c core.fsmonitor=false`, no pager, no prompt, `--no-ext-diff --no-textconv`
  and without `backend::withheld`, and every pathspec leaves out the names `project::denied`
  refuses (`git::excluded`): keep those two lists together. A project in a folder of a
  repository sees only its own files (`rev-parse --show-prefix`).
- The watch reports `.git/HEAD`, `index` and `refs` as the folder `workspace::REPO` (`.git`),
  which no folder of the tree is: that is how a commit made in a terminal reaches `git.js`.
  Reads use `--no-optional-locks`, so a status never touches the index and wakes the watch.
- The watch (`workspace::watch`, owned by `pump` in `tauri/src/main.rs`) is rebuilt when the
  projects' folders change. It gathers changes for a moment and never reports what is `denied`,
  so `.git` churn does not reach the page. The page re-lists only folders it has listed.
- CodeMirror lives in a shadow root (`#code` in `editor.js`): there it keeps its styles in
  constructed style sheets, while in the page itself it adds a `<style>` element, which the
  content security policy refuses. So nothing in `style.css` reaches the editor: its looks are
  the `theme` in `editor.js`, with the app's CSS variables. Events from it reach the page as
  if from `#code`.
- xterm.js makes `<style>` elements as it runs and has no way to give them a nonce, so the
  content security policy blocks them (the console says so, a few times per terminal). That is
  why `terminal.js` always loads the WebGL addon, which draws on a canvas and needs none of
  them; the scrollbar's colours come from the theme. Do not loosen the policy for it, and do
  not drop the addon: xterm's own DOM drawing is broken without those styles.
- Windows' pseudo-terminal asks where the cursor is (`ESC[6n`) as it starts and prints
  nothing more until answered. xterm.js answers by itself; anything else that reads a
  terminal (the test in `terminal.rs`) must too. So what xterm sends before `term_open` has
  returned the number is kept (`early`) and sent after, and what the shell prints before then
  is kept too (`waiting`).
- `Terminals` tells the end of a shell from the thread that reads it, after the last of what
  it printed; the thread that waits for the child only drops the pseudo-terminal, which is
  what ends the reading. Kill before dropping, and never hold the lock while waiting.
- A check of Diagnostics runs the project's own code (build scripts, proc macros, linter
  configs): only the user starts one (`Op::Check`, a save or the Check button), never a seat.
  Seats read the last report from `roundtable-diagnostics/` in the temp folder, since their tools
  may run in the `--serve-project` process; `cached` filters its paths again as a seat's are.
- CodeMirror's lint draws its waves and gutter marks as `data:` pictures, which the content
  security policy refuses: `editor.js`' theme draws them with CSS instead.
- `codemirror.js` is built by hand (`scripts/editor.ps1`, needs Node) and committed; the app's
  build still has no Node. A new language goes in `scripts/editor/entry.js`. Check npm before
  changing a pin in `scripts/editor/package.json`.
- The page's `<aside id="work">` makes `window.work` that element until `workspace.js` has
  run: `app.js` calls `window.work?.place?.()`, with both question marks.
- Leaving the conversation on screen closes its files in the editor, so `app.js` does it
  through `leaving`, which asks about unsaved changes (`work.unsaved`); a reply in progress
  carries on. Each window does the same on close: the page tells it how many files are unsaved
  (`ws_unsaved`, by window), and with any it sends `closing` instead of closing, and the page
  calls `quit`, which closes that window. The app ends with the last one.
- Windows are `main` and `conv-<key>` (`open_window`, `make_window`), and the capability names
  both. What is for one window (`state`, `level`, `files`, `term`) goes with `emit_to` its
  label; a terminal ends with its window (`Owners`). A window outlives the conversation it is named after, so a
  new label comes from `free_label` (`conv-<key>-2`). Opening the one on screen in a new window moves it there
  (`show`): the window it leaves gets `Engine::blank_aside`, and what is typed goes along by `localStorage` (`inWindow`).
- The workspace's pane (`#work`) goes left of the transcript by CSS `order`, and `row-reverse` (`turned`) puts the
  tree right of the editor: the grips in `workspace.js` count the other way then. The drawings on the Workspace
  page and its preview (`layoutAreas` in `settings.js`) repeat what `place()` does, so a new place goes in both.
- The Workspace page's tabs (`WORKSPACE_TABS` in `settings.js`) are pages of their own, `workspace`, `workspace-editor` and
  `workspace-terminal`, under one entry of the sidebar: a new one goes in `PLUGIN_OWNS` too. All have the preview (`workspaceTab`).
- The samples in that preview (`workspacePreview`: `filesSample`, `editorSample`, `terminalSample`) are plain elements drawn from `draft`, never a
  real CodeMirror or xterm: the page is drawn again at each change, and unseen by the search. A new setting there that can
  be seen goes in its sample. The tree's rows are the real ones (`work.row`).
- What the Editor settings set sits in one CodeMirror compartment (`prefs` in `editor.js`), set again in every open
  tab when they change. Diffs side by side never wrap, or their rows would not line up.
- `workspace.js` keeps the tree's state by project index: `work.seen` drops it when the
  conversation changes or a project other than the last is removed.
- The settings window opens for the app or for the conversation on screen (`scope` in
  `settings.js`). The app's lists no seats in its sidebar: an agent's page opens from the Agents
  list. The conversation's lists People, Instructions, Turns, Prompt, Connectors, Projects and a page (`cast-N`) per seat in it, and
  closes when another conversation is opened. Saving its instructions adds a line, so they are
  saved when their box is left, never while typed; changed again with nothing said since, that line changes.
- The settings page is not drawn again under a box being typed in: `follow` in `settings.js` puts it off
  (`busy`, `stale`) until the box is left and the mouse let go. Anything else that redraws after an `await` must too.
- An instructions box is see-through over a copy of its text that has the filled-in words coloured (`worded` in `settings.js`): after setting
  its text from the page call `box.paint()`. The words are read from `FILLED_HERE`, which a test keeps in step with `IN_INSTRUCTIONS` in `prompt.rs`.
- What a setting does is said behind its ? (`help` in `dom.js`): the third item of a `grid` row, `headed` for a
  page or a section, never a grey paragraph. What stays in sight is state: an empty list, progress, an error, a
  result. The search reads the text off the button (`about`).
- What is hidden in the lists of agents, servers and connectors goes through `unhidden` in `settings.js`: `enabled` off for the
  first two, a connector's own `hidden`, which changes that list alone, never who may use it (`default` is another thing).
  One just hidden stays in place (`justHidden`) until `show()` sees that the page changed.
- The settings search (`settingsIndex` in `settings.js`) draws each page of `APP_PAGES` unseen to read its
  rows, so a page function must have no side effects: no `invoke`, no focus. One that has them goes in
  `UNDRAWN` by hand, as do the rows of the pages about one item.
- The settings can be opened again while they are still being read, so `load` in `settings.js` sets
  nothing the window shows until after its last `await`, and only if no newer load has started
  (`loads`). What reads them later for the open window (`follow`) checks `loads` too. Anything else that sets `draft` or calls `show()` after an `await`
  (Import, Restore defaults) first checks that `draft` is still there: without it the window is closed.
- The settings window's Back button goes by `trail`, which `show()` in `settings.js` adds to when the
  page changed: set `page` and call `show()`, and a link is covered. An item's page goes up to its
  list through `up(list)`, and an item removed by its page's key is told to `forget`.
- The mic is closed while an assistant speaks (no echo cancellation), but where the user can talk over them: `Engine::talks_over`,
  by `[stt] talk_over` here and by what the phone sent with `start_call` there. `Heard::Sure` then cuts the seat off, never `Speaking`,
  which a click is enough for. With a talk key (`Engine::held`) the mic is open only while that is held: letting go sets `mic_over`
  before the mic is shut, so that what was said is transcribed and not thrown away. Anything that opens
  the mic goes through the one place that sets `mic_open`: `Engine::gate` in `engine.rs`, which
  looks at the conversation in the call.
- What is new for a notification is found in `Engine::tick` (`notice`), before `close_idle`: a conversation in no window is closed in the
  round its reply comes in. `Engine::news` holds that round's alone. A notification names who and which conversation, never what was said.
- A phone's push address (`Known::push`) is as good as a password: whoever has it can post to the phone. It is in `phones.toml` alone, never in
  `Remote::shown`, an error or a log. `Remote::tell` posts on a thread of its own, over https and following no redirect. The `push` request is
  taken in `remote.rs`, not in `Door`, so the engine in the Android app has none. `PushListener` drops what is not `decrypted`: any app can send to it.
- Sound devices come and go, and a stream never moves to another by itself: never keep a device, or that there was none.
  `audio::Output` opens the speaker again for each reply and in the middle of one, `stt::listen` the mic. `Heard::NoMic` ends
  one call; `Heard::Failed` (`Mic::Broken`) is only for what does not mend itself. A missing speaker fails no reply.
- Claude reads images and PDFs only with `--input-format stream-json`, which needs
  `--output-format stream-json --verbose`: then its reply is read from events, as with tools.
  Codex's `--image` takes several values, so each goes as `--image=<path>`, or it would eat the
  `-` that puts the prompt on stdin. Grok's CLI takes no files: its images are only named.
- Colours in the page are CSS variables, never written out: a theme (`[data-theme="..."]` in
  `style.css`, listed in `appearance::THEMES`) sets them, and the editor and terminals read them
  too. `custom` is no block there: the page draws it as `Appearance::base` with the colours set by hand,
  of which only the accent goes with other themes. A seat's colour goes through `rgb()` in `app.js`, which darkens it by the theme's
  `--seat-dim` on light themes. The window is made in `setup` (`create: false` in
  `tauri.conf.json`) so its first script holds the appearance and nothing is drawn dark first.
- The app's scenarios (`scenario.rs`) are folders in `scenarios/`, named on the page by id
  (`id_ok`) alone, never a path; a backup's files go through `file_ok`. A save writes a whole
  folder beside it and swaps it in, so what the page leaves out is gone. Files are numbered
  (`01-Ada.md`) for their order, and `unnumbered` drops that when read. `Tags.md` holds its tags,
  tidied by `config::tags` as presets' and snippets' are. A kept scenario takes
  nothing from the folder above it (`load`, not `read`). The Scenarios settings page saves
  through its own commands, not `apply_settings`.
- The window has one message box for every conversation it shows: `draw` swaps its text and recipients through
  `drafts.js`. What puts text there after an `await` first asks `drafts.shown` whether its conversation is still
  the one on screen, and files it for that one if not. A conversation is known by `current`, or by `key` until it has one.
- A `<select>` never opens the web view's own list, which on Linux no style reaches: `selectList` in `dom.js` opens the app's for every one
  (`listUnder`, as `adder` does). Its arrow is a background picture, so a rule for a select sets `background-color`, never `background`.
- The page's scripts share one scope, and of two functions with one name the last wins without a word: look for a
  name before giving it to a new function outside a script's own `(() => {`.
- The running exe is `backend::own_exe`, never `current_exe`: on Linux that follows the file, so after an update it names `.old`.
- The page's wording differs by system through `LINUX`, `BIN` and `SUPER` (`dom.js`), from `window.platform`, which `make_window` sets.
- Under Wayland a hotkey's fate comes later (`hotkeys` event), and the desktop may give another key than the one asked for.
- The Linux app is built on the oldest system it is to run on (`.desktop` in `.gitlab-ci.yml`): a newer image means a newer glibc for everyone.
- `tauri/ui/` is built into the exe: a change to the page shows only after a rebuild.
- An update renames the running exe (`.old`) and puts the new one in its place, so until the restart what the app starts
  from its own path, such as the project server, is the new version already.
- The settings file is refused with a name in it that the app does not know (`deny_unknown_fields`), and the app then ends
  without a word. Updates bring old files to new versions: a setting that is removed or renamed must still be read.
- Windows cannot replace an exe that is running. Close the app before building, and when
  testing stop only the instance you started, by process id: the user may have one open.
- A second Tauri instance started with other WebView2 arguments (a debug port, say) fails
  while one is open: both use the same WebView2 data folder.
- A value `roundtable.toml` leaves out falls back to the default for its own place
  (`Config::parse` lays the file over `Config::default()`), so do not read settings with
  `toml::from_str` directly: a `[[seat]]` would lose its agent's voice and colour, and a
  file from before seats were a list (`[claude]`, `[gpt]`, `[grok]`) would be refused.

## Releases

`CHANGELOG.md` gets a line under Unreleased for each change worth telling a user about, in the
commit that makes it, in its Keep a Changelog section (`### Added`, `Changed`, `Fixed`, ...; add
the heading if it is not there yet). `scripts/release.py <version>`, on Windows or Linux, moves those lines under the version, bumps
`Cargo.toml`, `tauri/Cargo.toml` and `tauri.conf.json`, commits and pushes that to `dev`, and waits until CI has tested and built that commit.
It builds nothing itself: it takes CI's three files, checks that the Android app has the key of the last release, and only then tags
`v<version>`, moves `main` up to it, and creates the release on GitLab (`glab`) and on GitHub (`gh`, once the mirror has the tag).
Push nothing else to `dev` until it is done: that cancels CI's work on the release. Run again with the same version, it goes on from
where it stopped and publishes only what is missing; CI keeps its files for 3 days. A release is published: ask before running it.

Every push to `dev` is tested, then built, by GitLab CI (`.gitlab-ci.yml`, `scripts/ci/`; a test that fails publishes nothing): the exe on the Windows runner, the
Linux and Android apps in Docker, and all three replace the files of the pre-release `dev-rolling` on GitHub, whose tag follows
`dev` there and on GitLab. The file names stay the same. The apps offer it only where Development builds are picked, and read
its title, file names and notes: keep `publish-dev.sh` in step with `update.rs` and `Update.kt`. `windows-tools.ps1` installs what the runner lacks: keep its folders and `.cargo/config.toml`'s the same.
It runs on gitlab.kriss.li, a mirror of `origin` (`kr-win11` and `kr-docker01`), so a few minutes may pass before it starts.
`origin` itself must build nothing (`workflow` in `.gitlab-ci.yml`): its runners are in an office. The tag is moved on `origin`, never on a mirror.

## Git

`origin` is the self-hosted GitLab and the only remote; GitHub is a read-only mirror, never
push there. Work lands directly on `dev`, the default branch, with short commit messages. `main` is
the latest release: only `scripts/release.py` moves it. `tauri` is where work landed before `dev`, and
`egui` the app before the Tauri window: neither moves any more. No feature branches or merge requests unless asked.
