package org.roste.roundtable

import android.content.ClipData
import android.net.Uri
import android.os.Build
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Column
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.ClipEntry
import androidx.compose.ui.platform.LocalClipboard
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONObject
import java.io.IOException

/** A whole conversation written out, and the name its file gets. */
data class Exported(val name: String, val text: String)

fun exported(all: JSONObject) = Exported(all.getString("name"), all.getString("text"))

/** As the engine names them, with what they are for. */
private val WRITTEN_AS = listOf("markdown" to "Markdown, to read", "json" to "JSON, with everything, to import again")

/** Android ends an app that puts about a megabyte on the clipboard, at two bytes a letter. */
private const val CLIP = 400_000

private suspend fun Connection.exported(id: Long, format: String): Exported = try {
    exported(export(id, format) as JSONObject)
} catch (e: Refusal) {
    throw if (e.message == "a phone cannot do that (export)") {
        Refusal("The app on the computer is too old for this. Update Voice Roundtable there.")
    } else e
}

/** Copies a conversation, or saves it to a file: asks for the format first. To be kept by a screen, not a row that may go. */
@Composable
fun rememberExport(app: App, doing: Doing): (id: Long, copy: Boolean) -> Unit {
    var asking by remember { mutableStateOf<Pair<Long, Boolean>?>(null) }
    var got by remember { mutableStateOf<Exported?>(null) }
    // Android may end the app while the place is picked: then it is asked for again.
    var saving by rememberSaveable { mutableStateOf<Long?>(null) }
    var format by rememberSaveable { mutableStateOf("") }
    val clipboard = LocalClipboard.current
    val save = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("application/octet-stream")) { to: Uri? ->
        val (id, held) = saving to got
        saving = null
        got = null
        if (to != null && id != null) doing {
            val bytes = (held ?: exported(id, format)).text.toByteArray()
            try {
                withContext(Dispatchers.IO) {
                    val out = app.contentResolver.openOutputStream(to, "wt") ?: throw IOException()
                    out.use { it.write(bytes) }
                }
            } catch (_: IOException) {
                throw Refusal("The file could not be written.")
            }
            doing.say("Exported.")
        }
    }
    asking?.let { (id, copy) ->
        AlertDialog(
            onDismissRequest = { asking = null },
            title = { Text(if (copy) "Copy the conversation as" else "Export the conversation as") },
            text = {
                Column {
                    for ((each, label) in WRITTEN_AS) DropdownMenuItem({ Text(label) }, {
                        asking = null
                        doing {
                            val all = exported(id, each)
                            if (!copy) {
                                got = all
                                saving = id
                                format = each
                                save.launch(all.name)
                            } else {
                                if (all.text.length > CLIP) throw Refusal("It is too long to copy. Export it to a file.")
                                clipboard.setClipEntry(ClipEntry(ClipData.newPlainText(all.name, all.text)))
                                // Later ones say so themselves.
                                if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) doing.say("Copied.")
                            }
                        }
                    })
                }
            },
            confirmButton = { TextButton(onClick = { asking = null }) { Text("Cancel") } },
        )
    }
    return { id, copy -> asking = id to copy }
}

/** The two of them in a conversation's menu. */
@Composable
fun ExportItems(id: Long, close: () -> Unit, export: (id: Long, copy: Boolean) -> Unit) {
    DropdownMenuItem({ Text("Copy conversation") }, {
        close()
        export(id, true)
    }, leadingIcon = { Glyph(R.drawable.ic_copy) })
    DropdownMenuItem({ Text("Export") }, {
        close()
        export(id, false)
    }, leadingIcon = { Glyph(R.drawable.ic_download) })
}
