package org.roste.roundtable

import android.Manifest
import android.app.Notification
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.os.Build
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import androidx.core.app.NotificationChannelCompat
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat

/** Android's notifications of what is new in the conversations on this phone: who, never what was said. */
class Notices(private val app: App) {
    private val manager = app.getSystemService(NotificationManager::class.java)

    /** One for each conversation: a newer one takes its place. Android drops it where it is not allowed. */
    fun tell(news: News) {
        if (!app.prefs.notices) return
        val channel = NotificationChannelCompat.Builder(CHANNEL, NotificationManagerCompat.IMPORTANCE_DEFAULT).setName("New replies")
        NotificationManagerCompat.from(app).createNotificationChannel(channel.build())
        val locked = built(news.id).setContentTitle("A reply is in").build()
        val notice = built(news.id)
            .setContentTitle(news.title.ifBlank { "Roundtable" })
            .setContentText(news.told)
            .setVisibility(NotificationCompat.VISIBILITY_PRIVATE)
            .setPublicVersion(locked)
        manager.notify(news.id?.toString(), NUMBER, notice.build())
    }

    /** The app is on screen: they have done their work. */
    fun clear() = manager.activeNotifications.filter { it.id == NUMBER }.forEach { manager.cancel(it.tag, it.id) }

    private fun built(id: Long?): NotificationCompat.Builder {
        // The identifier tells the intents apart: without one Android takes them for the same.
        val open = Intent(app, MainActivity::class.java).setAction(OPEN).setIdentifier("$id")
        if (id != null) open.putExtra(ID, id)
        val flags = PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
        return NotificationCompat.Builder(app, CHANNEL)
            .setSmallIcon(R.drawable.ic_messages_square)
            .setContentIntent(PendingIntent.getActivity(app, 0, open, flags))
            .setCategory(Notification.CATEGORY_MESSAGE)
            .setAutoCancel(true)
    }

    private companion object {
        const val CHANNEL = "news"
        const val NUMBER = 3
    }
}

private const val OPEN = "org.roste.roundtable.OPEN"
private const val ID = "conversation"

/** The conversation whose notification was pressed. */
fun noticed(intent: Intent): Long? =
    if (intent.action == OPEN) intent.getLongExtra(ID, -1).takeIf { it >= 0 } else null

private fun allowed(context: Context) = NotificationManagerCompat.from(context).areNotificationsEnabled()

/** Asks Android to allow notifications, the first time a message is sent on this phone and never again. */
@Composable
fun rememberNoticesAsked(app: App): () -> Unit {
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) {}
    return {
        val prefs = app.prefs
        if (Build.VERSION.SDK_INT >= 33 && app.place.own && prefs.notices && !prefs.noticesAsked && !allowed(app)) {
            prefs.noticesAsked = true
            ask.launch(Manifest.permission.POST_NOTIFICATIONS)
        }
    }
}

@Composable
fun NoticesToggle(prefs: Prefs) {
    val context = LocalContext.current
    var may by remember { mutableStateOf(allowed(context)) }
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { may = allowed(context) }
    Toggle("Notifications", prefs.notices, "When a reply comes in a conversation on this phone") {
        prefs.notices = it
        if (it && !may && Build.VERSION.SDK_INT >= 33) ask.launch(Manifest.permission.POST_NOTIFICATIONS)
    }
    if (prefs.notices && !may) Hint("Not allowed yet: allow Roundtable notifications in Android's settings.")
}
