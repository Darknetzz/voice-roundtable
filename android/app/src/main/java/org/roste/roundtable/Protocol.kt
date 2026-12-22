package org.roste.roundtable

import org.json.JSONArray
import org.json.JSONObject
import java.net.URI
import java.net.URLDecoder
import java.nio.ByteBuffer

/** What both ends must speak alike: `line::PROTOCOL` on the computer. */
const val PROTOCOL = 1

/** What the code on the computer's Phone page holds. */
data class Pairing(val addresses: List<String>, val port: Int, val key: String, val code: String, val pc: String)

/** A pairing link read, or why it cannot be used. */
fun readPairing(link: String): Result<Pairing> = runCatching {
    val uri = runCatching { URI(link.trim()) }.getOrNull()
    require(uri?.scheme == "roundtable" && uri.host == "pair") { "That is not a link from the Phone page." }
    val fields = uri.rawQuery.orEmpty().split('&').filter { '=' in it }.associate {
        it.substringBefore('=') to URLDecoder.decode(it.substringAfter('=').replace("+", "%2B"), "UTF-8")
    }
    val version = fields["v"]?.toIntOrNull() ?: error("That link is not complete.")
    require(version == PROTOCOL) { tooOld(version) }
    val addresses = fields["at"].orEmpty().split(',').filter { ADDRESS.matches(it) }
    val port = fields["port"]?.toIntOrNull()?.takeIf { it in 1..65535 }
    val (key, code) = fields["key"].orEmpty() to fields["code"].orEmpty()
    require(addresses.isNotEmpty() && port != null && KEY.matches(key) && KEY.matches(code)) {
        "That link is not complete."
    }
    Pairing(addresses, port, key, code, fields["pc"].orEmpty().ifEmpty { "the computer" }.take(40))
}

private val ADDRESS = Regex("[A-Za-z0-9.-]{1,253}")
private val KEY = Regex("[A-Za-z0-9_-]{1,100}")

private fun tooOld(theirs: Int) =
    if (theirs > PROTOCOL) "The computer has a newer version: update this app." else "Update Voice Roundtable on the computer."

/** Why the computer did not let the phone in, by the HTTP status it answered with. */
fun refusal(status: Int): String = when (status) {
    401 -> "The computer no longer knows this phone. Pair it again."
    403 -> "That code has been used or is too old. Show a new one on the computer."
    409 -> "Another phone is waiting to be let in."
    426 -> "This app and Voice Roundtable on the computer are of different versions. Update the older one."
    else -> "The computer refused the connection ($status)."
}

fun request(id: Int, what: String, args: JSONObject): String =
    JSONObject().put("id", id).put("do", what).put("args", args).toString()

/** A file for the message being typed, as the binary message the computer reads. */
fun fileMessage(id: Int, name: String, bytes: ByteArray): ByteArray {
    val called = name.toByteArray()
    return ByteBuffer.allocate(7 + called.size + bytes.size)
        .put(3).putInt(id).putShort(called.size.toShort()).put(called).put(bytes).array()
}

/** The bytes a request was answered with, and its number. */
fun bytesAnswer(message: ByteArray): Pair<Int, ByteArray>? {
    if (message.size < 5 || message[0] != 4.toByte()) return null
    return ByteBuffer.wrap(message, 1, 4).getInt() to message.copyOfRange(5, message.size)
}

/** What the microphone heard, as the computer reads it. */
fun heardMessage(pcm: ByteArray): ByteArray = byteArrayOf(1) + pcm

/** How much of a run of sound was played. */
fun playedMessage(run: Int, samples: Int): ByteArray = ByteBuffer.allocate(9).put(5).putInt(run).putInt(samples).array()

/** Sound to play: its run, and the samples. */
fun soundIn(message: ByteArray): Pair<Int, ByteArray>? {
    if (message.size < 5 || message[0] != 2.toByte()) return null
    return ByteBuffer.wrap(message, 1, 4).getInt() to message.copyOfRange(5, message.size)
}

/** Something new in a conversation, in words that hold nothing of what was said. */
data class News(val id: Long?, val title: String, val told: String)

fun newsOf(it: JSONObject) = News(if (it.isNull("id")) null else it.getLong("id"), it.optString("title"), it.optString("told"))

// org.json gives "null" for a null string, so what may be null is asked for through these.

fun JSONObject.text(name: String): String? = if (isNull(name)) null else optString(name)

fun <T> JSONArray?.map(one: (JSONArray, Int) -> T): List<T> = this?.let { List(it.length()) { i -> one(it, i) } }.orEmpty()

fun JSONArray?.objects(): List<JSONObject> = map { all, i -> all.getJSONObject(i) }

fun JSONArray?.arrays(): List<JSONArray> = map { all, i -> all.getJSONArray(i) }

fun JSONArray?.strings(): List<String> = map { all, i -> all.getString(i) }
