package app.gobynotes.android.format

import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject

/**
 * What a `:paste` writes of what was copied, as the Mac's NoteTextView.readSelection does (NoteDocument.swift): web
 * addresses and `[title](url)` as link chips, Markdown tables as tables, and Markdown lists and quotes as the note's
 * own. Pasting itself is the core's (`EditInput.Paste`); `:paste`'s writes move there with its `imported`.
 */
object Paste {
    private val webAddress = Regex("""(?i)https?://\S+""")

    /** The address if `text` is nothing but one web address. */
    fun webURL(text: String): String? = text.trim().takeIf(webAddress::matches)

    enum class FirstLine { CONVERT, STRIP }

    /** Line breaks made plain, and characters a note can't hold dropped. */
    fun sanitize(text: String): String = text.replace("\r\n", "\n").replace('\r', '\n').replace('\u2028', '\n').replace('\u2029', '\n')
        .replace("\uFFFC", "").replace("\u0000", "")

    private val markdownLink = Regex("""\[([^\[\]\n]*)\]\(((?:https?|goby)://[^\s()]+)\)""")

    /** A paste that's only a web address (or a note link) becomes a chip, and so does each Markdown link. */
    fun makeChips(s: Styled): List<Obj.Link> {
        val text = s.toString()
        val trimmed = text.trim()
        if (webURL(trimmed) != null || NoteLinkTarget.parse(trimmed) != null) {
            val link = Obj.Link(JsonObject(mapOf("url" to json(trimmed), "title" to json(""))))
            s.replace(0, s.length, "\uFFFC", (s.attrs.firstOrNull() ?: Styled.Attr()).copy(obj = link))
            return if (NoteLinkTarget.parse(trimmed) != null) emptyList() else listOf(link)
        }
        val made = ArrayList<Obj.Link>()
        for (m in markdownLink.findAll(text).toList().reversed()) {
            val link = Obj.Link(JsonObject(mapOf("url" to json(m.groupValues[2]), "title" to json(m.groupValues[1]))))
            s.replace(m.range.first, m.value.length, "\uFFFC", s.attrs[m.range.first].copy(obj = link))
            made.add(0, link)
        }
        return made
    }

    /** A Markdown table's cells, or null when `lines` aren't one: a header row, a `---` row, then rows. */
    fun parseTable(lines: List<String>): List<List<String>>? {
        fun cells(line: String): List<String>? {
            var t = line.trim(' ', '\t')
            if (!t.startsWith("|") || !t.endsWith("|") || t.length < 2) return null
            t = t.substring(1, t.length - 1)
            val out = ArrayList<String>()
            val current = StringBuilder()
            var escaped = false
            for (ch in t) {
                when {
                    escaped -> { if (ch == '|') current.append('|') else current.append('\\').append(ch); escaped = false }
                    ch == '\\' -> escaped = true
                    ch == '|' -> { out += current.toString().trim(' ', '\t'); current.clear() }
                    else -> current.append(ch)
                }
            }
            if (escaped) current.append('\\')
            out += current.toString().trim(' ', '\t')
            return out.map { it.replace(Regex("""(?i)<br\s*/?>"""), "\u2028") }
        }
        if (lines.size < 2) return null
        val header = cells(lines[0]) ?: return null
        val rule = cells(lines[1]) ?: return null
        if (rule.size != header.size || !rule.all { r -> r.isNotEmpty() && r.all { it in ":-" } && '-' in r }) return null
        val rows = arrayListOf(header)
        for (line in lines.drop(2)) rows += cells(line) ?: return null
        // Always rectangular.
        val columns = rows.maxOf { it.size }
        return rows.map { it + List(columns - it.size) { "" } }
    }

    /** Markdown tables become tables. shortcut: cells keep their Markdown as text (the Mac reads bold and links in them); do that when the table editor formats cells. */
    fun makeTables(s: Styled) {
        val text = s.toString()
        val lines = paragraphs(text).map { para -> val p = LineParser.parse(text, para); Triple(para, p.contentEnd, text.substring(para.location, p.contentEnd)) }
        val found = ArrayList<Pair<Span, List<List<String>>>>()
        var i = 0
        while (i < lines.size) {
            var j = i
            while (j < lines.size && lines[j].third.trim(' ', '\t').startsWith("|")) j++
            val cells = if (j - i >= 2) parseTable(lines.subList(i, j).map { it.third }) else null
            if (cells != null) {
                found += Span(lines[i].first.location, lines[j - 1].second - lines[i].first.location) to cells
                i = j
            } else i = maxOf(j, i + 1)
        }
        for ((range, cells) in found.reversed()) {
            val table = Obj.Table(JsonObject(mapOf("cells" to JsonArray(cells.map { row -> JsonArray(row.map { json(it) }) }))))
            s.replace(range.location, range.length, "\uFFFC", Styled.Attr(obj = table))
        }
    }

    private val checkboxPattern = Regex("""^([ \t]*)(?:[-*+•◦▪‣⁃]\s+)?\[([ xX])\][ \t]+""")
    private val bulletPattern = Regex("""^([ \t]*)[-*+•◦▪‣⁃][ \t]+""")
    private val orderedPattern = Regex("""^([ \t]*)\d{1,9}[.)][ \t]+""")
    private val quotePattern = Regex("""^([ \t]*)((?:>[ \t]?)+)""")
    private val headingPattern = Regex("""^#{1,6} +""")

    /**
     * Markdown-ish list lines ("- item", "- [ ] task", "1. step"), quotes and headings become the note's line styles,
     * their characters going: leading spaces become indentation, and each `>` after a quote's first is a level deeper.
     * Fenced code is left alone.
     */
    fun normalizeLists(s: Styled, firstLine: FirstLine) {
        val text = s.toString()
        data class Match(val range: Span, val whitespace: String, val style: JsonObject, val line: Int, val nesting: Int = 0)
        val matches = ArrayList<Match>()
        val isCode = CodeParser.codeTest(text)
        paragraphs(text).forEachIndexed { lineNumber, para ->
            if (isCode(para.location)) return@forEachIndexed
            val p = LineParser.parse(text, para)
            val line = text.substring(para.location, p.contentEnd)
            fun add(m: MatchResult, marker: Marker?, whitespace: String = m.groupValues[1], nesting: Int = 0, heading: Int = 0) {
                matches += Match(Span(para.location, m.value.length), whitespace, Note.styleFor(marker, heading)!!, lineNumber, nesting)
            }
            quotePattern.find(line)?.let { m -> add(m, Marker.QUOTE, nesting = m.groupValues[2].count { it == '>' } - 1); return@forEachIndexed }
            headingPattern.find(line)?.let { m -> add(m, null, "", heading = m.value.trimEnd(' ').length); return@forEachIndexed }
            checkboxPattern.find(line)?.let { m -> add(m, if (m.groupValues[2] == " ") Marker.UNCHECKED else Marker.CHECKED); return@forEachIndexed }
            bulletPattern.find(line)?.let { m -> add(m, Marker.BULLET); return@forEachIndexed }
            orderedPattern.find(line)?.let { m -> add(m, Marker.NUMBERED) }
        }
        if (matches.isEmpty()) return
        val unit = (matches.map { m -> m.whitespace.count { it == ' ' } }.filter { it > 0 }.minOrNull() ?: 4).coerceIn(2, 4)
        for (m in matches.reversed()) {
            val attr = (s.attrs.getOrNull(m.range.location) ?: Styled.Attr()).copy(obj = null)
            if (m.line == 0 && firstLine == FirstLine.STRIP) { s.replace(m.range.location, m.range.length, "", attr); continue }
            val level = minOf(LineParser.MAX_INDENT, m.whitespace.count { it == '\t' } + m.whitespace.count { it == ' ' } / unit + m.nesting)
            s.replace(m.range.location, m.range.length, "\t".repeat(level), attr)
            s.setLineStyle(m.range.location, m.style)
        }
    }
}
