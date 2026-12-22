package org.roste.roundtable

import android.Manifest
import android.app.Notification
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.os.Build
import androidx.activity.compose.LocalActivity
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

/** Android's notifications of what is new in the conversations: who, never what was said. */
class Notices(private val app: App) {
    private val manager = app.getSystemService(NotificationManager::class.java)

    /**
     * One for each conversation, on this phone (`own`) or the computer: a newer one takes its place.
     * Android drops it where it is not allowed.
     */
    fun tell(news: News, own: Boolean) {
        if (!(if (own) app.prefs.notices else app.prefs.farNotices)) return
        val channel = NotificationChannelCompat.Builder(CHANNEL, NotificationManagerCompat.IMPORTANCE_DEFAULT).setName("New replies")
        NotificationManagerCompat.from(app).createNotificationChannel(channel.build())
        val place = "${if (own) "own" else "far"}/${news.id}"
        val locked = built(news.id, own, place).setContentTitle(if (own) "A reply is in" else "Something is new").build()
        val notice = built(news.id, own, place)
            .setContentTitle(news.title.ifBlank { "Roundtable" })
            .setContentText(news.told)
            .setVisibility(NotificationCompat.VISIBILITY_PRIVATE)
            .setPublicVersion(locked)
        manager.notify(place, NUMBER, notice.build())
    }

    /** The app is on screen: they have done their work. */
    fun clear() = manager.activeNotifications.filter { it.id == NUMBER }.forEach { manager.cancel(it.tag, it.id) }

    private fun built(id: Long?, own: Boolean, place: String): NotificationCompat.Builder {
        // The identifier tells the intents apart: without one Android takes them for the same.
        val open = Intent(app, MainActivity::class.java).setAction(OPEN).setIdentifier(place)
        if (id != null) open.putExtra(ID, id).putExtra(OWN, own)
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
private const val OWN = "own"

/** The conversation whose notification was pressed, and whether it is on this phone. */
fun noticed(intent: Intent): Pair<Long, Boolean>? {
    if (intent.action != OPEN) return null
    val id = intent.getLongExtra(ID, -1).takeIf { it >= 0 } ?: return null
    return id to intent.getBooleanExtra(OWN, true)
}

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
fun NoticesToggles(app: App) {
    val context = LocalContext.current
    val activity = LocalActivity.current
    val prefs = app.prefs
    var may by remember { mutableStateOf(allowed(context)) }
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { may = allowed(context) }
    val allow = { if (!may && Build.VERSION.SDK_INT >= 33) ask.launch(Manifest.permission.POST_NOTIFICATIONS) }
    if (Native.possible) Toggle("Notifications", prefs.notices, "When a reply comes in a conversation on this phone") {
        prefs.notices = it
        if (it) allow()
    }
    app.computer?.let { computer ->
        val under = "When a reply comes, or work waits or is done. Through a push app such as ntfy, which cannot read them"
        Toggle("Notifications from ${computer.name}", prefs.farNotices, under) {
            if (!it) app.push.off() else if (activity != null) app.push.on(activity) { allow() }
        }
        app.push.problem?.let { Hint(it) }
    }
    if ((prefs.notices || prefs.farNotices) && !may) Hint("Not allowed yet: allow Roundtable notifications in Android's settings.")
}
