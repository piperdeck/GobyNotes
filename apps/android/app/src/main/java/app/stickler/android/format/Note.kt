package app.stickler.android.format

import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.doubleOrNull
import kotlinx.serialization.json.intOrNull
import kotlinx.serialization.json.jsonObject
import uniffi.stickler_core.normalizeNote
import uniffi.stickler_core.readNoteFile
import uniffi.stickler_core.writeNoteFile
import java.time.Instant
import java.time.temporal.ChronoUnit
import java.util.UUID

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
    val collapsed: List<Int> get() = json.array("collapsed").orEmpty().mapNotNull { (it as? JsonPrimitive)?.intOrNull }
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

    /** The file's text, as every Stickler app writes it (the core's `writeNoteFile`): formatVersion 2, where in memory
     * it's 1's form (see [FormatV2]). */
    fun encode(): String = writeNoteFile(FormatV2.write(json).toString())

    /** The note with keys changed (null removes one), normalized again. Doesn't touch `modifiedAt`. */
    fun with(vararg changes: Pair<String, JsonElement?>): Note = Note(normalize(json.with(*changes)))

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

        /** Reads a note file, of any format version (the core's `readNoteFile`), as it's kept in memory: formatVersion
         * 1's form, with tags as `#name` text. Null where the Mac's decoder fails: no UUID `id`. */
        fun load(text: String): Note? = readNoteFile(text)?.let(::fromJson)

        /** formatVersion 2's note, as the core gives it, as it's kept in memory. */
        fun fromJson(json: String): Note = Note(normalize(FormatV2.read(parse(json))))

        fun new(color: String = "yellow", font: String = "sans", fontSize: Double = DEFAULT_FONT_SIZE, now: Instant = Instant.now()) =
            Note(normalize(JsonObject(mapOf(
                "id" to json(UUID.randomUUID().toString().uppercase()),
                "text" to json(""),
                "color" to json(color), "font" to json(font), "fontSize" to json(fontSize),
                "createdAt" to json(isoDate(now)), "modifiedAt" to json(isoDate(now)),
            ))))

        /** What the Mac's `Note` decoder and encoder do to a note's keys (the core's `normalizeNote`): defaults filled
         * in, old keys renamed, and keys written only when set dropped when they aren't. Unknown keys stay as they were. */
        fun normalize(source: JsonObject): JsonObject = parse(normalizeNote(source.toString()))

        private fun parse(json: String) = Json.parseToJsonElement(json).jsonObject
    }
}
