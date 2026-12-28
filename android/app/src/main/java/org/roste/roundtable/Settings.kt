package org.roste.roundtable

import org.json.JSONArray
import org.json.JSONObject
import kotlin.math.abs
import kotlin.math.roundToInt
import kotlin.random.Random

// What the computer says of the settings, as `src/door/settings.rs` writes it.

/** A seat of the conversation, or an agent new seats are copied from. */
data class SeatSettings(
    val name: String,
    val agent: String,
    val colour: Int?,
    /** None from a computer that does not say. */
    val icon: String?,
    val model: String,
    val thinking: String,
    val voice: String,
    val speed: Double,
    val instructions: String,
    /** The levels of thinking its model can be told: "" is the model's own. */
    val levels: List<String>,
    /** Naming no model, it has its CLI's or its server's. Said to be so by a computer that does not say. */
    val hasDefault: Boolean,
    /** It may hand over files in its replies. Null from a computer that does not say. */
    val files: Boolean?,
    /** What answers for it now, such as "Claude · opus". */
    val plays: String,
    /** It has spoken or been spoken to, so its name stays. */
    val fixed: Boolean,
    /** Offered under Add a seat. */
    val enabled: Boolean,
) {
    /** It cannot answer until a model is picked. */
    val needsModel get() = model.isEmpty() && !hasDefault
}

/** Text kept under a name. */
data class Kept(
    val name: String,
    val text: String,
    /** Where a preset is offered: `any`, `group` or `personality`. */
    val kind: String,
    val tags: List<String>,
    /** As the computer sent it: it goes back to say which one is meant. */
    val raw: JSONObject,
)

/** How turns run, where a conversation does not follow the app's settings. */
data class Flow(val untilTagged: Boolean, val nextBy: String)

/** What the settings of the conversation shown need besides its state. */
data class TalkSettings(
    val seats: List<SeatSettings>,
    val voices: List<String>,
    /** The Voice part of the app is on. */
    val voice: Boolean,
    /** To pick one at random from: for a female voice, then for a male one. None from a computer that does not say. */
    val names: List<List<String>>,
    val memories: Boolean,
    val presets: List<Kept>,
    val flow: Flow,
    val fair: Boolean,
    val whispers: Boolean,
    val openNotes: Boolean,
    val tagSpace: Boolean,
)

/** The app's settings, as far as a phone may change them. */
data class AppSettings(
    /** By the names in `roundtable.toml`. */
    val app: JSONObject,
    /** What you are called while your name is empty. */
    val account: String,
    val maxReplyCap: Int,
    val maxSeats: Int,
    val agents: List<SeatSettings>,
    val voices: List<String>,
    val voice: Boolean,
    val presets: List<Kept>,
    val snippets: List<Kept>,
)

/** What a seat gets when it is added to a conversation, in place of its agent's own. */
data class Auto(
    /** `never`, `clash` or `always`. */
    val since: String,
    val name: String,
    /** Voices that are never picked. */
    val excluded: List<String>,
    val colour: Boolean,
)

/** None from a computer that does not say. */
fun auto(app: JSONObject): Auto? = app.optJSONObject("auto")?.let {
    Auto(it.optString("when"), it.optString("name"), it.optJSONArray("excluded").strings(), it.optBoolean("colour"))
}

/** The models a seat can be given, each with what it is shown as, and which it has when it names none. */
data class Models(val default: String?, val models: List<Pair<String, String>>)

fun talkSettings(all: JSONObject): TalkSettings {
    val app = all.getJSONObject("app")
    return TalkSettings(
        seats = all.optJSONArray("seats").objects().map(::seatSettings),
        voices = all.optJSONArray("voices").strings(),
        voice = all.optBoolean("voice"),
        names = all.optJSONArray("names").let { all -> List(all?.length() ?: 0) { all?.optJSONArray(it).strings() } },
        memories = all.optBoolean("memories"),
        presets = all.optJSONArray("presets").objects().map(::kept),
        flow = flow(app),
        fair = app.optBoolean("fair"),
        whispers = app.optBoolean("whispers"),
        openNotes = app.optBoolean("open_notes"),
        tagSpace = app.optBoolean("tag_space"),
    )
}

fun appSettings(all: JSONObject) = AppSettings(
    app = all.getJSONObject("app"),
    account = all.optString("account"),
    maxReplyCap = all.getInt("max_reply_cap"),
    maxSeats = all.getInt("max_seats_limit"),
    agents = all.optJSONArray("agents").objects().map(::seatSettings),
    voices = all.optJSONArray("voices").strings(),
    voice = all.optBoolean("voice"),
    presets = all.optJSONArray("presets").objects().map(::kept),
    snippets = all.optJSONArray("snippets").objects().map(::kept),
)

fun models(all: JSONObject) =
    Models(all.text("default"), all.optJSONArray("models").objects().map { it.getString("id") to it.getString("label") })

fun flow(it: JSONObject) = Flow(it.optBoolean("until_tagged"), it.optString("next_by", "order"))

private fun seatSettings(it: JSONObject) = SeatSettings(
    name = it.getString("name"),
    agent = it.optString("agent"),
    colour = colour(it.optJSONArray("colour")),
    icon = it.text("icon"),
    model = it.optString("model"),
    thinking = it.optString("thinking"),
    voice = it.optString("voice"),
    speed = it.optDouble("speed", 1.0),
    instructions = it.optString("instructions"),
    levels = it.optJSONArray("levels").strings(),
    hasDefault = it.optBoolean("has_default", true),
    files = if (it.has("files")) it.optBoolean("files") else null,
    plays = it.optString("plays"),
    fixed = it.optBoolean("fixed"),
    enabled = it.optBoolean("enabled", true),
)

fun kept(it: JSONObject) =
    Kept(it.optString("name"), it.optString("text"), it.optString("kind", "any"), it.optJSONArray("tags").strings(), it)

/** The presets offered for a box: those of its kind, and those of none. */
fun List<Kept>.offeredFor(kind: String) = filter { it.kind == "any" || it.kind == kind }

/** A preset's text put after what is there. */
fun withPreset(text: String, preset: String) = if (text.isBlank()) preset else text.trimEnd() + "\n" + preset

/** Only what is changed is sent, by name. */
fun changes(name: String, value: Any): JSONObject =
    JSONObject().put("changes", JSONObject().put(name, if (value is List<*>) JSONArray(value) else value))

fun channels(rgb: Int): List<Int> = listOf(rgb shr 16 and 255, rgb shr 8 and 255, rgb and 255)

/** One of `names` to match the voice, that nobody of `taken` has. The window's `randomName`. */
fun randomName(voice: String, taken: List<String>, names: List<List<String>>, random: Random = Random): String? {
    val fitting = names.getOrNull(listOf('f', 'm').indexOf(voice.substringBefore('_').getOrNull(1)))
    val pool = fitting ?: names.flatten()
    return pool.filter { name -> taken.none { it.equals(name, ignoreCase = true) } }.ifEmpty { pool }.randomOrNull(random)
}

/** A colour that reads well on a dark screen: any hue, never dull or dim. The window's `randomColour`. */
fun randomColour(random: Random = Random): Int {
    val hue = random.nextDouble() * 360
    val saturation = 0.55 + random.nextDouble() * 0.3
    val lightness = 0.6 + random.nextDouble() * 0.12
    val chroma = (1 - abs(2 * lightness - 1)) * saturation
    val channel = { n: Int ->
        val k = (n + hue / 30) % 12
        (255 * (lightness - chroma / 2 * minOf(k - 3, 9 - k, 1.0).coerceAtLeast(-1.0))).roundToInt()
    }
    return (channel(0) shl 16) or (channel(8) shl 8) or channel(4)
}

private val HEX = Regex("#?([0-9A-Fa-f]{6})")

/** "#5AAAFF" or "5aaaff" as a colour. */
fun hexColour(text: String): Int? = HEX.matchEntire(text.trim())?.groupValues?.get(1)?.toInt(16)

/** Tags as they are typed, a comma between them. */
fun tagsOf(typed: String) = typed.split(',').map(String::trim).filter(String::isNotEmpty)

/** "bf_emma" as "Emma · British female", as the window has it. */
fun voiceLabel(voice: String): String {
    val (kind, name) = voice.split('_').takeIf { it.size == 2 } ?: return voice
    val accent = mapOf('a' to "American", 'b' to "British")[kind.getOrNull(0)] ?: return voice
    val gender = mapOf('f' to "female", 'm' to "male")[kind.getOrNull(1)] ?: return voice
    return "${name.replaceFirstChar(Char::uppercase)} · $accent $gender"
}

fun levelLabel(level: String) = when (level) {
    "" -> "The model's default"
    "none" -> "None: answers at once"
    "xhigh" -> "Extra high"
    else -> level.replaceFirstChar(Char::uppercase)
}

val NEXT_BY = listOf("order" to "Next in seating order", "quietest" to "Whoever spoke least lately")
val RECASTS = listOf(
    "never" to "Its own; a name that is taken gets a number",
    "clash" to "New when its own is taken",
    "always" to "Always new",
)
private val NAMINGS = listOf(
    "voice" to "The voice's name: Bella",
    "agent" to "The agent's and the voice's: Claude Bella",
    "random" to "A name at random",
    "numbered" to "The agent's with a number: Claude 2",
)
private val BY_VOICE = listOf("voice", "agent")

/** What a new name can be made from: not from the voice where there are none, unless it is now. */
fun namings(voice: Boolean, now: String) = NAMINGS.filter { (key) -> voice || key !in BY_VOICE || key == now }

/** What to send for new names from now on. Where there are no voices to name seats by, they are names at random. */
fun recast(since: String, auto: Auto, voice: Boolean): JSONObject = JSONObject().put("when", since).apply {
    if (!voice && since != "never" && auto.name in BY_VOICE) put("name", "random")
}

val PRESET_KINDS = listOf("any" to "Any", "group" to "Group", "personality" to "Personality")
