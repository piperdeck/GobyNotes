package app.gobynotes.android.sync

import android.util.Log
import app.gobynotes.android.Library
import app.gobynotes.android.format.Note
import app.gobynotes.android.format.json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import uniffi.goby_core.SyncEvent
import uniffi.goby_core.SyncHost
import uniffi.goby_core.Stored

/**
 * The app's side of the core's sync (core/src/engine.rs, `SyncHost`): the images, and the core's state under
 * `Notes/sync/`, through the library's storage. The notes themselves are the library's. The core calls it from its
 * own threads.
 */
class LibraryHost(
    private val library: Library,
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
    override fun flushEdits(id: String) { stayAttached(); flush(id) }
    override fun sharedNoteArrives(json: String): String = Note.load(json)?.let { arriving(it).encode() } ?: json

    override fun imageNames() = library.notes.value.values.flatMap { imageFiles(it) }.distinct()
    override fun readImage(name: String) = library.imageFile(name).takeIf { it.isFile }?.readBytes()
    override fun writeImage(name: String, data: ByteArray) {
        if (!library.isImageName(name)) return
        runCatching { Library.writeAtomically(library.imageFile(name), data) }
            .onSuccess { library.imagesArrived.tryEmit(name) }.onFailure { Log.w("Goby", "Image $name not saved", it) }
    }

    // Storage, the library's
    override fun load(key: String) = library.files.load(key)
    override fun loadPrefix(prefix: String): List<Stored> = library.files.loadPrefix(prefix)
    override fun put(key: String, data: ByteArray) = library.files.put(key, data)
    override fun remove(key: String) = library.files.remove(key)

    override fun event(event: SyncEvent) { stayAttached(); events(event) }
    override fun settings() = settings.invoke()
    override fun applySettings(json: String) { stayAttached(); applySettings.invoke(json) }

    private fun stayAttached() = Library.stayAttached()

    companion object {
        /** Every image a note uses: its own, its tables' cells' and its checklist widgets'. */
        fun imageFiles(note: Note): List<String> {
            val found = mutableListOf<String>()
            fun scan(e: JsonElement?) {
                when (e) {
                    is JsonObject -> { (e["file"] as? JsonPrimitive)?.takeIf { it.isString }?.let { found += it.content }; e.values.forEach(::scan) }
                    is JsonArray -> e.forEach(::scan)
                    else -> {}
                }
            }
            scan(note.json["images"]); scan(note.json["tables"]); scan(note.json["widgets"])
            return found
        }

        /** As the Mac's: a shared note arrives active, in this device's color and text size for new notes. */
        fun arrived(note: Note, color: String, fontSize: Double): Note =
            note.restored().with("color" to json(color), "fontSize" to json(fontSize))
    }
}
