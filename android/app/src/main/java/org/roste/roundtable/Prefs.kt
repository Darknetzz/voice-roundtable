package org.roste.roundtable

import android.content.Context
import android.content.res.Configuration
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.core.content.edit

/** How the app looks on this phone, kept here alone: the computer is not told. */
class Prefs(context: Context) {
    private val kept = context.getSharedPreferences("look", Context.MODE_PRIVATE)

    /** `system`, `dark` or `light`. */
    var theme: String
        get() = kept.getString("theme", null) ?: "system"
        set(value) = kept.edit { putString("theme", value) }

    /** In percent, on top of the size set in Android. */
    var textSize: Int
        get() = kept.getInt("text", 100).coerceIn(TEXT_SIZES)
        set(value) = kept.edit { putInt("text", value) }

    /** The screen stays on while a conversation is shown. */
    var awake: Boolean by Switched("awake", false)

    /** The list of conversations shows their tags. */
    var tags: Boolean by Switched("tags", true)

    /** In a call here the microphone stays open while a seat speaks, and speech cuts it off. */
    var talkOver: Boolean by Switched("talk-over", false)

    /** Android tells of replies in conversations on this phone while the app is not on screen. */
    var notices: Boolean by Switched("notices", true)

    /** The same of conversations on the computer, which it sends through a push app. */
    var farNotices: Boolean by Switched("far-notices", false)

    /** Whether Android has been asked to allow that. */
    var noticesAsked: Boolean by Switched("notices-asked", false)

    /** Newer versions of this app are looked for without being asked. */
    var updates: Boolean by Switched("updates", true)

    /** Those are the latest builds of the `dev` branch as well, not only the versions with a number. */
    var devBuilds: Boolean by Switched("dev-builds", false)

    /** The conversations shown are those on this phone, not on the computer. */
    var onPhone: Boolean by Switched("on-phone", false)

    private var over by mutableStateOf(kept.getString("passed", null))

    /** The version whose note was closed. */
    var passed: String?
        get() = over
        set(value) {
            over = value
            kept.edit { putString("passed", value) }
        }

    private var folds by mutableStateOf(kept.getStringSet("folded", null).orEmpty().toSet())

    /** Whether a folder of the list is folded. */
    fun isFolded(folder: String) = folder.lowercase() in folds

    fun fold(folder: String, folded: Boolean) {
        folds = if (folded) folds + folder.lowercase() else folds - folder.lowercase()
        kept.edit { putStringSet("folded", folds) }
    }

    private var pins by mutableStateOf(kept.getStringSet("pinned", null).orEmpty().toSet())

    /** Whether a folder of the list is listed before the others. */
    fun isPinned(folder: String) = folder.lowercase() in pins

    fun pin(folder: String, pinned: Boolean) {
        pins = if (pinned) pins + folder.lowercase() else pins - folder.lowercase()
        kept.edit { putStringSet("pinned", pins) }
    }

    /** The pinned conversations are folded away under their heading. */
    var pinsFolded: Boolean by Switched("pins-folded", false)

    /** A switch the screens follow as it changes. */
    private inner class Switched(private val key: String, first: Boolean) {
        private var now by mutableStateOf(kept.getBoolean(key, first))
        operator fun getValue(prefs: Any?, name: Any?) = now
        operator fun setValue(prefs: Any?, name: Any?, value: Boolean) {
            now = value
            kept.edit { putBoolean(key, value) }
        }
    }

    /**
     * What the screens are drawn with in place of `system`. Set for the whole activity, so dialogs and
     * the bars of the system follow too: a change shows once it is made again.
     */
    fun over(system: Configuration) = Configuration().apply {
        fontScale = system.fontScale * textSize / 100f
        val night = when (theme) {
            "dark" -> Configuration.UI_MODE_NIGHT_YES
            "light" -> Configuration.UI_MODE_NIGHT_NO
            else -> return@apply
        }
        uiMode = system.uiMode and Configuration.UI_MODE_NIGHT_MASK.inv() or night
    }
}

val TEXT_SIZES = 80..150
