package app.stickler.android

import app.stickler.android.format.Note
import app.stickler.android.format.json
import app.stickler.android.format.FileOffsets
import app.stickler.android.format.FormatV2
import app.stickler.android.format.keptOffset
import app.stickler.android.format.retype
import app.stickler.android.sync.LibraryHost
import app.stickler.android.sync.SyncedSettings
import kotlinx.coroutines.delay
import kotlinx.coroutines.runBlocking
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Test
import uniffi.stickler_core.SyncEvent
import uniffi.stickler_core.Server
import uniffi.stickler_core.SyncStatus
import uniffi.stickler_core.SyncClient
import uniffi.stickler_core.startSync
import java.io.File
import java.nio.file.Files

/** Android's side of sync on the Rust core: its settings as the synced settings, and two libraries syncing through a
 * real Stickler Server (core/tests/server.mjs) with [LibraryHost], on this computer. */
class SyncTest {
    private val repo = generateSequence(File("").absoluteFile) { it.parentFile }.first { File(it, "core/tests/server.mjs").isFile }

    @Test fun settingsMapToTheSyncedKeys() {
        val mine = AppSettings(defaultColor = "mint", spellCheck = false, widgetAliases = mapOf("sum" to "total"))
        val json = SyncedSettings.json(mine)
        assertEquals(JsonPrimitive(false), json["spellChecking"])
        assertEquals(mine, SyncedSettings.apply(json))
        // A key that's missing, or a value Android doesn't understand, is the default; keys it doesn't know are ignored.
        val other = SyncedSettings.apply(Json.parseToJsonElement("""{"defaultColor": "ultraviolet", "stampFormat": "custom", "codeLineNumbers": false}""").jsonObject)
        assertEquals(AppSettings(), other)
        assertEquals(setOf("defaultColor"), SyncedSettings.changes(AppSettings(), AppSettings(defaultColor = "dusk")).keys)
    }

    @Test fun theCaretStaysAfterWhatItFollowed() {
        val old = "Hello world"
        // Typed before it moves it along; typed after it leaves it; a deleted run it was in takes it to where that was.
        assertEquals(12, keptOffset(old, "Oh, Hello world", 8))
        assertEquals(5, keptOffset(old, "Hello there, world", 5))
        assertEquals(15, keptOffset(old, "Hello, my world", 11))
        assertEquals(5, keptOffset(old, "Hello", 8))
    }

    @Test fun cursorsGoBetweenTheEditorsTextAndTheFiles() {
        val note = Note.new().with("text" to json("# Title\n• milk #shop now\nend"))
        val file = (FormatV2.write(note.json)["text"] as JsonPrimitive).content
        assertEquals("Title\nmilk \uFFFC now\nend", file)
        val o = FileOffsets(note.text, file)
        // The editor's offsets after `# ` and `• ` are the file's line starts, and back; a caret in a marker goes to its line's start.
        assertEquals(0, o.file(2)); assertEquals(2, o.memory(0))
        assertEquals(6, o.file(10)); assertEquals(10, o.memory(6)); assertEquals(6, o.file(8))
        // After the tag, and the text's end.
        assertEquals(12, o.file(20)); assertEquals(20, o.memory(12))
        assertEquals(file.length, o.file(note.text.length)); assertEquals(note.text.length, o.memory(file.length))
    }

    @Test fun removingStorageLeavesNoEmptyFolders() {
        val dir = Files.createTempDirectory("stickler-host").toFile()
        val host = LibraryHost(Library(File(dir, "library")), File(dir, "library"), {}, { "{}" }, {})
        host.put("sync/docs/abc/1", byteArrayOf(1))
        host.put("sync/state.json", byteArrayOf(2))
        host.remove("sync/docs/abc/1")
        assertEquals(listOf("state.json"), File(dir, "library/sync").list()!!.toList())
        dir.deleteRecursively()
    }

    @Test fun textTypedWhileAChangeArrivesIsTypedAgain() {
        fun apply(saved: String, typed: String, incoming: String) =
            retype(saved, typed, incoming)?.let { incoming.substring(0, it.start) + it.text + incoming.substring(it.end) } ?: incoming
        // Typed at the end while someone else added to the end too; typed at the start while they changed the middle.
        assertEquals("Hello world?!", apply("Hello world", "Hello world?", "Hello world!"))
        assertEquals("Oh Hello there", apply("Hello world", "Oh Hello world", "Hello there"))
        // A deletion carries over; an object's character doesn't.
        assertEquals("Hello there", apply("Hello world", "Hello world", "Hello there"))
        assertEquals("Hell there", apply("Hello world", "Hell world", "Hello there"))
        assertEquals("Hello there", apply("Hello world", "Hello world￼", "Hello there"))
    }

    private class Device(dir: File) {
        val library = Library(File(dir, "library")).also { it.load() }
        val events = mutableListOf<SyncEvent>()
        var applied: JsonObject? = null
        val host = LibraryHost(library, File(dir, "library"), { synchronized(events) { events += it } },
            settings = { SyncedSettings.json(AppSettings(defaultColor = "mint")).toString() },
            applySettings = { applied = Json.parseToJsonElement(it).jsonObject })
        lateinit var client: SyncClient
        fun status() = synchronized(events) { events.filterIsInstance<SyncEvent.Status>().lastOrNull()?.status }
    }

    private suspend fun until(what: String, check: () -> Boolean) {
        val end = System.currentTimeMillis() + 15_000
        while (!check()) {
            assertTrue("timed out waiting for $what", System.currentTimeMillis() < end)
            delay(50)
        }
    }

    @Test fun twoLibrariesSyncThroughAServer(): Unit = runBlocking {
        val node = runCatching { ProcessBuilder("node", "--version").start().waitFor() == 0 }.getOrDefault(false)
        assumeTrue("needs Node and the server's npm install", node && File(repo, "apps/server/node_modules").isDirectory)
        val server = ProcessBuilder("node", File(repo, "core/tests/server.mjs").path).redirectError(ProcessBuilder.Redirect.INHERIT).start()
        try {
            val info = Json.parseToJsonElement(server.inputStream.bufferedReader().readLine()).jsonObject
            fun s(k: String) = info[k]!!.jsonPrimitive.content
            val tmp = Files.createTempDirectory("stickler-sync").toFile()
            val (phone, tablet) = listOf("Pixel", "Tablet").map { name ->
                Device(File(tmp, name)).apply {
                    val api = Server(s("base"), null)
                    val signed = api.signIn(s("username"), s("password"), name, "Android", "test")
                    client = startSync(host, api, signed.user.profile.username, signed.device.id)
                    library.changed = { id -> runBlocking { client.noteChanged(id) } }
                }
            }
            until("both to connect") { phone.status() == SyncStatus.Connected && tablet.status() == SyncStatus.Connected }
            // The first device's settings went up to the empty account; the second took them.
            until("the account's settings on the tablet") { tablet.applied?.get("defaultColor") == JsonPrimitive("mint") }

            // A note saved on the phone arrives on the tablet, file for file; an edit there comes back.
            val note = Note.new(color = "dusk").with("text" to json("From the phone"))
            phone.library.save(note)
            // The server announces new notes to nobody: the tablet finds it when it catches up (Sync Now, coming back).
            until("the note on the tablet") { runBlocking { tablet.client.syncNow() }; tablet.library.note(note.id)?.text == "From the phone" }
            assertEquals(note.encode(), tablet.library.note(note.id)!!.encode())
            tablet.library.save(tablet.library.note(note.id)!!.with("text" to json("From the phone, edited on the tablet")))
            until("the edit on the phone") { phone.library.note(note.id)?.text == "From the phone, edited on the tablet" }
            // An image put in on the tablet goes up with it, and comes down on the phone with the change that uses it.
            val bytes = "An image from the tablet".toByteArray()
            val image = tablet.library.addImage(bytes, "png")
            val text = tablet.library.note(note.id)!!.text + "\n\uFFFC"
            tablet.library.save(tablet.library.note(note.id)!!.with("text" to json(text),
                "images" to Json.parseToJsonElement("""[{"location": ${text.length - 1}, "file": "$image", "alignment": "left"}]""")))
            until("the image on the phone") { phone.library.imageFile(image).takeIf { it.isFile }?.readBytes()?.contentEquals(bytes) == true }

            for (d in listOf(phone, tablet)) d.client.stop()
            tmp.deleteRecursively()
        } finally {
            server.outputStream.close()
            server.waitFor()
        }
    }
}
