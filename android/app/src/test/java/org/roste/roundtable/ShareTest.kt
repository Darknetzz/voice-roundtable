package org.roste.roundtable

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class ShareTest {
    @Test
    fun aPageComesWithItsTitle() {
        assertEquals("News\nhttps://a.example", sharedOf("News", " https://a.example ", emptyList())?.text)
        assertEquals("News: https://a.example", sharedOf("News", "News: https://a.example", emptyList())?.text)
        assertEquals("Only this", sharedOf("Only this", null, emptyList())?.text)
    }

    @Test
    fun aFileIsTakenWithoutItsNameAsText() {
        assertEquals(Shared("", listOf("content://a/1")), sharedOf("photo.jpg", null, listOf("content://a/1")))
        assertEquals("Look", sharedOf(null, "Look", listOf("content://a/1"))?.text)
    }

    @Test
    fun onlyWhatAnotherAppHandsOutIsTaken() {
        assertNull(sharedOf(null, null, listOf("file:///data/data/org.roste.roundtable/files/keys", "")))
        val many = List(12) { "content://a/$it" }
        assertEquals(many.take(8), sharedOf(null, null, many)?.files)
        assertNull(sharedOf(" ", "", emptyList()))
    }

    @Test
    fun whatWasTypedStays() {
        assertEquals("typed\nshared", joined("typed", "shared"))
        assertEquals("shared", joined(" ", "shared"))
        assertEquals("typed", joined("typed", ""))
    }
}
