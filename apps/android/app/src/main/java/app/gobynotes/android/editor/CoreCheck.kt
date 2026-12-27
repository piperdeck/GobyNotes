package app.gobynotes.android.editor

import app.gobynotes.android.format.Note
import app.gobynotes.android.format.Span

// Debug builds check that the view and the core hold the same note.

/** The longest note a debug build checks against the core after every edit ([verifyCore], [checkCore]). */
internal const val VERIFIED = 4_000

/**
 * In a debug build, checks the core's mirror has the editor's text, as the Mac's `coreMismatches` does
 * (specs/long/2026-12-13-open-note.md). Differences go in [coreMismatches], which the device tests fail on.
 */
internal fun NoteEditText.checkCore() {
    if (!debuggable) return
    val e = text ?: return
    if (e.length > VERIFIED) return
    val s = lines()
    if (core.text() != s.text) miss("text: ${core.text().takeLast(20)} / ${s.text.takeLast(20)}")
}

/**
 * In a debug build, whether the view holds exactly what the core's editor does: text, lines' data, formatting and
 * where objects are (as the Mac's `verifyCore`). Differences go in [coreMismatches].
 * shortcut: skipped in notes over [VERIFIED] characters (the device tests' are smaller), since debug builds are the
 * ones used every day and it costs a long note tens of milliseconds a keystroke; raise it for a run if a mismatch is
 * ever suspected only in long notes.
 */
internal fun NoteEditText.verifyCore() {
    if (!debuggable) return
    val ed = editor ?: return
    val e = text ?: return
    val n = coreLength(e)
    if (n > VERIFIED) return
    val whole = ed.whole()
    val mine = e.substring(0, n)
    if (whole.text != mine) return miss("the core's text ${whole.text.takeLast(40)} isn't the view's ${mine.takeLast(40)}")
    val lines = lineInfos(e, Span(0, n))
    if (lines.size != whole.lines.size) return miss("the core has ${whole.lines.size} lines, the view ${lines.size}: $mine")
    for ((k, pair) in whole.lines.zip(lines).withIndex()) {
        val (a, b) = pair
        if (parsed(a.style) != parsed(b.style) || parsed(a.anchor) != parsed(b.anchor) || a.folded != b.folded) return miss("line $k is $a in the core and $b in the view: $mine")
    }
    val note = NoteContent.note(Note.new(), e)
    fun spans(kind: String) = whole.marks.filter { it.kind == kind }.map { Span(it.location.toInt(), it.length.toInt()) }
    if (spans("bold") != note.bold || spans("italic") != note.italic || spans("strikethrough") != note.strikethrough) miss("formatting differs: $mine")
    val objects = e.getSpans(0, n, ObjectSpan::class.java).map { e.getSpanStart(it) }.sorted()
    if (whole.objects.map { it.location.toInt() }.sorted() != objects) miss("objects differ: $mine")
}
