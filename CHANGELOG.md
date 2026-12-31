# Changelog

What changed in each version, in the sections of [Keep a Changelog](https://keepachangelog.com/en/1.1.0/):
Added, Changed, Deprecated, Removed, Fixed, Security. New work goes under Unreleased, in the
section it belongs to; `scripts/release.py` turns that into the next version and publishes it.

## [Unreleased]

### Added

- **Board** plugin: one document in each conversation that you and the seats write together, beside the messages, for plans, decisions and drafts. Seats change a section at a time as they answer, each change is a line you can open and undo, and it stays when older messages are no longer sent. Off by default, under Settings, Plugins
- `/vote Where to eat? | pizza | sushi`: the seats vote one after the other without seeing each other's votes, then all votes and the count are shown at once
- **Commands** plugin: a seat asks to run a command in a project, such as its tests, you press Run, and it reads what was printed. Always allow this lets that very command run by itself; a project can be set to run all of them without asking. Off by default, under Settings, Plugins
- **Reminders** plugin: say "remind us in 20 minutes" or type `/remind 20m check the oven`, and a seat speaks up when it is time, also in a conversation you have closed. Off by default, under Settings, Plugins
- **Dice & calculator** plugin: seats, characters too, roll dice that the app throws and everyone sees, and have sums worked out instead of guessing. Off by default, under Settings, Plugins
- **Web** plugin: seats open web pages and PDFs and get them as text, and search the web with a SearXNG server of yours. The first time a seat wants a site, a card in the conversation asks you, with the whole address: allow it, always allow it, or not. Addresses on your own network are refused but for those you name. It cannot click, sign in or run a page's scripts. Off by default, and can be turned off in a conversation

### Changed

- The list of plugins shows which have settings: **Settings** with how many, or **About** where there are none. Voice's page leads to its settings, under Call

### Fixed

- A click on the note that a new version is out opens About, where the update is. It only closed the note before

## [0.26.0] - 2026-12-29

### Added

- Seats can write one note to a whole group, instead of the same note to each of its members. It is shown once, as "notes for" the group, and only those of the group who are there when it is written can read it
- **Archive all** and **Delete all** in the ⋮ menu of a folder, of **Pinned** and of a date in the list of conversations. Conversations already archived are left alone. In the Android app at a long press on the heading, where deleting is for conversations on the phone itself
- A conversation started from a scenario says so in its settings, and whether its texts are still as in the scenario's files. **Update from the scenario** shows both side by side and brings the changes over, for one text or all of them. An older conversation can be tied to its scenario there
- **Ctrl+Z** and **Ctrl+Y** (or Ctrl+Shift+Z) undo and redo in every text box, on Linux too, also what a preset, snippet or tag put in it
- Words such as `{me}` (the seat), `{human}` (you) and `{others}` are filled in in instructions too: a seat's, a conversation's and those for every seat. "You are Dr. {me}" follows when the seat is renamed. The words are coloured as you type them
- **Linux**: the app itself, with calls, terminals, notifications, hotkeys and updates as on Windows. x64, for Ubuntu 24.04, Debian 13 and later: see On Linux in the README. Under Wayland the desktop gives out the hotkeys, where it can
- **Images** plugin: seats send you pictures. A seat describes one in its reply, and ComfyUI or a server with OpenAI's image API draws it. Off by default, under Settings, Plugins
- What Claude's CLI is signed in with, under the model of its seats: your subscription, an API key or nothing. An empty conversation says when it is signed out, and how to sign in
- Seats know the date and time, and where an hour or more passed between messages. On by default, but never in character mode: **Date and time** under Settings, Turns & limits
- Android app: **Changelog** in the settings, under About, shows what each version brought
- Android app: names, voices and colours at random for the seats you add, under Settings, Agents, as in the window. In the conversations on the phone itself names and colours are at random from the start. A phone that still has the old default is switched once, and turning it off keeps it off
- Android app: dice beside a seat's name, and in the box to pick a colour, pick one at random
- Seats answer in the language you use, such as Norwegian, unless you choose one under **Reply language**. It was English before: settings that still say so are switched once. The Kokoro voices speak only English well, so set it back to English if you want that in calls
- Android app: a tap on a seat's name in a conversation, or on an @tag of it, opens its settings, as in the window
- Android app: **Copy conversation** and **Export**, as Markdown or JSON, in the menu of a conversation and at a long press in the list
- Android app: **Select text** in the menu of a message, to select and copy a part of it
- Android app: **May hand you files** in the settings of an agent and of a seat, as in the window. A tap on a file in a message shows its text, to copy or save
- Four dark scenarios in the repository, under `scenarios/`: The Lifeboat, The Cellar, The Village Well and Ward Nine. They are brutal, with killing, torture and no happy endings. With the app alone, download a folder and import it
- Eight dark presets, tagged `dark`: The Executioner, The Inquisitor, The Fanatic and The Hollow for an agent, The Tribunal, The Famine, The Confession and The Last Night for a conversation. New installs have them; in one with settings already, copy them from `roundtable.example.toml`

### Changed

- In a conversation's settings, what can be on, off or as in Settings is green while on and red while off
- **Update** and **Restart now** on the About page are larger, in the accent colour
- Settings are grouped by what they are about: **Reply language** and **Instructions** are under Prompt, **Previous conversations** and the space after a tag under Turns & limits, and what goes for handed-off work under Plugins, Code hand-off. A conversation's settings have a **Turns** page of their own, taken out of Instructions
- Android app: who is thinking or speaking is shown in a strip over the message box, in the seat's colour, instead of in small text under the title
- Android app: the seats under a conversation's title have their icons and colours, and what a seat thought is smaller and fainter than what it said
- Android app: a tap on a conversation's title opens its settings, and the app's settings have a button of their own over the list, no longer in the ⋮ menu
- Android app: importing servers with their keys waits three minutes for **Send the keys** on the computer, not one

### Fixed

- A note addressed to a name with a space in it, such as `<note to="Game Master">`, is no longer read aloud
- Lists to choose from in the settings, such as **Agent** and **Voice**, look like the rest of the app. On Linux they were in the system's grey. Long ones can be searched
- Android app: an agent whose server has no default model, such as Claude with a key from Anthropic, says that a model must be picked, not that it uses the default
- **Linux**: a picture on the clipboard, such as a screenshot, can be pasted into the message box
- A link a seat wrote without a web address, such as `about:blank`, no longer looks like one that works, and a click on it says why nothing opens. So does one the browser could not be opened for

## [0.25.0] - 2026-12-22

### Added

- **Markdown** plugin: a button over a Markdown file in the editor, or Ctrl+Shift+V, shows it as it reads, beside its text or in its place. The preview follows what you type, links to other files of the project open in the editor, and the project's pictures are shown. Pictures on the web are left as links, so opening a file contacts no server. On by default
- Drag the edge between the conversations and the files under them to share the height as you like. A double click on it goes back to half each
- Work a seat hands to Claude Code or Codex can run without asking you: for one project (**Always run in** on the work itself, or under Projects), for a conversation, or everywhere (Settings, Turns & limits). One piece runs at a time in each project, and after five since your last message more of it waits for Run. Off by default
- **Open notes** tells the seats that you can read their notes and whispers, which they otherwise do not know. Off by default, under Settings, Turns & limits, and for one conversation under Instructions

### Changed

- The edges you can drag to resize the parts of the window light up when you point at them. The list of conversations and the file tree can be made wider than before, and a double click on the terminals' edge puts their height back
- Work that waits for you to run it stands out, with a bigger **Run** button in the accent colour
- Android app: **Add a seat** lets you tick several agents and add them at once, and its button stays in a new conversation until something is said

### Fixed

- Android app: a seat that does not fit in a full conversation is refused with a message, not listed as one who left, and one who left with a name of its own, such as Claude 2, can be added again

## [0.24.0] - 2026-12-22

### Added

- Pin a conversation, from its ⋮ menu or by dragging it there, and it is listed under **Pinned** at the top, however old it is and whatever the list is grouped by. **Pin folder** in a folder's menu lists that folder before the others. Both are in the Android app too, for a folder with a long press on it
- The list of conversations can be grouped by date, or not at all, instead of by folder, and leave out those with no message for 7 days, a month, three months or a year. Both are in the menu of the filter button. **Show older** at the end of the list shows those left out, a search still finds them, and one that is open, at work or unread is always listed
- A summary of long conversations, for the seats: they are shown the last 200 messages or so, and with **Sum up what seats are no longer shown** in a conversation's settings, under Instructions, an agent you pick sums up what came before. You can read and change it. It holds nothing private, and is written again when a message in it is edited or deleted. Off by default, since it takes a request to that agent now and then

### Changed

- Settings, Workspace has a tab each for Files, Editor and Terminals, with where the part sits beside its other settings. The preview is on all three

### Fixed

- Files attached to a message and not sent yet are still there when you come back to the conversation. Sharing a second file from an Android app dropped the first

## [0.23.0] - 2026-12-22

### Added

- React to messages with an emoji: the smiley on a message, or a long press on it in the Android app. Pick one of six or type any other, and click it again to take it off. The seats see it on their next turn, but do not answer because of it
- Seats can react too, with **Reactions** on in a seat's settings. Off by default
- Drag conversations into a folder of the list, from one folder to another, or out of it. One of several selected takes the others along

### Changed

- The seats' voices and the app's own sounds have a volume each, **Call volume** and **App sounds** under Settings, Call. Both start at the volume you had. App sounds are the one when a message comes and those when a call starts or ends
- The speaker button by your name is always there, and a click on it opens both volumes and Mute. A right click mutes at once
- Names are in their colour and open that seat's settings wherever they stand: in the status over the message box, on notes and private messages, in @tags, on failed replies and in the table of tokens. Your own opens your page
- An open folder in the list is shaded, with a line down the side of the conversations in it, so that it is seen where it ends

### Fixed

- **Open in new window** did nothing for the conversation on screen. It now moves to the new window, with what you have typed, and the window it left shows an empty one

## [0.22.0] - 2026-12-22

### Added

- Talk over a seat: with **Talk over the seats** on (Settings, Call), the mic stays open while one speaks, and speaking cuts it off. For headphones: without them the seats would hear themselves. The Android app has a switch of its own, under Settings, This phone. Off by default
- Hotkeys that work while another program has the focus, under Settings, Call: cut off whoever speaks, mute the mic, and hold to talk, with which the mic is open only while the key is held down. None is set until you pick one
- Windows notifications while the app is in the background: when the seats have replied, when work waits for you to run it, and when it is done or failed. A click opens the conversation. Not for muted conversations or the one in a call, and they never show what was said. **Notifications** under Settings, General turns them off
- Android: Roundtable is in Android's Share menu. Share text, links, pictures or PDFs with it, pick a conversation, and they are put in its message box. Nothing is sent until you press Send
- Android: a notification when a reply comes in a conversation kept on the phone while the app is not on screen. It says who and which conversation, not what was said, and a tap opens it. Android asks to allow it the first time you send a message there. **Notifications** under Settings, This phone turns them off
- Android: notifications from the computer, while the phone is not connected to it: when the seats have replied, when work waits for you to run it, and when it is done or failed. They come through a push app on the phone, such as [ntfy](https://ntfy.sh) (UnifiedPush), encrypted so that its server cannot read them. Turn on **Notifications from** your computer under Settings, This phone. Off by default
- Android: **Back up** and **Restore**, in the settings of the conversations kept on the phone. A backup is one file with conversations, agents, presets, snippets and servers, but no keys. The app on the computer can import it, and the phone can restore one made there
- Android: **Import from** your computer copies its servers and agents to the conversations kept on the phone, under Settings there. With **Include keys** the servers' keys and extra headers come too, once you say yes on the computer, each time; without, type them on the phone, where a server's page now has its headers as well. Importing again fills in keys that are missing. The phone needs **May change settings** on the computer. Agents of the Claude, Codex and Grok programs stay on the computer

### Changed

- Settings, Workspace: one preview shows the files, editor and terminal together, where they are set to sit and as they are set to look. It stays in sight as you scroll, and takes the place of the three separate samples

## [0.21.0] - 2026-12-22

### Added

- Several conversations at once: Ctrl+click and Shift+click in the list, or **Select** in the ⋮ menu, select them, and a bar above the list puts them in a folder, tags, archives or deletes them together. Mute and Keep from other conversations are in their right-click menu
- The Android app updates itself: it looks for a newer version on GitHub at start and once a day, tells of it over the list, and **Updates** in its settings shows what is new and installs it. The first version with this has to be installed by hand
- Development builds: [dev-rolling](https://github.com/Darknetzz/voice-roundtable/releases/tag/dev-rolling) on GitHub always has the latest exe and Android app from the `dev` branch
- **Versions** (Settings, General; on Android under Updates) picks what the app updates to: Stable, as before, or Development builds

- The Android app works without a computer: **Use on this phone** on its first screen, or **This phone** under the title of the list. Conversations are then kept on the phone, and the seats answer through servers you add with keys of your own, such as Anthropic's, OpenAI's, Google's or an Ollama at home. Text only for now, and apart from the conversations on the computer. The app is about 7 MB larger for it
- `roundtable-server`: Voice Roundtable without a window, also on Linux, for phones to connect to. Text only, and built from source for now: see the README

### Changed

- A new conversation with nobody in it and nothing said is removed from the list when you leave it, and as the app starts. Settings, Turns & limits, **Empty conversations** keeps them; it is now off unless your settings already have it on
- A conversation with somebody in it stays in the list though nothing was said, also with **Empty conversations** off
- Presets, snippets and scenarios you add and leave without filling anything in are discarded
- Ctrl+click on a conversation selects it. A window of its own is still a middle click away, or in the ⋮ menu

### Fixed

- About no longer stays at "Checking…" when the check for updates at start was done before the window was

## [0.20.0] - 2026-12-21

### Added

- **Mute** in a conversation's ⋮ menu: its messages come without a sound, and a crossed-out bell marks it in the list. A call in it is still heard
- Folders for conversations: **Folder** in a conversation's ⋮ menu puts it in one, listed under a heading that folds. The folder's own ⋮ menu renames it or takes it apart
- Tags for conversations: **Tags…** in the same menu. They show in the list, the filter narrows it by them, and the search finds a conversation by its tags and folder. **Tags of conversations** in Settings shows them only when pointed at, or not at all. No seat is told of tags or folders
- The Android app has both too: Folder and Tags when you hold a conversation, Filter by tag in the list's menu, and a switch in its settings for showing tags

### Changed

- A message shows only Reply, or Edit on your own, when you point at it. Copy, Reply privately, Remember this and Delete are in the ⋮ menu beside it, and Delete is red in every menu
- The notes on a seat's page show who each is from or for in that seat's colour, with its icon, and a pencil on the seat's own

## [0.19.0] - 2026-12-21

### Added

- The app can update itself. It looks for a new version on GitHub at start and once a day, and marks Settings and its About page when there is one: Update there downloads it, checks it and puts it in place, and Restart now starts it. **Updates** under Settings, General turns the looking off, and About has a button for it. Nothing is downloaded before you press Update
- The Android app shows each seat's icon, the one it has on the computer, instead of its initials, and your picture beside your messages. Its menus and settings have icons too

### Fixed

- Sound comes back by itself when a headset or speaker is connected again, or another one becomes the default, also in the middle of a reply. Before, the app had to be restarted
- A microphone that is lost during a call is found again, and one that was missing no longer keeps later calls from starting
- Without a speaker, replies are text only and a note says so. Before, each was marked as failed, and the other seats were told that it was

## [0.18.0] - 2026-12-21

### Added

- The phone has the settings of the conversation you are in: its instructions, who is there and in what order, each seat's model, thinking, voice and instructions, connectors on or off, and how turns go
- The phone can change the app's settings too: you, turns and limits, agents, presets and snippets. Each phone needs **May change settings** ticked for it on the Phone page first
- The Android app has a theme and a text size of its own, and can keep the screen on while a conversation is open

## [0.17.1] - 2026-12-21

### Fixed

- Menus and their submenus stay inside the window again: in 0.17.0 one opened near the bottom, such as who a message is for, was cut off

## [0.17.0] - 2026-12-21

### Added

- Presets have a type: Group ones are offered for a conversation's instructions, Personality ones for an agent's, Any for both. Presets tagged `group` or `personality` get that type in place of the tag, and the Presets list can be grouped by it
- Pointing at a snippet shows its text, in the menu beside the message box and in the settings, where presets do the same, also in the Add a preset list

### Fixed

- A submenu, such as a tag's snippets, is no longer cut off by the bottom of the window, and keeps its names on one line
- On the phone, attaching a file just as the connection was let go no longer fails now and then: it waits for the connection to be back

## [0.16.0] - 2026-12-21

### Added

- The instructions above the transcript fold away with a click on their heading, and stay so in every conversation

### Changed

- The Plugins page lists enabled and disabled plugins apart, the disabled ones in grey
- The back buttons in the settings look like buttons

## [0.15.0] - 2026-12-21

### Added

- The Model box of a Claude, GPT or Grok seat, and of a project's code agent, lists the models its CLI has. Another… takes a name it does not list
- A seat's Model box says which model its CLI's default is, and so do replies where models are shown beside names
- Messages can be edited and deleted. One just sent goes back in the message box and its answer stops; an older one is changed where it stands, or asked again in place of what came after it. Replies can be deleted too

### Changed

- Tags of presets, snippets, scenarios and agents are coloured badges, each tag in the same colour everywhere
- Lists are narrowed by tag from a Tags menu, any number at once, with only the picked ones beside it

### Fixed

- A conversation's own wording of the prompt is saved when its settings are closed with the box still being typed in
- A memory proposed by a seat that has since left can be kept for its agent alone, not only for everyone
- Importing memories no longer counts one that cannot be kept, such as one too long, as being here already
- A model that stops after its thinking no longer has that thinking shown and spoken as its reply, as some servers send it: the reply fails, and can be tried again

## [0.14.0] - 2026-12-21

### Added

- What a seat is told is shown in parts on its page, each marked with the setting it is there for: point at one to find its sentences, click it to go there. Sent with each reply, below it in a conversation, shows what comes after that: the conversation so far, its notes and what it is to answer
- Settings, Prompt: put the app's own words to the seats in your words, block by block, or leave a block out. A conversation can have its own under Prompt in its settings. The app's text is always there to go back to, and a wording that leaves out a tag the app reads replies by says so
- Memories: seats remember short facts across conversations, shared or one agent's own. A seat proposes one and you keep, edit or dismiss it; nothing is stored before that. Pinned ones are always told, the rest found by a search. Remember this on a message makes one yourself, and Settings, Memories lists, changes and deletes them. The card and the page say which providers get them. Off until you turn it on under Settings, Plugins; a conversation can go without
- Settings, Workspace shows a sample of the files, the editor and a terminal, which follows the settings as you change them

## [0.13.0] - 2026-12-21

### Added

- Seats can look things up in your earlier conversations: tick "Seats can read previous conversations" in a conversation's settings, under Instructions, and ask what was decided last week. They find and read what was said in the open, not private messages, notes or reasoning, and each look shows as a tool line. Off until you turn it on; Settings, General sets it for new conversations. What a seat reads goes to its provider. Keep a conversation out of it with Keep from other conversations in its menu; scenarios always are
- Attach an earlier conversation to a message: the paperclip now asks for files or a conversation. The seats the message goes to can read what was said there in the open, not its private messages, notes, reasoning or tool lines. A very long one is cut to its end
- Claude, GPT and Grok through their makers' APIs, beside their CLIs: add Claude (Anthropic), GPT (OpenAI) or Grok (xAI) under Settings, Servers with an API key. They think at the level you set, show their thinking, read projects and use connectors. A server you already added for one of them by hand goes on as before: set Format on its page to Messages (Anthropic) or Responses (OpenAI, xAI) for the same
- An Android app: your conversations on the phone, over your home network or VPN. Read and write, attach files, and hold a call with the phone as microphone and loudspeaker, also with the screen off. A call can be moved between phone and computer. Turn on Phone under Settings, Plugins, and pair it on the Phone page; it is off until you do. Each phone can be removed there, and runs tasks only if you allow it
- Search the conversation list: what you type is looked for in titles, seats' names and every message, and the list shows where it was found (Ctrl+Shift+F). The filter button beside it narrows the list by seat, agent, scenarios or projects, and can include archived ones
- About: a Dependencies button lists the libraries, models and programs the app is built from and runs, with versions and licences
- Settings, Workspace: more places for the parts. The editor can sit left of the conversation, the files at the editor's far side, and the terminals under both, as wide as the window beside the list
- Settings, Workspace: options for the files (ignored files, coloured icons, row spacing, whether projects start open), the editor (word wrap, line numbers, indent with spaces or tabs and how wide) and the terminals (shell arguments, scrollback, cursor, copy on select)

### Changed

- Settings: agents and servers you have unticked are hidden from their lists too, until you tick Show hidden above them. One just unticked stays in place until you leave the page. A connector can be hidden from its list on its page, and is used as before. The settings search finds agents, servers and connectors by name, hidden ones too
- An agent's page, in a conversation and in the settings, is in sections: who it is, model, voice, what it may do and instructions. Agent and Model are next to each other. A connector that is off in the conversation is shown unticked there, and can be ticked once it is turned on under Connectors
- The editor indents a file as the file already does, with tabs or as many spaces, where it always used four spaces. Turn off "Take the indent from the file" in Settings, Workspace to use your own everywhere

### Fixed

- Somebody added in the middle of a conversation can be renamed until they have spoken or been spoken to. Renaming them no longer cuts off who is talking
- Terminals under the conversation can be dragged higher, not only lower

## [0.12.0] - 2026-12-19

### Added

- Scenarios: a character the others know by a number, such as a prisoner, can have a real name too (Settings, Scenarios). Start a scenario shows the real name to change, and draws a new number each time. Only that character is told its real name
- Two scenarios in the repository, under `scenarios/`: Murder at Kolvik Station, a murder mystery with you as the moderator, and The Prison Study, after the Stanford prison experiment. With the app alone, download a folder and use Import a folder

### Changed

- A conversation's settings: a notice at the top of every page says that they apply to this conversation only, with a button to the app settings
- Start a scenario: a character you add is now made known to everyone in the conversation's instructions, with what you write under "What everyone knows about them". In a scenario with groups, such as Guards, it can join one

## [0.11.0] - 2026-12-19

### Added

- Fair rotation, in Settings and for one conversation under Instructions: two seats can no longer tag each other back and forth while another waits for a turn. Your own tags always count. On by default, in saved conversations too. A seat such as a judge can be left out of it with "Outside the rotation" on its page
- Start a scenario: a character can be left out, or another added with instructions of its own, for that conversation alone. The scenario itself is not changed
- With "Token usage" on, how full each seat's context is shows beside its name at the top of the conversation and under "Tokens used", in red from 80%. A model's size comes from its CLI or server; where neither says it (Grok, some servers), set "Context size" on the agent's page
- Start a scenario: Back returns from a scenario to the list, as you had searched and scrolled it
- Groups: give a scenario's characters, or a conversation's seats, a word under Groups in Settings, such as Guards, and `@guards` asks all of them. Said aloud, start with the name: "Guards, ...". Characters can tag a group too, and `/to guards` or the To menu writes to each of its seats alone
- TODOs plugin (off by default): the TODO, FIXME, HACK and XXX comments in a conversation's projects, in a tab beside Files; seats may list them (`todos_list`)
- Settings, Plugins: parts of the app can be turned off, and "Turn all off" leaves conversations alone. All are on until you do, and what you made with one is kept
  - Voice: no calls, you type and read. The speech model and the voices are not loaded, which frees their graphics memory
  - Scenarios: the masks button and Settings, Scenarios
  - Files & editor, and Terminal on its own: the projects' files beside the conversation. The seats can still read the projects
  - Code hand-off: seats are not told they can hand work to Claude Code or Codex, and nothing is run
- Settings, About: the Changelog button shows what each version brought
- Import/Export: "Select all" ticks everything that can go in an export at once. Keys are still ticked on their own
- Settings: Duplicate copies a preset, a snippet or a scenario and opens the copy, such as "Debate (copy)"
- Settings, Appearance: ten more themes: GitHub Light and Dark, Solarized Light and Dark, Catppuccin Latte and Mocha, Dracula, Nord, One Dark and Gruvbox Dark
- Settings, Appearance: the accent is picked from a row of ready colours, or any colour from the picker at its end. The first one goes back to the theme's own
- Settings, Appearance: "Show thoughts unfolded" shows what a seat thought without a click, while "Show what a seat thought" is on
- The space added after a tag you pick in the message box, such as `@Ada `, can be turned off: "Add a space after a tag you pick" under Settings, General, or for one conversation under Instructions

### Changed

- Settings, Appearance: setting each colour by hand is now a theme of its own, Custom, which starts from any other. It keeps its colours while you use another theme. Colours you had set are in it already
- Settings: explanations are behind a small ? beside the heading or setting they belong to, so the pages are shorter. Point at it, or tab to it, to read one; click it to keep it open
- Start a scenario: the list is wider
- Messages: the role or model beside a name is a pill in the seat's colour, with the time and tokens at the right edge. What a seat thought opens from Thinking there, instead of taking a line of its own
- Settings, Appearance: the theme previews show your own accent colour, if you have set one
- Settings: what decides who speaks next, the reply cap, the most seats and the time limits moved from Call to a page of their own, Turns & limits, under Conversations. So did "Keep empty conversations", from Appearance
- Settings, Git: the drawing at the top shows the style picked under Diffs
- Deleting or removing something asks in a box over the window, instead of in the button itself. Removing a preset or snippet from its own page asks too
- Instructions of a conversation save by themselves when you leave their box; the Save button is gone. Changed again before anything is said, they leave one line in the conversation, not several
- Settings: the buttons that add a preset, a snippet or a scenario are at the top of their lists
- Settings, Appearance: "Fold the seats' notes" is now "Show the seats' notes unfolded", so that a tick always shows more. What you had set stays as it was
- Presets and snippets are sorted by name, in "Add a preset…" and the snippets menu too, within each tag. Sort in Settings, Presets or Snippets can put the newest first instead

### Fixed

- Text on filled buttons is black or white by what is read better on your own accent
- Settings, Appearance: "Picked" showed as black while you had an accent of your own
- Typing in a seat's settings in a conversation, such as its name, no longer loses the cursor or the last letters when it saves
- What you have typed and not sent stays with its conversation, as does who it is for. Starting a scenario put its opening over what was typed in another conversation

## [0.10.0] - 2026-12-19

### Added

- Commands in the message box, in any conversation: `/me takes a step back` is something you do without a word, `/it the lights go out` something that happens, `/ooc shorter, please` something said out of character, `/roll 2d6+1` rolls dice, `/to Ada hello` writes to one seat alone and `/next` lets the seats go on. Type / for the list; Ctrl+Enter adds the first four without asking for an answer
- Start a scenario: each character can be given another name, used wherever the scenario names it, and you can play one yourself by picking Me. Dice pick a name at random, for one or for all, and a character's role is shown beside its name when its text starts with a line such as `Role: Guard`
- Scenarios: each character can be a woman or a man, set in Settings and changed by hand or at random when it starts. The name the dice give and the voice follow, and so do the texts where they say `{Ada: she|he}`
- Settings, Scenarios: each character can have an agent that plays it unless another is picked as it starts
- Actions, under Instructions for a conversation in character mode: characters may show what they do (*takes a step back*). You see it in italics, and the voice leaves it out. Off by default; a scenario can turn it on when it starts
- Whispers, in Settings and for one conversation under Instructions: encourages the seats to write to each other alone, beside what they say aloud. You see what they write; the other seats do not. Off by default
- A seat's page in the conversation's settings lists its notes: click a name in the conversation to see them
- Thinking setting for Claude, GPT and Grok seats, from Low to Max: less makes for shorter waits in a call
- Projects: the code agent's model and how much it thinks can be picked for each project, and work handed to Codex can branch off its last session or start a new one
- Settings, "Token usage": each reply shows the tokens it took, and the top of the conversation its total, by seat, with work handed to Claude Code or Codex kept apart. Off by default; replies are counted either way from this version on
- Settings, "Show role or model beside names": messages show a character's role in a scenario, such as Guard, and the agent and model in other conversations, such as Claude · opus. The model can be shown with the role too. Off by default; from this version on a reply keeps the model that wrote it, also when the seat is given another
- Settings: a search box over the sidebar finds a setting by its name or hint and goes to it
- Settings, an agent's page: for a model on Ollama, a line under Model says whether it thinks, sees images and takes tools, and Thinking is greyed for one that does not think
- An empty conversation lists what the app needs and how to get it, while something needed is missing: the speech and voice models, a microphone, the agents' CLIs, `providers.toml`

### Changed

- A note or private message shows each name in its own colour, not both in the sender's
- In a call, Claude and Grok start speaking once the first sentence is written, not when the whole reply is. Seats with connectors or projects still wait for all of it
- Closing the app unloads models only from the server of an Ollama seat; a server of your own is no longer asked what it holds
- Settings, Workspace: where the files and the terminals sit is picked from small drawings of the window
- Settings: what a seat gets when it is added to a conversation (name, voice, colour, the voices to pick from) has a page of its own, New seats, and the Agents page links to it
- The settings window is bigger on a large screen
- Settings: Servers comes first under Models, before Agents, New seats and Connectors
- Settings, Plugins: each plugin has an icon and tags, and its page a drawing, what it does, its version, what it needs and the tools it gives seats
- Something the app refused that used to pass unnoticed is said in a note at the foot of the window
- A question over the window keeps Tab inside it, and gives the focus back to where it was when it closes
- Delete closes the editor or terminal tab that has the focus
- Settings: a page drawn again after a tick keeps the keyboard focus where it was
- Settings: a click on a row's label goes to its control, and the row's hint shows over the control too
- Ctrl+, opens Settings
- Animations are off when Windows is set to show none, not only with Reduce motion ticked
- A submenu (Export, Copy) also opens with a click or the keyboard
- Remove from the table on an agent's page asks before it removes, as the bin in the Agents list does
- The Call button says why when the microphone cannot be used

### Fixed

- A note that a model closes with `</>` or `</note to="name">` ends there: the rest of its reply, and its tag, no longer go into the note
- A GPT seat can no longer open pictures on this computer, start agents of its own or use other tools newer versions of Codex come with
- The microphone and sound buttons show their icon, tooltip and muted state again
- Esc in a menu of the settings window closes that menu, not the settings
- Conversations and settings are written through a new file, so a crash while saving leaves the old one whole
- Settings that could not be saved say so at the foot of the settings window, and why
- A project folder whose changes cannot be followed is named in the conversation
- A reply no longer fades in again each time it grows
- The activity bars are drawn only while they move, not on every frame
- The More button of a conversation in the list, and the buttons under the editor, show when reached with the keyboard

## [0.9.0] - 2026-12-18

### Added

- A Tags box in Settings offers the tags already used in presets, snippets, agents and scenarios, matching what you type; click one to add it
- Tags on agents, and one for the server their replies come from, added by itself: the Agents list narrows by them, and Add a seat and Add an agent list agents under them, with a search box
- A private message can go to several seats at once: Ctrl+click them in the To menu. Each gets its own copy and answers you privately in turn
- Sort by name and group by tag in the lists of presets, snippets, scenarios and agents in Settings, and in Start a scenario. Each list keeps its choice; Group by server for agents is now in its Group menu
- The Markdown export has each seat's reasoning, folded under its reply
- The message box can be dragged taller by its top edge; a double click puts it back
- A Back button in Settings: it returns to the page you came from, also from the app's settings to the conversation's. Alt+Left and the mouse's back button do the same
- A Sync button in the Changes panel: it fetches, then pulls or pushes what is missing. The panel also says how the branch stands when nothing changed

### Fixed

- The Changes and Problems panels were blank for a project just added to a conversation
- The message box no longer shows a scrollbar
- Switching quickly between the app's settings and a conversation's could show the page of one in the other
- Closing Settings while an import or Restore defaults was finishing could keep the app's settings from opening again
- A seat answering you privately no longer shows a reminder for itself as a message to you: a note it tags for you beside its answer is kept as its own note, and it is told that its answer already goes to you
- A seat answering you privately speaks to the table only when you ask it to: some models put their private answer in `<chat>`, which read it aloud to everyone

## [0.8.0] - 2026-12-18

### Added

- Tags on presets, snippets and scenarios. The snippet menu has a submenu per tag, the preset list a heading per tag, and both a search box; Start a scenario has a search box and its tags to narrow by; their Settings pages filter by tag. A scenario keeps its tags in `Tags.md`
- The Agents settings page can list the agents grouped by server: the CLIs, then each server with its agents under it
- `@everyone` makes every seat answer, even when one is named ("@everyone, is Claude right?"); a seat can end its reply with it too, to ask all the others. No seat may be called Everyone
- A seat answering you privately can speak to the table too: what it writes inside `<chat>…</chat>` is said aloud, and its tag hands on
- Go on until tagged: the seats talk on around the table until one tags you (or the reply cap runs out). Set in Settings, or for one conversation under its Instructions, with who goes next when a reply tags nobody: the next in seating order or whoever spoke least lately

### Changed

- A queued message's ✕ is now Cancel: its text goes back into the message box, its files are attached again
- A reply to you alone that opens by speaking to another seat ("Sofia, …") hands the turn to that seat, even when it ended with your tag

## [0.7.0] - 2026-12-18

### Added

- Ten more American female voices, mixed from two of Kokoro's each: Wren, Poppy, Meadow, Autumn, Harper, Sage, Tessa, Quinn, Marlo and Lark. They need no download
- The conversation list marks a conversation in the call, one with a seat thinking, and one with a seat's message you have not seen yet
- A short sound when a seat's message comes that is not spoken (Settings, Call: Sound when a message comes)
- `providers.example.toml` and the README show Claude, GPT and Grok reached through their APIs, as servers of your own beside the CLIs
- Random names for added seats: 82 female and 78 male names to pick from, up from 18 and 16
- Servers: In turns, on a server's page (`alternate = true` in `providers.toml`), sends its seats the conversation as alternating messages, a seat's own lines as the assistant's and the rest as the user's, in place of one message with the transcript. For small local models, which keep better track of which lines are theirs that way; off by default
- Conversations keep going in the background: leaving one no longer stops its reply, its seats answering each other or a hand-off. The list marks the ones working and the one in the call
- Conversations in windows of their own: Open in new window in a conversation's menu, a middle or Ctrl+click in the list, or the new-window button beside New conversation (Ctrl+Shift+N). One call at a time: starting a call in another conversation ends the first one's
- Settings, a conversation's Instructions: a Scenarios button opens the list of scenarios to start one
- Reasoning: a seat's thinking is kept with its reply, and Settings, Show what a seat thought shows it folded above the reply (Claude, Grok, and servers that send it, such as DeepSeek and Ollama). It is never spoken or sent to other seats
- Settings, Fold the seats' notes: a seat's note shows only who wrote it until it is opened
- Scenarios in Settings: make and change scenarios in the app (title, shared rules, opening, characters and modifiers, dragged into order), duplicate, remove or start them; they are kept in `scenarios/`
- The masks button lists your scenarios to start one, imports a folder (copied in) or opens Settings, Scenarios
- Import/Export: scenarios are a part of their own
- Character mode (a conversation's Instructions page, on for imported scenarios): each seat plays a character in a scene instead of being told it is an AI assistant in a call
- Import scenario (the masks button beside New conversation): a folder of character files becomes a conversation, with an agent picked for each character, its shared rules and modifiers as the instructions and its opening in the message box; hovering a character or modifier shows the start of its file
- Settings: Servers and Connectors have a tick on each row, as Agents do: a server turned off is hidden from Add a seat, a connector turned off starts off in new conversations
- Workspace: buttons at the top right of a conversation with projects show or hide the file tree and the terminals; the terminal one opens a terminal when there is none
- Workspace: the file tree right of the conversation can be dragged wider or narrower; a double click on its edge puts it back
- Conversation list: a folder icon marks conversations that have projects
- Workspace: files in the tree have an icon and colour by their type
- Plugins: parts of the app that can be turned off under Settings, Plugins. They are built in
- Git plugin: changed files are marked in the tree; a Changes tab beside Files shows each project's branch and changes, opens their diffs, stages, commits and pushes
- Git plugin: seats may read a project's git status, log and diffs (`git_status`, `git_log`, `git_diff`)
- Editor: a status bar under the file shows the line and column, what is selected, the line count, indent, encoding and line ends (click to switch between LF and CRLF), and a language picker for its colouring

- Appearance: themes (Dark, Black, Dim, Light, Sepia, High contrast), an accent and any colour of the theme set by hand, fonts and sizes for the window, messages and code (picked from the fonts installed), line spacing, a compact density, reduced motion and the messages' width
- Git plugin: diffs drawn as added and removed lines in colour (the default), with the words that changed marked, side by side, or as plain diff text, under Settings, Plugins
- Git plugin: fetch from the projects' remotes every 5, 15, 30 or 60 minutes (off by default), with no password prompts
- Conversation: a seat's failed reply, timed out or otherwise, has a Try again button; it goes once the floor is free
- Diagnostics plugin (off by default): cargo check or clippy, tsc, eslint and ruff run on a project when a file is saved or from the Problems panel; problems are marked in the tree and under the text in the editor, and seats may read them (`diagnostics_list`)
- Settings: Keep empty conversations (on by default); off removes a conversation from the list when it is left with nothing said in it
- Seats can hand you files (code, notes, tables, drawings as SVG) with Files ticked on their page; off by default, as it costs a small model context
- Images and SVG drawings on a message show as pictures in the transcript; a click shows one whole
- Scenarios have a summary (`Summary.md`), shown under the title where they are listed and edited in Settings, Scenarios
- Conversations started from a scenario have the scenario mark in the list

### Changed

- A seat's page has one Agent list in place of Agent and Server: the CLIs, then each server in `providers.toml` (and Ollama on this computer while none is named after it). The Model box lists the models of the one picked
- What a seat is told is laid out in named blocks (speaking, whose turn, links, private messages, notes, tools) in place of one paragraph, and three rules are worded so a small model follows them: the turn goes back to you unless it asks another seat a question, notes are for secrets alone, and a link is written only when one is called for
- A conversation's instructions show in full only above it, in smaller, muted text; the line in the transcript folds them away
- The call button sits at the top right of the conversation; mute mic and sound sit beside your name, by the settings button
- A conversation's instructions may be up to 8,000 characters (was 2,000), room for a scenario's rules
- New conversation puts the conversation in the list at once, as "New conversation" until something is said; pressed again on an empty one, it stays on that one
- Settings: About moved to the bottom of the window, in place of the Close button
- Settings: each plugin has a page of its own under Plugins; the Plugins page lists a switch and Settings for each
- Settings: the app's pages are grouped in the sidebar (App, Conversations, Models, Workspace, Data)
- Messages keep their line breaks (Shift+Enter in yours, lists and paragraphs in replies); runs of blank lines become one
- Conversation list: a conversation with no messages yet shows its seats' faces, or yours while it has none, like the others
- Text boxes in Settings and the commit message grow with their text, up to most of the window, then scroll

### Fixed

- A seat's Model box showed the models of the server it had before another was picked, until the page was opened again
- Small models answer your latest message instead of an earlier picture: attached images now go before the transcript, each named, and the prompt ends with your latest message again
- A reply that goes on to write lines for you or another seat ("Kim: …", "GPT: …") is cut where theirs begin, and no longer spoken whole
- A seat that another seat gave the turn answers that seat, and one telling a code agent's report tells the report: before, both were pointed back at your latest message. Each prompt now also ends by saying which seat it is for
- Voices load again after a failed try (a missing model, say) without restarting the app; before, every later try said only one environment is allowed per process
- A `<think>` block a local model leaves in its reply is no longer spoken
- Conversation: a note that is only `...` (a model copying the example) is no longer kept as an empty private message or note

## [0.6.0] - 2026-12-17

### Added

- Workspace: the files of a conversation's projects as a tree, by a click on the projects above it or Ctrl+B; new file and folder, rename, delete to the recycle bin; follows changes on disk
- Editor: a project's files open in tabs with syntax colours; save (Ctrl+S) warns when the file changed on disk; find and replace, go to line
- Editor: Ask the table about this puts the file, the lines and the selection in the message box
- Terminal: a real shell in a project's folder, in tabs under the editor or under the conversation; PowerShell unless another is set
- Settings: a Workspace page says where the files and terminals sit, and which shell a terminal runs
- Settings: the About page links to the project on GitLab and GitHub

### Changed

- Settings: Connectors shows who is let in as a row of icons, each named on hover

## [0.5.0] - 2026-12-17

### Added

- Attachments: images, text files and PDFs on a message, by the paperclip, a paste or a drop; kept with the conversation
- Projects: a conversation's seats can read code folders (list, read, search), never change them
- Projects: seats hand code changes to Claude Code or Codex, which run once you press Run and report back
- Projects: hand-offs can go on in one of Claude Code's own sessions for the folder, or branch off it
- Snippets: messages kept under a name, put in the message box
- Seats: pick an icon from Lucide and the AI brands' logos
- Seat page in a conversation: back to People, take a seat out or bring it back
- Servers: show the variable a key or header comes from, and when it is unset
- Experiments: prompts for roundtable games and tests

### Changed

- Settings: the You page is a profile, with your avatar and a bio every model is told
- Seats: a seat's name opens its settings
- Connectors: one seat per line, with its icon and colour; a seat's server table goes before its agent's
- `${NAME}` falls back to the saved user and system variables

### Fixed

- API: DeepSeek's DSML tool calls run with `tools = "text"` too; a written tool call with a stray quote in its tag runs
- Seats can be dragged again (the native file drop is off)

## [0.4.0] - 2026-12-16

### Added

- Messages: time, Copy, Reply and Reply privately
- Seats: drag to change the order they answer in
- Connectors in the settings, chosen per conversation and per seat
- Instruction presets, a list of names with a page each
- Servers: model list and Test button; a seat's Model box lists the server's models
- Thinking setting for server seats (`reasoning_effort`)
- Open WebUI server preset
- Show what a conversation's seat is really told
- You and Call settings pages; automatic names, voices and colours for added seats
- Benchmarks of local models for Ollama seats
- Build time in About; typed smileys become emoji

### Changed

- Import/Export: pick what goes in a backup and what comes back
- Any number of agents; seats per conversation is a setting (8 by default)
- Ollama models are unloaded on close
- Voices to pick from: Recommended and Others
- Whisper q8_0 model by default, with flash attention

## [0.3.0] - 2026-12-16

### Added

- Gemini, DeepSeek, Ollama and any OpenAI-style server as seats, from `providers.toml`,
  with a Servers page to edit it
- Connectors for server seats through the app's own MCP client; Grok seats can use connectors
- `tools = "text"` and `tools = false` for servers that cannot take a tools field
- Private messages between you and one seat
- A line for each tool a seat uses, and whether it failed
- Export conversations as Markdown or JSON; Import/Export page with a zip of everything
- Keys and headers from environment variables, `${NAME}`
- Call buttons by the message box; chimes
- About page; your own name and picture in the settings

### Changed

- Each conversation owns its seats and its instructions; new conversations start empty
- Typed messages queue behind the reply in progress
- Conversation list with the last message, the faces of who is in it, and a menu per row
- Activity bars follow the mic and speaker

## [0.2.0] - 2026-12-13

First tagged version: the Tauri window.

### Added

- Claude, GPT and Grok through their CLIs, answering out loud with Kokoro voices
- Speech to text with whisper.cpp on the GPU
- Seats are a list: the same agent can sit more than once; each conversation has its own table
- `@tags` pick who answers; the last speaker answers first
- Conversation history, archive, rename and delete
- MCP connectors per model, private notes
- Settings window with a page per section, saved as you type

[Unreleased]: https://gitlab.roste.org/claude/voice-roundtable/-/compare/v0.26.0...dev
[0.26.0]: https://gitlab.roste.org/claude/voice-roundtable/-/releases/v0.26.0
[0.25.0]: https://gitlab.roste.org/claude/voice-roundtable/-/releases/v0.25.0
[0.24.0]: https://gitlab.roste.org/claude/voice-roundtable/-/releases/v0.24.0
[0.23.0]: https://gitlab.roste.org/claude/voice-roundtable/-/releases/v0.23.0
[0.22.0]: https://gitlab.roste.org/claude/voice-roundtable/-/releases/v0.22.0
[0.21.0]: https://gitlab.roste.org/claude/voice-roundtable/-/releases/v0.21.0
[0.20.0]: https://gitlab.roste.org/claude/voice-roundtable/-/releases/v0.20.0
[0.19.0]: https://gitlab.roste.org/claude/voice-roundtable/-/releases/v0.19.0
[0.18.0]: https://gitlab.roste.org/claude/voice-roundtable/-/releases/v0.18.0
[0.17.1]: https://gitlab.roste.org/claude/voice-roundtable/-/releases/v0.17.1
[0.17.0]: https://gitlab.roste.org/claude/voice-roundtable/-/releases/v0.17.0
[0.16.0]: https://gitlab.roste.org/claude/voice-roundtable/-/releases/v0.16.0
[0.15.0]: https://gitlab.roste.org/claude/voice-roundtable/-/releases/v0.15.0
[0.14.0]: https://gitlab.roste.org/claude/voice-roundtable/-/releases/v0.14.0
[0.13.0]: https://gitlab.roste.org/claude/voice-roundtable/-/releases/v0.13.0
[0.12.0]: https://gitlab.roste.org/claude/voice-roundtable/-/releases/v0.12.0
[0.11.0]: https://gitlab.roste.org/claude/voice-roundtable/-/releases/v0.11.0
[0.10.0]: https://gitlab.roste.org/claude/voice-roundtable/-/releases/v0.10.0
[0.9.0]: https://gitlab.roste.org/claude/voice-roundtable/-/releases/v0.9.0
[0.8.0]: https://gitlab.roste.org/claude/voice-roundtable/-/releases/v0.8.0
[0.7.0]: https://gitlab.roste.org/claude/voice-roundtable/-/releases/v0.7.0
[0.6.0]: https://gitlab.roste.org/claude/voice-roundtable/-/releases/v0.6.0
[0.5.0]: https://gitlab.roste.org/claude/voice-roundtable/-/releases/v0.5.0
[0.4.0]: https://gitlab.roste.org/claude/voice-roundtable/-/tags/v0.4.0
[0.3.0]: https://gitlab.roste.org/claude/voice-roundtable/-/tags/v0.3.0
[0.2.0]: https://gitlab.roste.org/claude/voice-roundtable/-/tags/v0.2.0
