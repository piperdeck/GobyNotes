package app.stickler.android

import android.content.Context
import android.util.Log
import app.stickler.android.format.Note
import app.stickler.android.format.TagParser
import app.stickler.android.format.tags
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import java.io.File
import java.security.MessageDigest
import java.time.Instant
import java.time.temporal.ChronoUnit

/**
 * The note library: `<filesDir>/library/Notes/<UUID>.json`, one note per file, and images in
 * `Notes/Images/`, as on the Mac. Every write is atomic (a temporary file, then a rename).
 */
class Library(root: File) {
    val notesDir = File(root, "Notes")
    val imagesDir = File(notesDir, "Images")
    private val _notes = MutableStateFlow<Map<String, Note>>(emptyMap())
    val notes: StateFlow<Map<String, Note>> = _notes

    /** Notes whose files couldn't be read are left alone, never overwritten. */
    fun load() {
        notesDir.mkdirs()
        val found = HashMap<String, Note>()
        notesDir.listFiles { f -> f.name.endsWith(".json") }?.forEach { file ->
            val note = runCatching { Note.load(file.readText()) }.getOrNull()
            if (note == null) Log.w("Stickler", "Skipping unreadable note ${file.name}") else found[note.id] = note
        }
        _notes.value = found
        purgeTrash()
    }

    fun note(id: String) = _notes.value[id]

    /** Told of each note saved or deleted here, but not of those sync saves or deletes ([Sync]). */
    @Volatile var changed: ((String) -> Unit)? = null

    fun save(note: Note, fromSync: Boolean = false) {
        synchronized(this) {
            if (_notes.value[note.id] == note && file(note.id).exists()) return
            writeAtomically(file(note.id), note.encode().toByteArray())
            _notes.value = _notes.value + (note.id to note)
        }
        if (!fromSync) changed?.invoke(note.id)
    }

    fun delete(id: String, fromSync: Boolean = false) {
        synchronized(this) {
            file(id).delete()
            _notes.value = _notes.value - id
        }
        if (!fromSync) changed?.invoke(id)
    }

    /** Deletes the notes that have been in the trash for 30 days, as the Mac does. */
    fun purgeTrash(now: Instant = Instant.now()) {
        for (note in _notes.value.values) {
            val trashed = note.trashedAt ?: continue
            if (trashed.plus(Note.TRASH_DAYS, ChronoUnit.DAYS) <= now) delete(note.id)
        }
    }

    private fun file(id: String) = File(notesDir, "$id.json")

    /** Stores image bytes under the name every Stickler gives them: the first 32 hex digits of their SHA-256. */
    fun addImage(bytes: ByteArray, extension: String): String {
        val hash = MessageDigest.getInstance("SHA-256").digest(bytes).joinToString("") { "%02x".format(it) }.take(32)
        val name = "$hash.$extension"
        val file = File(imagesDir, name)
        if (!file.exists()) { imagesDir.mkdirs(); writeAtomically(file, bytes) }
        return name
    }

    fun imageFile(name: String) = File(imagesDir, name)

    /** Something shared to Stickler, on its way into a note, which the note's editor puts in when it opens. */
    data class Incoming(val note: String, val text: String?, val images: List<String>)
    val incoming = MutableStateFlow<Incoming?>(null)

    /** Copies an image from another app into the library; null when it can't be read. */
    fun addImage(context: Context, uri: android.net.Uri): String? {
        val type = context.contentResolver.getType(uri) ?: "image/png"
        val bytes = runCatching { context.contentResolver.openInputStream(uri)?.use { it.readBytes() } }.getOrNull() ?: return null
        val ext = when {
            type.contains("jpeg") || type.contains("jpg") -> "jpeg"; type.contains("gif") -> "gif"; type.contains("webp") -> "webp"
            type.contains("heic") || type.contains("heif") -> "heic"; type.contains("svg") -> "svg"; else -> "png"
        }
        return addImage(bytes, ext)
    }

    val active get() = _notes.value.values.filter { it.isActive }
    /** Starred first, then the rest, each most recently changed first, as in the Mac's All Notes. */
    fun sorted(notes: Collection<Note>) = notes.sortedWith(compareByDescending<Note> { it.starred }.thenByDescending { it.modifiedAt })

    /** Every tag used in notes that aren't trashed, most used first. */
    fun tagCounts(): List<Pair<String, Int>> {
        val counts = LinkedHashMap<String, Pair<String, Int>>()
        for (note in _notes.value.values.filter { !it.isTrashed }.sortedByDescending { it.modifiedAt }) {
            for (key in note.tags().map(TagParser::key).toSet()) {
                val spelled = note.tags().first { TagParser.key(it) == key }
                counts[key] = (counts[key]?.first ?: spelled) to ((counts[key]?.second ?: 0) + 1)
            }
        }
        return counts.values.sortedWith(compareByDescending<Pair<String, Int>> { it.second }.thenBy { it.first.lowercase() })
    }

    companion object {
        lateinit var shared: Library
            private set

        fun init(context: Context) {
            if (::shared.isInitialized) return
            shared = Library(File(context.filesDir, "library")).also { it.load() }
        }

        fun writeAtomically(file: File, bytes: ByteArray) {
            file.parentFile?.mkdirs()
            val tmp = File(file.parentFile, ".${file.name}.tmp")
            tmp.outputStream().use { it.write(bytes); it.fd.sync() }
            if (!tmp.renameTo(file)) { tmp.delete(); error("Couldn't save ${file.name}") }
        }
    }
}
