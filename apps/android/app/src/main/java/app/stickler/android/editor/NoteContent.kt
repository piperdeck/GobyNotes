package app.stickler.android.editor

import android.graphics.Typeface
import android.text.Spannable
import android.text.SpannableStringBuilder
import android.text.Spanned
import android.text.style.BackgroundColorSpan
import android.text.style.StrikethroughSpan
import android.text.style.StyleSpan
import app.stickler.android.format.FormatV2
import app.stickler.android.format.Note
import app.stickler.android.format.Obj
import app.stickler.android.format.Styled
import app.stickler.android.format.int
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

/** A paragraph start that the note records (an anchor, a checklist item or a folded paragraph). */
class PlaceMark(val key: String, val json: JsonObject)

object NoteContent {
    /** The note's text with its formatting and objects as spans. */
    fun editable(note: Note, highlightColor: (String) -> Int): SpannableStringBuilder {
        val s = SpannableStringBuilder(note.text)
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
        for (mark in note.checklist) {
            val loc = mark.int("location") ?: continue
            if (mark.str("kind") == "item" && mark.str("id") != null && loc in 0..s.length && paragraphRange(s, loc).location == loc)
                set(PlaceMark("checklist", mark), loc, loc, Spanned.SPAN_MARK_MARK)
        }
        for (anchor in note.anchors) anchor.int("location")?.takeIf { it in 0..s.length }?.let { set(PlaceMark("anchors", anchor), it, it, Spanned.SPAN_MARK_MARK) }
        for (loc in note.collapsed) if (loc in 0..s.length) set(PlaceMark("collapsed", JsonObject(emptyMap())), loc, loc, Spanned.SPAN_MARK_MARK)
        for (data in note.json.objects(FormatV2.LINE_DATA)) data.int("location")?.takeIf { it in 0..s.length }?.let {
            set(PlaceMark(FormatV2.LINE_DATA, data), it, it, Spanned.SPAN_MARK_MARK)
        }
        return s
    }

    /** `base` with its content taken from the editor's text. Keys the editor doesn't touch stay as they were. */
    fun note(base: Note, s: Spanned): Note {
        val text = s.toString()
        fun runs(spans: Array<out Any>): JsonArray {
            val on = BooleanArray(text.length)
            for (span in spans) for (i in s.getSpanStart(span) until s.getSpanEnd(span)) on[i] = true
            return JsonArray(runsOf(on.size) { on[it] }.map { (a, b) -> JsonArray(listOf(json(a), json(b - a))) })
        }
        val colors = arrayOfNulls<String>(text.length)
        for (h in s.getSpans(0, s.length, HighlightMark::class.java)) for (i in s.getSpanStart(h) until s.getSpanEnd(h)) colors[i] = h.color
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
            .filter { s.getSpanEnd(it) - s.getSpanStart(it) == 1 && text[s.getSpanStart(it)] == '\uFFFC' }
            .sortedBy { s.getSpanStart(it) }
        fun objectsOf(kind: Class<out Obj>) = objects.filter { kind.isInstance(it.obj) }
            .map { it.obj.json.with("location" to json(s.getSpanStart(it))) }
        val marks = s.getSpans(0, s.length, PlaceMark::class.java).sortedBy { s.getSpanStart(it) }
        val items = marks.filter { it.key == "checklist" }.map { it.json.with("location" to json(paragraphRange(text, s.getSpanStart(it)).location)) }
        val checklist = (objectsOf(Obj.Check::class.java) + items).sortedBy { it.int("location") }
        val anchorIds = HashSet<String>()
        val anchors = marks.filter { it.key == "anchors" && anchorIds.add(it.json.str("id") ?: "") }
            .map { it.json.with("location" to json(paragraphRange(text, s.getSpanStart(it)).location)) }
        val collapsed = marks.filter { it.key == "collapsed" }.map { paragraphRange(text, s.getSpanStart(it)).location }.distinct().sorted()
        val lineData = marks.filter { it.key == FormatV2.LINE_DATA }
            .map { it.json.with("location" to json(paragraphRange(text, s.getSpanStart(it)).location)) }
        return base.with(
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
            "checklist" to JsonArray(checklist),
            "anchors" to JsonArray(anchors),
            "collapsed" to JsonArray(collapsed.map { json(it) }),
            FormatV2.LINE_DATA to JsonArray(lineData).takeIf { lineData.isNotEmpty() },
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
