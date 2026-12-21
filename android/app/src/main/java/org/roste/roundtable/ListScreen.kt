package org.roste.roundtable

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FloatingActionButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TextField
import androidx.compose.material3.TextFieldDefaults
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import kotlinx.coroutines.delay
import org.json.JSONArray
import org.json.JSONObject

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ListScreen(
    app: App,
    status: Status,
    nearby: Boolean,
    askNearby: () -> Unit,
    doing: Doing,
    settings: () -> Unit,
) {
    val table by app.connection.table.collectAsStateWithLifecycle()
    var archived by rememberSaveable { mutableStateOf(false) }
    var typed by rememberSaveable { mutableStateOf<String?>(null) }
    // What the computer found in the messages: titles are looked through here.
    var found by remember { mutableStateOf<Map<Long, String?>>(emptyMap()) }
    val sought = typed?.trim().orEmpty()
    LaunchedEffect(sought) {
        found = emptyMap()
        if (sought.length < 2) return@LaunchedEffect
        delay(300)
        val hits = runCatching { app.connection.ask("search", JSONObject().put("typed", sought)) }.getOrNull()
        found = (hits as? JSONArray).objects().associate { it.getLong("id") to it.text("snippet") }
    }
    val shown = remember(table.history, archived, sought, found) {
        table.history.filter {
            if (sought.isEmpty()) it.archived == archived else it.title.contains(sought, ignoreCase = true) || it.id in found
        }
    }
    val below = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
    Box(Modifier.fillMaxSize()) {
        Column(Modifier.fillMaxSize()) {
            if (typed == null) TopAppBar(
                title = { Text(if (archived) "Archived" else "Conversations") },
                navigationIcon = { if (archived) BackButton { archived = false } },
                actions = {
                    IconButton(onClick = { typed = "" }) { Icon(painterResource(R.drawable.ic_search), "Search") }
                    More { close ->
                        DropdownMenuItem({ Text(if (archived) "Conversations" else "Archived") }, {
                            close()
                            archived = !archived
                        }, leadingIcon = { Glyph(if (archived) R.drawable.ic_messages_square else R.drawable.ic_archive) })
                        DropdownMenuItem({ Text("Settings") }, {
                            close()
                            settings()
                        }, leadingIcon = { Glyph(R.drawable.ic_settings) })
                    }
                },
            ) else SearchBar(typed.orEmpty(), { typed = it }) { typed = null }
            Connected(app, status)
            if (!nearby) Box(Modifier.padding(16.dp, 8.dp)) { NearbyNote(askNearby) }
            LazyColumn(Modifier.weight(1f), contentPadding = PaddingValues(bottom = below + 88.dp)) {
                items(shown, key = { it.id }) { Entry(app, it, found[it.id], doing) }
                if (shown.isEmpty()) item {
                    val none = when {
                        sought.isNotEmpty() -> "Nothing found."
                        status !is Status.On -> ""
                        archived -> "Nothing is archived."
                        else -> "No conversations yet."
                    }
                    Text(none, Modifier.padding(20.dp), color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
        }
        if (status is Status.On && typed == null && !archived) FloatingActionButton(
            onClick = { doing { new() } },
            modifier = Modifier.align(Alignment.BottomEnd).padding(end = 20.dp, bottom = below + 20.dp),
        ) { Icon(painterResource(R.drawable.ic_plus), "New conversation") }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun SearchBar(typed: String, change: (String) -> Unit, close: () -> Unit) {
    val focus = remember { FocusRequester() }
    LaunchedEffect(Unit) { focus.requestFocus() }
    BackHandler(onBack = close)
    TopAppBar(
        navigationIcon = { BackButton(close) },
        title = {
            TextField(
                typed,
                change,
                Modifier.fillMaxWidth().focusRequester(focus),
                placeholder = { Text("Search conversations") },
                singleLine = true,
                colors = TextFieldDefaults.colors(
                    focusedContainerColor = Color.Transparent,
                    unfocusedContainerColor = Color.Transparent,
                    focusedIndicatorColor = Color.Transparent,
                    unfocusedIndicatorColor = Color.Transparent,
                ),
            )
        },
    )
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun Entry(app: App, it: Listed, snippet: String?, doing: Doing) {
    var menu by remember { mutableStateOf(false) }
    var renaming by remember { mutableStateOf(false) }
    val weak = MaterialTheme.colorScheme.onSurfaceVariant
    val unread = app.isUnread(it)
    Box {
        Row(
            Modifier.fillMaxWidth()
                .combinedClickable(onLongClick = { menu = true }, onClick = { doing { open(it.id) } })
                .padding(16.dp, 10.dp),
            horizontalArrangement = Arrangement.spacedBy(12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Seats(it.cast)
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                    Text(
                        it.title,
                        Modifier.weight(1f),
                        fontWeight = if (unread) FontWeight.Bold else FontWeight.Medium,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    if (it.calling) Icon(painterResource(R.drawable.ic_phone), "In a call", Modifier.size(14.dp))
                    if (it.working) CircularProgressIndicator(Modifier.size(12.dp), strokeWidth = 1.5.dp)
                    Text(it.ago, color = weak, style = MaterialTheme.typography.bodySmall)
                }
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                    val last = it.last?.let { (who, text) -> "${who.name}: ${text.replace('\n', ' ')}" }
                    Text(
                        snippet ?: last.orEmpty(),
                        Modifier.weight(1f),
                        color = weak,
                        style = MaterialTheme.typography.bodyMedium,
                        maxLines = if (snippet != null) 2 else 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    if (unread) Box(Modifier.size(8.dp).background(MaterialTheme.colorScheme.primary, CircleShape))
                }
            }
        }
        DropdownMenu(menu, { menu = false }) {
            DropdownMenuItem({ Text("Rename") }, {
                menu = false
                renaming = true
            }, leadingIcon = { Glyph(R.drawable.ic_pencil) })
            DropdownMenuItem({ Text("New with the same seats") }, {
                menu = false
                doing { newLike(it.id) }
            }, leadingIcon = { Glyph(R.drawable.ic_copy_plus) })
            DropdownMenuItem({ Text(if (it.archived) "Take out of the archive" else "Archive") }, {
                menu = false
                doing { ask("archive", JSONObject().put("id", it.id).put("archived", !it.archived)) }
            }, leadingIcon = { Glyph(if (it.archived) R.drawable.ic_archive_arrow_up else R.drawable.ic_archive) })
        }
    }
    if (renaming) Rename(it.title, { renaming = false }) { title ->
        doing { ask("rename", JSONObject().put("id", it.id).put("title", title)) }
    }
}

@Composable
fun Rename(title: String, close: () -> Unit, rename: (String) -> Unit) {
    var typed by rememberSaveable { mutableStateOf(title) }
    AlertDialog(
        onDismissRequest = close,
        title = { Text("Rename") },
        text = { OutlinedTextField(typed, { typed = it }, singleLine = true) },
        confirmButton = {
            TextButton(
                onClick = {
                    close()
                    rename(typed.trim())
                },
                enabled = typed.isNotBlank(),
            ) { Text("Rename") }
        },
        dismissButton = { TextButton(onClick = close) { Text("Cancel") } },
    )
}

/** Who took part: up to three. */
@Composable
private fun Seats(cast: List<Named>) {
    Box(Modifier.size(44.dp)) {
        if (cast.isEmpty()) {
            Icon(painterResource(R.drawable.ic_users), null, Modifier.align(Alignment.Center), MaterialTheme.colorScheme.outline)
        }
        val few = cast.take(3)
        few.forEachIndexed { index, seat ->
            val place = when (few.size) {
                1 -> Alignment.Center
                2 -> if (index == 0) Alignment.TopStart else Alignment.BottomEnd
                else -> listOf(Alignment.TopCenter, Alignment.BottomStart, Alignment.BottomEnd)[index]
            }
            Badge(seat, if (few.size == 1) 38 else 24, Modifier.align(place))
        }
    }
}

/** Up to two capitals: "Ada Lovelace" is AL. */
fun initials(name: String) = name.split(Regex("\\s+")).mapNotNull { it.firstOrNull() }.take(2).joinToString("").uppercase()

/** A seat by its icon, or by its initials where it has none this app knows. */
@Composable
fun Badge(seat: Named, size: Int, modifier: Modifier = Modifier) {
    val colour = seatColour(seat.colour)
    Box(modifier.size(size.dp).background(colour.copy(alpha = 0.22f), CircleShape), Alignment.Center) {
        val icon = seatIcon(seat.icon)
        val type = MaterialTheme.typography
        if (icon != null) Icon(icon, null, Modifier.size((size * 0.6f).dp), colour)
        else Text(
            initials(seat.name),
            color = colour,
            style = if (size > 30) type.titleSmall else type.labelSmall,
            fontWeight = FontWeight.Bold,
            maxLines = 1,
        )
    }
}

/** The menu behind the three dots. */
@Composable
fun More(items: @Composable (close: () -> Unit) -> Unit) {
    var open by remember { mutableStateOf(false) }
    Box {
        IconButton(onClick = { open = true }) { Icon(painterResource(R.drawable.ic_ellipsis_vertical), "More") }
        DropdownMenu(open, { open = false }) { items { open = false } }
    }
}
