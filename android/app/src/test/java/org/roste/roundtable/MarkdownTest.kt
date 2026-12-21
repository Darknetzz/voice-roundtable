package org.roste.roundtable

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class MarkdownTest {
    private fun spans(text: String) = (markdown(text).single() as Block.Para).spans

    @Test
    fun textHasItsLooks() {
        assertEquals(
            listOf(Span("a "), Span("b", bold = true), Span(" "), Span("c", italic = true), Span(" "), Span("d", code = true)),
            spans("a **b** *c* `d`"),
        )
        assertEquals(listOf("a", "\n", "b"), spans("a\nb").map { it.text })
    }

    @Test
    fun blocksAreFound() {
        val (title, list, code, table) = markdown("# T\n\n3. a\n4. b\n\n```rs\nx < 1\n```\n\n|h|\n|-|\n|c|\n")
        assertEquals(Block.Title(1, listOf(Span("T"))), title)
        assertEquals(3, (list as Block.Items).first)
        assertEquals(2, list.items.size)
        assertEquals(Block.Listing("x < 1"), code)
        assertEquals(Block.Grid(listOf(listOf(listOf(Span("h"))), listOf(listOf(Span("c"))))), table)
    }

    @Test
    fun picturesAreOnlyNamed() {
        assertEquals(listOf(Span("[picture: cat]")), spans("![cat](https://evil.example/x.png)"))
    }

    @Test
    fun htmlIsText() {
        assertEquals("<img src=x>", spans("a <img src=x>").last().text)
        assertEquals(Block.Para(listOf(Span("<script>x</script>"))), markdown("<script>x</script>").single())
    }

    @Test
    fun onlyWebAddressesAreLinks() {
        assertEquals("https://a.example", spans("[x](https://a.example)").single().link)
        for (bad in listOf("javascript:alert(1)", "file:///etc", "intent://x", "roundtable://pair?v=1", "tel:1")) {
            assertNull(bad, spans("[x]($bad)").single().link)
        }
        assertEquals(
            listOf(Span("see "), Span("http://a.example/b", link = "http://a.example/b"), Span(".")),
            spans("see http://a.example/b."),
        )
    }
}
