package app.gobynotes.android.editor

import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.PointF
import android.graphics.Rect
import android.graphics.RectF
import android.os.Build
import android.view.MotionEvent
import app.gobynotes.android.format.Obj
import app.gobynotes.android.format.json
import app.gobynotes.android.format.obj
import app.gobynotes.android.format.str
import app.gobynotes.android.format.with

/** Resizing the image beside the caret, by a handle at its bottom corner. */
internal class ImageResizer(private val editor: NoteEditText) {

    private var resizing: Pair<ObjectSpan, RectF>? = null
    /** The width an image being resized would have, drawn as an outline until the drag ends. */
    private var resizeWidth: Float? = null

    /** An image beside the caret, with where it's drawn on screen (view coordinates, less scrolling). */
    private fun imageNearCaret(): Pair<ObjectSpan, RectF>? {
        val e = editor.text ?: return null
        val l = editor.layout ?: return null
        if (editor.readOnly || editor.selectionStart != editor.selectionEnd) return null
        for (i in listOf(editor.selectionStart, editor.selectionStart - 1)) {
            if (i < 0 || i >= e.length || e[i] != '\uFFFC') continue
            val span = e.getSpans(i, i + 1, ObjectSpan::class.java).firstOrNull()?.takeIf { it.obj is Obj.Image } ?: continue
            val r = editor.renderer.imageRect(span.obj.json, editor.renderer.blockWidth(span.inset))
            val line = l.getLineForOffset(i)
            r.offset(editor.totalPaddingLeft + l.getPrimaryHorizontal(i), (editor.totalPaddingTop + l.getLineBaseline(line)).toFloat() - r.height())
            return span to r
        }
        return null
    }

    /** Where an image's resize handle is: its bottom corner, the left one for an image aligned right. */
    private fun handlePoint(span: ObjectSpan, r: RectF) =
        PointF(if (span.obj.json.str("alignment") == "right") r.left else r.right, r.bottom)

    /** Dragging an image's handle sets its width, in points (1 pt = 1 dp), or the note's full width. */
    fun touch(event: MotionEvent): Boolean {
        when (event.action) {
            MotionEvent.ACTION_DOWN -> {
                val (span, r) = imageNearCaret() ?: return false
                val h = handlePoint(span, r)
                if (kotlin.math.hypot(event.x - h.x, event.y + editor.scrollY - h.y) > editor.density * 28) return false
                resizing = span to r
                editor.parent?.requestDisallowInterceptTouchEvent(true)
                return true
            }
            MotionEvent.ACTION_MOVE -> {
                val (span, r) = resizing ?: return false
                val x = event.x
                val width = when (span.obj.json.str("alignment")) { "center" -> 2 * (x - r.centerX()); "right" -> r.right - x; else -> x - r.left }
                resizeWidth = width.coerceIn(editor.density * 48, editor.renderer.blockWidth(span.inset).toFloat())
                editor.invalidate()
                return true
            }
            MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> {
                val (span, _) = resizing ?: return false
                resizing = null
                val w = resizeWidth
                resizeWidth = null
                // Only a finished drag changes the image: laying the note out again mid-drag would end the touch.
                if (event.action == MotionEvent.ACTION_UP && w != null) {
                    val full = editor.renderer.blockWidth(span.inset).toFloat()
                    editor.update(span, if (w >= full - editor.density) span.obj.json.with("maxWidth" to null) else span.obj.json.with("maxWidth" to json((w / editor.density).toInt().toDouble())))
                }
                editor.invalidate()
                return true
            }
        }
        return resizing != null
    }

    fun draw(canvas: Canvas) {
        // The resize handle of an image beside the caret.
        resizing?.let { (span, r) ->
            val w = resizeWidth ?: return@let
            val left = when (span.obj.json.str("alignment")) { "center" -> r.centerX() - w / 2; "right" -> r.right - w; else -> r.left }
            val outline = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = editor.renderer.colors.accent; style = Paint.Style.STROKE; strokeWidth = editor.density * 2 }
            canvas.drawRect(left, r.top, left + w, r.top + r.height() * w / r.width(), outline)
        }
        // The handle can sit in the system's back-gesture zone at the screen's edge: dragging it mustn't go Back.
        val near = imageNearCaret()
        if (Build.VERSION.SDK_INT >= 29) {
            val g = (editor.density * 32).toInt()
            editor.systemGestureExclusionRects = near?.let { (span, r) -> handlePoint(span, r).let { h ->
                listOf(Rect(h.x.toInt() - g, h.y.toInt() - editor.scrollY - g, h.x.toInt() + g, h.y.toInt() - editor.scrollY + g)) } } ?: emptyList()
        }
        near?.let { (span, r) ->
            val h = handlePoint(span, r)
            val fill = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = editor.renderer.colors.accent }
            canvas.drawCircle(h.x, h.y, editor.density * 7, fill)
            fill.color = 0xFFFFFFFF.toInt()
            canvas.drawCircle(h.x, h.y, editor.density * 3, fill)
        }
    }
}
