package org.roste.roundtable

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Button
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.unit.dp

/** Tells of a newer version: a tap shows it, the cross passes it over until there is another. */
@Composable
fun UpdateNote(app: App, modifier: Modifier = Modifier) {
    val news = app.updater.news ?: return
    Surface(
        modifier.fillMaxWidth().clickable { app.updater.open = true },
        color = MaterialTheme.colorScheme.primaryContainer,
        shape = MaterialTheme.shapes.medium,
    ) {
        Row(Modifier.padding(start = 16.dp), verticalAlignment = Alignment.CenterVertically) {
            Text("Version ${news.version} is out. Tap to update.", Modifier.weight(1f).padding(vertical = 12.dp))
            IconButton(onClick = { app.prefs.passed = news.version }) { Icon(painterResource(R.drawable.ic_x), "Not now") }
        }
    }
}

/** What this version is, whether there is a newer one, and the way to it. */
@Composable
fun UpdatePage(app: App) {
    val updater = app.updater
    val back = { updater.open = false }
    val call by app.call.collectAsState()
    BackHandler(onBack = back)
    Page("Updates", back) {
        val release = updater.found
        Hint("This is version ${BuildConfig.VERSION_NAME}, build ${BuildConfig.COMMIT}." + if (release != null) " Version ${release.version} is out." else "")
        when (val step = updater.step) {
            Step.Looking -> Hint("Looking…")
            Step.Newest -> Hint("There is no newer version.")
            is Step.Loading -> {
                Hint("Downloading, ${step.percent}%")
                LinearProgressIndicator({ step.percent / 100f }, Modifier.fillMaxWidth().padding(20.dp, 4.dp))
            }
            Step.Installing -> Hint("Android installs it. The app closes for that: open it again after.")
            is Step.Failed -> Text(step.why, Modifier.padding(20.dp, 8.dp), color = MaterialTheme.colorScheme.error)
            Step.Idle -> {}
        }
        if (release != null && call != null) Hint("End the call first: the app closes to update.")
        val button = Modifier.padding(20.dp, 4.dp)
        if (release != null) Button({ updater.install() }, button, enabled = !updater.busy && call == null) { Labelled(R.drawable.ic_download, "Update") }
        else Button({ updater.look() }, button, enabled = !updater.busy) { Labelled(R.drawable.ic_search, "Look for an update") }
        Toggle("Look by itself", app.prefs.updates, "At start and once a day, on GitHub") { app.prefs.updates = it }
        Choice(
            "Versions",
            app.prefs.devBuilds,
            listOf(false to "Stable", true to "Development builds"),
            "A development build comes with every change, and may be broken. From one, Stable waits for the next version.",
            enabled = !updater.busy,
        ) { updater.follow(it) }
        if (release != null) {
            Heading("What is new")
            Prose(release.notes, emptyMap(), Modifier.padding(20.dp, 4.dp))
        }
    }
}
