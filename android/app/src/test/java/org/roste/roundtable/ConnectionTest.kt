package org.roste.roundtable

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.asCoroutineDispatcher
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import mockwebserver3.MockResponse
import mockwebserver3.MockWebServer
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import okhttp3.tls.HandshakeCertificates
import okhttp3.tls.HeldCertificate
import okio.ByteString
import okio.ByteString.Companion.toByteString
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import java.util.concurrent.CountDownLatch
import java.util.concurrent.Executors
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit

/** The phone's end, against a computer made of a few answers. */
class ConnectionTest {
    private val certificate = HeldCertificate.Builder().commonName("roundtable").build()
    private val key = fingerprint(certificate.certificate.encoded)
    private val server = MockWebServer()
    private val scope = CoroutineScope(Dispatchers.Default + SupervisorJob())
    private val kept = LinkedBlockingQueue<Computer>()
    private val news = LinkedBlockingQueue<News>()
    private val phone = Connection(scope, "Pixel", { kept.add(it) }, news = { news.add(it) })

    /** Opens the conversations asked for, and keeps what it was asked. */
    private class Pc(private val first: String? = null) : WebSocketListener() {
        val asked = LinkedBlockingQueue<String>()
        val files = LinkedBlockingQueue<ByteArray>()
        lateinit var line: WebSocket

        override fun onOpen(webSocket: WebSocket, response: Response) {
            line = webSocket
            first?.let(line::send)
            line.send("""{"welcome":{"pc":"DESK","tasks":false,"version":"1"}}""")
            line.send("""{"state":{"history":[],"me":["Kim",[0,0,255]]}}""")
        }

        override fun onClosing(webSocket: WebSocket, code: Int, reason: String) {
            webSocket.close(1000, null)
        }

        override fun onMessage(webSocket: WebSocket, bytes: ByteString) {
            files.add(bytes.toByteArray())
            if (bytes[0] == 3.toByte()) line.send("{\"id\":${bytes.substring(1, 5).asByteBuffer().getInt()},\"ok\":null}")
        }

        override fun onMessage(webSocket: WebSocket, text: String) {
            asked.add(text)
            val it = JSONObject(text)
            val number = it.getInt("id")
            if (it.getString("do") == "open") {
                val id = it.getJSONObject("args").getLong("id")
                line.send("""{"id":$number,"ok":null}""")
                line.send("""{"state":{"current":$id,"key":4,"status":"at $id"}}""")
            } else {
                line.send("""{"id":$number,"error":"a phone cannot do that"}""")
            }
        }
    }

    private fun computer(key: String = this.key) = Computer("DESK", listOf(server.hostName), server.port, key, "secret")
    private fun <T> soon(what: suspend CoroutineScope.() -> T): T = runBlocking { withTimeout(10_000, what) }
    private fun upgrade(pc: Pc) = MockResponse.Builder().webSocketUpgrade(pc).build()

    @Before
    fun start() {
        server.useHttps(HandshakeCertificates.Builder().heldCertificate(certificate).build().sslSocketFactory())
        server.start()
    }

    @After
    fun stop() {
        phone.stop()
        scope.cancel()
        server.close()
    }

    @Test
    fun aComputerWithAnotherCertificateIsNotTalkedTo() {
        server.enqueue(upgrade(Pc()))
        phone.connect(computer(fingerprint(byteArrayOf(1))))
        soon { phone.status.first { it is Status.Lost } }
        assertEquals("the token was not sent", 0, server.requestCount)
    }

    @Test
    fun aConversationOpenIsOpenAgainAfterTheLineWasLost() {
        val (before, after) = Pc() to Pc()
        server.enqueue(upgrade(before))
        server.enqueue(upgrade(after))
        phone.connect(computer())
        soon { phone.status.first { it is Status.On } }
        soon { phone.open(7) }
        assertEquals("at 7", soon { phone.table.first { it.current == 7L } }.status)
        before.line.close(1001, null)
        assertTrue(after.asked.poll(10, TimeUnit.SECONDS)!!.contains("\"open\""))
        soon { phone.status.first { it is Status.On } }
        assertEquals("what was shown stayed", "at 7", phone.table.value.status)
        assertEquals("Bearer secret", server.takeRequest().headers["authorization"])
    }

    @Test
    fun aFileWaitsForTheConversationToBeOpenAgain() {
        val (before, after) = Pc() to Pc()
        server.enqueue(upgrade(before))
        server.enqueue(upgrade(after))
        phone.connect(computer())
        soon { phone.status.first { it is Status.On } }
        soon { phone.open(7) }
        phone.stop()
        soon {
            val sending = launch { phone.attach("a.txt", byteArrayOf(1)) }
            phone.connect(computer())
            sending.join()
        }
        assertArrayEquals(fileMessage(3, "a.txt", byteArrayOf(1)), after.files.single())
    }

    @Test
    fun whatComesLateOverAStoppedLineIsNotTakenForTheNext() {
        val (before, after) = Pc() to Pc()
        server.enqueue(upgrade(before))
        server.enqueue(upgrade(after))
        // One thread, held below: the line stopped is not closed yet, and still brings what was sent.
        val thread = Executors.newSingleThreadExecutor()
        val own = CoroutineScope(thread.asCoroutineDispatcher() + SupervisorJob())
        val phone = Connection(own, "Pixel", { kept.add(it) })
        val hushed = LinkedBlockingQueue<Int>()
        phone.speaker = object : Speaker {
            override fun play(run: Int, pcm: ByteArray) = Unit

            override fun hush(run: Int) = hushed.put(run)
        }
        val held = CountDownLatch(1)
        try {
            phone.connect(computer())
            soon { phone.status.first { it is Status.On } }
            soon { phone.open(7) }
            soon { phone.table.first { it.current == 7L } }
            thread.execute { held.await() }
            phone.stop()
            before.line.send("""{"state":{"status":"late"}}""")
            before.line.send("""{"hush":1}""")
            assertEquals("the late state has come", 1, hushed.poll(10, TimeUnit.SECONDS))
            soon {
                val sending = launch(start = CoroutineStart.UNDISPATCHED) { phone.attach("a.txt", byteArrayOf(1)) }
                phone.connect(computer())
                held.countDown()
                sending.join()
            }
            assertArrayEquals(fileMessage(3, "a.txt", byteArrayOf(1)), after.files.single())
        } finally {
            held.countDown()
            phone.stop()
            own.cancel()
            thread.shutdown()
        }
    }

    @Test
    fun soundGoesBothWaysAndIsHushed() {
        val pc = Pc()
        server.enqueue(upgrade(pc))
        phone.connect(computer())
        soon { phone.status.first { it is Status.On } }
        val got = LinkedBlockingQueue<String>()
        phone.speaker = object : Speaker {
            override fun play(run: Int, pcm: ByteArray) = got.put("$run ${pcm.toList()}")

            override fun hush(run: Int) = got.put("hush $run")
        }
        pc.line.send(byteArrayOf(2, 0, 0, 0, 7, 1, 2).toByteString())
        pc.line.send("""{"hush":8}""")
        assertEquals("7 [1, 2]", got.poll(10, TimeUnit.SECONDS))
        assertEquals("hush 8", got.poll(10, TimeUnit.SECONDS))
        phone.hear(byteArrayOf(3, 4))
        assertArrayEquals(byteArrayOf(1, 3, 4), pc.files.poll(10, TimeUnit.SECONDS))
        phone.played(1, 256)
        assertArrayEquals(byteArrayOf(5, 0, 0, 0, 1, 0, 0, 1, 0), pc.files.poll(10, TimeUnit.SECONDS))
    }

    @Test
    fun aRefusalIsSaidInTheComputersWords() {
        server.enqueue(upgrade(Pc()))
        phone.connect(computer())
        soon { phone.status.first { it is Status.On } }
        val said = soon { runCatching { phone.ask("format") }.exceptionOrNull() }
        assertEquals("a phone cannot do that", said?.message)
    }

    @Test
    fun aPhoneRemovedIsNotTriedAgain() {
        server.enqueue(MockResponse(code = 401))
        phone.connect(computer())
        val status = soon { phone.status.first { it is Status.Refused } } as Status.Refused
        assertTrue(status.unpaired)
        assertEquals(1, server.requestCount)
    }

    @Test
    fun pairingGoesOnAsTheConnection() {
        server.enqueue(upgrade(Pc(first = """{"paired":{"token":"fresh"}}""")))
        phone.pair(Pairing(listOf(server.hostName), server.port, key, "abc", "DESK"))
        assertEquals("fresh", kept.poll(10, TimeUnit.SECONDS)!!.token)
        soon { phone.status.first { it is Status.On } }
        soon { phone.open(3) }
        val request = server.takeRequest()
        assertEquals("abc" to "Pixel", request.headers["roundtable-code"] to request.headers["roundtable-name"])
        assertEquals(1, server.requestCount)
    }

    /** The engine in the app, made of the same few answers. */
    private class Own(private val broken: Boolean = false) : Inside {
        lateinit var ear: Ear
        val closed = CountDownLatch(1)

        override fun begin(ear: Ear) {
            this.ear = ear
            if (broken) throw RuntimeException("no room left")
            ear.text("""{"welcome":{"pc":"This phone","tasks":false,"settings":true,"calls":false,"owner":true}}""")
            ear.text("""{"state":{"history":[],"me":["Kim",[0,0,255]]}}""")
        }

        override fun send(text: String): Boolean {
            val it = JSONObject(text)
            val id = it.getJSONObject("args").optLong("id")
            ear.text("""{"id":${it.getInt("id")},"ok":null}""")
            if (it.getString("do") == "open") ear.text("""{"state":{"current":$id,"key":4,"status":"at $id"}}""")
            return true
        }

        override fun send(bytes: ByteArray) = false
        override val behind get() = 0L
        override fun close() = closed.countDown()
    }

    @Test
    fun theEngineInTheAppIsSpokenToAsTheComputerIs() {
        val (first, second) = Own() to Own()
        phone.within { first }
        val on = soon { phone.status.first { it is Status.On } } as Status.On
        assertEquals(false to true, on.calls to on.settings)
        soon { phone.open(7) }
        assertEquals("at 7", soon { phone.table.first { it.current == 7L } }.status)
        phone.stop()
        assertTrue(first.closed.await(10, TimeUnit.SECONDS))
        // What an engine let go of still says is not heard, and what was open is open again.
        phone.within { second }
        soon { phone.status.first { it is Status.On } }
        soon { phone.opened.first { it?.ready == true } }
        first.ear.text("""{"state":{"status":"late"}}""")
        first.ear.text("""{"news":{"id":7,"title":"Tea","told":"Late replied"}}""")
        second.ear.text("""{"news":{"id":7,"title":"Tea","told":"Ada replied"}}""")
        assertEquals("Ada replied", news.poll(10, TimeUnit.SECONDS)!!.told)
        assertTrue(news.isEmpty())
        assertEquals("at 7", soon { phone.table.first { it.current == 7L } }.status)
    }

    @Test
    fun anEngineThatDoesNotStartSaysWhy() {
        val own = Own(broken = true)
        phone.within { own }
        val status = soon { phone.status.first { it is Status.Refused } } as Status.Refused
        assertEquals("no room left" to false, status.why to status.unpaired)
        assertTrue(own.closed.await(10, TimeUnit.SECONDS))
    }

    @Test
    fun aComputerOfBeforeIsTakenToHoldCalls() {
        server.enqueue(upgrade(Pc()))
        phone.connect(computer())
        assertTrue((soon { phone.status.first { it is Status.On } } as Status.On).calls)
    }

    @Test
    fun aCodeThatIsUsedUpSaysSo() {
        server.enqueue(MockResponse(code = 403))
        phone.pair(Pairing(listOf(server.hostName), server.port, key, "old", "DESK"))
        val status = soon { phone.status.first { it is Status.Refused } } as Status.Refused
        assertEquals(refusal(403), status.why)
    }
}
