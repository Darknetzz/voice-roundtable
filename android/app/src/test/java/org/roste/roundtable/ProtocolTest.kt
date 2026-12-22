package org.roste.roundtable

import org.json.JSONObject
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class ProtocolTest {
    private val link = "roundtable://pair?v=1&at=192.168.1.5,pc.lan&port=47110&key=ab_c-1&code=xyz&pc=DESK"

    @Test
    fun aPairingLinkIsRead() {
        assertEquals(
            Pairing(listOf("192.168.1.5", "pc.lan"), 47110, "ab_c-1", "xyz", "DESK"),
            readPairing(" $link\n").getOrThrow(),
        )
    }

    @Test
    fun aLinkThatIsNotOneIsRefused() {
        val wrong = listOf(
            "", "hello there", "https://pair?v=1", "roundtable://other?v=1", "roundtable://pair",
            link.replace("47110", "99999"), link.replace("key=ab_c-1", "key="), link.replace("192.168.1.5,pc.lan", "a/b"),
        )
        for (it in wrong) assertTrue(it, readPairing(it).isFailure)
        assertEquals(
            "The computer has a newer version: update this app.",
            readPairing(link.replace("v=1", "v=2")).exceptionOrNull()?.message,
        )
    }

    @Test
    fun newsIsRead() {
        val news = """{"id":5,"title":"Tea","told":"Ada replied"}"""
        assertEquals(News(5, "Tea", "Ada replied"), newsOf(JSONObject(news)))
        assertNull(newsOf(JSONObject(news.replace("5", "null"))).id)
    }

    @Test
    fun filesAndAnswersAreFramed() {
        assertArrayEquals(
            byteArrayOf(3, 0, 0, 1, 2, 0, 1, 'a'.code.toByte(), 9, 8),
            fileMessage(258, "a", byteArrayOf(9, 8)),
        )
        val (id, bytes) = bytesAnswer(byteArrayOf(4, 0, 0, 1, 2, 7))!!
        assertEquals(258, id)
        assertArrayEquals(byteArrayOf(7), bytes)
        assertNull(bytesAnswer(byteArrayOf(4, 0)))
        assertNull(bytesAnswer(byteArrayOf(2, 0, 0, 0, 0)))
    }
}
