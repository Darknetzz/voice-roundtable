package org.roste.roundtable

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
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
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.unit.dp
import org.json.JSONArray
import org.json.JSONObject

/** The settings of the conversation on screen, which stays open under them: a call goes on. They open at the page of seat `about`, if any. */
@Composable
fun TalkSettingsScreen(app: App, opened: Opened, table: Table, status: Status, doing: Doing, about: String?, close: () -> Unit) {
    var settings by remember { mutableStateOf<TalkSettings?>(null) }
    var trouble by remember { mutableStateOf<String?>(null) }
    // The seat whose page is open: its place, which stays as it is renamed, and its name.
    var at by rememberSaveable { mutableIntStateOf(-1) }
    var named by rememberSaveable { mutableStateOf("") }
    var wanted by rememberSaveable { mutableStateOf(about) }
    // Its page was opened from the conversation, and leads back there.
    var direct by rememberSaveable { mutableStateOf(false) }
    var changed by remember { mutableIntStateOf(0) }
    val on = status as? Status.On
    val here = on != null && opened.ready

    // Again when somebody comes, goes or is changed, here or on the computer.
    LaunchedEffect(here, changed, table.cast, table.absent) {
        if (!here) return@LaunchedEffect
        try {
            val came = talkSettings(app.connection.ask("talk_settings") as JSONObject)
            settings = came
            // Together with them, so that no other page is seen first.
            wanted?.let { name ->
                wanted = null
                val index = came.seats.indexOfFirst { it.name == name }
                if (index >= 0) {
                    named = name
                    at = index
                    direct = true
                }
            }
            trouble = null
        } catch (e: Refusal) {
            trouble = e.message
        }
    }
    val change: suspend (String, JSONObject) -> Boolean = { what, args ->
        doing.did { ask(what, args) }.also { changed++ }
    }

    val seat = settings?.seats?.getOrNull(at)
    val back = { if (at >= 0 && !direct) at = -1 else close() }
    BackHandler(onBack = back)
    // Gone, or another is in its place.
    LaunchedEffect(settings) { if (settings != null && at >= 0 && seat?.name != named) at = -1 }

    val pages = rememberSaveableStateHolder()
    val key = "talk/${table.current ?: -opened.number}"
    val known = settings
    val place = at
    pages.SaveableStateProvider(place) {
        if (known != null && seat != null) Page(seat.name, back, { Connected(app, status) }) {
            Hint("${seat.plays}\nChanges count in this conversation only.")
            val pick = { randomName(seat.voice, known.seats.map { it.name }, known.names) }
            SeatForm(
                app, "$key/$place", seat, false, known.voices, known.voice, known.presets,
                pick = pick.takeIf { known.names.isNotEmpty() },
            ) { sent ->
                // The name as it is now: it may have been changed since the page was drawn.
                val name = if (at == place) named else seat.name
                doing.did {
                    val now = ask("edit_seat", sent.put("name", name)) as String
                    if (at == place) named = now
                }.also { changed++ }
            }
        } else Page("Conversation settings", back, { Connected(app, status) }) {
            when {
                known != null -> Talk(app, key, table, known, change) { index, name ->
                    named = name
                    at = index
                    direct = false
                }
                on != null && on.settings == null ->
                    Hint("The app on the computer is too old for this. Update Voice Roundtable there.")
                else -> Hint(trouble ?: "Reading them…")
            }
        }
    }
}

@Composable
private fun Talk(
    app: App,
    key: String,
    table: Table,
    settings: TalkSettings,
    change: suspend (String, JSONObject) -> Boolean,
    open: (Int, String) -> Unit,
) {
    var adding by remember { mutableStateOf(false) }
    var leaving by remember { mutableStateOf<String?>(null) }
    val put = { what: String, args: JSONObject -> app.launch { change(what, args) } }
    val named = { name: String -> JSONObject().put("name", name) }
    val mode = { name: String, on: Boolean? -> put("set_mode", named(name).put("on", on ?: JSONObject.NULL)) }

    Heading("Instructions")
    Written(
        app, "$key/brief", "For everyone in this conversation", table.brief,
        lines = 4,
        most = 8000,
        hint = "Such as: this is a debate",
        presets = settings.presets.offeredFor("group"),
    ) { change("set_brief", JSONObject().put("text", it)) }

    Heading("People")
    if (table.cast.isEmpty() && table.absent.isEmpty()) Hint("Nobody is here yet.")
    val page = { name: String ->
        val index = settings.seats.indexOfFirst { it.name == name }
        if (index >= 0) open(index, name)
    }
    val move = { from: Int, to: Int ->
        val names = table.cast.map { it.name }.toMutableList().apply { add(to, removeAt(from)) }
        put("order_seats", JSONObject().put("names", JSONArray(names)))
    }
    table.cast.forEachIndexed { index, each ->
        Person(each, settings.seats.find { it.name == each.name }?.plays, { page(each.name) }) {
            if (table.cast.size > 1) {
                IconButton(onClick = { move(index, index - 1) }, enabled = index > 0) {
                    Icon(painterResource(R.drawable.ic_arrow_up), "Move ${each.name} up")
                }
                IconButton(onClick = { move(index, index + 1) }, enabled = index < table.cast.lastIndex) {
                    Icon(painterResource(R.drawable.ic_arrow_down), "Move ${each.name} down")
                }
            }
            IconButton(onClick = {
                if (table.holder == each.name) leaving = each.name else put("take_out", named(each.name))
            }) { Icon(painterResource(R.drawable.ic_x), "Take ${each.name} out") }
        }
    }
    for (each in table.absent) Person(each, "Left", { page(each.name) }) {
        TextButton(onClick = { put("join", named(each.name)) }, enabled = !table.full) { Labelled(R.drawable.ic_plus, "Bring back") }
    }
    TextButton(onClick = { adding = true }, Modifier.padding(horizontal = 8.dp), enabled = !table.full) {
        if (table.full) Text("The conversation is full") else Labelled(R.drawable.ic_user_plus, "Add a seat")
    }

    if (table.connectors.isNotEmpty()) Heading("Connectors")
    for (each in table.connectors) Toggle(each.name, each.on, each.seats.joinToString().ifEmpty { "Nobody here is let in" }) {
        put("set_connector", named(each.name).put("on", it))
    }

    Heading("How it goes")
    Toggle("Character mode", table.character, "Each seat plays a character in a scene") { mode("character", it) }
    Toggle("Actions", table.actions, "Characters may show what they do, *like this*", table.character) { mode("actions", it) }
    Toggle(
        "Read previous conversations",
        table.past,
        "Seats can search your others and read what was said there in the open",
        !table.character,
    ) { mode("past", it) }
    if (settings.memories) Toggle(
        "Use memories",
        table.memories,
        "Seats know the ones you kept and may propose more",
        !table.character,
    ) { mode("memories", it) }
    val flow = { flow: Flow? ->
        val sent = flow?.let { JSONObject().put("until_tagged", it.untilTagged).put("next_by", it.nextBy) }
        put("set_flow", JSONObject().put("flow", sent ?: JSONObject.NULL))
    }
    Follows("Go on until tagged", table.flow?.untilTagged, settings.flow.untilTagged, "Seats talk on until one tags you") { on ->
        flow(on?.let { Flow(it, (table.flow ?: settings.flow).nextBy) })
    }
    // Its own only together with the one above.
    table.flow?.let { now -> Choice("Next to speak", now.nextBy, NEXT_BY) { flow(now.copy(nextBy = it)) } }
    Follows("Fair rotation", table.fair, settings.fair, "Two seats cannot tag each other while another waits") { mode("fair", it) }
    Follows("Whispers", table.whispers, settings.whispers, "Seats write to each other alone; you see it") { mode("whispers", it) }
    Follows("Open notes", table.openNotes, settings.openNotes, "Seats are told that you can read their notes") { mode("open_notes", it) }
    Follows("Space after a tag", table.tagSpace, settings.tagSpace, "When you pick one in the message box") { mode("tag_space", it) }

    if (adding) AddSeats(app, table, { adding = false }) { names -> for (name in names) put("add_seat", named(name)) }
    leaving?.let { name ->
        AlertDialog(
            onDismissRequest = { leaving = null },
            title = { Text("Take $name out?") },
            text = { Text("$name is answering now, and will be cut off.") },
            confirmButton = {
                TextButton(onClick = {
                    leaving = null
                    put("take_out", named(name))
                }) { Text("Take out") }
            },
            dismissButton = { TextButton(onClick = { leaving = null }) { Text("Cancel") } },
        )
    }
}

@Composable
private fun Person(seat: Named, under: String?, open: () -> Unit, end: @Composable () -> Unit) {
    Row(
        Modifier.fillMaxWidth().clickable(onClickLabel = "Settings of ${seat.name}", onClick = open)
            .padding(start = 20.dp, end = 8.dp, top = 6.dp, bottom = 6.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Badge(seat, 36)
        Column(Modifier.weight(1f)) {
            Text(seat.name, color = seatColour(seat.colour))
            if (!under.isNullOrEmpty()) Weak(under, lines = 2)
        }
        end()
    }
}
