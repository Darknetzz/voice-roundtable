package org.roste.roundtable

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/** The computer this phone is paired with. */
data class Computer(
    val name: String,
    /** The one that worked last goes first. */
    val addresses: List<String>,
    val port: Int,
    /** SHA-256 of its certificate: no other is talked to. */
    val key: String,
    /** What the computer knows this phone by. */
    val token: String,
)

/** Keeps the computer paired with. */
class Store(context: Context) {
    private val file = Sealed(File(context.noBackupFilesDir, "computer"), "computer")

    // The key is gone or the file is broken: pairing again is all there is to do.
    fun load(): Computer? = runCatching {
        val all = JSONObject(file.read() ?: return null)
        Computer(
            all.getString("name"),
            all.getJSONArray("addresses").strings(),
            all.getInt("port"),
            all.getString("key"),
            all.getString("token"),
        )
    }.getOrNull()

    fun save(computer: Computer?) = file.write(
        computer?.run {
            JSONObject()
                .put("name", name)
                .put("addresses", JSONArray(addresses))
                .put("port", port)
                .put("key", key)
                .put("token", token)
                .toString()
        },
    )
}

/**
 * The keys of the servers used on this phone, by the names `providers.toml` has them by. They go to
 * the engine and nowhere else: no screen is given one back.
 */
class Keys(context: Context) {
    private val file = Sealed(File(context.noBackupFilesDir, "keys"), "keys")

    // Without the key of this phone they cannot be read again: each server says that its own is missing.
    @Synchronized
    fun all(): Map<String, String> = runCatching {
        val all = JSONObject(file.read() ?: return emptyMap())
        all.keys().asSequence().associateWith(all::getString)
    }.getOrDefault(emptyMap())

    /** Null takes one away. */
    @Synchronized
    fun put(changes: Map<String, String?>) {
        val all = (all() + changes).mapNotNull { (name, secret) -> secret?.let { name to it } }.toMap()
        file.write(if (all.isEmpty()) null else JSONObject(all).toString())
    }
}

/** A file encrypted with a key that never leaves this phone. */
private class Sealed(private val file: File, private val name: String) {
    fun read(): String? {
        if (!file.exists()) return null
        val kept = file.readBytes()
        val cipher = Cipher.getInstance(CIPHER)
        cipher.init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(128, kept, 0, IV))
        return String(cipher.doFinal(kept, IV, kept.size - IV))
    }

    /** Null takes the file away. */
    fun write(text: String?) {
        if (text == null) {
            file.delete()
            return
        }
        val cipher = Cipher.getInstance(CIPHER)
        cipher.init(Cipher.ENCRYPT_MODE, key())
        val fresh = File(file.path + ".new")
        fresh.writeBytes(cipher.iv + cipher.doFinal(text.toByteArray()))
        check(fresh.renameTo(file)) { "${file.name} could not be saved" }
    }

    private fun key(): SecretKey {
        val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (store.getKey(name, null) as? SecretKey)?.let { return it }
        val spec = KeyGenParameterSpec.Builder(name, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .build()
        return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore").apply { init(spec) }.generateKey()
    }

    private companion object {
        const val CIPHER = "AES/GCM/NoPadding"
        const val IV = 12
    }
}
