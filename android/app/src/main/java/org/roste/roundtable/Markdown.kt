package org.roste.roundtable

import org.commonmark.ext.gfm.tables.TableBlock
import org.commonmark.ext.gfm.tables.TableCell
import org.commonmark.ext.gfm.tables.TableRow
import org.commonmark.ext.gfm.tables.TablesExtension
import org.commonmark.node.BlockQuote
import org.commonmark.node.Code
import org.commonmark.node.Emphasis
import org.commonmark.node.FencedCodeBlock
import org.commonmark.node.HardLineBreak
import org.commonmark.node.Heading
import org.commonmark.node.HtmlBlock
import org.commonmark.node.HtmlInline
import org.commonmark.node.Image
import org.commonmark.node.IndentedCodeBlock
import org.commonmark.node.Link
import org.commonmark.node.ListBlock
import org.commonmark.node.Node
import org.commonmark.node.OrderedList
import org.commonmark.node.Paragraph
import org.commonmark.node.SoftLineBreak
import org.commonmark.node.StrongEmphasis
import org.commonmark.node.Text
import org.commonmark.node.ThematicBreak
import org.commonmark.parser.Parser

/** A piece of text and how it looks. `link` is a web address, never anything else. */
data class Span(
    val text: String,
    val bold: Boolean = false,
    val italic: Boolean = false,
    val code: Boolean = false,
    val link: String? = null,
)

/** A message's text in blocks. A model wrote it: HTML in it is text, and pictures are only named. */
sealed interface Block {
    data class Para(val spans: List<Span>) : Block
    data class Title(val level: Int, val spans: List<Span>) : Block
    data class Listing(val text: String) : Block
    data class Quote(val blocks: List<Block>) : Block
    data class Items(val first: Int?, val items: List<List<Block>>) : Block
    data class Grid(val rows: List<List<List<Span>>>) : Block
    data object Rule : Block
}

private val parser = Parser.builder().extensions(listOf(TablesExtension.create())).build()

fun markdown(text: String): List<Block> = parser.parse(text).blocks()

private fun Node.children(): Sequence<Node> = generateSequence(firstChild) { it.next }

private fun Node.blocks(): List<Block> = children().mapNotNull { node ->
    when (node) {
        is Paragraph -> Block.Para(node.spans())
        is Heading -> Block.Title(node.level, node.spans())
        is FencedCodeBlock -> Block.Listing(node.literal.trimEnd('\n'))
        is IndentedCodeBlock -> Block.Listing(node.literal.trimEnd('\n'))
        is HtmlBlock -> Block.Para(listOf(Span(node.literal)))
        is BlockQuote -> Block.Quote(node.blocks())
        is ListBlock -> Block.Items((node as? OrderedList)?.markerStartNumber, node.children().map { it.blocks() }.toList())
        is ThematicBreak -> Block.Rule
        is TableBlock -> Block.Grid(
            node.children().flatMap { it.children() }.filterIsInstance<TableRow>()
                .map { row -> row.children().filterIsInstance<TableCell>().map { it.spans() }.toList() }.toList(),
        )
        else -> null
    }
}.toList()

private fun Node.spans(): List<Span> = buildList { gather(this@spans, Span(""), this) }

private fun gather(node: Node, like: Span, into: MutableList<Span>) {
    for (child in node.children()) when (child) {
        is Text -> if (like.link == null) into += addresses(child.literal, like) else into += like.copy(text = child.literal)
        is Code -> into += like.copy(text = child.literal, code = true)
        is HtmlInline -> into += like.copy(text = child.literal)
        is SoftLineBreak, is HardLineBreak -> into += like.copy(text = "\n")
        is Emphasis -> gather(child, like.copy(italic = true), into)
        is StrongEmphasis -> gather(child, like.copy(bold = true), into)
        is Link -> gather(child, like.copy(link = child.destination.takeIf(::isWeb)), into)
        is Image -> {
            val named = buildList { gather(child, like, this) }.joinToString("") { it.text }
            into += like.copy(text = "[picture: ${named.ifEmpty { "no name" }}]")
        }
        else -> gather(child, like, into)
    }
}

fun isWeb(address: String) =
    address.startsWith("https://", ignoreCase = true) || address.startsWith("http://", ignoreCase = true)

private val ADDRESS = Regex("""https?://[^\s<>"]*[^\s<>".,;:!?'*_)\]]""", RegexOption.IGNORE_CASE)

/** Web addresses written out are links too. */
private fun addresses(text: String, like: Span): List<Span> = buildList {
    var from = 0
    for (found in ADDRESS.findAll(text)) {
        if (found.range.first > from) add(like.copy(text = text.substring(from, found.range.first)))
        add(like.copy(text = found.value, link = found.value))
        from = found.range.last + 1
    }
    if (from < text.length) add(like.copy(text = text.substring(from)))
}
