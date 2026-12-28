package org.roste.roundtable

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.Checkbox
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
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.TextFieldValue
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
    settings: (page: String) -> Unit,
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
    val tags = remember(table.history) { tagsOf(table.history) }
    val folders = remember(table.history) { foldered(table.history).first.map { it.first } }
    var filtering by rememberSaveable { mutableStateOf(false) }
    var picked by rememberSaveable { mutableStateOf(listOf<String>()) }
    // One no conversation has any more is let go.
    val narrowed = picked.filter { one -> tags.any { it.equals(one, ignoreCase = true) } }
    val shown = remember(table.history, archived, sought, found, narrowed) {
        table.history.filter {
            it.hasTags(narrowed) &&
                if (sought.isEmpty()) it.archived == archived else it.title.contains(sought, ignoreCase = true) || it.id in found
        }
    }
    // Searched, narrowed or archived, the list is without its folders, as in the window.
    val grouped = sought.isEmpty() && !archived && narrowed.isEmpty()
    val pinned = if (grouped) shown.filter { it.pinned == true } else emptyList()
    val (filed, loose) = remember(shown, grouped) {
        if (!grouped) return@remember emptyList<Pair<String, List<Listed>>>() to shown
        // A folder stays though all in it are pinned, as in the window.
        val (all, others) = foldered(shown)
        all.map { (name, inside) -> name to inside.filter { it.pinned != true } } to others.filter { it.pinned != true }
    }
    val open = { what: suspend Connection.() -> Unit -> doing { app.openFor(what) } }
    val export = rememberExport(app, doing)
    val below = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
    Box(Modifier.fillMaxSize()) {
        Column(Modifier.fillMaxSize()) {
            if (typed == null) TopAppBar(
                title = { if (archived) Text("Archived") else Places(app) },
                navigationIcon = { if (archived) BackButton { archived = false } },
                actions = {
                    IconButton(onClick = { typed = "" }) { Icon(painterResource(R.drawable.ic_search), "Search") }
                    IconButton(onClick = { settings(MAIN) }) { Icon(painterResource(R.drawable.ic_settings), "Settings") }
                    More { close ->
                        DropdownMenuItem({ Text(if (archived) "Conversations" else "Archived") }, {
                            close()
                            archived = !archived
                        }, leadingIcon = { Glyph(if (archived) R.drawable.ic_messages_square else R.drawable.ic_archive) })
                        if (tags.isNotEmpty()) DropdownMenuItem({ Text("Filter by tag") }, {
                            close()
                            filtering = true
                        }, leadingIcon = { Glyph(R.drawable.ic_tag) })
                    }
                },
            ) else SearchBar(typed.orEmpty(), { typed = it }) { typed = null }
            Connected(app, status)
            app.shared?.let { SharedNote(it) { app.shared = null } }
            UpdateNote(app, Modifier.padding(16.dp, 8.dp))
            if (!nearby && !app.place.own) Box(Modifier.padding(16.dp, 8.dp)) { NearbyNote(askNearby) }
            if (narrowed.isNotEmpty()) FlowRow(
                Modifier.padding(16.dp, 4.dp),
                horizontalArrangement = Arrangement.spacedBy(6.dp),
                verticalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                narrowed.forEach { tag -> TagButton(tag, "Stop filtering by $tag", R.drawable.ic_x) { picked = narrowed - tag } }
            }
            LazyColumn(Modifier.weight(1f), contentPadding = PaddingValues(bottom = below + 88.dp)) {
                if (pinned.isNotEmpty()) {
                    val folded = app.prefs.pinsFolded
                    item(key = "pinned") { Heading(app, "Pinned", R.drawable.ic_pin, pinned, folded, { app.prefs.pinsFolded = !folded }, doing = doing) }
                    if (!folded) items(pinned, key = { it.id }) { Entry(app, it, null, folders, tags, doing, open, export, filed = true) }
                }
                pinnedFirst(filed, app.prefs::isPinned).forEach { (name, inside) ->
                    val folded = app.prefs.isFolded(name)
                    item(key = "folder ${name.lowercase()}") {
                        // With those listed under Pinned.
                        val all = shown.filter { it.folder.equals(name, ignoreCase = true) }
                        FolderHeading(app, name, inside, all, folded, doing)
                    }
                    if (!folded) items(inside, key = { it.id }) { Entry(app, it, null, folders, tags, doing, open, export, filed = true) }
                }
                items(loose, key = { it.id }) { Entry(app, it, found[it.id], folders, tags, doing, open, export) }
                if (shown.isEmpty()) item {
                    val none = when {
                        sought.isNotEmpty() -> "Nothing found."
                        narrowed.isNotEmpty() -> "Nothing here has all of these tags."
                        status !is Status.On -> ""
                        archived -> "Nothing is archived."
                        else -> "No conversations yet."
                    }
                    Text(none, Modifier.padding(20.dp), color = MaterialTheme.colorScheme.onSurfaceVariant)
                    if (app.place.own && table.history.isEmpty() && status is Status.On) First { settings(SERVERS) }
                }
            }
        }
        if (status is Status.On && typed == null && !archived) FloatingActionButton(
            onClick = { open { new() } },
            modifier = Modifier.align(Alignment.BottomEnd).padding(end = 20.dp, bottom = below + 20.dp),
        ) { Icon(painterResource(R.drawable.ic_plus), "New conversation") }
    }
    if (filtering) TagFilter(tags, narrowed, { filtering = false }) { picked = it }
}

/** The title, and which place the conversations are in: a touch goes to the other. */
@Composable
private fun Places(app: App) {
    var open by remember { mutableStateOf(false) }
    val own = app.place.own
    val computer = app.computer
    Box {
        Column(Modifier.clickable(enabled = Native.possible, onClickLabel = "Pick where") { open = true }) {
            Text("Conversations", style = MaterialTheme.typography.titleLarge.tight)
            Row(verticalAlignment = Alignment.CenterVertically) {
                Weak(if (own) "On this phone" else "On ${computer?.name.orEmpty()}", lines = 1)
                if (Native.possible) Glyph(R.drawable.ic_chevron_down, Modifier.padding(start = 4.dp).size(16.dp))
            }
        }
        DropdownMenu(open, { open = false }) {
            val entry = @Composable { name: String, icon: Int, on: Boolean, to: Place ->
                DropdownMenuItem(
                    text = { Text(name) },
                    leadingIcon = { Glyph(icon) },
                    trailingIcon = { if (on) Text("Shown") },
                    onClick = {
                        open = false
                        app.go(to)
                    },
                )
            }
            entry("This phone", R.drawable.ic_smartphone, own, app.phone)
            entry(computer?.name ?: "Pair with a computer", R.drawable.ic_monitor, !own, app.pc)
        }
    }
}

/** What there is to do before the first conversation on this phone. */
@Composable
private fun First(servers: () -> Unit) = Column(
    Modifier.padding(horizontal = 20.dp),
    verticalArrangement = Arrangement.spacedBy(12.dp),
) {
    Text("Seats answer through a server that you add, with a key of your own. Once there is one, start a conversation with +.")
    Button(onClick = servers) { Labelled(R.drawable.ic_server, "Servers") }
}

/** Which tags a conversation must have to be listed: every one picked. */
@Composable
private fun TagFilter(tags: List<String>, picked: List<String>, close: () -> Unit, pick: (List<String>) -> Unit) = AlertDialog(
    onDismissRequest = close,
    title = { Text("Filter by tag") },
    text = {
        LazyColumn {
            items(tags) { tag ->
                val on = picked.any { it.equals(tag, ignoreCase = true) }
                Row(
                    Modifier.fillMaxWidth().heightIn(min = 48.dp).toggleable(on, role = Role.Checkbox) {
                        pick(if (it) picked + tag else picked.filterNot { one -> one.equals(tag, ignoreCase = true) })
                    },
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Checkbox(on, null)
                    Tag(tag)
                }
            }
        }
    },
    confirmButton = { TextButton(onClick = close) { Text("Done") } },
    dismissButton = { if (picked.isNotEmpty()) TextButton(onClick = { pick(emptyList()) }) { Text("Clear") } },
)

/** A folder's heading, with its menu at a long press. */
@Composable
private fun FolderHeading(app: App, name: String, inside: List<Listed>, all: List<Listed>, folded: Boolean, doing: Doing) {
    val pinned = app.prefs.isPinned(name)
    Heading(app, name, R.drawable.ic_folder, inside, folded, { app.prefs.fold(name, !folded) }, doing, all, pinned) { close ->
        DropdownMenuItem({ Text(if (pinned) "Unpin folder" else "Pin folder") }, {
            close()
            app.prefs.pin(name, !pinned)
        }, leadingIcon = { Glyph(if (pinned) R.drawable.ic_pin_off else R.drawable.ic_pin) })
    }
}

/**
 * The heading of a group: a touch folds it or opens it. Folded, it says when something in it is unread or goes on.
 * Its menu, at a long press, has [more] and what is done with [all] in the group.
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun Heading(
    app: App,
    name: String,
    icon: Int,
    inside: List<Listed>,
    folded: Boolean,
    fold: () -> Unit,
    doing: Doing,
    all: List<Listed> = inside,
    pinned: Boolean = false,
    more: @Composable (close: () -> Unit) -> Unit = {},
) = Box {
    var menu by remember { mutableStateOf(false) }
    // Those there were when it was asked: what comes meanwhile is not deleted unseen.
    var deleting by remember { mutableStateOf<List<Listed>?>(null) }
    val weak = MaterialTheme.colorScheme.onSurfaceVariant
    Row(
        Modifier.fillMaxWidth()
            .combinedClickable(
                onClickLabel = if (folded) "Open" else "Fold",
                onLongClickLabel = "Menu",
                onLongClick = { menu = true },
                onClick = fold,
            )
            .heightIn(min = 48.dp)
            .padding(16.dp, 8.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(painterResource(if (folded) R.drawable.ic_chevron_right else R.drawable.ic_chevron_down), null, Modifier.size(18.dp), weak)
        Icon(painterResource(icon), null, Modifier.size(18.dp), weak)
        Text(name, Modifier.weight(1f), fontWeight = FontWeight.Medium, maxLines = 1, overflow = TextOverflow.Ellipsis)
        if (pinned) Icon(painterResource(R.drawable.ic_pin), "Pinned", Modifier.size(14.dp), weak)
        if (folded) {
            if (inside.any { it.calling }) Icon(painterResource(R.drawable.ic_phone), "In a call", Modifier.size(14.dp))
            if (inside.any { it.working }) CircularProgressIndicator(Modifier.size(12.dp), strokeWidth = 1.5.dp)
            if (inside.any { app.place.isUnread(it) }) Box(Modifier.size(8.dp).background(MaterialTheme.colorScheme.primary, CircleShape))
        }
        Text("${inside.size}", color = weak, style = MaterialTheme.typography.bodySmall)
    }
    DropdownMenu(menu, { menu = false }) {
        more { menu = false }
        DropdownMenuItem({ Text("Archive all (${all.size})") }, {
            menu = false
            doing { all.forEach { ask("archive", JSONObject().put("id", it.id).put("archived", true)) } }
        }, leadingIcon = { Glyph(R.drawable.ic_archive) })
        // Those on the computer are deleted there.
        if (app.place.own) DropdownMenuItem({ Text("Delete all (${all.size})") }, {
            menu = false
            deleting = all
        }, leadingIcon = { Glyph(R.drawable.ic_trash) })
    }
    deleting?.let { gone ->
        Sure(allOf(name, gone), "What was said in them is gone for good.", "Delete", { deleting = null }) {
            doing { gone.forEach { ask("delete", JSONObject().put("id", it.id)) } }
        }
    }
}

/** What is asked before all in a group are deleted. The pinned are named: they are listed apart from their folder. */
internal fun allOf(name: String, all: List<Listed>): String {
    val pins = all.count { it.pinned == true }
    val which = if (all.size == 1) "the one conversation" else "all ${all.size} conversations"
    return "Delete $which in $name${if (pins in 1..<all.size) ", $pins of them pinned" else ""}?"
}

/** A tag, in the colour the window gives it. */
@Composable
private fun Tag(name: String, modifier: Modifier = Modifier) {
    val colour = tagColour(name)
    Text(
        name,
        modifier.background(colour.copy(alpha = 0.2f), CircleShape).padding(8.dp, 1.dp),
        color = lerp(colour, MaterialTheme.colorScheme.onSurface, 0.35f),
        style = MaterialTheme.typography.labelMedium,
        maxLines = 1,
        overflow = TextOverflow.Ellipsis,
    )
}

/** A tag that does something when touched, which `does` says to who cannot see it. */
@Composable
private fun TagButton(name: String, does: String, icon: Int, act: () -> Unit) = Row(
    Modifier.clickable(onClickLabel = does, role = Role.Button, onClick = act).padding(vertical = 8.dp),
    horizontalArrangement = Arrangement.spacedBy(4.dp),
    verticalAlignment = Alignment.CenterVertically,
) {
    Tag(name)
    Glyph(icon, Modifier.size(14.dp))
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
private fun Entry(
    app: App,
    it: Listed,
    snippet: String?,
    folders: List<String>,
    used: List<String>,
    doing: Doing,
    show: (suspend Connection.() -> Unit) -> Unit,
    export: (id: Long, copy: Boolean) -> Unit,
    filed: Boolean = false,
) {
    var menu by remember { mutableStateOf(false) }
    var renaming by remember { mutableStateOf(false) }
    var filing by remember { mutableStateOf(false) }
    var tagging by remember { mutableStateOf(false) }
    var deleting by remember { mutableStateOf(false) }
    val weak = MaterialTheme.colorScheme.onSurfaceVariant
    val unread = app.place.isUnread(it)
    Box {
        Row(
            Modifier.fillMaxWidth()
                .combinedClickable(onLongClick = { menu = true }, onClick = { show { open(it.id) } })
                .padding(if (filed) 32.dp else 16.dp, 10.dp, 16.dp, 10.dp),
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
                if (app.prefs.tags && it.tags.isNotEmpty()) FlowRow(
                    horizontalArrangement = Arrangement.spacedBy(4.dp),
                    verticalArrangement = Arrangement.spacedBy(4.dp),
                ) { it.tags.forEach { tag -> Tag(tag) } }
            }
        }
        DropdownMenu(menu, { menu = false }) {
            DropdownMenuItem({ Text("Rename") }, {
                menu = false
                renaming = true
            }, leadingIcon = { Glyph(R.drawable.ic_pencil) })
            it.pinned?.let { pinned ->
                DropdownMenuItem({ Text(if (pinned) "Unpin" else "Pin") }, {
                    menu = false
                    doing { ask("pin", JSONObject().put("id", it.id).put("pinned", !pinned)) }
                }, leadingIcon = { Glyph(if (pinned) R.drawable.ic_pin_off else R.drawable.ic_pin) })
            }
            DropdownMenuItem({ Text("Folder") }, {
                menu = false
                filing = true
            }, leadingIcon = { Glyph(R.drawable.ic_folder) })
            DropdownMenuItem({ Text("Tags") }, {
                menu = false
                tagging = true
            }, leadingIcon = { Glyph(R.drawable.ic_tag) })
            DropdownMenuItem({ Text("New with the same seats") }, {
                menu = false
                show { newLike(it.id) }
            }, leadingIcon = { Glyph(R.drawable.ic_copy_plus) })
            ExportItems(it.id, { menu = false }, export)
            DropdownMenuItem({ Text(if (it.archived) "Take out of the archive" else "Archive") }, {
                menu = false
                doing { ask("archive", JSONObject().put("id", it.id).put("archived", !it.archived)) }
            }, leadingIcon = { Glyph(if (it.archived) R.drawable.ic_archive_arrow_up else R.drawable.ic_archive) })
            // Those on the computer are deleted there.
            if (app.place.own) DropdownMenuItem({ Text("Delete") }, {
                menu = false
                deleting = true
            }, leadingIcon = { Glyph(R.drawable.ic_trash) })
        }
    }
    if (renaming) Rename(it.title, { renaming = false }) { title ->
        doing { ask("rename", JSONObject().put("id", it.id).put("title", title)) }
    }
    if (deleting) Sure("Delete ${it.title}?", "What was said in it is gone for good.", "Delete", { deleting = false }) {
        doing { ask("delete", JSONObject().put("id", it.id)) }
    }
    if (filing) FolderPick(it.folder, folders, { filing = false }) { folder ->
        // Opened, so that what is put in it is not lost from sight.
        app.prefs.fold(folder, false)
        doing { ask("set_folder", JSONObject().put("id", it.id).put("folder", folder)) }
    }
    if (tagging) TagsBox(it.tags, used, { tagging = false }) { tags ->
        doing { ask("set_tags", JSONObject().put("id", it.id).put("tags", JSONArray(tags))) }
    }
}

/** The folder a conversation is in: one there is, none, or a new one by the name typed. */
@Composable
private fun FolderPick(now: String?, folders: List<String>, close: () -> Unit, pick: (String) -> Unit) {
    var typed by rememberSaveable { mutableStateOf("") }
    val put = { folder: String ->
        close()
        pick(folder)
    }
    AlertDialog(
        onDismissRequest = close,
        title = { Text("Folder") },
        text = {
            Column {
                OutlinedTextField(typed, { typed = it }, label = { Text("New folder") }, singleLine = true)
                if (folders.isNotEmpty()) Options(now.orEmpty(), listOf("" to "No folder") + folders.map { it to it }, put)
            }
        },
        confirmButton = { TextButton(onClick = { put(typed.trim()) }, enabled = typed.isNotBlank()) { Text("Create") } },
        dismissButton = { TextButton(onClick = close) { Text("Cancel") } },
    )
}

/** A conversation's tags, comma between them, with those in use to pick from. */
@Composable
private fun TagsBox(now: List<String>, used: List<String>, close: () -> Unit, save: (List<String>) -> Unit) {
    var typed by rememberSaveable(stateSaver = TextFieldValue.Saver) {
        val text = now.joinToString("") { "$it, " }
        mutableStateOf(TextFieldValue(text, TextRange(text.length)))
    }
    AlertDialog(
        onDismissRequest = close,
        title = { Text("Tags") },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedTextField(typed, { typed = it }, label = { Text("Comma between tags") })
                FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    offered(typed.text, used).take(16).forEach { tag ->
                        TagButton(tag, "Add the tag $tag", R.drawable.ic_plus) {
                            val text = putTag(typed.text, tag, used)
                            typed = TextFieldValue(text, TextRange(text.length))
                        }
                    }
                }
            }
        },
        confirmButton = {
            TextButton(onClick = {
                close()
                save(typedTags(typed.text))
            }) { Text("Save") }
        },
        dismissButton = { TextButton(onClick = close) { Text("Cancel") } },
    )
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
