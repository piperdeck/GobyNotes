package app.gobynotes.android.format

import java.time.Instant
import java.time.temporal.ChronoUnit
import java.util.UUID
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.doubleOrNull
import kotlinx.serialization.json.intOrNull
import kotlinx.serialization.json.jsonObject
import uniffi.goby_core.NumberingOptions
import uniffi.goby_core.OpenNote
import uniffi.goby_core.ParagraphStyle
import uniffi.goby_core.normalizeNote
import uniffi.goby_core.readNoteFile
import uniffi.goby_core.writeNoteFile

// Small helpers for reading and building JSON values.
fun JsonObject.str(key: String): String? = (this[key] as? JsonPrimitive)?.takeIf { it.isString }?.content
fun JsonObject.int(key: String): Int? = (this[key] as? JsonPrimitive)?.takeIf { !it.isString }?.intOrNull
fun JsonObject.double(key: String): Double? = (this[key] as? JsonPrimitive)?.takeIf { !it.isString }?.doubleOrNull
fun JsonObject.bool(key: String): Boolean? = (this[key] as? JsonPrimitive)?.takeIf { !it.isString }?.booleanOrNull
fun JsonObject.array(key: String): JsonArray? = this[key] as? JsonArray
fun JsonObject.obj(key: String): JsonObject? = this[key] as? JsonObject
fun JsonObject.objects(key: String): List<JsonObject> = array(key)?.filterIsInstance<JsonObject>() ?: emptyList()
fun json(value: String) = JsonPrimitive(value)
fun json(value: Number) = JsonPrimitive(value)
fun json(value: Boolean) = JsonPrimitive(value)
fun JsonObject.with(vararg changes: Pair<String, JsonElement?>): JsonObject =
    JsonObject(toMutableMap().apply { for ((k, v) in changes) if (v == null) remove(k) else put(k, v) })

/** ISO 8601 in UTC with no fractional seconds, as notes store dates. */
fun isoDate(instant: Instant): String = instant.truncatedTo(ChronoUnit.SECONDS).toString()
fun parseDate(text: String?): Instant? = text?.let { runCatching { Instant.parse(it) }.getOrNull() }

/** A UTF-16 range of a note's text. Kotlin strings are UTF-16, so these index them directly. */
data class Span(val location: Int, val length: Int) {
    val end get() = location + length
}

data class Highlight(val location: Int, val length: Int, val color: String)

/**
 * One note, as the JSON object its file holds. The object is kept whole, so every key this
 * version doesn't know is written back as it was (format/NoteFormat.md, "Unknown data"); the
 * properties read the keys it does know. Build one with [Note.load] or [Note.new].
 */
class Note private constructor(val json: JsonObject) {
    val id: String get() = json.str("id")!!
    val text: String get() = json.str("text") ?: ""
    val bold get() = spans("bold")
    val italic get() = spans("italic")
    val strikethrough get() = spans("strikethrough")
    val highlights: List<Highlight>
        get() = json.array("highlights").orEmpty().mapNotNull { e ->
            val a = e as? JsonArray ?: return@mapNotNull null
            val loc = (a.getOrNull(0) as? JsonPrimitive)?.intOrNull ?: return@mapNotNull null
            val len = (a.getOrNull(1) as? JsonPrimitive)?.intOrNull ?: return@mapNotNull null
            Highlight(loc, len, (a.getOrNull(2) as? JsonPrimitive)?.content ?: "yellow")
        }
    val links get() = json.objects("links")
    val images get() = json.objects("images")
    val widgets get() = json.objects("widgets")
    val tables get() = json.objects("tables")
    val stamps get() = json.objects("stamps")
    val anchors get() = json.objects("anchors")
    val checklist get() = json.objects("checklist")
    val tags get() = json.objects("tags")
    /** Each line's style that isn't body text: `{line, style, …}` (format/NoteFormat.md, "Lines"). */
    val styles get() = json.objects("styles")
    /** The folded lines, counted from 0. */
    val collapsed: List<Int> get() = json.array("collapsed").orEmpty().mapNotNull { (it as? JsonPrimitive)?.intOrNull }
    /** The text with its lines' styles, for reading its lines ([LineParser]). */
    val lines: StyledLines get() {
        val starts = lineStarts(text)
        val byStart = HashMap<Int, StoredStyle>()
        for (style in styles) starts.getOrNull(style.int("line") ?: -1)?.let { byStart.putIfAbsent(it, storedStyle(style)) }
        return StyledLines(text, byStart)
    }
    val fontSize: Double get() = json.double("fontSize") ?: DEFAULT_FONT_SIZE
    val color: String get() = json.str("color") ?: "yellow"
    val font: String get() = json.str("font") ?: "sans"
    val customTitle: String get() = json.str("customTitle") ?: ""
    val createdAt: Instant get() = parseDate(json.str("createdAt")) ?: Instant.EPOCH
    val modifiedAt: Instant get() = parseDate(json.str("modifiedAt")) ?: createdAt
    val archivedAt: Instant? get() = parseDate(json.str("archivedAt"))
    val trashedAt: Instant? get() = parseDate(json.str("trashedAt"))
    val starred: Boolean get() = json.bool("starred") == true
    val isTrashed get() = json["trashedAt"] != null
    val isArchived get() = !isTrashed && json["archivedAt"] != null
    val isActive get() = !isTrashed && !isArchived

    private fun spans(key: String): List<Span> = json.array(key).orEmpty().mapNotNull { e ->
        val a = e as? JsonArray ?: return@mapNotNull null
        val loc = (a.getOrNull(0) as? JsonPrimitive)?.intOrNull ?: return@mapNotNull null
        val len = (a.getOrNull(1) as? JsonPrimitive)?.intOrNull ?: return@mapNotNull null
        Span(loc, len)
    }

    /**
     * The note as the core sees it (core/src/open_note.rs), for questions about its structure: code blocks, folds, quotes
     * and numbering. Destroy it after.
     */
    fun coreNote(): OpenNote {
        val text = text
        val starts = lineStarts(text)
        val lineAt = starts.withIndex().associate { (k, start) -> start to k }
        val byLine = styles.associateBy { it.int("line") }
        val ends = widgets.filter { it.str("kind") == "end" }.mapNotNull { it.int("location") }
        fun style(para: Span): ParagraphStyle {
            val st = lineAt[para.location]?.let { byLine[it] }
            val name = st?.str("style") ?: "body"
            val numbering = if (name == "numbered") NumberingOptions(st?.str("start") ?: "auto", st?.obj("format")?.let(NumberedLists::coreFormat)) else null
            return ParagraphStyle(para.location.toUInt(), name, (st?.int("level") ?: 0).coerceAtLeast(0).toUInt(), numbering,
                ends.any { it >= para.location && it < para.end })
        }
        val all = paragraphs(text).map(::style).toMutableList()
        if (text.isEmpty() || isNewline(text.last())) all += style(Span(text.length, 0))
        return OpenNote(text, all)
    }

    /** The file's text, as every Goby app writes it (the core's `writeNoteFile`). */
    fun encode(): String = writeNoteFile(json.toString())

    /** The note with keys changed (null removes one), normalized again. Doesn't touch `modifiedAt`. */
    fun with(vararg changes: Pair<String, JsonElement?>): Note = Note(normalize(json.with(*changes)))

    /** The note changed `at`: only `modifiedAt` is set, which normalizing again wouldn't touch (a long note's costs
     * milliseconds). */
    fun modified(at: Instant = Instant.now()) = Note(JsonObject(json + ("modifiedAt" to json(isoDate(at)))))

    /** The note with the change that made `before` into `after` undone, and whatever else has changed since kept. */
    fun undoing(before: Note, after: Note): Note = with(*(before.json.keys + after.json.keys)
        .filter { before.json[it] != after.json[it] }.map { it to before.json[it] }.toTypedArray())

    /** The note moved between active, archived and trashed. Only active notes stay starred. */
    fun archived(now: Instant = Instant.now()) =
        with("archivedAt" to json(isoDate(now)), "trashedAt" to null, "starred" to null)
    fun trashed(now: Instant = Instant.now()) = with("trashedAt" to json(isoDate(now)), "starred" to null)
    fun restored() = with("archivedAt" to null, "trashedAt" to null)

    override fun equals(other: Any?) = other is Note && other.json == json
    override fun hashCode() = json.hashCode()

    companion object {
        const val DEFAULT_FONT_SIZE = 14.0
        const val TRASH_DAYS = 30L
        val NOTE_COLORS = listOf("yellow", "coral", "peach", "mint", "sage", "fog", "storm", "dusk", "blossom", "clay", "chalk")
        val FONTS = listOf("sans", "serif", "mono")
        val HIGHLIGHT_COLORS = listOf("yellow", "green", "blue", "pink", "purple")
        val WIDGET_KINDS = listOf("sum", "count", "math", "end", "hr", "paste", "numlist", "toc")

        const val FORMAT_VERSION = 2

        /** Reads a note file, of any format version (the core's `readNoteFile`), as formatVersion 2's note. Null where
         * the Mac's decoder fails: no UUID `id`. */
        fun load(text: String): Note? = readNoteFile(text)?.let(::fromJson)

        /** formatVersion 2's note, as the core gives it. */
        fun fromJson(json: String): Note = Note(normalize(parse(json)))

        /** Where each line starts: a line is what's between two `\n`s (format/NoteFormat.md, "Lines"). */
        fun lineStarts(text: CharSequence): List<Int> {
            val starts = arrayListOf(0)
            for (i in text.indices) if (text[i] == '\n') starts += i + 1
            return starts
        }

        /** A line style's entry for a marker (formatVersion 1's characters, or Markdown's), or a heading's level; null for body text. */
        fun styleFor(marker: Marker?, heading: Int = 0): JsonObject? = when {
            marker == Marker.BULLET -> JsonObject(mapOf("style" to json("bullet")))
            marker == Marker.UNCHECKED || marker == Marker.CHECKED -> JsonObject(mapOf("style" to json("checklist"), "checked" to json(marker == Marker.CHECKED)))
            marker == Marker.QUOTE -> JsonObject(mapOf("style" to json("quote")))
            marker == Marker.NUMBERED -> JsonObject(mapOf("style" to json("numbered")))
            heading > 0 -> JsonObject(mapOf("style" to json("heading"), "level" to json(heading)))
            else -> null
        }

        /** What a line's `styles` entry means to the parsers. A style this version doesn't know is body text. */
        fun storedStyle(style: JsonObject): StoredStyle = when (style.str("style")) {
            "heading" -> StoredStyle(heading = (style.int("level") ?: 1).coerceIn(1, HeadingParser.MAX_LEVEL))
            "bullet" -> StoredStyle(Marker.BULLET)
            "checklist" -> StoredStyle(if (style.bool("checked") == true) Marker.CHECKED else Marker.UNCHECKED)
            "quote" -> StoredStyle(Marker.QUOTE)
            "numbered" -> StoredStyle(Marker.NUMBERED)
            else -> StoredStyle()
        }

        fun new(color: String = "yellow", font: String = "sans", fontSize: Double = DEFAULT_FONT_SIZE, now: Instant = Instant.now()) =
            Note(normalize(JsonObject(mapOf(
                "id" to json(UUID.randomUUID().toString().uppercase()),
                "formatVersion" to json(FORMAT_VERSION),
                "text" to json(""),
                "tags" to JsonArray(emptyList()),
                "color" to json(color), "font" to json(font), "fontSize" to json(fontSize),
                "createdAt" to json(isoDate(now)), "modifiedAt" to json(isoDate(now)),
            ))))

        /** What the Mac's `Note` decoder and encoder do to a note's keys (the core's `normalizeNote`): defaults filled
         * in, old keys renamed, and keys written only when set dropped when they aren't. Unknown keys stay as they were. */
        fun normalize(source: JsonObject): JsonObject = parse(normalizeNote(source.toString()))

        private fun parse(json: String) = Json.parseToJsonElement(json).jsonObject
    }
}
