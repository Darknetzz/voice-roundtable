package org.roste.roundtable

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import kotlinx.coroutines.launch

/** Does something at the place on screen, and says at the bottom of the screen why it could not. */
class Doing(private val app: App, private val connection: Connection, private val bar: SnackbarHostState) {
    operator fun invoke(what: suspend Connection.() -> Unit) {
        app.scope.launch {
            try {
                connection.what()
            } catch (e: Refusal) {
                say(e.message.orEmpty())
            }
        }
    }

    /** The same, waited for: whether it was done. */
    suspend fun did(what: suspend Connection.() -> Unit): Boolean = try {
        connection.what()
        true
    } catch (e: Refusal) {
        say(e.message.orEmpty())
        false
    }

    fun say(text: String) {
        bar.currentSnackbarData?.dismiss()
        app.scope.launch { bar.showSnackbar(text) }
    }
}

@Composable
fun Screens(
    app: App,
    offered: Result<Pairing>?,
    nearby: Boolean,
    offer: (Result<Pairing>?) -> Unit,
    askNearby: (then: () -> Unit) -> Unit,
) {
    // Another place starts from nothing: no page or box of one is about the other.
    key(app.place) { PlaceScreens(app, offered, nearby, offer, askNearby) }
}

@Composable
private fun PlaceScreens(
    app: App,
    offered: Result<Pairing>?,
    nearby: Boolean,
    offer: (Result<Pairing>?) -> Unit,
    askNearby: (then: () -> Unit) -> Unit,
) {
    val again = { askNearby { app.connection.hurry() } }
    val status by app.connection.status.collectAsStateWithLifecycle()
    val opened by app.connection.opened.collectAsStateWithLifecycle()
    // The page of the settings that is open: null for none.
    var settings by rememberSaveable { mutableStateOf<String?>(null) }
    val bar = remember { SnackbarHostState() }
    val doing = remember { Doing(app, app.connection, bar) }

    LaunchedEffect(Unit) { app.trouble.collect(doing::say) }

    // Leaving the conversation in a call would end the call: what is shared goes there then.
    val call by app.call.collectAsStateWithLifecycle()
    val shared = app.shared
    LaunchedEffect(shared, call != null, opened) {
        if (shared == null) return@LaunchedEffect
        settings = null
        val now = opened
        if (call != null && now != null) {
            app.placing = Placing(shared, now.number - 1)
            app.shared = null
        }
    }
    // Opened by a notification.
    LaunchedEffect(opened?.number) { if (opened != null) settings = null }
    // Left before it was there.
    LaunchedEffect(opened == null) { if (opened == null) app.unplace() }

    Scaffold(
        snackbarHost = { SnackbarHost(bar) },
        // Each screen keeps clear of the bars itself.
        contentWindowInsets = WindowInsets(),
    ) { room ->
        Box(Modifier.padding(room).fillMaxSize()) {
            val now = opened
            val page = settings
            when {
                app.updater.open -> UpdatePage(app)
                app.computer == null && !app.place.own -> PairScreen(app, status, nearby, again, offer)
                page != null -> SettingsScreen(app, status, doing, page, nearby, askNearby) { settings = null }
                now != null && (shared == null || call != null) -> TalkScreen(app, now, status, doing)
                else -> ListScreen(app, status, nearby, again, doing) { settings = it }
            }
        }
    }

    if (offered != null) offered.fold(
        onSuccess = { pairing ->
            val replaces = app.computer?.let { "\n\nIt takes the place of ${it.name}." }.orEmpty()
            AlertDialog(
                onDismissRequest = { offer(null) },
                title = { Text("Pair with ${pairing.pc}?") },
                text = { Text("Only go on if you opened the code on your own computer just now.$replaces") },
                confirmButton = {
                    TextButton(onClick = {
                        offer(null)
                        settings = null
                        askNearby { app.pair(pairing) }
                    }) { Text("Pair") }
                },
                dismissButton = { TextButton(onClick = { offer(null) }) { Text("Cancel") } },
            )
        },
        onFailure = {
            AlertDialog(
                onDismissRequest = { offer(null) },
                title = { Text("Not paired") },
                text = { Text(it.message.orEmpty()) },
                confirmButton = { TextButton(onClick = { offer(null) }) { Text("OK") } },
            )
        },
    )
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun PairScreen(
    app: App,
    status: Status,
    nearby: Boolean,
    askNearby: () -> Unit,
    offer: (Result<Pairing>?) -> Unit,
) {
    var link by rememberSaveable { mutableStateOf("") }
    Column(Modifier.fillMaxSize()) {
        TopAppBar(title = { Text("Roundtable") })
        Column(
            Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(20.dp),
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            UpdateNote(app)
            Text("Pair with your computer", style = MaterialTheme.typography.headlineSmall)
            Text(
                "The app is then a way in to Voice Roundtable on your computer, which must be on with the app open.\n\n" +
                    "1. On the computer, open Settings, Phone. Turn phones on and press Pair a phone.\n" +
                    "2. Read the code with this phone's camera and open the link.\n" +
                    "3. Allow this phone on the computer.",
            )
            when (status) {
                Status.Connecting -> Waiting("Looking for the computer…") { app.forget() }
                Status.Asking, is Status.On -> Waiting("Allow this phone on the computer.") { app.forget() }
                is Status.Refused -> Text(status.why, color = MaterialTheme.colorScheme.error)
                else -> {}
            }
            if (!nearby) NearbyNote(askNearby)
            OutlinedTextField(
                link,
                { link = it },
                Modifier.fillMaxWidth(),
                label = { Text("Or paste the link") },
                singleLine = true,
            )
            Button(onClick = { offer(readPairing(link)) }, enabled = link.isNotBlank()) { Text("Pair") }
            if (Native.possible) {
                HorizontalDivider(Modifier.padding(vertical = 8.dp))
                Text("Or use it without a computer", style = MaterialTheme.typography.headlineSmall)
                Text(
                    "Conversations are then kept on this phone, and the seats answer through servers you add with a key " +
                        "of your own, such as Anthropic's or OpenAI's, which bill you by use. It is text only: no calls. " +
                        "You can still pair with a computer later.",
                )
                OutlinedButton(onClick = { app.go(app.phone) }) { Text("Use on this phone") }
            }
        }
    }
}

@Composable
private fun Waiting(text: String, cancel: () -> Unit) {
    Surface(color = MaterialTheme.colorScheme.surfaceContainer, shape = MaterialTheme.shapes.medium) {
        Row(
            Modifier.fillMaxWidth().padding(16.dp, 8.dp),
            horizontalArrangement = Arrangement.spacedBy(12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp)
            Text(text, Modifier.weight(1f))
            TextButton(onClick = cancel) { Text("Cancel") }
        }
    }
}

/** Without the permission Android lets every try to connect run out, and says nothing. */
@Composable
fun NearbyNote(ask: () -> Unit) {
    Surface(
        Modifier.fillMaxWidth().clickable(onClick = ask),
        color = MaterialTheme.colorScheme.primaryContainer,
        shape = MaterialTheme.shapes.medium,
    ) {
        Text(
            "Android must let this app find devices on your network. Tap to allow it. " +
                "If nothing happens, allow Nearby devices for Roundtable in Android's settings.",
            Modifier.padding(16.dp),
        )
    }
}

@Composable
fun BackButton(back: () -> Unit) = IconButton(onClick = back) {
    Icon(painterResource(R.drawable.ic_arrow_left), "Back")
}

/** Says when what is on screen may be old, and why. */
@Composable
fun Connected(app: App, status: Status) {
    val text = when (status) {
        is Status.On -> return
        is Status.Lost -> "${status.why} Trying again…"
        is Status.Refused -> status.why
        else -> if (app.place.own) "Starting…" else "Connecting…"
    }
    Surface(color = MaterialTheme.colorScheme.surfaceContainerHigh) {
        Row(
            Modifier.fillMaxWidth().padding(16.dp, 4.dp),
            horizontalArrangement = Arrangement.spacedBy(10.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Icon(painterResource(R.drawable.ic_unplug), null, Modifier.size(18.dp))
            Text(text, Modifier.weight(1f).padding(vertical = 8.dp), style = MaterialTheme.typography.bodyMedium)
            if (status is Status.Lost) TextButton(onClick = { app.connection.hurry() }) { Text("Now") }
            if (status is Status.Refused) {
                TextButton(onClick = { if (status.unpaired) app.forget() else app.shown() }) {
                    Text(if (status.unpaired) "Pair again" else "Try again")
                }
            }
        }
    }
}
