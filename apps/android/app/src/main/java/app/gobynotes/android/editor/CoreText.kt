package app.gobynotes.android.editor

import android.text.SpannableStringBuilder
import android.text.Spanned
import app.gobynotes.android.format.Obj
import app.gobynotes.android.format.Span
import app.gobynotes.android.format.json
import app.gobynotes.android.format.obj
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.jsonObject
import uniffi.goby_core.EditResult
import uniffi.goby_core.LineInfo

// The editor's text in the core's terms: its length, lines, objects and changes.

/** How long the core's text is: the view's, less the [NoteContent.TRAILER]. */
internal fun coreLength(e: CharSequence): Int {
    val n = e.length
    return if (n > 0 && e[n - 1] == NoteContent.TRAILER && NoteContent.lineStart(e, n - 1) == n - 1) n - 1 else n
}

/** The data of the line starting at `start`, as the core keeps it. */
internal fun lineInfo(e: Spanned, start: Int): LineInfo {
    val marks = e.getSpans(start, start, PlaceMark::class.java).filter { e.getSpanStart(it) == start }
    return LineInfo(NoteContent.style(e, start)?.json?.toString(), marks.firstOrNull { it.key == "anchors" }?.json?.toString(), marks.any { it.key == "collapsed" })
}

/** The data of every line from the one holding `range`'s start through the one holding its end. */
internal fun lineInfos(e: Spanned, range: Span): List<LineInfo> {
    val out = ArrayList<LineInfo>()
    var at = NoteContent.lineStart(e, range.location)
    while (true) {
        out += lineInfo(e, at)
        val next = NoteContent.lineEnd(e, at)
        if (next == at || e[next - 1] != '\n' || next > range.end) break
        at = next
    }
    return out
}

/** The view's text from `a` to `b` as a note, for the core: its characters, formatting and objects. */
internal fun fragment(e: Spanned, a: Int, b: Int): String = NoteContent.fragment(if (a == 0 && b == coreLength(e)) e else SpannableStringBuilder(e, a, b))

/** The object a list holds, as the view keeps it. */
internal fun obj(list: String, json: JsonObject): Obj? = when (list) {
    "links" -> Obj.Link(json); "images" -> Obj.Image(json); "widgets" -> Obj.Widget(json); "tables" -> Obj.Table(json)
    "stamps" -> Obj.Stamp(json); "checklist" -> Obj.Check(json); "tags" -> Obj.Tag(json); else -> null
}

internal fun listName(o: Obj) = when (o) {
    is Obj.Link -> "links"; is Obj.Image -> "images"; is Obj.Widget -> "widgets"; is Obj.Table -> "tables"
    is Obj.Stamp -> "stamps"; is Obj.Check -> "checklist"; is Obj.Tag -> "tags"
}

/** Where the objects of `list` an edit put in are once it's made. */
internal fun placed(result: EditResult, list: String): List<Int> {
    val out = ArrayList<Int>()
    for (c in result.changes) {
        val at = c.location.toInt(); val end = at + c.length.toInt(); val delta = c.text.length - c.length.toInt()
        val moved = out.mapNotNull { if (it >= end) it + delta else if (it >= at) null else it }
        out.clear(); out += moved
        for (o in c.objects) if (o.list == list) out += at + o.location.toInt()
    }
    return out
}

internal fun parsed(json: String?): JsonObject? = json?.let { Json.parseToJsonElement(it).jsonObject }
