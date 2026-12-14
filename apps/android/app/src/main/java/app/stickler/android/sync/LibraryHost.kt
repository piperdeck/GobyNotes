package app.stickler.android.sync

import app.stickler.android.Library
import app.stickler.android.format.Note
import app.stickler.android.format.json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import uniffi.stickler_core.SyncEvent
import uniffi.stickler_core.SyncHost
import uniffi.stickler_core.Stored
import java.io.File

/**
 * The app's side of the core's sync (core/src/engine.rs, `Host`): the library's notes as their files' JSON, its
 * images, and storage for the documents under `<root>/sync/`. The core calls it from its own threads.
 */
class LibraryHost(
    private val library: Library,
    private val root: File,
    /** What the session says changed. */
    private val events: (SyncEvent) -> Unit,
    /** The device's synced settings (format/Settings.md), and applying the account's. */
    private val settings: () -> String,
    private val applySettings: (String) -> Unit,
    /** A note's open editor, which saves what's waiting before a change from elsewhere goes in. */
    private val flush: (String) -> Unit = {},
    /** A note shared with this person arriving: this person's own values for it. */
    private val arriving: (Note) -> Note = { it },
) : SyncHost {
    override fun noteIds() = library.notes.value.keys.toList()
    override fun note(id: String) = library.note(id)?.encode()
    override fun saveNote(json: String) { stayAttached(); Note.load(json)?.let { library.save(it, fromSync = true) } }
    override fun deleteNote(id: String) { stayAttached(); library.delete(id, fromSync = true) }
    override fun flushEdits(id: String) { stayAttached(); flush(id) }
    override fun sharedNoteArrives(json: String): String = Note.load(json)?.let { arriving(it).encode() } ?: json

    override fun imageNames() = library.notes.value.values.flatMap { imageFiles(it) }.distinct()
    override fun readImage(name: String) = library.imageFile(name).takeIf { it.isFile }?.readBytes()
    override fun writeImage(name: String, data: ByteArray) = Library.writeAtomically(library.imageFile(name), data)

    // Keys are `/`-separated paths, so each is a file under the root.
    private fun file(key: String) = File(root, key)
    override fun load(key: String) = file(key).takeIf { it.isFile }?.readBytes()
    override fun loadPrefix(prefix: String): List<Stored> {
        val dir = file(prefix.substringBeforeLast('/', ""))
        return dir.walkTopDown().filter { it.isFile && !it.name.startsWith(".") }.mapNotNull { f ->
            val key = f.relativeTo(root).invariantSeparatorsPath
            if (key.startsWith(prefix)) Stored(key, f.readBytes()) else null
        }.toList()
    }
    // One at a time: the core stores and removes from several threads, and a folder emptied by one mustn't go while
    // another puts a file in it.
    override fun put(key: String, data: ByteArray) = synchronized(this) { Library.writeAtomically(file(key), data) }
    override fun remove(key: String) = synchronized(this) {
        // The folders a key's file was in go once they're empty, so signing out leaves none behind.
        var f: File? = file(key).takeIf { it.delete() }?.parentFile
        while (f != null && f != root && f.delete()) f = f.parentFile
    }

    override fun event(event: SyncEvent) { stayAttached(); events(event) }
    override fun settings() = settings.invoke()
    override fun applySettings(json: String) { stayAttached(); applySettings.invoke(json) }

    /**
     * Keeps the core's thread attached to the JVM after this callback. These call back into the core, which calls the
     * library's `NoteFiles` on the same thread; JNA detaches a native thread when such a nested callback returns, while
     * this one is still running, and Android aborts the app for it ("attempting to detach while still running code").
     * The core's threads are a fixed pool, so they stay attached for good.
     */
    private fun stayAttached() { runCatching { com.sun.jna.Native.detach(false) } }

    companion object {
        /** Every image a note uses: its own, and its tables' cells'. */
        fun imageFiles(note: Note): List<String> {
            val found = mutableListOf<String>()
            fun scan(e: JsonElement?) {
                when (e) {
                    is JsonObject -> { (e["file"] as? JsonPrimitive)?.takeIf { it.isString }?.let { found += it.content }; e.values.forEach(::scan) }
                    is JsonArray -> e.forEach(::scan)
                    else -> {}
                }
            }
            scan(note.json["images"]); scan(note.json["tables"])
            return found
        }

        /** As the Mac's: a shared note arrives active, in this device's color and text size for new notes. */
        fun arrived(note: Note, color: String, fontSize: Double): Note =
            note.restored().with("color" to json(color), "fontSize" to json(fontSize))
    }
}
