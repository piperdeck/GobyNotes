package app.gobynotes.android.sync

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * The device's token for its server (specs/features/sync.md, "Connecting": in the platform's secure storage),
 * encrypted with a key that never leaves Android's Keystore. The remembered password is one too, in a [file] of its own.
 */
class TokenStore(context: Context, file: String = "sync-token") {
    private val prefs = context.getSharedPreferences(file, Context.MODE_PRIVATE)

    private fun key(): SecretKey {
        val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (store.getEntry(ALIAS, null) as? KeyStore.SecretKeyEntry)?.let { return it.secretKey }
        val spec = KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM).setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE).build()
        return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore").apply { init(spec) }.generateKey()
    }

    var token: String?
        get() = runCatching {
            val iv = Base64.decode(prefs.getString("iv", null) ?: return null, Base64.NO_WRAP)
            val data = Base64.decode(prefs.getString("token", null) ?: return null, Base64.NO_WRAP)
            val cipher = Cipher.getInstance(TRANSFORMATION).apply { init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(128, iv)) }
            String(cipher.doFinal(data))
        }.getOrNull()
        set(value) {
            if (value == null) { prefs.edit().clear().apply(); return }
            val cipher = Cipher.getInstance(TRANSFORMATION).apply { init(Cipher.ENCRYPT_MODE, key()) }
            val data = cipher.doFinal(value.toByteArray())
            prefs.edit().putString("iv", Base64.encodeToString(cipher.iv, Base64.NO_WRAP))
                .putString("token", Base64.encodeToString(data, Base64.NO_WRAP)).apply()
        }

    private companion object {
        const val ALIAS = "goby-sync-token"
        const val TRANSFORMATION = "AES/GCM/NoPadding"
    }
}
