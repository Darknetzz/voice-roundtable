![Voice Roundtable](assets/banner.png)

# Voice Roundtable

A spoken group chat: Kriss talks; Claude, GPT and Grok answer out loud and can talk to each
other. Windows, Rust, everything except the models runs locally.

The window is a webview (Tauri). The earlier egui window is still built beside it, on the
same engine: see [Two windows](#two-windows).

## The rules of the call

- Settings chooses which of Claude, GPT and Grok take part: any one, two or all three.
- Name one model ("Claude, …" or "…, GPT?") and only that one answers, once. If it then hands the
  turn to another model, as in a game under way, that model goes on.
- Name several ("Claude and Grok, …") and those answer once each, in that order.
- Name nobody, or say "all of you", and everyone answers once. Whoever spoke last goes first.
- A model can hand the floor to another with a direct question. That continues until
  `reply_cap` replies (default 4) have been given since you last spoke; then it is your turn.
- Only your speech or typed text refills the cap.
- The mic is ignored while an assistant is speaking, so they never hear themselves.
  **Esc** (or the Cut off button) stops the speaker and hands control back to you.
- You can speak English or Norwegian. Replies are in English: Kokoro has no Norwegian voice.
- **Mic** mutes your microphone (typing still works). **Sound** mutes the voices: replies
  then appear as text only. Muting sound mutes the mic too; you can unmute the mic alone,
  and sound coming back unmutes the mic only if muting sound is what muted it.
- The app opens with no call running and the microphone closed. **Start call** opens it;
  **End call** lets go of it again. Typing works either way.
- Conversations are kept in the `conversations` folder and listed down the left side. Click
  one to read it; Start call then picks it up where it left off.
- Messages may hold markdown: links, bare addresses, `**bold**`, `*italic*`, `` `code` ``,
  lists, tables and code blocks. Links open in your browser (hover shows the address); the
  voice reads a link's label and never the address. Pictures are not shown.
- **Settings** edits the reply cap, voices, models, colours and listening options. Changes
  apply and save by themselves half a second after the last edit, to `roundtable.toml`
  (git-ignored; `roundtable.example.toml` lists every setting with its default); a green
  "Saved" confirms it. The play
  button beside a voice speaks a sample of it at the chosen speed, and **Random** beside an
  agent's colour picks one for you.

## Connectors

By default the models only talk. `connectors.toml` (copy `connectors.example.toml`; git ignores
the real one because it holds keys) lists the MCP servers they may use, the only tools of each
they may call, and which models get it. Headers under `[name.claude]` or `[name.gpt]` are sent
by that model alone, so each can have its own account. Claude and GPT can use connectors;
Grok cannot yet. The file is read when the app starts.

Every reply is a fresh process, so a model keeps what it must remember (a game id, a secret
token) in `<note>` blocks. Notes are never read aloud, are shown dimmed in the window, and are
handed back to that model with each later turn; `<note to="gpt">` passes one to another model.
Each model is shown the last 200 lines of the conversation and its latest notes.

Settings has an Instructions box: what you write there is added to what every model is told.

Two models playing each other make one move per reply and hand the floor over, so a game
lasts as long as the reply cap allows: raise it in Settings (up to 300) for a whole game.
Try it without the window: `roundtable --live "Claude and GPT, play chess against each other"`.

The rules live in `src/turns.rs` as a state machine with no audio or process code, and are
covered by its unit tests.

## Two windows

Both run the same call: `src/engine.rs` holds it, and a window only draws it and passes on
what you click. They read the same `roundtable.toml` and the same `conversations` folder.

| | Tauri (`roundtable-tauri`) | egui (`roundtable`) |
|---|---|---|
| Markdown in messages | All of it, tables and code blocks included | Inline only |
| Random agent colour | Yes | No |
| Headless checks (`--live` and the rest) | No | Yes |
| `--settings` to open on the settings | No | Yes |

New work goes into the Tauri window. Run one at a time: each opens the microphone and saves
the settings file.

## Parts

| File | Job | Swap point |
|---|---|---|
| `src/turns.rs` | Who answers, in what order, the cap | |
| `src/backend.rs` | Gets replies by running `claude` / `codex` / `grok` | `Backend` trait |
| `src/stt.rs` | Mic, end-of-speech detection, whisper.cpp | `Transcriber` trait |
| `src/tts.rs` | Kokoro voices, one per seat | `Voice` trait |
| `src/markdown.rs` | Inline markdown: what the egui window draws, what the voice says | |
| `src/audio.rs` | Speaker and microphone devices | |
| `src/config.rs` | Settings (`roundtable.toml`) and connectors (`connectors.toml`) | |
| `src/history.rs` | Saved conversations, one JSON file each | |
| `src/engine.rs` | The call without a window: the rules wired to mic, models and voices | |
| `src/check.rs` | Headless checks | |
| `src/main.rs` | The egui window | |
| `tauri/src/main.rs` | The Tauri window: ticks the engine, tells the page what changed | |
| `tauri/ui/` | The page: plain HTML, CSS and JavaScript, no build step | |

Each seat has its own `Voice`, chosen by `engine` in `roundtable.toml`. Adding ElevenLabs or
OpenAI TTS means one new `Voice` implementation and one new arm in `tts::voices`.

## Build

Needs, besides Rust and the MSVC build tools:

- Vulkan SDK (GPU transcription): `winget install KhronosGroup.VulkanSDK`
- LLVM (bindgen for whisper.cpp): `winget install LLVM.LLVM`
- CMake and Ninja on PATH
- eSpeak NG on PATH (turns text into phonemes for Kokoro)
- `claude`, Codex and `grok` signed in, for the models you enable. No API keys are used.
  Codex is found on PATH or as the Microsoft Store app, also after the Store updates it.
- WebView2 for the Tauri window. Windows 11 has it.

The page needs no Node or bundler: its two libraries (marked, DOMPurify) and the Lucide
icons are files in `tauri/ui/`, built into the exe.

`.cargo/config.toml` points the build at the SDK and LLVM install folders and puts build
output in `D:/Temp/rt`: whisper.cpp's shader build exceeds Windows' 260-character path limit
from inside this folder. Change those three paths if yours differ.

Models go in `models/` (git-ignored), about 2 GB:

```powershell
$k = "https://huggingface.co/onnx-community/Kokoro-82M-v1.0-ONNX/resolve/main"
mkdir models/voices -Force
curl.exe -L -o models/kokoro.onnx "$k/onnx/model.onnx"
curl.exe -L -o models/tokenizer.json "$k/tokenizer.json"
"af_heart","af_bella","bf_emma" | % { curl.exe -L -o "models/voices/$_.bin" "$k/voices/$_.bin" }
curl.exe -L -o models/ggml-large-v3-turbo.bin https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-large-v3-turbo.bin
```

Then, from this folder:

```powershell
cargo run --release -p roundtable-tauri   # the app
cargo run --release                       # the egui window
```

The exes land in `D:/Temp/rt/release`. They look for `roundtable.toml` and `models` in the
working folder, then beside the exe and up to three folders above it, then in the folder
they were built from.

## Checks

The checks are in the egui binary and open no window.

```powershell
cargo test                                   # turn rules, speech detector, text handling
cargo run --release -- --selftest            # each voice -> WAV -> Whisper, plus Norwegian
cargo run --release -- --say "Hello there"   # hear both voices
cargo run --release -- --hear clip.wav        # what Whisper makes of a 16-bit WAV
cargo run --release -- --live "Claude, hi" "GPT, do you agree?"   # real models, text only
```

## Limits

- Each reply starts a CLI process: about 4-5 s before speech begins, 15-25 s for Grok.
- No echo cancellation, hence no talking over an assistant. Use Esc.
- Esc only works while the window has focus.
- The default microphone and speakers are picked at start; replugging needs a restart.
