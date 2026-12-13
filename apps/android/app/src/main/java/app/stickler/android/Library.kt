package app.stickler.android

import android.content.Context
import android.util.Log
import app.stickler.android.format.FormatV2
import app.stickler.android.format.Note
import app.stickler.android.format.TagParser
import app.stickler.android.format.parseDate
import app.stickler.android.format.stampDisplay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import java.io.File
import java.security.MessageDigest
import java.time.Instant
import java.time.temporal.ChronoUnit
import uniffi.stickler_core.NoteLibrary as CoreLibrary
import uniffi.stickler_core.NoteFiles
import uniffi.stickler_core.NoteSummary

/**
 * The note library: `<filesDir>/library/Notes/<UUID>.json`, one note per file, and images in
 * `Notes/Images/`, as on the Mac. Every write is atomic (a temporary file, then a rename).
 *
 * The Rust core's library holds the notes, reads and writes their files, and says what lists show of them ([summary],
 * [search]). The notes here are the same notes in memory as Android keeps them (formatVersion 1's form, see FormatV2),
 * for the screens and the editor.
 */
class Library(root: File) {
    val notesDir = File(root, "Notes")
    val imagesDir = File(notesDir, "Images")
    private val _notes = MutableStateFlow<Map<String, Note>>(emptyMap())
    val notes: StateFlow<Map<String, Note>> = _notes

    private val core = CoreLibrary(object : NoteFiles {
        override fun ids() = notesDir.listFiles { f -> f.name.endsWith(".json") && !f.name.startsWith(".") }?.map { it.name.removeSuffix(".json") }.orEmpty()
        override fun read(id: String) = runCatching { file(id).readText() }.getOrNull()
        override fun write(id: String, file: String) = writeAtomically(file(id), file.toByteArray())
        override fun remove(id: String) { file(id).delete() }
        override fun stampText(date: String, kind: String) = stampDisplay(parseDate(date) ?: Instant.EPOCH, kind)
    })

    /** Notes whose files couldn't be read are left alone, never overwritten. */
    fun load() {
        notesDir.mkdirs()
        for (id in core.load()) Log.w("Stickler", "Skipping unreadable note $id.json")
        _notes.value = core.ids().mapNotNull { id -> core.note(id)?.let(Note::fromJson) }.associateBy { it.id }
        purgeTrash()
    }

    /** What lists show of a note: its title, lines, preview and tags (the core's). */
    fun summary(id: String): NoteSummary? = core.summary(id)

    /** A note's title where it needs some name (a note link, an exported file): its title, else its first line. */
    fun label(id: String): String = summary(id)?.title.orEmpty()

    /** The notes, of `among`, holding every one of `terms`; `#name` matches a tag starting with `name`. */
    fun search(terms: List<String>, among: Collection<Note>): List<Note> {
        val found = core.search(terms, among.map { it.id }).toSet()
        return among.filter { it.id in found }
    }

    fun tags(id: String): List<String> = summary(id)?.tags.orEmpty()

    fun note(id: String) = _notes.value[id]

    /** Told of each note saved or deleted here, but not of those sync saves or deletes ([Sync]). */
    @Volatile var changed: ((String) -> Unit)? = null

    fun save(note: Note, fromSync: Boolean = false) {
        synchronized(this) {
            if (_notes.value[note.id] == note && file(note.id).exists()) return
            core.save(FormatV2.write(note.json).toString())
            _notes.value = _notes.value + (note.id to note)
        }
        if (!fromSync) changed?.invoke(note.id)
    }

    fun delete(id: String, fromSync: Boolean = false) {
        synchronized(this) {
            core.delete(id)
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
            val tags = tags(note.id)
            for (key in tags.map(TagParser::key).toSet()) {
                val spelled = tags.first { TagParser.key(it) == key }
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
