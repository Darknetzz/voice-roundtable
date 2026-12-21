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

/** Keeps the computer paired with: encrypted, with a key that never leaves this phone. */
class Store(context: Context) {
    private val file = File(context.noBackupFilesDir, "computer")

    fun load(): Computer? = runCatching {
        if (!file.exists()) return null
        val kept = file.readBytes()
        val cipher = Cipher.getInstance(CIPHER)
        cipher.init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(128, kept, 0, IV))
        val all = JSONObject(String(cipher.doFinal(kept, IV, kept.size - IV)))
        Computer(
            all.getString("name"),
            all.getJSONArray("addresses").strings(),
            all.getInt("port"),
            all.getString("key"),
            all.getString("token"),
        )
    }.getOrNull() // The key is gone or the file is broken: pairing again is all there is to do.

    fun save(computer: Computer?) {
        if (computer == null) {
            file.delete()
            return
        }
        val all = JSONObject()
            .put("name", computer.name)
            .put("addresses", JSONArray(computer.addresses))
            .put("port", computer.port)
            .put("key", computer.key)
            .put("token", computer.token)
        val cipher = Cipher.getInstance(CIPHER)
        cipher.init(Cipher.ENCRYPT_MODE, key())
        val fresh = File(file.path + ".new")
        fresh.writeBytes(cipher.iv + cipher.doFinal(all.toString().toByteArray()))
        fresh.renameTo(file)
    }

    private fun key(): SecretKey {
        val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (store.getKey(NAME, null) as? SecretKey)?.let { return it }
        val spec = KeyGenParameterSpec.Builder(NAME, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .build()
        return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore").apply { init(spec) }.generateKey()
    }

    private companion object {
        const val CIPHER = "AES/GCM/NoPadding"
        const val NAME = "computer"
        const val IV = 12
    }
}
