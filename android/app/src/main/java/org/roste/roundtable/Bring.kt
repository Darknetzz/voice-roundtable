package org.roste.roundtable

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
    var going by remember { mutableStateOf(false) }
    Leads(
        "Import from ${computer.name}",
        if (going) "Importing…" else "Its servers and agents, without the keys. What is here stays as it is",
        { Glyph(R.drawable.ic_monitor) },
    ) {
        if (!going) {
            going = true
            app.launch {
                try {
                    doing.say(bring(app))
                } catch (e: Refusal) {
                    doing.say(e.message.orEmpty())
                } finally {
                    going = false
                    done()
                }
            }
        }
    }
}

/** Says in a line what came. */
private suspend fun bring(app: App): String {
    val setup = app.withComputer { line, status ->
        handsOver(status)?.let { throw Refusal(it) }
        line.ask("setup") as JSONObject
    }
    // The one it was reached at goes first: a server on the computer itself is there for this phone.
    val host = app.computer?.addresses?.firstOrNull() ?: throw Refusal("The computer is not paired any more.")
    return app.phone.connection.ask("take_setup", JSONObject().put("setup", setup).put("host", host)) as String
}

/** Why the computer would not hand over its servers and agents: null if it would. */
fun handsOver(status: Status.On): String? = when (status.settings) {
    null -> "The app on the computer is too old for this. Update Voice Roundtable there."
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

private const val REACHED = 20_000L
