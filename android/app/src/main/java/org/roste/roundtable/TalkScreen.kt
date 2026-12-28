package org.roste.roundtable

import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.text.InlineTextContent
import androidx.compose.foundation.text.appendInlineContent
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Checkbox
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SmallFloatingActionButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.Placeholder
import androidx.compose.ui.text.PlaceholderVerticalAlign
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import androidx.core.net.toUri
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import org.json.JSONObject

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun TalkScreen(app: App, opened: Opened, status: Status, doing: Doing) {
    val table by app.connection.table.collectAsStateWithLifecycle()
    var renaming by remember { mutableStateOf(false) }
    var adding by remember { mutableStateOf(false) }
    var settings by rememberSaveable(opened.number) { mutableStateOf(false) }
    // The seat whose page they open at, when its name was touched.
    var about by rememberSaveable(opened.number) { mutableStateOf<String?>(null) }
    // Kept while they are open.
    val list = rememberSaveable(opened.number, saver = LazyListState.Saver) { LazyListState() }
    var ending by remember { mutableStateOf(false) }
    val call = rememberCalling(doing)
    val export = rememberExport(app, doing)
    // The call is in the conversation on screen: leaving that ends it.
    val back = { if (table.callHere) ending = true else app.connection.leave() }
    BackHandler(onBack = back)
    val listed = table.history.find { it.id == table.current }
    val title = listed?.title ?: if (opened.ready) "New conversation" else ""
    LaunchedEffect(listed?.changed, opened.ready) { if (opened.ready) listed?.let(app.place::saw) }

    val view = LocalView.current
    val awake = app.prefs.awake
    DisposableEffect(view, awake) {
        view.keepScreenOn = awake
        onDispose { view.keepScreenOn = false }
    }
    if (settings) return TalkSettingsScreen(app, opened, table, status, doing, about) {
        settings = false
        about = null
    }
    val people = remember(table.cast, table.absent) {
        People(table.absent + table.cast) {
            about = it
            settings = true
        }
    }

    Column(Modifier.fillMaxSize().imePadding()) {
        TopAppBar(
            navigationIcon = { BackButton(back) },
            title = {
                Column(Modifier.fillMaxWidth().clickable(opened.ready, "Conversation settings") { settings = true }) {
                    Text(title, maxLines = 1, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.titleMedium.tight)
                    Cast(table.cast)
                }
            },
            actions = {
                if (opened.ready && !table.live && table.cast.isNotEmpty() && (status as? Status.On)?.calls == true) IconButton(onClick = call) {
                    Icon(painterResource(R.drawable.ic_phone), "Start a call")
                }
                if (table.busy) IconButton(onClick = { doing { ask("cut") } }) {
                    Icon(painterResource(R.drawable.ic_octagon_x), "Cut off", tint = MaterialTheme.colorScheme.error)
                }
                if (opened.ready) More { close ->
                    DropdownMenuItem({ Text("Add a seat") }, {
                        close()
                        adding = true
                    }, leadingIcon = { Glyph(R.drawable.ic_user_plus) })
                    if (listed != null) DropdownMenuItem({ Text("Rename") }, {
                        close()
                        renaming = true
                    }, leadingIcon = { Glyph(R.drawable.ic_pencil) })
                    if (listed != null) ExportItems(listed.id, close, export)
                    DropdownMenuItem({ Text("Conversation settings") }, {
                        close()
                        settings = true
                    }, leadingIcon = { Glyph(R.drawable.ic_settings) })
                }
            },
        )
        Connected(app, status)
        CallBar(app, table, doing, call)
        if (opened.ready) CompositionLocalProvider(LocalPeople provides people) {
            Talk(app, opened, table, status, doing, list) { adding = true }
        }
        else Box(Modifier.fillMaxSize(), Alignment.Center) { CircularProgressIndicator() }
    }

    if (ending) AlertDialog(
        onDismissRequest = { ending = false },
        title = { Text("End the call?") },
        text = { Text("Leaving this conversation ends its call. It goes on while you use other apps or the screen is off.") },
        confirmButton = {
            TextButton(onClick = {
                ending = false
                app.connection.leave()
            }) { Text("End call") }
        },
        dismissButton = { TextButton(onClick = { ending = false }) { Text("Stay") } },
    )
    if (renaming && listed != null) Rename(listed.title, { renaming = false }) { name ->
        doing { ask("rename", JSONObject().put("id", listed.id).put("title", name)) }
    }
    if (adding) AddSeats(app, table, { adding = false }) { names ->
        // Each is asked for at once, not after the other's answer: this conversation may be left meanwhile.
        for (name in names) doing { ask("add_seat", JSONObject().put("name", name)) }
    }
}

/** Who is at the table, on one line under the title: each by icon and name, in their colour. */
@Composable
private fun Cast(cast: List<Named>) {
    val size = 18
    val side = with(LocalDensity.current) { size.dp.toSp() }
    val names = buildAnnotatedString {
        cast.forEachIndexed { index, seat ->
            if (index > 0) append(", ")
            appendInlineContent("$index", " ")
            append(" ")
            withStyle(SpanStyle(seatColour(seat.colour), fontWeight = FontWeight.Medium)) { append(seat.name) }
        }
    }
    val badges = cast.withIndex().associate { (index, seat) ->
        "$index" to InlineTextContent(Placeholder(side, side, PlaceholderVerticalAlign.TextCenter)) { Badge(seat, size) }
    }
    Text(
        names,
        maxLines = 1,
        overflow = TextOverflow.Ellipsis,
        inlineContent = badges,
        style = MaterialTheme.typography.bodySmall.tight,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
    )
}

@Composable
private fun Talk(app: App, opened: Opened, table: Table, status: Status, doing: Doing, list: LazyListState, add: () -> Unit) {
    // What is typed stays with its conversation, whichever screen is on.
    val place = table.current ?: -opened.number.toLong()
    var draft by remember(opened.number) { mutableStateOf(app.place.drafts[place] ?: Draft()) }
    val write = { new: Draft ->
        draft = new
        app.place.drafts[place] = new
    }
    val context = LocalContext.current
    LaunchedEffect(opened.number, app.placing) {
        val (shared, after) = app.placing ?: return@LaunchedEffect
        // The one before this may still be drawn once more.
        if (opened.number <= after) return@LaunchedEffect
        app.placing = null
        val text = joined(draft.text.text, shared.text)
        write(draft.copy(text = TextFieldValue(text, TextRange(text.length))))
        if (shared.files.isNotEmpty()) doing {
            for (file in shared.files) {
                val (name, bytes) = readPicked(context, file.toUri())
                attach(name, bytes)
            }
        }
    }
    val scope = rememberCoroutineScope()
    val colours = table.tags.mapValues { (_, colour) ->
        if (colour == null) MaterialTheme.colorScheme.onSurface else seatColour(colour)
    }
    // Kept here: a line that new ones push off the screen is gone, and what it shows with it.
    var selecting by remember(opened.number) { mutableStateOf<Line?>(null) }
    selecting?.let { SelectText(it, colours) { selecting = null } }
    // Times are written anew now and then without the lines changing.
    var now by remember { mutableLongStateOf(System.currentTimeMillis()) }
    LaunchedEffect(Unit) {
        while (true) {
            delay(30_000)
            now = System.currentTimeMillis()
        }
    }
    // The list is upside down, so its start is the end of the talk: it is followed while in view.
    val atEnd by remember { derivedStateOf { list.firstVisibleItemIndex == 0 } }
    var had by remember(opened.number) { mutableIntStateOf(table.lines.size) }
    LaunchedEffect(table.lines.size) {
        val new = table.lines.size - had
        had = table.lines.size
        if (new > 0 && (list.firstVisibleItemIndex <= new || table.lines.last().kind == "me")) list.animateScrollToItem(0)
    }

    Column(Modifier.fillMaxSize()) {
        Box(Modifier.weight(1f).fillMaxWidth()) {
            LazyColumn(
                Modifier.fillMaxSize(),
                state = list,
                reverseLayout = true,
                contentPadding = PaddingValues(12.dp),
                verticalArrangement = Arrangement.spacedBy(10.dp, Alignment.Bottom),
            ) {
                items(table.lines.indices.reversed().toList(), key = { it }) { index ->
                    val line = table.lines[index]
                    LineView(app, table.current, line, table.edition, table.picture, colours, now, (status as? Status.On)?.tasks == true) { act ->
                        when (act) {
                            is Act.Ask -> doing { ask(act.what, JSONObject().put("index", index).put("edition", table.edition)) }
                            Act.Select -> selecting = line
                            is Act.React -> doing {
                                ask("react", JSONObject().put("index", index).put("edition", act.edition).put("emoji", act.emoji))
                            }
                            is Act.Reply -> line.who?.let { (name, tag) ->
                                val text = (if (act.alone) "" else "@$tag ") + draft.text.text
                                val to = if (act.alone) setOf(name) else emptySet()
                                write(Draft(TextFieldValue(text, TextRange(text.length)), to))
                            }
                        }
                    }
                }
                if (table.lines.isEmpty()) item { Empty(table, status, add) }
            }
            if (!atEnd) SmallFloatingActionButton(
                onClick = { scope.launch { list.animateScrollToItem(0) } },
                modifier = Modifier.align(Alignment.BottomEnd).padding(12.dp),
            ) { Icon(painterResource(R.drawable.ic_chevron_down), "To the end") }
        }
        Working(table, status is Status.On)
        Composer(table, draft, write, status is Status.On, doing, Modifier.navigationBarsPadding(), rememberNoticesAsked(app))
    }
}

/** Who is thinking or speaking now, over the message box. */
@Composable
private fun Working(table: Table, connected: Boolean) {
    // Without a connection it is not known whether they still are.
    AnimatedVisibility(table.busy && connected) {
        // As it was while it goes away: the state is of nobody by then.
        val shown = remember { mutableStateOf(table) }
        if (table.busy) shown.value = table
        val (text, seat) = shown.value.let { now -> now.status to now.cast.find { it.name == now.holder } }
        val colour = seatColour(seat?.colour)
        val open = seat?.let { LocalPeople.current?.opener(it.name) }
        Column(
            Modifier.fillMaxWidth().background(colour.copy(alpha = 0.14f))
                .then(if (open != null) Modifier.clickable(onClickLabel = "Settings of ${seat.name}", onClick = open) else Modifier),
        ) {
            LinearProgressIndicator(Modifier.fillMaxWidth().height(3.dp), color = colour, trackColor = Color.Transparent)
            Row(
                Modifier.padding(16.dp, 8.dp).semantics { liveRegion = LiveRegionMode.Polite },
                horizontalArrangement = Arrangement.spacedBy(12.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                if (seat != null) Badge(seat, 28)
                Text(
                    text,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    style = MaterialTheme.typography.titleSmall,
                    color = colour,
                )
            }
        }
    }
}

@Composable
private fun Empty(table: Table, status: Status, add: () -> Unit) {
    Column(Modifier.fillMaxWidth().padding(20.dp), horizontalAlignment = Alignment.CenterHorizontally) {
        Text(
            if (table.cast.isEmpty()) "Nobody is here yet." else "Say something to start.",
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        if (!table.full && status is Status.On) TextButton(onClick = add) { Labelled(R.drawable.ic_user_plus, "Add a seat") }
    }
}

/** Picks who joins, several at once: `add` gets their names in the order they were picked. */
@Composable
fun AddSeats(app: App, table: Table, close: () -> Unit, add: (List<String>) -> Unit) {
    // Those who left come back as they were.
    val offers = table.absent + table.templates.filter { t -> table.absent.none { it.name == t.name } }
    var ticked by remember { mutableStateOf(emptyList<String>()) }
    // One may be gone since it was ticked.
    val picked = ticked.filter { name -> offers.any { it.name == name } }
    val some = !table.full && offers.isNotEmpty()
    AlertDialog(
        onDismissRequest = close,
        title = { Text("Add seats") },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState())) {
                when {
                    table.full -> Text("This conversation has as many seats as it may.")
                    offers.isEmpty() -> Text(
                        if (app.place.own) "There are no agents to add. Make one under Settings, Servers."
                        else "There are no agents to add. Make one on the computer, under Settings, Agents.",
                    )
                    else -> for (seat in offers) {
                        val on = seat.name in picked
                        Row(
                            Modifier.fillMaxWidth().heightIn(min = 48.dp).toggleable(on, role = Role.Checkbox) {
                                ticked = if (it) picked + seat.name else picked - seat.name
                            },
                            horizontalArrangement = Arrangement.spacedBy(12.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Checkbox(on, null)
                            Badge(seat, 32)
                            Text(seat.name)
                        }
                    }
                }
            }
        },
        confirmButton = {
            if (some) TextButton(onClick = {
                close()
                add(picked)
            }, enabled = picked.isNotEmpty()) { Text(if (picked.size > 1) "Add ${picked.size}" else "Add") }
            else TextButton(onClick = close) { Text("Close") }
        },
        dismissButton = { if (some) TextButton(onClick = close) { Text("Cancel") } },
    )
}
