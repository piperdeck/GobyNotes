package app.gobynotes.android.editor

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Canvas
import android.graphics.ImageDecoder
import android.graphics.Paint
import android.graphics.Rect
import android.graphics.RectF
import android.graphics.Typeface
import android.os.Build
import android.text.Layout
import android.text.StaticLayout
import android.text.TextPaint
import android.text.style.ReplacementSpan
import android.util.Base64
import android.util.LruCache
import app.gobynotes.android.Library
import app.gobynotes.android.format.Links
import app.gobynotes.android.format.Markdown
import app.gobynotes.android.format.Note
import app.gobynotes.android.format.Obj
import app.gobynotes.android.format.WidgetEngine
import app.gobynotes.android.format.array
import app.gobynotes.android.format.double
import app.gobynotes.android.format.int
import app.gobynotes.android.format.obj
import app.gobynotes.android.format.objects
import app.gobynotes.android.format.parseDate
import app.gobynotes.android.format.stampDisplay
import app.gobynotes.android.format.str
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.doubleOrNull
import java.time.Instant
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt

/** An object on a U+FFFC: its saved JSON (so unknown keys survive), drawn by the editor's renderer. */
class ObjectSpan(var obj: Obj) : ReplacementSpan() {
    var renderer: ObjectRenderer? = null
    /** How tall a checklist widget's view is, which its line makes room for. */
    var height = 0
    /** The width its line's margin takes from an image (its indentation, and its marker's room). */
    var inset = 0

    override fun getSize(paint: Paint, text: CharSequence?, start: Int, end: Int, fm: Paint.FontMetricsInt?): Int =
        renderer?.size(this, paint, start, fm) ?: paint.measureText("\uFFFC").toInt()

    override fun draw(c: Canvas, text: CharSequence?, start: Int, end: Int, x: Float, top: Int, y: Int, bottom: Int, paint: Paint) {
        renderer?.draw(this, c, start, x, top, y, bottom, paint)
    }
}

/** The colors objects are drawn in, from the note's Material scheme. */
data class EditorColors(
    val onNote: Int, val muted: Int, val outline: Int, val tonal: Int, val accent: Int, val code: Int,
    val disabled: Int, val divider: Int,
)

/** Draws the objects in one editor. Sizes are Material's, in dp; a point is a dp. */
class ObjectRenderer(private val density: Float, private val viewWidth: () -> Int) {
    companion object {
        /** Image formats Android doesn't show: kept as they are, and shown as their type. */
        private val UNSHOWN = setOf("tiff", "tif", "pdf", "svg")
        private val decoder = java.util.concurrent.Executors.newSingleThreadExecutor()
        private val main = android.os.Handler(android.os.Looper.getMainLooper())
    }

    var colors = EditorColors(0xFF000000.toInt(), 0xFF555555.toInt(), 0xFF888888.toInt(), 0x22000000, 0xFF6750A4.toInt(), 0x14000000, 0x61000000, 0x1F000000)
    /** Numbered items' labels, by where their line's text starts (drawn by the Styler's `LineMarker`). */
    var numberLabels: Map<Int, String> = emptyMap()
    /** False in a checklist widget, where nothing folds. */
    var folds = true
    /** How wide the text is, when it's known before the view is laid out. */
    var fixedWidth: Int? = null
    /** Lines drawn faded, by where they start: a Done's that aren't done themselves. */
    var faded: Set<Int> = emptySet()
    var noteTitle: (String) -> String? = { null }
    /** What the widgets show and math's answers, worked out by the Styler after every change. */
    var results = WidgetEngine.Results()
    /** Where paragraphs that can be collapsed start, and the text collapsed sections hide. */
    var foldable: Set<Int> = emptySet()
    var folded: List<app.gobynotes.android.format.Span> = emptyList()
    var collapsed: Set<Int> = emptySet()
    /** The code blocks, and the text's length, as of the last restyle: what it compares with next time. */
    var blocks: List<app.gobynotes.android.format.Span> = emptyList()
    var styledLength = -1
    /** The display spans the Styler set for the whole note last time ([Display.whole]). */
    var wholeSpans: List<Display> = emptyList()

    private fun availableWidth() = fixedWidth ?: viewWidth()
    private fun dp(v: Float) = v * density
    private val fill = Paint(Paint.ANTI_ALIAS_FLAG)
    private val label = TextPaint(Paint.ANTI_ALIAS_FLAG)
    private val markdown = Markdown()

    // Chips: Material 3 assist chips, as tall as the line allows, 8dp corners.
    private fun chipText(o: Obj): String = when (o) {
        is Obj.Link -> Links.displayTitle(o.json.str("title") ?: "", o.json.str("url") ?: "") { t -> noteTitle(t.note) }
        is Obj.Stamp -> stampDisplay(parseDate(o.json.str("date")) ?: Instant.EPOCH, o.json.str("kind") ?: "now")
        is Obj.Widget -> widgetLabel(o.json).first
        is Obj.Check -> if (o.json.str("kind") == "done") "Done" else o.json.str("text") ?: ""
        is Obj.Tag -> "#" + (o.json.str("name") ?: "")
        else -> ""
    }

    /** A widget chip's name, and what it shows (a sum's total, say), emphasized after it. */
    private fun widgetLabel(w: JsonObject, start: Int = -1): Pair<String, String> {
        // What the core says it is and shows (its display model); the words around it are Android's.
        val d = results.displays[start]
        val kind = d?.kind ?: w.str("kind") ?: "?"
        if (d?.known == false || kind !in Note.WIDGET_KINDS) return "Unknown Widget: $kind" to ""
        val direction = d?.direction
        val arrow = if (direction == null || direction == (if (kind == "paste") "down" else "both")) "" else
            when (direction) { "up" -> "↑"; "left" -> "←"; "right" -> "→"; "both" -> "↕"; else -> "↓" }
        val detail = d?.detail ?: ""
        val value = if (kind == "paste") detail else d?.value ?: ""
        return when (kind) {
            "sum" -> "Sum"
            "count" -> "Count  $detail"
            "math" -> "Math"
            "end" -> "End"
            "paste" -> "Paste"
            "toc" -> "Contents"
            else -> kind
        } + (if (arrow.isNotEmpty()) "  $arrow" else "") to value
    }

    private val bold = TextPaint(Paint.ANTI_ALIAS_FLAG)

    /** The extra width a widget's value takes in its chip. */
    private fun valueWidth(o: Obj, start: Int): Float {
        val value = (o as? Obj.Widget)?.let { widgetLabel(it.json, start).second } ?: ""
        if (value.isEmpty()) return 0f
        bold.set(label); bold.isFakeBoldText = true
        return dp(8f) + bold.measureText(value)
    }

    private fun isBlock(o: Obj) = o is Obj.Image || o is Obj.Table || (o is Obj.Widget && o.json.str("kind") == "hr")

    private fun icon(o: Obj): Bitmap? {
        val data = (o as? Obj.Link)?.json?.str("icon") ?: return null
        return icons.get(data) ?: runCatching { Base64.decode(data, Base64.DEFAULT).let { BitmapFactory.decodeByteArray(it, 0, it.size) } }
            .getOrNull()?.also { icons.put(data, it) }
    }

    fun size(span: ObjectSpan, paint: Paint, start: Int, fm: Paint.FontMetricsInt?): Int {
        val o = span.obj
        if (isBlock(o) || o.isChecklist) {
            val box = if (o.isChecklist) blockWidth() to span.height else blockSize(o, paint, span.inset)
            if (fm != null) {
                fm.ascent = -box.second; fm.top = fm.ascent
                fm.descent = (paint.descent() + dp(4f)).toInt(); fm.bottom = fm.descent
            }
            return box.first
        }
        return (chipWidth(o, paint, start) + dp(4f)).toInt()
    }

    /** A chip's width: what it holds, but never wider than the note's line (a long link's title is cut short). */
    private fun chipWidth(o: Obj, paint: Paint, start: Int): Float {
        label.textSize = paint.textSize * 0.9f
        val iconWidth = if (icon(o) != null) dp(18f) + dp(6f) else 0f
        return min(dp(12f) * 2 + iconWidth + label.measureText(chipText(o)) + valueWidth(o, start), blockWidth() - dp(4f))
    }

    /** The width a block (an image, say) has to fit in. */
    fun blockWidth(inset: Int = 0) = max(availableWidth() - inset - dp(2f).toInt(), dp(48f).toInt())

    /** The width and height of a block (an image, table or rule): always the whole line, so it can be aligned. */
    private fun blockSize(o: Obj, paint: Paint, inset: Int): Pair<Int, Int> {
        val width = blockWidth(inset)
        return when (o) {
            is Obj.Image -> width to imageRect(o.json, width).height().toInt()
            is Obj.Table -> width to table(o.json, paint).height
            else -> width to dp(16f).toInt()
        }
    }

    fun draw(span: ObjectSpan, c: Canvas, start: Int, x: Float, top: Int, y: Int, bottom: Int, paint: Paint) {
        val o = span.obj
        when {
            // Its view draws it.
            o.isChecklist -> {}
            o is Obj.Widget && o.json.str("kind") == "hr" -> {
                fill.color = colors.divider
                val mid = (top + y) / 2f
                c.drawRect(x, mid - density / 2, x + availableWidth() - dp(2f), mid + density / 2, fill)
            }
            o is Obj.Image -> drawImage(o.json, c, x, y - blockSize(o, paint, span.inset).second.toFloat(), blockWidth(span.inset))
            o is Obj.Table -> drawTable(o.json, c, x, (y - table(o.json, paint).height).toFloat(), paint)
            else -> drawChip(o, c, x, y, paint, start)
        }
    }

    private fun drawChip(o: Obj, c: Canvas, x: Float, y: Int, paint: Paint, start: Int) {
        label.textSize = paint.textSize * 0.9f
        label.typeface = paint.typeface
        val text = chipText(o)
        val ic = icon(o)
        val iconWidth = if (ic != null) dp(18f) + dp(6f) else 0f
        val w = chipWidth(o, paint, start)
        val rect = RectF(x + dp(2f), y + paint.ascent() - dp(3f), x + dp(2f) + w, y + paint.descent() + dp(3f))
        val r = dp(8f)
        val copy = o is Obj.Check && o.json.str("kind") == "copy"
        if (o is Obj.Widget || o is Obj.Stamp || (o is Obj.Check && !copy)) {
            fill.style = Paint.Style.FILL; fill.color = colors.tonal
            c.drawRoundRect(rect, r, r, fill)
        } else if (!copy) {
            fill.style = Paint.Style.STROKE; fill.strokeWidth = density; fill.color = colors.outline
            c.drawRoundRect(rect, r, r, fill)
            fill.style = Paint.Style.FILL
        }
        var tx = rect.left + dp(12f)
        if (ic != null) {
            val s = dp(18f)
            val top = rect.centerY() - s / 2
            c.drawBitmap(ic, null, RectF(tx, top, tx + s, top + s), fill)
            tx += s + dp(6f)
        }
        label.color = if (copy) colors.disabled else if (o is Obj.Widget) colors.muted else colors.onNote
        // What doesn't fit a chip cut short is cut off inside it.
        c.save()
        c.clipRect(rect.left, rect.top, rect.right - dp(6f), rect.bottom)
        c.drawText(text, tx, y.toFloat(), label)
        // A widget's answer, in the note's own color and bold.
        val value = (o as? Obj.Widget)?.let { widgetLabel(it.json, start).second } ?: ""
        if (value.isNotEmpty()) {
            bold.set(label); bold.isFakeBoldText = true; bold.color = colors.onNote
            c.drawText(value, tx + label.measureText(text) + dp(8f), y.toFloat(), bold)
        }
        c.restore()
    }

    // Images: drawn at their maxWidth (points as dp) or the note's width, aligned, cropped and on their background.

    private val cache = object : LruCache<String, Bitmap>(48 * 1024 * 1024) {
        override fun sizeOf(key: String, value: Bitmap) = value.allocationByteCount
    }
    private val icons = LruCache<String, Bitmap>(64)
    // These three are the main thread's only.
    private val failed = HashSet<String>()
    /** Images' sizes, upright, read from their files' headers (null: not from the header). */
    private val sizes = HashMap<String, Pair<Int, Int>?>()
    /** Images being decoded. */
    private val loading = HashSet<String>()

    /** Called on the main thread when an image file decoded in the background is ready to draw. */
    var onImageReady: (String) -> Unit = {}

    /**
     * The image's picture, if it's decoded. One whose size its file's header gives is decoded on a thread of its own,
     * and drawn once it's ready (the line is as tall from the start, from the header: nothing moves); others are
     * decoded now, as the line is measured.
     */
    private fun bitmap(file: String, width: Int): Bitmap? {
        cache.get(file)?.let { return it }
        if (file in failed) return null
        if (header(file) != null) {
            if (loading.add(file)) decoder.execute {
                val bmp = decode(file, width)
                main.post { loading.remove(file); if (bmp == null) failed += file else cache.put(file, bmp); onImageReady(file) }
            }
            return null
        }
        return decode(file, width).also { if (it == null) failed += file else cache.put(file, it) }
    }

    /** Whether an image's picture is decoded (for tests). */
    internal fun decoded(file: String) = cache.get(file) != null

    /** The image's width and height, upright, from its file's header: a few bytes read, not the picture decoded. */
    private fun header(file: String): Pair<Int, Int>? = sizes.getOrPut(file) {
        val f = Library.shared.imageFile(file)
        if (!f.exists() || file.substringAfterLast('.', "").lowercase() in UNSHOWN) return@getOrPut null
        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        runCatching { BitmapFactory.decodeFile(f.path, bounds) }
        if (bounds.outWidth <= 0 || bounds.outHeight <= 0) return@getOrPut null
        // ImageDecoder turns a photo upright from its orientation; the header's size doesn't.
        val turned = runCatching { android.media.ExifInterface(f.path).getAttributeInt(android.media.ExifInterface.TAG_ORIENTATION, 1) }.getOrDefault(1) in 5..8
        if (turned) bounds.outHeight to bounds.outWidth else bounds.outWidth to bounds.outHeight
    }

    private fun decode(file: String, width: Int): Bitmap? {
        val f = Library.shared.imageFile(file)
        val ext = file.substringAfterLast('.', "").lowercase()
        return if (!f.exists() || ext in UNSHOWN) null else runCatching {
            if (Build.VERSION.SDK_INT >= 28) {
                ImageDecoder.decodeBitmap(ImageDecoder.createSource(f)) { d, info, _ ->
                    val scale = min(1f, width.toFloat() * 1.5f / info.size.width)
                    d.setTargetSize(max(1, (info.size.width * scale).roundToInt()), max(1, (info.size.height * scale).roundToInt()))
                    d.allocator = ImageDecoder.ALLOCATOR_SOFTWARE
                }
            } else {
                val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
                BitmapFactory.decodeFile(f.path, bounds)
                var sample = 1
                while (bounds.outWidth / (sample * 2) >= width) sample *= 2
                BitmapFactory.decodeFile(f.path, BitmapFactory.Options().apply { inSampleSize = sample })
            }
        }.getOrNull()?.also { it.prepareToDraw() }
    }

    private fun crop(image: JsonObject): RectF {
        val c = image.obj("crop") ?: return RectF(0f, 0f, 1f, 1f)
        val x = (c.double("x") ?: 0.0).toFloat(); val y = (c.double("y") ?: 0.0).toFloat()
        return RectF(x, y, x + (c.double("width") ?: 1.0).toFloat(), y + (c.double("height") ?: 1.0).toFloat())
    }

    /** Where the image is drawn within a line `width` wide, from the line's top. */
    fun imageRect(image: JsonObject, width: Int): RectF {
        val file = image.str("file") ?: ""
        val max = image.double("maxWidth")?.let { dp(it.toFloat()) } ?: Float.MAX_VALUE
        val w = min(width.toFloat(), max)
        // The header's size, when there is one, so the line is as tall before the picture's decoded as after.
        // (Its picture starts decoding now, so it's usually ready by the time the line's drawn.)
        val size = header(file)?.also { bitmap(file, width) } ?: bitmap(file, width)?.let { it.width to it.height }
        val crop = crop(image)
        val h = if (size == null) dp(96f) else w * (size.second * crop.height()) / (size.first * crop.width()).coerceAtLeast(1f)
        val left = when (image.str("alignment")) { "center" -> (width - w) / 2; "right" -> width - w; else -> 0f }
        return RectF(left, 0f, left + w, h)
    }

    private fun drawImage(image: JsonObject, c: Canvas, x: Float, top: Float, width: Int) {
        val r = imageRect(image, width).apply { offset(x, top) }
        val bg = when (image.str("background")) {
            "white" -> 0xFFFFFFFF; "light" -> 0xFFD9D9D9; "gray" -> 0xFF8C8C8C; "dark" -> 0xFF404040; "black" -> 0xFF000000; else -> null
        }
        if (bg != null) { fill.color = bg.toInt(); c.drawRect(r, fill) }
        val file = image.str("file") ?: ""
        val bmp = bitmap(file, width)
        // Still being decoded: drawn when it's ready.
        if (bmp == null && file in loading) return
        if (bmp == null) {
            // Files Android can't show (TIFF, PDF, SVG, or missing) are kept as they are, and shown as their type.
            fill.style = Paint.Style.STROKE; fill.color = colors.outline; fill.strokeWidth = density
            c.drawRoundRect(r, dp(12f), dp(12f), fill)
            fill.style = Paint.Style.FILL
            label.textSize = dp(14f); label.color = colors.muted
            val type = (image.str("file") ?: "").substringAfterLast('.', "image").uppercase() + " image"
            c.drawText(type, r.centerX() - label.measureText(type) / 2, r.centerY(), label)
            return
        }
        val crop = crop(image)
        val src = Rect((crop.left * bmp.width).toInt(), (crop.top * bmp.height).toInt(), (crop.right * bmp.width).toInt(), (crop.bottom * bmp.height).toInt())
        c.drawBitmap(bmp, src, r, Paint(Paint.FILTER_BITMAP_FLAG))
    }

    // Tables: a Material data table, read-only for now.

    private class TableLayout(val columns: List<Float>, val rows: List<Float>, val cells: List<List<StaticLayout>>, val frozenRows: Int, val frozenColumns: Int) {
        val height get() = rows.sum().toInt() + 2
    }
    /** Tables laid out, by their JSON and the width they fit in. */
    private val tables = LruCache<Pair<JsonObject, Int>, TableLayout>(16)

    private fun cellText(t: JsonObject, r: Int, col: Int, text: String): String {
        if ('\uFFFC' !in text) return text
        val out = StringBuilder(text)
        val here = { key: String -> t.objects(key).filter { it.int("row") == r && it.int("column") == col } }
        val spelled = here("links").map { (it.int("location") ?: -1) to Links.displayTitle(it.str("title") ?: "", it.str("url") ?: "") } +
            here("widgets").map { (it.int("location") ?: -1) to markdown.widgetText(it) } +
            here("stamps").map { (it.int("location") ?: -1) to stampDisplay(parseDate(it.str("date")) ?: Instant.EPOCH, it.str("kind") ?: "now") }
        for ((loc, s) in spelled.filter { it.first in text.indices && text[it.first] == '\uFFFC' }.distinctBy { it.first }.sortedByDescending { it.first })
            out.replace(loc, loc + 1, s)
        return out.toString()
    }

    private fun table(t: JsonObject, paint: Paint): TableLayout = tables.get(t to blockWidth()) ?: run {
        val cells = t.array("cells")?.map { row -> (row as? JsonArray)?.map { (it as? JsonPrimitive)?.content ?: "" } ?: emptyList() }
            ?.takeIf { it.isNotEmpty() && it[0].isNotEmpty() } ?: listOf(listOf(""))
        val p = TextPaint(paint).apply { textSize = paint.textSize * 0.95f }
        val pad = dp(12f)
        val columnWidths = t.array("columnWidths")
        val natural = cells[0].indices.map { col ->
            ((columnWidths?.getOrNull(col) as? JsonPrimitive)?.doubleOrNull?.let { dp(it.toFloat()) }
                ?: cells.maxOf { row -> cellText(t, 0, col, row.getOrElse(col) { "" }).lines().maxOf { p.measureText(it) } }.coerceIn(dp(48f), dp(240f))) + pad * 2
        }
        // Wider than the note: every column narrows alike to fit, its text wrapping, down to a cell's padding and a little.
        val fit = blockWidth().toFloat() / natural.sum()
        val columns = if (fit >= 1f) natural else natural.map { max(it * fit, pad * 2 + dp(24f)) }
        val texts = cells.mapIndexed { r, row -> columns.indices.map { col -> cellText(t, r, col, row.getOrElse(col) { "" }) } }
        val layouts = texts.mapIndexed { r, row ->
            row.mapIndexed { col, s ->
                val tp = TextPaint(p).apply { if (r < (t.int("frozenRows") ?: 0)) typeface = Typeface.create(typeface, Typeface.BOLD) }
                StaticLayout.Builder.obtain(s, 0, s.length, tp, max(1, (columns[col] - pad * 2).toInt())).setAlignment(Layout.Alignment.ALIGN_NORMAL).build()
            }
        }
        val rowHeights = t.array("rowHeights")
        val rows = layouts.mapIndexed { r, row ->
            (rowHeights?.getOrNull(r) as? JsonPrimitive)?.doubleOrNull?.let { dp(it.toFloat()) } ?: (row.maxOf { it.height }.toFloat() + dp(16f)).coerceAtLeast(dp(40f))
        }
        TableLayout(columns, rows, layouts, t.int("frozenRows") ?: 0, t.int("frozenColumns") ?: 0).also { tables.put(t to blockWidth(), it) }
    }

    // shortcut: a table with too many columns to fit even narrowed is clipped at the note's edge; the table editor scrolls it.
    private fun drawTable(t: JsonObject, c: Canvas, x: Float, top: Float, paint: Paint) {
        val l = table(t, paint)
        val width = min(l.columns.sum(), availableWidth().toFloat())
        c.save()
        c.clipRect(x, top, x + width, top + l.height)
        fill.style = Paint.Style.FILL
        var y = top
        l.rows.forEachIndexed { r, h ->
            if (r < l.frozenRows) { fill.color = colors.tonal; c.drawRect(x, y, x + width, y + h, fill) }
            var cx = x
            l.columns.forEachIndexed { col, w ->
                if (col < l.frozenColumns && r >= l.frozenRows) { fill.color = colors.code; c.drawRect(cx, y, cx + w, y + h, fill) }
                val layout = l.cells[r][col]
                layout.paint.color = colors.onNote
                c.save()
                c.clipRect(cx, y, cx + w, y + h)
                c.translate(cx + dp(12f), y + dp(8f))
                layout.draw(c)
                c.restore()
                cx += w
            }
            y += h
            fill.color = colors.divider
            c.drawRect(x, y - density / 2, x + width, y + density / 2, fill)
        }
        if (l.frozenColumns in 1 until l.columns.size) {
            val fx = x + l.columns.take(l.frozenColumns).sum()
            c.drawRect(fx - density / 2, top, fx + density / 2, top + l.height, fill)
        }
        c.restore()
    }
}
