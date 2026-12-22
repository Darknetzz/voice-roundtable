package org.roste.roundtable

import android.content.Context
import android.system.Os
import androidx.annotation.Keep
import java.io.File

/** Is told what an engine sends, from any thread. */
@Keep
interface Ear {
    fun text(text: String)

    fun bytes(bytes: ByteArray)
}

/**
 * The engine inside this app: the library `android/native` makes. A function that fails throws a
 * `RuntimeException` that says why.
 */
object Native {
    /** False on a phone of another kind than the library was made for. */
    val possible by lazy { runCatching { System.loadLibrary("roundtable_android") }.isSuccess }

    @Volatile private var started = false

    @JvmStatic external fun hand(name: String, secret: String?)

    @JvmStatic private external fun start(folder: String)

    @JvmStatic external fun connect(ear: Ear)

    @JvmStatic external fun disconnect()

    @JvmStatic external fun text(text: String)

    @JvmStatic external fun bytes(bytes: ByteArray)

    @JvmStatic private external fun busy(): Boolean

    /** Write everything but the keys into a zip file. Takes a while. */
    @JvmStatic external fun backup(path: String)

    /** Add what a backup has that is not here, and say in a line what came. Takes a while. */
    @JvmStatic external fun restore(path: String): String

    /** Whether a reply is on its way in it. May wait for the engine: not for the main thread. */
    val isBusy get() = started && busy()

    /** Start it, once, with what it keeps where no backup reaches. */
    @Synchronized
    fun begin(context: Context, keys: Keys) {
        if (started) return
        check(possible) { "This phone cannot run it." }
        Os.setenv("TMPDIR", context.cacheDir.path, true)
        keys.all().forEach { (name, secret) -> hand(name, secret) }
        start(File(context.noBackupFilesDir, "roundtable").apply { mkdirs() }.path)
        started = true
    }
}

/** The line to it. */
class OwnLine(private val context: Context, private val keys: Keys) : Inside {
    override fun begin(ear: Ear) {
        Native.begin(context, keys)
        Native.connect(ear)
    }

    override fun send(text: String) = runCatching { Native.text(text) }.isSuccess

    override fun send(bytes: ByteArray) = runCatching { Native.bytes(bytes) }.isSuccess

    override val behind get() = 0L

    override fun close() {
        if (Native.possible) runCatching { Native.disconnect() }
    }
}
