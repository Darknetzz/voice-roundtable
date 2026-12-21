package org.roste.roundtable

import android.content.SharedPreferences
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.ui.text.input.TextFieldValue
import androidx.core.content.edit

/** A message being typed, and the seats it goes to alone: none is everyone. */
data class Draft(val text: TextFieldValue = TextFieldValue(), val to: Set<String> = emptySet())

/**
 * Where conversations are kept: on the computer, or on this phone. They know nothing of each other,
 * so what is typed in one and what was read there stays with it.
 */
class Place(
    /** It is this phone. */
    val own: Boolean,
    val connection: Connection,
    private val seen: SharedPreferences,
) {
    /** By the conversation's number, or less than nothing while it has none. */
    val drafts = HashMap<Long, Draft>()

    /** Settings that were typed and could not be saved, by where they are. */
    val unsaved = HashMap<String, String>()

    private val read = mutableStateMapOf<Long, Long>()

    init {
        seen.all.forEach { (id, at) -> if (at is Long) id.toLongOrNull()?.let { read[it] = at } }
    }

    /** Whether a seat said something in it that was not on this screen. */
    fun isUnread(it: Listed) = it.fromSeat && it.changed > (read[it.id] ?: read[SINCE] ?: 0)

    fun saw(it: Listed) {
        if ((read[it.id] ?: 0) >= it.changed) return
        read[it.id] = it.changed
        seen.edit { putLong(it.id.toString(), it.changed) }
    }

    /** Let go of everything about it. What is there from `now` or before is not unread. */
    fun forget(now: Long) {
        connection.forget()
        drafts.clear()
        unsaved.clear()
        read.clear()
        read[SINCE] = now
        seen.edit { clear().putLong(SINCE.toString(), now) }
    }

    private companion object {
        /** No conversation has this number: when the pairing was made. */
        const val SINCE = 0L
    }
}
