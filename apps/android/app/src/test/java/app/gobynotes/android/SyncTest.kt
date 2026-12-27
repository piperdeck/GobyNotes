package app.gobynotes.android

import app.gobynotes.android.format.Note
import app.gobynotes.android.format.json
import app.gobynotes.android.format.LineParser
import app.gobynotes.android.format.Marker
import app.gobynotes.android.format.Markdown
import app.gobynotes.android.format.commonEnds
import app.gobynotes.android.format.keptOffset
import app.gobynotes.android.format.retype
import app.gobynotes.android.sync.LibraryHost
import app.gobynotes.android.sync.SyncedSettings
import kotlinx.coroutines.delay
import kotlinx.coroutines.runBlocking
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Test
import uniffi.goby_core.SyncEvent
import uniffi.goby_core.Server
import uniffi.goby_core.SyncStatus
import uniffi.goby_core.SyncClient
import uniffi.goby_core.startSync
import java.io.File
import java.nio.file.Files

/** Android's side of sync on the Rust core: its settings as the synced settings, and two libraries syncing through a
 * real Goby Server (core/tests/server.mjs) with [LibraryHost], on this computer. */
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

    @Test fun whatChangedIsNeverHalfACharacter() {
        assertEquals(5 to 6, commonEnds("Hello world", "Hello, my world"))
        // All of what's shared is the start's; the end has only what's left.
        assertEquals(2 to 0, commonEnds("aa", "aaa"))
        // Two emoji that share half of their pair: the whole of each is what changed.
        assertEquals(1 to 1, commonEnds("a\uD83D\uDE00b", "a\uD83D\uDE01b"))
        assertEquals(1 to 1, commonEnds("a\uD83D\uDE00b", "a\uD83C\uDE00b"))
    }

    @Test fun aNoteInMemoryIsItsFilesText() {
        // Cursors need no converting: the note in memory has the file's text, its lines' styles kept beside it.
        val note = Note.load("""{"id":"6F1D2A4E-0B7C-4E39-9A51-2C8D3E4F5A6B","formatVersion":2,"text":"Title\nmilk \uFFFC now\nend",""" +
            """"styles":[{"line":0,"style":"heading","level":1},{"line":1,"style":"bullet","future":true}],"tags":[{"location":11,"name":"shop"}]}""")!!
        assertEquals("Title\nmilk \uFFFC now\nend", note.text)
        assertEquals(1, LineParser.parse(note.lines, 0).heading)
        assertEquals(Marker.BULLET, LineParser.parse(note.lines, 6).marker)
        assertEquals(6, LineParser.parse(note.lines, 6).contentStart)
        assertEquals("# Title\n- milk #shop now\nend\n", Markdown().export(note))
        // A style's keys this version doesn't know are kept.
        assertTrue(note.encode().contains("\"future\" : true"))
    }

    @Test fun removingStorageLeavesNoEmptyFolders() {
        val dir = Files.createTempDirectory("goby-host").toFile()
        val host = LibraryHost(Library(File(dir, "library")), {}, { "{}" }, {})
        host.put("sync/docs/abc/1", byteArrayOf(1))
        host.put("sync/state.json", byteArrayOf(2))
        host.remove("sync/docs/abc/1")
        assertEquals(listOf("state.json"), File(dir, "library/Notes/sync").list()!!.toList())
        dir.deleteRecursively()
    }

    /** Images' names come from notes others wrote: none reaches a file outside the images' folder. */
    @Test fun anImagesNameStaysInItsFolder() {
        val dir = Files.createTempDirectory("goby-images").toFile()
        val library = Library(File(dir, "library"))
        val host = LibraryHost(library, {}, { "{}" }, {})
        File(dir, "library/Notes").mkdirs()
        val secret = File(dir, "library/Notes/secret.json").apply { writeText("secret") }
        for (name in listOf("../secret.json", "../../out.png", "a/b.png", ".hidden", "..", "")) {
            assertEquals(name, null, host.readImage(name))
            host.writeImage(name, byteArrayOf(1))
        }
        assertEquals("secret", secret.readText())
        assertFalse(File(dir, "library/out.png").exists())
        host.writeImage("ok.png", byteArrayOf(7))
        assertEquals(listOf("ok.png"), library.imagesDir.list()!!.toList())
        assertEquals(7.toByte(), host.readImage("ok.png")!!.single())
        dir.deleteRecursively()
    }

    /** Undo in the list of notes takes back only what was done there. */
    @Test fun undoingAChangeKeepsWhatCameSince() {
        val before = Note.new().with("text" to json("one"), "starred" to json(true))
        val archived = before.archived()
        val edited = archived.with("text" to json("one, two"), "future" to json(1))
        val undone = edited.undoing(before, archived)
        assertTrue(undone.isActive && undone.starred)
        assertEquals("one, two", undone.text)
        assertEquals(json(1), undone.json["future"])
        assertEquals(before, archived.undoing(before, archived))
    }

    @Test fun aLibraryFromBeforeIsMigrated() {
        val dir = Files.createTempDirectory("goby-migrate").toFile()
        val note = Note.new(color = "dusk").with("text" to json("From before"))
        File(dir, "library/Notes").mkdirs()
        File(dir, "library/Notes/${note.id}.json").writeText(note.encode())
        File(dir, "library/sync").mkdirs()
        File(dir, "library/sync/state.json").writeText("{}")
        val library = Library(File(dir, "library")).also { it.load() }
        assertEquals(note.encode(), library.note(note.id)!!.encode())
        assertEquals(note.encode(), File(dir, "library/Notes/json-backup/${note.id}.json").readText())
        assertTrue(File(dir, "library/Notes/docs/${note.id.uppercase()}").isDirectory)
        // Sync's state moved in beside the notes' documents, as the Mac keeps it.
        assertEquals("{}", File(dir, "library/Notes/sync/state.json").readText())
        assertFalse(File(dir, "library/sync").exists())
        // And it's all read again from the documents.
        assertEquals(note.encode(), Library(File(dir, "library")).also { it.load() }.note(note.id)!!.encode())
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
        val host = LibraryHost(library, { synchronized(events) { events += it } },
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
            val tmp = Files.createTempDirectory("goby-sync").toFile()
            val (phone, tablet) = listOf("Pixel", "Tablet").map { name ->
                Device(File(tmp, name)).apply {
                    val api = Server(s("base"), null)
                    val signed = api.signIn(s("username"), s("password"), name, "Android", "test")
                    client = startSync(host, library.core, api, signed.user.profile.username, signed.device.id)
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
