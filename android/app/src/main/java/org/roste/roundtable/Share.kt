package org.roste.roundtable

import android.content.Intent
import android.net.Uri
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.core.content.IntentCompat

/** What another app shared: text for the message box and files to attach, by their addresses. */
data class Shared(val text: String, val files: List<String>)

/** Something shared on its way to a conversation: the first one opened after number `after`. */
data class Placing(val shared: Shared, val after: Int)

/** As many files as a message takes, and as much text. */
private const val FILES = 8
private const val CHARS = 100_000

/**
 * What to make of something shared, or null for nothing. Only what another app hands out itself (`content:`) is
 * taken: a path could name a file of this app's own.
 */
fun sharedOf(title: String?, text: String?, files: List<String>): Shared? {
    val said = text.orEmpty().trim()
    // A page's title comes beside its address.
    val whole = if (title.isNullOrBlank() || title.trim() in said) said else "${title.trim()}\n$said".trim()
    val taken = files.filter { it.startsWith("content://") }.distinct().take(FILES)
    // A file's name often comes as its title: it has that already.
    val shared = Shared((if (said.isEmpty() && taken.isNotEmpty()) "" else whole).take(CHARS), taken)
    return shared.takeIf { it.text.isNotEmpty() || it.files.isNotEmpty() }
}

/** What an intent of Android's Share brings. Another app wrote it, so it may hold anything. */
fun readShared(intent: Intent): Shared? = runCatching {
    val files = when (intent.action) {
        Intent.ACTION_SEND -> listOfNotNull(IntentCompat.getParcelableExtra(intent, Intent.EXTRA_STREAM, Uri::class.java))
        Intent.ACTION_SEND_MULTIPLE ->
            IntentCompat.getParcelableArrayListExtra(intent, Intent.EXTRA_STREAM, Uri::class.java).orEmpty().filterNotNull()
        else -> return null
    }
    val text = { name: String -> intent.getCharSequenceExtra(name)?.toString() }
    sharedOf(text(Intent.EXTRA_SUBJECT), text(Intent.EXTRA_TEXT), files.map { it.toString() })
}.getOrNull()

/** What was typed, and what was shared below it. */
fun joined(typed: String, shared: String) = listOf(typed, shared).filter { it.isNotBlank() }.joinToString("\n")

/** Over the list of conversations while something shared waits for one. */
@Composable
fun SharedNote(shared: Shared, cancel: () -> Unit) {
    BackHandler(onBack = cancel)
    val what = when (shared.files.size) {
        0 -> "the text you shared"
        1 -> "the file you shared"
        else -> "the ${shared.files.size} files you shared"
    }
    Surface(
        Modifier.fillMaxWidth().padding(16.dp, 8.dp),
        color = MaterialTheme.colorScheme.primaryContainer,
        shape = MaterialTheme.shapes.medium,
    ) {
        Row(
            Modifier.padding(start = 16.dp, end = 4.dp, top = 4.dp, bottom = 4.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text("Pick a conversation for $what, or start one with +. Nothing is sent until you press Send.", Modifier.weight(1f))
            TextButton(onClick = cancel) { Text("Cancel") }
        }
    }
}
