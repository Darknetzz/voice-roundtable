package org.roste.roundtable

import android.app.Notification
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import android.os.PowerManager
import androidx.core.app.NotificationChannelCompat
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.app.ServiceCompat
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull

/**
 * Keeps the app going while seats on this phone still answer and it is not on screen: Android would
 * freeze it soon after. It gives such a service about three minutes. A reply cut short by that
 * fails, and can be asked for again.
 */
class ReplyService : Service() {
    private val scope = MainScope()
    private var awake: PowerManager.WakeLock? = null

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val channel = NotificationChannelCompat.Builder(CHANNEL, NotificationManagerCompat.IMPORTANCE_LOW).setName("Waiting for a reply")
        NotificationManagerCompat.from(this).createNotificationChannel(channel.build())
        val type = if (Build.VERSION.SDK_INT >= 34) ServiceInfo.FOREGROUND_SERVICE_TYPE_SHORT_SERVICE else 0
        ServiceCompat.startForeground(this, NUMBER, notification(), type)
        if (awake != null) return START_NOT_STICKY
        awake = getSystemService(PowerManager::class.java)
            .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "roundtable:reply")
            .also { it.acquire(LONGEST) }
        scope.launch {
            // It ends itself when the app is back: stopped from there it may not have begun yet, which Android ends the app for.
            val app = application as App
            withTimeoutOrNull(LONGEST) { while (!app.visible && withContext(Dispatchers.IO) { Native.isBusy }) delay(1_000) }
            stopSelf()
        }
        return START_NOT_STICKY
    }

    /** Android's time is up: staying would end the app. */
    override fun onTimeout(startId: Int) = stopSelf()

    override fun onDestroy() {
        scope.cancel()
        awake?.takeIf { it.isHeld }?.release()
        super.onDestroy()
    }

    private fun notification(): Notification {
        val open = PendingIntent.getActivity(this, 0, Intent(this, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE)
        return NotificationCompat.Builder(this, CHANNEL)
            .setSmallIcon(R.drawable.ic_messages_square)
            .setContentTitle("Waiting for a reply")
            .setContentIntent(open)
            .setOngoing(true)
            .setSilent(true)
            .build()
    }

    companion object {
        private const val CHANNEL = "reply"
        private const val NUMBER = 2

        /** A little less than Android allows. */
        private const val LONGEST = 170_000L

        /** Right after the app was left, while Android still lets it. */
        fun start(context: Context) {
            runCatching { context.startForegroundService(Intent(context, ReplyService::class.java)) }
        }
    }
}
