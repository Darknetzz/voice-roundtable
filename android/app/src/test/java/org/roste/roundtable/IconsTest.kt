package org.roste.roundtable

import androidx.compose.ui.graphics.vector.VectorGroup
import androidx.compose.ui.graphics.vector.VectorNode
import androidx.compose.ui.graphics.vector.VectorPath
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

class IconsTest {
    private val folder = File("../../tauri/ui/icons")

    private fun paths(node: VectorNode): List<VectorPath> = when (node) {
        is VectorPath -> listOf(node)
        is VectorGroup -> node.flatMap(::paths)
    }

    private fun drawn(text: String) = paths(svg("test", text.byteInputStream()).root)

    @Test
    fun everyIconOfTheWindowIsDrawn() {
        val files = folder.walk().filter { it.extension == "svg" }.toList()
        assertTrue("${files.size}", files.size > 2000)
        val wrong = files.mapNotNull { file ->
            val name = file.relativeTo(folder).invariantSeparatorsPath.removeSuffix(".svg")
            val shapes = runCatching { file.inputStream().use { paths(svg(name, it).root) } }
            when {
                !isIcon(name) -> "$name: its name"
                shapes.isFailure -> "$name: ${shapes.exceptionOrNull()}"
                shapes.getOrThrow().none { it.pathData.isNotEmpty() && (it.fill != null || it.stroke != null) } -> "$name: nothing in it"
                else -> null
            }
        }
        assertEquals(emptyList<String>(), wrong)
    }

    @Test
    fun aShapeIsDrawnAsWhatItIsInSays() {
        val (line, dot) = drawn(
            """<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M1 1h2"/>
                <circle cx="5" cy="5" r="1" fill="currentColor"/></svg>""",
        )
        assertTrue(line.fill == null && line.stroke != null && line.strokeLineWidth == 2f)
        assertTrue(dot.fill != null && dot.stroke != null)
        val faint = drawn("""<svg viewBox="0 0 24 24" fill="currentColor"><g opacity=".5"><path d="M0 0h9v9z" fill-opacity=".5"/></g></svg>""")
        assertEquals(0.25f, faint.single().fillAlpha)
        assertTrue(faint.single().stroke == null)
    }

    @Test
    fun onlyTheNamesOfIconsAreLookedUp() {
        for (good in listOf("claude", "lucide/cat", "brands/openai")) assertTrue(good, isIcon(good))
        for (bad in listOf("", "../x", "lucide/../x", "lucide/A", "other/cat", "lucide/", "a/b/c", "cat.svg")) assertFalse(bad, isIcon(bad))
    }
}
