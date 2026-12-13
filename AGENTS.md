# AGENTS.md

Voice Roundtable: a Windows desktop app (Rust 2024, egui/eframe) where one person talks and
Claude, GPT and Grok answer out loud. `README.md` describes what the app does and how to
build it; this file is what to know before changing the code.

## Commands

```powershell
cargo clippy --all-targets    # must be clean before committing
cargo test                    # turn rules, speech detector, text handling, config
cargo fmt                     # rustfmt.toml: max_width 120, use_small_heuristics "Max"
cargo run --release           # the app
cargo run --release -- --live "Claude, hi"   # real models, text only, no window
cargo run --release -p roundtable-tauri      # the webview prototype (no history list yet)
```

Build output goes to `D:/Temp/rt`, not `target/` (see `.cargo/config.toml`): whisper.cpp's
shader build passes Windows' 260-character path limit otherwise. The first build compiles
whisper.cpp and takes several minutes.

`--selftest`, `--say` and `--hear` need the files in `models/` (git-ignored, about 2 GB).
`--live` and the app need the `claude`, `codex` and `grok` CLIs signed in.

## Layout

| File | Job |
|---|---|
| `src/turns.rs` | Who answers, in what order, the reply cap. Pure state machine. |
| `src/backend.rs` | Runs `claude` / `codex` / `grok`, one process per reply (`Backend` trait) |
| `src/stt.rs` | Mic, end-of-speech detection, whisper.cpp (`Transcriber` trait) |
| `src/tts.rs` | Kokoro voices, one per seat (`Voice` trait) |
| `src/markdown.rs` | Inline markdown in messages: `spans` to draw, `spoken` for the voice. Pure. |
| `src/audio.rs` | Speaker and microphone devices (cpal) |
| `src/config.rs` | `roundtable.toml` and `connectors.toml` |
| `src/history.rs` | Saved conversations, one JSON file each in `conversations/` |
| `src/check.rs` | The headless checks behind `--selftest`, `--say`, `--hear`, `--live` |
| `src/engine.rs` | The call without a window: turns wired to mic, models and voices (`Engine`) |
| `src/lib.rs` | The modules above as a library, for the windows to use |
| `src/main.rs` | The egui window |
| `tauri/` | Prototype: the same engine in a webview (Tauri 2). `src/main.rs` ticks the engine, `ui/` is the page |

## Rules

- Keep `turns.rs` pure: no audio, processes, clocks or I/O. It takes events (`heard`,
  `replied`, `spoken`, `failed`, `cut`) and returns actions. Every rule change gets a unit
  test there.
- New model, speech-to-text or voice engines go behind the existing traits (`Backend`,
  `Transcriber`, `Voice`), not into `main.rs`.
- The models run as CLI processes with no tools, no project files and no user config. Keep
  it that way: a new flag must not open file, shell or web access. Tools come only from
  `connectors.toml`, restricted to the listed tool names.
- Secrets (connector headers) go in a file in the reply's temp folder or in environment
  variables, never on a command line. `connectors.toml` is git-ignored; never commit it and
  never print its values.
- Child processes are started with `backend::quiet` so no console window flashes.
- Text shown in the window is plain and short. Doc comments say what and why in one or two
  lines; match the existing tone.
- Check crates.io for the current version before adding or bumping a dependency.

## Traps

- `roundtable.toml` is tracked as the commented example, and the test
  `the_shipped_settings_file_is_the_defaults` checks it against the defaults. The app's
  Settings auto-save rewrites that same file without comments. If it shows as modified and
  that test fails, it is local settings, not your change: do not commit it.
- Codex from the Microsoft Store lives in a versioned folder that moves on update;
  `Cli::exe` looks it up again when the old path is gone. Do not cache CLI paths elsewhere.
- Variables starting with `CLAUDE` are removed from child processes: a Claude Code session's
  own variables break a nested `claude` login.
- The mic is closed while an assistant speaks (no echo cancellation). Anything that opens
  the mic goes through the one place that sets `mic_open`: `Engine::gate` in `engine.rs`.

## Git

`origin` is the self-hosted GitLab and the only remote; GitHub is a read-only mirror, never
push there. Work lands directly on `tauri`, the default branch, with short commit messages; `egui` is
the app as it was before the Tauri window. No feature branches or
merge requests unless asked.
