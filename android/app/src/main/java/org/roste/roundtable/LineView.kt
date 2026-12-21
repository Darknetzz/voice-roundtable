package org.roste.roundtable

import android.content.ClipData
import android.text.format.DateUtils
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Button
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.compositeOver
import androidx.compose.ui.platform.ClipEntry
import androidx.compose.ui.platform.LocalClipboard
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch
import java.util.Locale

/** What the user wants done about a line. */
sealed interface Act {
    data class Reply(val alone: Boolean) : Act

    /** A request to the computer about this line. */
    data class Ask(val what: String) : Act
}

/** How long ago `at` was: never "0 minutes". */
private fun ago(at: Long, now: Long): String {
    if (now - at < 45_000) return "just now"
    val then = minOf(at, now - DateUtils.MINUTE_IN_MILLIS)
    return DateUtils.getRelativeTimeSpanString(then, now, DateUtils.MINUTE_IN_MILLIS, DateUtils.FORMAT_ABBREV_RELATIVE).toString()
}

/** A count of tokens: 950, 12.4k, 1.2M. */
private fun short(n: Long) = when {
    n < 1000 -> "$n"
    n < 999_950 -> "%.1fk".format(Locale.ROOT, n / 1000.0)
    else -> "%.1fM".format(Locale.ROOT, n / 1e6)
}

@Composable
fun LineView(
    app: App,
    conversation: Long?,
    line: Line,
    picture: String,
    tags: Map<String, Color>,
    now: Long,
    mayRun: Boolean,
    act: (Act) -> Unit,
) {
    val weak = MaterialTheme.colorScheme.onSurfaceVariant
    val small = MaterialTheme.typography.bodyMedium
    val colour = seatColour(line.colour)
    val whoDid = { did: String ->
        buildAnnotatedString {
            withStyle(SpanStyle(colour, fontWeight = FontWeight.SemiBold)) { append(line.name) }
            append(did)
        }
    }
    when (line.kind) {
        "note" -> Column {
            Text(line.text, color = weak, style = small)
            if (line.retry) TextButton(onClick = { act(Act.Ask("retry")) }) { Labelled(R.drawable.ic_rotate_ccw, "Try again") }
        }
        "joined", "left" -> Text(whoDid(" ${line.kind}"), color = weak, style = small)
        "tool" -> Text(
            whoDid(" used ${line.text}"),
            color = if ("(failed:" in line.text) MaterialTheme.colorScheme.error else weak,
            style = small,
        )
        "brief" ->
            if (line.text.isEmpty()) Text("Instructions taken away", color = weak, style = small)
            else Fold("Instructions set") { Text(line.text, color = weak, style = small) }
        "task" -> Task(line, whoDid(" → work in ${line.project}"), mayRun, act)
        else -> Message(app, conversation, line, picture, colour, tags, now, act)
    }
}

/** Something under a word that opens it. */
@Composable
private fun Fold(label: String, content: @Composable () -> Unit) {
    var open by rememberSaveable { mutableStateOf(false) }
    val weak = MaterialTheme.colorScheme.onSurfaceVariant
    Column {
        Row(Modifier.clickable { open = !open }.padding(vertical = 4.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(label, color = weak, style = MaterialTheme.typography.bodyMedium)
            Icon(painterResource(R.drawable.ic_chevron_down), if (open) "Close" else "Open", Modifier.size(16.dp), weak)
        }
        if (open) content()
    }
}

private val JOBS = mapOf(
    "asked" to "Waiting for you",
    "running" to "Running…",
    "done" to "Done",
    "failed" to "Failed",
    "dropped" to "Not run",
)

@Composable
private fun Task(line: Line, head: AnnotatedString, mayRun: Boolean, act: (Act) -> Unit) {
    val colours = MaterialTheme.colorScheme
    val type = MaterialTheme.typography
    Column(
        Modifier.fillMaxWidth().background(colours.surfaceContainer, RoundedCornerShape(12.dp)).padding(12.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Text(head, Modifier.weight(1f), style = type.bodyMedium)
            val state = if (line.job == "failed") colours.error else colours.onSurfaceVariant
            Text(JOBS[line.job].orEmpty(), color = state, style = type.bodyMedium)
        }
        // A model wrote it: shown as it is.
        Text(line.text)
        when (line.job) {
            "asked" -> {
                if (!mayRun) Text(
                    "Run it on the computer, or let this phone run work there, under Settings, Phone.",
                    color = colours.onSurfaceVariant,
                    style = type.bodySmall,
                )
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    if (mayRun) Button(onClick = { act(Act.Ask("run_task")) }) { Labelled(R.drawable.ic_play, "Run") }
                    OutlinedButton(onClick = { act(Act.Ask("drop_task")) }) { Labelled(R.drawable.ic_x, "Don't run") }
                }
            }
            "running" -> OutlinedButton(onClick = { act(Act.Ask("drop_task")) }) { Labelled(R.drawable.ic_square, "Stop") }
        }
    }
}

@Composable
private fun Message(
    app: App,
    conversation: Long?,
    line: Line,
    picture: String,
    colour: Color,
    tags: Map<String, Color>,
    now: Long,
    act: (Act) -> Unit,
) {
    var menu by remember { mutableStateOf(false) }
    val clipboard = LocalClipboard.current
    val scope = rememberCoroutineScope()
    val colours = MaterialTheme.colorScheme
    val type = MaterialTheme.typography
    // What happens is nobody's: across the transcript, without a name.
    val scene = line.deed == "happened" && !line.locked
    val bare = scene || line.kind == "aside"
    val back = when {
        bare -> Color.Transparent
        line.colour == null -> colours.surfaceContainer
        else -> colour.copy(alpha = 0.1f).compositeOver(colours.surface)
    }
    Box {
        Column(
            Modifier.fillMaxWidth().background(back, RoundedCornerShape(12.dp))
                .combinedClickable(interactionSource = null, indication = null, onLongClick = { menu = true }, onClick = {})
                .padding(if (bare) 4.dp else 12.dp, if (bare) 4.dp else 10.dp),
            verticalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            if (!scene) FlowRow(
                Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(6.dp),
                itemVerticalAlignment = Alignment.CenterVertically,
            ) {
                val weak = colours.onSurfaceVariant
                val small = type.labelMedium
                val head = if (line.kind == "worked") "${line.name} in ${line.project}" else line.name
                // As in the window: a seat's icon, or your picture or initials.
                when {
                    line.kind == "worked" -> {}
                    line.kind == "me" && picture.isNotEmpty() -> Text(picture, style = type.titleSmall)
                    else -> Badge(Named(line.name, line.colour, line.icon), 24)
                }
                Text(head, color = colour, fontWeight = FontWeight.SemiBold, style = type.titleSmall)
                line.plays?.let { Text(it, color = weak, style = small) }
                if (line.link.isNotEmpty()) Text(line.link, color = weak, style = small)
                line.other?.let { Text(it.name, color = seatColour(it.colour), style = type.titleSmall) }
                if (line.locked) Icon(painterResource(R.drawable.ic_lock), "Private", Modifier.size(13.dp), weak)
                if (line.deed == "ooc") Text("Out of character", color = weak, style = small)
                line.at?.let { Text(ago(it, now), color = weak, style = small) }
                line.tokens?.let { Text("${short(it)} tokens", color = weak, style = small) }
            }
            line.thought?.let { Fold("Thinking") { Prose(it, tags) } }
            val ending = line.to?.let { it.name to if (it.colour == null) colours.onSurface else seatColour(it.colour) }
            val style = when {
                scene -> type.bodyLarge.copy(fontStyle = FontStyle.Italic, textAlign = TextAlign.Center)
                line.deed == "did" || line.deed == "happened" -> type.bodyLarge.copy(fontStyle = FontStyle.Italic)
                else -> type.bodyLarge
            }
            if (line.text.isNotEmpty() || ending != null) Prose(line.text, tags, Modifier.fillMaxWidth(), ending, style)
            if (line.files.isNotEmpty()) Files(app, conversation, line.files)
        }
        DropdownMenu(menu, { menu = false }) {
            DropdownMenuItem({ Text("Copy") }, {
                menu = false
                scope.launch { clipboard.setClipEntry(ClipEntry(ClipData.newPlainText("Message", line.text))) }
            }, leadingIcon = { Icon(painterResource(R.drawable.ic_copy), null) })
            // A private message or a note is never replied to in front of everyone.
            line.who?.let { (name, _) ->
                if (line.kind == "model" && !line.locked) DropdownMenuItem({ Text("Reply, naming $name") }, {
                    menu = false
                    act(Act.Reply(alone = false))
                }, leadingIcon = { Icon(painterResource(R.drawable.ic_reply), null) })
                DropdownMenuItem({ Text("Reply to $name alone") }, {
                    menu = false
                    act(Act.Reply(alone = true))
                }, leadingIcon = { Icon(painterResource(R.drawable.ic_lock), null) })
            }
        }
    }
}
