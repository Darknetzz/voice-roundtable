package org.roste.roundtable

import android.app.Application
import android.content.Intent
import android.net.ConnectivityManager
import android.net.Network
import android.os.Build
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.core.content.edit
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** What outlives a screen: the computer, the two places conversations can be in, and the call. */
class App : Application() {
    val scope = MainScope()
    private lateinit var store: Store

    /** The conversations on the computer. */
    lateinit var pc: Place
        private set

    /** Those on this phone. */
    lateinit var phone: Place
        private set

    private var here by mutableStateOf<Place?>(null)

    /** The place on screen. */
    val place get() = here ?: pc
    val connection get() = place.connection

    /** The keys of the servers used on this phone. */
    val keys by lazy { Keys(this) }

    var computer by mutableStateOf<Computer?>(null)
        private set

    /** This phone's own settings. */
    val prefs by lazy { Prefs(this) }

    /** Android's notifications of what is new. */
    private val notices by lazy { Notices(this) }

    /** How the computer tells of it while it is not connected. */
    lateinit var push: Push
        private set

    /** Finds and installs newer versions of this app. */
    val updater by lazy { Updater(this) }

    private val seen by lazy { getSharedPreferences("seen", MODE_PRIVATE) }
    private var leaving: Job? = null
    var visible = false
        private set

    /** The call on this phone: null outside one. */
    val call = MutableStateFlow<InCall?>(null)

    /** Moves the call to another loudspeaker or headset. */
    var route: ((Route) -> Unit)? = null

    /** What another app shared, until a conversation is picked for it. */
    var shared by mutableStateOf<Shared?>(null)

    /** The same once one is, until it is on screen. */
    var placing by mutableStateOf<Placing?>(null)

    /** What went wrong where there is no screen to say it on. */
    val trouble = MutableSharedFlow<String>(extraBufferCapacity = 4)

    override fun onCreate() {
        super.onCreate()
        store = Store(this)
        computer = store.load()
        val line = Connection(scope, Build.MODEL, keep = { found ->
            store.save(found)
            scope.launch { computer = found }
        })
        pc = Place(own = false, line, seen)
        val own = Connection(scope, Build.MODEL, keep = {}, news = { told(it, own = true) })
        phone = Place(own = true, own, getSharedPreferences("seen-phone", MODE_PRIVATE))
        push = Push(this)
        here = if (prefs.onPhone && Native.possible) phone else pc
        getSystemService(ConnectivityManager::class.java).registerDefaultNetworkCallback(
            object : ConnectivityManager.NetworkCallback() {
                override fun onAvailable(network: Network) = pc.connection.hurry()
            },
        )
    }

    /** The app is on screen: be connected. */
    fun shown() {
        visible = true
        leaving?.cancel()
        notices.clear()
        push.renew()
        updater.lookWhenDue()
        connect()
    }

    private fun connect() {
        val line = connection
        val status = line.status.value
        val off = status == Status.Off || (status is Status.Refused && !status.unpaired)
        val known = computer
        when {
            place.own -> if (off) line.within { OwnLine(this, keys) }
            known == null -> {}
            off -> line.connect(known)
            else -> line.hurry()
        }
    }

    /** Show the conversations on this phone, or those on the computer. */
    fun go(to: Place) {
        if (to === here) return
        // One at a time: a computer not on screen is not kept connected.
        if (here === pc) pc.connection.stop()
        here = to
        prefs.onPhone = to.own
        connect()
    }

    /** Something is new in a conversation. From any thread. */
    fun told(news: News, own: Boolean) {
        scope.launch { if (!visible) notices.tell(news, own) }
    }

    /** Open a conversation on this phone (`own`) or the computer, by a notification of it. */
    fun openNoticed(id: Long, own: Boolean) {
        if (!own && computer == null) return
        val to = if (own) phone else pc
        val line = to.connection
        val open = to === here && line.opened.value != null && line.table.value.current == id
        if (call.value != null && !open) {
            // Leaving the conversation in the call would end it.
            scope.launch { trouble.emit("End the call first, then open the conversation from the list.") }
            return
        }
        updater.open = false
        go(to)
        if (open) return
        scope.launch {
            try {
                line.open(id)
            } catch (e: Refusal) {
                // Not connected yet, it is opened once it is.
                if (line.opened.value == null) trouble.emit(e.message.orEmpty())
            }
        }
    }

    /**
     * It is not: hang up after a while, so a look at another app does not cost the connection. A
     * call keeps it. Replies on their way on this phone are waited for as long as Android lets them.
     */
    fun hidden() {
        visible = false
        leaving?.cancel()
        if (call.value != null) return
        leaving = scope.launch {
            if (withContext(Dispatchers.IO) { Native.isBusy }) ReplyService.start(this@App)
            delay(30_000)
            pc.connection.stop()
        }
    }

    /** End the call on this phone. The computer ends it by itself when it cannot be told. */
    fun endCall() {
        scope.launch {
            try {
                pc.connection.ask("end_call")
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

    /** Open a conversation by `what`, for what was shared if there is something. */
    suspend fun openFor(what: suspend Connection.() -> Unit) {
        val line = connection
        val waits = shared ?: return line.what()
        placing = Placing(waits, line.opened.value?.number ?: -1)
        shared = null
        try {
            line.what()
        } catch (e: Refusal) {
            // Without a connection it is opened later; otherwise another can be picked.
            if (line.opened.value == null) unplace()
            throw e
        }
    }

    /** What was shared found no conversation: ask again. */
    fun unplace() {
        placing?.let { shared = it.shared }
        placing = null
    }

    /** The code this phone was paired with last. */
    val used get() = seen.getString(USED, null)

    fun pair(pairing: Pairing) {
        forget()
        here = pc
        prefs.onPhone = false
        seen.edit { putString(USED, pairing.code) }
        pc.connection.pair(pairing)
    }

    /** The computer keeps this phone in its list until it is removed there. */
    fun forget() {
        push.forget()
        store.save(null)
        computer = null
        pc.forget(System.currentTimeMillis())
    }

    private companion object {
        const val USED = "code"
    }
}
