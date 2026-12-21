package org.roste.roundtable

import android.Manifest
import android.content.pm.PackageManager
import android.os.Build
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import org.json.JSONObject

/** Starts a call on this phone, once the microphone is allowed. */
@Composable
fun rememberCalling(doing: Doing): () -> Unit {
    val context = LocalContext.current
    val mic = Manifest.permission.RECORD_AUDIO
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) {
        // Without notifications a call works all the same.
        if (it[mic] == true) CallService.start(context)
        else doing.say("To call, allow Roundtable the microphone in Android's settings.")
    }
    return {
        if (context.checkSelfPermission(mic) == PackageManager.PERMISSION_GRANTED) CallService.start(context)
        else ask.launch(if (Build.VERSION.SDK_INT >= 33) arrayOf(mic, Manifest.permission.POST_NOTIFICATIONS) else arrayOf(mic))
    }
}

/** The call in the conversation on screen: on this phone, or somewhere else. */
@Composable
fun CallBar(app: App, table: Table, doing: Doing, start: () -> Unit) {
    if (!table.live) return
    Surface(color = MaterialTheme.colorScheme.surfaceContainerHigh) {
        Column {
            if (table.callHere) Level(app)
            Row(Modifier.fillMaxWidth().padding(start = 16.dp, end = 4.dp), verticalAlignment = Alignment.CenterVertically) {
                Text(
                    if (table.callHere) table.status else "In a call on ${table.callPlace ?: "the computer"}",
                    Modifier.weight(1f).padding(vertical = 12.dp),
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                    style = MaterialTheme.typography.bodyMedium,
                )
                if (table.callHere) Switches(app, table, doing)
                else TextButton(onClick = start) { Text("Take it here") }
            }
        }
    }
}

@Composable
private fun Switches(app: App, table: Table, doing: Doing) {
    val call by app.call.collectAsStateWithLifecycle()
    var picking by remember { mutableStateOf(false) }
    val set = { what: String, on: Boolean -> doing { ask(what, JSONObject().put("on", on)) } }
    val error = MaterialTheme.colorScheme.error
    val plain = MaterialTheme.colorScheme.onSurface
    IconButton(onClick = { set("set_mic", !table.micOn) }) {
        Icon(
            painterResource(if (table.micOn) R.drawable.ic_mic else R.drawable.ic_mic_off),
            if (table.micOn) "Mute the microphone" else "Unmute the microphone",
            tint = if (table.micOn) plain else error,
        )
    }
    Box {
        IconButton(onClick = { picking = true }) {
            Icon(
                painterResource(if (table.soundOn) call?.route?.icon ?: R.drawable.ic_volume_2 else R.drawable.ic_volume_x),
                "Sound",
                tint = if (table.soundOn) plain else error,
            )
        }
        DropdownMenu(picking, { picking = false }) {
            for (route in call?.routes.orEmpty()) DropdownMenuItem(
                text = { Text(route.label) },
                leadingIcon = { Icon(painterResource(route.icon), null) },
                trailingIcon = { if (route == call?.route) Text("On") },
                onClick = {
                    picking = false
                    app.route?.invoke(route)
                },
            )
            DropdownMenuItem(
                text = { Text(if (table.soundOn) "Sound off, replies as text" else "Sound on") },
                leadingIcon = { Icon(painterResource(if (table.soundOn) R.drawable.ic_volume_x else R.drawable.ic_volume_2), null) },
                onClick = {
                    picking = false
                    set("set_sound", !table.soundOn)
                },
            )
        }
    }
    IconButton(onClick = app::endCall) { Icon(painterResource(R.drawable.ic_phone_off), "End call", tint = error) }
}

/** How loud whoever talks is, as a line that grows from the middle. */
@Composable
private fun Level(app: App) {
    val level by app.connection.level.collectAsStateWithLifecycle()
    val shown by animateFloatAsState(level, label = "level")
    Box(Modifier.fillMaxWidth().height(3.dp), Alignment.Center) {
        Box(Modifier.fillMaxWidth(shown.coerceIn(0f, 1f)).height(3.dp).background(MaterialTheme.colorScheme.primary))
    }
}
