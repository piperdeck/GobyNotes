package app.gobynotes.android.editor

import android.graphics.Typeface
import android.text.Editable
import android.text.Selection
import android.text.Spannable
import android.text.SpannableStringBuilder
import android.text.Spanned
import android.text.SpanWatcher
import android.text.TextWatcher
import android.text.style.BackgroundColorSpan
import android.text.style.StrikethroughSpan
import android.text.style.StyleSpan
import app.gobynotes.android.format.LineParser
import app.gobynotes.android.format.LineSource
import app.gobynotes.android.format.Marker
import app.gobynotes.android.format.Note
import app.gobynotes.android.format.StoredStyle
import app.gobynotes.android.format.StyledLines
import app.gobynotes.android.format.NumberedLists
import app.gobynotes.android.format.Span
import app.gobynotes.android.format.bool
import app.gobynotes.android.format.isNewline
import uniffi.goby_core.NumberingOptions
import uniffi.goby_core.OpenNote
import uniffi.goby_core.ParagraphStyle
import uniffi.goby_core.writeNoteFile
import app.gobynotes.android.format.Obj
import app.gobynotes.android.format.Styled
import app.gobynotes.android.format.int
import app.gobynotes.android.format.HeadingParser
import app.gobynotes.android.format.obj
import app.gobynotes.android.format.objects
import app.gobynotes.android.format.json
import app.gobynotes.android.format.paragraphRange
import app.gobynotes.android.format.str
import app.gobynotes.android.format.with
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

/**
 * The editor's text: its lines' styles are [LineStyleMark]s, which the parsers read ([LineSource]). It keeps the range
 * whose paragraphs' styles, objects or text changed since the editor last told the core ([changed]), as the Mac's
 * `NSTextStorage.editedRange`.
 */
class NoteText(source: CharSequence) : SpannableStringBuilder(source), LineSource {
    override fun storedStyle(paragraphStart: Int): StoredStyle = NoteContent.style(this, paragraphStart)?.stored ?: StoredStyle()

    /** What changed since the core was last told ([changed]), and since the text was last styled ([restyled]). */
    private val forCore = Changed()
    private val forStyle = Changed()

    /** The range changed since the last call, cleared, or null when nothing has. */
    fun changed(): Span? = forCore.take(length)
    /** The range changed since the last call to this, cleared, or null when nothing has. */
    fun restyled(): Span? = forStyle.take(length)

    private fun change(a: Int, b: Int) { forCore.add(a, b); forStyle.add(a, b) }

    /** A range of the text that changed, moved along by the edits after it. */
    private class Changed {
        var start = -1
        var end = -1
        fun add(a: Int, b: Int) { if (start < 0) { start = a; end = b } else { start = minOf(start, a); end = maxOf(end, b) } }
        fun take(length: Int): Span? {
            if (start < 0) return null
            val a = start.coerceIn(0, length)
            return Span(a, end.coerceIn(a, length) - a).also { start = -1 }
        }
        /** The text from `start` to `end` was replaced by `inserted` characters. */
        fun replaced(from: Int, to: Int, inserted: Int) {
            if (start < 0) return
            val delta = inserted - (to - from)
            if (start >= to) start += delta else if (start > from) start = from
            if (end >= to) end += delta else if (end > from) end = from + inserted
        }
    }

    override fun replace(start: Int, end: Int, tb: CharSequence?, tbstart: Int, tbend: Int): SpannableStringBuilder {
        val inserted = tbend - tbstart
        // What changed before moves along with the text.
        forCore.replaced(start, end, inserted)
        forStyle.replaced(start, end, inserted)
        change(start, start + inserted)
        // Watchers' own edits (the editor's, after the keyboard's) happen inside this one.
        val outer = moving
        moving = intArrayOf(end, inserted - (end - start))
        try { return super.replace(start, end, tb, tbstart, tbend) } finally { moving = outer }
    }

    override fun setSpan(what: Any?, start: Int, end: Int, flags: Int) {
        super.setSpan(layoutWatcher(what), start, end, flags)
        if (what is LineStyleMark || what is ObjectSpan) change(start, end)
    }

    override fun removeSpan(what: Any?) {
        if (what is LineStyleMark || what is ObjectSpan) getSpanStart(what).takeIf { it >= 0 }?.let { change(it, getSpanEnd(what)) }
        super.removeSpan(if (what is SpanWatcher) watchers.remove(what) ?: what else what)
    }

    // MARK: The layout's watcher

    /** The edit being made: where the text it replaced ended, and how much longer it made the text. */
    private var moving: IntArray? = null
    /** The layout's watchers, by the stand-ins set in their place ([layoutWatcher]). */
    private val watchers = java.util.IdentityHashMap<Any, LayoutWatcher>()

    /**
     * `what`, unless it's a `DynamicLayout`'s watcher, which gets a stand-in that passes on all it's told but the moves of
     * spans wholly after an edit, which Android reports for every one of them. The layout lays out again the text under
     * each one that can change the layout (every size, typeface and replacement span, and [LineMarker]), twice, and
     * the text under them hasn't changed: the layout moves its lines along with the edit itself. Those were most of a
     * keystroke's time in the middle of a long note.
     */
    private fun layoutWatcher(what: Any?): Any? {
        if (what !is SpanWatcher || what !is TextWatcher || what is LayoutWatcher || what.javaClass.name != "android.text.DynamicLayout\$ChangeWatcher") return what
        return watchers.getOrPut(what) { LayoutWatcher(what) }
    }

    private inner class LayoutWatcher(val watcher: Any) : TextWatcher, SpanWatcher {
        private val text = watcher as TextWatcher
        private val spans = watcher as SpanWatcher
        override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) = text.beforeTextChanged(s, start, count, after)
        override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) = text.onTextChanged(s, start, before, count)
        override fun afterTextChanged(s: Editable?) = text.afterTextChanged(s)
        override fun onSpanAdded(s: Spannable?, what: Any?, start: Int, end: Int) = spans.onSpanAdded(s, what, start, end)
        override fun onSpanRemoved(s: Spannable?, what: Any?, start: Int, end: Int) = spans.onSpanRemoved(s, what, start, end)
        override fun onSpanChanged(s: Spannable?, what: Any?, ostart: Int, oend: Int, nstart: Int, nend: Int) {
            val m = moving
            if (m != null && ostart >= m[0] && nstart - ostart == m[1] && nend - oend == m[1]) return
            spans.onSpanChanged(s, what, ostart, oend, nstart, nend)
        }
    }

    // The layout asks for its own watchers (to take an old layout's away): it's given them, not their stand-ins.
    override fun getSpanStart(what: Any?): Int = super.getSpanStart(if (what is SpanWatcher) watchers[what] ?: what else what)
    override fun getSpanEnd(what: Any?): Int = super.getSpanEnd(if (what is SpanWatcher) watchers[what] ?: what else what)
    override fun getSpanFlags(what: Any?): Int = super.getSpanFlags(if (what is SpanWatcher) watchers[what] ?: what else what)

    override fun <T : Any?> getSpans(queryStart: Int, queryEnd: Int, kind: Class<T>?): Array<T> {
        val found = super.getSpans(queryStart, queryEnd, kind)
        // Only a query for the layout's watcher's own class (which the stand-in isn't) needs it added.
        val watcher = watchers.keys.firstOrNull() ?: return found
        if (kind == null || !kind.isInstance(watcher) || kind.isAssignableFrom(LayoutWatcher::class.java)) return found
        val own = super.getSpans(queryStart, queryEnd, LayoutWatcher::class.java).map { it.watcher }
        @Suppress("UNCHECKED_CAST")
        val out = java.lang.reflect.Array.newInstance(kind, found.size + own.size) as Array<T>
        found.copyInto(out)
        own.forEachIndexed { i, w -> out[found.size + i] = kind.cast(w) }
        return out
    }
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
        val marks = s.getSpans(0, s.length, LineStyleMark::class.java)
        // Most are right already, and are left be: changing a span costs the layout and the core's mirror a reflow.
        val seen = HashSet<Int>()
        val wrong = ArrayList<LineStyleMark>()
        for (m in marks) {
            val at = s.getSpanStart(m)
            if (at == lineStart(s, at) && s.getSpanEnd(m) == lineEnd(s, at) && s.getSpanEnd(m) > at && seen.add(at)) continue
            wrong += m
        }
        // Ones at their line's start win over ones moved there.
        for (m in wrong.sortedBy { if (lineStart(s, s.getSpanStart(it)) == s.getSpanStart(it)) 0 else 1 }) {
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

    // MARK: The core's open note (core/src/open_note.rs)

    /** The default format of each of the first three indents' numbered items. */
    val numberDefaults get() = NumberedLists.coreDefaults

    /**
     * The paragraph `para` as the core keeps it: its style (one this version doesn't know goes as it is, and is body
     * text there too), whether it's a Done header, a numbered item's options, and whether it holds an `:end` widget.
     * Text without styles of its own (formatVersion 1's form) has the style its marker or heading marks spell.
     */
    /** The styles of the paragraphs `range` touches, and of the one starting just past it (which a line break at a
     * paragraph's end splits off). Each paragraph's style is as the core keeps it: its style (one this version doesn't
     * know goes as it is, and is body text there too), whether it's a Done header, a numbered item's options, and
     * whether it holds an `:end` widget. Text without styles of its own (formatVersion 1's form) has the style its
     * marker or heading marks spell. */
    fun paragraphStyles(s: Spanned, range: Span): List<ParagraphStyle> {
        val start = range.location.coerceIn(0, s.length)
        val reach = minOf(range.end + 1, s.length)
        val from = paragraphRange(s, start).location
        val to = if (reach >= s.length) s.length else paragraphRange(s, reach).end
        // The spans looked up once for them all, rather than for each paragraph: the whole note's, on loading it.
        val marks = HashMap<Int, LineStyleMark>()
        for (m in s.getSpans(from, to, LineStyleMark::class.java)) marks.putIfAbsent(s.getSpanStart(m), m)
        val objects = s.getSpans(from, to, ObjectSpan::class.java).map { s.getSpanStart(it) to it.obj }.sortedBy { it.first }
        var next = 0
        val lines: CharSequence = if (s is LineSource) StyledLines(s.toString(), marks.mapValues { it.value.stored }) else s
        fun style(para: Span): ParagraphStyle {
            val mark = marks[para.location]
            val p = LineParser.parse(lines, para)
            val (name, level) = when {
                mark != null -> (mark.style ?: "body") to (mark.json.int("level") ?: 0)
                s is LineSource -> "body" to 0
                else -> (styleFor(p.marker, p.heading)?.str("style") ?: "body") to p.heading
            }
            while (next < objects.size && objects[next].first < para.location) next++
            var k = next
            var done = false; var ends = false
            while (k < objects.size && objects[k].first < maxOf(para.end, para.location + 1)) {
                val (at, o) = objects[k++]
                if (p.marker == null && p.contentEnd - p.contentStart == 1 && at == p.contentStart && (o as? Obj.Check)?.json?.str("kind") == "done") done = true
                if ((o as? Obj.Widget)?.json?.str("kind") == "end") ends = true
            }
            val numbering = if (name == "numbered") NumberingOptions(mark?.json?.str("start") ?: "auto", mark?.json?.obj("format")?.let(NumberedLists::coreFormat)) else null
            return ParagraphStyle(para.location.toUInt(), name, level.coerceAtLeast(0).toUInt(), done, numbering, ends)
        }
        val out = ArrayList<ParagraphStyle>()
        var at = from
        while (at < reach) {
            val para = paragraphRange(s, at)
            out += style(para)
            if (para.end <= at) break
            at = para.end
        }
        // An empty last paragraph, which has no characters to be found by.
        if (reach >= s.length && (s.isEmpty() || isNewline(s[s.length - 1]))) out += style(Span(s.length, 0))
        return out
    }

    /** The note as the core sees it, made for `s`: the editor's text, or other text (pasted, say). */
    fun coreNote(s: Spanned): OpenNote = OpenNote(s.toString(), paragraphStyles(s, Span(0, s.length)))

    /** The text with its lines' styles, read once: quicker to parse than asking the spans each time. */
    fun lines(s: Spanned): StyledLines {
        val plain = s.toString()
        val styles = HashMap<Int, StoredStyle>()
        for (m in s.getSpans(0, s.length, LineStyleMark::class.java)) styles.putIfAbsent(s.getSpanStart(m), m.stored)
        return StyledLines(plain, styles)
    }

    /** A line style's entry for a marker, or a heading's level ([Note.styleFor]). */
    fun styleFor(marker: Marker?, heading: Int = 0): JsonObject? = Note.styleFor(marker, heading)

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
        for ((loc, obj) in Styled.objectsOf(note)) set(ObjectSpan(obj), loc, loc + 1)
        for (anchor in note.anchors) starts.getOrNull(anchor.int("line") ?: -1)?.let { set(PlaceMark("anchors", JsonObject(anchor - "line")), it, it, Spanned.SPAN_MARK_MARK) }
        for (k in note.collapsed) starts.getOrNull(k)?.let { set(PlaceMark("collapsed", JsonObject(emptyMap())), it, it, Spanned.SPAN_MARK_MARK) }
        // A line in a code block has no style (format/NoteFormat.md, "Lines"); one there is kept, and shown as body text.
        for (style in note.styles) starts.getOrNull(style.int("line") ?: -1)?.let { setStyle(s, it, style, trailer = true) }
        return s
    }

    /** `base` with its content taken from the editor's text. Keys the editor doesn't touch stay as they were. */
    fun note(base: Note, s: Spanned): Note = base.with(*content(s).toTypedArray())

    /** The editor's text as a note's file, for the core: its characters, formatting, objects and lines' data. Not
     * normalized here first, since the core reads it as a file. */
    fun fragment(s: Spanned): String = writeNoteFile(JsonObject(blank.json + content(s)).toString())
    private val blank by lazy { Note.new() }

    /** A note's content keys, from the editor's text. */
    private fun content(s: Spanned): List<Pair<String, JsonElement>> {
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
        return listOf(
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
        for (start in Note.lineStarts(s)) styled.lineStyle(start)?.let { setStyle(s, start, it) }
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
