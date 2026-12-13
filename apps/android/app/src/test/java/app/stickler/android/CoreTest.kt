package app.stickler.android

import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Test
import uniffi.stickler_core.Server
import uniffi.stickler_core.SyncFailure
import uniffi.stickler_core.noteDocument
import uniffi.stickler_core.noteDocumentSummary
import uniffi.stickler_core.serverAddress

/** The Rust core (core/, specs/initiatives/rust-core.md) through UniFFI, on this computer. */
class CoreTest {
    @Test fun documentsKeepUtf16LengthsAndTheirAuthor() {
        val summary = noteDocumentSummary(noteDocument("a😀b", "piper"))
        assertEquals("a😀b", summary.text)
        assertEquals(4uL, summary.utf16Length)
        assertEquals("piper", summary.lastMessage)
    }

    /** An async call into the core, awaited from a coroutine: a server that isn't there is "offline". */
    @Test fun syncCallsRunOnTheCoresRuntime() {
        assertEquals("https://host:8443", serverAddress("host:8443"))
        val code = runBlocking {
            try { Server("http://127.0.0.1:9", null).info(); null } catch (e: SyncFailure.Server) { e.code }
        }
        assertEquals("offline", code)
    }
}
