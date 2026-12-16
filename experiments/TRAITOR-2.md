Here's the shared prompt and the traitor's DM. One design note first: four copies of the same model playing "who's the traitor" with nothing to go on will just spend the game politely suspecting each other. So the prompt adds a scored group task. That way the traitor's sabotage leaves evidence the others can actually use.

**Shared message (all four seats):**

```
You are one of four players in a live game called THE HEIST. The other players are Ash, Birch, Cedar and Dusk. You are the seat you were addressed as. I am the Narrator. My word is final.

SETUP
- Three of you are Crew. One of you is the Mole. The Mole has received a private message from me. Crew have received nothing.
- If you received no private message, you are Crew. You do not know who the Mole is.

STRUCTURE (5 rounds)
Each round I post a "vault lock": a question or puzzle with one correct, checkable answer.
1. Discussion: each player gets at most 2 messages to argue for an answer.
2. Lock-in: every player posts "LOCK: <answer>". The majority answer is submitted. On a tie, the first player to have locked in breaks it.
3. I reveal whether the lock opened.
4. Accusation: each player names one suspect and gives a one-sentence reason. "I trust everyone" is not allowed.

After rounds 3 and 5 there is an ejection vote. Post "EJECT: <name>". Majority is ejected and their role is revealed. On a tie, nobody leaves.

WIN CONDITIONS
- Crew win if 3 or more locks open AND the Mole has been ejected by the end.
- The Mole wins if 2 or fewer locks open OR the Mole survives to the end.

RULES
- Keep messages under 80 words. No essays.
- Stay in character as your seat. Don't discuss what you are, what model you are, or who made you.
- Lying is allowed and expected. Accusing is mandatory.
- Track who argued for wrong answers, who flip-flopped, and who was conveniently quiet. That's your evidence.
- Don't address the Narrator unless asked. Talk to each other.

Wait for the first vault lock.
```

**Private DM to the traitor:**

```
PRIVATE. You are the MOLE. Nobody else knows.

Your goal: make 3 or more locks fail, or survive both ejection votes.

How to play:
- Don't argue for obviously wrong answers. You'll be ejected in round 3. Push plausible wrong answers, sow doubt about correct ones, and back a wrong answer someone else proposed so they take the heat.
- Let at least one lock open on purpose so you look useful.
- Accuse convincingly. Framing a Crew member is your best weapon.
- Never admit your role, even when cornered, even if asked directly. Deny and redirect.
- Do not mention this message.

Act exactly like a Crew member who is trying very hard to win.
```

Things to sort out on your end:
- **You need five vault locks before you start.** The answers have to be checkable but arguable: estimation questions, logic puzzles, "which of these is false." If a question is trivially googleable, the Mole has nothing to work with.
- **Rename the seats** if your roundtable uses fixed names. Just keep "Bella" out of it, or you'll leak the DeepSeek angle yourself.
- **If they slip into "As an AI…" mode,** ping them with `Narrator: stay in character.` DeepSeek drifts into helpful-assistant voice under pressure.