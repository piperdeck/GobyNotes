package app.stickler.android.format

import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.intOrNull

/**
 * formatVersion 2 (format/NoteFormat.md): a note's text holds only what's shown, with each line's style in `styles`, and
 * everything about a whole line (styles, folds, anchors, smart-checklist items) counted in lines. A port of the Mac's
 * `FormatV2` (apps/macos/Sources/SticklerCore/FormatV2.swift).
 *
 * shortcut: in memory a note is still formatVersion 1 (markers and heading marks in its text, line data at character
 * offsets), converted here when it's read and written, so the editor and sync work unchanged. Upgrade when the editor
 * keeps styles beside its text (specs/initiatives/rust-core.md, "Taken over from Markdown characters").
 *
 * shortcut: in memory tags are `#name` text too, made objects again when written, so a `#word` the Mac keeps as text
 * becomes a tag once Android saves the note. Upgrade with the same step.
 */
object FormatV2 {
    const val VERSION = 2

    /**
     * In memory only: what lines' `styles` entries hold that formatVersion 1 can't (their unknown keys, or a whole entry
     * of a style this version doesn't know), each with its paragraph's `location`. Never synced or saved under this name.
     */
    const val LINE_DATA = "app.stickler.lineData"

    private val known = setOf("heading", "bullet", "checklist", "quote", "numbered")
    private val styleKeys = setOf("line", "style", "level", "checked", "id", "start", "format")
    private val located = listOf("links", "images", "widgets", "tables", "stamps", "checklist")

    fun lineStarts(text: String): List<Int> = listOf(0) + text.indices.filter { text[it] == '\n' }.map { it + 1 }
    fun lineOf(location: Int, starts: List<Int>): Int = starts.indexOfLast { it <= location }.coerceAtLeast(0)

    private fun loc(e: JsonElement) = ((e as? JsonObject)?.get("location") as? JsonPrimitive)?.intOrNull ?: 0

    /** A formatVersion 1 note (as kept in memory) as its formatVersion 2 file. */
    fun write(note: JsonObject): JsonObject {
        val text = note.str("text") ?: ""
        val starts = lineStarts(text)
        val code = CodeParser.fencedBlocks(text)
        val deletions = ArrayList<Span>()
        val styles = sortedMapOf<Int, MutableMap<String, JsonElement>>()
        val numlists = note.objects("widgets").filter { it.str("kind") == "numlist" }.associateBy { loc(it) }.toMutableMap()
        for ((k, start) in starts.withIndex()) {
            val end = if (k + 1 < starts.size) starts[k + 1] else text.length
            if (code.any { start >= it.location && start < it.end }) continue
            val p = LineParser.parse(text, Span(start, end - start))
            val entry = mutableMapOf<String, JsonElement>("line" to json(k))
            when (p.marker) {
                Marker.BULLET -> entry["style"] = json("bullet")
                Marker.UNCHECKED, Marker.CHECKED -> { entry["style"] = json("checklist"); entry["checked"] = json(p.marker == Marker.CHECKED) }
                Marker.QUOTE -> entry["style"] = json("quote")
                Marker.NUMBERED -> {
                    entry["style"] = json("numbered")
                    // The widget's options and any keys it has that this version doesn't know, all in the entry.
                    numlists.remove(p.markerLocation)?.let { w ->
                        w.obj("numlist")?.let { entry.putAll(it) }
                        for ((key, v) in w) if (key !in setOf("location", "kind", "direction", "numlist")) entry.putIfAbsent(key, v)
                    }
                }
                null -> {
                    val level = HeadingParser.level(text, p)
                    if (level == 0) continue
                    entry["style"] = json("heading"); entry["level"] = json(level)
                    deletions += Span(p.contentStart, level + 1)
                    styles[k] = entry
                    continue
                }
            }
            deletions += p.markerRange!!
            styles[k] = entry
        }
        // Smart-checklist items and anything else this app keeps for a line go into its entry.
        for (mark in note.objects("checklist").filter { it.str("kind") == "item" }) {
            val entry = styles[lineOf(loc(mark), starts)]
            // shortcut: an item mark on a line that's no longer a checklist item is dropped, as the tidy would drop it.
            if (entry?.get("style") != json("checklist")) continue
            for ((key, v) in mark) if (key != "location" && key != "kind") entry.putIfAbsent(key, v)
        }
        for (data in note.objects(LINE_DATA)) {
            val k = lineOf(loc(data), starts)
            val entry = styles[k]
            if (entry != null) { for ((key, v) in data) if (key !in setOf("location", "style", "line")) entry.putIfAbsent(key, v) }
            else if (data.str("style") != null) styles[k] = (data - "location" + ("line" to json(k))).toMutableMap()
        }

        // Tags: a tag's `#` becomes its U+FFFC, and its name goes from the text.
        val tagSpans = TagParser.allSpans(text)
        for (t in tagSpans) deletions += Span(t.location + 1, t.length - 1)
        fun new(o: Int) = o - deletions.sumOf { maxOf(0, minOf(o, it.end) - it.location) }
        fun ranges(key: String) = note.array(key)?.mapNotNull { e ->
            val a = e as? JsonArray ?: return@mapNotNull null
            val at = (a[0] as JsonPrimitive).intOrNull ?: return@mapNotNull null
            val len = (a[1] as JsonPrimitive).intOrNull ?: return@mapNotNull null
            val s = new(at); val t = new(at + len)
            if (t > s) JsonArray(listOf(json(s), json(t - s)) + a.drop(2)) else null
        }
        val out = note.toMutableMap()
        out.remove(LINE_DATA)
        val kept = StringBuilder(text)
        for (t in tagSpans) kept.setCharAt(t.location, '\uFFFC')
        for (d in deletions.sortedByDescending { it.location }) kept.delete(d.location, d.end)
        out["tags"] = JsonArray((note.objects("tags").map { it.with("location" to json(new(loc(it)))) } +
            tagSpans.map { JsonObject(mapOf("location" to json(new(it.location)), "name" to json(text.substring(it.location + 1, it.end)))) })
            .sortedBy { loc(it) })
        out["formatVersion"] = json(VERSION)
        out["text"] = json(kept.toString())
        for (key in listOf("bold", "italic", "strikethrough", "highlights")) ranges(key)?.let { out[key] = JsonArray(it) }
        for (key in located) {
            val items = note.objects(key)
                .filter { !(key == "widgets" && it.str("kind") == "numlist") && !(key == "checklist" && it.str("kind") == "item") }
                .map { it.with("location" to json(new(loc(it)))) }
            out[key] = JsonArray(items)
        }
        out["styles"] = JsonArray(styles.values.map { JsonObject(it) })
        out["collapsed"] = JsonArray(note.array("collapsed").orEmpty().mapNotNull { (it as? JsonPrimitive)?.intOrNull }
            .map { lineOf(it, starts) }.distinct().sorted().map { json(it) })
        out["anchors"] = JsonArray(note.objects("anchors").map { JsonObject(it - "location" + ("line" to json(lineOf(loc(it), starts)))) }
            .sortedBy { it.int("line") })
        // As the Mac writes them: these only when they hold something.
        for (key in listOf("strikethrough", "highlights") + located + listOf("styles", "collapsed", "anchors")) {
            if ((out[key] as? JsonArray)?.isEmpty() == true) out.remove(key)
        }
        return JsonObject(out)
    }

    /** A formatVersion 2 file as the formatVersion 1 note kept in memory. */
    fun read(file: JsonObject): JsonObject {
        val text = file.str("text") ?: ""
        val starts = lineStarts(text)
        val insertions = ArrayList<Pair<Int, String>>()
        // Each tag's U+FFFC becomes its `#`, and its name goes in after it.
        val base = StringBuilder(text)
        for (tag in file.objects("tags")) {
            val at = loc(tag)
            val name = tag.str("name") ?: continue
            if (at < 0 || at >= text.length || text[at] != '\uFFFC') continue
            base.setCharAt(at, '#')
            insertions += at + 1 to name
        }
        val numlists = ArrayList<Pair<Int, JsonObject?>>()
        val items = ArrayList<Pair<Int, JsonObject>>()
        val data = ArrayList<Pair<Int, JsonObject>>()
        for (style in file.objects("styles")) {
            val k = style.int("line") ?: continue
            if (k < 0 || k >= starts.size) continue
            var tabs = starts[k]
            while (tabs < text.length && text[tabs] == '\t') tabs++
            val name = style.str("style") ?: continue
            val extras = JsonObject(style.filterKeys { it !in styleKeys })
            val marker = when (name) {
                "heading" -> "#".repeat((style.int("level") ?: 1).coerceIn(1, HeadingParser.MAX_LEVEL)) + " "
                "bullet" -> Marker.BULLET.text
                "checklist" -> (if (style.bool("checked") == true) Marker.CHECKED else Marker.UNCHECKED).text
                "quote" -> Marker.QUOTE.text
                "numbered" -> Marker.NUMBERED.text
                else -> null
            }
            if (marker == null) { data += k to JsonObject(style - "line"); continue }
            insertions += tabs to marker
            when {
                // A numbered item's unknown keys go back to its options (with no options, to its line's data).
                name == "numbered" && style["start"] != null -> {
                    numlists += tabs to JsonObject(style.filterKeys { it == "start" || it == "format" } + extras)
                    continue
                }
                name == "numbered" -> numlists += tabs to null
                name == "checklist" && style.str("id") != null -> {
                    items += k to JsonObject(mapOf("kind" to json("item"), "id" to style["id"]!!) + extras)
                    continue
                }
            }
            if (extras.isNotEmpty()) data += k to extras
        }
        insertions.sortBy { it.first }
        // A place where a marker goes in maps after it for a start, before it for an end (an end there is the line
        // before's last character).
        fun start(o: Int) = o + insertions.filter { it.first <= o }.sumOf { it.second.length }
        fun end(o: Int) = o + insertions.filter { it.first < o }.sumOf { it.second.length }
        fun lineStart(k: Int) = end(starts[k.coerceIn(0, starts.size - 1)])
        fun ranges(key: String) = file.array(key)?.mapNotNull { e ->
            val a = e as? JsonArray ?: return@mapNotNull null
            val at = (a[0] as JsonPrimitive).intOrNull ?: return@mapNotNull null
            val len = (a[1] as JsonPrimitive).intOrNull ?: return@mapNotNull null
            JsonArray(listOf(json(start(at)), json(end(at + len) - start(at))) + a.drop(2))
        }

        val out = file.toMutableMap()
        out.remove("formatVersion"); out.remove("styles"); out.remove("tags")
        val full = StringBuilder(base)
        for ((at, s) in insertions.reversed()) full.insert(at, s)
        out["text"] = json(full.toString())
        for (key in listOf("bold", "italic", "strikethrough", "highlights")) ranges(key)?.let { out[key] = JsonArray(it) }
        for (key in located) {
            val list = file.objects(key).map { it.with("location" to json(start(loc(it)))) }.toMutableList()
            if (key == "widgets") for ((at, options) in numlists) {
                val w = mutableMapOf<String, JsonElement>("location" to json(end(at)), "kind" to json("numlist"), "direction" to json("down"))
                options?.let { w["numlist"] = it }
                list += JsonObject(w)
            }
            if (key == "checklist") for ((k, mark) in items) list += mark.with("location" to json(lineStart(k)))
            if (list.isNotEmpty()) out[key] = JsonArray(list.sortedBy { loc(it) }) else out.remove(key)
        }
        file.array("collapsed")?.let { c -> out["collapsed"] = JsonArray(c.mapNotNull { (it as? JsonPrimitive)?.intOrNull }.map { json(lineStart(it)) }) }
        file.array("anchors")?.let { a ->
            out["anchors"] = JsonArray(a.filterIsInstance<JsonObject>().map { it - "line" + ("location" to json(lineStart(it.int("line") ?: 0))) }.map { JsonObject(it) })
        }
        if (data.isNotEmpty()) out[LINE_DATA] = JsonArray(data.map { (k, d) -> JsonObject(d + ("location" to json(lineStart(k)))) })
        return JsonObject(out)
    }
}
