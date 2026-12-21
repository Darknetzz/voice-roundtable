package org.roste.roundtable

import android.content.res.AssetManager
import androidx.annotation.DrawableRes
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.PathFillType
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.PathParser
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.unit.dp
import org.w3c.dom.Element
import java.io.InputStream
import java.util.concurrent.ConcurrentHashMap
import javax.xml.parsers.DocumentBuilderFactory

// The icons a seat may have are the window's own SVG files (`tauri/ui/icons`), in the app as assets.

private val NAME = Regex("((lucide|brands)/)?[a-z0-9-]+")
private val SCALE = Regex("scale\\(([\\d.]+)\\)")

/** What was read: none for a file that is not there or cannot be drawn. */
private val read = ConcurrentHashMap<String, Result<ImageVector>>()

/** Finding one takes far longer than reading an icon. */
private val parsers by lazy { DocumentBuilderFactory.newInstance() }

fun isIcon(name: String) = NAME.matches(name)

/** A seat's icon by the name the computer has for it, such as `lucide/cat`: null for one this app does not have. */
private fun seatIcon(assets: AssetManager, name: String): ImageVector? =
    if (!isIcon(name)) null
    else read.getOrPut(name) { runCatching { assets.open("$name.svg").use { svg(name, it) } } }.getOrNull()

@Composable
fun seatIcon(name: String?): ImageVector? = name?.let { seatIcon(LocalContext.current.assets, it) }

/** An icon of the app's own beside a word. */
@Composable
fun Glyph(@DrawableRes icon: Int, modifier: Modifier = Modifier) = Icon(painterResource(icon), null, modifier)

/** What a button says, after its icon. */
@Composable
fun Labelled(@DrawableRes icon: Int, text: String) {
    Glyph(icon, Modifier.size(18.dp))
    Text(text, Modifier.padding(start = 8.dp))
}

/**
 * A picture from an SVG file, as far as the icons use the format. It has one colour, given as it is
 * drawn: only how solid each shape is counts, as with the window's masks.
 */
fun svg(name: String, file: InputStream): ImageVector {
    val root = parsers.newDocumentBuilder().parse(file).documentElement
    check(root.getAttribute("viewBox") == "0 0 24 24") { "not 24 by 24" }
    val into = ImageVector.Builder(name, 24.dp, 24.dp, 24f, 24f)
    into.shapes(root, Pen(null, null, 1f, 1f).within(root))
    return into.build()
}

/** How a shape is drawn, handed down from what it is in. */
private data class Pen(val fill: String?, val stroke: String?, val width: Float, val solid: Float, val evenOdd: Boolean = false) {
    fun within(it: Element) = Pen(
        it.text("fill") ?: fill,
        it.text("stroke") ?: stroke,
        it.number("stroke-width", width),
        // Close to the format: an opacity of a group is each shape's.
        solid * it.number("opacity", 1f),
        it.text("fill-rule")?.let { rule -> rule == "evenodd" } ?: evenOdd,
    )
}

private fun ImageVector.Builder.shapes(parent: Element, pen: Pen) {
    val nodes = parent.childNodes
    for (each in (0 until nodes.length).map(nodes::item).filterIsInstance<Element>()) when (each.tagName) {
        // Gradients are drawn as one colour, and the clips and masks are of the whole picture.
        "title", "defs", "mask" -> {}
        "g" -> {
            val scale = each.text("transform")?.let { checkNotNull(SCALE.matchEntire(it)) { "transform $it" }.groupValues[1].toFloat() } ?: 1f
            addGroup(scaleX = scale, scaleY = scale)
            shapes(each, pen.within(each))
            clearGroup()
        }
        else -> shape(each, pen.within(each))
    }
}

private fun ImageVector.Builder.shape(it: Element, pen: Pen) {
    val ink = SolidColor(Color.Black)
    val filled = pen.fill != "none"
    val drawn = pen.stroke != null && pen.stroke != "none"
    addPath(
        PathParser().parsePathString(outline(it)).toNodes(),
        if (pen.evenOdd) PathFillType.EvenOdd else PathFillType.NonZero,
        fill = ink.takeIf { filled },
        fillAlpha = pen.solid * it.number("fill-opacity", 1f),
        stroke = ink.takeIf { drawn },
        strokeAlpha = pen.solid,
        strokeLineWidth = pen.width,
        strokeLineCap = StrokeCap.Round,
        strokeLineJoin = StrokeJoin.Round,
    )
}

/** A shape as path data. */
private fun outline(it: Element): String {
    val n = { name: String -> it.number(name, 0f) }
    return when (it.tagName) {
        "path" -> it.getAttribute("d")
        "line" -> "M${n("x1")} ${n("y1")}L${n("x2")} ${n("y2")}"
        "polyline" -> "M" + it.getAttribute("points")
        "polygon" -> "M" + it.getAttribute("points") + "Z"
        "circle" -> oval(n("cx"), n("cy"), n("r"), n("r"))
        "ellipse" -> oval(n("cx"), n("cy"), n("rx"), n("ry"))
        "rect" -> {
            val (w, h) = n("width") to n("height")
            val rx = it.number("rx", n("ry")).coerceAtMost(w / 2)
            val ry = it.number("ry", rx).coerceAtMost(h / 2)
            val turn = { x: Float, y: Float -> "a$rx $ry 0 0 1 $x $y" }
            "M${n("x") + rx} ${n("y")}h${w - 2 * rx}${turn(rx, ry)}v${h - 2 * ry}${turn(-rx, ry)}" +
                "h${2 * rx - w}${turn(-rx, -ry)}v${2 * ry - h}${turn(rx, -ry)}Z"
        }
        else -> error("no path for <${it.tagName}>")
    }
}

private fun oval(x: Float, y: Float, rx: Float, ry: Float) =
    "M${x - rx} ${y}a$rx $ry 0 1 0 ${2 * rx} 0a$rx $ry 0 1 0 ${-2 * rx} 0Z"

private fun Element.text(name: String): String? = getAttribute(name).ifEmpty { null }
private fun Element.number(name: String, none: Float): Float = text(name)?.toFloat() ?: none
