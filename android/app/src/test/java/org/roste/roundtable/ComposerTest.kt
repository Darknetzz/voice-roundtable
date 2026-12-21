package org.roste.roundtable

import org.junit.Assert.assertEquals
import org.junit.Test

class ComposerTest {
    private fun texts(before: String) = offers(before, listOf("Ada Lovelace", "Bob"), listOf("guards"), true).map { it.text }

    @Test
    fun whatIsTypedIsFilledIn() {
        assertEquals(listOf("/me "), texts("/m"))
        assertEquals(emptyList<String>(), texts("/next"))
        assertEquals(listOf("AdaLovelace ", "guards "), texts("/to a") + texts("/to g"))
        assertEquals(listOf("@AdaLovelace "), texts("hi @a"))
        assertEquals(listOf("@everyone "), texts("@ev"))
        assertEquals(emptyList<String>(), texts("me@b") + texts("hello"))
    }
}
