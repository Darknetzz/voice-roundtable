package org.roste.roundtable

import android.Manifest
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue

class MainActivity : ComponentActivity() {
    private val app get() = application as App

    /** A pairing link that was opened, until the user has said yes or no to it. */
    private var offered by mutableStateOf<Result<Pairing>?>(null)

    /** Android lets the app reach the home network: asked for from Android 17 on. */
    private var nearby by mutableStateOf(true)
    private val ask = registerForActivityResult(ActivityResultContracts.RequestPermission()) {
        nearby = it
        after()
        after = {}
    }

    /** What waits for the user's answer: without it Android lets every try to connect run out. */
    private var after = {}

    /** Drawn as this phone's own settings say. */
    override fun attachBaseContext(base: Context) {
        super.attachBaseContext(base)
        applyOverrideConfiguration(Prefs(base).over(base.resources.configuration))
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        // Not again when the screen is turned.
        if (savedInstanceState == null) read(intent, again = true)
        setContent {
            Look {
                Screens(app, offered, nearby, offer = { offered = it }, askNearby = ::askNearby)
            }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        read(intent)
    }

    /** Android opens the app with the link it was first opened with `again`, long after it was used. */
    private fun read(intent: Intent, again: Boolean = false) {
        // Opened from the list of recent apps, it is the one from before.
        val old = intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY != 0
        if (!old) readShared(intent)?.let { app.shared = it }
        if (!old) noticed(intent)?.let { (id, own) -> app.openNoticed(id, own) }
        val link = intent.takeIf { it.action == Intent.ACTION_VIEW }?.dataString ?: return
        val read = readPairing(link)
        if (!again || (app.computer == null && !app.place.own) || read.getOrNull()?.code != app.used) offered = read
    }

    override fun onStart() {
        super.onStart()
        nearby = hasNearby()
        app.shown()
    }

    override fun onStop() {
        super.onStop()
        app.hidden()
    }

    private fun hasNearby() = Build.VERSION.SDK_INT < 37 ||
        checkSelfPermission(Manifest.permission.ACCESS_LOCAL_NETWORK) == PackageManager.PERMISSION_GRANTED

    private fun askNearby(then: () -> Unit) {
        if (hasNearby()) return then()
        after = then
        ask.launch(Manifest.permission.ACCESS_LOCAL_NETWORK)
    }
}
