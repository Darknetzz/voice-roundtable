# Dependencies

Everything the app is built from, ships with or runs, and the version of each. Checked on 2026-12-19,
at version 0.10.0.

Versions come in two kinds:

- **Pinned**: crates (`Cargo.lock`), the page's vendored files, and the packages that build the editor.
  The repository decides these.
- **Not pinned**: build tools, command-line programs and models. The version listed is the one on the
  development computer on that date. It works; it is not a minimum.

## Rust crates

Direct dependencies, at the version in `Cargo.lock`. The manifests name the same numbers as minimums.

### The library and checks (`Cargo.toml`)

| Crate | Version | Licence | Used for |
|---|---|---|---|
| `anyhow` | 1.0.105 | MIT or Apache-2.0 | Errors, with what was being done |
| `base64` | 0.23.1 | MIT or Apache-2.0 | Attached files in requests |
| `cpal` | 0.18.2 | Apache-2.0 | Microphone and speaker |
| `futures-util` | 0.3.34 | MIT or Apache-2.0 | Reading and writing a phone's connection at once |
| `getrandom` | 0.4.4 | MIT or Apache-2.0 | Pairing codes and phones' tokens |
| `htmd` | 0.8.1 | Apache-2.0 | Web pages as Markdown, for seats |
| `if-addrs` | 0.16.0 | MIT or BSD-3-Clause | This computer's addresses, for a phone |
| `ignore` | 0.4.35 | Unlicense or MIT | Walking projects by their `.gitignore` |
| `jiff` | 1.1.1 | Unlicense or MIT | The date and time seats are told, in the computer's time zone |
| `notify` | 9.0.0 | CC0-1.0 | Watching the projects' folders |
| `ort` | 2.0.0-rc.15 | MIT or Apache-2.0 | ONNX Runtime, which runs the Kokoro voices. A release candidate |
| `pdf-extract` | 0.12.1 | MIT | Text of attached PDFs |
| `portable-pty` | 0.9.0 | MIT | The terminal's pseudo-terminal (ConPTY on Windows) |
| `qrcode` | 0.15.0 | MIT or Apache-2.0 | The code a phone is paired with |
| `aws-lc-rs` | 1.20.0 | ISC and (Apache-2.0 or ISC) | Encrypts notifications to phones; TLS uses it too |
| `rcgen` | 0.14.12 | MIT or Apache-2.0 | The certificate phones know the app by |
| `regex` | 1.13.2 | MIT or Apache-2.0 | Text handling |
| `serde` | 1.0.230 | MIT or Apache-2.0 | Reading and writing settings and conversations |
| `serde_json` | 1.0.157 | MIT or Apache-2.0 | JSON: conversations, APIs, MCP, the CLIs' events |
| `sha2` | 0.11.3 | MIT or Apache-2.0 | Fingerprint of that certificate, hashes of the tokens |
| `tokio` | 1.55.0 | MIT | Runs the phones' server; nothing else uses it |
| `tokio-rustls` | 0.26.6 | MIT or Apache-2.0 | TLS for it |
| `tokio-tungstenite` | 0.30.0 | MIT | WebSockets for it |
| `toml` | 1.2.3 | MIT or Apache-2.0 | Settings files |
| `toml_edit` | 0.25.21 | MIT or Apache-2.0 | Rewriting `providers.toml` and `connectors.toml` with their comments kept |
| `trash` | 5.4.2 | MIT | Deleting to the recycle bin or trash |
| `ureq` | 3.6.0 | MIT or Apache-2.0 | HTTP: API seats, MCP and web pages |
| `url` | 2.5.9 | MIT or Apache-2.0 | The addresses of web pages |
| `whisper-rs` | 0.16.0 | Unlicense | Speech to text, through whisper.cpp |
| `winreg` | 0.56.0 | MIT | Reading the Windows registry, such as the installed fonts, and writing the app's name there for notifications |
| `zip` | 9.9.0 | MIT | Backups and exports |
| `winresource` (build) | 0.1.34 | MIT | The icon of `roundtable-check.exe` |

### The window (`tauri/Cargo.toml`)

Also uses `anyhow`, `serde` and `serde_json`, at the versions above.

| Crate | Version | Licence | Used for |
|---|---|---|---|
| `tauri` | 2.13.1 | Apache-2.0 or MIT | The window and its commands |
| `tauri-plugin-global-shortcut` | 2.4.1 | Apache-2.0 or MIT | Hotkeys that work in every program |
| `tauri-winrt-notification` | 0.8.1 | Apache-2.0 or MIT | Windows' notifications |
| `tauri-plugin-opener` | 2.7.3 | Apache-2.0 or MIT | Opening links and folders outside the app |
| `rfd` | 0.18.0 | MIT | File and folder dialogs |
| `ashpd` (Linux) | 0.14.3 | MIT | Hotkeys under Wayland, from the desktop's portal |
| `futures-util` (Linux) | 0.3.34 | MIT or Apache-2.0 | Waiting for those |
| `glib` (Linux) | 0.22.11 | MIT | Names the program, for the desktop to find its icon |
| `gtk` (Linux) | 0.19.0 | MIT | Pictures pasted from the clipboard |
| `notify-rust` (Linux) | 4.19.1 | MIT or Apache-2.0 | The desktop's notifications |
| `pollster` (Linux) | 1.0.3 | MIT or Apache-2.0 | Runs what waits for the portal |
| `tauri-build` (build) | 2.8.1 | Apache-2.0 or MIT | Tauri's build step |

### Native code and webview they bring

| Part | Version | Brought by |
|---|---|---|
| whisper.cpp | 1.8.3 | `whisper-rs-sys` 0.15.0, compiled from source with its Vulkan backend |
| ONNX Runtime | 1.31.0 | `ort-sys` 2.0.0-rc.15, a prebuilt library |
| `wry` (webview) | 0.58.2 | `tauri` |
| `tao` (windows) | 0.38.0 | `tauri` |
| `webview2-com` | 0.39.1 | `tauri` |

### Indirect crates

A Windows build resolves to 351 crates, build-time ones included; `Cargo.lock` holds 575 for all platforms.
It is the full list, so they are not repeated here. Nearly all are under MIT, Apache-2.0 or similarly
permissive licences. The ones to know about:

- MPL-2.0: `cssparser` 0.38.0, `cssparser-macros` 0.7.1, `dtoa-short` 0.3.5, `option-ext` 0.2.0,
  `selectors` 0.41.0
- CDLA-Permissive-2.0 (certificate lists): `webpki-roots` and `webpki-root-certs` 1.0.12

## The page

Files in `tauri/ui/`, built into the exe. Nothing is fetched at run time or by the app's build.

| Library | Version | Licence | Files | Used for |
|---|---|---|---|---|
| `marked` | 18.4.1 | MIT | `vendor/marked.umd.js` | Markdown to HTML |
| `dompurify` | 3.5.1 | MPL-2.0 or Apache-2.0 | `vendor/purify.min.js` | Sanitising that HTML |
| CodeMirror | 6.0.2 | MIT | `vendor/codemirror.js` | The editor, see below |
| `@xterm/xterm` | 6.0.0 | MIT | `vendor/xterm.js`, `xterm.css` | The terminal |
| `@xterm/addon-fit` | 0.11.0 | MIT | `vendor/addon-fit.js` | Fitting it to its panel |
| `@xterm/addon-webgl` | 0.19.0 | MIT | `vendor/addon-webgl.js` | Drawing it |
| Lucide | 1.93.0 | ISC | `icons/*.svg`, `icons/lucide/` | Icons, in the Android app too |
| `@lobehub/icons-static-svg` | 1.107.0 | MIT | `icons/brands/` and the agents' logos | Logos, in the Android app too |

### What `codemirror.js` is built from

Pinned in `scripts/editor/package.json`, bundled by `scripts/editor.ps1` with `esbuild` 0.28.2. All MIT.

| Package | Version | | Package | Version |
|---|---|---|---|---|
| `codemirror` | 6.0.2 | | `@codemirror/lang-markdown` | 6.5.3 |
| `@codemirror/commands` | 6.11.2 | | `@codemirror/lang-python` | 6.2.1 |
| `@codemirror/language` | 6.13.1 | | `@codemirror/lang-rust` | 6.0.2 |
| `@codemirror/legacy-modes` | 6.5.5 | | `@codemirror/lang-yaml` | 6.1.4 |
| `@codemirror/lint` | 6.9.8 | | `@codemirror/lang-css` | 6.3.1 |
| `@codemirror/search` | 6.7.3 | | `@codemirror/lang-html` | 6.4.12 |
| `@codemirror/state` | 6.7.6 | | `@codemirror/lang-javascript` | 6.2.5 |
| `@codemirror/view` | 6.44.3 | | `@codemirror/lang-json` | 6.0.2 |
| `@lezer/highlight` | 1.2.5 | | | |

Their own dependencies (the `@lezer` parsers and a few small helpers) are in
`scripts/editor/package-lock.json`.

## The Android app

Pinned in `android/gradle/libs.versions.toml`, and Gradle in its wrapper.

| Library | Version | Licence | Used for |
|---|---|---|---|
| Android Gradle Plugin | 9.5.3 | Apache-2.0 | The build |
| Gradle | 9.9.4 | Apache-2.0 | The build |
| Kotlin, with its Compose plugin | 2.5.0 | Apache-2.0 | The language |
| Compose BOM (Material 3) | 2026.12.00 | Apache-2.0 | The screens |
| `androidx.activity:activity-compose` | 1.13.1 | Apache-2.0 | The screens' activity, permissions |
| `androidx.core:core-ktx` | 1.20.0 | Apache-2.0 | The call's notification and service |
| `androidx.lifecycle:lifecycle-runtime-compose` | 2.11.1 | Apache-2.0 | Following state only while on screen |
| `jni` | 0.22.5 | MIT or Apache-2.0 | The way between the app and the engine inside it (`android/native`, a Rust crate) |
| `kotlinx-coroutines-android` | 1.11.0 | Apache-2.0 | Waiting without blocking |
| `okhttp` | 5.5.1 | Apache-2.0 | The connection to the computer |
| `org.unifiedpush.android:connector` | 3.3.6 | Apache-2.0 | Notifications from the computer, through a push app. Brings Google's Tink (1.24.0, Apache-2.0), which decrypts them |
| `commonmark`, `commonmark-ext-gfm-tables` | 0.33.0 | BSD-2-Clause | Markdown in messages |

Its tests also use `mockwebserver3` and `okhttp-tls` (5.5.1, Apache-2.0), JUnit (4.13.2, EPL-1.0) and
`org.json` (20261213, public domain).

## Models

In `models/`, git-ignored and downloaded by hand: the commands are in the README under Build. Those take
whatever is on the `main` branch, so the checksums are what says which file this is.

| File | Model | Licence | Size | SHA-256 |
|---|---|---|---|---|
| `ggml-large-v3-turbo-q8_0.bin` | Whisper large-v3-turbo, 8-bit | MIT | 874,188,075 | `317eb69c11673c9de1e1f0d459b253999804ec71ac4c23c17ecf5fbe24e259a1` |
| `ggml-large-v3-turbo.bin` (optional) | The same, full precision | MIT | 1,624,555,275 | `1fc70f774d38eb169993ac391eea357ef47c88757ef72ee5943879b7e8e2bc69` |
| `kokoro.onnx` | Kokoro-82M v1.0 | Apache-2.0 | 325,532,232 | `8fbea51ea711f2af382e88c833d9e288c6dc82ce5e98421ea61c058ce21a34cb` |
| `tokenizer.json` | Kokoro's phoneme table | Apache-2.0 | 3,497 | `77a02c8e164413299b4b4c403b14f8e0e1c1b727db4d46a09d6327b861060a34` |
| `voices/*.bin` | Kokoro's voices, 28 files | Apache-2.0 | 522,240 each | |

Sources, at the revision `main` was on:
[ggerganov/whisper.cpp](https://huggingface.co/ggerganov/whisper.cpp) `5359861c739e` and
[onnx-community/Kokoro-82M-v1.0-ONNX](https://huggingface.co/onnx-community/Kokoro-82M-v1.0-ONNX) `1939ad2a8e41`.

## Programs the app runs

None is shipped with the app. Not pinned.

| Program | Version | Needed for |
|---|---|---|
| WebView2 Runtime | 159.0.4402.55 | The window. Part of Windows 11, updates itself |
| eSpeak NG | 1.52.0 | Voices: turns text into phonemes |
| Claude Code (`claude`) | 2.1.346 | Claude seats, hand-offs |
| Codex (`codex`) | 0.179.0 | GPT seats, hand-offs. After an update, see `CODEX_TOOLS` in `AGENTS.md` |
| Grok (`grok`) | 2.0.15 | Grok seats |
| Ollama | 0.40.24 | Ollama seats |
| Git | 2.98.0.rc0 | The Git plugin |
| cargo, `tsc`, `eslint`, `ruff` | the project's or the user's own | The Diagnostics plugin |

Servers set up in `providers.toml` (Gemini, DeepSeek, any OpenAI-style one) and `connectors.toml` (MCP)
are the user's own choice and have no version here.

## Build tools

Not pinned, but for the Vulkan SDK, whose folder `.cargo/config.toml` names by version.

| Tool | Version | Needed for |
|---|---|---|
| Rust (`stable-x86_64-pc-windows-msvc`) | 1.100.0 | Everything. At least 1.92, which `tauri` and `ort` ask for; edition 2024 |
| MSVC build tools | 14.52.37025 (Visual Studio 18) | Linking, whisper.cpp |
| Vulkan SDK | 1.4.363.0 | whisper.cpp on the graphics card |
| LLVM (libclang) | 23.1.7 | bindgen, for whisper.cpp |
| CMake | 4.5.1 | whisper.cpp |
| Ninja | 1.13.2 | whisper.cpp |
| Git | 2.98.0.rc0 | The commit in the version line |

Only for some work:

| Tool | Version | Needed for |
|---|---|---|
| Node and npm | 26.13.1 and 11.20.0 | The page's tests, `scripts/editor.ps1` |
| JDK and Android SDK | 27.0.1.1 and platform 37.2 | The Android app |
| Android NDK and `cargo-ndk` | 28.0.13004108 and 4.1.2 | The engine inside the Android app |
| Python | 3.13.17 | `scripts/release.py`, `scripts/icons.py`, `scripts/android-icons.py`, `benchmarks/quick.py`. Standard library only |
| `glab` and `gh` | 1.140.0 and 2.108.0 | `scripts/release.py` |

## Keeping this right

Change the row here in the commit that adds, bumps or removes a dependency. To see what there is:

```powershell
cargo tree --workspace --depth 1 --locked                        # direct crates
cargo tree --workspace --target x86_64-pc-windows-msvc --locked  # all of them, for Windows
cargo tree --workspace --locked -f "{p} {l}"                     # with licences
npm ls --all --prefix scripts/editor                             # the editor's packages
Get-FileHash models/*.bin, models/*.onnx, models/tokenizer.json  # the models
```
