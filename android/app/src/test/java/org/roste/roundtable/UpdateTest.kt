package org.roste.roundtable

import mockwebserver3.MockResponse
import mockwebserver3.MockWebServer
import okhttp3.OkHttpClient
import okio.Buffer
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.ByteArrayOutputStream
import java.io.IOException
import java.security.MessageDigest

class UpdateTest {
    private fun release(version: String, change: JSONObject.() -> Unit = {}, asset: JSONObject.() -> Unit = {}): JSONObject {
        val name = "roundtable-$version-android.apk"
        val file = JSONObject().put("name", name).put("size", 5).put("digest", "sha256:" + "A".repeat(64))
            .put("browser_download_url", "https://github.com/Darknetzz/voice-roundtable/releases/download/v$version/$name").apply(asset)
        val exe = JSONObject().put("name", "roundtable-$version-windows-x64.exe")
        return JSONObject().put("tag_name", "v$version").put("draft", false).put("prerelease", false)
            .put("body", "- News of $version\r\n\r\nWindows x64. Needs the models in `models/`.")
            .put("assets", JSONArray(listOf(exe, file))).apply(change)
    }

    private fun found(current: String, vararg releases: JSONObject) = newest(JSONArray(releases.toList()).toString(), current)

    @Test
    fun theNewestIsFoundByNumberWithAllThatIsNew() {
        val list = arrayOf(release("0.9.0"), release("0.10.0"), release("0.8.0"))
        val new = found("0.8.0", *list)!!
        assertEquals("0.10.0", new.version)
        assertEquals("## 0.10.0\n\n- News of 0.10.0\n\n## 0.9.0\n\n- News of 0.9.0", new.notes)
        assertEquals("a".repeat(64), new.sha256)
        assertNull(found("0.10.0", *list))
        assertNull(found("1.0.0", *list))
        assertNull(found("0.1.0"))
    }

    @Test
    fun whatIsNotOutOrHasNoAppIsPassedOver() {
        val new = found(
            "0.4.0",
            release("0.9.0", { put("draft", true) }),
            release("0.8.0", { put("prerelease", true) }),
            release("0.7.0", { put("assets", JSONArray()) }),
            release("0.6.0", { put("tag_name", "dev-rolling") }),
            release("0.5.0", { put("body", JSONObject.NULL) }),
        )
        assertEquals("0.5.0" to "## 0.5.0\n\n", new?.version to new?.notes)
    }

    @Test
    fun aFileThatCannotBeCheckedOrIsFromElsewhereIsRefused() {
        val bad = listOf<JSONObject.() -> Unit>(
            { put("digest", JSONObject.NULL) },
            { put("digest", "sha256:abc") },
            { put("digest", "md5:" + "a".repeat(64)) },
            { put("browser_download_url", "https://github.com/someone/else/releases/download/v0.9.0/x.apk") },
            { put("size", 0) },
        )
        for (asset in bad) assertThrows(IOException::class.java) { found("0.8.0", release("0.9.0", asset = asset)) }
        assertThrows(IOException::class.java) { newest("{}", "0.8.0") }
    }

    @Test
    fun onlyTheFileThatWasPromisedIsTaken() {
        val promised = MessageDigest.getInstance("SHA-256").digest("hello".toByteArray()).joinToString("") { "%02x".format(it) }
        fun got(sent: String, size: Long, code: Int = 200): Pair<ByteArray, List<Int>> = MockWebServer().use { server ->
            server.enqueue(MockResponse.Builder().code(code).body(Buffer().writeUtf8(sent)).build())
            server.start()
            val to = ByteArrayOutputStream()
            val percents = mutableListOf<Int>()
            fetch(OkHttpClient(), Release("9.9.9", "", server.url("/app.apk").toString(), size, promised), to, percents::add)
            to.toByteArray() to percents
        }
        val wrong = listOf(Triple("other", 5L, "checksum"), Triple("hello", 4L, "larger"), Triple("hello", 6L, "broke off"))
        for ((sent, size, why) in wrong) {
            val error = assertThrows(IOException::class.java) { got(sent, size) }
            assertTrue("${error.message}", error.message!!.contains(why))
        }
        assertThrows(IOException::class.java) { got("hello", 5, code = 404) }
        val (bytes, percents) = got("hello", 5)
        assertArrayEquals("hello".toByteArray(), bytes)
        assertEquals(100, percents.last())
    }
}
