package app.gobynotes.android.format

import kotlinx.serialization.json.JsonObject

/** An object sitting on a U+FFFC in text. */
sealed class Obj {
    abstract val json: JsonObject
    data class Link(override val json: JsonObject) : Obj()
    data class Image(override val json: JsonObject) : Obj() {
        /** A new image, of the library's image file `file`. */
        constructor(file: String) : this(JsonObject(mapOf("file" to json(file), "alignment" to json("left"))))
    }
    data class Widget(override val json: JsonObject) : Obj()
    data class Table(override val json: JsonObject) : Obj()
    data class Stamp(override val json: JsonObject) : Obj()
    /** A Done section's header, or a copy of an item in one, from before checklist widgets, in a note that can only be read here. */
    data class Check(override val json: JsonObject) : Obj()
    /** A tag: `{name}` (specs/features/tags.md). */
    data class Tag(override val json: JsonObject) : Obj()
}

/** Text with per-character formatting and objects: just enough of NSAttributedString for the exports. */
class Styled(text: String) {
    /** `style` is the character's line's style, when it isn't body text: its `styles` entry without `line`, on every
     * character of the line, its line break included (as the Mac's `.stLineStyle`). */
    data class Attr(val bold: Boolean = false, val italic: Boolean = false, val strike: Boolean = false,
                    val highlight: String? = null, val obj: Obj? = null, val style: JsonObject? = null)

    val chars = StringBuilder(text)
    val attrs: MutableList<Attr> = MutableList(text.length) { Attr() }
    val length get() = chars.length
    override fun toString() = chars.toString()

    fun update(span: Span, change: (Attr) -> Attr) {
        val start = span.location.coerceIn(0, length)
        val end = span.end.coerceIn(start, length)
        for (i in start until end) attrs[i] = change(attrs[i])
    }

    /** Puts `obj` on its U+FFFC, if it's still there. */
    fun attach(location: Int?, obj: Obj) {
        if (location != null && location in 0 until length && chars[location] == '\uFFFC') attrs[location] = attrs[location].copy(obj = obj)
    }

    fun objects(): List<Pair<Int, Obj>> = attrs.mapIndexedNotNull { i, a -> a.obj?.let { i to it } }

    /** An empty last line's style, which has no characters to carry it (the Mac's `trailingLineStyle`). */
    var trailingStyle: JsonObject? = null

    private fun emptyLast(start: Int) = start == length && (length == 0 || chars[length - 1] == '\n')

    /** The style of the line starting at `start`, or null for body text. */
    fun lineStyle(start: Int): JsonObject? = if (emptyLast(start)) trailingStyle else attrs.getOrNull(start)?.style

    /** Gives the line holding `at` the style `style` (null: body text). */
    fun setLineStyle(at: Int, style: JsonObject?) {
        var a = at.coerceIn(0, length)
        while (a > 0 && chars[a - 1] != '\n') a--
        var b = a
        while (b < length && chars[b] != '\n') b++
        if (b < length) b++
        val kept = style?.let { JsonObject(it - "line") }
        if (emptyLast(a)) trailingStyle = kept
        for (i in a until b) attrs[i] = attrs[i].copy(style = kept)
    }

    /** Replaces a range with `text`, which takes the attributes at its start, less its object. */
    fun replace(location: Int, length: Int, text: String, attr: Attr = (attrs.getOrNull(location) ?: Attr()).copy(obj = null)) {
        chars.replace(location, location + length, text)
        repeat(length) { attrs.removeAt(location) }
        attrs.addAll(location, List(text.length) { attr })
    }

    /** Each object `spell` has words for written out as those words. */
    fun spellOut(spell: (Obj) -> String?, plain: Boolean = false) {
        for ((loc, obj) in objects().reversed()) {
            val text = spell(obj) ?: continue
            replace(loc, 1, text, if (plain) Attr() else attrs[loc].copy(obj = null))
        }
    }

    companion object {
        /** A note's text with its formatting and objects, as NoteDocument.attributedString builds it. */
        fun of(text: String, bold: List<Span>, italic: List<Span>, strike: List<Span>, highlights: List<Highlight>): Styled {
            val s = Styled(text)
            bold.forEach { s.update(it) { a -> a.copy(bold = true) } }
            italic.forEach { s.update(it) { a -> a.copy(italic = true) } }
            strike.forEach { s.update(it) { a -> a.copy(strike = true) } }
            highlights.forEach { h -> s.update(Span(h.location, h.length)) { a -> a.copy(highlight = h.color) } }
            return s
        }

        fun of(note: Note): Styled {
            val s = of(note.text, note.bold, note.italic, note.strikethrough, note.highlights)
            for ((at, o) in objectsOf(note)) s.attach(at, o)
            val starts = Note.lineStarts(note.text)
            for (style in note.styles) starts.getOrNull(style.int("line") ?: -1)?.let { s.setLineStyle(it, style) }
            return s
        }

        /** Each of the note's objects on its U+FFFC, if it's still there, in order; the last one for a character wins,
         * as on the Mac. */
        fun objectsOf(note: Note): List<Pair<Int, Obj>> {
            val text = note.text
            val at = HashMap<Int, Obj>()
            fun attach(o: JsonObject, obj: Obj) { o.int("location")?.takeIf { it in text.indices && text[it] == '\uFFFC' }?.let { at[it] = obj } }
            note.links.forEach { attach(it, Obj.Link(it)) }
            note.images.forEach { attach(it, Obj.Image(it)) }
            note.widgets.forEach { attach(it, Obj.Widget(it)) }
            note.tables.forEach { attach(it, Obj.Table(it)) }
            note.stamps.forEach { attach(it, Obj.Stamp(it)) }
            note.checklist.filter { it.str("kind") == "done" || (it.str("kind") == "copy" && it.str("id") != null) }
                .forEach { attach(it, Obj.Check(it)) }
            note.tags.forEach { attach(it, Obj.Tag(it)) }
            return at.entries.sortedBy { it.key }.map { it.key to it.value }
        }

        /**
         * [of], with each line's style written into its text as formatVersion 1 had it (markers, heading marks, and a
         * numbered item's `numlist` widget): what rich text for other apps shows ([NoteHtml]).
         */
        fun marked(note: Note): Styled {
            val s = of(note)
            val starts = Note.lineStarts(note.text)
            for (style in note.styles.sortedByDescending { it.int("line") ?: -1 }) {
                val start = starts.getOrNull(style.int("line") ?: -1) ?: continue
                var at = start
                while (at < s.length && s.chars[at] == '\t') at++
                val marker = when (style.str("style")) {
                    "heading" -> "#".repeat((style.int("level") ?: 1).coerceIn(1, HeadingParser.MAX_LEVEL)) + " "
                    "bullet" -> Marker.BULLET.text
                    "checklist" -> (if (style.bool("checked") == true) Marker.CHECKED else Marker.UNCHECKED).text
                    "quote" -> Marker.QUOTE.text
                    "numbered" -> Marker.NUMBERED.text
                    else -> continue
                }
                val attr = (s.attrs.getOrNull(at) ?: Attr()).copy(obj = null)
                s.replace(at, 0, marker, attr)
                if (marker == Marker.NUMBERED.text) {
                    val options = JsonObject(style.filterKeys { it == "start" || it == "format" })
                    s.attrs[at] = attr.copy(obj = Obj.Widget(JsonObject(mapOf("kind" to json("numlist")) +
                        (if (options.isEmpty()) emptyMap() else mapOf("numlist" to options)))))
                }
            }
            return s
        }
    }
}
