package org.roste.roundtable

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.material3.Button
import androidx.compose.material3.OutlinedSecureTextField
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONObject

// The servers seats on this phone answer through, and their agents. The computer's are not seen from here.

@Composable
fun ServerList(servers: List<Server>, nearby: Boolean, askNearby: (then: () -> Unit) -> Unit, open: (String) -> Unit) {
    if (servers.isEmpty()) Hint("What the seats answer through. Each bills you by its own prices, for the key you give it.")
    if (!nearby && servers.any { it.maker == null }) Box(Modifier.padding(20.dp, 8.dp)) { NearbyNote { askNearby {} } }
    for (server in servers) Leads(server.shown, server.state, { Glyph(R.drawable.ic_server) }) { open("$SERVERS/${server.table}") }
    Heading("Add a server")
    for (maker in MAKERS) Leads(maker.name, maker.under, { Glyph(R.drawable.ic_plus) }) { open("$SERVERS/+${maker.table}") }
}

/**
 * One server, by its table, or a new one by its maker's after a `+`. Nothing is kept until it is saved.
 * `done` is told the name of the agent made for a new one.
 */
@Composable
fun ServerPage(
    app: App,
    at: String,
    servers: List<Server>,
    doing: Doing,
    askNearby: (then: () -> Unit) -> Unit,
    above: @Composable () -> Unit,
    back: () -> Unit,
    done: (String?) -> Unit,
) {
    val there = servers.find { it.table == at }
    val maker = if (at.startsWith("+")) MAKERS.find { it.table == at.drop(1) } else there?.maker
    if (there == null && maker == null) return Page("Server", back, above) { Hint("It is not there any more.") }

    var name by rememberSaveable { mutableStateOf(there?.name ?: maker?.called.orEmpty()) }
    var url by rememberSaveable { mutableStateOf(there?.url ?: maker?.url.orEmpty()) }
    var api by rememberSaveable { mutableStateOf(there?.api ?: maker?.api ?: "chat") }
    var tools by rememberSaveable { mutableStateOf(there?.tools ?: "sent") }
    // Not kept when Android ends the app: a key is written nowhere but where it is encrypted.
    val key = remember { TextFieldState() }
    var saving by remember { mutableStateOf(false) }
    var asking by remember { mutableStateOf(false) }
    val needsKey = maker?.fixed == true
    val whole = isAddress(url) && (!needsKey || key.text.isNotBlank() || there?.hasKey == true)

    val save = {
        saving = true
        app.launch {
            var added: String? = null
            val saved = doing.did {
                val server = there?.raw?.let { JSONObject(it.toString()) } ?: JSONObject()
                val table = there?.table ?: freeTable(maker?.table.orEmpty().ifEmpty { name }, servers.map { it.table })
                server.put("table", table).put("was", there?.table.orEmpty())
                    .put("name", name.trim()).put("url", url.trim()).put("api", api).put("tools", tools)
                    .put("model", there?.model.orEmpty())
                withKey(app, server, key.text.trim().toString(), there?.keyFrom.orEmpty()) { ask("save_server", JSONObject().put("server", it)) }
                if (there == null) added = ask("add_agent", JSONObject().put("server", table)) as? String
            }
            saving = false
            if (saved) done(added)
        }
    }
    BackHandler(onBack = back)
    Page(there?.shown ?: maker?.name.orEmpty(), back, above) {
        val box = Modifier.fillMaxWidth().padding(20.dp, 8.dp)
        if (!needsKey) {
            OutlinedTextField(name, { name = it.take(40) }, box, label = { Text("Name") }, singleLine = true)
            OutlinedTextField(
                url,
                { url = it.take(500) },
                box,
                label = { Text("Address") },
                placeholder = { Text("http://192.168.1.10:11434/v1") },
                supportingText = { Text("With its /v1 or the like. A computer at home goes by its own address, not localhost.") },
                singleLine = true,
                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri),
            )
        }
        OutlinedSecureTextField(
            key,
            box,
            label = { Text(if (needsKey) "Key" else "Key, if it needs one") },
            placeholder = { if (there?.hasKey == true) Text("Type a new one to replace it") },
            supportingText = {
                Text(
                    when {
                        there?.keyUnset == true -> "It cannot be read any more: type it again."
                        there?.hasKey == true -> "Set. It is never shown."
                        else -> "Kept encrypted on this phone, and sent to this server alone."
                    },
                )
            },
        )
        if (!needsKey) {
            Choice("It speaks", api, FORMATS) { api = it }
            Choice("Tools", tools, TOOLS, "How its seats look things up in other conversations") { tools = it }
        }
        Row(Modifier.padding(20.dp, 8.dp)) {
            Button(
                // Android has to let the app reach what is not on the internet.
                onClick = { if (needsKey) save() else askNearby(save) },
                enabled = whole && !saving,
            ) { Text(if (there == null) "Add" else "Save") }
            if (there != null) TextButton(onClick = { asking = true }, enabled = !saving) { Labelled(R.drawable.ic_trash, "Delete") }
        }
    }
    if (asking && there != null) Sure(
        "Delete ${there.shown}?",
        "Its key and its agents go with it. Seats that answer through it stay in their conversations, and answer no more.",
        "Delete",
        { asking = false },
    ) {
        app.launch {
            val gone = doing.did { ask("delete_server", JSONObject().put("table", there.table)) }
            if (gone) {
                if (there.keyFrom.isNotEmpty()) setKey(app, there.keyFrom, null)
                done(null)
            }
        }
    }
}

/** Save a server with the key typed, which goes by its name only. If that fails, the key is as it was. */
private suspend fun withKey(app: App, server: JSONObject, key: String, from: String, save: suspend (JSONObject) -> Unit) {
    if (key.isEmpty()) return save(server)
    val name = from.ifEmpty { newKeyName() }
    val was = withContext(Dispatchers.IO) { app.keys.all()[name] }
    setKey(app, name, key)
    try {
        save(server.put("key", "\${$name}"))
    } catch (e: Refusal) {
        setKey(app, name, was)
        throw e
    }
}

private suspend fun setKey(app: App, name: String, key: String?) = withContext(Dispatchers.IO) {
    try {
        app.keys.put(name, key)
    } catch (_: Exception) {
        throw Refusal("The key could not be kept on this phone.")
    }
    Native.hand(name, key)
}

/** Makes another agent for one of the servers. */
@Composable
fun AddAgent(servers: List<Server>, add: (String) -> Unit) {
    if (servers.isEmpty()) return Hint("Add a server first: an agent is made for it.")
    Heading("Add an agent")
    for (server in servers) Leads("At ${server.shown}", null, { Glyph(R.drawable.ic_plus) }) { add(server.table) }
}

@Composable
fun DeleteAgent(name: String, delete: () -> Unit) {
    var asking by remember { mutableStateOf(false) }
    TextButton(onClick = { asking = true }, Modifier.padding(8.dp)) { Labelled(R.drawable.ic_trash, "Delete agent") }
    if (asking) Sure("Delete $name?", "Seats made from it stay in their conversations.", "Delete", { asking = false }, delete)
}
