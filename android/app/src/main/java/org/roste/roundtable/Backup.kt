package org.roste.roundtable

import android.content.Context
import android.net.Uri
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.io.File
import java.io.InputStream
import java.io.OutputStream
import java.time.LocalDate

/** Backing up and restoring what is on this phone, to and from a file picked in Android's own way. */
@Composable
fun Backups(app: App, doing: Doing, restored: () -> Unit) {
    // What is going on, said in its row.
    var now by remember { mutableStateOf<String?>(null) }
    val run = { what: String, work: suspend () -> String ->
        now = what
        app.launch {
            doing.say(runCatching { work() }.getOrElse { it.message ?: "It did not work." })
            now = null
            restored()
        }
    }
    val save = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument(ZIP)) { to: Uri? ->
        if (to != null) run("Backing up…") {
            backUp(app, to)
            "Backed up. Keep the file somewhere other than on this phone."
        }
    }
    val load = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { from: Uri? ->
        if (from != null) run("Restoring…") { restore(app, from) }
    }
    Heading("Backup")
    Hint("Everything is on this phone alone: removing the app deletes it. A backup is a file with all of it but the keys, which you type again after restoring.")
    Leads("Back up", now ?: "Into a file you pick a place for", { Glyph(R.drawable.ic_download) }) {
        if (now == null) save.launch("Roundtable backup ${LocalDate.now()}.zip")
    }
    Leads("Restore", now ?: "Adds what is not here, and changes nothing that is", { Glyph(R.drawable.ic_rotate_ccw) }) {
        // Some file managers do not know a zip for one.
        if (now == null) load.launch(arrayOf(ZIP, "application/x-zip-compressed", "application/octet-stream"))
    }
}

private const val ZIP = "application/zip"

private suspend fun backUp(context: Context, to: Uri) = passing(context) { file ->
    Native.backup(file.path)
    val out: OutputStream = context.contentResolver.openOutputStream(to, "wt") ?: error("The file could not be written.")
    out.use { file.inputStream().use { from -> from.copyTo(it) } }
}

private suspend fun restore(context: Context, from: Uri): String = passing(context) { file ->
    val read: InputStream = context.contentResolver.openInputStream(from) ?: error("The file could not be read.")
    read.use { file.outputStream().use { to -> it.copyTo(to) } }
    Native.restore(file.path)
}

/** The engine knows files only by their path, and Android gives none: a copy goes between, and is gone after. */
private suspend fun <T> passing(context: Context, work: (File) -> T): T = withContext(Dispatchers.IO) {
    val file = File.createTempFile("backup", ".zip", context.cacheDir)
    try {
        work(file)
    } finally {
        file.delete()
    }
}
