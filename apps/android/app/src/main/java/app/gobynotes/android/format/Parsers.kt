package app.gobynotes.android.format

// Ports of the Mac's LineParser, CodeParser, HeadingParser and TagParser
// (apps/macos/Sources/GobyCore), with the same names, so the two can be read side by side. What they answer about
// a whole text (fenced code blocks) is the Rust core's; what they answer about one line stays here, where it costs less
// than a call into the core (specs/initiatives/rust-core.md, step 5).
// Ranges are Spans: UTF-16 location and length.

/** A list marker or quote mark at the start of a line (after any indentation tabs). */
enum class Marker(val text: String) {
    BULLET("• "), UNCHECKED("[ ] "), CHECKED("[x] "), QUOTE("> "), NUMBERED("\uFFFC\u2002");

    val length get() = text.length
    val isCheckbox get() = this == UNCHECKED || this == CHECKED
}

/** The structural prefix of one paragraph: `\t* (marker)?`. */
data class LinePrefix(
    /** Paragraph range including its terminating newline, if any. */
    val paragraphRange: Span,
    /** End of the paragraph's text, before the newline. */
    val contentEnd: Int,
    val indent: Int,
    val marker: Marker?,
    /** The heading level (1…6), or 0. Every reader of a line's heading goes through this ([HeadingParser.level]). */
    val heading: Int = 0,
    /** How many characters the marker takes in the text: its text's length, or 0 for a style kept beside the text. */
    val markerLength: Int = marker?.length ?: 0,
) {
    val start get() = paragraphRange.location
    val markerLocation get() = start + indent
    val length get() = indent + markerLength
    val contentStart get() = start + length
    val contentRange get() = Span(contentStart, maxOf(0, contentEnd - contentStart))
}

/** A line's style kept beside the text rather than written into it. */
data class StoredStyle(val marker: Marker? = null, val heading: Int = 0)

/**
 * What [LineParser] reads lines from, where the text keeps styles beside it (the Mac's `LineSource`): the style kept for
 * the paragraph starting at `start`, or null to read it from the characters (formatVersion 1's form: markers and heading
 * marks, as pasted Markdown and table cells have them). Plain strings read them from their characters.
 */
interface LineSource {
    fun storedStyle(paragraphStart: Int): StoredStyle?
}

/** Text in formatVersion 2's form with its styles by paragraph start: what a [Note] holds, or a snapshot of the editor's. */
class StyledLines(val text: String, private val styleAt: Map<Int, StoredStyle>) : CharSequence by text, LineSource {
    override fun storedStyle(paragraphStart: Int) = styleAt[paragraphStart] ?: StoredStyle()
    override fun toString() = text
}

fun isNewline(c: Char) = c == '\n' || c == '\r' || c == '\u2028' || c == '\u2029'

/** The paragraph (with its line break) holding `location`, as NSString.paragraphRange finds it. */
fun paragraphRange(s: CharSequence, location: Int): Span {
    val loc = location.coerceIn(0, s.length)
    var start = loc
    while (start > 0 && !isNewline(s[start - 1])) start--
    var end = loc
    while (end < s.length && !isNewline(s[end])) end++
    if (end < s.length) end++
    return Span(start, end - start)
}

/** Every paragraph of `s` in order, each with its line break. */
fun paragraphs(s: CharSequence): List<Span> {
    val out = ArrayList<Span>()
    var loc = 0
    while (loc < s.length) {
        val p = paragraphRange(s, loc)
        out += p
        loc = p.end
    }
    return out
}

object LineParser {
    const val MAX_INDENT = 10

    fun parse(s: CharSequence, paragraphContaining: Int) = parse(s, paragraphRange(s, paragraphContaining))

    fun parse(s: CharSequence, paragraph: Span): LinePrefix {
        var contentEnd = paragraph.end
        while (contentEnd > paragraph.location && isNewline(s[contentEnd - 1])) contentEnd--
        var i = paragraph.location
        var indent = 0
        while (i < contentEnd && s[i] == '\t') { indent++; i++ }
        (s as? LineSource)?.storedStyle(paragraph.location)?.let { stored ->
            // List items are never headings.
            return LinePrefix(paragraph, contentEnd, indent, stored.marker, if (stored.marker == null) stored.heading else 0, 0)
        }
        val marker = markerAt(s, i, contentEnd)
        val start = i + (marker?.length ?: 0)
        val heading = if (marker == null) HeadingParser.level(s, start, contentEnd) else 0
        return LinePrefix(paragraph, contentEnd, indent, marker, heading)
    }

    fun markerAt(s: CharSequence, i: Int, end: Int): Marker? {
        if (i + 2 <= end && s[i] == '>' && s[i + 1] == ' ') return Marker.QUOTE
        if (i + 2 <= end && s[i] == '•' && s[i + 1] == ' ') return Marker.BULLET
        if (i + 2 <= end && s[i] == '\uFFFC' && s[i + 1] == '\u2002') return Marker.NUMBERED
        if (i + 4 <= end && s[i] == '[' && s[i + 2] == ']' && s[i + 3] == ' ') {
            return when (s[i + 1]) {
                ' ' -> Marker.UNCHECKED
                'x', 'X' -> Marker.CHECKED
                else -> null
            }
        }
        return null
    }

}

object CodeParser {
    /** Every complete fenced block, from its opening fence through its closing one: the Rust core's answer. */
    fun fencedBlocks(s: CharSequence): List<Span> =
        coreNote(s).use { core -> core.fencedBlocks().map { Span(it.location.toInt(), it.length.toInt()) } }

    /** Inline code spans in `range` (one paragraph's text), backticks included. */
    fun inlineSpans(s: CharSequence, range: Span): List<Span> {
        val runs = ArrayList<Span>()
        var i = range.location
        while (i < range.end) {
            if (s[i] != '`') { i++; continue }
            var j = i
            while (j < range.end && s[j] == '`') j++
            runs += Span(i, j - i)
            i = j
        }
        val spans = ArrayList<Span>()
        var k = 0
        while (k < runs.size) {
            val close = (k + 1 until runs.size).firstOrNull { runs[it].length == runs[k].length }
            if (close != null) { spans += Span(runs[k].location, runs[close].end - runs[k].location); k = close + 1 } else k++
        }
        return spans
    }

    /** Whether the paragraph starting at a location is in a fenced code block. */
    fun codeTest(s: CharSequence): (Int) -> Boolean {
        val blocks = fencedBlocks(s)
        return { loc -> blocks.any { loc >= it.location && loc < it.end } }
    }
}

object HeadingParser {
    const val MAX_LEVEL = 6

    /** The heading level (1…6) of a paragraph, or 0. List items are never headings. */
    @Suppress("UNUSED_PARAMETER")
    fun level(s: CharSequence, prefix: LinePrefix): Int = prefix.heading

    fun level(s: CharSequence, start: Int, end: Int): Int {
        var i = start
        while (i < end && s[i] == '#') i++
        val hashes = i - start
        return if (hashes in 1..MAX_LEVEL && i < end && s[i] == ' ') hashes else 0
    }

}

object TagParser {
    fun isNameCharacter(c: Char): Boolean {
        if (c == '_' || c == '-') return true
        if (c.isSurrogate()) return false
        return c.isLetterOrDigit() || Character.getType(c).let {
            it == Character.NON_SPACING_MARK.toInt() || it == Character.COMBINING_SPACING_MARK.toInt() || it == Character.ENCLOSING_MARK.toInt()
        }
    }

    fun key(name: String) = name.lowercase()
}

/**
 * The note as the Rust core sees it, made for `s`'s lines: each paragraph's style as [LineParser] reads it (kept beside
 * the text, or spelled by its marker or heading marks), as the Mac's `coreNote(lines:)`. A whole note has a fuller one
 * (`Note.coreNote`, `NoteContent.coreNote`). Close it when done.
 */
fun coreNote(s: CharSequence): uniffi.goby_core.OpenNote {
    val styles = paragraphs(s).map { para ->
        val p = LineParser.parse(s, para)
        val name = when (p.marker) {
            Marker.BULLET -> "bullet"
            Marker.UNCHECKED, Marker.CHECKED -> "checklist"
            Marker.QUOTE -> "quote"
            Marker.NUMBERED -> "numbered"
            null -> if (p.heading > 0) "heading" else "body"
        }
        uniffi.goby_core.ParagraphStyle(para.location.toUInt(), name, p.heading.toUInt(), false, null, false)
    }
    return uniffi.goby_core.OpenNote(s.toString(), styles)
}
