package app.gobynotes.android.editor

import app.gobynotes.android.format.HeadingParser
import app.gobynotes.android.format.LineParser
import app.gobynotes.android.format.Span
import app.gobynotes.android.format.paragraphRange
import app.gobynotes.android.format.with

/** A heading stuck to the top: where its lines start, where they're laid out and how tall they are, and where they're drawn instead (content coordinates). */
class StickyHeading(val start: Int, val natural: Float, val height: Float, val top: Float) { val offset get() = top - natural }

/**
 * The headings stuck to the top, outermost first: each heading whose line has scrolled up under the ones above it,
 * while some of its open section still shows. A heading whose section is ending is pushed up, with the ones inside it.
 */
internal fun NoteEditText.stickyHeadingsNow(): List<StickyHeading> {
    val e = text ?: return emptyList()
    val l = layout ?: return emptyList()
    if (!stickyHeadings || e.isEmpty()) return emptyList()
    val s = lines()
    val code = codeTest()
    val folded = renderer.folded
    fun level(p: Span) = if (p.length <= 0 || code(p.location)) 0 else LineParser.parse(s, p).heading
    val pad = totalPaddingTop.toFloat()
    val top = shownTop.toFloat()
    fun lineTop(i: Int) = l.getLineTop(l.getLineForOffset(i)) + pad
    fun lineBottom(i: Int) = l.getLineBottom(l.getLineForOffset(i)) + pad
    val first = paragraphRange(s, l.getLineStart(l.getLineForVertical(maxOf(0, shownTop - totalPaddingTop))))

    // The headings the top line is inside, from the outermost.
    val ancestors = ArrayList<Span>()
    var min = HeadingParser.MAX_LEVEL + 1
    for ((start, lv) in headings().asReversed()) {
        if (start > first.location || lv >= min) continue
        ancestors.add(0, paragraphRange(s, start)); min = lv
        if (min == 1) break
    }

    class Entry(val start: Int, val level: Int, val natural: Float, val height: Float, val bottom: Float)
    var stack = listOf<Entry>()
    fun height(entries: List<Entry>) = entries.sumOf { it.height.toDouble() }.toFloat()
    /** Adds `p` to the stack if it's a heading under it; false once headings are below it. */
    fun consider(p: Span): Boolean {
        val lv = level(p)
        if (lv == 0 || p.location !in renderer.foldable || p.location in renderer.collapsed) return true
        val section = hidden(p.location) ?: return true
        val kept = stack.filter { it.level < lv }
        val natural = lineTop(p.location)
        if (natural >= top + height(kept)) return false
        var last = section.end - 1
        folded.firstOrNull { last >= it.location && last < it.end }?.let { last = maxOf(0, it.location - 1) }
        stack = kept + Entry(p.location, lv, natural, lineBottom(maxOf(p.location, p.end - 1)) - natural, lineBottom(last))
        return true
    }
    ancestors.forEach { consider(it) }
    // Headings just below the top that have scrolled up under the stack.
    var next = first.end
    while (next < s.length) {
        val hidden = folded.firstOrNull { next >= it.location && next < it.end }
        if (hidden != null) { next = hidden.end; continue }
        val p = paragraphRange(s, next)
        next = p.end
        if (lineTop(p.location) >= top + height(stack) || !consider(p)) break
    }

    val result = ArrayList<StickyHeading>()
    var limit = top
    for (entry in stack) {
        val y = minOf(limit, entry.bottom - entry.height)
        limit = y + entry.height
        if (y > entry.natural && limit > top) result += StickyHeading(entry.start, entry.natural, entry.height, y)
    }
    return result
}

/** The stuck heading whose chevron is under a point (view coordinates). */
internal fun NoteEditText.stuckChevronAt(x: Float, y: Float): StickyHeading? {
    if (x > totalPaddingLeft + density * 8) return null
    val at = y + scrollY
    return stuck.firstOrNull { at >= it.top && at < it.top + it.height }
}

/** Folds or unfolds a stuck heading, scrolling so it stays where it is on screen. */
internal fun NoteEditText.toggleStuckFold(h: StickyHeading) {
    val fromTop = h.top - shownTop
    toggleFold(h.start)
    val l = layout ?: return
    scrollNoteTo(maxOf(0, (l.getLineTop(l.getLineForOffset(h.start)) + totalPaddingTop - fromTop).toInt()))
    invalidate()
}
