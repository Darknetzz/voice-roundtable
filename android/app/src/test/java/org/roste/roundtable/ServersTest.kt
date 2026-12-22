package org.roste.roundtable

import org.json.JSONArray
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class ServersTest {
    @Test
    fun aServerIsReadAsTheEngineWritesIt() {
        val sent = """[
            {"table":"anthropic","was":"anthropic","name":"","url":"https://api.anthropic.com/v1","model":"","tools":"sent",
             "has_key":true,"key_from":"KEY_1","key_unset":true,"headers":[],"enabled":true,"alternate":false,"api":"messages"},
            {"table":"home","was":"home","name":"Den","url":"http://10.0.0.2:11434/v1","model":"m","tools":"none","headers":[]}]"""
        val (maker, home) = servers(JSONArray(sent))
        assertEquals("Claude (Anthropic)" to "messages", maker.shown to maker.api)
        assertEquals("KEY_1", maker.keyFrom)
        assertEquals("The key is missing: type it again", maker.state)
        assertNull(home.maker)
        assertEquals("Den" to "http://10.0.0.2:11434/v1", home.shown to home.state)
        assertFalse(home.hasKey)
    }

    @Test
    fun aNewServerGetsATableThatIsFree() {
        assertEquals("anthropic", freeTable("anthropic", listOf("openai")))
        assertEquals("anthropic3", freeTable("anthropic", listOf("Anthropic", "anthropic2")))
        assertEquals("my_box", freeTable("My box!", emptyList()))
        assertEquals("server", freeTable(" æ ", emptyList()))
        assertEquals("one named after a CLI would run it", "claude2", freeTable("Claude", emptyList()))
    }

    @Test
    fun anAddressIsOneOfTheWeb() {
        for (it in listOf("http://192.168.1.10:11434/v1", "https://api.example.com")) assertTrue(it, isAddress(it))
        for (it in listOf("", "192.168.1.10:11434", "ftp://x/", "http://", "http://a b")) assertFalse(it, isAddress(it))
    }

    @Test
    fun aKeyGoesByANameThatSaysNothing() {
        assertTrue(Regex("KEY_[0-9A-F]{16}").matches(newKeyName()))
        assertNotEquals(newKeyName(), newKeyName())
    }

    @Test
    fun aComputerHandsOverOnlyWhereItIsAllowed() {
        val on = Status.On("DESK", tasks = false)
        assertTrue(handsOver(on)!!.contains("too old"))
        assertTrue(handsOver(on.copy(settings = false))!!.contains("May change settings"))
        assertNull(handsOver(on.copy(settings = true)))
    }

    @Test
    fun whatIsTypedForAServerIsSentByItsNameAlone() {
        val sent = """[{"table":"box","url":"http://a/v1","headers":[
            {"name":"apikey","from":"","unset":false,"set":false},{"name":"X-Org","from":"KEY_9","unset":false,"set":true}]}]"""
        val box = servers(JSONArray(sent)).single()
        assertEquals(listOf(true, false), box.headers.map { it.missing })
        assertTrue(box.state.contains("missing"))
        val (saved, secrets) = withSecrets(box.raw, "sk-1", "KEY_1", mapOf(box.headers[0] to "sk-2", box.headers[1] to ""))
        val (apikey, org) = saved.getJSONArray("headers").objects()
        val name = apikey.getString("value").removeSurrounding("\${", "}")
        assertEquals("\${KEY_1}", saved.getString("key"))
        assertEquals(mapOf("KEY_1" to "sk-1", name to "sk-2"), secrets)
        assertFalse(org.has("value"))
        assertFalse(saved.toString().contains("sk-"))
        // Nothing typed, nothing changed.
        val (same, none) = withSecrets(box.raw, "", "", emptyMap())
        assertFalse(same.has("key"))
        assertTrue(none.isEmpty())
    }
}
