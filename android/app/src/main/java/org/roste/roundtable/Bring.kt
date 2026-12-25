package org.roste.roundtable

import androidx.compose.foundation.layout.Column
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.withTimeoutOrNull
import org.json.JSONObject

/** Takes the servers and agents of the computer over to this phone, where it is paired with one. */
@Composable
fun Bring(app: App, doing: Doing, done: () -> Unit) {
    val computer = app.computer ?: return
    // What is going on, said in its row.
    var now by remember { mutableStateOf<String?>(null) }
    var asking by remember { mutableStateOf(false) }
    var keys by remember { mutableStateOf(false) }
    Leads(
        "Import from ${computer.name}",
        now ?: "Its servers and agents. What is here stays as it is",
        { Glyph(R.drawable.ic_monitor) },
    ) { if (now == null) asking = true }
    if (!asking) return
    val go = {
        asking = false
        now = if (keys) "Press Send the keys on ${computer.name}…" else "Importing…"
        app.launch {
            try {
                doing.say(bring(app, keys))
            } catch (e: Refusal) {
                doing.say(e.message.orEmpty())
            } finally {
                now = null
                done()
            }
        }
    }
    AlertDialog(
        onDismissRequest = { asking = false },
        title = { Text("Import from ${computer.name}?") },
        text = {
            Column {
                Text("Its servers and agents are added to those on this phone.")
                Toggle("Include keys", keys, "The computer asks you first. Kept encrypted on this phone. Without, you type them here") { keys = it }
            }
        },
        confirmButton = { TextButton(onClick = go) { Text("Import") } },
        dismissButton = { TextButton(onClick = { asking = false }) { Text("Cancel") } },
    )
}

/** Says in a line what came. */
private suspend fun bring(app: App, keys: Boolean): String {
    val setup = app.withComputer { line, status ->
        handsOver(status)?.let { throw Refusal(it) }
        try {
            line.ask(if (keys) "setup_keys" else "setup", time = if (keys) ALLOWED else ANSWERED) as JSONObject
        } catch (e: Refusal) {
            throw if (e.message.orEmpty().startsWith("a phone cannot do that")) Refusal(TOO_OLD) else e
        }
    }
    // The one it was reached at goes first: a server on the computer itself is there for this phone.
    val host = app.computer?.addresses?.firstOrNull() ?: throw Refusal("The computer is not paired any more.")
    // Out of what is passed on: a key goes by its name in every message.
    val secrets = (setup.remove("secrets") as? JSONObject)?.let { all -> all.keys().asSequence().associateWith(all::getString) }.orEmpty()
    var used = emptyMap<String, String>()
    try {
        // Before the servers: it looks at which of their keys are there.
        secrets.forEach { (name, secret) -> Native.hand(name, secret) }
        val taken = app.phone.connection.ask("take_setup", JSONObject().put("setup", setup).put("host", host)) as JSONObject
        val names = taken.getJSONArray("keys").strings()
        val here = secrets.filterKeys { it in names }
        if (here.isNotEmpty()) setKeys(app, here)
        used = here
        return taken.getString("line")
    } finally {
        // Those of servers that had theirs already, or all when it failed.
        (secrets - used.keys).keys.forEach { Native.hand(it, null) }
    }
}

/** Why the computer would not hand over its servers and agents: null if it would. */
fun handsOver(status: Status.On): String? = when (status.settings) {
    null -> TOO_OLD
    false -> "Tick May change settings for this phone on the computer first, under Settings, Phone."
    true -> null
}

/** Be connected to the computer for as long as `work` takes, also while the conversations on this phone are on screen. */
private suspend fun <T> App.withComputer(work: suspend (Connection, Status.On) -> T): T {
    val known = computer ?: throw Refusal("Pair with a computer first.")
    val line = pc.connection
    val was = line.status.value
    if (was == Status.Off || was is Status.Refused) line.connect(known) else line.hurry()
    try {
        val status = withTimeoutOrNull(REACHED) { line.status.first { it is Status.On || it is Status.Refused } }
        return when (status) {
            is Status.On -> work(line, status)
            is Status.Refused -> throw Refusal(status.why)
            else -> throw Refusal("The computer cannot be reached. Is the app open there, and the phone on its network or VPN?")
        }
    } finally {
        // As `App.go` has it: a computer not on screen is not kept connected.
        if (place.own && call.value == null) line.stop()
    }
}

private const val TOO_OLD = "The app on the computer is too old for this. Update Voice Roundtable there."
private const val REACHED = 20_000L
private const val ANSWERED = 20_000L

/** A little more than the computer gives its user to answer. */
private const val ALLOWED = 190_000L
