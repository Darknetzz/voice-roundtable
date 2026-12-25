package org.roste.roundtable

import android.content.ClipData
import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.ImageDecoder
import android.net.Uri
import android.provider.OpenableColumns
import android.util.LruCache
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.ClipEntry
import androidx.compose.ui.platform.LocalClipboard
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONObject
import java.io.ByteArrayOutputStream
import java.io.IOException
import java.nio.ByteBuffer
import java.nio.charset.CharacterCodingException

private val PICTURE = Regex(""".*\.(png|jpe?g|gif|webp)""", RegexOption.IGNORE_CASE)

/** Longest side a picture is kept at, here and on its way to the computer when it is too large. */
private const val SIDE = 2048

/** What the computer takes of a picture, with some room, and of any file. */
private const val PICTURE_BYTES = 4_500_000
private const val FILE_BYTES = 20 * 1024 * 1024

/** The pictures shown lately, by conversation and name. */
private val pictures = object : LruCache<String, Bitmap>(48 * 1024 * 1024) {
    override fun sizeOf(key: String, value: Bitmap) = value.byteCount
}

/** A line's files: a picture as one, the rest by name, opened with a tap. Nothing a message links to is fetched. */
@Composable
fun Files(app: App, conversation: Long?, names: List<String>) {
    var open by rememberSaveable { mutableStateOf<String?>(null) }
    open?.let { FileBox(app, it) { open = null } }
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        for (name in names) if (PICTURE.matches(name)) Picture(app, conversation, name) else Chip(name, open = { open = name })
    }
}

@Composable
private fun Picture(app: App, conversation: Long?, name: String) {
    val key = "$conversation/$name"
    val picture by produceState(pictures[key], key) {
        if (value != null) return@produceState
        val bytes = runCatching { app.connection.ask("picture", JSONObject().put("name", name)) }.getOrNull() as? ByteArray
        value = bytes?.let { withContext(Dispatchers.Default) { small(it) } }?.also { pictures.put(key, it) }
    }
    var large by remember { mutableStateOf(false) }
    val shown = picture?.let { remember(it) { it.asImageBitmap() } } ?: return Chip(name)
    Image(
        shown,
        name,
        Modifier.widthIn(max = 260.dp).heightIn(max = 220.dp).clip(RoundedCornerShape(8.dp)).clickable { large = true },
    )
    if (large) Dialog({ large = false }, DialogProperties(usePlatformDefaultWidth = false)) {
        Box(Modifier.fillMaxSize().background(Color.Black).clickable { large = false }, Alignment.Center) {
            Image(shown, name, Modifier.fillMaxSize(), contentScale = ContentScale.Fit)
        }
    }
}

/** A file of a message: its text, as plain text whatever it holds, to read and copy, and any file to save. */
@Composable
private fun FileBox(app: App, name: String, close: () -> Unit) {
    var bytes by remember { mutableStateOf<ByteArray?>(null) }
    var text by remember { mutableStateOf<String?>(null) }
    var said by remember { mutableStateOf<String?>(null) }
    val clipboard = LocalClipboard.current
    LaunchedEffect(name) {
        try {
            val got = fetched(app, name)
            text = withContext(Dispatchers.Default) { textOf(got) }
            bytes = got
        } catch (e: Refusal) {
            said = e.message
        }
    }
    val save = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("application/octet-stream")) { to: Uri? ->
        // Android may have ended the app while the place was picked: then the file is asked for again.
        if (to != null) app.launch {
            said = try {
                val got = bytes ?: fetched(app, name)
                withContext(Dispatchers.IO) {
                    val out = app.contentResolver.openOutputStream(to, "wt") ?: throw IOException()
                    out.use { it.write(got) }
                }
                "Saved."
            } catch (e: Refusal) {
                e.message
            } catch (_: IOException) {
                "The file could not be written."
            }
        }
    }
    AlertDialog(
        onDismissRequest = close,
        title = { Text(name, maxLines = 2, overflow = TextOverflow.MiddleEllipsis) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                val read = text
                when {
                    read != null -> {
                        val pieces = remember(read) { pieces(read) }
                        LazyColumn(Modifier.fillMaxWidth().heightIn(max = 420.dp)) {
                            items(pieces) { Text(it, fontFamily = FontFamily.Monospace, style = MaterialTheme.typography.bodySmall) }
                        }
                    }
                    bytes != null -> Text("It cannot be shown here. Save it to open it in another app.")
                    said == null -> CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp)
                }
                said?.let { Text(it, color = MaterialTheme.colorScheme.onSurfaceVariant) }
            }
        },
        confirmButton = { TextButton(onClick = { save.launch(name) }, enabled = bytes != null) { Text("Save") } },
        dismissButton = {
            Row {
                text?.let {
                    TextButton(onClick = {
                        app.launch { clipboard.setClipEntry(ClipEntry(ClipData.newPlainText(name, it))) }
                    }) { Text("Copy") }
                }
                TextButton(onClick = close) { Text("Close") }
            }
        },
    )
}

private suspend fun fetched(app: App, name: String): ByteArray =
    app.connection.file(name) as? ByteArray ?: throw Refusal("$name did not come.")

/** The bytes as text, or null if they are none. */
fun textOf(bytes: ByteArray): String? = try {
    Charsets.UTF_8.newDecoder().decode(ByteBuffer.wrap(bytes)).toString().takeIf { '\u0000' !in it }?.removePrefix("\uFEFF")
} catch (_: CharacterCodingException) {
    null
}

/** Text in pieces short enough to be drawn as they come on screen: its lines, a very long one in several. */
fun pieces(text: String): List<String> = text.lines().flatMap { if (it.length <= PIECE) listOf(it) else it.chunked(PIECE) }

private const val PIECE = 1000

@Composable
fun Chip(name: String, size: String? = null, drop: (() -> Unit)? = null, open: (() -> Unit)? = null) {
    val colours = MaterialTheme.colorScheme
    val type = MaterialTheme.typography
    Row(
        Modifier.clip(RoundedCornerShape(8.dp)).background(colours.surfaceContainerHighest)
            .then(if (open != null) Modifier.clickable(role = Role.Button, onClick = open) else Modifier).padding(10.dp, 6.dp),
        horizontalArrangement = Arrangement.spacedBy(6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(painterResource(R.drawable.ic_paperclip), null, Modifier.size(14.dp), colours.onSurfaceVariant)
        Text(name, Modifier.widthIn(max = 180.dp), maxLines = 1, overflow = TextOverflow.MiddleEllipsis, style = type.bodyMedium)
        size?.let { Text(it, color = colours.onSurfaceVariant, style = type.bodySmall) }
        if (drop != null) {
            Icon(painterResource(R.drawable.ic_x), "Take $name off", Modifier.size(24.dp).clickable(onClick = drop).padding(4.dp))
        }
    }
}

/** A picture no larger than a screen needs, however large the file says it is. */
private fun small(bytes: ByteArray): Bitmap? {
    val size = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    BitmapFactory.decodeByteArray(bytes, 0, bytes.size, size)
    var by = 1
    while (maxOf(size.outWidth, size.outHeight) / by > SIDE) by *= 2
    return BitmapFactory.decodeByteArray(bytes, 0, bytes.size, BitmapFactory.Options().apply { inSampleSize = by })
}

/** A picked file as it goes to the computer: a picture it cannot take is made one it can. */
suspend fun readPicked(context: Context, uri: Uri): Pair<String, ByteArray> = withContext(Dispatchers.IO) {
    val content = context.contentResolver
    val name = content.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use {
        if (it.moveToFirst()) it.getString(0) else null
    } ?: "file"
    val picture = content.getType(uri).orEmpty().startsWith("image/") && !name.endsWith(".svg", ignoreCase = true)
    val most = if (picture) PICTURE_BYTES else FILE_BYTES
    val bytes = runCatching {
        content.openInputStream(uri)?.use { from ->
            // One more than may be sent, which tells that it is too large without reading it all.
            val out = ByteArrayOutputStream()
            val piece = ByteArray(64 * 1024)
            while (out.size() <= most) {
                val read = from.read(piece)
                if (read < 0) break
                out.write(piece, 0, read)
            }
            out.toByteArray()
        }
    }.getOrNull() ?: throw Refusal("$name could not be read.")
    val fits = bytes.size <= most
    if (fits && (!picture || PICTURE.matches(name))) return@withContext name to bytes
    if (!picture) throw Refusal("$name is too large.")
    // The decoder turns it the right way up, as the file says it was taken.
    val bitmap = runCatching {
        ImageDecoder.decodeBitmap(ImageDecoder.createSource(content, uri)) { decoder, info, _ ->
            val (width, height) = info.size.width to info.size.height
            val by = minOf(1f, SIDE.toFloat() / maxOf(width, height))
            decoder.setTargetSize((width * by).toInt().coerceAtLeast(1), (height * by).toInt().coerceAtLeast(1))
            decoder.allocator = ImageDecoder.ALLOCATOR_SOFTWARE
        }
    }.getOrNull() ?: throw Refusal("$name could not be read as a picture.")
    val out = ByteArrayOutputStream()
    bitmap.compress(Bitmap.CompressFormat.JPEG, 88, out)
    "${name.substringBeforeLast('.')}.jpg" to out.toByteArray()
}
