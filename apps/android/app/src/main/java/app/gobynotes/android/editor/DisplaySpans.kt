package app.gobynotes.android.editor

import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Path
import android.graphics.RectF
import android.graphics.Typeface
import android.text.Layout
import android.text.Spanned
import android.text.style.ForegroundColorSpan
import android.text.style.LeadingMarginSpan
import android.text.style.LineBackgroundSpan
import android.text.style.LineHeightSpan
import android.text.style.RelativeSizeSpan
import android.text.style.ReplacementSpan
import android.text.style.StyleSpan
import android.text.style.TabStopSpan
import android.text.style.TypefaceSpan
import android.text.style.UpdateLayout
import app.gobynotes.android.format.Marker

/** A span the Styler adds and takes away again: how the text looks, never saved. `key` is what it looks like, so a
 * restyle keeps one that's already right rather than setting it again ([Styler.restyle]). */
interface Display {
    val key: Any
    /** Whether it depends on more than its own paragraph (code blocks, quotes, math's answers, folds): those are worked
     * out for the whole note each time, the rest only for the paragraphs that may have changed. */
    val whole: Boolean get() = false
}

internal class HeadingSize(private val size: Float) : RelativeSizeSpan(size), Display { override val key get() = listOf("size", size) }
internal class HeadingWeight : StyleSpan(Typeface.BOLD), Display { override val key get() = "bold" }
internal class Mono : TypefaceSpan("monospace"), Display { override val key get() = "mono"; override val whole get() = true }
internal class Faded(private val color: Int) : ForegroundColorSpan(color), Display { override val key get() = listOf("faded", color) }
internal class Tabs(private val width: Int) : TabStopSpan.Standard(width), Display { override val key get() = listOf("tabs", width) }

/** Takes no room: a list item's tabs, or (`fold`) a line in a collapsed section. */
internal class Hidden(val fold: Boolean = false) : ReplacementSpan(), Display {
    override val key get() = listOf("hidden", fold)
    override val whole get() = fold
    override fun getSize(p: Paint, t: CharSequence?, s: Int, e: Int, fm: Paint.FontMetricsInt?) = 0
    override fun draw(c: Canvas, t: CharSequence?, s: Int, e: Int, x: Float, top: Int, y: Int, bottom: Int, p: Paint) {}
}

/** A quote's rounded leading bar, one per level of nesting. */
internal class QuoteBar(private val levels: Int, private val color: Int, private val step: Int, private val bar: Float) : LeadingMarginSpan, Display {
    override val key get() = listOf("quote", levels, color, step, bar)
    override val whole get() = true
    override fun getLeadingMargin(first: Boolean) = levels * step
    override fun drawLeadingMargin(c: Canvas, p: Paint, x: Int, dir: Int, top: Int, baseline: Int, bottom: Int, text: CharSequence?, start: Int, end: Int, first: Boolean, layout: Layout?) {
        val old = p.color; val style = p.style
        p.color = color; p.style = Paint.Style.FILL
        for (i in 0 until levels) {
            val left = x + i * step * dir
            c.drawRoundRect(RectF(left.toFloat(), top.toFloat(), left + bar * dir, bottom.toFloat()), bar / 2, bar / 2, p)
        }
        p.color = old; p.style = style
    }
}

/** A code block's rounded panel, drawn line by line, over the block it's set on. */
internal class CodePanel(private val color: Int, private val radius: Float) : LineBackgroundSpan, Display {
    override val key get() = listOf("code", color, radius)
    override val whole get() = true
    override fun drawBackground(c: Canvas, p: Paint, left: Int, right: Int, top: Int, baseline: Int, bottom: Int, text: CharSequence, start: Int, end: Int, line: Int) {
        val old = p.color
        p.color = color
        val r = RectF(left.toFloat(), top.toFloat(), right.toFloat(), bottom.toFloat())
        val first = start <= (text as Spanned).getSpanStart(this)
        val last = end >= text.getSpanEnd(this)
        // One shape per line (the color is translucent, so nothing may overlap), rounded only at the block's ends.
        val top = if (first) radius else 0f
        val bottom = if (last) radius else 0f
        c.drawPath(Path().apply {
            addRoundRect(r, floatArrayOf(top, top, top, top, bottom, bottom, bottom, bottom), Path.Direction.CW)
        }, p)
        p.color = old
    }
}

/** Inline code: a tinted, rounded background with small corners. */
internal class InlineCode(private val color: Int, private val radius: Float) : ReplacementSpan(), Display {
    override val key get() = listOf("inline", color, radius)
    private val mono = Paint()
    private fun mono(p: Paint) = mono.apply { set(p); typeface = Typeface.MONOSPACE }
    override fun getSize(p: Paint, t: CharSequence?, s: Int, e: Int, fm: Paint.FontMetricsInt?) = (mono(p).measureText(t, s, e) + radius * 2).toInt()
    override fun draw(c: Canvas, t: CharSequence?, s: Int, e: Int, x: Float, top: Int, y: Int, bottom: Int, p: Paint) {
        val mono = mono(p)
        val w = mono.measureText(t, s, e)
        val bg = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = this@InlineCode.color }
        c.drawRoundRect(RectF(x, y + p.ascent() - radius / 2, x + w + radius * 2, y + p.descent() + radius / 2), radius, radius, bg)
        c.drawText(t!!, s, e, x + radius, y.toFloat(), mono)
    }
}

/** A checklist item's box: a Material checkbox, drawn at `x` and centred on the line's text. */
object CheckBox {
    fun draw(c: Canvas, x: Float, cy: Float, checked: Boolean, accent: Int, outline: Int, density: Float) {
        val size = density * 18
        val r = RectF(x + density * 2, cy - size / 2, x + density * 2 + size, cy + size / 2)
        val paint = Paint(Paint.ANTI_ALIAS_FLAG)
        if (checked) {
            paint.color = accent
            c.drawRoundRect(r, density * 2, density * 2, paint)
            paint.color = 0xFFFFFFFF.toInt(); paint.style = Paint.Style.STROKE; paint.strokeWidth = density * 2
            paint.strokeCap = Paint.Cap.ROUND; paint.strokeJoin = Paint.Join.ROUND
            val path = Path().apply {
                moveTo(r.left + size * 0.22f, r.top + size * 0.52f); lineTo(r.left + size * 0.42f, r.top + size * 0.72f); lineTo(r.left + size * 0.78f, r.top + size * 0.3f)
            }
            c.drawPath(path, paint)
        } else {
            paint.color = outline; paint.style = Paint.Style.STROKE; paint.strokeWidth = density * 2
            r.inset(density, density)
            c.drawRoundRect(r, density * 2, density * 2, paint)
        }
    }
}

/**
 * A list line's leading room: its indentation (its tabs take none of their own: see [Styler.restyle]), then its marker
 * (a checkbox, a numbered item's `label`, or a bullet), drawn on its first line. Every line of the item starts after it.
 */
// UpdateLayout: adding or removing it wraps its lines again, which a margin alone doesn't. Without it, a restyle wrapped
// an indented item's lines (on the span hiding its tabs) while its margin was off, and they ran past the right edge.
class LineMarker(val indent: Int, private val room: Int, private val marker: Marker, private val label: String?,
                 private val colors: EditorColors, private val density: Float, private val atTop: Boolean = false) : LeadingMarginSpan, UpdateLayout, Display {
    override val key get() = listOf("marker", indent, room, marker, label, colors.accent, colors.muted, density, atTop)
    private val labelPaint = Paint(Paint.ANTI_ALIAS_FLAG)
    override fun getLeadingMargin(first: Boolean) = indent + room
    override fun drawLeadingMargin(c: Canvas, p: Paint, x: Int, dir: Int, top: Int, baseline: Int, bottom: Int, text: CharSequence?, start: Int, end: Int, first: Boolean, layout: Layout?) {
        if (!first) return
        val x = (x + indent * dir).toFloat()
        // Beside an image, level with its top.
        val cy = if (atTop) top + (p.descent() - p.ascent()) / 2 else baseline + (p.ascent() + p.descent()) / 2
        when (marker) {
            Marker.UNCHECKED, Marker.CHECKED -> CheckBox.draw(c, x, cy, marker == Marker.CHECKED, colors.accent, colors.muted, density)
            Marker.NUMBERED -> labelPaint.apply { set(p); color = colors.muted }.let { c.drawText(label ?: "1.", x, cy - (p.ascent() + p.descent()) / 2, it) }
            else -> labelPaint.apply { color = p.color }.let { c.drawCircle(x + density * 9, cy, density * 3, it) }
        }
    }
}

/** A math line's answer, drawn a space after its last character (its `=`), which takes the room along with it. */
internal class Answer(private val answer: String, private val color: () -> Int) : ReplacementSpan(), Display {
    override val key get() = listOf("answer", answer)
    override val whole get() = true
    private fun bold(p: Paint) = Paint(p).apply { isFakeBoldText = true; color = this@Answer.color() }
    override fun getSize(p: Paint, t: CharSequence?, s: Int, e: Int, fm: Paint.FontMetricsInt?): Int {
        if (fm != null) p.getFontMetricsInt(fm)
        return (p.measureText(t, s, e) + p.measureText(" ") + bold(p).measureText(answer)).toInt() + 1
    }
    override fun draw(c: Canvas, t: CharSequence?, s: Int, e: Int, x: Float, top: Int, y: Int, bottom: Int, p: Paint) {
        c.drawText(t!!, s, e, x, y.toFloat(), p)
        c.drawText(answer, x + p.measureText(t, s, e) + p.measureText(" "), y.toFloat(), bold(p))
    }
}

/** A line inside a collapsed section: no height at all. */
internal class ZeroHeight : LineHeightSpan, Display {
    override val key get() = "zero"
    override val whole get() = true
    override fun chooseHeight(t: CharSequence?, s: Int, e: Int, v: Int, h: Int, fm: Paint.FontMetricsInt) { fm.top = 0; fm.ascent = 0; fm.descent = 0; fm.bottom = 0 }
}

/** A U+FFFC with nothing saved for it: a small placeholder box. */
internal class Placeholder(private val color: Int, private val density: Float) : ReplacementSpan(), Display {
    override val key get() = listOf("placeholder", color, density)
    override fun getSize(p: Paint, t: CharSequence?, s: Int, e: Int, fm: Paint.FontMetricsInt?) = (density * 14).toInt()
    override fun draw(c: Canvas, t: CharSequence?, s: Int, e: Int, x: Float, top: Int, y: Int, bottom: Int, p: Paint) {
        val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = this@Placeholder.color; style = Paint.Style.STROKE; strokeWidth = density }
        c.drawRect(x + density * 2, y + p.ascent() * 0.7f, x + density * 12, y.toFloat(), paint)
    }
}
