package org.roste.roundtable

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import org.json.JSONObject
import kotlin.math.roundToInt

/** What can be set of a seat in a conversation, or of an `agent` in the settings. `key` names it among what is unsaved. */
@Composable
fun SeatForm(
    app: App,
    key: String,
    seat: SeatSettings,
    agent: Boolean,
    voices: List<String>,
    voice: Boolean,
    presets: List<Kept>,
    /** Gives a name at random. */
    pick: (() -> String?)? = null,
    save: suspend (JSONObject) -> Boolean,
) {
    val put = { name: String, value: Any -> app.launch { save(changes(name, value)) } }
    if (agent) Toggle("Offered under Add a seat", seat.enabled) { put("enabled", it) }
    Written(
        app, "$key/name", "Name", seat.name,
        most = 24,
        enabled = !seat.fixed,
        under = if (seat.fixed) "It has spoken or been spoken to, so its name stays." else null,
        pick = pick,
    ) { save(changes("name", it)) }
    ColourRow("Colour", seat.colour) { put("colour", channels(it)) }

    Heading("Model")
    ModelRow(app, seat, agent) { put("model", it) }
    // A level it was given elsewhere is shown, though its model does not take it.
    val levels = (seat.levels + seat.thinking).distinct()
    Choice("Thinking", seat.thinking, levels.map { it to levelLabel(it) }) { put("thinking", it) }

    if (voice) {
        Heading("Voice")
        Choice("Voice", seat.voice, (voices + seat.voice).distinct().map { it to voiceLabel(it) }) { put("voice", it) }
        Dial("Speed", seat.speed.toFloat(), 0.7f..1.5f, 0.05f, { "${(it * 100).roundToInt()}%" }) {
            // As the slider shows it: 1.1, not 1.1000000238.
            put("speed", (it * 100).roundToInt() / 100.0)
        }
    }

    seat.files?.let { on ->
        Heading("What it may do")
        Toggle("May hand you files", on, "Code, notes, tables and drawings. Leave it off for small models: what it writes costs them context.") {
            put("files", it)
        }
    }

    Heading("Instructions")
    Written(
        app, "$key/instructions", "For this seat alone", seat.instructions,
        lines = 4,
        most = 8000,
        hint = "Such as: play the sceptic",
        under = "{me} is its name, {human} yours, {others} the other seats",
        presets = presets.offeredFor("personality"),
    ) { save(changes("instructions", it)) }
}

@Composable
private fun ModelRow(app: App, seat: SeatSettings, agent: Boolean, set: (String) -> Unit) {
    var open by remember { mutableStateOf(false) }
    Column(Modifier.fillMaxWidth().clickable { open = true }.padding(20.dp, 8.dp)) {
        Text("Model")
        Weak(seat.model.ifEmpty { if (seat.hasDefault) "The default" else "None: pick one" })
    }
    if (open) ModelPick(app, seat, agent, { open = false }) { if (it != seat.model) set(it) }
}

/** The models its CLI or server has, or a box to write one in. */
@Composable
private fun ModelPick(app: App, seat: SeatSettings, agent: Boolean, close: () -> Unit, set: (String) -> Unit) {
    var found by remember { mutableStateOf<Models?>(null) }
    var trouble by remember { mutableStateOf<String?>(null) }
    var typed by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(seat.name) {
        try {
            found = models(app.connection.ask("models", JSONObject().put("name", seat.name).put("agent", agent)) as JSONObject)
        } catch (e: Refusal) {
            trouble = e.message
        }
    }
    val writing = typed
    val got = found
    AlertDialog(
        onDismissRequest = close,
        title = { Text("Model") },
        text = {
            when {
                writing != null -> OutlinedTextField(writing, { typed = it.take(200) }, label = { Text("Its name") }, singleLine = true)
                trouble != null -> Text("No list of models: $trouble", color = MaterialTheme.colorScheme.error)
                got == null -> Row(
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp)
                    Text("Asking for its models…")
                }
                else -> {
                    val default = if (seat.hasDefault) listOf("" to listOfNotNull("The default", got.default).joinToString(" · ")) else emptyList()
                    val unlisted = seat.model.isNotEmpty() && got.models.none { (id) -> id == seat.model }
                    val own = if (unlisted) listOf(seat.model to "${seat.model} · not listed") else emptyList()
                    Options(seat.model, default + got.models + own) {
                        close()
                        set(it)
                    }
                }
            }
        },
        confirmButton = {
            if (writing == null) TextButton(onClick = { typed = seat.model }) { Text("Write one") }
            else TextButton(onClick = {
                close()
                set(writing.trim())
            }) { Text("Use it") }
        },
        dismissButton = { TextButton(onClick = close) { Text("Cancel") } },
    )
}
