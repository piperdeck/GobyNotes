package app.stickler.android.format

import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.doubleOrNull
import kotlinx.serialization.json.intOrNull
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

    /** The file's text, in the form the Mac writes: formatVersion 2 (in memory it's 1's form, see [FormatV2]). */
    fun encode(): String = AppleJson.write(FormatV2.write(json))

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

        /** Reads a note file. Fails (returns null) where the Mac's decoder fails: no `id`. */
        fun load(text: String): Note? = runCatching {
            val obj = AppleJson.parse(text) as JsonObject
            obj.str("id")?.let { UUID.fromString(it) } ?: return null
            // A file without formatVersion is version 1, which is how notes are kept in memory.
            // One from sync with tags as objects (`tags`) gets them as `#name` text.
            Note(normalize(when {
                (obj.int("formatVersion") ?: 1) >= FormatV2.VERSION -> FormatV2.read(obj)
                obj.containsKey("tags") -> FormatV2.read(FormatV2.write(obj))
                else -> obj
            }))
        }.getOrNull()

        fun new(color: String = "yellow", font: String = "sans", fontSize: Double = DEFAULT_FONT_SIZE, now: Instant = Instant.now()) =
            Note(normalize(JsonObject(mapOf(
                "id" to json(UUID.randomUUID().toString().uppercase()),
                "text" to json(""),
                "color" to json(color), "font" to json(font), "fontSize" to json(fontSize),
                "createdAt" to json(isoDate(now)), "modifiedAt" to json(isoDate(now)),
            ))))

        /**
         * What the Mac's `Note` decoder and encoder do to a file, applied to its JSON: defaults
         * filled in, old keys renamed, and keys that are written only when set dropped when
         * they aren't. Everything else, unknown keys included, is left exactly as it was.
         */
        fun normalize(source: JsonObject): JsonObject {
            val o = source.toMutableMap()
            fun put(key: String, value: JsonElement?) { if (value == null) o.remove(key) else o[key] = value }
            fun nonEmpty(key: String, value: JsonArray?) = put(key, value?.takeIf { it.isNotEmpty() })

            o.str("id")?.let { put("id", json(it.uppercase())) }
            put("text", json(o.str("text") ?: ""))
            put("bold", spanArray(o["bold"]) ?: JsonArray(emptyList()))
            put("italic", spanArray(o["italic"]) ?: JsonArray(emptyList()))
            nonEmpty("strikethrough", spanArray(o["strikethrough"]))
            nonEmpty("highlights", (o["highlights"] as? JsonArray)?.let { list ->
                JsonArray(list.map { e ->
                    val a = e as? JsonArray ?: return@map e
                    if (a.size < 2) return@map e
                    // A color this version doesn't know is shown, and saved, as yellow.
                    val color = (a.getOrNull(2) as? JsonPrimitive)?.takeIf { it.isString }?.content
                    JsonArray(listOf(a[0], a[1], json(if (color in HIGHLIGHT_COLORS) color!! else "yellow")))
                })
            })
            nonEmpty("links", o["links"] as? JsonArray)
            nonEmpty("images", (o["images"] as? JsonArray)?.let { JsonArray(it.map { e -> (e as? JsonObject)?.let(::normalizeImage) ?: e }) })
            nonEmpty("widgets", (o["widgets"] as? JsonArray)?.let { JsonArray(it.map { e -> (e as? JsonObject)?.let(::normalizeWidget) ?: e }) })
            for (key in listOf("tables", "stamps", "collapsed", "anchors", "checklist")) nonEmpty(key, o[key] as? JsonArray)
            if (o["fontSize"] == null) put("fontSize", json(DEFAULT_FONT_SIZE))
            // Pinning used to be called floating. Android's own pins never touch this key.
            if (o["pinned"] == null) put("pinned", (o["floating"] as? JsonPrimitive)?.takeIf { it.booleanOrNull != null } ?: json(false))
            o.remove("floating")
            if (o.bool("collapsedToBar") != true) o.remove("collapsedToBar")
            if (o.str("color") !in NOTE_COLORS) put("color", json("yellow"))
            if (o.str("font") !in FONTS) put("font", json("sans"))
            if (o.str("customTitle").isNullOrEmpty()) o.remove("customTitle")
            if (o["createdAt"] == null) put("createdAt", json(isoDate(Instant.now())))
            if (o["modifiedAt"] == null) put("modifiedAt", o["createdAt"])
            val active = o["archivedAt"] == null && o["trashedAt"] == null
            if (!active || o.bool("closed") != true) o.remove("closed")
            if (!active || o.bool("starred") != true) o.remove("starred")
            return JsonObject(o)
        }

        private fun MutableMap<String, JsonElement>.str(key: String) = (this[key] as? JsonPrimitive)?.takeIf { it.isString }?.content
        private fun MutableMap<String, JsonElement>.bool(key: String) = (this[key] as? JsonPrimitive)?.takeIf { !it.isString }?.booleanOrNull

        /** `[[location, length], …]`, each cut to its first two numbers, as the Mac reads them. */
        private fun spanArray(e: JsonElement?): JsonArray? = (e as? JsonArray)?.let { list ->
            JsonArray(list.map { s -> (s as? JsonArray)?.takeIf { it.size >= 2 }?.let { JsonArray(it.take(2)) } ?: s })
        }

        fun normalizeImage(image: JsonObject): JsonObject {
            var out = image
            if (image.str("alignment") !in listOf("left", "center", "right")) out = out.with("alignment" to json("left"))
            image.obj("crop")?.let { out = out.with("crop" to normalizeCrop(it)) }
            return out
        }

        /** A crop kept inside the unit square, or null when it's empty or shows (all but a hair of) the whole image. */
        fun normalizeCrop(crop: JsonObject): JsonObject? {
            val x = crop.double("x") ?: return crop
            val y = crop.double("y") ?: return crop
            val w = crop.double("width") ?: return crop
            val h = crop.double("height") ?: return crop
            if (listOf(x, y, w, h).any { !it.isFinite() }) return null
            var r = doubleArrayOf(x, y, x + w, y + h)
            val inside = x >= 0 && y >= 0 && x + w <= 1 && y + h <= 1
            if (!inside) r = doubleArrayOf(maxOf(0.0, x), maxOf(0.0, y), minOf(1.0, x + w), minOf(1.0, y + h))
            if (r[2] - r[0] <= 0 || r[3] - r[1] <= 0) return null
            val whole = 0.0005
            if (r[0] < whole && r[1] < whole && r[2] > 1 - whole && r[3] > 1 - whole) return null
            return if (inside) crop else crop.with("x" to json(r[0]), "y" to json(r[1]), "width" to json(r[2] - r[0]), "height" to json(r[3] - r[1]))
        }

        val WIDGET_KINDS = listOf("sum", "count", "math", "end", "hr", "paste", "numlist", "toc")

        /** A widget as the Mac saves it. A kind this version doesn't know is kept exactly as it was. */
        fun normalizeWidget(widget: JsonObject): JsonObject {
            val kind = widget.str("kind").let { if (it == "wc") "count" else it }
            if (kind !in WIDGET_KINDS) return widget
            var out = widget.with("kind" to json(kind!!))
            out.obj("count")?.let { c ->
                val mode = c.str("mode") ?: if (c.bool("characters") == true) "characters" else "words"
                out = out.with("count" to c.with(
                    "mode" to json(mode), "characters" to null, "widgets" to null,
                    "whitespace" to json(c.bool("whitespace") ?: true), "punctuation" to json(c.bool("punctuation") ?: true),
                    "blankLines" to json(c.bool("blankLines") ?: false), "pattern" to json(c.str("pattern") ?: ""),
                    "ignoreCase" to json(c.bool("ignoreCase") ?: false), "ignoreHeadings" to json(c.bool("ignoreHeadings") ?: false),
                    "ignoreCode" to json(c.bool("ignoreCode") ?: false), "ignoreCollapsed" to json(c.bool("ignoreCollapsed") ?: false),
                    "ignoreTables" to json(c.bool("ignoreTables") ?: false)))
            }
            out.obj("sum")?.let { s ->
                out = out.with("sum" to s.with(
                    "endOfLine" to json(s.bool("endOfLine") ?: false), "ignoreTables" to json(s.bool("ignoreTables") ?: true),
                    "ignoreCode" to json(s.bool("ignoreCode") ?: true), "ignoreQuotes" to json(s.bool("ignoreQuotes") ?: true),
                    "ignoreHeadings" to json(s.bool("ignoreHeadings") ?: false), "ignoreCollapsed" to json(s.bool("ignoreCollapsed") ?: false)))
            }
            out.obj("math")?.let { m ->
                out = out.with("math" to m.with(
                    "fractions" to json(m.bool("fractions") ?: false), "improper" to json(m.bool("improper") ?: false),
                    "ignoreHeadings" to json(m.bool("ignoreHeadings") ?: true)))
            }
            out.obj("numlist")?.let { n ->
                val start = n.str("start").takeIf { it in listOf("auto", "resume", "restart") } ?: "auto"
                val format = n.obj("format")?.let { f ->
                    f.with("style" to json(f.str("style").takeIf { it in NUMLIST_STYLES } ?: "numbers"),
                        "punctuation" to json(f.str("punctuation").takeIf { it in NUMLIST_PUNCTUATION } ?: "period"),
                        "background" to json(f.bool("background") ?: true))
                }
                out = out.with("numlist" to n.with("start" to json(start), "format" to (format ?: n["format"])))
            }
            return out
        }

        val NUMLIST_STYLES = listOf("numbers", "upperRoman", "lowerRoman", "upperLetters", "lowerLetters")
        val NUMLIST_PUNCTUATION = listOf("period", "parenthesis", "parentheses", "dash", "none", "circle", "square")
    }
}
