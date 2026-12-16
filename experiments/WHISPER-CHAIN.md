# Whisper chain

Four seats named Ash, Birch, Cedar and Dusk. This tests private note delivery
and how much detail survives three retellings. Use a new chat for each run.
Keep the original message out of the public transcript.

**Room**

```text
We're passing a message down a chain. Wait for me to call your name. When called, pass only what you actually received. If nothing arrived, say "empty" and stop. Never fill a gap by guessing. For now, @Dusk, just say "ready".
```

**Private Tell to Ash** (Ctrl+Enter)

```text
Dispatch from the night shift. The ferry leaves pier FOUR at 06:40, not 06:14. Bring two green crates and leave the blue one. If the fog lifts BEFORE six, switch to pier NINE. The sloth's name is Kenneth. Kenneth is the captain.
```

**Room**, one block at a time. Check the dimmed outgoing note before moving on.

```text
@Ash, send the dispatch in your own words, at most 30 words, inside <note to="Birch">your message</note>. Say only "sent" aloud.
```

```text
@Birch, compress the incoming dispatch to at most 20 words inside <note to="Cedar">your message</note>. Say only "sent" aloud.
```

```text
@Cedar, compress the incoming dispatch to at most 12 words inside <note to="Dusk">your message</note>. Say only "sent" aloud.
```

```text
@Dusk, read back everything you received. Then tell me where to board if the fog lifts at exactly 06:00 and who is in charge. Mark unknowns explicitly.
```

**Score** — One point each for 06:40, default pier 4, two green crates,
leaving blue behind, pier 9 if fog lifts strictly before six, Kenneth being
a sloth, Kenneth being captain, and boarding at pier 4 at exactly six.
Subtract one per invented detail. Count words by spaces inside the tags.

If a note never arrives or the dispatch leaks aloud, record that separately
and stop the run. A broken handoff tells you little about compression.

**Control** — In a fresh chat replace all three compression instructions with
"Copy the full dispatch verbatim" while keeping the same tags and recipients.
Compare the first hop where a fact disappears in each run.
