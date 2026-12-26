package app.gobynotes.android.editor

import app.gobynotes.android.format.LineParser
import app.gobynotes.android.format.paragraphRange
import app.gobynotes.android.format.with

// What in the note is under a point (view coordinates).

/** The paragraph whose chevron is under a point in the left margin, if it can be collapsed. */
internal fun NoteEditText.foldAt(x: Float, y: Float): Int? {
    if (x > totalPaddingLeft + density * 8) return null
    val e = text ?: return null
    val l = layout ?: return null
    val line = l.getLineForVertical((y - totalPaddingTop + scrollY).toInt())
    val start = paragraphRange(e, l.getLineStart(line)).location
    // A checkbox starts where the margin ends, and is its own to tap.
    if (x > totalPaddingLeft && LineParser.parse(e, paragraphRange(e, start)).marker?.isCheckbox == true) return null
    return start.takeIf { it in renderer.foldable && l.getLineForOffset(it) == line }
}

/** The checklist item whose box is nearest a point, by where its line starts, if it's near enough to be meant. A
 * finger is bigger than a line, so the point can be on the line above or below, but not on that line's own text. */
internal fun NoteEditText.boxAt(x: Float, y: Float): Int? {
    val e = text ?: return null
    val l = layout ?: return null
    val at = y + scrollY
    if ((doneOf?.note ?: this).readOnly || stuck.lastOrNull()?.let { at < it.top + it.height } == true) return null
    val (tx, ty) = x - totalPaddingLeft to at - totalPaddingTop
    fun marker(start: Int) = e.getSpans(start, start, LineMarker::class.java).firstOrNull { e.getSpanStart(it) == start }
    val touched = l.getLineForVertical(ty.toInt())
    val own = NoteContent.lineStart(e, l.getLineStart(touched))
    val reach = density * 24
    var best: Int? = null
    var nearest = Float.MAX_VALUE
    for (line in l.getLineForVertical((ty - reach).toInt())..l.getLineForVertical((ty + reach).toInt())) {
        val start = l.getLineStart(line)
        // (A line in a collapsed section has no height.)
        if (NoteContent.lineStart(e, start) != start || l.getLineBottom(line) == l.getLineTop(line)) continue
        if (LineParser.parse(e, paragraphRange(e, start)).marker?.isCheckbox != true) continue
        val left = (marker(start) ?: continue).indent
        // Level with the line's middle, or with an image's top.
        val dy = ty - l.getLineTop(line) - minOf(l.getLineBottom(line) - l.getLineTop(line), lineHeight) / 2f
        if (Math.abs(dy) > reach || tx < left - reach || tx > left + density * 39) continue
        if (line != touched && tx >= (marker(own)?.indent?.takeIf { own != start }?.toFloat() ?: l.getPrimaryHorizontal(l.getLineStart(touched)))
            && LineParser.parse(e, paragraphRange(e, own)).marker?.isCheckbox != true) continue
        val far = Math.hypot((tx - left - density * 11).toDouble(), dy.toDouble()).toFloat()
        if (far < nearest) { nearest = far; best = start }
    }
    return best
}

/** The item of a checklist widget's Done whose ✕ is under a point, by where its line starts. */
internal fun NoteEditText.doneItemAt(x: Float, y: Float): Int? {
    val view = doneOf ?: return null
    val l = layout ?: return null
    if (x < width - totalPaddingRight) return null
    val line = l.getLineForVertical((y - totalPaddingTop).toInt())
    val start = l.getLineStart(line)
    return start.takeIf { NoteContent.lineStart(text!!, it) == it && view.canDelete(it) }
}

/** The object drawn under a point, if any. */
internal fun NoteEditText.objectAt(x: Float, y: Float): ObjectSpan? {
    val e = text ?: return null
    val l = layout ?: return null
    val off = getOffsetForPosition(x, y)
    for (i in listOf(off, off - 1)) {
        if (i < 0 || i >= e.length || e[i] != '\uFFFC') continue
        val span = e.getSpans(i, i + 1, ObjectSpan::class.java).firstOrNull() ?: continue
        val line = l.getLineForOffset(i)
        val left = l.getPrimaryHorizontal(i) + totalPaddingLeft
        val right = left + span.getSize(paint, e, i, i + 1, null)
        val top = l.getLineTop(line) + totalPaddingTop - scrollY
        val bottom = l.getLineBottom(line) + totalPaddingTop - scrollY
        if (x in left..right && y in top.toFloat()..bottom.toFloat()) return span
    }
    return null
}
