package org.roste.roundtable

import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class SettingsTest {
    private val seat = """{"name":"Ada","agent":"Claude","colour":[1,2,3],"model":"opus","thinking":"high","voice":"bf_emma",
        "speed":1.1,"instructions":"Be brief.","levels":["","high"],"plays":"Claude · opus","fixed":true}"""
    private val presets = """[{"name":"Debate","text":"Argue.","kind":"group"},{"name":"Sceptic","text":"Doubt.","kind":"personality"},
        {"name":"Brief","text":"Short.","kind":"any","tags":["style"]}]"""

    @Test
    fun aConversationsSettingsAreRead() {
        val read = talkSettings(
            JSONObject(
                """{"seats":[$seat],"voices":["bf_emma"],"voice":true,"memories":false,"presets":$presets,
                    "app":{"until_tagged":true,"next_by":"quietest","fair":true,"whispers":false,"open_notes":true,"tag_space":true}}""",
            ),
        )
        val ada = read.seats.single()
        assertEquals(listOf("Ada", "opus", "high", "Be brief."), listOf(ada.name, ada.model, ada.thinking, ada.instructions))
        assertEquals(0x010203, ada.colour)
        assertEquals(true to true, ada.fixed to ada.enabled)
        assertEquals(Flow(true, "quietest"), read.flow)
        assertEquals(false to true, read.whispers to read.openNotes)
        assertEquals(listOf("Debate", "Brief"), read.presets.offeredFor("group").map { it.name })
        assertEquals(listOf("Sceptic", "Brief"), read.presets.offeredFor("personality").map { it.name })
        assertEquals(listOf("style"), read.presets[2].tags)
    }

    @Test
    fun theAppsSettingsAreRead() {
        val read = appSettings(
            JSONObject(
                """{"app":{"name":"","reply_cap":5},"account":"Kim","max_reply_cap":300,"max_seats_limit":16,
                    "agents":[${seat.replace("\"fixed\":true", "\"enabled\":false")}],"voices":[],"voice":false,"presets":$presets,"snippets":[]}""",
            ),
        )
        assertEquals("Kim" to 5, read.account to read.app.getInt("reply_cap"))
        assertEquals(false, read.agents.single().enabled)
        // What says which preset is meant is what the computer sent, whole.
        assertEquals("personality", read.presets[1].raw.getString("kind"))
    }

    @Test
    fun onlyWhatIsChangedIsSent() {
        assertEquals("""{"changes":{"model":"opus"}}""", changes("model", "opus").toString())
        assertEquals("""{"changes":{"colour":[1,2,255]}}""", changes("colour", channels(0x0102FF)).toString())
    }

    @Test
    fun modelsAreReadWithOrWithoutADefault() {
        val read = models(JSONObject("""{"default":null,"models":[{"id":"a","label":"A"}]}"""))
        assertNull(read.default)
        assertEquals(listOf("a" to "A"), read.models)
    }

    @Test
    fun aSeatWithoutAModelIsKnown() {
        val read = { model: String, more: String ->
            val agent = """{"name":"Claude","model":"$model"$more}"""
            talkSettings(JSONObject("""{"seats":[$agent],"app":{}}""")).seats.single().needsModel
        }
        assertEquals(true, read("", ""","has_default":false"""))
        assertEquals(false, read("opus", ""","has_default":false"""))
        assertEquals(false, read("", ""","has_default":true"""))
        assertEquals("an older computer", false, read("", ""))
    }

    @Test
    fun whetherASeatMayHandOverFilesIsRead() {
        val read = { more: String -> talkSettings(JSONObject("""{"seats":[{"name":"Ada"$more}],"app":{}}""")).seats.single().files }
        assertEquals(true, read(""","files":true"""))
        assertEquals(false, read(""","files":false"""))
        assertNull("an older computer", read(""))
    }

    @Test
    fun aFileIsShownOnlyIfItIsText() {
        assertEquals("Blåbær\n", textOf("\uFEFFBlåbær\n".toByteArray()))
        assertNull(textOf(byteArrayOf(0x25, 0xFF.toByte(), 0xFE.toByte())))
        assertNull(textOf(byteArrayOf(65, 0, 66)))
        assertEquals(listOf("a", "", "b"), pieces("a\r\n\nb"))
        assertEquals(listOf(1000, 1000, 5), pieces("x".repeat(2005)).map { it.length })
    }

    @Test
    fun namesAreAtRandomAndNobodyElses() {
        val names = listOf(listOf("Ada", "Eva"), listOf("Bo", "Tom"))
        repeat(20) {
            assertEquals("Eva", randomName("af_bella", listOf("ada", "Bo"), names))
            assertEquals("Tom", randomName("bm_george", listOf("Bo"), names))
            assertEquals("Tom", randomName("", listOf("Ada", "Eva", "Bo"), names))
        }
        assertEquals("with all of them taken", "Bo", randomName("am_adam", listOf("Bo"), listOf(listOf("Ada"), listOf("Bo"))))
        assertNull(randomName("af_bella", emptyList(), emptyList()))
        val read = { more: String -> talkSettings(JSONObject("""{"app":{}$more}""")).names }
        assertEquals(names, read(""","names":[["Ada","Eva"],["Bo","Tom"]]"""))
        assertEquals("an older computer", emptyList<List<String>>(), read(""))
    }

    @Test
    fun coloursAtRandomAreNeverDim() {
        repeat(500) {
            val colour = randomColour()
            assertEquals(colour, colour and 0xFFFFFF)
            val channels = channels(colour)
            assertTrue("$channels", channels.max() >= 180 && channels.max() - channels.min() >= 70)
        }
    }

    @Test
    fun whatAddedSeatsAreGivenIsRead() {
        assertNull("an older computer", auto(JSONObject("{}")))
        val read = auto(JSONObject("""{"auto":{"when":"never","name":"voice","excluded":["am_adam"],"colour":true}}"""))!!
        assertEquals(Auto("never", "voice", listOf("am_adam"), true), read)
        assertEquals(listOf("random", "numbered"), namings(false, "random").map { it.first })
        assertEquals(listOf("voice", "random", "numbered"), namings(false, "voice").map { it.first })
        assertEquals(4, namings(true, "random").size)
        assertEquals("random", recast("always", read, false).getString("name"))
        for (kept in listOf(recast("always", read, true), recast("never", read, false))) assertEquals(1, kept.length())
    }

    @Test
    fun coloursTagsAndNamesAreReadAsTyped() {
        assertEquals(0x5AAAFF, hexColour(" #5aaaff"))
        for (wrong in listOf("", "5AAAF", "5AAAFFF", "-5AAAF", "GGGGGG")) assertNull(wrong, hexColour(wrong))
        assertEquals(listOf("a b", "c"), tagsOf(" a b,, c ,"))
        assertEquals("Emma · British female", voiceLabel("bf_emma"))
        assertEquals("blend", voiceLabel("blend"))
        assertEquals("Be nice.\nArgue.", withPreset("Be nice.\n", "Argue."))
        assertEquals("Argue.", withPreset(" ", "Argue."))
    }
}
