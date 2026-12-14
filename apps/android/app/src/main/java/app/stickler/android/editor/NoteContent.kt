package app.stickler.android.editor

import android.graphics.Typeface
import android.text.Editable
import android.text.Selection
import android.text.Spannable
import android.text.SpannableStringBuilder
import android.text.Spanned
import android.text.style.BackgroundColorSpan
import android.text.style.StrikethroughSpan
import android.text.style.StyleSpan
import app.stickler.android.format.CodeParser
import app.stickler.android.format.LineParser
import app.stickler.android.format.LineSource
import app.stickler.android.format.Marker
import app.stickler.android.format.Note
import app.stickler.android.format.StoredStyle
import app.stickler.android.format.StyledLines
import app.stickler.android.format.Obj
import app.stickler.android.format.Styled
import app.stickler.android.format.int
import app.stickler.android.format.HeadingParser
import app.stickler.android.format.obj
import app.stickler.android.format.objects
import app.stickler.android.format.json
import app.stickler.android.format.paragraphRange
import app.stickler.android.format.str
import app.stickler.android.format.with
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject

// The note's own data in the editor's text, as spans. Everything else the editor adds is
// display-only (see Styler) and never saved.

/** User formatting: saved as `bold`, `italic`, `strikethrough` and `highlights`. */
class BoldMark : StyleSpan(Typeface.BOLD)
class ItalicMark : StyleSpan(Typeface.ITALIC)
class StrikeMark : StrikethroughSpan()
class HighlightMark(val color: String, argb: Int) : BackgroundColorSpan(argb)

/** A line start that the note records (an anchor or a folded line). */
class PlaceMark(val key: String, val json: JsonObject)

/**
 * A line's style, when it isn't body text: its `styles` entry without `line` (format/NoteFormat.md, "Lines"), so keys this
 * version doesn't know are kept. Set over the whole line, its line break included, and read from where the line starts.
 */
class LineStyleMark(val json: JsonObject) {
    val stored: StoredStyle get() = Note.storedStyle(json)
    val style: String? get() = json.str("style")
}

/** The editor's text: its lines' styles are [LineStyleMark]s, which the parsers read ([LineSource]). */
class NoteText(source: CharSequence) : SpannableStringBuilder(source), LineSource {
    override fun storedStyle(paragraphStart: Int): StoredStyle = NoteContent.style(this, paragraphStart)?.stored ?: StoredStyle()
}

object NoteContent {
    /**
     * The one character the editor's text has that the note's doesn't: the content of an empty last line with a style, at
     * the very end, since Android lays out an empty last line without its paragraph's spans (`Layout.getParagraphSpans`),
     * so it couldn't draw its marker or make room for it. Never saved.
     */
    const val TRAILER = '\u200B'

    /** Where the line holding `i` starts (lines end at `\n` only, as in the format). */
    fun lineStart(s: CharSequence, i: Int): Int {
        var k = i.coerceIn(0, s.length)
        while (k > 0 && s[k - 1] != '\n') k--
        return k
    }

    /** Where the line starting at `start` ends, its `\n` included. */
    fun lineEnd(s: CharSequence, start: Int): Int {
        var k = start
        while (k < s.length && s[k] != '\n') k++
        return if (k < s.length) k + 1 else k
    }

    /** The style of the line starting at `start`, or null for body text. */
    fun style(s: Spanned, start: Int): LineStyleMark? =
        s.getSpans(start, start, LineStyleMark::class.java).firstOrNull { s.getSpanStart(it) == start }

    /**
     * Gives the line starting at `start` the style `json` (null or `body`: body text), over the whole line. An empty last
     * line can only hold one with the [TRAILER], put there when `trailer`; otherwise it stays body text.
     */
    fun setStyle(s: Editable, start: Int, json: JsonObject?, trailer: Boolean = false) {
        val end = lineEnd(s, start)
        for (m in s.getSpans(start, end, LineStyleMark::class.java)) if (s.getSpanStart(m) < end && s.getSpanEnd(m) > start) s.removeSpan(m)
        if (json == null || json.str("style") == "body") return
        if (end == start) {
            if (!trailer || start != s.length) return
            // A caret at the end stays in front of it, where what's typed goes.
            val (a, b) = Selection.getSelectionStart(s) to Selection.getSelectionEnd(s)
            s.append(TRAILER)
            if (a >= 0) Selection.setSelection(s, minOf(a, start), minOf(b, start))
        }
        s.setSpan(LineStyleMark(JsonObject(json - "line")), start, lineEnd(s, start), FLAGS)
    }

    /** Text inserted at a line's start (a tab, or a heading typed over) is the line's, so takes its style. */
    private const val FLAGS = Spanned.SPAN_INCLUSIVE_EXCLUSIVE

    /**
     * Keeps every style over exactly its line, after an edit: one that ended up empty goes; one that starts after a line's
     * tabs (tabs put in front of it) moves to the line's start; one that starts later in a line (a line joined to the one
     * above, which keeps its own) goes; a line with two keeps the one at its start.
     */
    fun tidyStyles(s: Editable) {
        val marks = s.getSpans(0, s.length, LineStyleMark::class.java).sortedBy { s.getSpanStart(it) }
        val seen = HashSet<Int>()
        // Ones already at their line's start first, so they win over ones moved there.
        for (m in marks.sortedBy { if (lineStart(s, s.getSpanStart(it)) == s.getSpanStart(it)) 0 else 1 }) {
            val at = s.getSpanStart(m)
            val start = lineStart(s, at)
            val onlyTabs = (start until at).all { s[it] == '\t' }
            val end = lineEnd(s, start)
            val empty = s.getSpanEnd(m) <= at
            s.removeSpan(m)
            if (empty || !onlyTabs || end == start || !seen.add(start)) continue
            s.setSpan(m, start, end, FLAGS)
        }
    }

    /** The text with its lines' styles, read once: quicker to parse than asking the spans each time. */
    fun lines(s: Spanned): StyledLines {
        val plain = s.toString()
        val styles = HashMap<Int, StoredStyle>()
        for (m in s.getSpans(0, s.length, LineStyleMark::class.java)) styles.putIfAbsent(s.getSpanStart(m), m.stored)
        return StyledLines(plain, styles)
    }

    /** A line style's entry for a marker (formatVersion 1's characters), or a heading's level. */
    fun styleFor(marker: Marker?, heading: Int = 0): JsonObject? = when {
        marker == Marker.BULLET -> JsonObject(mapOf("style" to json("bullet")))
        marker == Marker.UNCHECKED || marker == Marker.CHECKED -> JsonObject(mapOf("style" to json("checklist"), "checked" to json(marker == Marker.CHECKED)))
        marker == Marker.QUOTE -> JsonObject(mapOf("style" to json("quote")))
        marker == Marker.NUMBERED -> JsonObject(mapOf("style" to json("numbered")))
        heading > 0 -> JsonObject(mapOf("style" to json("heading"), "level" to json(heading)))
        else -> null
    }

    /** Puts the [TRAILER] at the end where the last line is empty and has a style, and takes it away where it isn't. */
    fun tidyTrailer(s: Editable) {
        val start = lineStart(s, s.length)
        val has = s.length > start && s[s.length - 1] == TRAILER && s.length - 1 == start
        val styled = style(s, start) != null
        if (has && !styled) s.delete(s.length - 1, s.length)
        else if (!has && styled && s.length > start && s[s.length - 1] == TRAILER) {
            // Typed before it: the line has text of its own now.
            val mark = style(s, start)!!
            s.delete(s.length - 1, s.length)
            if (s.length > start) s.setSpan(mark, start, s.length, FLAGS)
        }
    }

    /** The note's text with its formatting, objects and line styles as spans. */
    fun editable(note: Note, highlightColor: (String) -> Int): SpannableStringBuilder {
        val s = NoteText(note.text)
        val starts = Note.lineStarts(note.text)
        fun set(span: Any, start: Int, end: Int, flags: Int = Spanned.SPAN_EXCLUSIVE_EXCLUSIVE) {
            val a = start.coerceIn(0, s.length)
            val b = end.coerceIn(a, s.length)
            if (b > a || flags == Spanned.SPAN_MARK_MARK) s.setSpan(span, a, b, flags)
        }
        note.bold.forEach { set(BoldMark(), it.location, it.end) }
        note.italic.forEach { set(ItalicMark(), it.location, it.end) }
        note.strikethrough.forEach { set(StrikeMark(), it.location, it.end) }
        note.highlights.forEach { set(HighlightMark(it.color, highlightColor(it.color)), it.location, it.location + it.length) }
        // Each object goes on its U+FFFC, if it's still there; the last one for a character wins, as on the Mac.
        val styled = Styled.of(note)
        for ((loc, obj) in styled.objects()) set(ObjectSpan(obj), loc, loc + 1)
        for (anchor in note.anchors) starts.getOrNull(anchor.int("line") ?: -1)?.let { set(PlaceMark("anchors", JsonObject(anchor - "line")), it, it, Spanned.SPAN_MARK_MARK) }
        for (k in note.collapsed) starts.getOrNull(k)?.let { set(PlaceMark("collapsed", JsonObject(emptyMap())), it, it, Spanned.SPAN_MARK_MARK) }
        // A line in a code block has no style (format/NoteFormat.md, "Lines"); one there is kept, and shown as body text.
        for (style in note.styles) starts.getOrNull(style.int("line") ?: -1)?.let { setStyle(s, it, style, trailer = true) }
        return s
    }

    /** `base` with its content taken from the editor's text. Keys the editor doesn't touch stay as they were. */
    fun note(base: Note, s: Spanned): Note {
        var text = s.toString()
        if (text.isNotEmpty() && text.last() == TRAILER && lineStart(text, text.length - 1) == text.length - 1 && style(s, text.length - 1) != null)
            text = text.dropLast(1)
        val starts = Note.lineStarts(text)
        val lineOf = starts.withIndex().associate { (k, start) -> start to k }
        fun runs(spans: Array<out Any>): JsonArray {
            val on = BooleanArray(text.length)
            for (span in spans) for (i in s.getSpanStart(span) until minOf(s.getSpanEnd(span), text.length)) on[i] = true
            return JsonArray(runsOf(on.size) { on[it] }.map { (a, b) -> JsonArray(listOf(json(a), json(b - a))) })
        }
        val colors = arrayOfNulls<String>(text.length)
        for (h in s.getSpans(0, s.length, HighlightMark::class.java)) for (i in s.getSpanStart(h) until minOf(s.getSpanEnd(h), text.length)) colors[i] = h.color
        val highlights = ArrayList<JsonElement>()
        var i = 0
        while (i < colors.size) {
            val c = colors[i]
            if (c == null) { i++; continue }
            var j = i
            while (j < colors.size && colors[j] == c) j++
            highlights.add(JsonArray(listOf(json(i), json(j - i), json(c))))
            i = j
        }
        val objects = s.getSpans(0, s.length, ObjectSpan::class.java)
            .filter { s.getSpanEnd(it) - s.getSpanStart(it) == 1 && s.getSpanStart(it) < text.length && text[s.getSpanStart(it)] == '\uFFFC' }
            .sortedBy { s.getSpanStart(it) }
        fun objectsOf(kind: Class<out Obj>) = objects.filter { kind.isInstance(it.obj) }
            .map { it.obj.json.with("location" to json(s.getSpanStart(it))) }
        fun line(at: Int) = lineOf.getValue(lineStart(text, at))
        val marks = s.getSpans(0, s.length, PlaceMark::class.java).sortedBy { s.getSpanStart(it) }
        val anchorIds = HashSet<String>()
        val anchors = marks.filter { it.key == "anchors" && anchorIds.add(it.json.str("id") ?: "") }
            .map { JsonObject(it.json - "location" + ("line" to json(line(s.getSpanStart(it))))) }.sortedBy { it.int("line") }
        val collapsed = marks.filter { it.key == "collapsed" }.map { line(s.getSpanStart(it)) }.distinct().sorted()
        val styles = s.getSpans(0, s.length, LineStyleMark::class.java)
            .mapNotNull { m -> lineOf[s.getSpanStart(m)]?.let { k -> k to m } }.sortedBy { it.first }.distinctBy { it.first }
            .map { (k, m) -> JsonObject(mapOf("line" to json(k)) + m.json) }
        return base.with(
            "formatVersion" to json(Note.FORMAT_VERSION),
            "text" to json(text),
            "bold" to runs(s.getSpans(0, s.length, BoldMark::class.java)),
            "italic" to runs(s.getSpans(0, s.length, ItalicMark::class.java)),
            "strikethrough" to runs(s.getSpans(0, s.length, StrikeMark::class.java)),
            "highlights" to JsonArray(highlights),
            "links" to JsonArray(objectsOf(Obj.Link::class.java)),
            "images" to JsonArray(objectsOf(Obj.Image::class.java)),
            "widgets" to JsonArray(objectsOf(Obj.Widget::class.java)),
            "tables" to JsonArray(objectsOf(Obj.Table::class.java)),
            "stamps" to JsonArray(objectsOf(Obj.Stamp::class.java)),
            "checklist" to JsonArray(objectsOf(Obj.Check::class.java)),
            "tags" to JsonArray(objectsOf(Obj.Tag::class.java)),
            "styles" to JsonArray(styles),
            "anchors" to JsonArray(anchors),
            "collapsed" to JsonArray(collapsed.map { json(it) }),
        )
    }

    /** Styled text (pasted, say) as the editor's spans. */
    fun spannable(styled: Styled, highlightColor: (String) -> Int): SpannableStringBuilder {
        val s = SpannableStringBuilder(styled.toString())
        val flags = Spanned.SPAN_EXCLUSIVE_EXCLUSIVE
        for ((a, b) in runsOf(styled.length) { styled.attrs[it].bold }) s.setSpan(BoldMark(), a, b, flags)
        for ((a, b) in runsOf(styled.length) { styled.attrs[it].italic }) s.setSpan(ItalicMark(), a, b, flags)
        for ((a, b) in runsOf(styled.length) { styled.attrs[it].strike }) s.setSpan(StrikeMark(), a, b, flags)
        var i = 0
        while (i < styled.length) {
            val c = styled.attrs[i].highlight
            if (c == null) { i++; continue }
            var j = i
            while (j < styled.length && styled.attrs[j].highlight == c) j++
            s.setSpan(HighlightMark(c, highlightColor(c)), i, j, flags)
            i = j
        }
        for ((loc, obj) in styled.objects()) s.setSpan(ObjectSpan(obj), loc, loc + 1, flags)
        return lineStyled(s)
    }

    /**
     * `s` with each line's marker or heading marks (formatVersion 1's form, as pasted Markdown has them) taken out of its
     * text and made its style, as the Mac's `NoteDocument.styled`. A line that already has a style keeps it; code is left be.
     */
    fun lineStyled(s: SpannableStringBuilder): SpannableStringBuilder {
        val plain = s.toString()
        val code = CodeParser.fencedBlocks(plain)
        for (start in Note.lineStarts(plain).reversed()) {
            if (style(s, start) != null || code.any { start >= it.location && start < it.end }) continue
            val p = LineParser.parse(plain, paragraphRange(plain, start))
            val cut = p.markerRange ?: HeadingParser.marksRange(plain, p) ?: continue
            var style = styleFor(p.marker, p.heading) ?: continue
            if (p.marker == Marker.NUMBERED) {
                // The options its `numlist` widget held, and any keys of it this version doesn't know.
                val w = s.getSpans(p.markerLocation, p.markerLocation + 1, ObjectSpan::class.java).firstOrNull()?.obj?.json
                w?.obj("numlist")?.let { style = JsonObject(style + it) }
                w?.let { for ((k, v) in it) if (k !in setOf("location", "kind", "direction", "numlist") && k !in style) style = JsonObject(style + (k to v)) }
            }
            s.getSpans(cut.location, cut.end, ObjectSpan::class.java).forEach(s::removeSpan)
            s.delete(cut.location, cut.end)
            setStyle(s, start, style)
        }
        return s
    }

    /** The runs of indexes where `on` holds, as [start, end) pairs. */
    fun runsOf(count: Int, on: (Int) -> Boolean): List<Pair<Int, Int>> {
        val out = ArrayList<Pair<Int, Int>>()
        var i = 0
        while (i < count) {
            if (!on(i)) { i++; continue }
            var j = i
            while (j < count && on(j)) j++
            out += i to j
            i = j
        }
        return out
    }

    /** Whether every character of [start, end) has a span of `kind` (for toggling formatting). */
    fun covered(s: Spannable, start: Int, end: Int, kind: Class<*>, match: (Any) -> Boolean = { true }): Boolean =
        (start until end).all { i -> s.getSpans(i, i + 1, kind).any { match(it) && s.getSpanStart(it) <= i && s.getSpanEnd(it) > i } }
}
