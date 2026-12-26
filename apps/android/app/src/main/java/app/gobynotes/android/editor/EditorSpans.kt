package app.gobynotes.android.editor

import android.text.Editable
import android.text.SpannableStringBuilder
import android.text.Spanned
import app.gobynotes.android.format.Obj
import app.gobynotes.android.format.json
import app.gobynotes.android.format.obj
import app.gobynotes.android.format.with
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.jsonObject
import uniffi.goby_core.LineInfo
import uniffi.goby_core.TextChange

// The note's own spans in the editor's text (formatting, objects, lines' styles and marks): read, copied and set.

internal val FORMATS = listOf(BoldMark::class.java, ItalicMark::class.java, StrikeMark::class.java, HighlightMark::class.java)

/** One span per run of each kind of formatting, so typing doesn't pile them up. Left be when no two touch, as after
 * nearly every keystroke: changing them would lay the text under them out again. */
internal fun NoteEditText.consolidate(e: Editable) {
    fun separate(spans: Array<out Any>, same: (Any, Any) -> Boolean = { _, _ -> true }): Boolean {
        val sorted = spans.sortedBy { e.getSpanStart(it) }
        return sorted.zipWithNext().none { (a, b) -> e.getSpanStart(b) <= e.getSpanEnd(a) && (same(a, b) || e.getSpanStart(b) < e.getSpanEnd(a)) }
    }
    for (kind in listOf(BoldMark::class.java, ItalicMark::class.java, StrikeMark::class.java)) {
        val spans = e.getSpans(0, e.length, kind)
        if (spans.size < 2 || separate(spans)) continue
        val on = BooleanArray(e.length)
        for (s in spans) { for (i in e.getSpanStart(s) until e.getSpanEnd(s)) on[i] = true; e.removeSpan(s) }
        for ((a, b) in NoteContent.runsOf(on.size) { on[it] }) e.setSpan(kind.getDeclaredConstructor().newInstance(), a, b, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
    }
    val highlights = e.getSpans(0, e.length, HighlightMark::class.java)
    if (highlights.size > 1 && !separate(highlights) { a, b -> (a as HighlightMark).color == (b as HighlightMark).color }) {
        val colors = arrayOfNulls<String>(e.length)
        for (h in highlights) { for (i in e.getSpanStart(h) until e.getSpanEnd(h)) colors[i] = h.color; e.removeSpan(h) }
        for ((a, b, color) in NoteContent.valueRuns(colors.size) { colors[it] }) e.setSpan(HighlightMark(color, highlightColor(color)), a, b, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
    }
}

internal fun NoteEditText.removeFormat(kind: Class<*>, start: Int, end: Int) {
    val e = text ?: return
    for (s in e.getSpans(start, end, kind)) {
        val a = e.getSpanStart(s); val b = e.getSpanEnd(s)
        if (b <= start || a >= end) continue
        e.removeSpan(s)
        if (a < start) e.setSpan(copied(s), a, start, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
        if (b > end) e.setSpan(copied(s), end, b, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
    }
}

/** A copy of a character's own span, its formatting or its object; null for any other. */
internal fun NoteEditText.copied(span: Any): Any? = when (span) {
    is ObjectSpan -> objectSpan(span.obj)
    is BoldMark -> BoldMark()
    is ItalicMark -> ItalicMark()
    is StrikeMark -> StrikeMark()
    is HighlightMark -> HighlightMark(span.color, highlightColor(span.color))
    else -> null
}

/** The note's own spans from `a` to `b` (formatting, objects, lines' styles and marks), copied, over its text. */
internal fun NoteEditText.noteSpans(s: Spanned, a: Int, b: Int): SpannableStringBuilder {
    val copy = SpannableStringBuilder(s.subSequence(a, b).toString())
    for (span in s.getSpans(a, b, Any::class.java)) {
        val kept = if (span is LineStyleMark || span is PlaceMark) span else copied(span) ?: continue
        val x = maxOf(s.getSpanStart(span), a) - a
        val y = minOf(s.getSpanEnd(span), b) - a
        if (span is PlaceMark) { if (x < b - a) copy.setSpan(kept, x, x, Spanned.SPAN_MARK_MARK); continue }
        if (y <= x) continue
        copy.setSpan(kept, x, y, if (span is LineStyleMark) Spanned.SPAN_INCLUSIVE_EXCLUSIVE else Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
    }
    return copy
}

/** What the keyboard is about to change: the characters it replaces, the selection, and the note's spans over the
 * lines it touches, from `from` to `to`, for taking its edit back. */
internal class Keyed(val old: String, val selStart: Int, val selEnd: Int, val spans: SpannableStringBuilder, val from: Int, val to: Int)

/** Gives `n` characters the keyboard sent again, from `offset` in what it replaced (now at `start`), the formatting
 * and objects they had. */
internal fun NoteEditText.copySpans(k: Keyed, start: Int, count: Int, offset: Int, n: Int) {
    val e = text ?: return
    if (n <= 0) return
    val from = start - k.from + offset
    val to = start + (if (offset == 0) 0 else count - (k.old.length - offset))
    for (kind in FORMATS) removeFormat(kind, to, to + n)
    for (o in e.getSpans(to, to + n, ObjectSpan::class.java)) if (e.getSpanStart(o) in to until to + n) e.removeSpan(o)
    val s = k.spans
    for (span in s.getSpans(from, from + n, Any::class.java)) {
        val x = maxOf(s.getSpanStart(span), from); val y = minOf(s.getSpanEnd(span), from + n)
        if (y <= x) continue
        e.setSpan(copied(span) ?: continue, to + x - from, to + y - from, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
    }
}

/** Takes the keyboard's edit back: the lines it touched as they were, with their spans. */
internal fun NoteEditText.takeBack(e: Editable, k: Keyed, start: Int, count: Int) {
    val end = k.to + count - k.old.length
    for (span in e.getSpans(k.from, end, Any::class.java)) {
        val a = e.getSpanStart(span); val b = e.getSpanEnd(span)
        when (span) {
            is LineStyleMark -> if (a < end && b > k.from || a == k.from) e.removeSpan(span)
            is PlaceMark -> if (a in k.from until end) e.removeSpan(span)
            is ObjectSpan, is BoldMark, is ItalicMark, is StrikeMark, is HighlightMark -> if (a >= k.from && b <= end) e.removeSpan(span)
        }
    }
    e.replace(k.from, end, k.spans)
    NoteContent.tidyTrailer(e)
}

/** A span for an object, ready to draw: Android measures its line as soon as it's in the text. */
internal fun NoteEditText.objectSpan(o: Obj) = ObjectSpan(o).also { it.renderer = renderer }

/** Gives the change's text, at `at` in the view, exactly its formatting and objects. */
internal fun NoteEditText.give(e: Editable, at: Int, c: TextChange) {
    val end = at + c.text.length
    if (end <= at) return
    for (kind in FORMATS) removeFormat(kind, at, end)
    for (o in e.getSpans(at, end, ObjectSpan::class.java)) if (e.getSpanStart(o) in at until end) e.removeSpan(o)
    val flags = Spanned.SPAN_EXCLUSIVE_EXCLUSIVE
    for (m in c.marks) {
        val a = at + m.location.toInt(); val b = a + m.length.toInt()
        when {
            m.kind == "bold" -> e.setSpan(BoldMark(), a, b, flags)
            m.kind == "italic" -> e.setSpan(ItalicMark(), a, b, flags)
            m.kind == "strikethrough" -> e.setSpan(StrikeMark(), a, b, flags)
            m.kind.startsWith("highlight-") -> m.kind.removePrefix("highlight-").let { e.setSpan(HighlightMark(it, highlightColor(it)), a, b, flags) }
        }
    }
    for (o in c.objects) {
        val obj = obj(o.list, Json.parseToJsonElement(o.json).jsonObject) ?: continue
        val a = at + o.location.toInt()
        e.setSpan(objectSpan(obj), a, a + 1, flags)
    }
}

/** Gives the lines from the one holding `at` through the one holding `end` their data, in order. */
internal fun NoteEditText.giveLines(e: Editable, at: Int, end: Int, lines: List<LineInfo>) {
    var start = NoteContent.lineStart(e, at)
    for (m in e.getSpans(start, end, PlaceMark::class.java)) if (e.getSpanStart(m) in start..end) e.removeSpan(m)
    // Every style there goes, the empty ones of lines the change took away (left at its start) too.
    for (m in e.getSpans(start, end, LineStyleMark::class.java)) if (e.getSpanStart(m) in start..end) e.removeSpan(m)
    for ((k, line) in lines.withIndex()) {
        if (k > 0) {
            val next = NoteContent.lineEnd(e, start)
            if (next == start || e[next - 1] != '\n') break
            start = next
        }
        NoteContent.setStyle(e, start, parsed(line.style), trailer = true)
        parsed(line.anchor)?.let { e.setSpan(PlaceMark("anchors", it), start, start, Spanned.SPAN_MARK_MARK) }
        if (line.folded) e.setSpan(PlaceMark("collapsed", JsonObject(emptyMap())), start, start, Spanned.SPAN_MARK_MARK)
    }
}
