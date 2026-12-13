package app.stickler.android.sync

import app.stickler.android.format.AppleJson
import app.stickler.android.format.FormatV2
import app.stickler.android.format.Note
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.intOrNull
import org.automerge.AmValue
import org.automerge.Cursor
import org.automerge.Document
import org.automerge.ExpandMark
import org.automerge.NewValue
import org.automerge.ObjectId
import org.automerge.ObjectType
import org.automerge.Read
import org.automerge.Transaction
import java.util.UUID
import kotlin.math.abs
import kotlin.math.floor

/**
 * The note ↔ Automerge document mapping, as format/SyncFormat.md describes it, matching the Mac's
 * `NoteSync.swift`: a note is a shared document (its text, formatting, objects and shared keys) and,
 * for each person, a personal document (their color, text size, folds and so on). Keys each device
 * keeps for itself are in neither.
 *
 * [apply] writes a note into its documents as the difference from what they hold, one transaction
 * (one change) each; [note] reads one back. Both work on the note's JSON, so keys this version
 * doesn't know go through unchanged. automerge-java counts text in code points; notes count UTF-16.
 */
object NoteSync {
    class NotANoteDocument(what: String) : Exception(what)

    /** Range lists, and the mark each one is in the text. */
    private val rangeMarks = listOf("bold" to "bold", "italic" to "italic", "strikethrough" to "strikethrough", "highlights" to "highlight")
    /** Lists of objects with a `location` in the text. */
    private val placedLists = listOf("links", "images", "widgets", "tables", "stamps", "checklist", "anchors", "tags")
    /** A shared prop the Mac writes: its document's tags are objects (format/SyncFormat.md, "Tags"). */
    private const val TAGS_ARE_OBJECTS = "tagsAreObjects"
    /** Each person's own, in the personal document. `trashedAt` is also shared, when the owner trashes the note. */
    private val personalKeys = setOf("color", "fontSize", "archivedAt", "trashedAt", "closed", "starred", "collapsed")
    /** Each device's own, in no document. */
    private val deviceKeys = setOf("frame", "pinned", "collapsedToBar")

    // Documents

    /** A new note's shared document. Its ID on the server is the note's UUID. */
    fun newSharedDocument(): Document = Document().also { doc ->
        change(doc) { tx ->
            tx.set(ObjectId.ROOT, "text", ObjectType.TEXT)
            tx.set(ObjectId.ROOT, "objects", ObjectType.MAP)
            tx.set(ObjectId.ROOT, "props", ObjectType.MAP)
        }
    }

    /** A new personal document, for one person and one note. */
    fun newPersonalDocument(): Document = Document().also { doc ->
        change(doc) { tx ->
            tx.set(ObjectId.ROOT, "props", ObjectType.MAP)
            tx.set(ObjectId.ROOT, "collapsed", ObjectType.LIST)
        }
    }

    private fun change(doc: Document, block: (Transaction) -> Unit) {
        val tx = doc.startTransaction()
        try {
            block(tx)
            tx.commit()
        } finally {
            tx.close()
        }
    }

    private fun root(doc: Read, key: String): ObjectId = when (val v = doc.get(ObjectId.ROOT, key).orElse(null)) {
        is AmValue.Text -> if (key == "text") v.id else null
        is AmValue.Map -> if (key == "objects" || key == "props") v.id else null
        is AmValue.List -> if (key == "collapsed") v.id else null
        else -> null
    } ?: throw NotANoteDocument(key)

    // Note → documents

    /**
     * Writes [note] into its documents, changing only what differs, as one change in each.
     * [owner] says whether this person owns the note, which decides where `trashedAt` goes.
     */
    fun apply(note: Note, shared: Document, personal: Document, owner: Boolean = true) {
        val json = note.json
        val text = (json["text"] as? JsonPrimitive)?.content ?: ""
        change(shared) { tx ->
            val textId = root(tx, "text")
            updateText(tx, textId, tx.text(textId).get(), text)
            val off = Offsets(text)
            val w = Writer(tx)
            w.ranges(json, textId, off)
            w.objects(json, textId, root(tx, "objects"), text, off)

            val props = root(tx, "props")
            val sharedKeys = json.filterKeys { k ->
                k != "text" && rangeMarks.none { it.first == k } && k !in placedLists && k !in personalKeys && k !in deviceKeys &&
                    // Mapping version 1 has no place for what lines' styles entries hold beyond formatVersion 1's form.
                    k != FormatV2.LINE_DATA
            }.toMutableMap()
            if (owner) {
                json["trashedAt"]?.let { sharedKeys["trashedAt"] = it }
                w.map(sharedKeys, props)
            } else {
                w.map(sharedKeys, props, keep = setOf("trashedAt"))
            }
        }

        // Only the owner's trash is everyone's. Someone else's is their own, unless the owner's is showing.
        val sharedTrash = root(shared, "props").let { shared.get(it, "trashedAt").isPresent }
        val mine = json.filterKeys { it in personalKeys && it != "collapsed" && it != "trashedAt" }.toMutableMap()
        if (!owner && !sharedTrash) json["trashedAt"]?.let { mine["trashedAt"] = it }
        val textId = root(shared, "text")
        val want = (json["collapsed"] as? JsonArray).orEmpty().mapNotNull { (it as? JsonPrimitive)?.intOrNull }
        val folds = folds(personal, shared, textId, text)
        change(personal) { tx ->
            Writer(tx).map(mine, root(tx, "props"), keep = if (!owner && sharedTrash) setOf("trashedAt") else emptySet())
            // Folds, as cursors into the shared text: rewritten whenever they change.
            if (folds != want) {
                val list = root(tx, "collapsed")
                for (i in tx.length(list) - 1 downTo 0) tx.delete(list, i)
                val off = Offsets(text)
                val length = shared.length(textId)
                want.forEachIndexed { i, at ->
                    val docAt = off.doc(at).toLong()
                    if (docAt < length) tx.insert(list, i.toLong(), shared.makeCursor(textId, docAt).toBytes())
                    else tx.insert(list, i.toLong(), "end")
                }
            }
        }
    }

    // Documents → note

    /**
     * The note the documents hold. [personal] is null before this person has one (a note just shared
     * with them); [device] is this device's copy of the note, for the keys each device keeps itself.
     */
    fun note(shared: Document, personal: Document?, device: Note?): Note {
        val textId = root(shared, "text")
        val text = shared.text(textId).get()
        val off = Offsets(text)
        val json = mutableMapOf<String, JsonElement>("text" to JsonPrimitive(text))

        if (personal != null) {
            for (e in personal.mapEntries(root(personal, "props")).get()) json[e.key] = value(personal, e.value)
            val folds = folds(personal, shared, textId, text)
            if (folds.isNotEmpty()) json["collapsed"] = JsonArray(folds.map { JsonPrimitive(it) })
        }
        val props = root(shared, "props")
        for (e in shared.mapEntries(props).get()) json[e.key] = value(shared, e.value)
        // Two devices that saved at once both set modifiedAt: the later time wins, whichever value Automerge picked.
        shared.getAll(props, "modifiedAt").orElse(null)?.values()?.mapNotNull { (it as? AmValue.Str)?.value }?.maxOrNull()
            ?.let { json["modifiedAt"] = JsonPrimitive(it) }
        device?.json?.forEach { (k, v) -> if (k in deviceKeys) json[k] = v }

        val ranges = mutableMapOf<String, MutableList<List<JsonPrimitive>>>()
        for (mark in shared.marks(textId)) {
            val key = rangeMarks.firstOrNull { it.second == mark.name }?.first ?: continue
            val at = off.utf16(mark.start.toInt())
            val length = off.utf16(mark.end.toInt()) - at
            val v = mark.value
            val range = mutableListOf(JsonPrimitive(at), JsonPrimitive(length))
            when {
                key != "highlights" && v is AmValue.Bool && v.value -> {}
                key == "highlights" && v is AmValue.Str -> range.add(JsonPrimitive(v.value))
                else -> continue
            }
            // Touching runs of the same value are one range.
            val list = ranges.getOrPut(key) { mutableListOf() }
            val last = list.lastOrNull()
            if (last != null && last.size == range.size && last[0].intOrNull!! + last[1].intOrNull!! == at && last.drop(2) == range.drop(2)) {
                list.removeAt(list.size - 1)
                range[0] = last[0]
                range[1] = JsonPrimitive(last[1].intOrNull!! + length)
            }
            list.add(range)
        }
        for ((key, list) in ranges) json[key] = JsonArray(list.map { JsonArray(it) })

        val lists = mutableMapOf<String, MutableList<Triple<Int, String, JsonObject>>>()
        for (o in placed(shared, textId, text, off)) {
            val at = o.location ?: continue
            lists.getOrPut(o.list) { mutableListOf() }.add(Triple(at, o.key, JsonObject(o.fields + ("location" to JsonPrimitive(at)))))
        }
        for ((list, items) in lists) json[list] = JsonArray(items.sortedWith(compareBy({ it.first }, { it.second })).map { it.third })
        if (json.remove(TAGS_ARE_OBJECTS) != null) json.putIfAbsent("tags", JsonArray(emptyList()))

        return Note.load(AppleJson.write(JsonObject(json))) ?: throw NotANoteDocument("note")
    }

    /** The UTF-16 starts of the folded paragraphs, sorted. */
    private fun folds(personal: Read, shared: Read, textId: ObjectId, text: String): List<Int> {
        val off = Offsets(text)
        val out = sortedSetOf<Int>()
        for (v in personal.listItems(root(personal, "collapsed")).get()) {
            when {
                // A cursor from another document isn't ours to read.
                v is AmValue.Bytes -> runCatching { shared.lookupCursorIndex(textId, Cursor.fromBytes(v.value)) }.getOrNull()
                    ?.let { out.add(paragraphStart(off.utf16(it.toInt()), text)) }
                v is AmValue.Str && v.value == "end" -> out.add(paragraphStart(text.length, text))
            }
        }
        return out.toList()
    }

    // Objects

    private class Placed(
        val key: String, val list: String, val obj: ObjectId, val fields: Map<String, JsonElement>,
        /** Where the object's mark is, in code points; null when it's at the end of the text. */
        val mark: Int?,
        /** Its UTF-16 location in the note; null when its mark has gone (its character was deleted). */
        val location: Int?,
    )

    /** Anchors and checklist items mark a paragraph, not a U+FFFC: they belong wherever it starts. */
    private fun marksParagraph(list: String, fields: Map<String, JsonElement>) =
        list == "anchors" || (list == "checklist" && (fields["kind"] as? JsonPrimitive)?.content == "item")

    private fun paragraphStart(at: Int, text: String): Int {
        var i = minOf(at, text.length)
        while (i > 0 && text[i - 1] != '\n') i--
        return i
    }

    /** Every object in the lists this version knows, with where it is. */
    private fun placed(doc: Read, textId: ObjectId, text: String, off: Offsets): List<Placed> {
        val marks = doc.marks(textId).filter { '/' in it.name }.associate { it.name to it.start.toInt() }
        return doc.mapEntries(root(doc, "objects")).get().mapNotNull { e ->
            val list = e.key.substringBefore('/')
            val obj = (e.value as? AmValue.Map)?.id
            if (list !in placedLists || obj == null) return@mapNotNull null
            val fields = doc.mapEntries(obj).get().associate { it.key to value(doc, it.value) }.toMutableMap()
            val atEnd = (fields.remove("location") as? JsonPrimitive)?.let { it.isString && it.content == "end" } == true
            val mark = if (atEnd) null else marks[e.key]
            var location = if (atEnd) text.length else mark?.let { off.utf16(it) }
            if (location != null && marksParagraph(list, fields)) location = paragraphStart(location, text)
            Placed(e.key, list, obj, fields, mark, location)
        }
    }

    // Writing

    private class Writer(val tx: Transaction) {
        /** Marks the text so its range marks match the note's range lists. */
        fun ranges(json: JsonObject, text: ObjectId, off: Offsets) {
            val n = tx.length(text).toInt()
            val marks = tx.marks(text)
            for ((key, name) in rangeMarks) {
                val want = arrayOfNulls<Any>(n)
                val have = arrayOfNulls<Any>(n)
                for (r in (json[key] as? JsonArray).orEmpty()) {
                    val a = r as? JsonArray ?: continue
                    val at = (a.getOrNull(0) as? JsonPrimitive)?.intOrNull ?: continue
                    val length = (a.getOrNull(1) as? JsonPrimitive)?.intOrNull ?: continue
                    val v: Any = if (key == "highlights") (a.getOrNull(2) as? JsonPrimitive)?.content ?: "yellow" else true
                    for (i in off.doc(at) until maxOf(off.doc(at), off.doc(at + length))) want[i] = v
                }
                for (m in marks) if (m.name == name) {
                    val v: Any? = when (val x = m.value) { is AmValue.Bool -> x.value; is AmValue.Str -> x.value; else -> null }
                    for (i in m.start.toInt() until minOf(m.end.toInt(), n)) have[i] = v
                }
                var i = 0
                while (i < n) {
                    if (want[i] == have[i]) { i++; continue }
                    var j = i + 1
                    while (j < n && want[j] == want[i] && want[j] != have[j]) j++
                    // Typing at the end of a run continues it, as on the Mac. Removing never spreads.
                    when (val v = want[i]) {
                        null -> tx.unmark(text, name, i.toLong(), j.toLong(), ExpandMark.NONE)
                        is String -> tx.mark(text, i.toLong(), j.toLong(), name, v, ExpandMark.AFTER)
                        else -> tx.mark(text, i.toLong(), j.toLong(), name, NewValue.bool(true), ExpandMark.AFTER)
                    }
                    i = j
                }
            }
        }

        /**
         * Matches the note's objects to the document's by list and location, then adds, updates and
         * removes. An object that stayed put (or moved with its text) keeps its key.
         */
        fun objects(json: JsonObject, text: ObjectId, objects: ObjectId, noteText: String, off: Offsets) {
            val pool = mutableMapOf<String, MutableList<Placed>>()
            val gone = mutableListOf<Placed>()
            for (o in placed(tx, text, noteText, off)) {
                if (o.location != null) pool.getOrPut("${o.list} ${o.location}") { mutableListOf() }.add(o) else gone.add(o)
            }
            for (list in placedLists) {
                for (item in (json[list] as? JsonArray).orEmpty()) {
                    val fields = (item as? JsonObject)?.toMutableMap() ?: continue
                    val at = (fields.remove("location") as? JsonPrimitive)?.takeIf { !it.isString }?.intOrNull ?: continue
                    val atEnd = at >= noteText.length
                    if (atEnd) fields["location"] = JsonPrimitive("end")
                    val markAt = if (atEnd) null else off.doc(at)
                    val match = pool["$list $at"]?.removeLastOrNull()
                    val key = match?.key ?: "$list/${newKey()}"
                    val obj = match?.obj ?: tx.set(objects, key, ObjectType.MAP)
                    map(fields, obj, cells = list == "tables")
                    val oldMark = match?.mark
                    if (oldMark != markAt) {
                        if (oldMark != null) tx.unmark(text, key, oldMark.toLong(), oldMark + 1L, ExpandMark.NONE)
                        if (markAt != null) tx.mark(text, markAt.toLong(), markAt + 1L, key, NewValue.bool(true), ExpandMark.NONE)
                    }
                }
            }
            for (o in gone + pool.values.flatten()) {
                tx.delete(objects, o.key)
                o.mark?.let { tx.unmark(text, o.key, it.toLong(), it + 1L, ExpandMark.NONE) }
            }
        }

        /**
         * Makes the map at [obj] hold [values], key by key, so concurrent changes to other keys merge.
         * Keys in [keep] are left alone when [values] doesn't have them. With [cells], a `cells` grid is
         * kept as lists of texts.
         */
        fun map(values: Map<String, JsonElement>, obj: ObjectId, keep: Set<String> = emptySet(), cells: Boolean = false) {
            for (e in tx.mapEntries(obj).get()) if (e.key !in values && e.key !in keep) tx.delete(obj, e.key)
            for ((k, v) in values) {
                val current = tx.get(obj, k).orElse(null)
                when {
                    cells && k == "cells" && v is JsonArray -> {
                        val list = (current as? AmValue.List)?.id ?: tx.set(obj, k, ObjectType.LIST)
                        cells(v.map { row -> (row as? JsonArray).orEmpty().map { (it as? JsonPrimitive)?.content ?: "" } }, list)
                    }
                    v is JsonObject && current is AmValue.Map -> map(v, current.id)
                    current == null || !same(value(tx, current), v) -> put(v, k, obj)
                }
            }
        }

        /**
         * A table's cells, each its own text: rows and columns are added and removed as list changes,
         * and each cell's text as a text change, so typing in different cells merges.
         */
        fun cells(rows: List<List<String>>, list: ObjectId) {
            fun row(i: Int) = (tx.get(list, i.toLong()).orElse(null) as? AmValue.List)?.id ?: throw NotANoteDocument("row")
            fun strings(row: ObjectId) = tx.listItems(row).get().map { tx.text((it as? AmValue.Text)?.id ?: throw NotANoteDocument("cell")).get() }
            fun newCell(row: ObjectId, j: Int, s: String) = tx.spliceText(tx.insert(row, j.toLong(), ObjectType.TEXT), 0, 0, s)
            val n = tx.length(list).toInt()
            if (n != rows.size) {
                splice(diff((0 until n).map { strings(row(it)) }, rows)) { at, delete, insert ->
                    for (d in 0 until delete) tx.delete(list, at.toLong())
                    insert.forEachIndexed { k, cells ->
                        val r = tx.insert(list, (at + k).toLong(), ObjectType.LIST)
                        cells.forEachIndexed { j, s -> newCell(r, j, s) }
                    }
                }
            }
            rows.forEachIndexed { i, cells ->
                val r = row(i)
                val old = strings(r)
                if (old.size != cells.size) splice(diff(old, cells)) { at, delete, insert ->
                    for (d in 0 until delete) tx.delete(r, at.toLong())
                    insert.forEachIndexed { k, s -> newCell(r, at + k, s) }
                }
                cells.forEachIndexed { j, s ->
                    val t = (tx.get(r, j.toLong()).orElse(null) as? AmValue.Text)?.id ?: throw NotANoteDocument("cell")
                    updateText(tx, t, tx.text(t).get(), s)
                }
            }
        }

        fun put(v: JsonElement, key: String, obj: ObjectId) {
            when (v) {
                is JsonArray -> fill(tx.set(obj, key, ObjectType.LIST), v)
                is JsonObject -> fill(tx.set(obj, key, ObjectType.MAP), v)
                else -> tx.set(obj, key, scalar(v as JsonPrimitive))
            }
        }

        fun fill(obj: ObjectId, v: JsonElement) {
            when (v) {
                is JsonArray -> v.forEachIndexed { i, e ->
                    val at = i.toLong()
                    when (e) {
                        is JsonArray -> fill(tx.insert(obj, at, ObjectType.LIST), e)
                        is JsonObject -> fill(tx.insert(obj, at, ObjectType.MAP), e)
                        else -> tx.insert(obj, at, scalar(e as JsonPrimitive))
                    }
                }
                is JsonObject -> for ((k, e) in v) put(e, k, obj)
                else -> {}
            }
        }
    }

    private fun newKey() = UUID.randomUUID().toString().replace("-", "").take(16)

    // Values

    /** A JSON scalar as Automerge keeps it: whole numbers as integers, others as floats. */
    private fun scalar(p: JsonPrimitive): NewValue = when {
        p is JsonNull -> NewValue.NULL
        p.isString -> NewValue.str(p.content)
        p.booleanOrNull != null -> NewValue.bool(p.booleanOrNull!!)
        else -> number(p.content).let { if (it is Long) NewValue.integer(it) else NewValue.f64(it as Double) }
    }

    private fun number(literal: String): Number = literal.toLongOrNull()
        ?: literal.toDouble().let { if (it == floor(it) && abs(it) < 1e15) it.toLong() else it }

    /** Whether two JSON values are the same once kept in a document (so `14` is `14.0`). */
    private fun same(a: JsonElement, b: JsonElement): Boolean = when {
        a is JsonObject && b is JsonObject -> a.keys == b.keys && a.all { (k, v) -> same(v, b.getValue(k)) }
        a is JsonArray && b is JsonArray -> a.size == b.size && a.indices.all { same(a[it], b[it]) }
        a is JsonNull || b is JsonNull -> a is JsonNull && b is JsonNull
        a is JsonPrimitive && b is JsonPrimitive -> when {
            a.isString || b.isString -> a.isString == b.isString && a.content == b.content
            a.booleanOrNull != null || b.booleanOrNull != null -> a.booleanOrNull == b.booleanOrNull
            else -> number(a.content).toDouble() == number(b.content).toDouble()
        }
        else -> false
    }

    private fun value(doc: Read, v: AmValue): JsonElement = when (v) {
        is AmValue.Str -> JsonPrimitive(v.value)
        is AmValue.Int -> JsonPrimitive(v.value)
        is AmValue.UInt -> JsonPrimitive(v.value)
        is AmValue.F64 -> JsonPrimitive(v.value)
        is AmValue.Bool -> JsonPrimitive(v.value)
        is AmValue.Null -> JsonNull
        is AmValue.List -> JsonArray(doc.listItems(v.id).get().map { value(doc, it) })
        is AmValue.Map -> JsonObject(doc.mapEntries(v.id).get().associate { it.key to value(doc, it.value) })
        is AmValue.Text -> JsonPrimitive(doc.text(v.id).get())
        else -> throw NotANoteDocument("unexpected value $v")
    }

    // Text

    /**
     * Changes the text at [obj] from [old] to [new] by its difference in code points (automerge-java
     * has no `updateText`), so concurrent edits elsewhere in it merge.
     */
    private fun updateText(tx: Transaction, obj: ObjectId, old: String, new: String) {
        if (old == new) return
        val b = new.codePoints().toArray()
        splice(diff(old.codePoints().toArray().asList(), b.asList())) { at, delete, insert ->
            tx.spliceText(obj, at.toLong(), delete.toLong(), String(insert.toIntArray(), 0, insert.size))
        }
    }

    /** One run of a difference: at [at] (in the list as it is by then), delete [delete], then insert [insert]. */
    private class Run<T>(val at: Int, val delete: Int, val insert: List<T>)

    private fun <T> splice(runs: List<Run<T>>, apply: (Int, Int, List<T>) -> Unit) = runs.forEach { apply(it.at, it.delete, it.insert) }

    /**
     * The runs that turn [a] into [b], in order: the common start and end trimmed, then a longest
     * common subsequence of the rest. shortcut: past a million cells of table it replaces the middle
     * whole; a Myers diff would avoid that if huge rewrites ever turn out to be common.
     */
    private fun <T> diff(a: List<T>, b: List<T>): List<Run<T>> {
        var p = 0
        while (p < a.size && p < b.size && a[p] == b[p]) p++
        var s = 0
        while (s < a.size - p && s < b.size - p && a[a.size - 1 - s] == b[b.size - 1 - s]) s++
        val x = a.subList(p, a.size - s)
        val y = b.subList(p, b.size - s)
        if (x.isEmpty() && y.isEmpty()) return emptyList()
        if (x.size.toLong() * y.size > 1_000_000 || x.isEmpty() || y.isEmpty()) return listOf(Run(p, x.size, y))
        // lcs[i][j]: the longest common subsequence of x[i..] and y[j..].
        val w = y.size + 1
        val lcs = IntArray((x.size + 1) * w)
        for (i in x.size - 1 downTo 0) for (j in y.size - 1 downTo 0) {
            lcs[i * w + j] = if (x[i] == y[j]) lcs[(i + 1) * w + j + 1] + 1 else maxOf(lcs[(i + 1) * w + j], lcs[i * w + j + 1])
        }
        val runs = mutableListOf<Run<T>>()
        var at = p
        var delete = 0
        val insert = mutableListOf<T>()
        fun flush() {
            if (delete > 0 || insert.isNotEmpty()) runs.add(Run(at, delete, insert.toList()))
            at += insert.size
            delete = 0
            insert.clear()
        }
        var i = 0
        var j = 0
        while (i < x.size || j < y.size) {
            when {
                i < x.size && j < y.size && x[i] == y[j] -> { flush(); at++; i++; j++ }
                j == y.size || (i < x.size && lcs[(i + 1) * w + j] >= lcs[i * w + j + 1]) -> { delete++; i++ }
                else -> { insert.add(y[j]); j++ }
            }
        }
        flush()
        return runs
    }
}

/** UTF-16 offsets (the note format's) ↔ code points (automerge-java's). */
private class Offsets(text: String) {
    private val toDoc = IntArray(text.length + 1)
    private val toUTF16: IntArray

    init {
        val utf16 = mutableListOf(0)
        var u = 0
        var d = 0
        while (u < text.length) {
            val width = Character.charCount(text.codePointAt(u))
            for (k in 1 until width) toDoc[u + k] = d
            u += width
            d++
            toDoc[u] = d
            utf16.add(u)
        }
        toUTF16 = utf16.toIntArray()
    }

    fun doc(utf16: Int): Int = toDoc[utf16.coerceIn(0, toDoc.size - 1)]
    fun utf16(doc: Int): Int = toUTF16[doc.coerceIn(0, toUTF16.size - 1)]
}
