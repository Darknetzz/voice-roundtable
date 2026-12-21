package org.roste.roundtable

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class PlayoutTest {
    private val out = Playout()
    private val block = ByteArray(8) // four samples
    private val silence = List<Byte>(8) { 0 }

    private fun next(): List<Byte> {
        out.next(block)
        return block.toList()
    }

    private fun sound(samples: Int, of: Int = 1) = ByteArray(samples * 2) { of.toByte() }

    @Test
    fun whatWasPlayedIsToldWithoutTheSilence() {
        assertEquals(silence, next())
        out.play(0, sound(5))
        assertEquals(List<Byte>(8) { 1 }, next())
        assertEquals(listOf<Byte>(1, 1, 0, 0, 0, 0, 0, 0), next())
        next()
        assertNull("only silence so far", out.played(4))
        assertEquals(0 to 4, out.played(8))
        assertFalse(out.idle)
        assertEquals(0 to 5, out.played(9))
        assertTrue(out.idle)
        assertNull("told once", out.played(12))
        out.play(0, sound(2))
        next()
        assertEquals("after the silence it goes on", 0 to 7, out.played(18))
    }

    @Test
    fun whatIsHushedIsNotHeardNorCounted() {
        out.next(block)
        out.play(0, sound(20))
        assertFalse(out.next(block))
        out.hush(1)
        assertTrue(out.idle)
        out.play(0, sound(4, of = 9))
        out.play(1, sound(4, of = 2))
        assertTrue("the loudspeaker is emptied first", out.next(block))
        assertArrayEquals(sound(4, of = 2), block)
        assertFalse(out.next(block))
        assertEquals("counted from there", 1 to 4, out.played(4))
    }

    @Test
    fun aNewRunTakesThePlaceOfTheOldEvenWithoutAWordOfIt() {
        out.play(0, sound(20))
        out.play(3, sound(4, of = 3))
        next()
        assertArrayEquals(sound(4, of = 3), block)
        out.play(3, sound(4))
        out.clear()
        assertTrue(out.idle)
        assertEquals(silence, next())
    }
}
