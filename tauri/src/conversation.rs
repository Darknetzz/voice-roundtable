//! Commands about the conversation a window shows: its call, messages, files, seats and
//! projects, and the list of the saved ones.

use crate::{Call, dialog, raise, said};
use roundtable::config::{self, Seat};
use roundtable::engine::Engine;
use roundtable::project::{Coder, Session};
use roundtable::prompt::Block;
use roundtable::turns::{self, Note, Who};
use roundtable::{attach, door, history};
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow};
use tauri_plugin_opener::OpenerExt;

#[tauri::command]
pub fn start_call(window: WebviewWindow, call: State<Call>) {
    call.with(&window, Engine::start_call)
}

#[tauri::command]
pub fn end_call(window: WebviewWindow, call: State<Call>) {
    call.with(&window, Engine::end_call)
}

#[tauri::command]
pub fn set_mic(window: WebviewWindow, call: State<Call>, on: bool) {
    call.with(&window, |engine| engine.set_mic(on))
}

#[tauri::command]
pub fn set_sound(window: WebviewWindow, call: State<Call>, on: bool) {
    call.with(&window, |engine| engine.set_sound(on))
}

#[tauri::command]
pub fn cut(window: WebviewWindow, call: State<Call>) {
    call.with(&window, Engine::cut)
}

#[tauri::command]
pub fn say(window: WebviewWindow, call: State<Call>, text: String, answer: bool) -> Result<(), String> {
    said(call.with(&window, |engine| engine.command(&[], &text, answer)))
}

/// Write to some seats alone, each its own copy. With `answer` each is asked to answer, privately.
#[tauri::command]
pub fn tell(
    window: WebviewWindow,
    call: State<Call>,
    names: Vec<String>,
    text: String,
    answer: bool,
) -> Result<(), String> {
    said(call.with(&window, |engine| engine.command(&names, &text, answer)))
}

/// Send a waiting message now, cutting off whoever has the floor.
#[tauri::command]
pub fn send_now(window: WebviewWindow, call: State<Call>, index: usize) {
    call.with(&window, |engine| engine.send_now(index))
}

/// Try a failed turn again, by its line.
#[tauri::command]
pub fn retry(window: WebviewWindow, call: State<Call>, index: usize, edition: u64) -> Result<(), String> {
    said(call.with(&window, |engine| engine.unchanged(edition).map(|()| engine.retry(index))))
}

/// Take a waiting message back into the message box: returns its text, its files are attached.
#[tauri::command]
pub fn unqueue(window: WebviewWindow, call: State<Call>, index: usize) -> Option<String> {
    call.with(&window, |engine| engine.recall(index))
}

/// Take the message just sent back into the message box, stopping its answer: returns its text and who
/// it was for alone, its files are attached. `edition` is the one the page had of the conversation
/// when it named the line, here and below.
#[tauri::command]
pub fn take_back(
    window: WebviewWindow,
    call: State<Call>,
    index: usize,
    edition: u64,
) -> Result<(String, Vec<String>), String> {
    said(call.with(&window, |engine| {
        engine.unchanged(edition)?;
        engine.take_back(index)
    }))
}

/// Change the text of a message of yours; with `again` it is answered anew, in place of all that
/// came after it.
#[tauri::command]
pub fn edit_message(
    window: WebviewWindow,
    call: State<Call>,
    index: usize,
    edition: u64,
    text: String,
    again: bool,
) -> Result<(), String> {
    said(call.with(&window, |engine| {
        engine.unchanged(edition)?;
        if again { engine.ask_again(index, &text) } else { engine.amend(index, &text) }
    }))
}

/// Delete a message or a reply, with `rest` all that came after it too.
#[tauri::command]
pub fn delete_message(
    window: WebviewWindow,
    call: State<Call>,
    index: usize,
    edition: u64,
    rest: bool,
) -> Result<(), String> {
    said(call.with(&window, |engine| {
        engine.unchanged(edition)?;
        engine.delete_line(index, rest)
    }))
}

/// Put an emoji on a message, or take yours off it.
#[tauri::command]
pub fn react(
    window: WebviewWindow,
    call: State<Call>,
    index: usize,
    edition: u64,
    emoji: String,
) -> Result<(), String> {
    said(call.with(&window, |engine| {
        engine.unchanged(edition)?;
        engine.react(index, &emoji)
    }))
}

/// Pick files to attach to the message being typed. What cannot be attached is said in a note.
#[tauri::command(async)]
pub fn attach_pick(window: WebviewWindow) {
    let picked = dialog(&window)
        .set_title("Attach")
        .add_filter("Images, text and PDFs", &["png", "jpg", "jpeg", "gif", "webp", "pdf", "txt", "md", "csv", "json"])
        .add_filter("All files", &["*"])
        .pick_files()
        .unwrap_or_default();
    let call = window.state::<Call>();
    for path in picked {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let taken = std::fs::read(&path).map_err(anyhow::Error::from).and_then(|bytes| attach::upload(&name, bytes));
        call.with(&window, |engine| {
            if let Err(why) = said(taken).and_then(|upload| engine.attach(upload)) {
                engine.here.turns.note(&format!("Not attached: {why}"));
            }
        });
    }
}

/// Attach a pasted or dropped file: its bytes are the body, its name the `name` header.
#[tauri::command]
pub fn attach_bytes(window: WebviewWindow, call: State<Call>, request: tauri::ipc::Request) -> Result<(), String> {
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else {
        return Err("no file".into());
    };
    let name = request.headers().get("name").and_then(|v| v.to_str().ok()).unwrap_or("pasted");
    let name = percent_decoded(name);
    let upload = said(attach::upload(&name, bytes.clone()))?;
    call.with(&window, |engine| engine.attach(upload))
}

/// The picture on the clipboard, where the web view does not give a paste's to the page: on Linux. Nothing if there is
/// none. Not on the main thread: it waits for that.
#[tauri::command(async)]
pub fn clipboard_image(app: AppHandle) -> Result<tauri::ipc::Response, String> {
    #[cfg(target_os = "linux")]
    let picture = said(crate::clipboard::picture(&app))?;
    #[cfg(not(target_os = "linux"))]
    let picture: Option<Vec<u8>> = {
        let _ = app;
        None
    };
    Ok(tauri::ipc::Response::new(picture.unwrap_or_default()))
}

/// How much there is to attach of each saved conversation, to pick one from; one with nothing said
/// in the open is not among them. Not on the main thread: it reads every file.
#[tauri::command(async)]
pub fn conversation_sizes(window: WebviewWindow, call: State<Call>) -> Vec<(u64, String)> {
    let (folder, me) = {
        let engine = call.lock(&window);
        (engine.folder(), engine.here.turns.me().to_owned())
    };
    history::shared_sizes(&folder, &me).into_iter().map(|(id, bytes)| (id, attach::size(bytes))).collect()
}

/// Attach a saved conversation to the message being typed, as a text file: what was said in the
/// open (`history::shared_text`), as it is now.
#[tauri::command(async)]
pub fn attach_conversation(window: WebviewWindow, call: State<Call>, id: u64) -> Result<(), String> {
    let (folder, me, key) = {
        let engine = call.lock(&window);
        if engine.here.current == Some(id) {
            return Err("That is this conversation".into());
        }
        (engine.folder(), engine.here.turns.me().to_owned(), engine.here.key)
    };
    let (name, text) = said(history::shared_text(&folder, id, &me))?.ok_or("Nothing was said there but in private")?;
    let upload = said(attach::upload(&name, text.into_bytes()))?;
    call.with(&window, |engine| {
        // Read without the engine: another conversation may be on screen by now.
        if engine.here.key == key { engine.attach(upload) } else { Err("Another conversation was opened".into()) }
    })
}

/// A header value the page wrote with `encodeURIComponent`.
fn percent_decoded(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = bytes.get(i + 1..i + 3).and_then(|h| std::str::from_utf8(h).ok());
        match (bytes[i], hex.and_then(|h| u8::from_str_radix(h, 16).ok())) {
            (b'%', Some(byte)) => {
                out.push(byte);
                i += 3;
            }
            (byte, _) => {
                out.push(byte);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Take a file off the message being typed.
#[tauri::command]
pub fn unattach(window: WebviewWindow, call: State<Call>, index: usize) {
    call.with(&window, |engine| engine.unattach(index))
}

/// Open a file attached in the conversation on screen. Images and PDFs open in their viewer;
/// anything else is shown in Explorer, so a file named `.bat` is never run.
#[tauri::command]
pub fn open_file(window: WebviewWindow, app: AppHandle, name: String) -> Result<(), String> {
    let path = app.state::<Call>().lock(&window).file_path(&name).ok_or("that file is gone")?;
    if std::fs::read(&path).is_ok_and(|bytes| attach::viewable(&path, &bytes)) {
        said(app.opener().open_path(path.to_string_lossy(), None::<&str>))
    } else {
        said(app.opener().reveal_item_in_dir(path))
    }
}

/// The bytes of a picture attached in the conversation on screen, to be shown in the page:
/// an image by its first bytes, or an SVG drawing. Anything else is refused.
#[tauri::command]
pub fn picture(window: WebviewWindow, call: State<Call>, name: String) -> Result<tauri::ipc::Response, String> {
    let path = call.lock(&window).file_path(&name).ok_or("that file is gone")?;
    door::picture(&path).map(tauri::ipc::Response::new)
}

/// Open a link from a message in the browser. Web addresses only: the text is a model's.
#[tauri::command]
pub fn open_link(app: AppHandle, url: String) -> Result<(), String> {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err("not a web address".into());
    }
    said(app.opener().open_url(url, None::<&str>))
}

/// Start afresh. A call that is running carries on in the new conversation.
#[tauri::command]
pub fn new_conversation(window: WebviewWindow, call: State<Call>) {
    call.with(&window, Engine::new_listed)
}

/// Start afresh with the seats and instructions of conversation `id`.
#[tauri::command]
pub fn new_like(window: WebviewWindow, call: State<Call>, id: u64) {
    call.with(&window, |engine| engine.new_like(id))
}

/// The saved conversations with every word typed in them. Not on the main thread: it reads every file.
#[tauri::command(async)]
pub fn search_conversations(window: WebviewWindow, call: State<Call>, typed: String) -> Vec<history::Hit> {
    let folder = call.lock(&window).folder();
    history::search(&folder, &typed)
}

/// Show a saved conversation. Any call ends: resuming it takes Start call.
#[tauri::command]
pub fn open_conversation(window: WebviewWindow, call: State<Call>, id: u64) {
    if !raise(window.app_handle(), &call, id) {
        call.with(&window, |engine| engine.open(id))
    }
}

#[tauri::command]
pub fn delete_conversation(window: WebviewWindow, call: State<Call>, id: u64) {
    call.with(&window, |engine| engine.delete(id))
}

/// Move a conversation out of the main list, or back into it.
#[tauri::command]
pub fn archive_conversation(window: WebviewWindow, call: State<Call>, id: u64, archived: bool) {
    call.with(&window, |engine| engine.archive(id, archived))
}

/// Give a conversation a title. An empty one gives it back the title it had by itself.
#[tauri::command]
pub fn rename_conversation(window: WebviewWindow, call: State<Call>, id: u64, title: String) {
    call.with(&window, |engine| engine.rename(id, &title))
}

/// Give the conversation on screen a seat of its own, copied from one in the settings.
#[tauri::command]
pub fn add_seat(window: WebviewWindow, call: State<Call>, name: String) {
    call.with(&window, |engine| engine.add(&name))
}

/// Change the seats of the conversation on screen. Returns their names as they now are.
#[tauri::command]
pub fn edit_seats(window: WebviewWindow, call: State<Call>, seats: Vec<Seat>) -> Vec<String> {
    call.with(&window, |engine| engine.edit(seats))
}

/// Seat those in the conversation on screen in this order.
#[tauri::command]
pub fn order_seats(window: WebviewWindow, call: State<Call>, names: Vec<String>) {
    call.with(&window, |engine| engine.order(&names))
}

/// Bring back somebody who left the conversation on screen.
#[tauri::command]
pub fn join_conversation(window: WebviewWindow, call: State<Call>, name: String) {
    call.with(&window, |engine| engine.join(&name))
}

/// Take a seat out of the conversation on screen.
#[tauri::command]
pub fn leave_conversation(window: WebviewWindow, call: State<Call>, name: String) {
    call.with(&window, |engine| engine.leave(&name))
}

/// Set the instructions for the conversation on screen.
#[tauri::command]
pub fn set_brief(window: WebviewWindow, call: State<Call>, text: String) {
    call.with(&window, |engine| engine.brief(&text))
}

/// Keep a conversation from the seats of other ones, or let them look things up in it again.
#[tauri::command]
pub fn withhold_conversation(window: WebviewWindow, call: State<Call>, id: u64, withheld: bool) {
    call.with(&window, |engine| engine.withhold(id, withheld))
}

/// Let a conversation's messages come without a sound, or with one again.
#[tauri::command]
pub fn mute_conversation(window: WebviewWindow, call: State<Call>, id: u64, muted: bool) {
    call.with(&window, |engine| engine.mute(id, muted))
}

/// List a conversation above the others, or among them again.
#[tauri::command]
pub fn pin_conversation(window: WebviewWindow, call: State<Call>, id: u64, pinned: bool) {
    call.with(&window, |engine| engine.pin(id, pinned))
}

/// Put a conversation in the folder of the list called this, or in none if it is empty.
#[tauri::command]
pub fn file_conversation(window: WebviewWindow, call: State<Call>, id: u64, folder: String) {
    call.with(&window, |engine| engine.file_under(id, &folder))
}

/// Give a folder of the list another name, or take it apart with an empty one.
#[tauri::command]
pub fn rename_folder(window: WebviewWindow, call: State<Call>, from: String, to: String) {
    call.with(&window, |engine| engine.rename_folder(&from, &to))
}

/// Give a conversation these tags in place of those it has.
#[tauri::command]
pub fn tag_conversation(window: WebviewWindow, call: State<Call>, id: u64, tags: Vec<String>) {
    call.with(&window, |engine| engine.tag(id, &tags))
}

/// Let the seats in the conversation on screen look things up in the other ones, or not.
#[tauri::command]
pub fn set_past(window: WebviewWindow, call: State<Call>, on: bool) {
    call.with(&window, |engine| engine.set_past(on))
}

/// Turn character mode on or off for the conversation on screen.
#[tauri::command]
pub fn set_character(window: WebviewWindow, call: State<Call>, on: bool) {
    call.with(&window, |engine| engine.set_character(on))
}

/// Let the characters in the conversation on screen show what they do, or not.
#[tauri::command]
pub fn set_actions(window: WebviewWindow, call: State<Call>, on: bool) {
    call.with(&window, |engine| engine.set_actions(on))
}

/// Give the conversation on screen its own way of running turns, or (none) the settings' again.
#[tauri::command]
pub fn set_flow(window: WebviewWindow, call: State<Call>, flow: Option<turns::Flow>) {
    call.with(&window, |engine| engine.set_flow(flow))
}

/// Have tags in the conversation on screen leave the floor to whoever waits or not, or (none) as
/// the settings say.
#[tauri::command]
pub fn set_fair(window: WebviewWindow, call: State<Call>, on: Option<bool>) {
    call.with(&window, |engine| engine.set_fair(on))
}

/// Have a tag picked in the conversation on screen get a space after it or not, or (none) as the
/// settings say.
#[tauri::command]
pub fn set_tag_space(window: WebviewWindow, call: State<Call>, on: Option<bool>) {
    call.with(&window, |engine| engine.set_tag_space(on))
}

/// Have the seats in the conversation on screen encouraged to whisper to each other or not, or
/// (none) as the settings say.
#[tauri::command]
pub fn set_whispers(window: WebviewWindow, call: State<Call>, on: Option<bool>) {
    call.with(&window, |engine| engine.set_whispers(on))
}

/// Have the seats in the conversation on screen told that the user can read their notes or not, or
/// (none) as the settings say.
#[tauri::command]
pub fn set_open_notes(window: WebviewWindow, call: State<Call>, on: Option<bool>) {
    call.with(&window, |engine| engine.set_open_notes(on))
}

/// Turn these connectors on in the conversation on screen, and the others off.
#[tauri::command]
pub fn set_connectors(window: WebviewWindow, call: State<Call>, on: Vec<String>) {
    call.with(&window, |engine| engine.set_connectors(&on))
}

/// The snippets, for the message box's menu.
#[tauri::command]
pub fn snippets(window: WebviewWindow, call: State<Call>) -> Vec<config::Snippet> {
    call.lock(&window).config.snippets.clone()
}

/// What the seat at this place in the conversation on screen is told, with `draft` as its
/// settings, as asked when you name nobody.
#[tauri::command]
pub fn told_here(window: WebviewWindow, call: State<Call>, seat: usize, draft: Seat) -> Result<Vec<Block>, String> {
    call.lock(&window).told(seat, &draft).ok_or_else(|| "no such seat".into())
}

/// What that seat is sent with each reply, as things stand: a title and the text of each part.
#[tauri::command]
pub fn sent_here(window: WebviewWindow, call: State<Call>, seat: usize) -> Result<Vec<(&'static str, String)>, String> {
    call.lock(&window).sent(seat).ok_or_else(|| "no such seat".into())
}

/// Word a block of what the seats of the conversation on screen are told: `whose` is `own`, with
/// the text, `app`, or anything else for as in the settings.
#[tauri::command]
pub fn set_wording(window: WebviewWindow, call: State<Call>, key: String, whose: String, text: String) {
    let own = match whose.as_str() {
        "own" => Some(Some(text)),
        "app" => Some(None),
        _ => None,
    };
    call.with(&window, |engine| engine.set_wording(&key, own))
}

/// The notes the seat at this place in the conversation on screen works from, oldest first.
#[tauri::command]
pub fn notes_here(window: WebviewWindow, call: State<Call>, seat: usize) -> Result<Vec<Note>, String> {
    call.lock(&window).notes(seat).ok_or_else(|| "no such seat".into())
}

/// Pick a folder for the seats of the conversation on screen to read. The page never names one.
#[tauri::command(async)]
pub fn add_project(window: WebviewWindow) {
    let Some(folder) = dialog(&window).set_title("A project the seats may read").pick_folder() else { return };
    window.state::<Call>().with(&window, |engine| engine.add_project(&folder));
}

/// Stop the seats of the conversation on screen reading a project.
#[tauri::command]
pub fn remove_project(window: WebviewWindow, call: State<Call>, name: String) {
    call.with(&window, |engine| engine.remove_project(&name))
}

/// Keep the memory proposed at this line of the conversation on screen, as worded here.
#[tauri::command]
pub fn keep_memory(
    window: WebviewWindow,
    call: State<Call>,
    index: usize,
    edition: u64,
    text: String,
    shared: bool,
    pinned: bool,
) -> Result<(), String> {
    said(call.with(&window, |engine| {
        engine.unchanged(edition)?;
        engine.keep_memory(index, &text, shared, pinned)
    }))
}

/// Do not keep the memory proposed at this line.
#[tauri::command]
pub fn drop_memory(window: WebviewWindow, call: State<Call>, index: usize, edition: u64) -> Result<(), String> {
    said(call.with(&window, |engine| engine.unchanged(edition).map(|()| engine.drop_memory(index))))
}

/// Remember something yourself: for everyone, or for one seat's agent alone.
#[tauri::command]
pub fn remember(
    window: WebviewWindow,
    call: State<Call>,
    text: String,
    whose: Option<String>,
    pinned: bool,
) -> Result<(), String> {
    let whose = whose.map(|name| Who::new(&name));
    said(call.with(&window, |engine| {
        let me = engine.config.me();
        engine.remember(&text, whose, pinned, &me)
    }))
}

/// Have the seats in the conversation on screen know and propose memories, or not.
#[tauri::command]
pub fn set_memories(window: WebviewWindow, call: State<Call>, on: bool) {
    call.with(&window, |engine| engine.set_memories(on))
}

/// Give the seats in the conversation on screen the web, or not.
#[tauri::command]
pub fn set_web(window: WebviewWindow, call: State<Call>, on: bool) {
    call.with(&window, |engine| engine.set_web(on))
}

/// Give the seats in the conversation on screen the board, or not.
#[tauri::command]
pub fn set_board(window: WebviewWindow, call: State<Call>, on: bool) {
    call.with(&window, |engine| engine.set_board(on))
}

/// Change the board of the conversation on screen, if it still is the one with this key. The text was typed over `was`.
#[tauri::command]
pub fn edit_board(window: WebviewWindow, call: State<Call>, key: u64, was: String, text: String) -> Result<(), String> {
    call.needs("board")?;
    said(call.with(&window, |engine| {
        anyhow::ensure!(engine.here.key == key, "Another conversation was opened");
        engine.edit_board(&was, &text)
    }))
}

/// Cancel the reminder at this line.
#[tauri::command]
pub fn drop_reminder(window: WebviewWindow, call: State<Call>, index: usize, edition: u64) -> Result<(), String> {
    said(call.with(&window, |engine| engine.unchanged(edition).and_then(|()| engine.drop_reminder(index))))
}

/// Take back the change of the board that this line tells of.
#[tauri::command]
pub fn undo_board(window: WebviewWindow, call: State<Call>, index: usize, edition: u64) -> Result<(), String> {
    call.needs("board")?;
    said(call.with(&window, |engine| engine.unchanged(edition).and_then(|()| engine.undo_board(index))))
}

/// What that change did: each line of the section with `-`, `+` or a space before it.
#[tauri::command]
pub fn board_change(
    window: WebviewWindow,
    call: State<Call>,
    index: usize,
    edition: u64,
) -> Result<Vec<(char, String)>, String> {
    said(call.with(&window, |engine| engine.unchanged(edition).and_then(|()| engine.board_change(index))))
}

/// Say whether the site a seat waits for may be opened. One for always is in the settings from then on.
#[tauri::command]
pub fn answer_site(window: WebviewWindow, call: State<Call>, id: u64, choice: roundtable::web::Choice) {
    call.with(&window, |engine| engine.answer_site(id, choice));
    if choice == roundtable::web::Choice::Always {
        let _ = window.app_handle().emit("settings-changed", ());
    }
}

/// Have a summary of what the seats are no longer shown written, or not, by an agent of the settings.
#[tauri::command]
pub fn set_summary(window: WebviewWindow, call: State<Call>, on: bool, writer: Option<String>) {
    call.with(&window, |engine| engine.set_summary(on, writer.as_deref()))
}

/// Change the summary of the conversation on screen, if it still is the one with this key and says `was`.
#[tauri::command]
pub fn edit_summary(
    window: WebviewWindow,
    call: State<Call>,
    key: u64,
    was: String,
    text: String,
) -> Result<(), String> {
    said(call.with(&window, |engine| {
        anyhow::ensure!(engine.here.key == key, "Another conversation was opened");
        engine.edit_summary(&was, &text)
    }))
}

/// Have the summary of the conversation on screen written now.
#[tauri::command]
pub fn write_summary(window: WebviewWindow, call: State<Call>) {
    call.with(&window, Engine::write_summary)
}

/// Let the task at this line of the conversation on screen run.
#[tauri::command]
pub fn run_task(window: WebviewWindow, call: State<Call>, index: usize, edition: u64) -> Result<(), String> {
    said(call.with(&window, |engine| engine.unchanged(edition).map(|()| engine.run_task(index))))
}

/// Let it run, and what is handed to its project after it without asking.
#[tauri::command]
pub fn always_run(window: WebviewWindow, call: State<Call>, index: usize, edition: u64) -> Result<(), String> {
    said(call.with(&window, |engine| engine.unchanged(edition).map(|()| engine.always_run(index))))
}

/// Have work handed off in the conversation on screen run without Run or not, or (none) as the settings say.
#[tauri::command]
pub fn set_auto_run(window: WebviewWindow, call: State<Call>, on: Option<bool>) {
    call.with(&window, |engine| engine.set_auto_run(on))
}

/// The same for one of its projects, or (none) as the conversation says.
#[tauri::command]
pub fn set_project_auto(window: WebviewWindow, call: State<Call>, project: String, on: Option<bool>) {
    call.with(&window, |engine| engine.set_project_auto(&project, on))
}

/// Let the command at this line run.
#[tauri::command]
pub fn run_command(window: WebviewWindow, call: State<Call>, index: usize, edition: u64) -> Result<(), String> {
    call.needs("commands")?;
    said(call.with(&window, |engine| engine.unchanged(edition).and_then(|()| engine.run_command(index))))
}

/// The same, and from now on that very command in its project without asking.
#[tauri::command]
pub fn always_command(window: WebviewWindow, call: State<Call>, index: usize, edition: u64) -> Result<(), String> {
    call.needs("commands")?;
    said(call.with(&window, |engine| engine.unchanged(edition).and_then(|()| engine.always_command(index))))
}

/// Whether seats run any command in a project without asking.
#[tauri::command]
pub fn set_commands_auto(window: WebviewWindow, call: State<Call>, project: String, on: bool) -> Result<(), String> {
    call.needs("commands")?;
    call.with(&window, |engine| engine.set_commands_auto(&project, on));
    Ok(())
}

/// Have a command you always allowed in a project ask again.
#[tauri::command]
pub fn forget_command(window: WebviewWindow, call: State<Call>, project: String, command: String) {
    call.with(&window, |engine| engine.forget_command(&project, &command))
}

/// Do not run the task or command at this line, or stop it.
#[tauri::command]
pub fn drop_task(window: WebviewWindow, call: State<Call>, index: usize, edition: u64) -> Result<(), String> {
    said(call.with(&window, |engine| engine.unchanged(edition).map(|()| engine.drop_task(index))))
}

/// Hand work to a project's code agent yourself.
#[tauri::command]
pub fn hand_task(window: WebviewWindow, call: State<Call>, project: String, text: String) {
    call.with(&window, |engine| engine.hand(&project, &text))
}

/// Who does the work handed to a project.
#[tauri::command]
pub fn set_coder(window: WebviewWindow, call: State<Call>, project: String, coder: Coder) {
    call.with(&window, |engine| engine.set_coder(&project, coder))
}

/// The model and thinking level of the code agent of a project, empty for its own settings.
#[tauri::command]
pub fn tune_coder(window: WebviewWindow, call: State<Call>, project: String, model: String, thinking: String) {
    call.with(&window, |engine| engine.tune_coder(&project, &model, &thinking))
}

/// The Claude Code sessions of a project's folder, newest first: its id, what was first asked
/// in it, and when it last changed.
#[tauri::command]
pub fn project_sessions(window: WebviewWindow, call: State<Call>, project: String) -> Vec<Session> {
    call.lock(&window).sessions_of(&project)
}

/// The session work handed to a project goes on in, none for a new one; `fork` branches off it.
#[tauri::command]
pub fn tie_session(window: WebviewWindow, call: State<Call>, project: String, session: Option<String>, fork: bool) {
    call.with(&window, |engine| engine.tie(&project, session, fork))
}

#[cfg(test)]
mod tests {
    use super::percent_decoded;

    #[test]
    fn names_from_the_page_are_decoded() {
        assert_eq!(percent_decoded("plain.txt"), "plain.txt");
        assert_eq!(percent_decoded("bl%C3%A5b%C3%A6r%20(1).png"), "blåbær (1).png");
        assert_eq!(percent_decoded("%E2%82%ac%25"), "€%");
        // What is no escape stays as it is, also at the end.
        assert_eq!(percent_decoded("100%"), "100%");
        assert_eq!(percent_decoded("5%2"), "5%2");
        assert_eq!(percent_decoded("%zz%"), "%zz%");
        assert_eq!(percent_decoded("%ff"), "\u{fffd}");
    }
}
