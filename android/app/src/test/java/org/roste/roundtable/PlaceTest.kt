package org.roste.roundtable

import android.content.SharedPreferences
import androidx.compose.ui.text.input.TextFieldValue
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class PlaceTest {
    /** Numbers kept in memory: all a place keeps. */
    private class Memory(val kept: HashMap<String, Any> = HashMap()) : SharedPreferences, SharedPreferences.Editor {
        override fun getAll(): MutableMap<String, *> = HashMap(kept)
        override fun getString(key: String, or: String?) = kept[key] as? String ?: or
        override fun getStringSet(key: String, or: MutableSet<String>?) = or
        override fun getInt(key: String, or: Int) = or
        override fun getLong(key: String, or: Long) = kept[key] as? Long ?: or
        override fun getFloat(key: String, or: Float) = or
        override fun getBoolean(key: String, or: Boolean) = or
        override fun contains(key: String) = key in kept
        override fun edit() = this
        override fun registerOnSharedPreferenceChangeListener(it: SharedPreferences.OnSharedPreferenceChangeListener?) = Unit
        override fun unregisterOnSharedPreferenceChangeListener(it: SharedPreferences.OnSharedPreferenceChangeListener?) = Unit
        override fun putString(key: String, value: String?) = also { kept[key] = value.orEmpty() }
        override fun putStringSet(key: String, value: MutableSet<String>?) = this
        override fun putInt(key: String, value: Int) = this
        override fun putLong(key: String, value: Long) = also { kept[key] = value }
        override fun putFloat(key: String, value: Float) = this
        override fun putBoolean(key: String, value: Boolean) = this
        override fun remove(key: String) = also { kept.remove(key) }
        override fun clear() = also { kept.clear() }
        override fun commit() = true
        override fun apply() = Unit
    }

    private fun place(own: Boolean, seen: Memory) = Place(own, Connection(CoroutineScope(Dispatchers.Default), "Pixel", {}), seen)

    private fun listed(id: Long, changed: Long) =
        Listed(id, "A talk", false, null, null, emptyList(), emptyList(), "1 min", null, changed, fromSeat = true, working = false, calling = false)

    @Test
    fun whatIsTypedAndReadInOnePlaceIsNotOfTheOther() {
        val (theirs, mine) = Memory() to Memory()
        val (pc, phone) = place(false, theirs) to place(true, mine)
        phone.drafts[1] = Draft(TextFieldValue("half a thought"))
        phone.unsaved["app/name"] = "Kim"
        phone.saw(listed(1, 50))
        assertFalse(phone.isUnread(listed(1, 50)))
        assertTrue("the same number is another conversation", pc.isUnread(listed(1, 50)))
        assertTrue(pc.drafts.isEmpty() && pc.unsaved.isEmpty())

        // Unpaired, the computer is forgotten and this phone is not.
        pc.forget(now = 100)
        assertFalse("from before the pairing", pc.isUnread(listed(1, 50)))
        assertTrue(pc.isUnread(listed(1, 101)))
        assertEquals("half a thought", phone.drafts[1]?.text?.text)
        assertFalse(phone.isUnread(listed(1, 50)))

        // And so it is when the app is started again.
        assertFalse(place(false, theirs).isUnread(listed(1, 50)))
        assertTrue(place(true, mine).isUnread(listed(1, 51)))
    }
}
