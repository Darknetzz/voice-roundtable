package org.roste.roundtable

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Slider
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import kotlin.math.roundToInt

// The rows settings are made of.

/** A page of settings: its title over its rows. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun Page(title: String, back: () -> Unit, above: @Composable () -> Unit = {}, rows: @Composable ColumnScope.() -> Unit) {
    Column(Modifier.fillMaxSize().imePadding()) {
        TopAppBar(
            title = { Text(title, maxLines = 1, overflow = TextOverflow.Ellipsis) },
            navigationIcon = { BackButton(back) },
        )
        above()
        Column(Modifier.verticalScroll(rememberScrollState()).navigationBarsPadding().padding(bottom = 20.dp), content = rows)
    }
}

@Composable
fun Heading(text: String) = Text(
    text,
    Modifier.padding(start = 20.dp, end = 20.dp, top = 20.dp, bottom = 4.dp),
    color = MaterialTheme.colorScheme.primary,
    style = MaterialTheme.typography.titleSmall,
)

@Composable
fun Weak(text: String, lines: Int = Int.MAX_VALUE) = Text(
    text,
    color = MaterialTheme.colorScheme.onSurfaceVariant,
    style = MaterialTheme.typography.bodyMedium,
    maxLines = lines,
    overflow = TextOverflow.Ellipsis,
)

/** A line of its own between the rows. */
@Composable
fun Hint(text: String) = Box(Modifier.padding(20.dp, 8.dp)) { Weak(text) }

/** A name, what it is now under it, and something before it and at its end. */
@Composable
private fun Setting(
    name: String,
    under: String?,
    modifier: Modifier,
    start: @Composable () -> Unit = {},
    end: @Composable () -> Unit = {},
) {
    Row(
        modifier.fillMaxWidth().heightIn(min = 56.dp).padding(20.dp, 8.dp),
        horizontalArrangement = Arrangement.spacedBy(16.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        start()
        Column(Modifier.weight(1f)) {
            Text(name)
            if (!under.isNullOrEmpty()) Weak(under, lines = 3)
        }
        end()
    }
}

/** A row that opens a page. */
@Composable
fun Leads(name: String, under: String? = null, start: @Composable () -> Unit = {}, open: () -> Unit) =
    Setting(name, under, Modifier.clickable(onClick = open), start) {
        Icon(painterResource(R.drawable.ic_chevron_right), null, tint = MaterialTheme.colorScheme.onSurfaceVariant)
    }

@Composable
fun Toggle(name: String, on: Boolean, under: String? = null, enabled: Boolean = true, set: (Boolean) -> Unit) =
    Setting(name, under, Modifier.toggleable(on, enabled, Role.Switch, onValueChange = set)) { Switch(on, null, enabled = enabled) }

/** One of some values, picked from a list. */
@Composable
fun <T> Choice(name: String, now: T, options: List<Pair<T, String>>, under: String? = null, enabled: Boolean = true, set: (T) -> Unit) {
    var open by remember { mutableStateOf(false) }
    val label = options.find { it.first == now }?.second ?: now.toString()
    Setting(name, listOfNotNull(label, under).joinToString("\n"), Modifier.clickable(enabled) { open = true })
    if (open) AlertDialog(
        onDismissRequest = { open = false },
        title = { Text(name) },
        text = {
            Options(now, options) {
                open = false
                if (it != now) set(it)
            }
        },
        confirmButton = { TextButton(onClick = { open = false }) { Text("Cancel") } },
    )
}

@Composable
fun <T> Options(now: T, options: List<Pair<T, String>>, pick: (T) -> Unit) = LazyColumn {
    items(options) { (value, label) ->
        Row(
            Modifier.fillMaxWidth().heightIn(min = 48.dp).selectable(value == now, role = Role.RadioButton) { pick(value) },
            horizontalArrangement = Arrangement.spacedBy(12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            RadioButton(value == now, null)
            Text(label)
        }
    }
}

/** Asks before something that cannot be taken back. */
@Composable
fun Sure(title: String, text: String, does: String, close: () -> Unit, act: () -> Unit) = AlertDialog(
    onDismissRequest = close,
    title = { Text(title) },
    text = { Text(text) },
    confirmButton = {
        TextButton(onClick = {
            close()
            act()
        }) { Text(does) }
    },
    dismissButton = { TextButton(onClick = close) { Text("Cancel") } },
)

/** On, off, or as the app's settings say, which are `app` now. */
@Composable
fun Follows(name: String, now: Boolean?, app: Boolean, under: String? = null, set: (Boolean?) -> Unit) =
    Choice(name, now, listOf(null to "As in Settings (${if (app) "on" else "off"})", true to "On", false to "Off"), under, set = set)

/** A number, set when it is let go. */
@Composable
fun Dial(name: String, now: Float, range: ClosedFloatingPointRange<Float>, step: Float, show: (Float) -> String, set: (Float) -> Unit) {
    var held by remember(now) { mutableFloatStateOf(now) }
    Column(Modifier.padding(20.dp, 8.dp)) {
        Row {
            Text(name, Modifier.weight(1f))
            Text(show(held), color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        Slider(
            held.coerceIn(range),
            // Not `steps`: it draws a mark for each.
            { held = (range.start + ((it - range.start) / step).roundToInt() * step).coerceIn(range) },
            Modifier.semantics { contentDescription = name },
            valueRange = range,
            onValueChangeFinished = { if (held != now) set(held) },
        )
    }
}

/** A number from too wide a range for a slider, typed. */
@Composable
fun Count(name: String, now: Int, range: IntRange, set: (Int) -> Unit) {
    var typed by remember { mutableStateOf<String?>(null) }
    Setting(name, "$now", Modifier.clickable { typed = "$now" })
    val text = typed ?: return
    val read = text.toIntOrNull()?.takeIf { it in range }
    AlertDialog(
        onDismissRequest = { typed = null },
        title = { Text(name) },
        text = {
            OutlinedTextField(
                text,
                { typed = it.take(6) },
                supportingText = { Text("${range.first} to ${range.last}") },
                isError = read == null,
                singleLine = true,
                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
            )
        },
        confirmButton = {
            TextButton(
                onClick = {
                    typed = null
                    if (read != null && read != now) set(read)
                },
                enabled = read != null,
            ) { Text("Use it") }
        },
        dismissButton = { TextButton(onClick = { typed = null }) { Text("Cancel") } },
    )
}

/**
 * Text that is saved when its box or the page is left, or the app is. What could not be saved is kept
 * under `key` until it can be.
 */
@Composable
fun Written(
    app: App,
    key: String,
    name: String,
    value: String,
    lines: Int = 1,
    most: Int = 200,
    hint: String = "",
    enabled: Boolean = true,
    under: String? = null,
    presets: List<Kept> = emptyList(),
    /** Gives one at random, for the dice beside it. */
    pick: (() -> String?)? = null,
    save: suspend (String) -> Boolean,
) {
    // Of the place it is drawn in: it may be left for the other as this is saved.
    val unsaved = remember { app.place.unsaved }
    var typed by remember(key) { mutableStateOf(unsaved[key] ?: value) }
    var had by remember(key) { mutableStateOf(value) }
    var sent by remember(key) { mutableStateOf<String?>(null) }
    var picking by remember { mutableStateOf(false) }
    // Changed on the computer, or by it: a name may come back otherwise than it was typed.
    LaunchedEffect(key, value) {
        if (typed == had || typed == sent) typed = value
        had = value
        sent = null
    }
    val put by rememberUpdatedState { text: String ->
        if (enabled && text != had && text != sent) {
            sent = text
            unsaved[key] = text
            app.launch { if (save(text)) unsaved.remove(key, text) else if (sent == text) sent = null }
        }
    }
    DisposableEffect(key) { onDispose { put(typed) } }
    LifecycleEventEffect(Lifecycle.Event.ON_STOP) { put(typed) }
    Column(Modifier.padding(20.dp, 8.dp)) {
        OutlinedTextField(
            typed,
            // Longer text from the computer can be made shorter, not longer.
            { if (it.length <= maxOf(most, typed.length)) typed = it },
            Modifier.fillMaxWidth().onFocusChanged { if (!it.isFocused) put(typed) },
            enabled = enabled,
            label = { Text(name) },
            placeholder = { if (hint.isNotEmpty()) Text(hint) },
            trailingIcon = pick?.takeIf { enabled }?.let { roll ->
                {
                    Dice("$name at random") {
                        roll()?.let {
                            typed = it
                            put(it)
                        }
                    }
                }
            },
            supportingText = under?.let { { Text(it) } },
            singleLine = lines == 1,
            minLines = lines,
            maxLines = if (lines == 1) 1 else 14,
        )
        if (presets.isNotEmpty()) TextButton(onClick = { picking = true }) { Labelled(R.drawable.ic_plus, "Add a preset") }
    }
    if (picking) PresetPick(presets, { picking = false }) {
        typed = withPreset(typed, it)
        put(typed)
    }
}

@Composable
private fun Dice(what: String, roll: () -> Unit) =
    IconButton(onClick = roll) { Icon(painterResource(R.drawable.ic_dices), what) }

@Composable
private fun PresetPick(presets: List<Kept>, close: () -> Unit, add: (String) -> Unit) = AlertDialog(
    onDismissRequest = close,
    title = { Text("Add a preset") },
    text = {
        LazyColumn {
            items(presets) {
                Column(
                    Modifier.fillMaxWidth().clickable {
                        close()
                        add(it.text)
                    }.padding(vertical = 8.dp),
                ) {
                    Text(it.name)
                    Weak(it.text, lines = 2)
                }
            }
        }
    },
    confirmButton = { TextButton(onClick = close) { Text("Cancel") } },
)

private val COLOURS = listOf(
    0xF28B82, 0xFF8A65, 0xFFB74D, 0xFFD54F, 0xDCE775, 0xAED581, 0x81C784, 0x4DB6AC, 0x4DD0E1, 0x4FC3F7,
    0x64AAFF, 0x7986CB, 0x9575CD, 0xBA68C8, 0xF06292, 0xF48FB1, 0xD7A98C, 0xB0BEC5,
)

private fun hex(rgb: Int) = rgb.toString(16).uppercase().padStart(6, '0')

@Composable
fun ColourRow(name: String, now: Int?, set: (Int) -> Unit) {
    var open by remember { mutableStateOf(false) }
    Setting(name, null, Modifier.clickable { open = true }) { Swatch(now) }
    if (open) ColourPick(name, now, { open = false }, set)
}

@Composable
private fun ColourPick(name: String, now: Int?, close: () -> Unit, set: (Int) -> Unit) {
    var typed by remember { mutableStateOf(hex(now ?: 0)) }
    val read = hexColour(typed)
    AlertDialog(
        onDismissRequest = close,
        title = { Text(name) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(16.dp)) {
                FlowRow {
                    for (each in COLOURS) Box(
                        Modifier.size(48.dp).clickable(role = Role.RadioButton) { typed = hex(each) }.semantics {
                            contentDescription = "#${hex(each)}"
                            selected = each == read
                        },
                        Alignment.Center,
                    ) { Swatch(each, each == read) }
                }
                OutlinedTextField(
                    typed,
                    { typed = it.take(7) },
                    label = { Text("Or as a number") },
                    leadingIcon = { Swatch(read) },
                    trailingIcon = { Dice("A colour at random") { typed = hex(randomColour()) } },
                    isError = read == null,
                    singleLine = true,
                )
            }
        },
        confirmButton = {
            TextButton(
                onClick = {
                    close()
                    if (read != null && read != now) set(read)
                },
                enabled = read != null,
            ) { Text("Use it") }
        },
        dismissButton = { TextButton(onClick = close) { Text("Cancel") } },
    )
}

@Composable
private fun Swatch(rgb: Int?, ringed: Boolean = false) {
    val own = rgb?.let { Color(0xFF000000 or it.toLong()) } ?: Color.Transparent
    val ring = if (ringed) MaterialTheme.colorScheme.onSurface else MaterialTheme.colorScheme.outlineVariant
    Box(Modifier.size(32.dp).background(own, CircleShape).border(if (ringed) 3.dp else 1.dp, ring, CircleShape))
}
