package app.stickler.android.format

import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.intOrNull
import java.net.URI
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle
import java.util.Locale
import uniffi.stickler_core.NumberFormat

/** How a stamp is written for other apps, between square brackets, as on the Mac (DateStamp.swift). */
enum class StampFormat(val title: String) {
    ISO("ISO 8601"), ISO_WEEKDAY("ISO 8601 with weekday"), RFC3339("ISO 8601 with seconds and time zone"),
    SHORT("System, short"), MEDIUM("System, medium"), LONG("System, long");

    fun string(date: Instant, kind: String, zone: ZoneId = ZoneId.systemDefault()): String {
        val time = kind == "now"
        val f = when (this) {
            ISO -> DateTimeFormatter.ofPattern(if (time) "yyyy-MM-dd HH:mm" else "yyyy-MM-dd", Locale.ROOT)
            ISO_WEEKDAY -> DateTimeFormatter.ofPattern(if (time) "yyyy-MM-dd EEE HH:mm" else "yyyy-MM-dd EEE", Locale.US)
            RFC3339 -> DateTimeFormatter.ofPattern(if (time) "yyyy-MM-dd'T'HH:mm:ssXXX" else "yyyy-MM-dd", Locale.ROOT)
            else -> {
                val style = when (this) { SHORT -> FormatStyle.SHORT; MEDIUM -> FormatStyle.MEDIUM; else -> FormatStyle.LONG }
                if (time) DateTimeFormatter.ofLocalizedDateTime(style, FormatStyle.SHORT) else DateTimeFormatter.ofLocalizedDate(style)
            }
        }
        return f.withZone(zone).format(date).replace('\u202F', ' ').replace('\u00A0', ' ')
    }
}

/** An object sitting on a U+FFFC in text. */
sealed class Obj {
    abstract val json: JsonObject
    data class Link(override val json: JsonObject) : Obj()
    data class Image(override val json: JsonObject) : Obj()
    data class Widget(override val json: JsonObject) : Obj()
    data class Table(override val json: JsonObject) : Obj()
    data class Stamp(override val json: JsonObject) : Obj()
    /** Smart checklists: a Done section's header, or a copy of an item. */
    data class Check(override val json: JsonObject) : Obj()
    /** A tag: `{name}` (specs/features/tags.md). */
    data class Tag(override val json: JsonObject) : Obj()
}

/** Text with per-character formatting and objects: just enough of NSAttributedString for the exports. */
class Styled(text: String) {
    /** `style` is the character's line's style, when it isn't body text: its `styles` entry without `line`, on every
     * character of the line, its line break included (as the Mac's `.stLineStyle`). */
    data class Attr(val bold: Boolean = false, val italic: Boolean = false, val strike: Boolean = false,
                    val highlight: String? = null, val obj: Obj? = null, val style: JsonObject? = null)

    val chars = StringBuilder(text)
    val attrs: MutableList<Attr> = MutableList(text.length) { Attr() }
    val length get() = chars.length
    override fun toString() = chars.toString()

    fun update(span: Span, change: (Attr) -> Attr) {
        val start = span.location.coerceIn(0, length)
        val end = span.end.coerceIn(start, length)
        for (i in start until end) attrs[i] = change(attrs[i])
    }

    /** Puts `obj` on its U+FFFC, if it's still there. */
    fun attach(location: Int?, obj: Obj) {
        if (location != null && location in 0 until length && chars[location] == '\uFFFC') attrs[location] = attrs[location].copy(obj = obj)
    }

    fun objects(): List<Pair<Int, Obj>> = attrs.mapIndexedNotNull { i, a -> a.obj?.let { i to it } }

    /** An empty last line's style, which has no characters to carry it (the Mac's `trailingLineStyle`). */
    var trailingStyle: JsonObject? = null

    private fun emptyLast(start: Int) = start == length && (length == 0 || chars[length - 1] == '\n')

    /** The style of the line starting at `start`, or null for body text. */
    fun lineStyle(start: Int): JsonObject? = if (emptyLast(start)) trailingStyle else attrs.getOrNull(start)?.style

    /** Gives the line holding `at` the style `style` (null: body text). */
    fun setLineStyle(at: Int, style: JsonObject?) {
        var a = at.coerceIn(0, length)
        while (a > 0 && chars[a - 1] != '\n') a--
        var b = a
        while (b < length && chars[b] != '\n') b++
        if (b < length) b++
        val kept = style?.let { JsonObject(it - "line") }
        if (emptyLast(a)) trailingStyle = kept
        for (i in a until b) attrs[i] = attrs[i].copy(style = kept)
    }

    /** Replaces a range with `text`, which takes the attributes at its start, less its object. */
    fun replace(location: Int, length: Int, text: String, attr: Attr = (attrs.getOrNull(location) ?: Attr()).copy(obj = null)) {
        chars.replace(location, location + length, text)
        repeat(length) { attrs.removeAt(location) }
        attrs.addAll(location, List(text.length) { attr })
    }

    /** Each object `spell` has words for written out as those words. */
    fun spellOut(spell: (Obj) -> String?, plain: Boolean = false) {
        for ((loc, obj) in objects().reversed()) {
            val text = spell(obj) ?: continue
            replace(loc, 1, text, if (plain) Attr() else attrs[loc].copy(obj = null))
        }
    }

    companion object {
        /** A note's text with its formatting and objects, as NoteDocument.attributedString builds it. */
        fun of(text: String, bold: List<Span>, italic: List<Span>, strike: List<Span>, highlights: List<Highlight>): Styled {
            val s = Styled(text)
            bold.forEach { s.update(it) { a -> a.copy(bold = true) } }
            italic.forEach { s.update(it) { a -> a.copy(italic = true) } }
            strike.forEach { s.update(it) { a -> a.copy(strike = true) } }
            highlights.forEach { h -> s.update(Span(h.location, h.length)) { a -> a.copy(highlight = h.color) } }
            return s
        }

        fun of(note: Note): Styled {
            val s = of(note.text, note.bold, note.italic, note.strikethrough, note.highlights)
            note.links.forEach { s.attach(it.int("location"), Obj.Link(it)) }
            note.images.forEach { s.attach(it.int("location"), Obj.Image(it)) }
            note.widgets.forEach { s.attach(it.int("location"), Obj.Widget(it)) }
            note.tables.forEach { s.attach(it.int("location"), Obj.Table(it)) }
            note.stamps.forEach { s.attach(it.int("location"), Obj.Stamp(it)) }
            note.checklist.filter { it.str("kind") == "done" || (it.str("kind") == "copy" && it.str("id") != null) }
                .forEach { s.attach(it.int("location"), Obj.Check(it)) }
            note.tags.forEach { s.attach(it.int("location"), Obj.Tag(it)) }
            val starts = Note.lineStarts(note.text)
            for (style in note.styles) starts.getOrNull(style.int("line") ?: -1)?.let { s.setLineStyle(it, style) }
            return s
        }

        /**
         * [of], with each line's style written into its text as formatVersion 1 had it (markers, heading marks, and a
         * numbered item's `numlist` widget): what rich text for other apps shows ([NoteHtml]).
         */
        fun marked(note: Note): Styled {
            val s = of(note)
            val starts = Note.lineStarts(note.text)
            for (style in note.styles.sortedByDescending { it.int("line") ?: -1 }) {
                val start = starts.getOrNull(style.int("line") ?: -1) ?: continue
                var at = start
                while (at < s.length && s.chars[at] == '\t') at++
                val marker = when (style.str("style")) {
                    "heading" -> "#".repeat((style.int("level") ?: 1).coerceIn(1, HeadingParser.MAX_LEVEL)) + " "
                    "bullet" -> Marker.BULLET.text
                    "checklist" -> (if (style.bool("checked") == true) Marker.CHECKED else Marker.UNCHECKED).text
                    "quote" -> Marker.QUOTE.text
                    "numbered" -> Marker.NUMBERED.text
                    else -> continue
                }
                val attr = (s.attrs.getOrNull(at) ?: Attr()).copy(obj = null)
                s.replace(at, 0, marker, attr)
                if (marker == Marker.NUMBERED.text) {
                    val options = JsonObject(style.filterKeys { it == "start" || it == "format" })
                    s.attrs[at] = attr.copy(obj = Obj.Widget(JsonObject(mapOf("kind" to json("numlist")) +
                        (if (options.isEmpty()) emptyMap() else mapOf("numlist" to options)))))
                }
            }
            return s
        }
    }
}

/** Where a link to a note goes: `stickler://note/<id>`, or a heading in it, `…#<anchor>`. */
data class NoteLinkTarget(val note: String, val fragment: String?) {
    companion object {
        fun parse(url: String): NoteLinkTarget? {
            val prefix = "stickler://note/"
            if (url.length <= prefix.length || !url.lowercase().startsWith(prefix)) return null
            var rest = url.substring(prefix.length)
            var fragment: String? = null
            rest.indexOf('#').takeIf { it >= 0 }?.let {
                fragment = runCatching { java.net.URLDecoder.decode(rest.substring(it + 1).replace("+", "%2B"), "UTF-8") }.getOrNull()
                rest = rest.substring(0, it)
            }
            rest = rest.removeSuffix("/")
            val id = runCatching { java.util.UUID.fromString(rest) }.getOrNull() ?: return null
            return NoteLinkTarget(id.toString().uppercase(), fragment?.takeIf { it.isNotEmpty() })
        }
    }
}

object Links {
    /** What a link chip shows: its title, else for a note link what it links to, else the page's host. */
    fun displayTitle(title: String, url: String, noteTitle: (NoteLinkTarget) -> String? = { null }): String {
        val trimmed = title.trim()
        if (trimmed.isNotEmpty()) return trimmed
        NoteLinkTarget.parse(url)?.let { target ->
            noteTitle(target)?.takeIf { it.isNotEmpty() }?.let { return it }
            return if (target.fragment != null) "Missing Heading" else "Missing Note"
        }
        val host = runCatching { URI(url).host }.getOrNull()
        if (!host.isNullOrEmpty()) return host.removePrefix("www.")
        return url.ifEmpty { "New Link" }
    }
}

data class NoteHeading(val level: Int, val text: String, val location: Int, val anchor: String?, var slug: String)

object Headings {
    fun slug(text: String) = buildString {
        for (ch in text.lowercase()) {
            if (ch == ' ') append('-') else if (ch.isLetter() || ch.isDigit() || ch == '-' || ch == '_') append(ch)
        }
    }

    fun headings(note: Note, stampText: (JsonObject) -> String): List<NoteHeading> {
        val s = note.lines
        val starts = Note.lineStarts(note.text)
        val anchors = HashMap<Int, String>()
        note.anchors.forEach { a -> val loc = starts.getOrNull(a.int("line") ?: -1); val id = a.str("id"); if (loc != null && id != null) anchors.putIfAbsent(loc, id) }
        val texts = HashMap<Int, String>()
        note.links.forEach { l ->
            val title = l.str("title") ?: ""; val url = l.str("url") ?: ""
            l.int("location")?.let { texts[it] = if (NoteLinkTarget.parse(url) == null) Links.displayTitle(title, url) else title }
        }
        note.stamps.forEach { st -> st.int("location")?.let { texts[it] = stampText(st) } }
        val code = CodeParser.codeTest(s)
        val result = ArrayList<NoteHeading>()
        for (para in paragraphs(s)) {
            if (code(para.location)) continue
            val prefix = LineParser.parse(s, para)
            val level = HeadingParser.level(s, prefix)
            val marks = HeadingParser.marksRange(s, prefix) ?: continue
            val text = buildString {
                for (i in marks.end until prefix.contentEnd) append(if (s[i] == '\uFFFC') texts[i] ?: "" else s[i].toString())
            }.trim(' ', '\t')
            if (text.isEmpty()) continue
            // The anchor of the first paragraph that has it: here, the one starting at this paragraph.
            result += NoteHeading(level, text, para.location, anchors[para.location], "")
        }
        val seen = HashMap<String, Int>()
        for (h in result) {
            val base = slug(h.text)
            val n = seen[base] ?: 0
            seen[base] = n + 1
            h.slug = if (n == 0) base else "$base-$n"
        }
        return result
    }

    fun resolve(fragment: String, headings: List<NoteHeading>): NoteHeading? =
        headings.firstOrNull { it.anchor == fragment }
            ?: headings.firstOrNull { it.slug == fragment.lowercase() }
            ?: headings.firstOrNull { it.text.equals(fragment, ignoreCase = true) }
}

object NumberedLists {
    /** The default format of each of the first three levels of indentation; deeper levels take turns with them. */
    val levelDefaults = listOf("numbers", "lowerLetters", "lowerRoman")

    /** [levelDefaults] as the core's formats. */
    val coreDefaults = levelDefaults.map { NumberFormat(it, "period", true, null) }

    /** A `format` object (a numbered item's own look) as the core's. */
    fun coreFormat(f: JsonObject) = NumberFormat(f.str("style") ?: "numbers", f.str("punctuation") ?: "period",
        f.bool("background") ?: true, f.int("backgroundColor"))

    /**
     * What typing a list's first label (`1.`, `a)`, `(i)`, `I–`…) at the start of a line asks for, as its style and
     * punctuation, or null when `lead` isn't one (the Mac's `NumlistFormat.typedStart`).
     */
    fun typedStart(lead: String): Pair<String, String>? {
        val (text, punctuation) = when {
            lead.length == 3 && lead.startsWith("(") && lead.endsWith(")") -> lead.substring(1, 2) to "parentheses"
            lead.length == 2 -> lead.substring(0, 1) to when (lead[1]) { '.' -> "period"; ')' -> "parenthesis"; '–', '-' -> "dash"; else -> return null }
            else -> return null
        }
        val style = when (text) { "1" -> "numbers"; "a" -> "lowerLetters"; "A" -> "upperLetters"; "i" -> "lowerRoman"; "I" -> "upperRoman"; else -> return null }
        return style to punctuation
    }
}

/** The Mac's Markdown export (NoteDocument.markdown), ported. */
class Markdown(
    private val stampFormat: StampFormat = StampFormat.ISO,
    private val zone: ZoneId = ZoneId.systemDefault(),
    private val noteTitle: (NoteLinkTarget) -> String? = { null },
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

    private fun arrow(d: String) = when (d) { "up" -> "↑"; "left" -> "←"; "right" -> "→"; "both" -> "↕"; else -> "↓" }

    private fun linkTitle(link: JsonObject) = Links.displayTitle(link.str("title") ?: "", link.str("url") ?: "", noteTitle)

    fun export(note: Note): String {
        val s = Styled.of(note)
        // The structure, from the core, before anything moves: numbered items' numbers and quotes' nesting go into their
        // lines' styles for `listMarkers`, and lines in code blocks have none.
        val core = note.coreNote()
        try {
            for (item in core.numbering(NumberedLists.coreDefaults, emptyList())) {
                val at = item.location.toInt()
                s.lineStyle(at)?.let { s.setLineStyle(at, it.with("number" to json(item.number.toInt()))) }
            }
            for (run in core.quoteRuns(0u, note.text.length.toUInt())) for (line in run.lines) {
                val at = line.paragraph.location.toInt()
                s.lineStyle(at)?.let { s.setLineStyle(at, it.with("quoteDepth" to json((line.indent - run.base).toInt() + 1), "quoteBase" to json(run.base.toInt()))) }
            }
            for (block in core.fencedBlocks()) for (start in Note.lineStarts(note.text)) {
                if (start >= block.location.toInt() && start < (block.location + block.length).toInt()) s.setLineStyle(start, null)
            }
        } finally { core.destroy() }
        // Tags are their text, `#name`, formatted as the character they're on.
        s.spellOut({ o -> if (o is Obj.Tag) "#" + (o.json.str("name") ?: "") else null })
        // Links to headings in this note go to them by their Markdown names.
        val headings by lazy { Headings.headings(note, ::stampText) }
        for ((loc, o) in s.objects()) {
            if (o !is Obj.Link) continue
            val target = NoteLinkTarget.parse(o.json.str("url") ?: "") ?: continue
            if (target.note != note.id.uppercase() || target.fragment == null) continue
            val heading = Headings.resolve(target.fragment, headings) ?: continue
            val title = (o.json.str("title") ?: "").let { if (it.isBlank()) heading.text else it }
            s.attrs[loc] = s.attrs[loc].copy(obj = Obj.Link(JsonObject(mapOf("url" to json("#" + heading.slug), "title" to json(title)))))
        }
        emphasize(s)
        // forOtherApps: checklists flattened, images removed, widgets, tables and stamps spelled out.
        s.spellOut({ o -> if (o is Obj.Check) (if (o.json.str("kind") == "done") "Done" else o.json.str("text") ?: "") else null })
        for ((loc, o) in s.objects().reversed()) {
            if (o !is Obj.Image) continue
            var len = 1
            if (loc + 1 < s.length && s.chars[loc + 1] == '\n' && (loc == 0 || s.chars[loc - 1] == '\n')) len = 2
            s.replace(loc, len, "")
        }
        s.spellOut({ o -> if (o is Obj.Widget) widgetText(o.json) else null })
        s.spellOut({ o -> if (o is Obj.Table) table(o.json) else null }, plain = true)
        s.spellOut({ o -> if (o is Obj.Stamp) stampText(o.json) else null })
        // Chips: their Markdown, or the bare address when a chip is all there is.
        val links = s.objects().filter { it.second is Obj.Link }
        val lone = links.size == 1 && s.length == 1
        s.spellOut({ o -> if (o is Obj.Link) (if (lone) o.json.str("url") ?: "" else "[${linkTitle(o.json)}](${o.json.str("url") ?: ""})") else null })
        var text = listMarkers(s)
        if (text.isNotEmpty() && !text.endsWith("\n")) text += "\n"
        return text
    }

    /** NoteDocument.markdownExport: each line's style as Markdown: list markers, heading marks, nested quotes as `> > `. */
    private fun listMarkers(s: Styled): String {
        val ns = s.chars
        val edits = ArrayList<Pair<Span, String>>()
        for (start in Note.lineStarts(ns)) {
            val style = s.lineStyle(start) ?: continue
            var tabs = start
            while (tabs < ns.length && ns[tabs] == '\t') tabs++
            val at = Span(tabs, 0)
            when (style.str("style")) {
                "heading" -> edits += at to "#".repeat((style.int("level") ?: 1).coerceIn(1, HeadingParser.MAX_LEVEL)) + " "
                "bullet" -> edits += at to "- "
                "checklist" -> edits += at to if (style.bool("checked") == true) "- [x] " else "- [ ] "
                "numbered" -> edits += at to "${maxOf(1, style.int("number") ?: 1)}. "
                // A quote within a quote is written `> > `, its tabs beyond the outer quote's going.
                "quote" -> {
                    val base = minOf(style.int("quoteBase") ?: (tabs - start), tabs - start)
                    edits += Span(start + base, tabs - start - base) to "> ".repeat(style.int("quoteDepth") ?: 1)
                }
            }
        }
        val out = StringBuilder(ns)
        for ((range, text) in edits.sortedBy { it.first.location }.reversed()) out.replace(range.location, range.end, text)
        return out.toString()
    }

    private val marks = listOf("==", "**", "*", "~~")
    private fun flags(a: Styled.Attr) = listOf(a.highlight != null, a.bold, a.italic, a.strike)

    /** Highlights, bold, italic and strikethrough as `==`, `**`, `*` and `~~`, line by line. */
    private fun emphasize(s: Styled) {
        val inserts = ArrayList<Pair<Int, String>>()
        for (para in paragraphs(s.chars)) {
            val p = LineParser.parse(s.chars, para)
            // After the tabs: the line's marker goes in front of its marks.
            inserts += emphasisMarks(s, p.start + p.indent, p.contentEnd)
        }
        for ((index, text) in inserts.reversed()) {
            val attr = (s.attrs.getOrNull(index) ?: Styled.Attr()).copy(obj = null)
            s.chars.insert(index, text)
            s.attrs.addAll(index, List(text.length) { attr })
        }
    }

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
        val cells = t.array("cells")?.map { r -> (r as? JsonArray)?.map { (it as? JsonPrimitive)?.content ?: "" } ?: emptyList() }
            ?.takeIf { it.isNotEmpty() && it[0].isNotEmpty() } ?: listOf(listOf(""))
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
}
