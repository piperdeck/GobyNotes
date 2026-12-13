package app.stickler.android.sync

import android.content.Context

/**
 * Lets the Rust core check servers' certificates against Android's own trust store, the user's certificates included
 * (core/src/android.rs). Must run before the first connection.
 */
object Tls {
    @Volatile private var started = false

    fun start(context: Context) {
        if (started) return
        // JNA loads the core for the bindings without registering JNI functions: loading it this way too does.
        System.loadLibrary("stickler_core")
        init(context.applicationContext)
        started = true
    }

    @JvmStatic private external fun init(context: Context)
}
