package org.roste.roundtable

import org.json.JSONArray
import java.util.Locale
import org.json.JSONObject

/** A name, its colour, 0xRRGGBB: none where it is drawn as the rest of the text, and a seat's icon (`seatIcon`). */
data class Named(val name: String, val colour: Int?, val icon: String? = null)

/** An emoji on a line: who put it there, and whether you did. */
data class Reaction(val emoji: String, val by: List<String>, val mine: Boolean)

/** One thing in the transcript: `Shown` in `src/view.rs` says what each field is. */
data class Line(
    val kind: String,
    val locked: Boolean,
    val name: String,
    val plays: String?,
    val link: String,
    val other: Named?,
    /** The icon of the seat it is from. */
    val icon: String?,
    val colour: Int?,
    val text: String,
    val deed: String,
    val to: Named?,
    val at: Long?,
    /** The seat a reply goes to, and its tag. */
    val who: Pair<String, String>?,
    val job: String?,
    val project: String?,
    val files: List<String>,
    val retry: Boolean,
    val thought: String?,
    val tokens: Long?,
    /** Whether you may put an emoji on it: never at an older computer. */
    val reactable: Boolean,
    val reactions: List<Reaction>,
)

/** A conversation in the list. */
data class Listed(
    val id: Long,
    val title: String,
    val archived: Boolean,
    /** Listed above the others. Null from a computer whose app has no pins yet. */
    val pinned: Boolean?,
    /** The folder of the list it is in. */
    val folder: String?,
    val tags: List<String>,
    val cast: List<Named>,
    val ago: String,
    val last: Pair<Named, String>?,
    val changed: Long,
    val fromSeat: Boolean,
    val working: Boolean,
    val calling: Boolean,
)

/** Conversations by their folder, by name with case ignored, and those in none. */
fun foldered(all: List<Listed>): Pair<List<Pair<String, List<Listed>>>, List<Listed>> {
    val inside = all.filter { it.folder != null }.groupBy { it.folder.orEmpty().lowercase() }.toSortedMap()
    return inside.values.map { it.first().folder.orEmpty() to it } to all.filter { it.folder == null }
}

/** Folders, as [foldered] gives them, with the pinned ones before the others. */
fun <T> pinnedFirst(folders: List<Pair<String, T>>, isPinned: (String) -> Boolean) =
    folders.partition { (name) -> isPinned(name) }.let { (pinned, others) -> pinned + others }

/** Every tag in use, each once with case ignored, sorted. */
fun tagsOf(all: List<Listed>) = all.flatMap { it.tags }.distinctBy { it.lowercase() }.sortedBy { it.lowercase() }

/** Whether it has every one of these tags. */
fun Listed.hasTags(picked: Collection<String>) = picked.all { one -> tags.any { it.equals(one, ignoreCase = true) } }

/** Tags as typed, comma between them. The computer makes them fit to keep. */
fun typedTags(typed: String) = typed.split(',').map { it.trim() }.filter { it.isNotEmpty() }

/** The tags in use to offer under what is typed: those not in it that hold the one being typed. */
fun offered(typed: String, used: List<String>): List<String> {
    val part = typed.substringAfterLast(',').trim()
    val whole = used.any { it.equals(part, ignoreCase = true) }
    val have = typedTags(typed).let { if (whole || part.isEmpty()) it else it.dropLast(1) }
    return used.filter { tag -> have.none { it.equals(tag, ignoreCase = true) } && (whole || tag.contains(part, ignoreCase = true)) }
}

/** What is typed with this tag put in, in place of the one being typed unless that is in use too. */
fun putTag(typed: String, tag: String, used: List<String>): String {
    val part = typed.substringAfterLast(',').trim()
    val whole = part.isEmpty() || used.any { it.equals(part, ignoreCase = true) }
    val kept = typedTags(typed).let { if (whole) it else it.dropLast(1) }
    return (kept + tag).joinToString(", ", postfix = ", ")
}

/** The hue of a tag, as `tagHue` in the window's `lists.js` has it: the same in both. */
fun tagHue(tag: String): Int {
    var hash = 0
    tag.lowercase(Locale.ROOT).codePoints().forEach { hash = hash * 131 + it }
    return (hash.toUInt() % 360u).toInt()
}

/** A connector: whether it is on in the conversation, and who there may use it. */
data class Plug(val name: String, val on: Boolean, val seats: List<String>)

data class Attached(val name: String, val size: String)

/** What the computer sent: the list, and the conversation the phone shows if it shows one. */
data class Table(
    val history: List<Listed> = emptyList(),
    val me: Named = Named("You", null),
    /** Your picture, an emoji: empty for your initials. */
    val picture: String = "",
    val lines: List<Line> = emptyList(),
    /** Goes with every place in `lines` that is named to the computer. */
    val edition: Long? = null,
    val status: String = "",
    val busy: Boolean = false,
    val holder: String? = null,
    /** In a call, on this phone or elsewhere: on `callPlace`, or the computer without one. */
    val live: Boolean = false,
    val callHere: Boolean = false,
    val callPlace: String? = null,
    /** The computer listens to this phone's microphone now. */
    val micOpen: Boolean = false,
    val micOn: Boolean = false,
    val soundOn: Boolean = false,
    val micBroken: Boolean = false,
    val micLoading: Boolean = false,
    /** Who an `@tag` names, lower case. */
    val tags: Map<String, Int?> = emptyMap(),
    val groups: List<String> = emptyList(),
    val queued: List<String> = emptyList(),
    val attached: List<Attached> = emptyList(),
    val cast: List<Named> = emptyList(),
    val absent: List<Named> = emptyList(),
    val templates: List<Named> = emptyList(),
    val full: Boolean = false,
    val current: Long? = null,
    val key: Long? = null,
    val brief: String = "",
    val character: Boolean = false,
    val spaced: Boolean = true,
    val actions: Boolean = false,
    val past: Boolean = false,
    val memories: Boolean = false,
    /** Where the conversation does not follow the app's settings: null where it does. */
    val flow: Flow? = null,
    val whispers: Boolean? = null,
    val openNotes: Boolean? = null,
    val fair: Boolean? = null,
    val tagSpace: Boolean? = null,
    val connectors: List<Plug> = emptyList(),
) {
    /** The state after `changed`: fields that are new, null for those that went. */
    fun after(changed: JSONObject): Table {
        var now = this
        for (name in changed.keys()) {
            now = if (changed.isNull(name)) now.without(name) else now.with(name, changed)
        }
        return now
    }

    private fun without(name: String): Table = when (name) {
        // Known to be missing at times, or gone once no conversation is shown.
        "lines" -> copy(lines = emptyList())
        "holder" -> copy(holder = null)
        "call_place" -> copy(callPlace = null)
        "current" -> copy(current = null)
        "key" -> copy(key = null)
        "edition" -> copy(edition = null)
        else -> with(name, JSONObject())
    }

    private fun with(name: String, all: JSONObject): Table = when (name) {
        "history" -> copy(history = all.optJSONArray(name).objects().map(::listed))
        "me" -> copy(me = all.optJSONArray(name)?.let(::named) ?: Named("You", null))
        "picture" -> copy(picture = all.optString(name))
        "lines" -> all.getJSONObject(name).let {
            copy(lines = lines.take(it.getInt("from")) + it.getJSONArray("lines").objects().map(::line))
        }
        "status" -> copy(status = all.optString(name))
        "busy" -> copy(busy = all.optBoolean(name))
        "holder" -> copy(holder = all.text(name))
        "live" -> copy(live = all.optBoolean(name))
        "call_here" -> copy(callHere = all.optBoolean(name))
        "call_place" -> copy(callPlace = all.text(name))
        "mic_open" -> copy(micOpen = all.optBoolean(name))
        "mic_on" -> copy(micOn = all.optBoolean(name))
        "sound_on" -> copy(soundOn = all.optBoolean(name))
        "mic_broken" -> copy(micBroken = all.optBoolean(name))
        "mic_loading" -> copy(micLoading = all.optBoolean(name))
        "tags" -> copy(tags = all.optJSONArray(name).arrays().map(::named).associate { it.name to it.colour })
        "groups" -> copy(groups = all.optJSONArray(name).arrays().map { it.getString(0) })
        "queued" -> copy(queued = all.optJSONArray(name).strings())
        "attached" -> copy(attached = all.optJSONArray(name).arrays().map { Attached(it.getString(0), it.getString(2)) })
        "cast" -> copy(cast = all.optJSONArray(name).arrays().map(::named))
        "absent" -> copy(absent = all.optJSONArray(name).arrays().map(::named))
        "templates" -> copy(templates = all.optJSONArray(name).arrays().map(::named))
        "full" -> copy(full = all.optBoolean(name))
        "current" -> copy(current = all.getLong(name))
        "key" -> copy(key = all.getLong(name))
        "edition" -> copy(edition = all.getLong(name))
        "brief" -> copy(brief = all.optString(name))
        "character" -> copy(character = all.optBoolean(name))
        "spaced" -> copy(spaced = all.optBoolean(name, true))
        "actions" -> copy(actions = all.optBoolean(name))
        "past" -> copy(past = all.optBoolean(name))
        "memories" -> copy(memories = all.optBoolean(name))
        "flow" -> copy(flow = all.optJSONObject(name)?.let(::flow))
        "whispers" -> copy(whispers = all.flag(name))
        "open_notes" -> copy(openNotes = all.flag(name))
        "fair" -> copy(fair = all.flag(name))
        "tag_space" -> copy(tagSpace = all.flag(name))
        "connectors" -> copy(connectors = all.optJSONArray(name).objects().map(::plug))
        else -> this
    }
}

/** A colour as `[r, g, b]`. */
fun colour(rgb: JSONArray?): Int? =
    rgb?.takeIf { it.length() == 3 }?.let { (it.getInt(0) shl 16) or (it.getInt(1) shl 8) or it.getInt(2) }

private fun JSONObject.flag(name: String): Boolean? = if (isNull(name)) null else getBoolean(name)

private fun plug(it: JSONObject) =
    Plug(it.getString("name"), it.optBoolean("on"), it.optJSONArray("seats").arrays().map { seat -> seat.getString(0) })

/** `[name, colour, icon]`, the last for seats only. */
private fun named(all: JSONArray) =
    Named(all.getString(0), colour(all.optJSONArray(1)), if (all.isNull(2)) null else all.getString(2))

private fun listed(it: JSONObject) = Listed(
    id = it.getLong("id"),
    title = it.getString("title"),
    archived = it.optBoolean("archived"),
    pinned = it.flag("pinned"),
    folder = it.text("folder"),
    tags = it.optJSONArray("tags").strings(),
    cast = it.optJSONArray("cast").arrays().map(::named),
    ago = it.optString("ago"),
    last = it.optJSONArray("last")?.let { last -> named(last.getJSONArray(0)) to last.getString(1) },
    changed = it.optLong("changed"),
    fromSeat = it.optBoolean("from_seat"),
    working = it.optBoolean("working"),
    calling = it.optBoolean("calling"),
)

private fun line(it: JSONObject) = Line(
    kind = it.getString("kind"),
    locked = it.optBoolean("locked"),
    name = it.optString("name"),
    plays = it.optJSONArray("title")?.getString(0),
    link = it.optString("link"),
    other = it.optJSONArray("other")?.let(::named),
    icon = it.text("icon"),
    colour = colour(it.optJSONArray("colour")),
    text = it.optString("text"),
    deed = it.optString("deed", "said"),
    to = it.optJSONArray("to")?.let(::named),
    at = if (it.isNull("at")) null else it.getLong("at"),
    who = it.optJSONArray("who")?.let { who -> who.getString(0) to who.getString(1) },
    job = it.text("job"),
    project = it.text("project"),
    files = it.optJSONArray("files").strings(),
    retry = it.optBoolean("retry"),
    thought = it.text("thought"),
    tokens = it.optJSONObject("usage")?.let { usage -> usage.getLong("input") + usage.getLong("output") },
    reactable = it.optBoolean("reactable"),
    reactions = it.optJSONArray("reactions").arrays().map { one ->
        Reaction(one.getString(0), one.optJSONArray(1).strings(), one.optBoolean(2))
    },
)
