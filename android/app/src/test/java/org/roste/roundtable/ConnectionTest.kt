package org.roste.roundtable

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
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
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit

/** The phone's end, against a computer made of a few answers. */
class ConnectionTest {
    private val certificate = HeldCertificate.Builder().commonName("roundtable").build()
    private val key = fingerprint(certificate.certificate.encoded)
    private val server = MockWebServer()
    private val scope = CoroutineScope(Dispatchers.Default + SupervisorJob())
    private val kept = LinkedBlockingQueue<Computer>()
    private val phone = Connection(scope, "Pixel", { kept.add(it) })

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
            line.send("{\"id\":${bytes.substring(1, 5).asByteBuffer().getInt()},\"ok\":null}")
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

    @Test
    fun aCodeThatIsUsedUpSaysSo() {
        server.enqueue(MockResponse(code = 403))
        phone.pair(Pairing(listOf(server.hostName), server.port, key, "old", "DESK"))
        val status = soon { phone.status.first { it is Status.Refused } } as Status.Refused
        assertEquals(refusal(403), status.why)
    }
}
