package org.roste.roundtable

import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class ModelTest {
    private fun Table.after(json: String) = after(JSONObject(json))
    private fun line(text: String) =
        """{"kind":"model","locked":false,"name":"Ada","title":null,"link":"","other":null,"icon":null,
            "colour":[1,2,3],"text":"$text","deed":"said","to":["everyone",null],"at":5,"who":["Ada","Ada"],
            "seat":"Ada","job":null,"project":null,"files":[],"retry":false,"thought":null,"usage":null}"""

    @Test
    fun onlyWhatChangedIsSent() {
        val first = Table().after(
            """{"status":"Ready","busy":true,"holder":"Ada","current":7,"key":1,
                "lines":{"from":0,"lines":[${line("a")},${line("b")},${line("c")}]}}""",
        )
        assertEquals(listOf("a", "b", "c"), first.lines.map { it.text })
        assertEquals(0x010203, first.lines[0].colour)
        assertEquals(Named("everyone", null), first.lines[0].to)
        assertNull(first.lines[0].job)

        val second = first.after("""{"holder":null,"lines":{"from":1,"lines":[${line("x")}]}}""")
        assertEquals(listOf("a", "x"), second.lines.map { it.text })
        assertNull(second.holder)
        assertEquals("Ready", second.status)
        assertEquals(7L, second.current)
    }

    @Test
    fun aLineHasItsReactions() {
        val reacted = line("a").dropLast(1) + ""","reactable":true,"reactions":[["👍",["You","Ada"],true]]}"""
        val lines = Table().after("""{"lines":{"from":0,"lines":[$reacted,${line("b")}]}}""").lines
        assertEquals(listOf(Reaction("👍", listOf("You", "Ada"), true)), lines[0].reactions)
        assertEquals(listOf(true, false), lines.map { it.reactable })
        assertEquals(emptyList<Reaction>(), lines[1].reactions)
    }

    @Test
    fun aSeatHasAnIcon() {
        val drawn = line("a").replace(""""icon":null""", """"icon":"brands/openai"""")
        val table = Table().after("""{"picture":"🦊","cast":[["Ada",[1,2,3],"claude"],["Bo",[1,2,3]]],"lines":{"from":0,"lines":[$drawn,${line("b")}]}}""")
        assertEquals(listOf("claude", null), table.cast.map { it.icon })
        assertEquals(listOf("brands/openai", null), table.lines.map { it.icon })
        assertEquals("🦊", table.picture)
        assertEquals("", table.after("""{"picture":null}""").picture)
    }

    @Test
    fun whatIsGoneIsTakenAway() {
        val shown = Table().after("""{"key":1,"edition":4294967296,"current":7,"busy":true,"cast":[["Ada",[1,2,3],null]],"lines":{"from":0,"lines":[${line("a")}]}}""")
        assertEquals(4294967296L, shown.edition)
        val left = shown.after("""{"key":null,"edition":null,"current":null,"busy":null,"cast":null,"lines":null,"unknown":null}""")
        assertEquals(Table(), left)
    }

    @Test
    fun aConversationFollowsTheSettingsWhereItSaysNothing() {
        val own = Table().after(
            """{"flow":{"until_tagged":true,"next_by":"quietest"},"whispers":false,"open_notes":true,"fair":true,"tag_space":null,"past":true,
                "connectors":[{"name":"chess","on":true,"seats":[["Ada",true]]}]}""",
        )
        assertEquals(Flow(true, "quietest"), own.flow)
        assertEquals(listOf(false, true, true, null), listOf(own.whispers, own.openNotes, own.fair, own.tagSpace))
        assertEquals(listOf(Plug("chess", true, listOf("Ada"))), own.connectors)
        val again = own.after("""{"flow":null,"whispers":null,"open_notes":null,"fair":null,"past":false,"connectors":[]}""")
        assertEquals(Table(), again)
    }

    @Test
    fun theListIsRead() {
        val table = Table().after(
            """{"me":["Kim",[0,0,255]],"new field":3,"history":[{"id":9,"title":"T","age":"","archived":false,
                "cast":[["Ada",[1,2,3],"lucide/x"]],"named":true,"ago":"2m","last":[["Ada",[1,2,3],null],"Hi"],
                "changed":5,"from_seat":true,"working":false,"calling":false}]}""",
        )
        assertEquals(Named("Kim", 0xff), table.me)
        val only = table.history.single()
        assertEquals(Named("Ada", 0x010203, "lucide/x"), only.cast.single())
        assertNull(only.last?.first?.icon)
        assertEquals("Ada" to "Hi", only.last?.let { it.first.name to it.second })
        assertEquals(9L, only.id)
        assertEquals(null to emptyList<String>(), only.folder to only.tags)
    }

    private fun listed(vararg marks: Pair<String?, List<String>>) = marks.mapIndexed { id, (folder, tags) ->
        Table().after("{\"history\":[{\"id\":$id,\"title\":\"T\"}]}").history.single().copy(folder = folder, tags = tags)
    }

    @Test
    fun conversationsAreFiledAndTagged() {
        val read = Table().after("""{"history":[{"id":1,"title":"T","folder":"Work","tags":["a","B"]},{"id":2,"title":"U","folder":null}]}""")
        assertEquals(listOf("Work" to listOf("a", "B"), null to emptyList()), read.history.map { it.folder to it.tags })
        val all = listed("work" to listOf("b"), null to listOf("A", "B"), "Art" to emptyList(), "Work" to listOf("a"))
        val (folders, loose) = foldered(all)
        assertEquals(listOf("Art" to listOf(2L), "work" to listOf(0L, 3L)), folders.map { (name, inside) -> name to inside.map { it.id } })
        assertEquals(listOf(1L), loose.map { it.id })
        assertEquals(listOf("A", "b"), tagsOf(all))
        assertEquals(listOf(1L), all.filter { it.hasTags(listOf("a", "b")) }.map { it.id })
    }

    @Test
    fun pinsAreReadAndPinnedFoldersComeFirst() {
        val read = Table().after("{\"history\":[{\"id\":1,\"title\":\"T\",\"pinned\":true},{\"id\":2,\"title\":\"U\",\"pinned\":false},{\"id\":3,\"title\":\"V\"}]}")
        assertEquals("an older computer says nothing of pins", listOf(true, false, null), read.history.map { it.pinned })
        val folders = listOf("Art", "Home", "work", "Zoo").map { it to 0 }
        assertEquals(listOf("Home", "Zoo", "Art", "work"), pinnedFirst(folders) { it.lowercase() in setOf("zoo", "home") }.map { it.first })
    }

    @Test
    fun deletingAGroupSaysHowManyAndThePinned() {
        val all = Table().after("{\"history\":[{\"id\":1,\"title\":\"T\",\"pinned\":true},{\"id\":2,\"title\":\"U\",\"pinned\":false}]}").history
        assertEquals("Delete all 2 conversations in Work, 1 of them pinned?", allOf("Work", all))
        assertEquals("Delete the one conversation in Pinned?", allOf("Pinned", all.take(1)))
    }

    @Test
    fun tagsInUseAreOfferedAndPutIn() {
        val used = listOf("Ideas", "Idle", "Work")
        assertEquals(used, offered("", used))
        assertEquals(listOf("Ideas", "Idle"), offered("work, id", used))
        assertEquals("work, Ideas, ", putTag("work, id", "Ideas", used))
        assertEquals("a tag typed out stays", listOf("Ideas", "Idle"), offered("work", used))
        assertEquals("work, Idle, ", putTag("work", "Idle", used))
        assertEquals(listOf("a", "b c"), typedTags(" a,, b c , "))
    }

    /** What `tagHue` in `tauri/ui/lists.js` gives for the same. */
    @Test
    fun aTagHasTheHueItHasInTheWindow() {
        assertEquals(listOf(73, 278, 122, 184), listOf("Debate", "filosofi og spr\u00e5k", "\uD83C\uDFB2", "x".repeat(500)).map(::tagHue))
    }
}
