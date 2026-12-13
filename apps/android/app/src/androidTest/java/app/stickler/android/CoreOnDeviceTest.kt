package app.stickler.android

import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import app.stickler.android.sync.Tls
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith
import uniffi.stickler_core.SyncFailure
import uniffi.stickler_core.lookUp
import uniffi.stickler_core.noteDocument
import uniffi.stickler_core.noteDocumentSummary

/** The Rust core on a device: it loads, and checks a server's certificate against Android's trust store. */
@RunWith(AndroidJUnit4::class)
class CoreOnDeviceTest {
    @Test fun theCoreLoads() {
        val summary = noteDocumentSummary(noteDocument("a😀b", "piper"))
        assertEquals(4uL, summary.utf16Length)
    }

    /** Needs the network: example.com's and letsencrypt.org's certificates are trusted (letsencrypt.org's names no OCSP
     * responder, as Let's Encrypt's don't), wrong.host.badssl.com's isn't, and none of them is a Stickler Server. */
    @Test fun certificatesAreCheckedByAndroid() {
        Tls.start(InstrumentationRegistry.getInstrumentation().targetContext)
        fun code(host: String) = runBlocking { try { lookUp(host); null } catch (e: SyncFailure.Server) { e.code } }
        assertEquals("no_server", code("example.com"))
        assertEquals("no_server", code("letsencrypt.org"))
        assertEquals("untrusted", code("wrong.host.badssl.com"))
    }
}
