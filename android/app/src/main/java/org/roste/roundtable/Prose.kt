package org.roste.roundtable

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.LocalTextStyle
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ProvideTextStyle
import androidx.compose.material3.Text
import androidx.compose.material3.VerticalDivider
import androidx.compose.runtime.Composable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.LinkAnnotation
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextLinkStyles
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.withLink
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp

private val TAG = Regex("""(?<![\p{L}\p{N}])@([\p{L}\p{N}]+)""")

/** The seats whose names open their page, those who left as well, and what opens it. */
class People(seats: List<Named>, val open: (name: String) -> Unit) {
    private val names = seats.associate { tagOf(it.name).lowercase() to it.name }

    /** What a touch on this name or tag does: nothing for yours, a group's or everyone's. */
    fun opener(name: String): (() -> Unit)? = names[tagOf(name).lowercase()]?.let { { open(it) } }
}

/** None where names are only text. */
val LocalPeople = compositionLocalOf<People?> { null }

/** `text`, which names a seat: a touch opens its page. */
fun AnnotatedString.Builder.seat(name: String, text: String, look: SpanStyle, people: People?) {
    val open = people?.opener(name)
    if (open == null) withStyle(look) { append(text) }
    else withLink(LinkAnnotation.Clickable(name, TextLinkStyles(look)) { open() }) { append(text) }
}

/** A message's text. `ending` is the tag it ended on, which was taken out of it. */
@Composable
fun Prose(
    text: String,
    tags: Map<String, Color>,
    modifier: Modifier = Modifier,
    ending: Pair<String, Color>? = null,
    style: TextStyle = LocalTextStyle.current,
) {
    val blocks = remember(text) { markdown(text) }
    Column(modifier, verticalArrangement = Arrangement.spacedBy(8.dp)) {
        val last = blocks.lastOrNull() as? Block.Para
        ProvideTextStyle(style) {
            for (block in blocks) Drawn(block, tags, ending.takeIf { block === last })
            if (ending != null && last == null) Text(styled(emptyList(), tags, ending))
        }
    }
}

@Composable
private fun Drawn(block: Block, tags: Map<String, Color>, ending: Pair<String, Color>? = null) {
    val type = MaterialTheme.typography
    val colours = MaterialTheme.colorScheme
    when (block) {
        is Block.Para -> Text(styled(block.spans, tags, ending), Modifier.fillMaxWidth())
        is Block.Title -> Text(
            styled(block.spans, tags),
            style = when (block.level) {
                1 -> type.titleLarge
                2 -> type.titleMedium
                else -> LocalTextStyle.current
            },
            fontWeight = FontWeight.Bold,
        )
        is Block.Listing -> Text(
            block.text,
            Modifier.fillMaxWidth().background(colours.surfaceContainerLowest, RoundedCornerShape(6.dp))
                .horizontalScroll(rememberScrollState()).padding(10.dp),
            style = type.bodyMedium,
            fontFamily = FontFamily.Monospace,
            softWrap = false,
        )
        is Block.Quote -> Row(Modifier.height(IntrinsicSize.Min)) {
            VerticalDivider(Modifier.fillMaxHeight(), 3.dp, colours.outline)
            Column(Modifier.padding(start = 10.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                block.blocks.forEach { Drawn(it, tags) }
            }
        }
        is Block.Items -> Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
            block.items.forEachIndexed { index, item ->
                Row {
                    Text(block.first?.let { "${it + index}." } ?: "•", Modifier.widthIn(min = 20.dp).padding(end = 6.dp))
                    Column(verticalArrangement = Arrangement.spacedBy(4.dp)) { item.forEach { Drawn(it, tags) } }
                }
            }
        }
        is Block.Grid -> Column(
            Modifier.horizontalScroll(rememberScrollState()).border(1.dp, colours.outlineVariant).width(IntrinsicSize.Max),
        ) {
            block.rows.forEachIndexed { index, row ->
                if (index > 0) HorizontalDivider()
                Row(Modifier.height(IntrinsicSize.Min)) {
                    // As wide as one another: a table's columns cannot be measured apart from here.
                    for (cell in row) Text(
                        styled(cell, tags),
                        Modifier.weight(1f).widthIn(max = 220.dp).padding(8.dp, 5.dp),
                        style = type.bodyMedium,
                        fontWeight = if (index == 0) FontWeight.Bold else null,
                    )
                }
            }
        }
        Block.Rule -> HorizontalDivider()
    }
}

@Composable
private fun styled(spans: List<Span>, tags: Map<String, Color>, ending: Pair<String, Color>? = null): AnnotatedString {
    val colours = MaterialTheme.colorScheme
    val (accent, code, text) = Triple(colours.primary, colours.surfaceContainerHighest, LocalContentColor.current)
    val people = LocalPeople.current
    return remember(spans, tags, ending, accent, code, text, people) {
        buildAnnotatedString {
            for (span in spans) {
                val look = SpanStyle(
                    fontWeight = if (span.bold) FontWeight.Bold else null,
                    fontStyle = if (span.italic) FontStyle.Italic else null,
                    fontFamily = if (span.code) FontFamily.Monospace else null,
                    background = if (span.code) code else Color.Unspecified,
                )
                withStyle(look) {
                    when {
                        span.link != null -> withLink(LinkAnnotation.Url(span.link, LINK.copy(LINK.style?.copy(color = accent)))) {
                            append(span.text)
                        }
                        span.code -> append(span.text)
                        else -> tagged(span.text, tags, text, people)
                    }
                }
            }
            if (ending != null) {
                if (spans.isNotEmpty()) append(" ")
                seat(ending.first, "@${ending.first}", SpanStyle(ending.second, fontWeight = FontWeight.SemiBold), people)
            }
        }
    }
}

private val LINK = TextLinkStyles(SpanStyle(textDecoration = TextDecoration.Underline))

private fun TextLinkStyles.copy(style: SpanStyle?) = TextLinkStyles(style)

/** The text with each `@tag` that names somebody in their colour. */
private fun AnnotatedString.Builder.tagged(text: String, tags: Map<String, Color>, plain: Color, people: People?) {
    var from = 0
    for (found in TAG.findAll(text)) {
        val name = found.groupValues[1].lowercase()
        val colour = tags[name] ?: plain.takeIf { name == EVERYONE } ?: continue
        append(text.substring(from, found.range.first))
        seat(name, found.value, SpanStyle(colour, fontWeight = FontWeight.SemiBold), people)
        from = found.range.last + 1
    }
    append(text.substring(from))
}

const val EVERYONE = "everyone"

/** For places that hold one line. */
val TextStyle.tight get() = copy(lineHeight = fontSize * 1.2f)
