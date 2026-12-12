# Voice Roundtable

Run `bin\Release\net11.0-windows\Roundtable.exe` after building with `dotnet build -c Release`. Requires Windows, .NET 11 Desktop Runtime (SDK to build), Windows en-US desktop speech recognition, two enabled desktop voices and signed-in Codex and Claude Code executables. Put both on PATH. The app also checks the Codex Store installation and ~/.local/bin.

Use headphones. Click **Start mic** and say “Claude, suggest a weekend project.” The first assistant name selects the opening speaker. Codex starts by default. They alternate for 1–30 replies (default 6) per user utterance. Set 1 for a single answer. Type and press Enter to correct recognition or talk without the mic.

Speech detection immediately cuts off playback or cancels the pending CLI. Background noise can also interrupt. **Stop** or saying “stop” ends the exchange and closes the microphone. The limit leaves the mic on. **Clear** stops and forgets the conversation in the window.

One local recognizer uses the default recording device. Allow desktop microphone access in Windows privacy settings. Dictation may mishear names. No echo cancellation. Speech progress estimates the completed prefix at word boundaries and may omit the last word. Responses are limited to 800 characters and take a full CLI request before playback. Requests time out after two minutes.

Each CLI receives the last 40 labeled entries including your text and completed speech. Audio stays local. Existing provider usage limits, billing and data policies apply. No additional API key required. The app uses fresh temporary working directories and conversation-only prompts. Claude runs with an empty tool list and strict MCP settings. Codex runs ephemeral and read-only with user config, shell, search, hooks, plugins and apps disabled. CLI flags are not an OS isolation boundary. Tested with Codex 0.177.1 and Claude Code 2.1.337.

## Verification

Run `dotnet bin\Release\net11.0-windows\Roundtable.dll --test` for local speech synthesis, recognition from WAV, interruption, late response cancellation, routing and limit checks. Use `--live` to also send a three-turn island naming exercise to both providers. Check that the final answer includes the name and Claude's color. Test speech is rendered silently. For a hardware check, interrupt a spoken reply with “Claude, change the subject” and check that only the spoken prefix appears before your new turn.
