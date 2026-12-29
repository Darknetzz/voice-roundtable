package org.roste.roundtable

import androidx.activity.compose.BackHandler
import androidx.activity.compose.LocalActivity
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import org.json.JSONArray
import org.json.JSONObject
import kotlin.math.roundToInt

const val MAIN = ""
private const val PHONE = "phone"
private const val YOU = "you"
private const val TURNS = "turns"
private const val AGENTS = "agents"
private const val VOICES = "voices"
const val SERVERS = "servers"
private const val CHANGELOG = "changelog"

/** What presets and snippets are called, by what the computer calls them. */
private enum class Kind(val key: String, val list: String, val one: String) {
    Preset("preset", "Presets", "preset"),
    Snippet("snippet", "Snippets", "snippet"),
}

/**
 * The settings: this phone's own, and those of the app on the computer where the user allowed this
 * phone to change them there. Where the conversations are on this phone, all of them are its own. A page
 * is named by a word: `agents/2` is the third agent.
 */
@Composable
fun SettingsScreen(
    app: App,
    status: Status,
    doing: Doing,
    first: String,
    nearby: Boolean,
    askNearby: (then: () -> Unit) -> Unit,
    close: () -> Unit,
) {
    var page by rememberSaveable { mutableStateOf(first) }
    var named by rememberSaveable { mutableStateOf("") }
    var settings by remember { mutableStateOf<AppSettings?>(null) }
    var servers by remember { mutableStateOf(emptyList<Server>()) }
    var trouble by remember { mutableStateOf<String?>(null) }
    var changed by remember { mutableIntStateOf(0) }
    val may = (status as? Status.On)?.settings == true

    LaunchedEffect(may, changed) {
        if (!may) return@LaunchedEffect
        try {
            if (app.place.own) servers = servers(app.connection.ask("servers") as JSONArray)
            settings = appSettings(app.connection.ask("settings") as JSONObject)
            trouble = null
        } catch (e: Refusal) {
            trouble = e.message
        }
    }
    val put: suspend (String, JSONObject) -> Boolean = { what, args -> doing.did { ask(what, args) }.also { changed++ } }

    val known = settings
    val at = page.substringAfter('/', "")
    val up = { if (page == MAIN) close() else page = if (page == VOICES) AGENTS else page.substringBeforeLast('/', MAIN) }
    BackHandler(onBack = up)
    val agent = known?.agents?.getOrNull(at.toIntOrNull() ?: -1).takeIf { page.startsWith("$AGENTS/") }
    // Gone, or another is in its place.
    LaunchedEffect(settings) { if (settings != null && page.startsWith("$AGENTS/") && agent?.name != named) page = AGENTS }

    val above = @Composable { Connected(app, status) }
    val pages = rememberSaveableStateHolder()
    pages.SaveableStateProvider(page) {
        val here = page
        when {
            here == PHONE -> Page("This phone", up) { ThisPhone(app) }
            here == CHANGELOG -> ChangelogPage(up)
            here == MAIN || known == null -> Page("Settings", up) { Main(app, status, known, servers, trouble, doing, { changed++ }) { page = it } }
            here == YOU -> Page("You", up, above) { You(app, known, put) }
            here == TURNS -> Page("Turns & replies", up, above) { Turns(app, known, put) }
            here == AGENTS -> Page("Agents", up, above) {
                Hint("What a new seat starts as. Those already in a conversation stay as they are.")
                known.agents.forEachIndexed { index, each ->
                    val badge = @Composable { Badge(Named(each.name, each.colour, each.icon), 36) }
                    val plays = if (each.needsModel) "No model: pick one" else each.plays
                    Leads(each.name, if (each.enabled) plays else "$plays · hidden", badge) {
                        named = each.name
                        page = "$AGENTS/$index"
                    }
                }
                if (app.place.own) AddAgent(servers) { table ->
                    app.launch {
                        doing.did {
                            named = ask("add_agent", JSONObject().put("server", table)) as String
                            page = "$AGENTS/${known.agents.size}"
                        }
                        changed++
                    }
                }
                auto(known.app)?.let { Added(app, it, known, put) { page = VOICES } }
            }
            here == VOICES -> Page("Voices to pick from", up, above) { auto(known.app)?.let { Voices(app, it, known.voices, put) } }
            here == SERVERS -> Page("Servers", up, above) {
                ServerList(servers, nearby, askNearby) { page = it }
                Bring(app, doing) { changed++ }
            }
            here.startsWith("$SERVERS/") -> ServerPage(app, at, servers, doing, askNearby, above, up) { added ->
                changed++
                // Not kept as it was typed: the page of the next new one starts empty.
                pages.removeState(here)
                if (added == null) page = SERVERS else {
                    // A new server gets its first agent, which needs a model.
                    named = added
                    page = "$AGENTS/${known.agents.size}"
                }
            }
            agent != null -> Page(agent.name, up, above) {
                if (agent.needsModel) Hint("Pick its model below: its server has no default. Seats already in a conversation have a model of their own.")
                SeatForm(app, "app/$here", agent, true, known.voices, known.voice, known.presets) { sent ->
                    // The name as it is now: it may have been changed since the page was drawn.
                    val name = if (page == here) named else agent.name
                    doing.did {
                        val now = ask("edit_agent", sent.put("name", name)) as String
                        if (page == here) named = now
                    }.also { changed++ }
                }
                if (app.place.own) DeleteAgent(agent.name) { app.launch { put("delete_agent", JSONObject().put("name", agent.name)) } }
            }
            else -> {
                val kind = Kind.entries.find { here.startsWith(it.key) }
                val items = if (kind == Kind.Preset) known.presets else known.snippets
                if (kind != null && here == kind.key) Page(kind.list, up, above) { KeptList(kind, items) { page = "${kind.key}/$it" } }
                else if (kind != null) KeptPage(kind, at.toIntOrNull(), items.getOrNull(at.toIntOrNull() ?: -1), above, put) {
                    page = kind.key
                    // Another one may be in its place next time.
                    pages.removeState(here)
                }
            }
        }
    }
}

@Composable
private fun Main(
    app: App,
    status: Status,
    settings: AppSettings?,
    servers: List<Server>,
    trouble: String?,
    doing: Doing,
    reread: () -> Unit,
    open: (String) -> Unit,
) {
    var asking by remember { mutableStateOf(false) }
    val own = app.place.own
    val computer = app.computer
    if (!own && computer == null) return
    val on = status as? Status.On
    Leads("This phone", "Theme, text size, screen, notifications", { Glyph(R.drawable.ic_smartphone) }) { open(PHONE) }

    Heading(if (own) "Conversations on this phone" else "On ${computer?.name}")
    when {
        on == null -> Hint(if (own) (status as? Status.Refused)?.why ?: "Starting…" else "These are there while the computer is connected.")
        on.settings == null -> Hint("The app on the computer is too old for this. Update Voice Roundtable there.")
        !on.settings -> Hint("This phone may not change them. Tick May change settings for it on the computer, under Settings, Phone.")
        settings == null -> Hint(trouble ?: "Reading them…")
        else -> {
            if (own) Leads(
                "Servers",
                servers.joinToString { it.shown }.ifEmpty { "What the seats answer through" },
                { Glyph(R.drawable.ic_server) },
            ) { open(SERVERS) }
            Leads("You", settings.app.optString("name").ifEmpty { settings.account }, { Glyph(R.drawable.ic_user) }) { open(YOU) }
            Leads("Turns & replies", "Instructions, who speaks when, limits", { Glyph(R.drawable.ic_messages_square) }) { open(TURNS) }
            Leads("Agents", settings.agents.joinToString { it.name }, { Glyph(R.drawable.ic_users) }) { open(AGENTS) }
            Leads(Kind.Preset.list, "${settings.presets.size}, for instructions", { Glyph(R.drawable.ic_scroll_text) }) { open(Kind.Preset.key) }
            Leads(Kind.Snippet.list, "${settings.snippets.size}, for messages", { Glyph(R.drawable.ic_text_quote) }) { open(Kind.Snippet.key) }
        }
    }

    if (own && on != null) {
        if (app.computer != null) Heading("From the computer")
        Bring(app, doing, reread)
        Backups(app, doing, reread)
    }
    if (computer != null && !own) {
        Heading("Computer")
        Hint(
            computer.name + "\n" + when (status) {
                is Status.On -> if (status.tasks) "Connected. This phone may run code work." else "Connected."
                is Status.Lost -> status.why
                is Status.Refused -> status.why
                else -> "Connecting…"
            },
        )
        Button(onClick = { asking = true }, Modifier.padding(20.dp, 4.dp)) { Labelled(R.drawable.ic_unplug, "Unpair") }
    }
    Heading("About")
    val now = "Roundtable ${BuildConfig.VERSION_NAME}"
    if (Updater.POSSIBLE) Leads("Updates", app.updater.found?.let { "$now. Version ${it.version} is out" } ?: now, { Glyph(R.drawable.ic_download) }) {
        app.updater.open = true
    } else Hint(now)
    Leads("Changelog", "What each version brought", { Glyph(R.drawable.ic_scroll_text) }) { open(CHANGELOG) }

    if (asking) AlertDialog(
        onDismissRequest = { asking = false },
        title = { Text("Unpair from ${computer?.name}?") },
        text = { Text("You will need a new code from the computer to come back. Your conversations stay there.") },
        confirmButton = { TextButton(onClick = { app.forget() }) { Text("Unpair") } },
        dismissButton = { TextButton(onClick = { asking = false }) { Text("Cancel") } },
    )
}

@Composable
private fun ThisPhone(app: App) {
    val activity = LocalActivity.current
    val prefs = app.prefs
    Choice("Theme", prefs.theme, listOf("system" to "As the phone", "dark" to "Dark", "light" to "Light")) {
        prefs.theme = it
        activity?.recreate()
    }
    Dial(
        "Text size",
        prefs.textSize.toFloat(),
        TEXT_SIZES.first.toFloat()..TEXT_SIZES.last.toFloat(),
        5f,
        { "${it.roundToInt()}%" },
    ) {
        prefs.textSize = it.roundToInt()
        activity?.recreate()
    }
    Hint("On top of the size set in Android.")
    Toggle("Tags in the list", prefs.tags, "On each conversation that has some") { prefs.tags = it }
    Toggle("Keep the screen on", prefs.awake, "While a conversation is open") { prefs.awake = it }
    Toggle("Talk over the seats", prefs.talkOver, "In a call, speaking cuts a seat off. Best with a headset. Counts from the next call") {
        prefs.talkOver = it
    }
    NoticesToggles(app)
}

@Composable
private fun You(app: App, settings: AppSettings, put: suspend (String, JSONObject) -> Boolean) {
    val now = settings.app
    val set: suspend (String, Any) -> Boolean = { name, value -> put("set_settings", changes(name, value)) }
    Written(
        app, "app/name", "Your name", now.optString("name"),
        most = 24,
        hint = settings.account,
        under = "What the models call you",
    ) { set("name", it) }
    Written(app, "app/picture", "Your picture", now.optString("picture"), most = 8, under = "An emoji. Empty shows your initials") {
        set("picture", it)
    }
    ColourRow("Your colour", colour(now.optJSONArray("colour"))) { app.launch { set("colour", channels(it)) } }
    Written(
        app, "app/about", "About you", now.optString("about"),
        lines = 4,
        most = 2000,
        under = "Told to every model in every conversation",
    ) { set("about", it) }
}

@Composable
private fun Turns(app: App, settings: AppSettings, put: suspend (String, JSONObject) -> Boolean) {
    val now = settings.app
    val save: suspend (String, Any) -> Boolean = { name, value -> put("set_settings", changes(name, value)) }
    val set = { name: String, value: Any -> app.launch { save(name, value) } }
    val toggle = @Composable { key: String, name: String, under: String -> Toggle(name, now.optBoolean(key), under) { set(key, it) } }

    Heading("For every model")
    Written(
        app, "app/instructions", "Instructions", now.optString("instructions"),
        lines = 4,
        most = 8000,
        hint = "Such as: keep it brief",
        presets = settings.presets.offeredFor("group"),
    ) { save("instructions", it) }
    Written(
        app, "app/reply_language", "Reply language", now.optString("reply_language"),
        hint = "Same as yours",
        under = "Such as Norwegian. Empty: the language you write or speak",
    ) { save("reply_language", it) }

    Heading("Turns")
    Hint("A conversation can choose its own.")
    toggle("until_tagged", "Go on until tagged", "Seats talk on until one tags you")
    Choice("Next to speak", now.optString("next_by"), NEXT_BY, "When a reply tags nobody") { set("next_by", it) }
    toggle("fair_rotation", "Fair rotation", "Two seats cannot tag each other while another waits")
    toggle("whispers", "Whispers", "Seats write to each other alone; you see it")
    toggle("open_notes", "Open notes", "Seats are told that you can read their notes")

    Heading("Time")
    toggle("tell_time", "Date and time", "Told to seats with each reply, but not to characters")

    Heading("Limits")
    Count("Replies after one thing you say", now.optInt("reply_cap"), 1..settings.maxReplyCap) { set("reply_cap", it) }
    val dial = @Composable { key: String, name: String, range: IntRange, step: Int, unit: String ->
        Dial(name, now.optInt(key).toFloat(), range.first.toFloat()..range.last.toFloat(), step.toFloat(), { "${it.roundToInt()}$unit" }) {
            set(key, it.roundToInt())
        }
    }
    dial("max_seats", "Seats in a conversation", 1..settings.maxSeats, 1, "")
    dial("request_timeout_secs", "Give up on a reply after", 10..180, 5, " s")

    Heading("Shown")
    toggle("show_thinking", "Reasoning", "What a seat thought before it answered")
    toggle("show_usage", "Tokens", "What each reply took")
}

/** What a seat is given when it is added to a conversation: its agent's own, or picked for it. */
@Composable
private fun Added(app: App, auto: Auto, settings: AppSettings, put: suspend (String, JSONObject) -> Boolean, voices: () -> Unit) {
    val set = { value: JSONObject -> app.launch { put("set_settings", changes("auto", value)) } }
    val voice = settings.voice
    Heading("When added to a conversation")
    Choice(if (voice) "Name and voice" else "Name", auto.since, RECASTS) { set(recast(it, auto, voice)) }
    if (auto.since != "never") {
        Choice("New names", auto.name, namings(voice, auto.name)) { set(JSONObject().put("name", it)) }
        if (voice) Leads("Voices to pick from", "${settings.voices.count { it !in auto.excluded }} of ${settings.voices.size}", open = voices)
    }
    Toggle("A colour at random", auto.colour, "One unlike the others in the conversation") { set(JSONObject().put("colour", it)) }
}

@Composable
private fun Voices(app: App, auto: Auto, voices: List<String>, put: suspend (String, JSONObject) -> Boolean) {
    // As ticked here, so that two ticks in a row both count.
    var out by remember(auto) { mutableStateOf(auto.excluded.toSet()) }
    Hint("With all of them in use, two seats share one.")
    for (each in voices) Toggle(voiceLabel(each), each !in out) { on ->
        out = if (on) out - each else out + each
        val sent = JSONObject().put("excluded", JSONArray(out.sorted()))
        app.launch { put("set_settings", changes("auto", sent)) }
    }
}

@Composable
private fun KeptList(kind: Kind, items: List<Kept>, open: (String) -> Unit) {
    var sought by rememberSaveable { mutableStateOf("") }
    TextButton(onClick = { open("new") }, Modifier.padding(horizontal = 8.dp)) { Labelled(R.drawable.ic_plus, "Add a ${kind.one}") }
    if (items.size > 8) OutlinedTextField(
        sought,
        { sought = it },
        Modifier.fillMaxWidth().padding(20.dp, 4.dp),
        label = { Text("Search") },
        singleLine = true,
    )
    val found = items.withIndex().filter { (_, it) ->
        (listOf(it.name, it.text) + it.tags).any { text -> text.contains(sought.trim(), ignoreCase = true) }
    }
    if (found.isEmpty()) Hint(if (items.isEmpty()) "There are none yet." else "Nothing found.")
    for ((index, it) in found) {
        val type = PRESET_KINDS.find { (key) -> kind == Kind.Preset && key != "any" && key == it.kind }?.second
        Leads(it.name, (listOfNotNull(type) + it.tags).joinToString(" · ").ifEmpty { it.text }) { open("$index") }
    }
}

/** One preset or snippet, saved as its page is left. The page stays when it could not be. */
@Composable
private fun KeptPage(
    kind: Kind,
    index: Int?,
    item: Kept?,
    above: @Composable () -> Unit,
    put: suspend (String, JSONObject) -> Boolean,
    leave: () -> Unit,
) {
    // As it was when the page was opened: the computer refuses if another is there now.
    val was by rememberSaveable { mutableStateOf(item?.raw?.toString()) }
    var name by rememberSaveable { mutableStateOf(item?.name.orEmpty()) }
    var text by rememberSaveable { mutableStateOf(item?.text.orEmpty()) }
    var tags by rememberSaveable { mutableStateOf(item?.tags.orEmpty().joinToString()) }
    var type by rememberSaveable { mutableStateOf(item?.kind ?: "any") }
    var asking by remember { mutableStateOf(false) }
    var saving by remember { mutableStateOf(false) }
    val app = LocalActivity.current?.application as App

    val had = remember(was) { was?.let(::JSONObject) }
    val now = JSONObject().put("name", name.trim()).put("text", text)
    if (kind == Kind.Preset) now.put("kind", type)
    if (tagsOf(tags).isNotEmpty()) now.put("tags", JSONArray(tagsOf(tags)))
    val untouched = if (had == null) name.isBlank() && text.isBlank()
    else kept(had).run { this.name == name.trim() && this.text == text && this.kind == type && this.tags == tagsOf(tags) }
    val send = { what: String ->
        val args = JSONObject().put("kind", kind.key).put("item", now)
        if (had != null) args.put("index", index).put("was", had)
        saving = true
        app.launch {
            if (put(what, args)) leave()
            saving = false
        }
    }
    val back = { if (untouched) leave() else if (!saving) send("save_kept") }
    BackHandler(onBack = back)

    Page(name.ifBlank { "New ${kind.one}" }, back, above) {
        val box = Modifier.fillMaxWidth().padding(20.dp, 8.dp)
        OutlinedTextField(name, { name = it.take(200) }, box, label = { Text("Name") }, singleLine = true)
        if (kind == Kind.Preset) Choice("Type", type, PRESET_KINDS, "Group is offered for a conversation, Personality for a seat") { type = it }
        OutlinedTextField(
            text,
            { if (it.length <= maxOf(8000, text.length)) text = it },
            box,
            label = { Text(if (kind == Kind.Preset) "Instructions" else "Text") },
            minLines = 6,
            maxLines = 16,
        )
        OutlinedTextField(
            tags,
            { tags = it.take(400) },
            box,
            label = { Text("Tags") },
            supportingText = { Text("Comma between tags") },
            singleLine = true,
        )
        Row(Modifier.padding(horizontal = 8.dp)) {
            if (had == null) TextButton(onClick = leave) { Text("Discard") }
            else TextButton(onClick = { asking = true }) { Labelled(R.drawable.ic_trash, "Delete") }
            if (!untouched && had != null) TextButton(onClick = leave) { Text("Undo changes") }
        }
        Hint("Saved when you go back.")
    }
    if (asking) AlertDialog(
        onDismissRequest = { asking = false },
        title = { Text("Delete ${had?.optString("name")}?") },
        text = { Text(if (app.place.own) "This cannot be undone." else "It is deleted on the computer. This cannot be undone.") },
        confirmButton = {
            TextButton(onClick = {
                asking = false
                send("delete_kept")
            }) { Text("Delete") }
        },
        dismissButton = { TextButton(onClick = { asking = false }) { Text("Cancel") } },
    )
}
