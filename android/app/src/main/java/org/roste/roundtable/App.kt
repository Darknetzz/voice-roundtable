package org.roste.roundtable

import android.app.Application
import android.content.Intent
import android.net.ConnectivityManager
import android.net.Network
import android.os.Build
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.text.input.TextFieldValue
import androidx.core.content.edit
import kotlinx.coroutines.Job
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch

/** A message being typed, and the seats it goes to alone: none is everyone. */
data class Draft(val text: TextFieldValue = TextFieldValue(), val to: Set<String> = emptySet())

/** What outlives a screen: the computer, the line to it, and what is typed and not sent. */
class App : Application() {
    val scope = MainScope()
    private lateinit var store: Store
    lateinit var connection: Connection
        private set

    var computer by mutableStateOf<Computer?>(null)
        private set

    /** By the conversation's number, or less than nothing while it has none. */
    val drafts = HashMap<Long, Draft>()

    /** Settings that were typed and could not be saved, by where they are. */
    val unsaved = HashMap<String, String>()

    /** This phone's own settings. */
    val prefs by lazy { Prefs(this) }

    /** Finds and installs newer versions of this app. */
    val updater by lazy { Updater(this) }

    private val seen by lazy { getSharedPreferences("seen", MODE_PRIVATE) }
    private val read = mutableStateMapOf<Long, Long>()
    private var leaving: Job? = null
    private var visible = false

    /** The call on this phone: null outside one. */
    val call = MutableStateFlow<InCall?>(null)

    /** Moves the call to another loudspeaker or headset. */
    var route: ((Route) -> Unit)? = null

    /** What went wrong where there is no screen to say it on. */
    val trouble = MutableSharedFlow<String>(extraBufferCapacity = 4)

    override fun onCreate() {
        super.onCreate()
        store = Store(this)
        computer = store.load()
        seen.all.forEach { (id, at) -> if (at is Long) id.toLongOrNull()?.let { read[it] = at } }
        connection = Connection(scope, Build.MODEL, keep = { found ->
            store.save(found)
            scope.launch { computer = found }
        })
        getSystemService(ConnectivityManager::class.java).registerDefaultNetworkCallback(
            object : ConnectivityManager.NetworkCallback() {
                override fun onAvailable(network: Network) = connection.hurry()
            },
        )
    }

    /** The app is on screen: be connected. */
    fun shown() {
        visible = true
        leaving?.cancel()
        updater.lookWhenDue()
        val known = computer ?: return
        if (connection.status.value == Status.Off) connection.connect(known) else connection.hurry()
    }

    /**
     * It is not: hang up after a while, so a look at another app does not cost the connection. A
     * call keeps it.
     */
    fun hidden() {
        visible = false
        leaving?.cancel()
        if (call.value != null) return
        leaving = scope.launch {
            delay(30_000)
            connection.stop()
        }
    }

    /** End the call on this phone. The computer ends it by itself when it cannot be told. */
    fun endCall() {
        scope.launch {
            try {
                connection.ask("end_call")
            } catch (_: Refusal) {
                stopService(Intent(this@App, CallService::class.java))
            }
        }
    }

    fun callEnded() {
        call.value = null
        if (!visible) hidden()
    }

    /** For what goes on when the screen it was asked on is left. */
    fun launch(what: suspend () -> Unit) {
        scope.launch { what() }
    }

    /** The code this phone was paired with last. */
    val used get() = seen.getString(USED, null)

    fun pair(pairing: Pairing) {
        forget()
        seen.edit { putString(USED, pairing.code) }
        connection.pair(pairing)
    }

    /** The computer keeps this phone in its list until it is removed there. */
    fun forget() {
        connection.forget()
        store.save(null)
        computer = null
        drafts.clear()
        unsaved.clear()
        read.clear()
        seen.edit { clear().putLong(SINCE, System.currentTimeMillis()) }
        read[0] = System.currentTimeMillis()
    }

    /** Whether a seat said something in it that was not on this screen. */
    fun isUnread(it: Listed) = it.fromSeat && it.changed > (read[it.id] ?: read[0] ?: 0)

    fun saw(it: Listed) {
        if ((read[it.id] ?: 0) >= it.changed) return
        read[it.id] = it.changed
        seen.edit { putLong(it.id.toString(), it.changed) }
    }

    private companion object {
        /** Conversations from before the pairing are not all unread. */
        const val SINCE = "0"
        const val USED = "code"
    }
}
