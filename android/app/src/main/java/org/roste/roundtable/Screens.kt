package org.roste.roundtable

import androidx.activity.compose.BackHandler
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
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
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

/** Does something with the computer, and says at the bottom of the screen why it could not. */
class Doing(private val app: App, private val bar: SnackbarHostState) {
    operator fun invoke(what: suspend Connection.() -> Unit) {
        app.scope.launch {
            try {
                app.connection.what()
            } catch (e: Refusal) {
                say(e.message.orEmpty())
            }
        }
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
    val again = { askNearby { app.connection.hurry() } }
    val status by app.connection.status.collectAsStateWithLifecycle()
    val opened by app.connection.opened.collectAsStateWithLifecycle()
    var settings by rememberSaveable { mutableStateOf(false) }
    val bar = remember { SnackbarHostState() }
    val doing = remember { Doing(app, bar) }

    LaunchedEffect(Unit) { app.trouble.collect(doing::say) }

    Scaffold(
        snackbarHost = { SnackbarHost(bar) },
        // Each screen keeps clear of the bars itself.
        contentWindowInsets = WindowInsets(),
    ) { room ->
        Box(Modifier.padding(room).fillMaxSize()) {
            val now = opened
            when {
                app.computer == null -> PairScreen(app, status, nearby, again, offer)
                settings -> {
                    BackHandler { settings = false }
                    SettingsScreen(app, status) { settings = false }
                }
                now != null -> TalkScreen(app, now, status, doing)
                else -> ListScreen(app, status, nearby, again, doing) { settings = true }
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
                        settings = false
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
            Text("Pair with your computer", style = MaterialTheme.typography.headlineSmall)
            Text(
                "This app is a way in to Voice Roundtable on your computer, which must be on with the app open.\n\n" +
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

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun SettingsScreen(app: App, status: Status, back: () -> Unit) {
    var asking by remember { mutableStateOf(false) }
    val computer = app.computer ?: return
    Column(Modifier.fillMaxSize()) {
        TopAppBar(title = { Text("Settings") }, navigationIcon = { BackButton(back) })
        Column(
            Modifier.verticalScroll(rememberScrollState()).padding(20.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Text("Computer", style = MaterialTheme.typography.titleMedium)
            Text(computer.name)
            Text(
                when (status) {
                    is Status.On -> if (status.tasks) "Connected. This phone may run code work." else "Connected."
                    is Status.Lost -> status.why
                    is Status.Refused -> status.why
                    else -> "Connecting…"
                },
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            Button(onClick = { asking = true }) { Text("Unpair") }
            Text("About", Modifier.padding(top = 12.dp), style = MaterialTheme.typography.titleMedium)
            Text("Roundtable ${BuildConfig.VERSION_NAME}")
        }
    }
    if (asking) AlertDialog(
        onDismissRequest = { asking = false },
        title = { Text("Unpair from ${computer.name}?") },
        text = { Text("You will need a new code from the computer to come back. Your conversations stay there.") },
        confirmButton = {
            TextButton(onClick = {
                back()
                app.forget()
            }) { Text("Unpair") }
        },
        dismissButton = { TextButton(onClick = { asking = false }) { Text("Cancel") } },
    )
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
        else -> "Connecting…"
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
