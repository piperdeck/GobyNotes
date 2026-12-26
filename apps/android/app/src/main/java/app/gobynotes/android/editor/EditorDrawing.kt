package app.gobynotes.android.editor

import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Path
import android.text.Layout
import app.gobynotes.android.format.with

/** What the editor draws over its text: others' cursors, the chevrons of what folds (Material's expand_more or
 * chevron_right, in the left margin), a Done's ✕s, stuck headings and an image's resize handle. */
internal fun NoteEditText.drawOver(canvas: Canvas) {
    val l = layout ?: return
    // Compose doesn't clip the editor's view to its bounds, so what's drawn here would show over the app bar and
    // toolbar: everything stays in the view, and what goes with lines of text stays where the text is shown.
    canvas.save()
    canvas.clipRect(0, shownTop, width, shownTop + shownHeight)
    canvas.save()
    canvas.clipRect(0, maxOf(shownTop, scrollY + extendedPaddingTop), width, minOf(shownTop + shownHeight, scrollY + height - extendedPaddingBottom))
    if (remoteCursors.isNotEmpty()) drawRemoteCursors(canvas, l)
    val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = renderer.colors.muted; style = Paint.Style.STROKE; strokeWidth = density * 2
        strokeCap = Paint.Cap.ROUND; strokeJoin = Paint.Join.ROUND
    }
    fun chevron(start: Int, dy: Float = 0f) {
        val cx = totalPaddingLeft - density * 12
        val cy = totalPaddingTop + l.getLineBaseline(l.getLineForOffset(start)) - textSize * 0.35f + dy
        drawChevron(canvas, cx, cy, density, start in renderer.collapsed, paint)
    }
    // Only those on screen: a long note has hundreds.
    val from = l.getLineStart(l.getLineForVertical(maxOf(0, shownTop - totalPaddingTop)))
    val to = l.getLineEnd(l.getLineForVertical(shownTop + shownHeight - totalPaddingTop))
    for (start in renderer.foldable) {
        if (start < from || start > to || renderer.folded.any { start >= it.location && start < it.end }) continue
        chevron(start)
    }
    doneOf?.let { view -> for (line in 0 until l.lineCount) {
        val start = l.getLineStart(line)
        if (NoteContent.lineStart(text!!, start) != start || !view.canDelete(start)) continue
        val (cx, cy) = width - totalPaddingRight / 2f to totalPaddingTop + l.getLineTop(line) + textSize * 0.65f
        val d = density * 4
        canvas.drawLine(cx - d, cy - d, cx + d, cy + d, paint); canvas.drawLine(cx - d, cy + d, cx + d, cy - d, paint)
    } }
    canvas.restore()
    // Stuck headings, innermost first so one being pushed up slides under the ones above it: the note's color,
    // then the text laid out again where the heading is drawn, then its chevron.
    stuck = stickyHeadingsNow()
    val paperPaint = Paint().apply { color = stickyBackground }
    for (h in stuck.asReversed()) {
        canvas.save()
        canvas.clipRect(scrollX.toFloat(), h.top, (scrollX + width).toFloat(), h.top + h.height)
        canvas.drawPaint(paperPaint)
        chevron(h.start, h.offset)
        // The layout draws every line its clip touches, rounded out to whole pixels: ending a pixel short keeps the
        // line below (and a chip or widget on it drawn taller than its line) out of the band.
        canvas.clipRect(scrollX.toFloat(), h.top, (scrollX + width).toFloat(), h.top + h.height - 1)
        canvas.translate(totalPaddingLeft.toFloat(), totalPaddingTop + h.offset)
        l.draw(canvas)
        canvas.restore()
    }
    images.draw(canvas)
    canvas.restore()
}

internal fun NoteEditText.drawRemoteCursors(canvas: Canvas, l: Layout) {
    val n = text?.length ?: return
    val paint = Paint()
    canvas.save()
    canvas.translate(totalPaddingLeft.toFloat(), totalPaddingTop.toFloat())
    for (c in remoteCursors) {
        val start = c.location.coerceIn(0, n)
        val end = (c.location + c.length).coerceIn(start, n)
        if (end > start) {
            val path = Path()
            l.getSelectionPath(start, end, path)
            paint.color = c.color and 0x00FFFFFF or 0x40000000
            canvas.drawPath(path, paint)
        }
        val line = l.getLineForOffset(end)
        val x = l.getPrimaryHorizontal(end)
        paint.color = c.color
        canvas.drawRect(x - density, l.getLineTop(line).toFloat(), x + density, l.getLineBottom(line).toFloat(), paint)
    }
    canvas.restore()
}

/** Another device's cursor or selection in the note, in its person's color (specs/features/live-editing.md), at
 * offsets in this editor's text. */
data class RemoteCursor(val location: Int, val length: Int, val color: Int)

/** A fold's chevron, around `cx`, `cy`. */
fun drawChevron(canvas: Canvas, cx: Float, cy: Float, density: Float, collapsed: Boolean, paint: Paint) {
    val d = density * 3.5f
    val path = Path()
    if (collapsed) { path.moveTo(cx - d / 2, cy - d); path.lineTo(cx + d / 2, cy); path.lineTo(cx - d / 2, cy + d) }
    else { path.moveTo(cx - d, cy - d / 2); path.lineTo(cx, cy + d / 2); path.lineTo(cx + d, cy - d / 2) }
    canvas.drawPath(path, paint)
}
