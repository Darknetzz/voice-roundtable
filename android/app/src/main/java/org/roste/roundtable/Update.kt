package org.roste.roundtable

import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageInstaller
import android.os.Build
import android.os.SystemClock
import android.util.Log
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.core.content.IntentCompat
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import okhttp3.ConnectionSpec
import okhttp3.OkHttpClient
import okhttp3.Request
import org.json.JSONArray
import org.json.JSONException
import org.json.JSONObject
import java.io.IOException
import java.io.OutputStream
import java.security.MessageDigest
import java.util.concurrent.TimeUnit

// A newer version of this app: looked for among the releases on GitHub, downloaded, checked and
// handed to Android to install, as `src/update.rs` does on the computer. What is trusted is GitHub,
// over HTTPS, and Android, which takes no update signed with another key.

private const val RELEASES = "https://api.github.com/repos/Darknetzz/voice-roundtable/releases?per_page=50"

/** Where every file of a release is, whatever the list says. */
private const val FILES = "https://github.com/Darknetzz/voice-roundtable/releases/download/"

/** How `scripts/release.ps1` ends the notes it publishes: about the computer, and the same each time. */
private const val FOOT = "\n\nWindows x64. Needs the models"

/** The release with the latest build of `dev`, and this app in it, as `scripts/ci/publish-dev.sh` puts them there. */
private const val ROLLING = "dev-rolling"
private const val ROLLING_APP = "roundtable-dev-android.apk"

/** Where its notes begin to say what is new. */
private const val SINCE = "## Since "

/** Larger than any release: a size past it is a mistake. */
private const val MAX_SIZE = 200L shl 20

private const val NO_ROOM = "There is not enough room on this phone."

private const val DAY = 24 * 60 * 60 * 1000L

/** A version to update to. */
data class Release(
    val version: String,
    /** What it and the versions since this one brought, newest first, in markdown. */
    val notes: String,
    val url: String,
    val size: Long,
    /** Lowercase hex. */
    val sha256: String,
)

/** `v0.18.0` or `0.18.0` as numbers, to compare. Null for any other tag, such as `dev-rolling`. */
private fun number(version: String): List<Int>? =
    version.removePrefix("v").split('.').map { it.toIntOrNull() ?: return null }.takeIf { it.size == 3 }

private val byNumber = compareBy<List<Int>>({ it[0] }, { it[1] }, { it[2] })

private val TIME = Regex("\\d{4}-\\d\\d-\\d\\dT\\d\\d:\\d\\d:\\d\\dZ")

/** Whether a commit was made after another, by their times as GitHub writes them: the later one is the greater text. */
private fun later(time: String, than: String) = TIME.matches(time) && TIME.matches(than) && time > than

/**
 * What in GitHub's list is newer than `current`, built from a commit made at `committed`, and has this app
 * in it. Numbered versions go by their number. A development build, looked for with `dev`, has the number of
 * the version before it, so it goes by its commit; where none is newer, a numbered version may be.
 */
fun newest(list: String, current: String, committed: String, dev: Boolean): Release? {
    val now = checkNotNull(number(current)) { "This version has no number." }
    try {
        val out = JSONArray(list).objects().filter { !it.getBoolean("draft") }
        val newer = out.filter { !it.getBoolean("prerelease") }
            .mapNotNull { release -> number(release.getString("tag_name"))?.let { it to release } }
            .filter { (number) -> byNumber.compare(number, now) > 0 }
            .sortedWith { a, b -> byNumber.compare(b.first, a.first) }
        fun notes(of: List<Pair<List<Int>, JSONObject>>) =
            of.map { (number, it) -> "## ${number.joinToString(".")}\n\n${body(it).substringBefore(FOOT).trim()}" }
        // A tag's commit is what GitHub calls the time a release was created.
        val build = out.find { dev && it.getString("tag_name") == ROLLING && later(it.getString("created_at"), committed) }
        build?.asset(ROLLING_APP)?.let { asset ->
            val version = if (build.isNull("name")) ROLLING else build.getString("name").ifEmpty { ROLLING }
            val since = body(build).let { if (SINCE in it) SINCE + it.substringAfter(SINCE).trim() else "" }
            return checked(version, (listOf(since) + notes(newer)).joinToString("\n\n").trim(), asset)
        }
        // The name `scripts/release.ps1` gives the app.
        val fits = newer.dropWhile { (number, release) -> release.asset(file(number)) == null }
        val (number, release) = fits.firstOrNull() ?: return null
        return checked(number.joinToString("."), notes(fits).joinToString("\n\n"), release.asset(file(number))!!)
    } catch (e: JSONException) {
        throw IOException("GitHub's list of releases cannot be read.", e)
    }
}

private fun body(release: JSONObject) = if (release.isNull("body")) "" else release.getString("body").replace("\r\n", "\n")

private fun JSONObject.asset(name: String) = getJSONArray("assets").objects().find { it.getString("name") == name }

/** A release's file, once what GitHub says of it can be right. */
private fun checked(version: String, notes: String, asset: JSONObject): Release {
    val sha256 = asset.optString("digest").removePrefix("sha256:").lowercase()
    if (!Regex("[0-9a-f]{64}").matches(sha256)) throw IOException("GitHub lists no checksum for $version.")
    val url = asset.optString("browser_download_url")
    if (!url.startsWith(FILES)) throw IOException("$version is not where the app's releases are.")
    val size = asset.optLong("size")
    if (size !in 1..MAX_SIZE) throw IOException("$version has a size that cannot be right.")
    return Release(version, notes, url, size, sha256)
}

private fun file(number: List<Int>) = "roundtable-${number.joinToString(".")}-android.apk"

/** Download a release into `to`, and check it. `progress` is told the percent as it grows. */
fun fetch(client: OkHttpClient, release: Release, to: OutputStream, progress: (Int) -> Unit) {
    client.newCall(Request.Builder().url(release.url).build()).execute().use { answer ->
        if (answer.code != 200) throw IOException("The download was answered with ${answer.code}.")
        val hash = MessageDigest.getInstance("SHA-256")
        val buffer = ByteArray(1 shl 16)
        val from = answer.body.byteStream()
        var got = 0L
        var told = -1
        while (true) {
            val n = from.read(buffer)
            if (n < 0) break
            got += n
            if (got > release.size) throw IOException("The download is larger than it should be.")
            hash.update(buffer, 0, n)
            to.write(buffer, 0, n)
            val percent = (got * 100 / release.size).toInt()
            if (percent != told) progress(percent)
            told = percent
        }
        if (got != release.size) throw IOException("The download broke off.")
        if (hash.digest().joinToString("") { "%02x".format(it) } != release.sha256) {
            throw IOException("The download is not the file GitHub lists: its checksum differs.")
        }
    }
}

/** How far looking for an update, or updating, has come. */
sealed interface Step {
    data object Idle : Step
    data object Looking : Step
    data object Newest : Step
    data class Loading(val percent: Int) : Step
    data object Installing : Step
    data class Failed(val why: String) : Step
}

/** Looks for a newer version, and installs it once the user has asked for it. */
class Updater(private val app: App) {
    var step by mutableStateOf<Step>(Step.Idle)
        private set
    var found by mutableStateOf<Release?>(null)
        private set

    /** Whether its page is on screen. */
    var open by mutableStateOf(false)

    val busy get() = step is Step.Looking || step is Step.Loading || step is Step.Installing

    /** What a note on the list tells of: a version found and not passed over. */
    val news get() = found?.takeIf { it.version != app.prefs.passed }

    private var looked: Long? = null
    @Volatile private var session: Int? = null

    private val client by lazy {
        // No plain connection, not after a redirect either.
        OkHttpClient.Builder().connectionSpecs(listOf(ConnectionSpec.MODERN_TLS)).connectTimeout(15, TimeUnit.SECONDS).build()
    }

    /** Look at start and once a day, where the settings let it. */
    fun lookWhenDue() {
        val last = looked
        if (!POSSIBLE || !app.prefs.updates || last != null && SystemClock.elapsedRealtime() - last < DAY) return
        look(byHand = false)
    }

    /** Look for development builds as well, or no longer: what was found by the other rule is forgotten. */
    fun follow(devBuilds: Boolean) {
        if (busy) return
        app.prefs.devBuilds = devBuilds
        found = null
        look()
    }

    /** Failing is told only when it was asked for. */
    fun look(byHand: Boolean = true) {
        if (busy) return
        looked = SystemClock.elapsedRealtime()
        step = Step.Looking
        app.launch {
            step = try {
                found = withContext(Dispatchers.IO) { newest(list(), BuildConfig.VERSION_NAME, BuildConfig.COMMITTED, app.prefs.devBuilds) }
                if (found == null && byHand) Step.Newest else Step.Idle
            } catch (e: IOException) {
                if (byHand) Step.Failed(why(e)) else Step.Idle
            }
        }
    }

    private fun list(): String {
        val asked = Request.Builder().url(RELEASES).header("Accept", "application/vnd.github+json").build()
        return client.newCall(asked).execute().use {
            if (it.code != 200) throw IOException("GitHub answered with ${it.code}. Try again later.")
            it.body.string()
        }
    }

    /** Download what was found and hand it to Android, which asks the user where it has to. */
    fun install() {
        val release = found ?: return
        if (busy) return
        step = Step.Loading(0)
        app.launch {
            try {
                withContext(Dispatchers.IO) { handOver(release) }
            } catch (e: IOException) {
                step = Step.Failed(why(e))
            } catch (_: SecurityException) {
                step = Step.Failed("Android does not let this app install updates.")
            }
        }
    }

    private fun handOver(release: Release) {
        val installer = app.packageManager.packageInstaller
        // What an update that was broken off left.
        installer.mySessions.forEach { runCatching { installer.abandonSession(it.sessionId) } }
        val params = PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL).apply {
            setAppPackageName(app.packageName)
            setSize(release.size)
            // Asked all the same where Android wants it: the first time, at least.
            if (Build.VERSION.SDK_INT >= 31) setRequireUserAction(PackageInstaller.SessionParams.USER_ACTION_NOT_REQUIRED)
        }
        // Refused here when the phone is full: the size is known.
        val id = try {
            installer.createSession(params)
        } catch (e: IOException) {
            throw IOException(NO_ROOM, e)
        }
        try {
            installer.openSession(id).use { opened ->
                opened.openWrite("app", 0, release.size).use { to ->
                    fetch(client, release, to) { percent -> app.scope.launch { if (step is Step.Loading) step = Step.Loading(percent) } }
                    opened.fsync(to)
                }
                // Installing ends the app, and a call with it.
                if (app.call.value != null) throw IOException("End the call first: the app closes to update.")
                session = id
                app.scope.launch { if (step is Step.Loading) step = Step.Installing }
                // Android fills in how it went, so the intent has to be one that can be changed.
                val told = PendingIntent.getBroadcast(
                    app,
                    id,
                    Intent(app, InstallReceiver::class.java),
                    PendingIntent.FLAG_UPDATE_CURRENT or if (Build.VERSION.SDK_INT >= 31) PendingIntent.FLAG_MUTABLE else 0,
                )
                opened.commit(told.intentSender)
            }
        } catch (e: Exception) {
            session = null
            runCatching { installer.abandonSession(id) }
            throw e
        }
    }

    /** What Android says of the install. Done, this app no longer runs to hear it. */
    fun heard(intent: Intent) {
        if (intent.getIntExtra(PackageInstaller.EXTRA_SESSION_ID, -1) != session) return
        when (intent.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE)) {
            PackageInstaller.STATUS_PENDING_USER_ACTION -> {
                val asks = IntentCompat.getParcelableExtra(intent, Intent.EXTRA_INTENT, Intent::class.java) ?: return
                app.startActivity(asks.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
            }
            PackageInstaller.STATUS_SUCCESS, PackageInstaller.STATUS_FAILURE_ABORTED -> step = Step.Idle
            PackageInstaller.STATUS_FAILURE_STORAGE -> step = Step.Failed(NO_ROOM)
            PackageInstaller.STATUS_FAILURE_CONFLICT, PackageInstaller.STATUS_FAILURE_INCOMPATIBLE ->
                step = Step.Failed("Android does not take it as an update of this app.")
            else -> step = Step.Failed(intent.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE) ?: "Android could not install it.")
        }
    }

    companion object {
        /** The debug build is another app to Android: a release does not install over it. */
        val POSSIBLE = !BuildConfig.DEBUG

        /** An error of the network's own is in no words for the user. */
        private fun why(e: IOException): String {
            Log.w("Updater", e)
            return e.message?.takeIf { e.javaClass == IOException::class.java && it.endsWith('.') } ?: "GitHub could not be reached."
        }
    }
}

/** Android's answer to an install. */
class InstallReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) = (context.applicationContext as App).updater.heard(intent)
}
