package org.roste.roundtable

import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import okio.ByteString
import okio.ByteString.Companion.toByteString
import org.json.JSONObject
import java.util.concurrent.atomic.AtomicInteger

/** How it stands with the computer. */
sealed interface Status {
    data object Off : Status
    data object Connecting : Status

    /** Somebody at the computer has to let the phone in. */
    data object Asking : Status
    data class On(
        val pc: String,
        val tasks: Boolean,
        /** Whether this phone may change the app's settings: null where the computer is too old to say. */
        val settings: Boolean? = null,
    ) : Status

    /** Cannot be reached for now, and tried again. */
    data class Lost(val why: String) : Status

    /** Trying again would not help. */
    data class Refused(val why: String, val unpaired: Boolean) : Status
}

/** What the computer said no to, in words to show. */
class Refusal(message: String) : Exception(message)

/** The conversation the phone shows, or has asked for. */
data class Opened(
    /** Another one each time the user opens one. */
    val number: Int,
    /** It is on screen: false until its first state has come. */
    val ready: Boolean,
)

/**
 * The line to the computer: keeps it up while wanted, sends requests and holds the state it is
 * sent. A new connection starts from nothing, so the conversation shown is asked for again; what
 * is on screen stays until that has come.
 */
class Connection(
    private val scope: CoroutineScope,
    private val phone: String,
    private val keep: (Computer) -> Unit,
    private val client: (String) -> OkHttpClient = ::clientFor,
) {
    private val _status = MutableStateFlow<Status>(Status.Off)
    val status: StateFlow<Status> = _status.asStateFlow()
    private val _table = MutableStateFlow(Table())
    val table: StateFlow<Table> = _table.asStateFlow()
    private val _opened = MutableStateFlow<Opened?>(null)
    val opened: StateFlow<Opened?> = _opened.asStateFlow()

    private val _level = MutableStateFlow(0f)

    /** How loud whoever talks is, from 0 to 1. */
    val level: StateFlow<Float> = _level.asStateFlow()

    /** Where a call's sound goes, while there is one. */
    @Volatile var speaker: Speaker? = null

    /** The computer has the conversation shown open for this phone, over the connection there is now. */
    private val here = MutableStateFlow(false)

    /** What this connection has been sent, whether or not it is what is shown. */
    private var sent = Table()
    private var wanted: Wanted? = null
    private var socket: WebSocket? = null
    private val waiting = HashMap<Int, CompletableDeferred<Any?>>()
    private val number = AtomicInteger()
    private val opens = AtomicInteger()
    private var job: Job? = null
    private val poke = Channel<Unit>(Channel.CONFLATED)

    private var made: Pair<String, OkHttpClient>? = null
    private fun clientOf(key: String) = (made?.takeIf { it.first == key } ?: (key to client(key)).also { made = it }).second

    /** How the conversation shown was asked for, and how to tell that it has come. */
    private class Wanted(val what: String, val args: JSONObject, val id: Long?, val not: Long?) {
        fun isIn(table: Table) = if (id != null) table.current == id else table.key != null && table.key != not
    }

    fun connect(computer: Computer) = start { keepUp(computer) }

    /** Pair by a code from the computer. Once let in, the connection goes on as any other. */
    fun pair(pairing: Pairing) = start { knock(pairing)?.let { keepUp(it, connected = true) } }

    fun stop() {
        job?.cancel()
        job = null
        drop()
        _status.value = Status.Off
    }

    /** Try again now: the network changed, or the user came back. */
    fun hurry() {
        poke.trySend(Unit)
    }

    /** Let go of everything about a computer. */
    fun forget() {
        stop()
        close()
        synchronized(this) { sent = Table() }
        _table.value = Table()
    }

    private fun start(run: suspend () -> Unit) {
        val old = job
        old?.cancel()
        _status.value = Status.Connecting
        job = scope.launch {
            old?.join()
            run()
        }
    }

    private suspend fun keepUp(computer: Computer, connected: Boolean = false) {
        var now = computer
        var wait = FIRST_WAIT
        var ended = if (connected) current?.over() else null
        while (true) {
            if (ended != null) {
                if (ended.opened) wait = FIRST_WAIT
                _status.value = Status.Lost(ended.why)
                withTimeoutOrNull(wait) { poke.receive() }
                wait = (wait * 2).coerceAtMost(LAST_WAIT)
            }
            for (address in now.addresses) {
                val run = Run(address)
                run.open(now.key, now.port, mapOf("authorization" to "Bearer ${now.token}")) {
                    if (now.addresses.first() != address) {
                        now = now.copy(addresses = listOf(address) + (now.addresses - address))
                        keep(now)
                    }
                }
                ended = run.over()
                val status = ended.status
                if (status == 401 || status == 426) {
                    _status.value = Status.Refused(refusal(status), unpaired = status == 401)
                    return
                }
                if (ended.opened) break
            }
        }
    }

    /** Try the code at each address. Gives the computer once it let the phone in. */
    private suspend fun knock(pairing: Pairing): Computer? {
        var why = "The computer was not found. Is the phone on its network or VPN?"
        for (address in pairing.addresses) {
            val run = Run(address)
            val token = CompletableDeferred<String?>()
            run.token = token
            val name = phone.filter { it in ' '..'~' }.take(40).ifBlank { "Phone" }
            run.open(pairing.key, pairing.port, mapOf("roundtable-code" to pairing.code, "roundtable-name" to name)) {
                _status.value = Status.Asking
            }
            val given = try {
                token.await()
            } catch (e: CancellationException) {
                run.cancel()
                throw e
            }
            if (given != null) {
                val all = listOf(address) + (pairing.addresses - address)
                current = run
                return Computer(pairing.pc, all, pairing.port, pairing.key, given).also(keep)
            }
            val ended = run.ended.await()
            ended.status?.let { why = refusal(it) }
            if (ended.opened) why = ended.why
            if (ended.opened || ended.status != null) break
        }
        _status.value = Status.Refused(why, unpaired = false)
        return null
    }

    /** The connection made while pairing, for `keepUp` to go on with. */
    private var current: Run? = null

    private class Ended(val opened: Boolean, val status: Int?, val why: String)

    /** One connection to one address, from the first try until it is over. */
    private inner class Run(private val address: String) : WebSocketListener() {
        val ended = CompletableDeferred<Ended>()
        var token: CompletableDeferred<String?>? = null
        @Volatile private var opened = false
        private var refused: String? = null
        private var onOpen = {}
        @Volatile private var web: WebSocket? = null

        fun open(key: String, port: Int, headers: Map<String, String>, onOpen: () -> Unit) {
            this.onOpen = onOpen
            val request = Request.Builder().url("https://$address:$port/").header("roundtable-protocol", "$PROTOCOL")
            headers.forEach { (name, value) -> request.header(name, value) }
            web = clientOf(key).newWebSocket(request.build(), this)
        }

        suspend fun over(): Ended {
            try {
                return ended.await()
            } catch (e: CancellationException) {
                cancel()
                throw e
            }
        }

        fun cancel() {
            if (opened) web?.close(1000, null) else web?.cancel()
            done("")
        }

        override fun onOpen(webSocket: WebSocket, response: Response) {
            web = webSocket
            opened = true
            if (ended.isCompleted) webSocket.cancel() else onOpen()
        }

        override fun onMessage(webSocket: WebSocket, text: String) {
            if (ended.isCompleted) return
            val message = JSONObject(text)
            message.optJSONObject("paired")?.let { token?.complete(it.getString("token")) }
            message.text("refused")?.let { refused = it }
            message.optJSONObject("welcome")?.let { greeted(webSocket, it) }
            if (message.has("tasks")) (_status.value as? Status.On)?.let {
                _status.value = it.copy(tasks = message.getBoolean("tasks"))
            }
            if (message.has("settings")) (_status.value as? Status.On)?.let {
                _status.value = it.copy(settings = message.getBoolean("settings"))
            }
            if (message.has("level")) _level.value = message.optJSONObject("level")?.optDouble("height", 0.0)?.toFloat() ?: 0f
            if (message.has("hush")) speaker?.hush(message.getInt("hush"))
            message.optJSONObject("state")?.let { told(webSocket, it) }
            if (message.has("id")) {
                val error = message.text("error")
                answered(message.getInt("id"), if (error != null) Result.failure(Refusal(error)) else Result.success(message.opt("ok")))
            }
        }

        override fun onMessage(webSocket: WebSocket, bytes: ByteString) {
            if (ended.isCompleted) return
            val message = bytes.toByteArray()
            soundIn(message)?.let { (run, pcm) -> speaker?.play(run, pcm) }
            bytesAnswer(message)?.let { (id, answer) -> answered(id, Result.success(answer)) }
        }

        override fun onClosing(webSocket: WebSocket, code: Int, reason: String) {
            webSocket.close(1000, null)
            done("The computer closed the connection.")
        }

        override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) =
            done(if (opened) "The connection was lost." else "The computer cannot be reached.", response?.code)

        private fun done(why: String, status: Int? = null) {
            synchronized(this@Connection) { if (socket === web) drop() }
            ended.complete(Ended(opened, status.takeIf { !opened }, refused ?: why))
            token?.complete(null)
        }
    }

    /** Nothing goes over this connection any more. */
    private fun drop() = synchronized(this) {
        socket = null
        here.value = false
        waiting.values.forEach { it.completeExceptionally(Refusal("The connection was lost.")) }
        waiting.clear()
    }

    private fun greeted(web: WebSocket, welcome: JSONObject) {
        val again = synchronized(this) {
            socket = web
            sent = Table()
            here.value = false
            // Its key is of the connection before: any will do now.
            wanted = wanted?.let { Wanted(it.what, it.args, it.id, null) }
            wanted
        }
        _status.value = Status.On(
            welcome.optString("pc"),
            welcome.optBoolean("tasks"),
            if (welcome.has("settings")) welcome.getBoolean("settings") else null,
        )
        if (again != null) scope.launch { quietly { open(again) } }
    }

    private fun told(web: WebSocket, changed: JSONObject): Unit = synchronized(this) {
        // Late, over a line let go of: nothing is open over the next one yet.
        if (socket !== web) return
        sent = sent.after(changed)
        val want = wanted
        here.value = want != null && want.isIn(sent)
        if (want == null || !want.isIn(sent)) {
            // Not what is on screen: only the list is taken from it.
            _table.value = _table.value.copy(history = sent.history, me = sent.me)
            return
        }
        _table.value = sent
        // A new conversation is known by its number once it has one.
        sent.current?.takeIf { want.id == null }?.let { wanted = Wanted("open", JSONObject().put("id", it), it, null) }
        _opened.value = _opened.value?.copy(ready = true)
    }

    private fun answered(id: Int, answer: Result<Any?>) {
        val asked = synchronized(this) { waiting.remove(id) } ?: return
        val error = answer.exceptionOrNull()
        if (error != null) asked.completeExceptionally(error) else asked.complete(answer.getOrNull())
    }

    /** For what the user did not ask for: nothing is said when it fails. */
    private suspend fun quietly(what: suspend () -> Unit) {
        try {
            what()
        } catch (_: Refusal) {
        }
    }

    /** Ask the computer to do something. Throws a `Refusal` that says why it did not. */
    suspend fun ask(what: String, args: JSONObject = JSONObject()): Any? =
        send { id, web -> web.send(request(id, what, args)) }

    /**
     * Attach a file to the message being typed. While the user picked it the connection may have
     * been let go: it is waited for.
     */
    suspend fun attach(name: String, bytes: ByteArray) {
        withTimeoutOrNull(ANSWER_TIME) { here.first { it } } ?: throw Refusal("$name was not attached: not connected.")
        send(SEND_TIME) { id, web -> web.send(fileMessage(id, name, bytes).toByteString()) }
    }

    /** Send what the microphone heard, unless the line is so slow that it would come far too late. */
    fun hear(pcm: ByteArray) {
        val web = synchronized(this) { socket } ?: return
        if (web.queueSize() < BEHIND) web.send(heardMessage(pcm).toByteString())
    }

    /** Say how much of a run of sound was played. */
    fun played(run: Int, samples: Int) {
        synchronized(this) { socket }?.send(playedMessage(run, samples).toByteString())
    }

    private suspend fun send(time: Long = ANSWER_TIME, message: (Int, WebSocket) -> Boolean): Any? {
        val id = number.incrementAndGet()
        val answer = CompletableDeferred<Any?>()
        val web = synchronized(this) {
            val web = socket ?: throw Refusal("Not connected to the computer.")
            waiting[id] = answer
            web
        }
        try {
            if (!message(id, web)) throw Refusal("Not connected to the computer.")
            val got = withTimeoutOrNull(time) { arrayOf(answer.await()) } ?: throw Refusal("The computer did not answer.")
            return got[0]
        } finally {
            synchronized(this) { waiting.remove(id) }
        }
    }

    suspend fun open(id: Long) = show("open", JSONObject().put("id", id), id)

    suspend fun new() = show("new", JSONObject(), null)

    suspend fun newLike(id: Long) = show("new_like", JSONObject().put("id", id), null)

    private suspend fun show(what: String, args: JSONObject, id: Long?) {
        val want = synchronized(this) {
            val want = Wanted(what, args, id, sent.key)
            wanted = want
            here.value = want.isIn(sent)
            _table.value = Table(history = _table.value.history, me = _table.value.me)
            _opened.value = Opened(opens.incrementAndGet(), ready = false)
            if (here.value) {
                _table.value = sent
                _opened.value = _opened.value?.copy(ready = true)
            }
            want
        }
        open(want)
    }

    private suspend fun open(want: Wanted) {
        try {
            ask(want.what, want.args)
        } catch (e: Refusal) {
            // Gone from the computer; a lost connection asks again by itself.
            synchronized(this) { if (wanted === want && socket != null) close() }
            throw e
        }
    }

    /** Back to the list. */
    fun leave() {
        close()
        scope.launch { quietly { ask("leave") } }
    }

    private fun close() = synchronized(this) {
        wanted = null
        here.value = false
        _opened.value = null
        _table.value = Table(history = _table.value.history, me = _table.value.me)
    }

    private companion object {
        const val FIRST_WAIT = 1_000L
        const val LAST_WAIT = 15_000L
        const val ANSWER_TIME = 20_000L
        const val SEND_TIME = 120_000L

        /** Two seconds of sound. */
        const val BEHIND = 64_000L
    }
}
