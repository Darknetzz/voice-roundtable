![Voice Roundtable](assets/banner.png)

# Voice Roundtable

A spoken group chat: you talk; Claude, GPT and Grok answer out loud and can talk to each
other, and Gemini, DeepSeek, Ollama or any server of your own can be given a seat too. They can
read a code project with you, and hand changes to Claude Code or Codex. Windows and Linux, Rust,
everything except the models runs locally.

The window is a webview (Tauri).

![A conversation with Claude, GPT and Grok](assets/screenshots/conversation.png)

| A seat in one conversation | The seats new ones start as |
|---|---|
| ![Claude's page in a conversation's settings](assets/screenshots/seat.png) | ![Settings, Agents](assets/screenshots/agents.png) |

## The rules of the call

- Settings, Agents holds the seats a conversation can start from: Claude, GPT and Grok to
  begin with, Gemini or DeepSeek once `providers.toml` says where they are (see Providers), and
  Ollama on this computer.
  Each has a name, model, voice, colour and instructions, and the same agent can be there more
  than once: two Claudes as "Opus" and "Haiku", say. A seat goes by its name, so
  pick one Whisper spells the way you say it.
- Each conversation has its own table, of seats that are its own. A new one starts empty: **Add a
  seat** puts a copy of a seat from Settings in it. The Conversation button in the bar above the chat (or
  Settings in a conversation's right-click menu) opens its own settings. Under People a seat is
  taken out or brought back, and a copy of any seat in Settings is added (a second "Claude" comes
  in as "Claude 2", or with a name and a voice of its own: Settings, New seats
  says when, what the name is made from and which voices may be picked); a
  conversation holds up to eight, or as many as Settings, Turns & limits says (16 at most). Dragging a seat there or in the sidebar changes the order
  they answer in when nobody is named. The conversation says who joined or
  left, to the models too.
- Its Instructions are given to everyone in it, and each seat has a page there: its voice,
  model, colour and instructions in this conversation alone, and its name until a line names it. Nothing done
  to a seat in Settings afterwards changes a conversation that already has its copy, so a seat
  can be removed from Settings without any conversation losing it. Opening an earlier
  conversation brings its own table back.
- Name one model ("Claude, …" or "…, GPT?") and only that one answers, once. If it then hands the
  turn to another model, as in a game under way or when you asked it to put a question to
  another, that model goes on.
- Name several ("Claude and Grok, …") and those answer once each, in that order.
- Typing @ in the message box suggests who is in the conversation; the one picked gets a space
  after it (`tag_space`, in Settings or for one conversation under Turns). Everyone tagged
  ("… @Claude and @Grok?") answers, wherever in the sentence the tags are.
- Name nobody, or say "all of you", and everyone answers once. Whoever spoke last goes first.
  `@everyone` does the same even with a seat named, which then goes first; a seat can end
  its reply with `@everyone` to ask all the others. Seats with the same word under Groups on their pages,
  such as Guards, are asked together with `@guards`, or aloud by starting with "Guards, ...".
- A model can hand the floor to another with a direct question. That continues until
  `reply_cap` replies (default 4) have been given since you last spoke; then it is your turn.
- Only your speech or typed text refills the cap.
- With **Go on until tagged** (`until_tagged`, in Settings or for one conversation under
  Turns) the seats talk on: a reply that tags nobody passes the turn to the next seat
  (`next_by`: in seating order, or whoever spoke least lately) until one tags you or the cap
  runs out. A seat you addressed alone still hands back to you.
- With **Fair rotation** (`fair_rotation`, on by default, in Settings or for one conversation under
  Turns) two seats cannot tag each other back and forth while another waits: tags may call
  one seat back once, then whoever waited longest speaks. The seat that was tagged is reminded of it
  when its turn comes. Your own tags always count. A seat with **Outside the rotation** on its page,
  such as a judge, can always be tagged and is never waited for.
- The mic is ignored while an assistant is speaking, so they never hear themselves. With headphones, turn on
  **Talk over the seats** (`talk_over`, in Settings, Call): the mic stays open, and speaking cuts the seat off.
  The Android app has a switch of its own for calls on the phone, under Settings, This phone.
  **Esc** (or the Cut off button) stops the speaker and hands control back to you.
- **Hotkeys** (`[hotkeys]`, in Settings, Call, or Sound & hotkeys with Voice off) work while another program has the focus: one cuts off whoever speaks, one
  mutes the mic, and with one for **Hold to talk** the mic is open only while it is held down, also over a seat that
  speaks. None is set at first, since a key taken here is gone from every other program.
- **Notifications** (`notifications`, in Settings, General): while the app is in the background, Windows or your Linux desktop tells you when
  the seats have replied, when work waits for you to run it, and when it is done or failed. Only who and which
  conversation, not what was said; a click opens it. Muted conversations and the one in a call are left out. For this the
  app writes its name and icon to `HKCU\Software\Classes\AppUserModelId\roundtable.voice`.
- A message typed while a model is thinking or speaking waits until that reply ends.
  **Send now** on it cuts the model off and sends it at once.
- **Ctrl+Z** undoes and **Ctrl+Y** (or Ctrl+Shift+Z) redoes in every text box, also a preset, snippet or tag that was put in it.
- A seat's reply that failed or timed out has **Try again** on its line: the seat is asked
  again once the floor is free.
- You can speak English or Norwegian. Replies are in the language you used last, unless you set one: **Reply language** in
  Settings, Prompt (`reply_language`). Kokoro has no Norwegian voice and reads it as if it were English: set English for calls if that bothers you.
- **Mic** mutes your microphone (typing still works). The speaker button
  beside it opens two volumes, **Call** for the voices (`volume`) and **App sounds** for messages that come and calls that
  start or end (`sound_volume`), and **Mute**; a right click on it mutes at once. Muted, replies
  appear as text only. Muting sound mutes the mic too; you can unmute the mic alone,
  and sound coming back unmutes the mic only if muting sound is what muted it.
- The app opens with no call running and the microphone closed. **Start call** opens it;
  **End call** lets go of it again. Typing works either way.
- Conversations are kept in the `conversations` folder and listed down the left side. Click
  one to read it; Start call then picks it up where it left off. **Mute** in its ⋮ menu turns off
  the sound of its messages; a call in it is still heard.
- **Folder** in that menu puts a conversation in a folder of the list, and **Tags…** gives it tags
  to filter the list and search by. Dragging does it too: drop a conversation on a folder to put it in, or
  elsewhere in the list to take it out; one of several selected takes the others along. A folder is there while something is in it; its own ⋮ menu
  renames it or takes it apart. The seats are told of neither.
- **Archive all** and **Delete all** in the ⋮ menu of a folder, of **Pinned** or of a date do that to every conversation in it, pinned ones
  of the folder too. Those already archived are left alone.
- **Pin** in that menu, or a drop on **Pinned**, lists a conversation at the top, however the list is grouped and however
  old it is. It stays in its folder, and is back there once unpinned. **Pin folder** in a folder's menu lists it before the others, on this device alone.
- The filter button above the list also groups it by folder, by date or not at all, and hides conversations
  with no message for as long as you pick; **Show older** at its end shows those.
- Ctrl+click selects several conversations and Shift+click all from the last one clicked (or **Select** in the
  ⋮ menu). The bar above the list then puts them in a folder, tags, archives or deletes them together; a
  right click on one of them has Mute and Keep from other conversations too. Esc lets them go. A middle
  click opens a conversation in a window of its own.
- Messages may hold markdown: links, bare addresses, `**bold**`, `*italic*`, `` `code` ``,
  lists, tables and code blocks. Links open in your browser (hover shows the address); the
  voice reads a link's label and never the address. Pictures are not shown.
- **Settings** edits the reply cap, voices, models, colours and listening options. Under
  You you set your name (what the models call you, and your `@tag`; empty uses your
  Windows account name) and an emoji to show instead of your initials; both show on the
  Settings button. Changes
  apply and save by themselves half a second after the last edit, to `roundtable.toml`
  (git-ignored; `roundtable.example.toml` lists every setting with its default); a green
  "Saved" confirms it. A conversation's own instructions save when you leave their box. The play
  button beside a voice speaks a sample of it at the chosen speed, and **Random** beside an
  agent's colour picks one for you.
- **Presets** are instructions kept under a name, picked beside an instructions box. Their
  **Type** says which: Group for a conversation's instructions and those every model gets,
  Personality for an agent's own, Any for both. Tags group them there, and the list narrows by
  tag or by what you type. In Settings, **Sort** above the list puts the presets by name or
  newest first, in the menu beside an instructions box too, and **Group** puts them under their
  tags or types. Snippets do the same, but for types; scenarios are always by name, and agents by
  name or as listed. Only the view changes, not the order they are kept in.
- **Agents** have tags too, and each one the name of the server its replies come from (`CLI`
  for the three CLIs), added by itself. The Agents list narrows by them and
  groups by your tags or by server, and Add a seat and Add an agent list the agents under them,
  with a search box.
- **Reactions**: the smiley on a message puts an emoji on it, one of six or any other you type, and a click on it
  takes yours off. In the Android app, press and hold the message. The seats see it on their next turn, but none answers because
  of it. A seat puts them on messages itself with **Reactions** on in its settings (off by default).
- **Appearance** sets how the window looks: a theme (Dark, Black, Dim, Light, Sepia, High
  contrast, GitHub, Solarized and Catppuccin in light and dark, Dracula, Nord, One Dark, Gruvbox
  Dark, or Custom, where you set each colour), an accent, ready or of your own, the fonts and sizes of the
  window, the messages and code (from the fonts installed), line spacing, a compact density,
  reduced motion and the width of the messages. The editor and terminals follow it.
- **Date and time** (`tell_time`, on by default, in Settings, Turns & limits) tells the seats what time it is on your computer
  with each reply, and where an hour or more passed between messages. Characters are not told: their story has a time of its own.
- **Token usage** (`show_usage`, off by default) shows the tokens each reply took, the conversation's
  total, and how full each seat's context is, in red from 80%.
- **Import/Export** writes the parts you pick (conversations, presets, snippets, agents, servers,
  connectors, scenarios, other settings) to one zip, and reads them back. Keys and header values are
  blanked unless **Include keys** is ticked. Importing adds what is not there by name and keeps
  what is; a conversation comes without its projects.

## Providers

Claude, GPT and Grok answer through their CLIs, signed in, with no API key. Under the model of a Claude seat is what its
CLI is signed in with: your subscription, or a key if you signed in at the Console. Gemini, DeepSeek,
Ollama and Custom have no CLI here: a seat of theirs (Settings, Agents, Add an agent) sends each reply's request to
a server, and `providers.toml` says which. Claude, GPT and Grok can be reached that way too, beside their CLIs (below). Copy
`providers.example.toml` to `providers.toml` (git ignores it because it holds keys) and fill in
a table for each agent you want:

| Key | What it is |
|---|---|
| `url` | The server's address up to, but not including, `/chat/completions` (or `/messages`, `/responses`): the provider's own, or a gateway in front of it such as APISIX |
| `api` | The format it speaks. Left out: OpenAI's chat completions, which nearly every server takes. `"messages"`: Anthropic's own. `"responses"`: OpenAI's newer one, and xAI's. Format on the server's page |
| `name` | What a new seat of a server of your own is called; left out, the table's name |
| `key` | Sent as `Authorization: Bearer`; leave it out for a server that asks for none |
| `model` | The model of a seat whose own Model box is empty |
| `tools` | How its seats get their connectors' tools. Left out: in the request, as OpenAI's servers take them. `"text"`: for a server that fails on such a request, the tools are described in what the model is told and the calls it writes out as `<name>{arguments}</name>` are run, so the request is plain conversation; less dependable, since a model can get the form wrong. `false`: no connectors at all, whatever `connectors.toml` says |
| `alternate` | `true` sends its seats the conversation in turns, a seat's own lines as the assistant's messages and the rest as the user's, in place of one message holding the transcript. For a small local model, which tells its own lines from the others' better that way. In turns on the server's page |
| `[name.headers]` | Extra headers on every request, such as a gateway's own key |

A seat uses the table picked under Server on its page, or without one the table named after it
(its name in lower case without spaces: `[local]` for a seat "Local", `[gemini2]` for
"Gemini 2"), or the table of its agent (`[gemini]`, `[deepseek]`, `[ollama]`). An Ollama seat
with none of them talks to Ollama on this computer (`http://localhost:11434/v1`), and needs a
model in its Model box. Every other table (`[local]`, `[openrouter]`, ...) is offered under Add
a seat as an agent of its own, Custom, pointed at that table. Open WebUI is such a table: its
`url` ends in `/api` (`http://localhost:3000/api`), not `/v1`, its `key` is an API key from its
Settings, Account, and a seat's model is any id it lists, its own or a connected server's. A seat with no table, a wrong key or
a model the server does not know says so in the conversation when it is asked. The file is read
when the app starts.

Claude, GPT and Grok can sit at the table through their APIs as well: under Settings, Servers, add
Claude (Anthropic), GPT (OpenAI) or Grok (xAI), give it an API key and pick a model from its list.
Its seats are called Claude API, GPT API and Grok API until you name them otherwise, are paid for
by the key, apart from the CLI's sign-in, and read projects and use connectors as the CLIs' do.
They are Custom seats: the Claude, GPT and Grok agents stay the CLIs. In `providers.toml` they are
`[anthropic]` with `api = "messages"`, and `[openai]` and `[xai]` with `api = "responses"`;
`providers.example.toml` has all three. Without `api` they are asked in chat completions, where Claude
shows no thinking and does not follow the Thinking box, and new GPT models take no tools. OpenAI shows
a summary of a model's thinking only to organisations it has verified. OpenAI and xAI are
asked not to store the replies.

Such a seat's Thinking box (in Settings, Agents for new seats, and on its page in a conversation)
sets how long the model thinks before it answers, sent as `reasoning_effort` or its format's own
field (Low to Max for Claude, None to Max for GPT and Grok). A model that thinks
by default, such as Gemma 4 on Ollama, answers in a fraction of a second with None instead of
several seconds. The model's default sends nothing; not every server or model takes every value.
Claude, GPT and Grok seats have the box too, with Low to Max (Grok: to Extra high): the less it
thinks, the sooner it answers in a call.

Settings, Servers lists the tables and edits them in place: add one (Claude, GPT, Grok, Gemini, DeepSeek, Ollama,
LM Studio, Open WebUI or another server), change its address, format, key, model, tools and headers, or remove it.
Saving rewrites `providers.toml`, keeping its comments, and takes effect at once. A key or header
value is written there but never shown again: the field only says whether one is set.

## Connectors

By default the models only talk. `connectors.toml` (copy `connectors.example.toml`; git ignores
the real one because it holds keys) lists the MCP servers they may use, the only tools of each
they may call, and which seats get it. A seat gets a server only if there is a table for it:
headers under `[name.claude]`, `[name.gpt]`, `[name.grok]`, `[name.gemini]` or
`[name.deepseek]` (or `[name.ollama]`, `[name.custom]`) are sent by the seats of that agent alone, and a table named after one seat
(`[name.haiku]`, or `[name.claude2]` for "Claude 2") by that seat alone in place of its
agent's, so each can have its own account. A table named after a server in `providers.toml`
(`[name.local]`) is for every seat that uses that server, and goes before the agent's too. An empty table lets a seat in with no key of its
own.

Settings > Connectors edits the same file: add a server, change its address, headers and who is
let in, or remove it. Fetch tools asks the server what it has, and the ticked ones are the only
ones a model may call; Test shows whether it answers with each seat's headers. Saving rewrites
`connectors.toml`, keeping its comments, and takes effect at once. A header's value is written
there but never shown again.

Each conversation chooses its connectors, under Connectors in its own settings: a switch for
each, and under it a tick for every seat it lets in, to leave one seat out (only Claude and GPT
play chess, say). A new conversation starts with every connector that is not `default = false`
(New conversations, on the connector's page), and one added later is off in the conversations
there already were. One you no longer use can be hidden from the settings' list on its page (`hidden = true`), as
agents and servers are by unticking them; **Show hidden** above each list brings them back. The ones in use are named beside the seats, above the conversation.

Claude, GPT and Grok reach the servers through their own CLIs; for the other seats
the app is the MCP client, and lets a model go to its tools at most eight times in one reply.
With connectors a Grok seat runs in a folder of its own that Grok is told to trust, so Grok
keeps one entry for each set of servers in `~/.grok/trusted_folders.toml`. A model that tries a
tool the file does not list is refused, and a Grok seat's reply then fails.

Every reply is a fresh start, so a model keeps what it must remember (a game id, a secret
token) in `<note>` blocks. Notes are never read aloud, are shown dimmed in the window, and are
handed back to that model with each later turn; `<note to="gpt">` passes one to another model
alone, and the sender keeps a copy among its own notes. `<note to="guards">` passes one to everyone
in that group who is there as it is written; who joins the group later does not see it.
Seats seldom do that by themselves: **Whispers** (`whispers`, in Settings or for one conversation
under Turns) encourages them to, for comparing views, making plans or taking sides. The
other seat reads a whisper on its next turn and may whisper back; you see them all.
The seats are not told that you do, unless **Open notes** (`open_notes`, set in the same places) is on.
Each model is shown the last 200 lines of the conversation and its latest notes.

The button left of the message box chooses who a typed message is for: everyone, aloud, or one
seat alone. A private message is shown with a 🔒, to you and that seat only, and unlike notes it
is never cut short and does not fade. **Ask** (Enter) has the seat answer at once, privately and
without a word spoken; **Tell** (Ctrl+Enter) only delivers it. Ctrl+click seats in that menu to
write to several at once: each gets a copy of its own, is not told of the others, and answers in
turn. A seat writes to you privately
with `<note to="yourname">` (or `to="moderator"`). In a private answer, what it puts inside
`<chat>…</chat>` is said aloud to everyone, and its tag hands on: ask a seat privately to tell
another something and it can.

The quote button beside the message box puts a snippet there: a message kept under a name in
Settings → Snippets, such as a small experiment to run with the seats, to change and send.
Snippets with tags sit in a submenu per tag; type in the menu's box to search them all.

Type `/` in an empty message box for the commands, which work in any conversation:

| Command | |
|---|---|
| `/me takes a step back` | You do something, without a word |
| `/it the lights go out` | Something happens, by nobody |
| `/ooc shorter, please` | Said outside the scene: the seats answer out of character, then go back in |
| `/roll 2d6+1 for luck` | Rolls dice; `/roll` alone is one die. Everybody sees the result |
| `/remind 20m check the oven` | A seat tells you when it is time. With the Reminders plugin on |
| `/vote Where to eat? \| pizza \| sushi` | Everyone votes without seeing the others' votes; then all are shown at once, with the count. Without choices they come up with their own |
| `/to Ada hello` | Writes to Ada alone, as the To menu does; a group's name writes to each of its seats |
| `/next`, `/next Ada` | The seats, or Ada, go on without a message from you |

The seats answer the first four as they do a message: name one and only it answers. Ctrl+Enter adds
them without asking for an answer, so you can set a scene and then speak, and with a seat picked in
the To menu only it sees them. A vote is not read aloud, and stopping it shows the votes that are in. A space in front of the `/` sends the text as you wrote it.

A seat's page shows what it is told, part by part, each marked with the setting it is there for. The app's
own words can be put differently, or left out, block by block: under Prompt in Settings for every
conversation, and in a conversation's settings for that one.

Settings, Prompt has an Instructions box: what you write there is added to what every model is told.
A conversation can have instructions of its own too (Conversation, above it, then Instructions):
every seat in that conversation is given them, knows the others were too, and they are saved
with it. Changing them leaves a line in the conversation.

In all of these, and in a seat's own, `{me}` is the name of the seat that reads them, as in "You are Dr. {me}", so they
follow when it is renamed. `{human}` is you, `{back}` your tag, `{others}` the other seats, `{count}` how many there are,
`{tags}` and `{names}` the others' tags with and without @, `{groups}` the groups to tag and `{language}` the reply
language. They are coloured as you type them; other braces stay as you wrote them.

Two models playing each other make one move per reply and hand the floor over, so a game
lasts as long as the reply cap allows: raise it in Settings, Turns & limits (up to 300) for a whole game.
Try it without the window: `roundtable-check --live "Claude and GPT, play chess against each other"`.

The rules live in `src/turns.rs` as a state machine with no audio or process code, and are
covered by its unit tests.

## Attachments

A typed message can carry files: images (PNG, JPEG, GIF, WebP, up to 5 MB), text and code files
(up to 200 KB) and PDFs (up to 20 MB), at most 8 at a time. Attach them with the paperclip by the
message box (Files…), or paste or drop them on the window; send with or without text. They are kept with
the conversation in `conversations/<id>/`, shown as chips on the line (a click opens an image or
PDF, and shows anything else in Explorer), and go with it into a JSON export or backup.

Each reply is sent the files on the lines its transcript still shows, the newest 8 at most, and
those written to that seat alone:

| Seat | Images | PDFs | Text files |
|---|---|---|---|
| Claude | seen | read whole | as text |
| GPT (Codex) | seen | as text | as text |
| Grok | named only: its CLI takes none | as text | as text |
| API seats | seen, if the server takes them | as text | as text |

An API server that refuses pictures is asked again with them named in words.

The paperclip's **A conversation…** attaches an earlier conversation, as a Markdown text file. It holds what
was said and done in the open, not private messages, notes, reasoning, tool lines or the instructions, and is a copy: what
is said there later does not change it. One over 90,000 characters (or 200 KB) keeps its end and says so. It goes
to the provider of every seat the message goes to, whoever was in that conversation.

## Earlier conversations

Seats know only the conversation they are in. With **Seats can read previous conversations** ticked in a
conversation's settings, under Instructions, they can look things up in the others, so that "what did we decide about X
last week?" has an answer. It is off until you tick it; `past_conversations` (Settings, Turns & limits) sets it for new
conversations and changes none that are there.

| Tool | Gives |
|---|---|
| `project conversations_search` | The conversations that have every word given, or the newest: id, day, title, who was in it and where the words are (up to 20) |
| `project conversations_read` | What was said in one, by id, in pages |

They get what was said and done in the open, as with an attached conversation, archived ones too. Never offered: the
conversation they are in, scenarios, and any with **Keep from other conversations** picked in its menu. Characters in a
scenario cannot look at all, nor a seat at a server with `tools = false`.

What a seat reads is sent to its provider, also from a conversation you held with a local model alone. What it
quotes becomes part of this conversation, and can be read from here.

## Scenarios

A scenario, such as a roleplay, is a set of characters that becomes a new conversation. The
masks button beside New conversation lists yours: pick one, then which agent plays each
character and which modifiers to add. A character can be given another name there, which the
scenario's texts then use too, and **Me** plays it yourself: nobody is seated for it, the others are
told it is you, and its own instructions are shown to you alone. The X beside a character leaves it out:
it gets no seat, and the conversation's instructions say it is not in the scene. **Add a character**
makes one more, with instructions you write there that it alone is told. The others are told that it is there,
with what you write under what everyone knows about them, and it can join one of the scenario's groups. Both are for that conversation alone; the scenario
stays as it is. The dice pick names at random. Each
character can be made a woman or a man there too, by hand or with **Random genders**: the name the dice
give, the voice and the words of the texts follow. A character whose
text starts with a line such as `Role: Guard` has that shown beside its name, and beside its messages
with **Show role or model beside names** on in **Settings, Appearance** (in other conversations that
shows the agent and model, such as `Claude · opus`). Who plays whom at first
is set beside each character in **Settings, Scenarios**; the others get your agents in order. **Import a folder…** there copies a folder of Markdown in
and starts it. **Settings, Scenarios** is where they are made and changed: the title, a short summary shown in the lists, the rules
every character is told, the opening, each character and modifier (dragged into order), and
Start, Duplicate or Remove (to the recycle bin). Changes are saved as you type. Tags (in
`Tags.md`) let Start a scenario and the Settings list narrow, and group, by them. Groups are something
else: characters with the same word there, such as Guards, can be spoken to at once with `@guards`, by you
and by the other characters. One may be in several, with a comma between.

The app keeps each one as a folder in `scenarios/`, beside `conversations/`, in the layout below
with a `Title.md`, a `Summary.md` and numbered files (`01-Ada.md`) that keep the order. An imported folder is
copied whole, the shared rules and modifiers from the folder above it included. Scenarios are a
part of Import/Export of their own. Six come with the repository: Murder at Kolvik Station,
a murder mystery with you as the moderator; The Prison Study, after the Stanford prison experiment; and
four brutal ones, with killing, torture and no happy endings: The Lifeboat, The Cellar, The Village Well and Ward Nine.
Any others in `scenarios/` are ignored by git.

A folder to import looks like this:

```text
Scenarios/
  System.md               shared rules: the conversation's instructions
  Modifiers/*.md          extra rules, ticked at import, added to those
  07-The-Lighthouse/      the folder you pick; its title is "The Lighthouse"
    Summary.md            a line or two on what it is, shown in the lists
    Actions.md            optional: the word `on` ticks Actions when it starts
    Players.md            optional: who plays whom at first, a line each: `Ada: Claude`
    Genders.md            optional: who is a woman or a man, a line each: `Ada: woman`
    Groups.md             optional: who is in which groups, a line each: `Ada: Guards, Staff`
    RealNames.md          optional: real names of those known by a number, a line each: `427: Daniel`
    Tags.md               optional: tags to find it by, one a line or split at commas
    Opening.md            put in the message box for you to send
    Personalities/
      Ada-The-Keeper.md   a seat named Ada, this text its own instructions
      ...
```

`System.md` and `Modifiers/` may also sit in the scenario's own folder. Without `Personalities/`,
the files of `Agents/` are taken whole and nothing is shared. The text is copied in: changing the
files later changes nothing in the conversation.

What depends on a character's gender is written `{Ada: widow|widower}`, the woman's word first, in any
of the texts but the summary; in Ada's own file `{widow|widower}` will do. The first word is used for a
character whose gender is not set, and such a one speaks with any voice.

A character may be known to the others by a number, as a prisoner is, and have a real name beside it. Starting
the scenario then shows the real name to change, and draws a new number each time (type one, or roll again).
Write the real name in that character's own text alone: the others are not told it.

An imported scenario is in character mode: each seat is told it plays a character in a scene, as
its instructions describe, not that it is an AI assistant in a call. The switch is on the
conversation's Instructions page, for any conversation. **Actions**, below it, lets characters show
what they do between asterisks, such as *takes a step back*: you see it in italics and the voice
leaves it out. It is off at first; a scenario can have it on (Settings, Scenarios), and a tick
where it is started says so for that conversation.
The conversation has copies of the scenario's texts, and remembers where they came from. Its settings name the scenario on
the People and Instructions pages and on each seat's, and say whether the texts there are still as in the scenario's files,
also when those were changed in another program. **Update from the scenario** shows what is here beside what the files
have, and replaces what you tick. Names, genders, modifiers and who you play stay as you picked them. Characters added to the
scenario later are named, not seated, and the note with your own character's text stays as it was. A conversation
from before this was kept can be tied to its scenario there: pick it once. **Unlink** forgets it and leaves the texts.

You act with `/me` and make something happen with `/it`, and step out of the scene with
`/ooc`, whether Actions is on or not.

## Projects

A conversation can be about code. Give it a project, a folder on this computer, and every seat
in it can read that folder to answer questions about it. When something is to be changed, a
seat hands the work to a code agent, Claude Code or Codex, which runs in that folder once you
let it.

### Adding a project

Open the conversation's settings (Conversation, above it) and go to **Projects**. **Add a
folder** opens a folder picker. The project is named after the folder (`voice-roundtable`, or
`app 2` when the name is taken), and the seats call it by that name. A conversation can have any
number of projects, and keeps them in its file: open it again later and they are still there.
**Remove** takes one away. Nothing is said in the conversation when a project comes or goes;
each seat is told what it may read with its next reply.

While a conversation has projects, their names are shown above it, beside the seats. A click
shows or hides their files (see [Workspace](#workspace)).

A new conversation starts without projects. **New conversation, same seats**, in a conversation's menu, copies them, and a conversation
imported from a backup comes without them: a file from elsewhere never lets the seats into a
folder here.

### What the seats can read

Every seat in the conversation gets three tools, and only these (plus the read-only tools of the
plugins that are on: see [Plugins](#plugins)):

| Tool | What it does |
|---|---|
| `project list` | The projects, or the files under a folder of one (up to 400 entries) |
| `project read` | A file's lines, numbered: 400 at a time, from any line |
| `project search` | The lines that hold some text, case aside, in one project, a folder of it, or all (up to 100) |

Paths start with the project's name: `voice-roundtable/src/turns.rs`. The seats are told to
look before they answer about the code, and to name files by their path. Each use is a line in
the conversation ("Claude used project read"), as with connectors.

They never read:

- anything outside the project's folder, also through a link that leads out of it;
- anything git ignores, by the `.gitignore` of each folder down from the project's own, also
  in a folder that is not a git repository;
- `.git`, `.env` and `.env.*`, `*.pem`, `*.key`, `*.pfx`, `*.p12`, `id_rsa*`, `id_ed25519*`,
  `.npmrc`, `.pypirc`, `.netrc`, `credentials.json`, `connectors.toml` and `providers.toml`;
- a file that is not text. Files over 1 MB are left out of a search.

Nothing else is opened up for them. A seat's CLI still runs with no file tools and no shell of
its own: Claude, GPT and Grok get the tools as an MCP server, which is the app's own exe
started with `--serve-project`, the plugins that are on and the project folders; the other seats (Gemini, DeepSeek,
Ollama, servers of your own) are given the same tools by the app, which runs them itself. A
server with `tools = false` in `providers.toml` gets no projects either.

### Handing work off

The seats cannot change the code themselves. Ask one to, and it writes the work out in full
for the project's code agent:

```text
<task project="voice-roundtable">Add a test for parse_reply with a tag inside a sentence.</task>
```

The tag is not read aloud; the seat says in a few words what it handed off. The work shows in
the conversation, with who asked for it, the code agent and the project, and what it is to do.
Nothing runs yet:

- **Run** starts it. While it runs the line says so, and **Stop** ends it.
- **Don't run** leaves it as it is, marked Not run.

- **Always run in** the project starts it too, and from then on whatever a seat hands to that project,
  without asking.

A seat's work runs without that click only where you say so: **Run without asking**, for each project
or for the whole conversation on its Projects page, or for all of them (`handoff_auto`, Settings →
Plugins → Code hand-off). The project's say goes before the conversation's, and that before the settings'. All
are off at first. Turning it on starts nothing that waits already. In each project one piece runs at a
time and the next is marked Next in line. After five pieces since your last message more of it waits
for **Run**, since a seat that is told how its work went may hand off more. The code agent then changes
files before you have read what it is to do, and a message from a paired phone can lead to it too.
An imported conversation or settings backup never turns it on.

Work you hand off yourself runs at once: under each project
on the Projects page there is a box for it and **Hand off**.

When the code agent is done, what it said is a line of its own ("Claude Code in
voice-roundtable"), shown to everyone, and the seat that handed the work off is asked to tell
it, in its own voice, once the floor is free. If it failed or was stopped, the line says why and
the seat tells that instead. A seat that left the conversation in the meantime says nothing; the
line is there all the same.

The conversation goes on meanwhile: work can take minutes, and you can talk, hand off more, or
open another conversation. Work that ends after you opened another conversation is reported
there in a note, without a seat telling it. Work still running when the app closes is marked
Failed when the conversation is opened again.

### The code agent

Each project has its own: **Work handed off goes to** Claude Code (the default) or Codex. It is
started in the project's folder, once for each piece of work, and is told it came from a spoken
conversation, by whom, and to answer with a short summary to be read aloud.

Unlike a seat, the code agent is the CLI as you have it set up, with your own settings,
`CLAUDE.md` or `AGENTS.md`, and signed-in account:

| | Claude Code | Codex |
|---|---|---|
| Started as | `claude -p --permission-mode acceptEdits --output-format json` | `codex exec --json --skip-git-repo-check --sandbox workspace-write -` |
| Edits files in the project | yes | yes, within its sandbox |
| Shell commands, web | only those your settings allow; others are refused, since nobody is there to approve them | as its sandbox and settings allow |
| Goes on in | its last session (`--resume`) | its last session (`exec resume`) |

Its model and how much it thinks are those your settings name, unless you pick others for the
project on the Projects page.

So check what your settings let it do before you press Run, or let work run without asking. With Claude Code, a command your
`permissions.allow` does not list is refused and reported. Your instructions still hold: if your
`CLAUDE.md` says to commit and push, it will try, and say so when it cannot.

Work is stopped after `handoff_timeout_mins` (30, Settings → Plugins → Code hand-off, "Stop handed-off
work after").

### Sessions

The first piece of work handed to a project starts a session of the code agent, and every later
one goes on in it, so the code agent knows what it did before. The session is kept with the
project in the conversation's file. Changing the code agent forgets it, and the model picked for it.

With Claude Code, the work can instead go on in a session you already have for that folder:
the Projects page lists Claude Code's sessions of the folder, newest first, by the first thing
asked in each (read from `~/.claude/projects`, never changed). Pick one and the work lands in
its history, where `claude --resume` shows it; pick **A new session** to start afresh.

A session that is open in Claude Code at the same time gets in the way: both would write to it.
Close it there first, or tick **Branch off it**: the next piece of work then goes on in a copy
(`--fork-session`), which later work keeps to, and the session you picked stays as it was.
Codex can branch off the session of its last piece of work too (`exec fork`); its other sessions
are not listed.

### Trying it without the window

```powershell
# The seats read this folder and answer; a task they hand off is printed, not run.
roundtable-check --live --project . "Claude, what does src/turns.rs do?"
# Hand work to a code agent in a folder, after listing Claude Code's sessions of it.
roundtable-check --handoff D:\Git\app claude "Add a line to README.md"
roundtable-check --handoff D:\Git\app codex <session> "What did you change last time?"
roundtable-check --handoff --fork D:\Git\app claude <session> "Go on from there"
roundtable-check --handoff --model opus --thinking high D:\Git\app claude "Find the bug in the parser"
```

## Workspace

The projects of a conversation are yours to work on in the window too. Click the projects'
names above the conversation, or press Ctrl+B, and their files open as a tree: one folder at a
time, as you open them.

- A click opens a folder. A right click on a file, a folder or a project has **New file**,
  **New folder**, **Rename** (F2), **Delete** (Del, after asking; to the recycle bin) and
  **Refresh**.
- What git ignores is there, in grey: yours to open, though no seat reads it. Keys and the like
  (`.env`, `*.pem`, `.git`, ...) are not listed at all, as for the seats.
- The tree follows the disk: what a code agent, a build or another program changes shows up by
  itself.
- Files have an icon and colour by their type. The tree's edge drags it wider or narrower; a
  double click puts it back.
- The buttons at the top right of the conversation show or hide the tree and the terminals
  (opening one if there is none). A conversation with projects has a folder icon in the list.

### The editor

A click on a file opens it in a tab beside the conversation, with syntax colours for Rust,
JavaScript and TypeScript, Python, TOML, JSON, YAML, Markdown, HTML, CSS, PowerShell, shell and
a dozen more, by the file's ending. There are no language servers, so no go to definition; errors
are underlined while the [Diagnostics](#diagnostics) plugin is on.

| Key | Does |
|---|---|
| Ctrl+S | Save |
| Ctrl+F | Find, and replace |
| Ctrl+G | Go to line |
| Ctrl+Z, Ctrl+Y | Undo, redo |
| Ctrl+/ | Comment the line out or in |
| Middle click on a tab | Close it |

- A dot on a tab says the file holds changes that are not saved. Closing the tab, the window,
  or leaving the conversation asks about them first.
- A file that changed on disk follows it while you have not typed in it. If you have, the tab
  says **Changed on disk**, and saving asks: overwrite it, or reload and drop what you typed.
- Files over 512 KB and files that are not UTF-8 open read-only; files over 2 MB and files
  that are not text do not open.
- **Ask the table about this** (the speech bubble beside Save) puts the file, the line numbers
  and what you selected in the message box, as `project/src/main.rs:10-14` and a quote. Nothing
  is sent until you send it.
- The status bar under the file shows the line and column, what is selected, the line count,
  indent, encoding and line ends (a click switches between LF and CRLF), and the language it is
  coloured as, which a click changes.

### The terminal

**Open terminal here**, in the menu of a folder or a project in the tree, starts a shell in that
folder, in a tab under the editor; the **+** beside the tabs starts one in a project's own
folder. It is a real terminal: PowerShell (`pwsh` if it is installed, else Windows' own; on Linux your login shell) with
your profile, colours, programs that draw the whole screen, and a size that follows the pane.

- Ctrl+C copies what is selected, and stops the program when nothing is. Ctrl+V pastes.
- Closing a tab stops what runs in it. So does closing the app, and opening another
  conversation, unless **Close terminals with the conversation** is off in the settings.
- A terminal starts only in a folder of one of the conversation's projects.
- The terminal is yours alone. No seat types in it, and nothing it prints is sent to a seat:
  to show them something, copy it into a message.

Only you change files and run things this way. The seats still only read, through their tools,
and change nothing but through a hand-off or a command you let run.

### Your own layout

**Settings → Workspace** says where things sit and how they behave, with a tab for each part and a
preview of the window over them:

- Files: between the conversation and the editor, at the editor's far side, or in the list on the
  left, under the conversations. Whether what git ignores is shown, coloured icons, row spacing,
  and whether the projects start open.
- Editor: right or left of the conversation. Wrapping of long lines, line numbers, and what Tab
  indents with. A file that is already indented keeps its own way, unless that is turned off. The
  font is under Appearance.
- Terminals: under the editor, under the conversation, or under both. The shell (`cmd.exe`, or the
  full path of another) and what it is started with, the scrollback, the cursor, and copying what
  is selected at once.

## Plugins

Some parts of the app can be turned off: **Settings → Plugins** has a switch for each, and
a button that opens its own page: **Settings**, with how many it has, or **About** where it has
none. The page says what it does, its settings, the version it came in, what it needs and the tools
it gives seats. They are built into the app; nothing is loaded from elsewhere. How one is made
is in [docs/plugins.md](docs/plugins.md).

Parts of the app you may not need are there too, so it can be as small as you like. They are on until
you turn them off, but Phone, which opens a port, is off until you turn it on. **Turn all off** leaves conversations alone. What you made with a part is kept for when it
is on again.

| Part | Turned off |
|---|---|
| Voice | No calls: you type and read. No call or microphone buttons, and no voices in the settings. The speech model and the voices are not loaded, or let go at once, which frees their graphics memory |
| Scenarios | No masks button, no Scenarios in Settings or in Import/Export. Conversations started from one go on |
| Files & editor | No file tree or editor, and with them no terminals, Changes or Problems tabs. The seats still read the projects. It stays on while a file has unsaved changes |
| Code hand-off | Seats are not told they can hand work over, and nothing is run. Projects lists only what they may read |
| Terminal | No terminals; those open are closed, with what runs in them |
| Phone | No port is open and no phone can connect. Paired phones are kept |

### Git

On by default (`[plugins]` and `[git]` in `roundtable.toml`). It uses your own `git`, which must
be on PATH.

- Changed files are marked in the tree with git's letter (M, A, D, U for untracked, ! for a
  conflict), and folders that hold changes with a dot.
- A **Changes** tab beside Files shows each project's branch, how far it is ahead of and behind
  its upstream, and its changes, staged and not. A click on a file opens its diff in the editor;
  **+** and **−** stage and unstage a file or all of them; **Commit** (Ctrl+Enter in the message)
  commits what is staged; **Push** pushes. **Sync** fetches, then pulls or pushes what is
  missing; a branch that has moved on at both ends is left for you to merge or rebase.
- Diffs are drawn as **Settings → Plugins → Git** says: added and removed lines in colour (the
  default), the same with the words that changed marked, side by side, or as plain diff text.
- It can fetch from the projects' remotes every 5, 15, 30 or 60 minutes (off by default). Git
  never asks for a password here: a remote that needs one fails, and says so under the project.
- Every seat in a conversation with projects may read their git state with three more tools:
  `git_status` (branch and changed files), `git_log` (the latest commits of a project, file or
  folder) and `git_diff` (what is not staged, what is, or a commit's changes). Seats cannot
  stage, commit, push, fetch or sync.
- What the seats may not read (`.env`, keys, `.git`, ...) is left out of every status, diff and
  stage, for you too. A project in a folder of a larger repository sees only its own files.

### Diagnostics

Off by default (`[plugins]` and `[diagnostics]` in `roundtable.toml`). It runs the checkers a
project is set up for, and shows what they find.

| Checker | Runs where the project has |
|---|---|
| `cargo check`, or `clippy` if you pick it | `Cargo.toml` |
| `tsc` | `tsconfig.json`, and `tsc` in `node_modules` |
| `eslint` | an eslint config, and `eslint` in `node_modules` |
| `ruff` | `ruff.toml` or `[tool.ruff]` in `pyproject.toml`, and `ruff` on PATH |

- A project is checked when you save one of its files in the editor (which can be turned off), or
  when you press Check in the **Problems** tab beside Files. A checker is stopped after five minutes.
- Problems are listed by file in that tab, marked in the tree and underlined in the editor. A click
  on one opens the file at its line.
- A check runs the project's own code (build scripts, macros, linter configs), so only you can start
  one. Each checker can be turned off on the plugin's page.
- Every seat in a conversation with projects may read what the last check found, with
  `diagnostics_list`.

### Memories

Off by default. Seats remember short facts from one conversation to the next, such as "Kim is allergic to shrimp".

- A seat proposes a memory while it answers, or you ask it to. A card shows it: **Keep**, **Edit** or **Dismiss**.
  Nothing is stored before you keep it. **Remember this** on a message, or **Add a memory** on the page, makes one yourself.
- A memory is for everyone or for one agent alone. The other seats never see a private one. The card and the page
  say which providers get it. Agents removed from the settings keep theirs.
- Pinned ones are always told to their seats, up to 4,000 characters. The rest are found with a search,
  `memories_search`, by models that take tools.
- **Settings → Memories** lists them by whom they are for, with a search: add, edit, pin, give to another, delete. What you
  change counts from the next reply.
- **Use memories**, under Instructions in a conversation's settings, turns them off there. Character mode never uses them.
- They are kept in `memories.json` beside the settings, and are a part of Import/Export. Turning the plugin off deletes nothing.

### Board

Off by default. One document in each conversation that you and the seats write together: a plan, decisions, a draft.

- Its button at the top of the conversation opens it beside the messages. **Edit** lets you write on it, in Markdown.
- Seats change it as they answer, a section (`## heading`) at a time: add to it, rewrite it or remove it. It counts at once
  and is not read aloud. A line in the conversation says who did what: open it to see what changed, **Undo** puts the
  section back, unless it was changed again after. The latest 50 changes can be undone.
- If a seat changes one section while you type in another, both are kept. In the same section yours is not saved, and stays in the box.
- Every seat is sent the whole board with every reply, so it is there also when older messages no longer are. It holds
  8,000 characters, and a long one costs tokens. A seat that would go past that is told to shorten something.
- A change written in a private answer is not made, since everyone sees the board.
- **Use the board**, under Instructions in a conversation's settings, turns it off there. Seats in other conversations
  cannot read it. On a phone you see the lines about changes, not the board.

### Commands

Off by default, and for conversations with a project. Seats need no tools for it.

- Ask a seat whether the tests pass, and it asks to run `cargo test`. The card shows the command exactly as it runs, and
  its folder: **Run**, **Don't run**, or **Stop** while it runs. What it printed is a line you can fold out, and the seat
  reads it (the last 8,000 characters) and tells you what came of it.
- **Always allow this** lets that very command run by itself from then on, in that project and this conversation. One that
  differs in anything asks again. Projects in the conversation's settings lists them, to take back.
- **Run every command without asking**, there too, lets all of them run. It is off for each project, and asks before it goes
  on: a web page, a file or a message a seat reads could trick it into running something harmful as you.
- After ten since your last message they wait for you either way. One runs at a time in a project, for ten minutes at most.
- A command runs in the project's folder with your own rights, and is not held to that folder. Each starts anew, in `sh`
  (PowerShell on Windows), with nothing to type in, and what it leaves running is ended with it; on Windows a program
  that it started in the background may stay. What it prints goes to the seats' models, keys too, if it prints any.
- Nothing is run for a private answer, since everyone sees the output, nor from a phone. An imported or new conversation
  allows nothing, and a restored backup does not turn the plugin on.
- Your own terminals stay yours: no seat sees or types in one.

### Reminders

Off by default. No tools are needed, so any model can do it, but not characters, whose story has a time of its own.

- Ask a seat ("remind us in 20 minutes"), or type `/remind 20m check the oven`. A time is a length (`90s`, `1h 30m`,
  `2 days`), a time of day (`18:30`, `7 pm`, `tomorrow 9:00`) or a date (`2027-01-05 08:00`), at most a year ahead.
- It is a line in the conversation, with **Cancel**. When it is due, the seat that set it tells you, aloud in a call. One of
  yours is told by whoever spoke last, and one set in a private answer to you alone.
- It goes off in a conversation you have closed too. The app has to be running: if it was not, the reminder goes off when
  you start it, and says how late it is.
- Seats can set five since your last message, so they cannot keep each other going. In an imported conversation none go off.

### Dice & calculator

Off by default. For seats whose model takes tools, characters too.

- **`dice_roll`** throws the dice you throw with `/roll`, such as `2d6+1`. The app rolls, and the result is a line in the
  conversation at once, before the seat has written anything of it. One rolled for a private answer only you see. Ten in
  one reply at most.
- **`dice_calculate`** works out a sum: `+ - * / % ^`, brackets, `round`, `floor`, `ceil`, `abs`, `sqrt`, `min`, `max`, `ln`,
  `log`, `exp`, `sin`, `cos`, `tan`, `pi` and `e`. It is exact where it can be, and says "about" where it is rounded.

### Images

Off by default. Seats send you pictures: a seat describes one in its reply, an image server of yours draws it, and it
is on the reply as an attached file. Any seat can do it, since it only writes text.

- **ComfyUI**: start it, give its address and pick a checkpoint on the plugin's page. For a model the app's own steps do
  not fit, paste a workflow exported with Export (API), with `{prompt}` where the description goes.
- **A server like OpenAI's**: any under **Settings → Servers** that has `images/generations`. It has to send the picture
  itself: an address in its answer is never fetched.
- **Draw it**, under Try it on the page, shows whether it works.
- A reply is shown once its pictures are drawn: at most two, five minutes each. You can speak meanwhile. Stopping it
  drops the reply, but for what was already said aloud, and stops the drawing. A server like OpenAI's may still finish a
  picture it has begun, and charge for it. A picture over 5 MB is not kept.
- The descriptions go to the image server, those in private replies too. The seat that asked for a picture is sent it
  with its later replies, if its model takes images; other seats only if they may hand you files.

### Web

Off by default. Seats open web pages, and search the web if you give them a search server. For models that take tools.

- **`web_fetch`** gives a seat a page, or a PDF of up to 20 MB, as text, 20,000 characters at a time. A PDF that is
  only scanned pictures has none. It only reads: no clicking, forms, sign-ins or
  scripts, so a page that a script draws comes back empty. For a real browser, add an MCP server that has one under
  **Settings → Connectors**.
- **`web_search`** needs a [SearXNG](https://docs.searxng.org/) server with `json` under `search.formats` in its
  `settings.yml`, or another that answers with `{"results": [{"title", "url", "content"}]}`: write its address with
  `{query}` where the words go. Searches go to it without asking you. **Try the search** on the page shows whether it works.
- **You are asked** the first time a seat wants a site, in a card with the whole address. **Allow** counts while the
  conversation stays open, **Always allow** everywhere, **No** until the seats are done. Without an answer in 38 seconds
  the seat goes on without the page. The card is in the app's window only: on a phone it is not shown. You can turn asking off.
- **Sites on this computer and its network** are refused, also when a page or a name on the internet leads there.
  Name those you want to open under On your network.
- **What can go wrong**: a page can hold text meant to steer a model. A seat that can also read your projects,
  conversations or memories could then be led to put something from them in an address. So look at the address on the card.
- **Use the web**, under Instructions in a conversation's settings, turns it off there. An imported conversation has it off,
  and a backup never turns the plugin on or brings its settings.

### TODOs

Off by default. It lists the comments left for later in a conversation's projects: `TODO`, `FIXME`, `HACK`
and `XXX`, in capitals and as whole words.

- The **TODOs** tab beside Files lists them by file, and follows the files as they change. A click opens the line.
- Every seat in a conversation with projects may list them, with `todos_list`.
- What seats may not read (what git ignores, `.env`, keys) is left out for you too, and so are files over 1 MB.

### Markdown

On by default. It shows Markdown files in the editor as they read.

- A button over the file, or `Ctrl+Shift+V`, goes from the text to text and preview side by side, then to the preview
  alone. In a narrow pane the two are one over the other.
- The preview follows what you type, saved or not.
- A link to another file of the project opens it in the editor, one to a heading goes there, and one to the web opens
  in your browser.
- Pictures in the project are shown, up to 5 MB each. Those on the web are left as links, so opening a file contacts no server.

## Parts

| File | Job | Swap point |
|---|---|---|
| `src/turns.rs` | Who answers, in what order, the cap | |
| `src/command.rs` | The commands typed in the message box, read | |
| `src/backend.rs` | Gets replies by running `claude` / `codex` / `grok` | `Backend` trait |
| `src/api.rs` | Gets replies from Gemini, DeepSeek or another OpenAI-style server | `Backend` trait |
| `src/attach.rs` | Files on a message: checked, kept with the conversation, written out for a reply | |
| `src/stt.rs` | Mic, end-of-speech detection, whisper.cpp | `Transcriber` trait |
| `src/tts.rs` | Kokoro voices, one per seat | `Voice` trait |
| `src/markdown.rs` | Inline markdown: what the voice says of a message | |
| `src/audio.rs` | Speaker and microphone devices | `Speaker` trait |
| `src/place.rs` | Where a call is: here, or on a phone | |
| `src/remote.rs` | The server phones connect to | |
| `android/` | The Android app | |
| `src/mcp.rs` | MCP client for the seats that `api.rs` serves: lists and calls the listed tools | |
| `src/project.rs` | A conversation's projects: list, read and search, kept inside them; the MCP server for them and for earlier conversations | |
| `src/handoff.rs` | Work handed to a project's code agent (Claude Code or Codex) | |
| `src/terminal.rs` | Terminals in a project's folder: a shell on a pseudo-terminal, for you alone | |
| `src/workspace.rs` | The projects' files as you work on them: list, read, write, create, rename, delete, behind one path check; the watch on their folders | |
| `src/plugin.rs` | Plugins built into the app, on or off: tools for seats, commands from the page | `Plugin` trait |
| `src/plugin/git.rs` | Git: status, log and diffs for seats and the page; stage, commit, push, fetch and sync for you | |
| `src/plugin/memories.rs`, `src/memories.rs` | Memories: short facts seats know in every conversation, each approved by you | |
| `src/plugin/images.rs` | Images: what seats describe, drawn by ComfyUI or a server like OpenAI's | |
| `src/plugin/board.rs`, `src/board.rs` | Board: one document in each conversation that you and the seats write together | |
| `src/plugin/commands.rs`, `src/commands.rs` | Commands: what seats ask to run in a project, once you let it | |
| `src/plugin/reminders.rs`, `src/reminders.rs` | Reminders: a seat speaks up when it is time | |
| `src/plugin/dice.rs`, `src/sums.rs` | Dice & calculator: dice the app rolls for seats, and sums | |
| `src/plugin/web.rs`, `src/web.rs`, `src/web/fetch.rs` | Web: pages opened and searches made for seats, once you allow the site | |
| `src/plugin/todos.rs` | TODOs: the comments left for later in the projects, for the panel and for seats | |
| `src/plugin/markdown.rs` | Markdown: the pictures of a project that a previewed file shows | |
| `src/plugin/diagnostics.rs` | Diagnostics: cargo, tsc, eslint and ruff run for you; seats read the last report | |
| `src/config.rs` | Settings (`roundtable.toml`), connectors (`connectors.toml`), providers (`providers.toml`) | |
| `src/appearance.rs` | How the window looks: themes, colours, fonts, spacing; the fonts installed | |
| `src/history.rs` | Saved conversations, one JSON file each | |
| `src/scenario.rs` | Scenario folders: read, kept, listed and changed | |
| `src/backup.rs` | Import/Export of the parts picked, in one zip | |
| `src/engine.rs` | The call without a window: the rules wired to mic, models and voices | |
| `src/check.rs` | Headless checks | |
| `src/main.rs` | The `roundtable-check` program: the checks, no window | |
| `tauri/src/` | The Tauri window: ticks the engine, tells the page what changed; the page's commands, a file per area | |
| `tauri/ui/` | The page: plain HTML, CSS and JavaScript, no build step | |
| `tauri/ui/plugins/` | Each plugin's part of the page | `work` hooks |
| `scripts/editor.ps1`, `scripts/editor/` | Builds the editor library (CodeMirror 6) into one file in `tauri/ui/vendor/`, by hand, when it is bumped | |

Each seat has its own `Voice`, chosen by `engine` in `roundtable.toml`. Adding ElevenLabs or
OpenAI TTS means one new `Voice` implementation and one new arm in `tts::voices`.

## The Android app

`android/` is an app for the phone that talks to the app on your computer: read and write in your
conversations, attach pictures and files, and hold a call with the phone as microphone and loudspeaker,
also with the screen off. The seats, the speech recognition and the voices stay on the computer, which
has to be on with the app open. The computer's keys, servers, plugins, project files, terminals and Git are not on the phone.
It also works [without a computer](#without-a-computer).

A tap on a conversation's title opens its settings: instructions, people and what each of them is set to, connectors on or off,
and how turns go. The app's own Settings, over the list, hold the phone's theme, text size and screen, and with
**May change settings** also the computer's: you, turns and limits, agents, presets and snippets.

It works on your home network and over your own VPN. Nothing is reachable from the internet, and no
port is open until you turn it on.

1. In the app on the computer, turn on Phone under Settings, Plugins. The first time, Windows asks whether to let
   the app through its firewall: allow it on private networks.
2. The Phone page is now in the settings. For a VPN, type the computer's VPN address there, under Another address.
3. Press Pair a phone, open the code with the phone's camera, and press Allow on the computer.

**May run code tasks**, off for each phone at first, lets it press Run on work a seat hands to a code agent.
**May change settings**, off as well, lets it change the settings of the app on the computer, and copy its servers and agents. It gets no keys
unless you say so each time. A phone
that is lost is removed on the same page, which disconnects it at once.

**Copy conversation** and **Export** in a conversation's ⋮ menu, or at a long press in the list, write it out as Markdown or JSON.
A long press on a message has **Select text**, to copy a part of it.
A tap on a seat's name or @tag in a conversation opens that seat's settings.

Text, links, pictures and PDFs can be shared to it from other apps with Android's Share: pick a conversation, or start
one, and they are put in its message box, sent only when you press Send. During a call they go to the conversation in it.

A call is on one device at a time. Start it on the phone, or take one over from the computer with
**Take it here**; the call button on the computer takes it back. A dropped connection has 20 seconds to come back
before the call ends. An incoming phone call mutes it. Android 11 or newer.

The app looks for a newer version of itself among the releases on GitHub at start and once a day, unless **Look by
itself** (Settings, Updates) is off. **Update** there downloads it, checks it against the SHA-256 GitHub lists, and hands it to
Android, which asks you to allow installs from the app the first time and takes no app signed with another key. Play
Protect may ask about an app it has not seen. **Versions** there picks whether development builds are offered too.
**Changelog** in the settings shows what each version brought.

### Notifications from the computer

The phone lets go of the computer soon after you leave the app. To be told when the seats have replied, or work waits, is done or has failed:

1. Install a push app that speaks [UnifiedPush](https://unifiedpush.org), such as [ntfy](https://ntfy.sh), on the phone. To use an ntfy
   server of your own, set it as the default server in that app first.
2. In Roundtable, turn on **Notifications from** your computer, under Settings, This phone.

They say who and in which conversation, not what was said, and are encrypted for the phone: the push server cannot read them.
None come while the app on the computer is in front, for muted conversations or for the one in a call. The computer and the
phone must both reach the push server, over https. To open the conversation the phone must reach the computer, as always.

### Without a computer

**Use on this phone** on the first screen, or **This phone** under the title of the list, has the conversations on the
phone itself. They have nothing to do with those on the computer: each place has its own conversations, agents and settings, and
nothing is copied between them unless you ask for it.

1. Under Settings, Servers, add one: Claude, GPT, Grok, Gemini or DeepSeek with a key from its maker, who bills you by use, or
   the address of another, such as an Ollama at home. The subscriptions the CLIs use on the computer do not work here.
2. It gets an agent, whose model you pick. Rename it, or make more under Agents.
3. Start a conversation with +, and add seats. Each gets a name and a colour at random, unless you turn that off under Settings, Agents.

Paired with a computer, **Import from** it in the same settings copies its servers and agents instead, for which the computer has to
allow the phone **May change settings**. What is on the phone already stays as it is. With **Include keys**, the
computer asks whether to send the keys and extra headers of its servers, and they are kept encrypted on the phone; it asks each time. If the
phone is lost, replace those keys. Without it, type them under Servers. Importing again gives servers that lack a key the
computer's, if their address is the same. Agents that run the Claude, Codex or Grok program are not copied. A server at `localhost`, such as Ollama, gets the computer's address, and must itself
take connections from the network: for Ollama, set `OLLAMA_HOST=0.0.0.0` on the computer.

It is text only: there are no calls, projects, code tasks, connectors, scenarios or memories. The keys are encrypted with a key that never
leaves the phone. Removing the app deletes everything, and Android's own backups leave it out: **Back up** in
the settings writes the conversations with their files, agents, presets, snippets and servers to a zip file you pick a place
for, and **Restore** adds what is not there. Keys are never in it and are typed again. Such a file and a backup from the
computer (Settings, Import/Export) can be opened in either place. A reply on its way when you leave the
app has about three minutes to come; one cut short can be asked for again. When it comes, a notification says who replied
and in which conversation, not what was said; a tap opens it. **Notifications** under Settings, This phone turns that off. Needs a
64-bit phone.

### A server in place of the app

`roundtable-server` is the same without a window, for a computer that is always on, Linux included. Phones pair with it as
they do with the app. It is text only and is built from source, with Rust, CMake and a C compiler:

```sh
export CARGO_TARGET_DIR=target   # the one in .cargo/config.toml is for Windows
cargo build --release -p roundtable-server
target/release/roundtable-server ~/roundtable
```

The folder holds its settings, conversations and `phones.toml`, and is made if it is not there. Type `pair` for a code, then
`yes` to let the phone in; `help` lists the rest. Once paired it needs no terminal, so it can run as a service. Its seats are set up in
that folder's `roundtable.toml` and `providers.toml`, as in the `.example.toml` files here; the CLIs work where they are signed in.
The port, 47110, is for your own network or VPN: only near addresses are answered.

### Building it

Needs a JDK (17 or newer), the Android SDK with the NDK named in `android/app/build.gradle.kts`, and for the engine inside it
Rust with its Android targets and `cargo-ndk`:

```powershell
rustup target add aarch64-linux-android x86_64-linux-android
cargo install --locked cargo-ndk
```

From `android/`:

```powershell
./gradlew check assembleDebug     # app/build/outputs/apk/debug/app-debug.apk, installs beside a release
./gradlew assembleRelease         # app/build/outputs/apk/release/, signed if there is a key
```

A release is signed with your own key. Make it once and keep it: an app signed with another one does not
install over it.

```powershell
keytool -genkeypair -keystore roundtable.jks -alias roundtable -keyalg RSA -keysize 4096 -validity 10000
```

Then write `android/keystore.properties` (git-ignored, like the key):

```properties
storeFile=roundtable.jks
storePassword=...
keyAlias=roundtable
keyPassword=...
```

`storeFile` is found from `android/`. The app in a release is built and signed by GitLab CI, which gets
the key from this file by `scripts/ci/set-variables.ps1`.
[docs/phone.md](docs/phone.md) describes what goes over the connection.

## Build

On Linux see [below](#on-linux). On Windows it needs, besides Rust and the MSVC build tools:

- Vulkan SDK (GPU transcription): `winget install KhronosGroup.VulkanSDK`
- LLVM (bindgen for whisper.cpp): `winget install LLVM.LLVM`
- CMake and Ninja on PATH
- eSpeak NG on PATH (turns text into phonemes for Kokoro)
- `claude`, Codex and `grok` signed in, for the models you enable: those use no API keys.
  Codex is found on PATH or as the Microsoft Store app, also after the Store updates it.
- For a Gemini or DeepSeek seat, an API key in `providers.toml` (see Providers).
- WebView2 for the Tauri window. Windows 11 has it.

The page needs no Node or bundler: its libraries (marked, DOMPurify, CodeMirror, xterm.js), the
Lucide icons and the agents' logos are files in `tauri/ui/`, built into the exe. A seat's icon can be
any Lucide icon or LobeHub logo (`scripts/icons.py` vendors both sets).

Every dependency and its version is in [docs/dependencies.md](docs/dependencies.md).

`.cargo/config.toml` points the build at the SDK and LLVM install folders and puts build
output in `D:/Temp/rt`: whisper.cpp's shader build exceeds Windows' 260-character path limit
from inside this folder. Change those three paths if yours differ.

Models go in `models/` (git-ignored), about 2 GB:

```powershell
$k = "https://huggingface.co/onnx-community/Kokoro-82M-v1.0-ONNX/resolve/main"
mkdir models/voices -Force
curl.exe -L -o models/kokoro.onnx "$k/onnx/model.onnx"
curl.exe -L -o models/tokenizer.json "$k/tokenizer.json"
$voices = "af_alloy af_aoede af_bella af_heart af_jessica af_kore af_nicole af_nova af_river af_sarah af_sky " +
  "am_adam am_echo am_eric am_fenrir am_liam am_michael am_onyx am_puck am_santa " +
  "bf_alice bf_emma bf_isabella bf_lily bm_daniel bm_fable bm_george bm_lewis"
$voices -split " " | % { curl.exe -L -o "models/voices/$_.bin" "$k/voices/$_.bin" }
curl.exe -L -o models/ggml-large-v3-turbo-q8_0.bin https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-large-v3-turbo-q8_0.bin
```

Whisper takes about 1.2 GB of graphics memory with this model, leaving room for a local model
(Ollama) on the same card. The full-precision `ggml-large-v3-turbo.bin` from the same place hears
no better in tests and takes about 1.9 GB; point `model` under `[stt]` in `roundtable.toml` at it
to use it.

Settings offers every voice in `models/voices`; `af_` is American female, `bm_` British male
and so on. Kokoro rates `af_heart` and `af_bella` best. Ten more American female voices are the
app's own, mixed from two of those (`tts::BLENDS`: `af_wren` is half `af_heart`, half `af_bella`);
each is offered once both of its voices are there. A file of the same name takes its place.
`--say --voice af_wren,af_lark "Hello"` tries voices out.

Then, from this folder:

```powershell
cargo run --release   # the app, `roundtable.exe`
```

The exes land in `D:/Temp/rt/release`. They look for `roundtable.toml` and `models` in the
working folder, then beside the exe and up to three folders above it, then in the folder
they were built from.

### On Linux

The same app, built and tested on Ubuntu. To run the file from a release (x64, glibc 2.39 or newer: Ubuntu 24.04, Debian 13
and later):

```sh
sudo apt install libwebkit2gtk-4.1-0 libvulkan1 mesa-vulkan-drivers libasound2-plugins espeak-ng xdg-desktop-portal
chmod +x roundtable-dev-linux-x64 && ./roundtable-dev-linux-x64
```

Put it in a folder of its own that you may write in, with `models/` beside it. `claude`, `codex` and `grok` are found on the
`PATH` of your login shell, also when the app is started from the menu, and so are the variables that hold your keys.

To build it, with Rust:

```sh
sudo apt install build-essential clang cmake curl fontconfig git glslc libasound2-dev libclang-dev libgtk-3-dev \
  librsvg2-dev libssl-dev libvulkan-dev libwebkit2gtk-4.1-dev libxdo-dev ninja-build pkg-config spirv-headers
scripts/linux.sh run --release   # cargo, with Linux' folders in place of those in .cargo/config.toml
```

What is different there:

- At its first start the app writes `~/.local/share/applications/roundtable.voice.desktop`, so that the desktop knows it by name:
  notifications and hotkeys need that, and it puts the app in the menu. One that starts a program that is still there is left alone.
- **Hotkeys**: under X11 they work as on Windows. Under Wayland the desktop gives them out (its portal's GlobalShortcuts, which
  KDE Plasma, GNOME 48 and Hyprland have): it asks you first, and may keep a key you set there. Where there is no such portal,
  Settings, Call says so beside the key.
- File dialogs are the desktop's own, through its portal, else `zenity`'s.
- What you delete goes to the trash.

### Updating

The app looks for a newer version among the [releases on GitHub](https://github.com/Darknetzz/voice-roundtable/releases)
at start and once a day, unless `check_updates` (Settings, General) is off. **Update** on the About page downloads the
app beside the one that runs, checks it against the SHA-256 GitHub lists for it, and puts it in place;
the version before is kept beside it with `.old` after its name until the new one has started. The app must be in a folder you may write in.
The models are not part of an update.

**Versions** (Settings, General; `update_channel`) picks what it looks for: Stable, the numbered releases, or Development
builds, the one below as well. The Android app has the same choice of its own under Updates.

### Development builds

[dev-rolling](https://github.com/Darknetzz/voice-roundtable/releases/tag/dev-rolling) always holds the latest build of the
`dev` branch, for Windows, Linux and Android. It may be broken. It goes by the number of the version before it, with its
commit on the About page. With Versions set to Development builds, **Update** takes the app to each new one, told by the
time of its commit; set to Stable, a development build waits for the next version. There is no way back to an older one.

## Checks

The checks are a program of their own, `roundtable-check`, and open no window.

```powershell
cargo test --workspace                       # turn rules, speech detector, text handling
cargo run --release -p roundtable -- --selftest            # each voice -> WAV -> Whisper, plus Norwegian
cargo run --release -p roundtable -- --say "Hello there"   # hear both voices; --voice a,b for others
cargo run --release -p roundtable -- --hear clip.wav        # what Whisper makes of a 16-bit WAV
cargo run --release -p roundtable -- --live "Claude, hi" "GPT, do you agree?"   # real models, text only, with their connectors
cargo run --release -p roundtable -- --live --project . "Claude, what does src/turns.rs do?"   # the seats read a folder
cargo run --release -p roundtable -- --live --attach shot.png "GPT, what is in the picture?"   # a file on the first message
cargo run --release -p roundtable -- --handoff . claude "Add a line to README.md"   # a code agent does work there
```

## Limits

- Each reply of Claude, GPT or Grok starts a CLI process: about 4-5 s before speech begins,
  15-25 s for Grok. Gemini and DeepSeek seats answer as fast as their server does.
- `connectors.toml` and `providers.toml` edited by hand are read at start: such a change needs a
  restart. Changes made in the settings window take effect at once.
- No echo cancellation on the computer: without headphones an assistant cannot be talked over. Use Esc.
- Esc only works while the window has focus. A hotkey works anywhere.
- Projects are read with three plain tools, git's status, log and diffs while the Git plugin is
  on, and the last check's problems while Diagnostics is: no symbols or references. Search is a plain text match, not a regular
  expression.
- A code agent's own questions cannot be answered from the conversation: what its settings do
  not allow is refused. Only Claude Code's sessions can be picked from the Projects page.
