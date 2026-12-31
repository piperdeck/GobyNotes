package app.gobynotes.android

import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import app.gobynotes.android.format.Note
import app.gobynotes.android.format.json
import app.gobynotes.android.sync.Sync
import kotlinx.coroutines.delay
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Test
import org.junit.runner.RunWith
import uniffi.goby_core.Server
import uniffi.goby_core.SyncStatus

/**
 * The app's own sync ([Sync]) with a real Goby Server: run by `scripts/check-sign-in.sh`, which starts a test server
 * and says where it is. Skipped otherwise.
 */
@RunWith(AndroidJUnit4::class)
class SignInTest {
    private val args = InstrumentationRegistry.getArguments()
    private val context = InstrumentationRegistry.getInstrumentation().targetContext

    @Test fun signingInAndOut() = runBlocking {
        val address = args.getString("server")
        assumeTrue("needs a server: scripts/check-sign-in.sh", address != null)
        val username = args.getString("username")!!; val password = args.getString("password")!!
        Library.init(context)
        Sync.init(context)
        assertEquals("the app is signed in already", null, Sync.account.value)
        // Another device of the account's, to ask the server with.
        val api = Server(address!!, null)
        api.signIn(username, password, "Asking", "Android", "test")
        val devices = api.devices().map { it.id }.toSet()
        val note = Note.new().with("text" to json("From this device"))
        Library.shared.save(note)
        suspend fun signIn() = Sync.begin(Sync.signIn(Sync.lookUp(address), username, password), replace = false)

        // Signed in: connected, with this device's note on the server, and one made after.
        signIn()
        until("connected") { Sync.status.value == SyncStatus.Connected }
        until("this device's note on the server") { note.id in Sync.notes.value }
        val later = Note.new().with("text" to json("Later"))
        Library.shared.save(later)
        until("a note made since on the server") { api.plan(listOf(later.id)).upload == 0u }
        until("the account's profile") { Sync.profile.value?.username == username }
        Sync.signOut()
        assertSignedOut()

        // Signed out while it's still starting: it doesn't go on, and its notes stay.
        signIn()
        Sync.signOut()
        delay(3_000)
        assertSignedOut()
        assertTrue(Library.shared.note(note.id) != null)
        // Signing in again straight after signing out waits for that to finish: it clears the sync files, and takes
        // the last sign-in off the server at the very end. With enough notes, that takes longer than signing in.
        repeat(50) { Library.shared.save(Note.new().with("text" to json("Note $it"))) }
        repeat(25) {
            signIn()
            Sync.signOut()
            val pending = Sync.signIn(Sync.lookUp(address), username, password)
            assertEquals(devices + pending.account.deviceId, api.devices().map { it.id }.toSet())
            Sync.cancel(pending)
            until("the sign-in cancelled") { api.devices().map { it.id }.toSet() == devices }
        }
        // Neither sign-in is left on the server.
        assertEquals(devices, api.devices().map { it.id }.toSet())
        api.signOut("current")
        for (n in Library.shared.notes.value.keys) Library.shared.delete(n)
    }

    private suspend fun until(what: String, check: suspend () -> Boolean) {
        val end = System.currentTimeMillis() + 15_000
        while (!check()) {
            assertTrue("timed out waiting for $what: ${Sync.status.value}, ${Sync.lastError.value}", System.currentTimeMillis() < end)
            delay(50)
        }
    }

    private fun assertSignedOut() {
        assertEquals(null, Sync.account.value)
        assertEquals(SyncStatus.Offline, Sync.status.value)
        assertTrue(Sync.notes.value.isEmpty() && Sync.peers.value.isEmpty() && Sync.profile.value == null)
    }
}
