package org.roste.roundtable

import org.json.JSONArray
import org.json.JSONObject
import java.net.URI
import java.security.SecureRandom

// The servers of this phone, as `config::Server` writes them.

/** A header a server is sent with every request, such as a gateway's own key. Its value is never here. */
data class Extra(val name: String, val from: String, val missing: Boolean)

data class Server(
    /** Its name in `providers.toml`. */
    val table: String,
    val name: String,
    val url: String,
    val model: String,
    /** How it takes tools: `sent`, `text` or `none`. */
    val tools: String,
    /** What it speaks: `chat`, `messages` or `responses`. */
    val api: String,
    val hasKey: Boolean,
    /** What its key goes by. */
    val keyFrom: String,
    /** The key is not on this phone any more. */
    val keyUnset: Boolean,
    val headers: List<Extra>,
    /** As it was sent: it goes back with what is changed. */
    val raw: JSONObject,
) {
    val maker get() = MAKERS.find { it.fixed && it.url == url }
    val shown get() = name.ifEmpty { maker?.name ?: table }
    val state get() = if (keyUnset || headers.any { it.missing } || (maker != null && !hasKey)) "The key is missing: type it again" else if (maker == null) url else "Key set"
}

fun servers(all: JSONArray) = all.objects().map {
    Server(
        table = it.getString("table"),
        name = it.optString("name"),
        url = it.optString("url"),
        model = it.optString("model"),
        tools = it.optString("tools", "sent"),
        api = it.optString("api", "chat"),
        hasKey = it.optBoolean("has_key"),
        keyFrom = it.optString("key_from"),
        keyUnset = it.optBoolean("key_unset"),
        headers = it.optJSONArray("headers")?.objects().orEmpty().map { header ->
            Extra(header.getString("name"), header.optString("from"), header.optBoolean("unset") || !header.optBoolean("set"))
        },
        raw = it,
    )
}

/** A server to start a new one from, as `PRESETS` in `tauri/ui/settings.js`. A model is never guessed. */
class Maker(
    val table: String,
    val name: String,
    val under: String,
    val url: String,
    val api: String = "chat",
    /** What a seat of it is called: empty where the table's own agent has a name. */
    val called: String = "",
    /** Its address is its maker's, and it takes no one without a key. */
    val fixed: Boolean = true,
)

val MAKERS = listOf(
    Maker("anthropic", "Claude (Anthropic)", "With a key from Anthropic", "https://api.anthropic.com/v1", "messages", "Claude API"),
    Maker("openai", "GPT (OpenAI)", "With a key from OpenAI", "https://api.openai.com/v1", "responses", "GPT API"),
    Maker("xai", "Grok (xAI)", "With a key from xAI", "https://api.grok.com/v1", "responses", "Grok API"),
    Maker("gemini", "Gemini", "With a key from Google", "https://generativelanguage.googleapis.com/v1beta/openai"),
    Maker("deepseek", "DeepSeek", "With a key from DeepSeek", "https://api.deepseek.com"),
    Maker("ollama", "Ollama", "On a computer of yours", "", fixed = false),
    Maker("", "Another server", "By its address", "", fixed = false),
)

val FORMATS = listOf(
    "chat" to "Chat completions: most servers",
    "messages" to "Messages: Anthropic",
    "responses" to "Responses: OpenAI and xAI",
)

val TOOLS = listOf(
    "sent" to "In the request, as OpenAI's servers take them",
    "text" to "Described in what the model is told",
    "none" to "None",
)

/** Tables with these names would be of agents that run a program this phone does not have. */
private val NOT_SERVERS = listOf("claude", "gpt", "grok", "custom")

/** A name for a new server's table: letters, digits and _ of what it is called, and a number if that is taken. */
fun freeTable(called: String, taken: List<String>): String {
    val plain = called.lowercase().map { if (it in 'a'..'z' || it in '0'..'9') it else '_' }.joinToString("").trim('_').ifEmpty { "server" }
    return generateSequence(2) { it + 1 }.map { "$plain$it" }.let { sequenceOf(plain) + it }
        .first { free -> (taken + NOT_SERVERS).none { it.equals(free, ignoreCase = true) } }
}

fun isAddress(url: String): Boolean {
    val uri = runCatching { URI(url.trim()) }.getOrNull() ?: return false
    return uri.scheme in listOf("http", "https") && !uri.host.isNullOrEmpty()
}

/**
 * `server` as it is sent to be saved, with the names of the secrets typed for it, and these by their names: they go to
 * the engine another way. `headers` is what was typed for its headers, by theirs. What is left empty stays as it is.
 */
fun withSecrets(server: JSONObject, key: String, keyFrom: String, headers: Map<Extra, String>): Pair<JSONObject, Map<String, String>> {
    val out = JSONObject(server.toString())
    val secrets = HashMap<String, String>()
    val named = { secret: String, from: String ->
        val name = from.ifEmpty { newKeyName() }
        secrets[name] = secret
        "\${$name}"
    }
    if (key.isNotEmpty()) out.put("key", named(key, keyFrom))
    val all = out.optJSONArray("headers")?.objects().orEmpty()
    for ((header, typed) in headers) {
        if (typed.isNotEmpty()) all.find { it.getString("name") == header.name }?.put("value", named(typed, header.from))
    }
    return out to secrets
}

/** What `${NAME}` calls a new key. It says nothing of it. */
fun newKeyName(): String = "KEY_" + ByteArray(8).also(SecureRandom()::nextBytes).joinToString("") { "%02X".format(it) }
