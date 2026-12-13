package app.stickler.android

import app.stickler.android.format.Note
import app.stickler.android.sync.NoteSync
import org.automerge.Document
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

/**
 * The note ↔ Automerge document mapping (format/SyncFormat.md), checked against the shared fixtures
 * as the Mac's SyncMappingTests checks them: every note fixture round-trips through its documents,
 * every app's documents in format/fixtures/sync read back as their notes, and each merge scenario
 * merges as recorded.
 *
 * `STICKLER_WRITE_SYNC_FIXTURES=1 ./gradlew :app:testDebugUnitTest --tests '*SyncMappingTest*' --rerun`
 * writes this app's documents (`<name>.android.*.automerge`) instead of checking them.
 */
class SyncMappingTest {
    private val notesDir = generateSequence(File("").absoluteFile) { it.parentFile }
        .map { File(it, "format/fixtures/notes") }.first { it.isDirectory }
    private val dir = File(notesDir.parentFile, "sync")
    private val fixtures = notesDir.listFiles()!!.filter { it.name.endsWith(".json") && !it.name.endsWith(".saved.json") }.sortedBy { it.name }
    private val merges = File(dir, "merges").listFiles()!!.filter { it.isDirectory }.sortedBy { it.name }
    /** The apps that commit documents: each reads every app's. */
    private val apps = listOf("mac", "android")

    private fun load(file: File) = Note.load(file.readText())!!
    /**
     * What a fixture comes back from sync as: what this app saves it as (old files save in today's form), less what lines'
     * styles entries hold that mapping version 1 has no place for (`FormatV2.LINE_DATA`).
     */
    private fun expected(file: File) = load(file).with(app.stickler.android.format.FormatV2.LINE_DATA to null).encode()

    private fun documents(note: Note, owner: Boolean = true): Pair<Document, Document> {
        val shared = NoteSync.newSharedDocument()
        val personal = NoteSync.newPersonalDocument()
        NoteSync.apply(note, shared, personal, owner)
        return shared to personal
    }

    @Test fun everyFixtureRoundTrips() {
        assertTrue(fixtures.size >= 5)
        for (file in fixtures) {
            val note = load(file)
            val (shared, personal) = documents(note)
            assertEquals("${file.name} in memory", expected(file), NoteSync.note(shared, personal, note).encode())
            val s = Document.load(shared.save())
            val p = Document.load(personal.save())
            assertEquals("${file.name} saved and loaded", expected(file), NoteSync.note(s, p, note).encode())
            // Saving it again unchanged changes nothing.
            val heads = s.heads.toList() to p.heads.toList()
            NoteSync.apply(note, s, p)
            assertEquals("${file.name} applied again", heads, s.heads.toList() to p.heads.toList())
        }
    }

    @Test fun committedDocumentsReadAsTheirNotes() {
        if (System.getenv("STICKLER_WRITE_SYNC_FIXTURES") == "1") {
            for (file in fixtures) {
                val (shared, personal) = documents(load(file))
                val name = file.name.removeSuffix(".json")
                File(dir, "$name.android.shared.automerge").writeBytes(shared.save())
                File(dir, "$name.android.personal.automerge").writeBytes(personal.save())
            }
            return
        }
        for (file in fixtures) for (app in apps) {
            val name = file.name.removeSuffix(".json")
            val shared = File(dir, "$name.$app.shared.automerge")
            val personal = File(dir, "$name.$app.personal.automerge")
            assertTrue("no $app documents for ${file.name}", shared.exists() && personal.exists())
            val note = NoteSync.note(Document.load(shared.readBytes()), Document.load(personal.readBytes()), load(file))
            assertEquals("${shared.name} doesn't read as ${file.name}", expected(file), note.encode())
        }
    }

    /** `base` → documents, `a` and `b` applied to two forks of them, merged. */
    private fun merged(scenario: File): Note {
        val base = load(File(scenario, "base.json"))
        val (shared, personal) = documents(base)
        val forks = listOf("a", "b").map { side ->
            val fork = shared.fork() to personal.fork()
            NoteSync.apply(load(File(scenario, "$side.json")), fork.first, fork.second)
            fork
        }
        forks[0].first.merge(forks[1].first)
        forks[0].second.merge(forks[1].second)
        return NoteSync.note(forks[0].first, forks[0].second, base)
    }

    @Test fun mergesMergeAsRecorded() {
        assertTrue(merges.size >= 4)
        for (scenario in merges) {
            assertEquals(scenario.name, File(scenario, "merged.json").readText(), merged(scenario).encode())
        }
    }

    /** Text typed before objects moves them; it doesn't remake them. */
    @Test fun objectsKeepTheirKeysThroughEdits() {
        val scenario = File(dir, "merges/text-and-objects")
        val (shared, personal) = documents(load(File(scenario, "base.json")))
        fun keys() = (shared.get(org.automerge.ObjectId.ROOT, "objects").get() as org.automerge.AmValue.Map).let { shared.keys(it.id).get().sorted() }
        val before = keys()
        NoteSync.apply(load(File(scenario, "a.json")), shared, personal)
        assertEquals(16, before.size)
        assertEquals(before, keys())
    }

    /** The window frame, pinning and collapsing to a bar are each device's own. */
    @Test fun deviceKeysStayOnTheDevice() {
        val note = load(File(notesDir, "window.json"))
        val (shared, personal) = documents(note)
        val elsewhere = NoteSync.note(shared, personal, null)
        for (key in listOf("frame", "collapsedToBar")) {
            assertTrue(note.json.containsKey(key))
            assertFalse(elsewhere.json.containsKey(key))
        }
        assertEquals("false", elsewhere.json["pinned"].toString())
        assertEquals(note.text, elsewhere.text)
    }

    /** The owner's trash is everyone's; anyone else's is their own. */
    @Test fun onlyTheOwnersTrashIsShared() {
        val trashed = load(File(notesDir, "trashed.json"))
        val kept = trashed.with("trashedAt" to null)
        val (shared, theirs) = documents(trashed, owner = false)
        val mine = NoteSync.newPersonalDocument()
        fun trash(personal: Document) = NoteSync.note(shared, personal, null).trashedAt
        assertEquals(trashed.trashedAt, trash(theirs))
        assertNull(trash(mine))
        NoteSync.apply(kept, shared, theirs, owner = false)
        NoteSync.apply(trashed, shared, mine)
        assertEquals(trashed.trashedAt, trash(theirs))
        NoteSync.apply(trashed, shared, theirs, owner = false)
        NoteSync.apply(kept, shared, mine)
        assertNull(trash(theirs))
    }

    /** Edits in several places, emoji included, go in as those edits, not as one rewrite. */
    @Test fun textChangesAreTheirDifference() {
        val note = load(File(notesDir, "text.json"))
        val (shared, personal) = documents(note)
        val edited = note.with("text" to kotlinx.serialization.json.JsonPrimitive(note.text.replace("apples", "pears").replace("🛒", "🧺")))
        val other = shared.fork()
        NoteSync.apply(edited, shared, personal)
        // A concurrent edit between the two changes survives them.
        val tx = other.startTransaction()
        val textId = (other.get(org.automerge.ObjectId.ROOT, "text").get() as org.automerge.AmValue.Text).id
        val at = other.text(textId).get().let { it.codePointCount(0, it.indexOf("milk")) }
        tx.spliceText(textId, at.toLong(), 0, "oat ")
        tx.commit()
        shared.merge(other)
        val text = NoteSync.note(shared, personal, note).text
        assertTrue(text, text.startsWith("# Groceries 🧺") && "• pears" in text && "[ ] oat milk" in text)
        assertArrayEquals(text.toByteArray(), note.text.replace("apples", "pears").replace("🛒", "🧺").replace("milk", "oat milk").toByteArray())
    }
}
