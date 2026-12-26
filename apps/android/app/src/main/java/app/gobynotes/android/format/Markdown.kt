package app.gobynotes.android.format

import java.time.Instant
import java.time.ZoneId
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.intOrNull
import uniffi.goby_core.CoreException
import uniffi.goby_core.StampWriter

/** The Mac's Markdown export (NoteDocument.markdown), ported. */
class Markdown(
    private val stampFormat: StampFormat = StampFormat.ISO,
    private val zone: ZoneId = ZoneId.systemDefault(),
    private val noteTitle: (NoteLinkTarget) -> String? = { null },
    /** What starts the list of widgets, as the export writes widgets' names. */
    private val widgetChar: String = ";",
) {
    fun stampText(stamp: JsonObject): String =
        "[" + stampFormat.string(parseDate(stamp.str("date")) ?: Instant.EPOCH, stamp.str("kind") ?: "now", zone) + "]"

    fun widgetText(w: JsonObject): String {
        val kind = w.str("kind") ?: "?"
        if (kind == "hr") return "---"
        if (kind !in Note.WIDGET_KINDS) return ":$kind"
        val hasDirection = kind !in listOf("end", "hr", "numlist", "toc")
        val default = if (hasDirection && kind != "paste") "both" else "down"
        val direction = w.str("direction") ?: default
        return ":$kind" + if (hasDirection && direction != default) " " + arrow(direction) else ""
    }

    private fun linkTitle(link: JsonObject) = Links.displayTitle(link.str("title") ?: "", link.str("url") ?: "", noteTitle)

    /** The note as a Markdown text file (specs/features/export.md), as the core writes it for every app. Links to other
     * notes without titles of their own get those notes' titles, which only the app knows. */
    fun export(note: Note): String {
        fun titled(link: JsonObject): JsonObject {
            val url = link.str("url") ?: return link
            val target = NoteLinkTarget.parse(url) ?: return link
            if (target.note == note.id.uppercase() && target.fragment != null) return link
            return link.with("title" to json(Links.displayTitle(link.str("title") ?: "", url, noteTitle)))
        }
        fun titledAll(e: JsonElement): JsonElement = when (e) {
            is JsonObject -> if (e.containsKey("url")) titled(e) else e
            is JsonArray -> JsonArray(e.map(::titledAll))
            else -> e
        }
        val tables = note.tables.map { t -> t["links"]?.let { t.with("links" to titledAll(it)) } ?: t }
        val file = note.with("links" to JsonArray(note.links.map(::titled)), "tables" to JsonArray(tables)).encode()
        val stamps = object : StampWriter {
            override fun text(kind: String, date: String) = stampText(JsonObject(mapOf("kind" to json(kind), "date" to json(date))))
        }
        return try { uniffi.goby_core.noteMarkdown(file, widgetChar, stamps) } catch (e: CoreException) { "" }
    }

    private val marks = listOf("==", "**", "*", "~~")
    private fun flags(a: Styled.Attr) = listOf(a.highlight != null, a.bold, a.italic, a.strike)

    /** NoteDocument.emphasisMarks: where the marks go between `start` and `end`, on one line. */
    private fun emphasisMarks(s: Styled, start: Int, end: Int, flagsOf: (Int) -> List<Boolean> = { i ->
        val a = s.attrs[i]
        if (a.obj != null && a.obj !is Obj.Link) List(4) { false } else flags(a)
    }): List<Pair<Int, String>> {
        if (start >= end) return emptyList()
        val none = List(4) { false }
        val flags = (start until end).map(flagsOf).toMutableList()
        val isSpace = (start until end).map { val c = s.chars[it]; c == ' ' || c == '\t' || c == '\u00A0' || c == '\u2028' }
        for (i in flags.indices) if (isSpace[i]) {
            val before = (i - 1 downTo 0).firstOrNull { !isSpace[it] }?.let { flags[it] } ?: none
            val after = (i + 1 until flags.size).firstOrNull { !isSpace[it] }?.let { flags[it] } ?: none
            flags[i] = before.zip(after) { a, b -> a && b }
        }
        val inserts = ArrayList<Pair<Int, String>>()
        val open = ArrayList<String>()
        fun transition(index: Int, next: List<Boolean>, opening: Boolean) {
            val text = StringBuilder()
            val firstWrong = open.indexOfFirst { mark -> !next[marks.indexOf(mark)] }
            if (firstWrong >= 0) {
                for (mark in open.subList(firstWrong, open.size).reversed()) text.append(mark)
                while (open.size > firstWrong) open.removeAt(open.size - 1)
            }
            if (opening) for ((k, mark) in marks.withIndex()) if (next[k] && mark !in open) { text.append(mark); open += mark }
            if (text.isNotEmpty()) inserts += index to text.toString()
        }
        for ((offset, f) in flags.withIndex()) transition(start + offset, f, !isSpace[offset])
        transition(end, none, false)
        return inserts
    }

    /** A table as a Markdown table (TableContent.markdown). */
    fun table(t: JsonObject): String {
        val cells = TableModel.cells(t)
        val columns = cells[0].size
        val formatting = t.array("formatting")
        fun objectsIn(key: String, r: Int, c: Int) = t.objects(key).filter { it.int("row") == r && it.int("column") == c }
        fun cell(r: Int, c: Int): String {
            val text = cells[r].getOrElse(c) { "" }
            val s = Styled(text)
            val f = ((formatting?.getOrNull(r) as? JsonArray)?.getOrNull(c) as? JsonObject)
            f?.forEach { (kind, spans) ->
                (spans as? JsonArray)?.forEach { sp ->
                    val a = sp as? JsonArray ?: return@forEach
                    val span = Span((a.getOrNull(0) as? JsonPrimitive)?.intOrNull ?: 0, (a.getOrNull(1) as? JsonPrimitive)?.intOrNull ?: 0)
                    when {
                        kind == "bold" -> s.update(span) { it.copy(bold = true) }
                        kind == "italic" -> s.update(span) { it.copy(italic = true) }
                        kind == "strikethrough" -> s.update(span) { it.copy(strike = true) }
                        kind.startsWith("highlight-") -> s.update(span) { it.copy(highlight = kind.removePrefix("highlight-")) }
                    }
                }
            }
            // Objects in the cell, one to a U+FFFC, links first, then widgets, then stamps.
            val claimed = HashSet<Int>()
            val spelled = ArrayList<Pair<Int, String>>()
            fun claim(key: String, keep: (JsonObject) -> Boolean, write: (JsonObject) -> String) {
                for (o in objectsIn(key, r, c).filter(keep).sortedBy { it.int("location") ?: -1 }) {
                    val loc = o.int("location") ?: continue
                    if (loc in text.indices && text[loc] == '\uFFFC' && claimed.add(loc)) spelled += loc to write(o)
                }
            }
            claim("links", { true }) { "[${linkTitle(it)}](${it.str("url") ?: ""})" }
            // Only `:paste` widgets belong in cells, and ones of kinds this version doesn't know stay too.
            claim("widgets", { it.str("kind") == "paste" || it.str("kind") !in Note.WIDGET_KINDS }, ::widgetText)
            claim("stamps", { true }, ::stampText)
            for ((loc, str) in spelled.sortedByDescending { it.first }) s.replace(loc, 1, str)
            // Code is never highlighted or struck through.
            for (span in CodeParser.inlineSpans(s.chars, Span(0, s.length))) s.update(span) { it.copy(highlight = null, strike = false) }
            val out = StringBuilder(s.chars)
            for ((index, mark) in emphasisMarks(s, 0, s.length) { flags(s.attrs[it]) }.reversed()) out.insert(index, mark)
            return out.toString()
        }
        fun line(r: Int) = "| " + (0 until columns).joinToString(" | ") {
            cell(r, it).replace("|", "\\|").replace("\n", " ").replace("\u2028", "<br>")
        } + " |"
        val lines = listOf(line(0), "|" + " --- |".repeat(columns)) + (1 until cells.size).map(::line)
        return lines.joinToString("\n")
    }

    companion object {
        /** The arrow for a widget's direction. */
        fun arrow(direction: String) = when (direction) { "up" -> "↑"; "left" -> "←"; "right" -> "→"; "both" -> "↕"; else -> "↓" }
    }
}
