# What a phone and the app say to each other

The Android app (`android/`) is a screen, a microphone and a loudspeaker for the app on the computer:
the seats, the speech recognition and the voices stay there. This file describes the connection.
The computer's end is `src/remote.rs` (who may connect), `src/line.rs` (the messages), `src/door.rs` (what a phone may do),
`src/door/settings.rs` (what it may see and change of the settings)
and `src/place.rs` (the sound of a call); the phone's is `Connection.kt`, `Protocol.kt` and
`Playout.kt`. `src/remote/client.rs` is a phone made of code, for tests and `--phone`.

The app can also run the engine itself, under **This phone**. The same messages then go through
`src/door/own.rs` and JNI (`android/native`, `Native.kt`), with no connection, pairing or sound: see
[On the phone itself](#on-the-phone-itself).

`line::PROTOCOL` and `PROTOCOL` in `Protocol.kt` are the version, 1 now. Raise both when an older
app or phone would misread the other. A field or command more is no reason to: what is not known is
passed over, or refused by name.

## Connecting

One WebSocket over TLS 1.3 for each phone: `wss://<address>:<port>/`, port 47110 unless set otherwise.
No port is open while the Phone plugin is off, and only near addresses are answered: private ones, link-local,
and 100.64.0.0/10, which some VPNs use.

The certificate is the app's own. The phone knows it by the SHA-256 of its DER form, in unpadded
base64url, from the pairing link, and trusts no other: names and authorities play no part.

| Header | Value |
|---|---|
| `roundtable-protocol` | The version |
| `authorization` | `Bearer <token>`, from a paired phone |
| `roundtable-code`, `roundtable-name` | A pairing code and what the phone calls itself, from a new one |

| Refused with | Because |
|---|---|
| 426 | The versions differ |
| 401 | The token is not known: the phone was removed |
| 403 | The code is wrong, used or too old |
| 409 | Another phone is waiting to be let in |

The computer pings every 5 seconds, and either end that hears nothing for 15 takes the other for gone.
A phone that connects again takes the place of its old connection.

### Pairing

The Phone page shows a link, as a QR code and as text:

```
roundtable://pair?v=1&at=192.168.1.5,100.80.0.2&port=47110&key=<fingerprint>&code=<code>&pc=<name>
```

The code works once, for two minutes, and for no more than five wrong guesses. A phone with the right one
still has to be let in at the computer within a minute. It is then sent its token, which the computer keeps
only as a hash.

## Messages

Text messages are JSON. From the computer:

| Message | Meaning |
|---|---|
| `{"paired": {"token": "..."}}` | Let in. Once, before `welcome` |
| `{"refused": "..."}` | Not let in, and why. The connection ends |
| `{"welcome": {"pc", "tasks", "settings", "calls", "owner", "version"}}` | The computer's name, whether this phone may run tasks and change the app's settings, whether calls can be held (yes, if left out), whether it is the engine on the phone itself, the app's version |
| `{"tasks": true}`, `{"settings": true}` | That was changed |
| `{"state": {...}}` | What changed of what is shown, see below |
| `{"level": {"tone", "moving", "height"}}` | The activity bars, or `null` with no conversation open |
| `{"hush": 4}` | Throw away the sound that is not played yet: what comes next is of run 4 |
| `{"id": 7, "ok": ...}`, `{"id": 7, "error": "..."}` | The answer to request 7 |

From the phone: `{"id": 7, "do": "say", "args": {...}}`. Requests are carried out one at a time, in order,
but for `models`, which asks a CLI or a server, and `setup_keys`, which asks the user: those go on beside the others, whose answers may come first.

`state` holds only the fields that differ from what this connection was sent before, `null` for one that is
gone. `lines` is `{"from": 12, "lines": [...]}`: keep the first 12, then these. A new connection starts from
nothing, so the phone asks again for the conversation it shows. The fields are those of `View`
(`src/view.rs`) named in `DRAWN`, and two of the phone's own: `call_here`, the conversation is in a
call on this phone, and `mic_open`, the computer listens to it now.

A seat's icon is a name: `lucide/<name>`, `brands/<name>` or its agent's (`claude`). The phone has the same files as the
window, and shows initials for one it does not know.

Binary messages begin with a byte that says what they hold. Numbers are big-endian, samples little-endian.

| Byte | From | Then |
|---|---|---|
| 1 | Phone | What the microphone heard: 16-bit samples, one channel, 16 kHz |
| 2 | Computer | Sound to play: its run (`u32`), then 16-bit samples, one channel, 24 kHz |
| 3 | Phone | A file for the message being written: request id (`u32`), length of its name (`u16`), name, bytes |
| 4 | Computer | Bytes that were asked for: request id (`u32`), bytes |
| 5 | Phone | Samples played (`u32`) of a run (`u32`): run first |

## What a phone may ask for

The list in `Door::asked` and nothing else: `open`, `new`, `new_like`, `leave`, `search`, `export`, `rename`, `archive`,
`set_folder`, `set_tags`, `pin`, `snippets`, `say`, `send_now`, `unqueue`, `retry`, `react`, `cut`, `unattach`, `picture`, `file`, `add_seat`, `start_call`,
`end_call`, `set_mic`, `set_sound`, `drop_task`, `run_task` where the user allowed this phone that, and the settings
below. `push`, which is about the phone itself, is taken by `remote.rs`. Changing servers, plugins, project files, terminals and Git are out of its reach, and so are keys but for `setup_keys`.

`set_folder` (`id`, `folder`) puts a conversation in the folder of that name, or in none with an empty one, and
`set_tags` (`id`, `tags`) gives it those tags in place of its own. The computer makes both fit to keep, so what
comes back in `history` (`folder`, `tags`) may be spelled otherwise.

`export` (`id`, `format`: `markdown` or `json`) answers with a kept conversation written out as the window exports it: `name`, for a file, and `text`.
The JSON is the whole file it is kept in, with its private messages, notes and the folders of its projects.

`pin` (`id`, `pinned`) lists a conversation above the others, or among them again. `history` has `pinned` for each; a computer
that sends none has no such request. Which folders are pinned is each device's own and is not sent.

`retry`, `react`, `run_task` and `drop_task` name a line by its place (`index`) and send the `edition` of the state it was
read from: a message edited or deleted since raises that, and the request is refused. Without one it is carried out.

`react` (`index`, `edition`, `emoji`) puts the user's emoji on a line, or takes it off if it is there. Only a line with
`reactable` takes one, and text that is not one emoji is refused. A line's `reactions` are `[emoji, names, mine]` each, and are left out
with none. They raise no `edition`.

`picture` and `file` (`name`) answer with the bytes of a file kept in the conversation shown: `picture` of a picture alone, `file` of any.

### Settings

A phone never sends a whole seat or all the settings, only what it changes, by name: `{"changes": {"model": "opus"}}`.
What is on no list in `door/settings.rs` is refused, and so is a value that does not fit.

Of the conversation it shows, any phone may ask:

| Request | Arguments | Does |
|---|---|---|
| `talk_settings` | | Its seats (`fixed`: the name stays; `levels`: of thinking; `has_default`: whether it has a model when it names none; `files`: whether it may hand over files; `icon`: as in `cast`), the voices, `names` to pick one at random from (for a female voice, then for a male one), the presets, and what the app's settings say where it follows them |
| `set_brief` | `text` | Its instructions |
| `set_mode` | `name`, `on` | `character`, `actions`, `past`, `memories`; and `fair`, `whispers`, `open_notes`, `tag_space`, where null is as in the app's settings |
| `set_flow` | `flow` | `{"until_tagged", "next_by"}`, or null for as in the app's settings |
| `edit_seat` | `name`, `changes` | Changes a seat. Answers with its name as it is now |
| `order_seats`, `join`, `take_out` | `names`, or `name` | Who is here, and who answers first |
| `set_connector` | `name`, `on` | Turns one that is set up on or off here |
| `models` | `name`, `agent`: false | The models that seat can be given |

And of the app's settings, where the user allowed this phone that:

| Request | Arguments | Does |
|---|---|---|
| `settings` | | You, turns and replies, and what added seats are given (`auto`), all in `app`; the agents (with `icon`), presets and snippets |
| `set_settings` | `changes` | Changes those under `app`. Of `auto` only the fields sent |
| `edit_agent` | `name`, `changes` | Changes an agent. Answers with its name as it is now |
| `setup` | | What the engine on the phone can take over: `servers` (a `providers.toml` with `${NAME}` for every key and header value), `agents` (a `roundtable.toml` with those alone) and `left`, how many agents run a CLI and are not in it |
| `setup_keys` | | The same with `secrets`, what the names stand for. The user is asked on the computer each time and has three minutes to say yes. One phone at a time; what is asked next goes on beside it |
| `save_kept`, `delete_kept` | `kind`, `index`, `was`, `item` | A preset or snippet. `was` is what the phone has at `index`: refused if another is there now. Without `index` it is a new one |
| `models` | `name`, `agent`: true | The models that agent can be given |

Windows with settings open on the computer are sent `settings-changed`, and take the change over.

### Notifications

`push` (`push`: `{"url", "key", "auth"}`) says where this phone is told what is new while it is not connected: an address a
UnifiedPush app such as ntfy gave it, its public key and its secret. `{"push": null}` stops it. It is kept in `phones.toml` until
the phone is removed, the push server says that it is gone (404 or 410), or another comes in its place. Only `https` is taken.

While nobody is at the app on the computer, each reply, piece of work that waits, and piece of work done or failed is posted
there, but for muted conversations and the one in the call: `{"id", "title", "told"}`, as in `news` below, encrypted for the phone as Web
Push is (RFC 8291, `aes128gcm`). So the push server sees that something came, when, how long it is and from which address. The phone shows
nothing that was not encrypted with its key, and nothing while the app is on screen.

An app from before answers with an error, by which the phone says that it is too old.

## On the phone itself

The user of the engine inside the app is its owner (`Phone::owner`), which a phone that connects never is. These are
refused to every other:

| Request | Arguments | Does |
|---|---|---|
| `servers` | | The servers, as `config::Server` writes them. Never a key: `has_key`, `key_from` (its name) and `key_unset` |
| `save_server` | `server` | Saves one: `was` is the table it was read as, empty for a new one |
| `delete_server` | `table` | Deletes it, and the agents that answer through it |
| `add_agent` | `server`: its table | Makes an agent for it. Answers with its name |
| `delete_agent` | `name` | Deletes it |
| `take_setup` | `setup`: a computer's answer to it less `secrets`, `host`: where the phone reaches that computer | Adds the servers and agents not here by name. A server at `localhost` there is one at `host` here. Servers here with the same name and address get the keys they lack. Answers with a `line` to show and `keys`, the names in use. The app gives the engine the keys themselves first, as below |
| `delete` | `id` | Deletes a conversation for good. The screen asks first |

A key never goes in a message: `save_server` takes only `${NAME}` as one and refuses anything else. The app gives the
key itself to the engine by that name (`Native.hand`, `config::hand`), which has it in memory alone, and keeps it in a
file encrypted with a key of Android's (`Keys` in `Store.kt`).

The engine tells the app what is new in a conversation that is not muted, for a notification while the app is not on
screen: `{"news": {"id", "title", "told"}}`. `told` says who, such as "Ada replied", and nothing of what was said. `id` is null
for a conversation that has none yet. A phone that connects to a computer is never sent it.

## A call

`start_call` puts the call in the conversation the phone shows, with the phone's microphone and loudspeaker.
One going on elsewhere ends or moves; `start_call` at the computer moves it back. The call has mic and sound
switches of its own, which start on and are not saved.

- **The microphone is the computer's to open.** The phone sends sound only while `mic_open` is true, which it
  is not while a seat is heard, but for the next point.
- **Talking over a seat.** `start_call` with `talk_over`: true keeps `mic_open` true while a seat is heard, and
  speech cuts the seat off. The phone's echo canceller has to keep the seats' own voices out. Left out, it is off.
- **Played, not sent.** The computer sends sound as fast as it is made, and the phone says how much it has
  played. The microphone opens only once that is all of it. A phone that says nothing is waited for 5 seconds
  longer than the sound lasts.
- **Runs.** Cutting a seat off starts a new run. Sound of an older one still on its way is not sent, and not
  played if it was.
- **Lost connection.** The call waits 20 seconds for the phone to be back, then ends. Sound it had not played
  is not sent again: the text is in the conversation.
- Leaving the conversation, or opening another, ends the call.

Sound is sent as it is, about 48 kB a second while a seat speaks and 32 kB while you do.
