package org.roste.roundtable

import android.app.Activity
import android.content.Context
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.core.content.edit
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import org.json.JSONObject
import org.unifiedpush.android.connector.FailedReason
import org.unifiedpush.android.connector.PushService
import org.unifiedpush.android.connector.UnifiedPush
import org.unifiedpush.android.connector.data.PushEndpoint
import org.unifiedpush.android.connector.data.PushMessage

/**
 * What the computer tells while this phone is not connected to it. A push app such as ntfy gives an
 * address (UnifiedPush), which the computer is told and posts to. Only this app can read what comes.
 */
class Push(private val app: App) {
    private val kept = app.getSharedPreferences("push", Context.MODE_PRIVATE)
    private val telling = Mutex()

    /** Why nothing will come, for the settings. */
    var problem by mutableStateOf<String?>(null)
        private set

    /** The address as the computer takes it. */
    private var address: String?
        get() = kept.getString("address", null)
        set(value) = kept.edit { putString("address", value) }

    /** The computer has one, maybe not the latest. */
    private var held: Boolean
        get() = kept.getBoolean("held", false)
        set(value) = kept.edit { putBoolean("held", value) }

    init {
        app.scope.launch {
            app.pc.connection.status.map { it is Status.On }.distinctUntilChanged().collect { if (it) tell() }
        }
    }

    /** Asked for by the user. Android may ask which push app to use; `done` once there is one. */
    fun on(activity: Activity, done: () -> Unit) {
        problem = null
        UnifiedPush.tryUseCurrentOrDefaultDistributor(activity) { found ->
            app.scope.launch {
                if (found) {
                    app.prefs.farNotices = true
                    UnifiedPush.register(app)
                    done()
                } else {
                    problem = "Install a push app first, such as ntfy, and set it to your server. Then turn this on."
                }
            }
        }
    }

    fun off() {
        problem = null
        app.prefs.farNotices = false
        UnifiedPush.unregister(app)
        address = null
        app.scope.launch { tell() }
    }

    /** The computer is let go of, and forgets this phone when it is removed there. */
    fun forget() {
        if (app.prefs.farNotices) off()
        held = false
    }

    /** The app is on screen: see that the push app is still there and knows this one. */
    fun renew() {
        if (!app.prefs.farNotices) return
        if (UnifiedPush.getSavedDistributor(app) == null) lost() else UnifiedPush.register(app)
    }

    fun given(endpoint: PushEndpoint) {
        val keys = endpoint.pubKeySet
        if (!app.prefs.farNotices || keys == null) return
        address = JSONObject().put("url", endpoint.url).put("key", keys.pubKey).put("auth", keys.auth).toString()
        problem = null
        app.scope.launch { tell() }
    }

    fun failed(reason: FailedReason) {
        problem = when (reason) {
            FailedReason.NETWORK -> "The push app has no connection. It is tried again when you open this app."
            FailedReason.ACTION_REQUIRED -> "The push app needs you: open it and see what it asks."
            else -> "The push app gave no address. It is tried again when you open this app."
        }
    }

    /** The push app let go of this one, or is gone. */
    fun lost() {
        if (!app.prefs.farNotices) return
        address = null
        problem = "The push app no longer passes them on. Turn this off and on again."
        app.scope.launch { tell() }
    }

    /** Tell the computer the address, or that there is none any more. When not connected, once it is. */
    private suspend fun tell() = telling.withLock {
        val now = address
        if ((now == null && !held) || app.pc.connection.status.value !is Status.On) return@withLock
        try {
            app.pc.connection.ask("push", JSONObject().put("push", now?.let(::JSONObject) ?: JSONObject.NULL))
            held = now != null
        } catch (e: Refusal) {
            // One from before answers with the name of what it does not know.
            val old = "(push)" in e.message.orEmpty()
            if (now != null) problem = if (old) "The app on the computer is too old for this. Update Voice Roundtable there." else e.message
        }
    }
}

/** Hears from the push app. Any app can send here, so only what the computer encrypted counts. */
class PushListener : PushService() {
    private val app get() = application as App

    override fun onNewEndpoint(endpoint: PushEndpoint, instance: String) {
        app.launch { app.push.given(endpoint) }
    }

    override fun onMessage(message: PushMessage, instance: String) {
        if (!message.decrypted) return
        val news = runCatching { newsOf(JSONObject(message.content.decodeToString())) }.getOrNull() ?: return
        app.told(news, own = false)
    }

    override fun onRegistrationFailed(reason: FailedReason, instance: String) {
        app.launch { app.push.failed(reason) }
    }

    override fun onUnregistered(instance: String) {
        app.launch { app.push.lost() }
    }
}
