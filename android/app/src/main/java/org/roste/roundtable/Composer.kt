package org.roste.roundtable

import android.net.Uri
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Checkbox
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.SuggestionChip
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import org.json.JSONArray
import org.json.JSONObject

/** The commands the computer reads in a message, and whether each is whole without more. */
private val COMMANDS = listOf(
    Triple("me", "you do something", false),
    Triple("it", "something happens", false),
    Triple("ooc", "out of character", false),
    Triple("roll", "roll dice", true),
    Triple("vote", "all vote, then see", false),
    Triple("remind", "tell me later", false),
    Triple("to", "to one alone", false),
    Triple("next", "let them go on", true),
)

/** A seat's tag: its name without spaces. */
fun tagOf(name: String) = name.filter { it.isLetterOrDigit() }

/** Something to put in place of what is being typed, from `from` to the cursor. */
data class Offer(val label: String, val from: Int, val text: String)

/** What to offer after `before`, the text up to the cursor. */
fun offers(before: String, cast: List<String>, groups: List<String>, spaced: Boolean): List<Offer> {
    val names = cast.map(::tagOf)
    val all = names + groups.map(::tagOf)
    Regex("""^/(\p{L}*)$""").find(before)?.let { found ->
        val typed = found.groupValues[1].lowercase()
        return COMMANDS.filter { (name, _, bare) -> name.startsWith(typed) && !(bare && name == typed) }
            .map { (name, hint, bare) -> Offer("/$name  $hint", 0, if (bare) "/$name" else "/$name ") }
    }
    Regex("""^/(to|next)\s+@?([\p{L}\p{N}]*)$""", RegexOption.IGNORE_CASE).find(before)?.let { found ->
        val typed = found.groupValues[2]
        return (if (found.groupValues[1].equals("to", ignoreCase = true)) all else names)
            .filter { it.startsWith(typed, ignoreCase = true) && it != typed }
            .map { Offer(it, before.length - typed.length, "$it ") }
    }
    Regex("""(?<![\p{L}\p{N}])@([\p{L}\p{N}]*)$""").find(before)?.let { found ->
        val typed = found.groupValues[1]
        return (all + EVERYONE).filter { it.startsWith(typed, ignoreCase = true) && it != typed }
            .map { Offer("@$it", found.range.first, if (spaced) "@$it " else "@$it") }
    }
    return emptyList()
}

@Composable
fun Composer(
    table: Table,
    draft: Draft,
    write: (Draft) -> Unit,
    connected: Boolean,
    doing: Doing,
    modifier: Modifier,
    sent: () -> Unit,
) {
    val context = LocalContext.current
    val colours = MaterialTheme.colorScheme
    var sending by remember { mutableStateOf(false) }
    // What is there once an answer has come, not when it was asked for.
    val latest by rememberUpdatedState(draft)
    val writeNow by rememberUpdatedState(write)
    val fill = { text: String -> writeNow(latest.copy(text = TextFieldValue(text, TextRange(text.length)))) }
    val here = table.cast.map { it.name }
    val to = draft.to.filter { it in here }
    val picker = rememberLauncherForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) { picked: List<Uri> ->
        doing {
            for (uri in picked) {
                val (name, bytes) = readPicked(context, uri)
                attach(name, bytes)
            }
        }
    }
    val say = { answer: Boolean ->
        val text = draft.text.text
        sending = true
        doing {
            try {
                ask("say", JSONObject().put("to", JSONArray(to)).put("text", text).put("answer", answer))
                // What was typed on while it was sent stays.
                fill(latest.text.text.removePrefix(text))
                sent()
            } finally {
                sending = false
            }
        }
    }
    val ready = connected && !sending && (draft.text.text.isNotBlank() || table.attached.isNotEmpty())

    Surface(modifier, color = colours.surface) {
        Column(Modifier.fillMaxWidth().padding(8.dp, 4.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
            table.queued.forEachIndexed { index, text ->
                Queued(text, now = { doing { ask("send_now", JSONObject().put("index", index)) } }) {
                    doing {
                        val back = ask("unqueue", JSONObject().put("index", index)) as? String
                        if (back != null) fill(listOf(back, latest.text.text).filter { it.isNotBlank() }.joinToString("\n"))
                    }
                }
            }
            val before = draft.text.text.take(draft.text.selection.start)
            val offers = offers(before, here, table.groups, table.spaced)
            if (offers.isNotEmpty()) Sideways {
                for (offer in offers) SuggestionChip({
                    val text = before.take(offer.from) + offer.text
                    val rest = draft.text.text.substring(before.length)
                    write(draft.copy(text = TextFieldValue(text + rest, TextRange(text.length))))
                }, { Text(offer.label) })
            }
            if (table.attached.isNotEmpty()) Sideways {
                table.attached.forEachIndexed { index, file ->
                    Chip(file.name, file.size, drop = { doing { ask("unattach", JSONObject().put("index", index)) } })
                }
            }
            if (here.isNotEmpty()) To(table.cast, to) { write(draft.copy(to = it)) }
            Row(verticalAlignment = Alignment.Bottom) {
                IconButton(onClick = { picker.launch(arrayOf("*/*")) }, enabled = connected) {
                    Icon(painterResource(R.drawable.ic_paperclip), "Attach files")
                }
                OutlinedTextField(
                    draft.text,
                    { write(draft.copy(text = it)) },
                    Modifier.weight(1f),
                    placeholder = { Text(if (to.isEmpty()) "Message" else "Private message") },
                    shape = RoundedCornerShape(22.dp),
                    maxLines = 6,
                    keyboardOptions = KeyboardOptions(KeyboardCapitalization.Sentences),
                )
                Send(ready, say)
            }
        }
    }
}

/** Sends; held down, it offers to add the message without asking for an answer. */
@Composable
private fun Send(ready: Boolean, say: (Boolean) -> Unit) {
    val colours = MaterialTheme.colorScheme
    var menu by remember { mutableStateOf(false) }
    Box(
        Modifier.padding(start = 6.dp, bottom = 4.dp).size(48.dp).clip(CircleShape)
            .background(if (ready) colours.primary else colours.surfaceContainerHighest)
            .combinedClickable(ready, onLongClick = { menu = true }, onClick = { say(true) }),
        Alignment.Center,
    ) {
        val tint = if (ready) colours.onPrimary else colours.onSurfaceVariant
        Icon(painterResource(R.drawable.ic_send_horizontal), "Send", Modifier.size(20.dp), tint)
        DropdownMenu(menu, { menu = false }) {
            DropdownMenuItem({ Text("Add without asking for an answer") }, {
                menu = false
                say(false)
            })
        }
    }
}

@Composable
private fun Sideways(content: @Composable () -> Unit) = Row(
    Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()),
    horizontalArrangement = Arrangement.spacedBy(6.dp),
    verticalAlignment = Alignment.CenterVertically,
) { content() }

/** A message that waits for the reply in progress to end. */
@Composable
private fun Queued(text: String, now: () -> Unit, back: () -> Unit) {
    Row(verticalAlignment = Alignment.CenterVertically) {
        Text(
            "Waiting: $text",
            Modifier.weight(1f).padding(start = 8.dp),
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            style = MaterialTheme.typography.bodyMedium,
        )
        TextButton(onClick = now) { Text("Send now") }
        IconButton(onClick = back) { Icon(painterResource(R.drawable.ic_pencil), "Edit", Modifier.size(18.dp)) }
    }
}

/** Who the message goes to: everyone, or some alone, each their own copy. */
@Composable
private fun To(cast: List<Named>, to: List<String>, pick: (Set<String>) -> Unit) {
    var open by remember { mutableStateOf(false) }
    Box {
        TextButton(onClick = { open = true }) {
            Icon(painterResource(if (to.isEmpty()) R.drawable.ic_users else R.drawable.ic_lock), null, Modifier.size(16.dp))
            Text(
                if (to.isEmpty()) "To everyone" else "To ${to.joinToString()} alone",
                Modifier.padding(horizontal = 6.dp),
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Icon(painterResource(R.drawable.ic_chevron_down), null, Modifier.size(16.dp))
        }
        DropdownMenu(open, { open = false }) {
            DropdownMenuItem({ Text("Everyone") }, {
                open = false
                pick(emptySet())
            }, leadingIcon = { Icon(painterResource(R.drawable.ic_users), null) })
            for (seat in cast) {
                val on = seat.name in to
                val turn = { pick(if (on) to.toSet() - seat.name else to.toSet() + seat.name) }
                DropdownMenuItem(
                    { Text("${seat.name} alone", color = seatColour(seat.colour)) },
                    turn,
                    leadingIcon = { Checkbox(on, { turn() }) },
                    trailingIcon = { Badge(seat, 28) },
                )
            }
        }
    }
}
