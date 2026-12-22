package org.roste.roundtable

import android.Manifest
import android.annotation.SuppressLint
import android.app.Notification
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.pm.ServiceInfo
import android.os.IBinder
import android.os.PowerManager
import androidx.core.app.NotificationChannelCompat
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull
import org.json.JSONObject

/** Where the call on this phone is heard, and where it could be. */
data class InCall(val route: Route? = null, val routes: List<Route> = emptyList())

/**
 * Holds a call: Android lets the microphone be used with the screen off only by a service that
 * shows a notification. It ends when the computer says that no call is on this phone.
 */
class CallService : Service() {
    private val app get() = application as App
    private val line get() = app.pc.connection
    private val scope: CoroutineScope = MainScope()
    private val playout = Playout()
    private var sound: Sound? = null
    private var router: Router? = null
    private var awake: PowerManager.WakeLock? = null

    /** The sound was turned off for another app, not by the user. */
    private var yielded = false

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        when (intent?.action) {
            MUTE -> switch("set_mic", !line.table.value.micOn)
            END -> app.endCall()
            else -> if (sound == null) begin()
        }
        // Not started again by Android: the call would be over by then.
        return START_NOT_STICKY
    }

    private fun begin() {
        val channel = NotificationChannelCompat.Builder(CHANNEL, NotificationManagerCompat.IMPORTANCE_LOW).setName("Calls")
        NotificationManagerCompat.from(this).createNotificationChannel(channel.build())
        ServiceCompat.startForeground(this, NUMBER, notification(true), ServiceInfo.FOREGROUND_SERVICE_TYPE_MICROPHONE)
        if (checkSelfPermission(Manifest.permission.RECORD_AUDIO) != PackageManager.PERMISSION_GRANTED) return stopSelf()
        val made = Sound(
            this,
            playout,
            muted = { !line.table.value.run { callHere && micOn } },
            open = { line.table.value.run { callHere && micOpen } },
            heard = line::hear,
            played = line::played,
            interrupted = { scope.launch { interrupted(it) } },
        )
        router = Router(this) { route, routes -> app.call.value = InCall(route, routes) }.also { it.start() }
        if (!made.start()) {
            app.trouble.tryEmit("Android gives no microphone: another app may have it.")
            return stopSelf()
        }
        sound = made
        line.speaker = playout
        app.route = { router?.take(it) }
        awake = getSystemService(PowerManager::class.java)
            .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "roundtable:call")
            .also { it.acquire(LONGEST) }
        scope.launch { hold() }
        scope.launch { line.table.map { it.micOn || !it.callHere }.distinctUntilChanged().collectLatest(::show) }
        scope.launch { line.status.collectLatest { if (it !is Status.On) playout.clear() } }
    }

    /** Start the call and wait until it is over. */
    private suspend fun hold() {
        try {
            line.ask("start_call", JSONObject().put("talk_over", app.prefs.talkOver))
        } catch (e: Refusal) {
            app.trouble.tryEmit(e.message.orEmpty())
            return stopSelf()
        }
        withTimeoutOrNull(ANSWER) { line.table.first { it.callHere } }
        combine(line.table, line.status) { table, status -> table.callHere to (status is Status.On) }
            .distinctUntilChanged()
            .collectLatest { (here, on) ->
                if (here && on) return@collectLatest
                // By then the computer has ended it, and cannot say so.
                if (here) delay(GRACE)
                // The chime of its end.
                delay(300)
                withTimeoutOrNull(1_500) { while (!playout.idle) delay(50) }
                stopSelf()
            }
    }

    private fun interrupted(away: Boolean) {
        if (away && line.table.value.soundOn) {
            yielded = true
            switch("set_sound", false)
        } else if (!away && yielded) {
            yielded = false
            switch("set_sound", true)
        }
    }

    private fun switch(what: String, on: Boolean) = scope.launch {
        try {
            line.ask(what, JSONObject().put("on", on))
        } catch (_: Refusal) {
            // The connection is lost, which the app shows.
        }
    }

    override fun onDestroy() {
        scope.cancel()
        if (line.speaker === playout) line.speaker = null
        app.route = null
        sound?.stop()
        router?.stop()
        awake?.takeIf { it.isHeld }?.release()
        app.callEnded()
        super.onDestroy()
    }

    // Without the permission nothing is shown, and the call goes on.
    @SuppressLint("MissingPermission")
    private fun show(micOn: Boolean) = NotificationManagerCompat.from(this).notify(NUMBER, notification(micOn))

    private fun press(action: String) = PendingIntent.getService(
        this,
        0,
        Intent(this, CallService::class.java).setAction(action),
        PendingIntent.FLAG_IMMUTABLE,
    )

    private fun notification(micOn: Boolean): Notification {
        val talk = line.table.value.run { history.find { it.id == current }?.title }
        val open = PendingIntent.getActivity(this, 0, Intent(this, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE)
        return NotificationCompat.Builder(this, CHANNEL)
            .setSmallIcon(R.drawable.ic_phone)
            .setContentTitle(if (micOn) "In a call" else "In a call, muted")
            .setContentText(talk ?: "New conversation")
            .setContentIntent(open)
            .setCategory(NotificationCompat.CATEGORY_CALL)
            .setOngoing(true)
            .setSilent(true)
            .setForegroundServiceBehavior(NotificationCompat.FOREGROUND_SERVICE_IMMEDIATE)
            .addAction(if (micOn) R.drawable.ic_mic_off else R.drawable.ic_mic, if (micOn) "Mute" else "Unmute", press(MUTE))
            .addAction(R.drawable.ic_phone_off, "End call", press(END))
            .build()
    }

    companion object {
        private const val CHANNEL = "call"
        private const val NUMBER = 1
        private const val MUTE = "mute"
        private const val END = "end"
        private const val ANSWER = 5_000L

        /** As `GRACE` in `src/place.rs`, and a little more. */
        private const val GRACE = 25_000L
        private const val LONGEST = 12 * 60 * 60 * 1000L

        /** Only while the app is on screen, and with the microphone allowed. */
        fun start(context: Context) =
            ContextCompat.startForegroundService(context, Intent(context, CallService::class.java))
    }
}
