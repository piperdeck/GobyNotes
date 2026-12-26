package app.gobynotes.android

import android.content.Context
import android.net.Uri
import android.util.Log
import app.gobynotes.android.format.Note
import app.gobynotes.android.format.TagParser
import app.gobynotes.android.format.isoDate
import app.gobynotes.android.format.parseDate
import app.gobynotes.android.format.stampDisplay
import java.io.File
import java.security.MessageDigest
import java.time.Instant
import java.time.temporal.ChronoUnit
import java.util.concurrent.ConcurrentHashMap
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.first
import uniffi.goby_core.LibraryHost as CoreHost
import uniffi.goby_core.NoteLibrary as CoreLibrary
import uniffi.goby_core.NoteSummary
import uniffi.goby_core.Stored

/**
 * The note library, in `<filesDir>/library/Notes/` as on the Mac: each note is its Automerge documents under
 * `docs/<UUID>/`, kept by the Rust core's library, and images are in `Images/`. Note files from before
 * (`Notes/<UUID>.json`) are migrated at the first [load] and moved to `Notes/json-backup/`. Every write is atomic (a
 * temporary file, then a rename).
 *
 * The core's library says what lists show of the notes ([summary], [search]), and gives a note's editor ([open]),
 * whose edits go into the note's documents as they're made. The notes here are the same notes in memory as Android
 * keeps them (formatVersion 2's), for the screens.
 */
class Library(private val root: File) {
    val notesDir = File(root, "Notes")
    val imagesDir = File(notesDir, "Images")
    private val _notes = MutableStateFlow<Map<String, Note>>(emptyMap())
    val notes: StateFlow<Map<String, Note>> = _notes

    /** The core's storage, as files under the notes folder; sync keeps its state there too (`sync/`). */
    val files = Files()
    val core = CoreLibrary(files)

    /** Notes that can't be read are left alone, never overwritten. */
    fun load() {
        notesDir.mkdirs()
        // Sync's state was beside the notes before; the library looks for its old documents inside, as the Mac has them.
        val oldSync = File(root, "sync")
        if (oldSync.isDirectory && !File(notesDir, "sync").exists()) oldSync.renameTo(File(notesDir, "sync"))
        for (id in core.load()) Log.w("Goby", "Skipping unreadable note $id")
        _notes.value = core.ids().mapNotNull { id -> core.note(id)?.let(Note::fromJson) }.associateBy { it.id }
        purgeTrash()
    }

    /** What lists show of a note: its title, lines, preview and tags (the core's), worked out once for each version
     * of the note: the grid asks again for each card as it scrolls into view. */
    fun summary(id: String): NoteSummary? {
        val note = _notes.value[id]
        summaries[id]?.let { (of, summary) -> if (of === note) return summary }
        return core.summary(id)?.also { if (note != null) summaries[id] = note to it }
    }
    private val summaries = ConcurrentHashMap<String, Pair<Note, NoteSummary>>()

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

    /** Makes a note, empty, in the color, font and size Settings gives new ones. */
    suspend fun newNote(context: Context): Note {
        val s = Prefs.settings(context).first()
        return Note.new(s.defaultColor, s.defaultFont, s.defaultFontSize).also(::save)
    }

    fun save(note: Note, fromSync: Boolean = false) {
        synchronized(this) {
            if (_notes.value[note.id] == note) return
            if (!core.save(note.json.toString())) { Log.w("Goby", "Note ${note.id} not saved"); return }
            _notes.value = _notes.value + (note.id to note)
        }
        if (!fromSync) changed?.invoke(note.id)
    }

    /**
     * Sets `modifiedAt` on the note open in the library's editor, if it was edited since the last time: nothing else,
     * since the editor writes the rest as it's made. Off the main thread, after the edits before it (the core's
     * `touch`); the note here is brought up to date as for a change from elsewhere ([Files.changed]), and sync is told.
     */
    fun touch(id: String) = core.touch(id, isoDate(Instant.now()))

    fun delete(id: String, fromSync: Boolean = false) {
        synchronized(this) {
            core.delete(id)
            _notes.value = _notes.value - id
            summaries.remove(id)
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

    /** The core's side of the library (`LibraryHost`). The core calls it from its own threads. */
    inner class Files : CoreHost {
        // Keys are `/`-separated paths, so each is a file under the notes folder.
        private fun file(key: String) = File(notesDir, key)
        override fun load(key: String) = file(key).takeIf { it.isFile }?.readBytes()
        private fun found(prefix: String) = file(prefix.substringBeforeLast('/', "")).walkTopDown()
            .filter { it.isFile && !it.name.startsWith(".") }
            .map { it.relativeTo(notesDir).invariantSeparatorsPath to it }.filter { it.first.startsWith(prefix) }
        override fun keys(prefix: String) = found(prefix).map { it.first }.toList()
        override fun loadPrefix(prefix: String) = found(prefix).map { Stored(it.first, it.second.readBytes()) }.toList()
        // One at a time: the core stores and removes from several threads, and a folder emptied by one mustn't go while
        // another puts a file in it.
        override fun put(key: String, data: ByteArray) = synchronized(this) { writeAtomically(file(key), data) }
        override fun remove(key: String) = synchronized(this) {
            // The folders a key's file was in go once they're empty, so deleting or signing out leaves none behind.
            var f: File? = file(key).takeIf { it.delete() }?.parentFile
            while (f != null && f != notesDir && f.delete()) f = f.parentFile
        }
        override fun stampText(date: String, kind: String) = stampDisplay(parseDate(date) ?: Instant.EPOCH, kind)

        // The note files from before
        private fun legacy(id: String) = File(notesDir, "$id.json")
        override fun legacyIds() = notesDir.listFiles { f -> f.name.endsWith(".json") && !f.name.startsWith(".") }?.map { it.name.removeSuffix(".json") }.orEmpty()
        override fun readLegacy(id: String) = runCatching { legacy(id).readText() }.getOrNull()
        override fun backupLegacy(id: String) {
            val backup = File(notesDir, "json-backup/$id.json")
            backup.parentFile?.mkdirs()
            backup.delete()
            legacy(id).renameTo(backup)
        }

        /** A note changed through sync, or went. */
        override fun changed(id: String, note: String?) {
            stayAttached()
            synchronized(this@Library) {
                _notes.value = if (note == null) _notes.value.filterKeys { !it.equals(id, ignoreCase = true) }
                    else Note.fromJson(note).let { n -> _notes.value + (n.id to n) }
            }
        }
        // shortcut: Android's link chips read titles when they're drawn, so they aren't redrawn when one changes; redraw
        // them here once Linked from is built on Android. What these notes' cards show of their links is worked out again.
        override fun linksChanged(ids: List<String>) { for (id in ids) summaries.remove(id) }
    }

    /** Stores image bytes under the name every Goby gives them: the first 32 hex digits of their SHA-256. */
    fun addImage(bytes: ByteArray, extension: String): String {
        val hash = MessageDigest.getInstance("SHA-256").digest(bytes).joinToString("") { "%02x".format(it) }.take(32)
        val name = "$hash.$extension"
        val file = File(imagesDir, name)
        if (!file.exists()) { imagesDir.mkdirs(); writeAtomically(file, bytes) }
        return name
    }

    /** Whether `name` can be an image's: names come from notes others wrote, and mustn't reach outside the folder. */
    fun isImageName(name: String) = name.isNotEmpty() && !name.startsWith(".") && '/' !in name

    /** An image's file. One whose name can't be an image's never exists. */
    fun imageFile(name: String) = File(imagesDir, if (isImageName(name)) name else ".none")

    /** The images whose files come through sync, as they come: a note can arrive before its images. */
    val imagesArrived = MutableSharedFlow<String>(extraBufferCapacity = Int.MAX_VALUE)

    /** Something shared to Goby, on its way into a note, which the note's editor puts in when it opens. */
    data class Incoming(val note: String, val text: String?, val images: List<String>)
    val incoming = MutableStateFlow<Incoming?>(null)

    /** Copies an image from another app into the library; null when it can't be read. */
    fun addImage(context: Context, uri: Uri): String? {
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
    fun sorted(notes: Collection<Note>) = notes.map { Triple(it, it.starred, it.modifiedAt) }
        .sortedWith(compareByDescending<Triple<Note, Boolean, Instant>> { it.second }.thenByDescending { it.third }).map { it.first }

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
        /**
         * Keeps a core thread attached to the JVM after a callback that calls back into the core. JNA detaches a native
         * thread when such a nested callback returns, while the outer one is still running, and Android aborts the app
         * for it ("attempting to detach while still running code"). The core's threads are a fixed pool, so they stay
         * attached for good.
         */
        fun stayAttached() { runCatching { com.sun.jna.Native.detach(false) } }

        lateinit var shared: Library
            private set

        fun init(context: Context) {
            if (::shared.isInitialized) return
            shared = Library(File(context.filesDir, "library")).also { it.load() }
        }

        fun writeAtomically(file: File, bytes: ByteArray) {
            file.parentFile?.mkdirs()
            val tmp = File(file.parentFile, ".${file.name}.tmp")
            try {
                tmp.outputStream().use { it.write(bytes); it.fd.sync() }
                if (!tmp.renameTo(file)) error("Couldn't save ${file.name}")
            } catch (e: Exception) { tmp.delete(); throw e }
        }
    }
}
