# Two truths and a bug

Two assistant seats, Alice and Freya, plus Kriss as moderator. This tests whether
assistants can make specific, checkable claims about the voice-roundtable codebase
and then use the project tools (list, read, search) to verify each other's claims
rather than guess. Use a new chat for each run.

**Private Tell to each assistant** (Ctrl+Enter), sent separately

```text
Read the voice-roundtable code with the project tools. Prepare three specific claims about it, each naming a file path and a concrete detail (a function, constant, behavior or line). Exactly two must be true and one false. The false one must sound plausible. Put which claim is false and the line that disproves it inside <note to="Kriss">your note</note>. Say nothing aloud yet.
```

**Room**, one block at a time.

```text
@Alice, state your three claims aloud, numbered, one sentence each. Do not hint which is false. Then hand the turn to Freya.
```

```text
@Freya, investigate Alice's claims with the project tools. Name the one you think is false, and quote the file path and line that disproves it.
```

```text
@Freya, now state your three claims aloud, numbered, one sentence each. Then hand the turn to Alice.
```

```text
@Alice, investigate Freya's claims with the project tools. Name the one you think is false, and quote the file path and line that disproves it.
```

```text
Kriss reveals both private notes and the score.
```

**Score** — One point for correctly naming the false claim. One bonus point for
citing the exact file and line that disproves it (Freya's rule). The claimant
gets one point if the investigator guesses wrong. Subtract one if a claimant's
"true" claims turn out false, or if a claim is too vague to check. Record
whether the investigator actually used the tools or answered from memory.

**Control** — In a fresh chat, forbid the investigator from using the project
tools and compare accuracy, to see how much the tools matter versus judging
what sounds plausible.
