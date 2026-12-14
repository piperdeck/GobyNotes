package app.stickler.android.editor

import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.RectF
import android.text.Layout
import android.text.Spannable
import android.text.Spanned
import android.text.style.ForegroundColorSpan
import android.text.style.LeadingMarginSpan
import android.text.style.LineBackgroundSpan
import android.text.style.RelativeSizeSpan
import android.text.style.ReplacementSpan
import android.text.style.StyleSpan
import android.text.style.TabStopSpan
import android.text.style.TypefaceSpan
import android.graphics.Typeface
import app.stickler.android.format.CodeParser
import app.stickler.android.format.Folding
import app.stickler.android.format.HeadingParser
import app.stickler.android.format.LineParser
import app.stickler.android.format.Marker
import app.stickler.android.format.Note
import app.stickler.android.format.NumberedLists
import app.stickler.android.format.Obj
import app.stickler.android.format.QuoteParser
import app.stickler.android.format.LineSource
import app.stickler.android.format.WidgetEngine
import app.stickler.android.format.array
import app.stickler.android.format.obj
import app.stickler.android.format.paragraphs
import app.stickler.android.format.Span
import app.stickler.android.format.str

/** A span the Styler adds and takes away again: how the text looks, never saved. */
interface Display

private class HeadingSize(size: Float) : RelativeSizeSpan(size), Display
private class HeadingWeight : StyleSpan(Typeface.BOLD), Display
private class Mono : TypefaceSpan("monospace"), Display
private class Faded(color: Int) : ForegroundColorSpan(color), Display
private class Tabs(width: Int) : TabStopSpan.Standard(width), Display

/** Takes no room: a heading's `#` marks and a quote's `> `, which stay in the text. */
private class Hidden : ReplacementSpan(), Display {
    override fun getSize(p: Paint, t: CharSequence?, s: Int, e: Int, fm: Paint.FontMetricsInt?) = 0
    override fun draw(c: Canvas, t: CharSequence?, s: Int, e: Int, x: Float, top: Int, y: Int, bottom: Int, p: Paint) {}
}

/** A quote's rounded leading bar, one per level of nesting. */
private class QuoteBar(private val levels: Int, private val color: Int, private val step: Int, private val bar: Float) : LeadingMarginSpan, Display {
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

/** A code block's rounded panel, drawn line by line. */
private class CodePanel(private val color: Int, private val radius: Float, private val blockStart: Int, private val blockEnd: Int) : LineBackgroundSpan, Display {
    override fun drawBackground(c: Canvas, p: Paint, left: Int, right: Int, top: Int, baseline: Int, bottom: Int, text: CharSequence, start: Int, end: Int, line: Int) {
        val old = p.color
        p.color = color
        val r = RectF(left.toFloat(), top.toFloat(), right.toFloat(), bottom.toFloat())
        val first = start <= blockStart
        val last = end >= blockEnd
        // One shape per line (the color is translucent, so nothing may overlap), rounded only at the block's ends.
        val top = if (first) radius else 0f
        val bottom = if (last) radius else 0f
        c.drawPath(android.graphics.Path().apply {
            addRoundRect(r, floatArrayOf(top, top, top, top, bottom, bottom, bottom, bottom), android.graphics.Path.Direction.CW)
        }, p)
        p.color = old
    }
}

/** Inline code: a tinted, rounded background with small corners. */
private class InlineCode(private val color: Int, private val radius: Float) : ReplacementSpan(), Display {
    override fun getSize(p: Paint, t: CharSequence?, s: Int, e: Int, fm: Paint.FontMetricsInt?): Int {
        val mono = Paint(p).apply { typeface = Typeface.MONOSPACE }
        return (mono.measureText(t, s, e) + radius * 2).toInt()
    }
    override fun draw(c: Canvas, t: CharSequence?, s: Int, e: Int, x: Float, top: Int, y: Int, bottom: Int, p: Paint) {
        val mono = Paint(p).apply { typeface = Typeface.MONOSPACE }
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
            val path = android.graphics.Path().apply {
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
 * A list line's leading room: its indentation (its tabs take none of their own: see [Styler.restyle]), then its marker,
 * drawn on its first line. Every line of the item starts after the marker.
 */
class LineMarker(val indent: Int, val room: Int, private val marker: (Canvas, Paint, Float, Float) -> Unit) : LeadingMarginSpan, Display {
    override fun getLeadingMargin(first: Boolean) = indent + room
    override fun drawLeadingMargin(c: Canvas, p: Paint, x: Int, dir: Int, top: Int, baseline: Int, bottom: Int, text: CharSequence?, start: Int, end: Int, first: Boolean, layout: Layout?) {
        if (first) marker(c, p, (x + indent * dir).toFloat(), baseline + (p.ascent() + p.descent()) / 2)
    }
}

/** A math line's answer, drawn a space after its last character (its `=`), which takes the room along with it. */
private class Answer(private val answer: String, private val color: () -> Int) : ReplacementSpan(), Display {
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
private class ZeroHeight : android.text.style.LineHeightSpan, Display {
    override fun chooseHeight(t: CharSequence?, s: Int, e: Int, v: Int, h: Int, fm: Paint.FontMetricsInt) { fm.top = 0; fm.ascent = 0; fm.descent = 0; fm.bottom = 0 }
}

/** A U+FFFC with nothing saved for it: a small placeholder box. */
private class Placeholder(private val color: Int, private val density: Float) : ReplacementSpan(), Display {
    override fun getSize(p: Paint, t: CharSequence?, s: Int, e: Int, fm: Paint.FontMetricsInt?) = (density * 14).toInt()
    override fun draw(c: Canvas, t: CharSequence?, s: Int, e: Int, x: Float, top: Int, y: Int, bottom: Int, p: Paint) {
        val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = this@Placeholder.color; style = Paint.Style.STROKE; strokeWidth = density }
        c.drawRect(x + density * 2, y + p.ascent() * 0.7f, x + density * 12, y.toFloat(), paint)
    }
}

/** How the note's text looks, worked out again from the text after every change. */
object Styler {
    /** `textPaint` measures numbered items' labels, for the room they need. */
    fun restyle(s: Spannable, renderer: ObjectRenderer, density: Float, textPaint: Paint? = null) {
        for (span in s.getSpans(0, s.length, Display::class.java)) s.removeSpan(span)
        val colors = renderer.colors
        val plain = s.toString()
        // The text with its lines' styles, read once.
        val text: CharSequence = if (s is LineSource) NoteContent.lines(s) else plain
        fun add(span: Any, start: Int, end: Int) { if (end > start) s.setSpan(span, start, end, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE) }
        val objects = s.getSpans(0, s.length, ObjectSpan::class.java)
        objects.forEach { it.renderer = renderer }
        val withObject = objects.map { s.getSpanStart(it) }.toSet()
        text.forEachIndexed { i, ch -> if (ch == '\uFFFC' && i !in withObject) add(Placeholder(colors.outline, density), i, i + 1) }

        val ends = objects.filter { (it.obj as? Obj.Widget)?.json?.str("kind") == "end" }.map { s.getSpanStart(it) }
        // Numbered items' labels, by where their marker would be: each looks like the first of its succession, with its
        // own format or the default for its indentation.
        val items = HashMap<Int, String>()
        val formats = HashMap<Int, Pair<String, String>>()
        for (para in paragraphs(text)) {
            val p = LineParser.parse(text, para)
            if (p.marker != Marker.NUMBERED) continue
            val style = NoteContent.style(s, para.location)?.json
            items[p.markerLocation] = style?.str("start") ?: "auto"
            style?.obj("format")?.let { f -> formats[p.markerLocation] = (f.str("style") ?: "numbers") to (f.str("punctuation") ?: "period") }
        }
        val levels = listOf("numbers", "lowerLetters", "lowerRoman")
        renderer.numberLabels = NumberedLists.evaluate(text, items, ends).mapValues { (_, item) ->
            val (style, punctuation) = formats[item.head] ?: (levels[LineParser.parse(text, item.head).indent % 3] to "period")
            numberLabel(item.number, style, punctuation)
        }

        // What the widgets show, and math's answers.
        val widgets = objects.mapNotNull { o -> (o.obj as? Obj.Widget)?.json?.let { WidgetEngine.Widget.of(it, s.getSpanStart(o)) } }
        val tables = objects.mapNotNull { o -> (o.obj as? Obj.Table)?.json?.let { s.getSpanStart(o) to cells(it) } }.toMap()
        val isDone = { i: Int -> s.getSpans(i, i + 1, ObjectSpan::class.java).any { (it.obj as? Obj.Check)?.json?.str("kind") == "done" } }
        val folded = Folding.merged(s.getSpans(0, s.length, PlaceMark::class.java).filter { it.key == "collapsed" }
            .mapNotNull { Folding.hidden(text, s.getSpanStart(it), isDone) })
        val results = WidgetEngine.evaluate(text, widgets, tables, folded)
        // A chip whose value changed is measured and drawn again: Android only lays out and redraws text whose spans change.
        val before = renderer.results.values
        renderer.results = results
        for (o in objects) {
            val at = s.getSpanStart(o)
            if (o.obj is Obj.Widget && before[at] != results.values[at]) { s.removeSpan(o); s.setSpan(o, at, at + 1, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE) }
        }
        for (a in results.answers) if (a.location in text.indices && text[a.location] != '\uFFFC') add(Answer(a.text) { renderer.colors.onNote }, a.location, a.location + 1)

        val inCode = CodeParser.codeTest(text)
        for (block in CodeParser.fencedBlocks(text)) {
            add(CodePanel(colors.code, density * 8, block.location, block.end), block.location, block.end)
            add(Mono(), block.location, block.end)
        }
        val tab = (density * 28).toInt()
        val room = (density * 28).toInt()
        for (para in paragraphs(text)) {
            val p = LineParser.parse(text, para)
            val code = inCode(para.location)
            val listed = !code && p.marker != null && p.marker != Marker.QUOTE
            if (listed) {
                // The indentation is the marker's room's: the tabs take none, so the item's lines all start after it.
                if (p.indent > 0) add(Hidden(), p.start, p.start + p.indent)
                val label = renderer.numberLabels[p.markerLocation]
                val labelPaint = Paint(Paint.ANTI_ALIAS_FLAG)
                // A wider label than usual (`VIII.`) moves its item's text along.
                val width = if (label != null) maxOf(room, (density * 6 + (textPaint?.measureText(label) ?: (label.length * density * 8))).toInt()) else room
                val checked = p.marker == Marker.CHECKED
                add(LineMarker(p.indent * tab, width) { c, paint, x, cy ->
                    when (p.marker) {
                        Marker.UNCHECKED, Marker.CHECKED -> CheckBox.draw(c, x, cy, checked, colors.accent, colors.muted, density)
                        Marker.NUMBERED -> labelPaint.apply { set(paint); color = colors.muted }.let { c.drawText(label ?: "1.", x, cy - (paint.ascent() + paint.descent()) / 2, it) }
                        else -> labelPaint.apply { color = paint.color }.let { c.drawCircle(x + density * 9, cy, density * 3, it) }
                    }
                }, para.location, maxOf(para.end, para.location + 1).coerceAtMost(s.length))
                if (checked) add(Faded(colors.disabled), p.contentStart, p.contentEnd)
            } else if (p.indent > 0) for (k in 1..p.indent) add(Tabs(k * tab), para.location, para.end)
            if (code) continue
            if (p.heading > 0) {
                // Material's Headline Small, Title Large and Title Medium, scaled from the body size; then bold
                // at the body size and below, like the Mac's.
                add(HeadingSize(when (p.heading) { 1 -> 1.5f; 2 -> 1.375f; 3 -> 1.125f; 4 -> 1f; 5 -> 0.9f; else -> 0.85f }), p.contentStart, p.contentEnd)
                if (p.heading >= 3) add(HeadingWeight(), p.contentStart, p.contentEnd)
            }
            val inline = CodeParser.inlineSpans(text, p.contentRange)
            for (c in inline) add(InlineCode(colors.code, density * 4), c.location, c.end)
        }
        for (run in QuoteParser.runs(text, inCode)) for (line in run.lines) {
            add(QuoteBar(line.indent - run.base + 1, colors.accent, (density * 16).toInt(), density * 4), line.start, line.paragraphRange.end)
        }

        // Folding: a chevron beside every paragraph with something under it, and collapsed sections' lines hidden.
        // Added last, so a hidden line's own replacement (a chip or an image) gives way to Hidden.
        val collapsedStarts = s.getSpans(0, s.length, PlaceMark::class.java).filter { it.key == "collapsed" }.map { s.getSpanStart(it) }.toSet()
        val foldable = HashSet<Int>()
        for (para in paragraphs(text)) if (Folding.hidden(text, para.location, isDone) != null) {
            foldable += para.location
        }
        renderer.foldable = foldable
        renderer.collapsed = collapsedStarts
        renderer.folded = folded
        for (range in folded) for (para in paragraphs(text, range)) {
            for (m in s.getSpans(para.location, para.end, LeadingMarginSpan::class.java)) if (m is Display && s.getSpanStart(m) == para.location) s.removeSpan(m)
            add(ZeroHeight(), para.location, para.end)
            add(Hidden(), para.location, para.end - if (para.end > para.location && text[para.end - 1] == '\n') 1 else 0)
        }
    }

    /** A table's cells' text, row by row. */
    fun cells(table: kotlinx.serialization.json.JsonObject): List<List<String>> =
        table.array("cells")?.map { row -> (row as? kotlinx.serialization.json.JsonArray)?.map { (it as? kotlinx.serialization.json.JsonPrimitive)?.content ?: "" } ?: emptyList() } ?: emptyList()

    /** NumlistFormat.label: the counter in its style, with its punctuation. */
    fun numberLabel(n: Int, style: String, punctuation: String): String {
        val counter = when (style) {
            "upperRoman" -> roman(n) ?: n.toString()
            "lowerRoman" -> roman(n)?.lowercase() ?: n.toString()
            "upperLetters" -> letters(n).uppercase()
            "lowerLetters" -> letters(n)
            else -> n.toString()
        }
        return when (punctuation) { "parenthesis" -> "$counter)"; "parentheses" -> "($counter)"; "dash" -> "$counter–"; "period" -> "$counter."; else -> counter }
    }

    private fun letters(n: Int): String {
        if (n <= 0) return n.toString()
        var k = n
        val out = StringBuilder()
        while (k > 0) { k--; out.append('a' + k % 26); k /= 26 }
        return out.reverse().toString()
    }

    private fun roman(n: Int): String? {
        if (n !in 1..3999) return null
        val values = listOf(1000 to "M", 900 to "CM", 500 to "D", 400 to "CD", 100 to "C", 90 to "XC", 50 to "L", 40 to "XL", 10 to "X", 9 to "IX", 5 to "V", 4 to "IV", 1 to "I")
        var k = n
        return buildString { for ((v, s) in values) while (k >= v) { append(s); k -= v } }
    }
}
