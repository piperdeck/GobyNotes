package app.stickler.android.format

import kotlinx.serialization.json.JsonObject
import java.math.BigDecimal
import java.math.RoundingMode
import java.text.BreakIterator
import java.util.Locale
import kotlin.math.abs
import kotlin.math.floor
import kotlin.math.log10
import kotlin.math.pow

// A line-by-line port of the Mac's WidgetEngine.swift (WidgetEngine, Numbers, MathLine, MathArea
// and MathExpression), keeping its names so the two can be read side by side. Ranges are Spans in
// UTF-16 units, as NSRanges are.

/** Rounds half away from zero, as Swift's `rounded()` does. */
fun rounded(x: Double): Double = if (x < 0) -floor(-x + 0.5) else floor(x + 0.5)

private fun Span.contains(loc: Int) = loc >= location && loc < end
private fun Span.intersects(o: Span) = maxOf(location, o.location) < minOf(end, o.end)
private fun union(a: Span, b: Span): Span { val s = minOf(a.location, b.location); return Span(s, maxOf(a.end, b.end) - s) }

/** The paragraphs of `range` in `s`, as NSString.paragraphs(in:) walks them. */
fun paragraphs(s: CharSequence, range: Span): List<Span> {
    val out = ArrayList<Span>()
    var loc = range.location
    val end = minOf(range.end, s.length)
    while (loc < end) {
        val p = paragraphRange(s, loc)
        if (p.end <= loc) break
        out += p
        loc = p.end
    }
    return out
}

/** The pieces of `range` outside `code`. */
fun CodeParser.outside(code: List<Span>, range: Span): List<Span> {
    val pieces = ArrayList<Span>()
    var loc = range.location
    for (c in code) {
        if (!c.intersects(range)) continue
        if (c.location > loc) pieces += Span(loc, c.location - loc)
        loc = maxOf(loc, c.end)
    }
    if (loc < range.end) pieces += Span(loc, range.end - loc)
    return pieces
}

/** What a `:count` counts, and what it leaves out. */
data class CountOptions(
    val mode: String = "words", val whitespace: Boolean = true, val punctuation: Boolean = true,
    val blankLines: Boolean = false, val pattern: String = "", val ignoreCase: Boolean = false,
    val ignoreHeadings: Boolean = false, val ignoreCode: Boolean = false, val ignoreCollapsed: Boolean = false,
    val ignoreTables: Boolean = false,
) {
    companion object {
        fun of(o: JsonObject?): CountOptions {
            val d = CountOptions()
            o ?: return d
            return CountOptions(o.str("mode") ?: if (o.bool("characters") == true) "characters" else "words",
                o.bool("whitespace") ?: d.whitespace, o.bool("punctuation") ?: d.punctuation, o.bool("blankLines") ?: d.blankLines,
                o.str("pattern") ?: d.pattern, o.bool("ignoreCase") ?: d.ignoreCase, o.bool("ignoreHeadings") ?: d.ignoreHeadings,
                o.bool("ignoreCode") ?: d.ignoreCode, o.bool("ignoreCollapsed") ?: d.ignoreCollapsed, o.bool("ignoreTables") ?: d.ignoreTables)
        }
    }
}

/** How a `:math` shows its answers, and what it leaves out. */
data class MathOptions(val fractions: Boolean = false, val improper: Boolean = false, val ignoreHeadings: Boolean = true) {
    companion object {
        fun of(o: JsonObject?): MathOptions {
            val d = MathOptions()
            o ?: return d
            return MathOptions(o.bool("fractions") ?: d.fractions, o.bool("improper") ?: d.improper, o.bool("ignoreHeadings") ?: d.ignoreHeadings)
        }
    }
}

/** What a `:sum` adds up. */
data class SumOptions(
    val endOfLine: Boolean = false, val ignoreTables: Boolean = true, val ignoreCode: Boolean = true,
    val ignoreQuotes: Boolean = true, val ignoreHeadings: Boolean = false, val ignoreCollapsed: Boolean = false,
) {
    companion object {
        fun of(o: JsonObject?): SumOptions {
            val d = SumOptions()
            o ?: return d
            return SumOptions(o.bool("endOfLine") ?: d.endOfLine, o.bool("ignoreTables") ?: d.ignoreTables, o.bool("ignoreCode") ?: d.ignoreCode,
                o.bool("ignoreQuotes") ?: d.ignoreQuotes, o.bool("ignoreHeadings") ?: d.ignoreHeadings, o.bool("ignoreCollapsed") ?: d.ignoreCollapsed)
        }
    }
}

object WidgetEngine {
    data class Widget(
        val location: Int, val kind: String, val direction: String,
        val count: CountOptions = CountOptions(), val math: MathOptions = MathOptions(), val sum: SumOptions = SumOptions(),
    ) {
        companion object {
            /** A widget as a note saves it, at `location` in the text. */
            fun of(json: JsonObject, location: Int) = Widget(location, json.str("kind") ?: "", json.str("direction") ?: "down",
                CountOptions.of(json.obj("count")), MathOptions.of(json.obj("math")), SumOptions.of(json.obj("sum")))
        }
    }

    data class Term(val range: Span, val isPlaceholder: Boolean)
    data class Variable(val name: String, val value: Double, val line: Int, val area: Span) { val key get() = name.lowercase() }
    data class TableSpot(val table: Int, val row: Int, val column: Int, val range: Span)
    data class Highlight(val range: Span, val sums: List<Int>)
    data class Answer(val location: Int, val text: String, val value: Double? = null, val line: Span? = null)

    class Results {
        /** What each widget shows, by its location. */
        val values = HashMap<Int, String>()
        var highlights: List<Highlight> = emptyList()
        var tableHighlights: Map<TableSpot, List<Int>> = emptyMap()
        val answers = ArrayList<Answer>()
        val answerSums = HashMap<Int, MutableList<Int>>()
        val variables = ArrayList<Variable>()
        var terms: List<Term> = emptyList()
        val mathAreas = ArrayList<Span>()
    }

    /** `tables` holds the text of each table's cells, by the table's location. `folded` is the text hidden in collapsed sections. */
    fun evaluate(s: CharSequence, widgets: List<Widget>, tables: Map<Int, List<List<String>>> = emptyMap(), folded: List<Span> = emptyList()): Results {
        val results = Results()
        if (widgets.isEmpty()) return results
        val sorted = widgets.sortedBy { it.location }
        val ends = sorted.filter { it.kind == "end" }.map { it.location }

        // Math first, so sums can add up its answers.
        val terms = ArrayList<Term>()
        for (widget in sorted.filter { it.kind == "math" }) {
            val range = sightline(widget, ends, s)
            val area = MathArea.evaluate(s, range, widget.math)
            results.mathAreas += range
            results.answers += area.answers
            results.variables += area.variables
            terms += area.terms
        }
        // Two math areas can see the same line.
        val answersSeen = HashSet<Int>()
        val answered = results.answers.filter { it.value != null && answersSeen.add(it.location) }

        val codeBlocks = if (sorted.any { it.kind == "sum" }) CodeParser.fencedBlocks(s) else emptyList()

        val seen = LinkedHashMap<Span, MutableList<Int>>()
        val tableSeen = LinkedHashMap<TableSpot, MutableList<Int>>()
        for (widget in sorted) {
            val range = sightline(widget, ends, s)
            when (widget.kind) {
                "sum" -> {
                    val options = widget.sum
                    val numbers = ArrayList<Numbers.Found>()
                    for (para in paragraphs(s, range)) {
                        if (options.ignoreCode && codeBlocks.any { it.contains(para.location) }) continue
                        if (options.ignoreCollapsed && folded.any { it.contains(para.location) }) continue
                        val prefix = LineParser.parse(s, para)
                        if (options.ignoreHeadings && HeadingParser.marksRange(s, prefix) != null) continue
                        // A math answer is a number at the end of its line, like any other.
                        val answer = answered.firstOrNull { para.contains(it.location) }
                        val found = sumNumbers(s, prefix.contentRange, options, endsWithNumber = answer != null).toMutableList()
                        for (n in found) seen.getOrPut(n.range) { ArrayList() } += widget.location
                        if (answer != null) {
                            results.answerSums.getOrPut(answer.location) { ArrayList() } += widget.location
                            val value = answer.value ?: 0.0
                            val written = Numbers.format(value)
                            val decimals = written.indexOf('.').let { if (it < 0) 0 else written.length - it - 1 }
                            found += Numbers.Found(Span(answer.location, 0), value, decimals)
                        }
                        numbers += found
                    }
                    // Tables' cells, when the sum looks in them.
                    if (!options.ignoreTables) {
                        for ((location, rows) in tables) {
                            if (!range.contains(location) || (options.ignoreCollapsed && folded.any { it.contains(location) })) continue
                            rows.forEachIndexed { r, row ->
                                row.forEachIndexed { c, text ->
                                    var at = 0
                                    while (at < text.length) {
                                        val line = paragraphRange(text, at)
                                        at = line.end
                                        var end = line.end
                                        while (end > line.location && isNewline(text[end - 1])) end--
                                        for (n in sumNumbers(text, Span(line.location, end - line.location), options)) {
                                            numbers += n
                                            tableSeen.getOrPut(TableSpot(location, r, c, n.range)) { ArrayList() } += widget.location
                                        }
                                    }
                                }
                            }
                        }
                    }
                    results.values[widget.location] = Numbers.formatSum(numbers)
                }
                // A regex that doesn't compile counts nothing.
                "count" -> results.values[widget.location] = count(s, range, widget.count, tables, folded)?.let(Numbers::grouped) ?: "?"
            }
        }
        results.highlights = seen.map { Highlight(it.key, it.value) }.sortedBy { it.range.location }
        results.tableHighlights = tableSeen
        results.answers.sortBy { it.location }
        // Two math areas can see the same line.
        val termsSeen = HashSet<Int>()
        results.terms = terms.sortedBy { it.range.location }.filter { termsSeen.add(it.range.location) }
        return results
    }

    /** The numbers a sum adds up in one line's text: all of them, or only the one that ends the line. */
    fun sumNumbers(s: CharSequence, line: Span, options: SumOptions, endsWithNumber: Boolean = false): List<Numbers.Found> {
        var found = Numbers.find(s, line)
        if (options.endOfLine) {
            if (endsWithNumber) return emptyList()
            // Only a number with nothing after it but spaces or closing punctuation.
            val last = found.lastOrNull() ?: return emptyList()
            val rest = s.substring(last.range.end, line.end)
            if (!rest.all { it.isWhitespace() || it in ".,;:!?)]}%\"”'’`" }) return emptyList()
            found = listOf(last)
        }
        val excluded = ArrayList<Span>()
        if (options.ignoreCode) excluded += CodeParser.inlineSpans(s, line)
        if (options.ignoreQuotes) excluded += quotedSpans(s, line)
        return found.filter { n -> excluded.none { it.intersects(n.range) } }
    }

    /** The stretches of `range` in double quotation marks, straight or curly, marks included. */
    fun quotedSpans(s: CharSequence, range: Span): List<Span> {
        val spans = ArrayList<Span>()
        var open: Int? = null
        var curly = false
        for (i in range.location until range.end) {
            when (s[i]) {
                '"' -> { val start = open
                    if (start != null && !curly) { spans += Span(start, i + 1 - start); open = null }
                    else if (start == null) { open = i; curly = false } }
                '“' -> if (open == null) { open = i; curly = true }
                '”' -> { val start = open; if (start != null && curly) { spans += Span(start, i + 1 - start); open = null } }
            }
        }
        return spans
    }

    private fun vertical(direction: String) = if (direction == "up" || direction == "left") "up" else "down"

    /** The text a widget can see: whole paragraphs, from beside it to the end of the note or the nearest `:end` in its direction. */
    fun sightline(widget: Widget, ends: List<Int>, s: CharSequence): Span {
        val own = paragraphRange(s, widget.location)
        if (widget.direction == "both") {
            return union(sightline(widget.copy(direction = "up"), ends, s), sightline(widget.copy(direction = "down"), ends, s))
        }
        return if (vertical(widget.direction) == "down") {
            val start = own.end
            val stop = ends.firstOrNull { it > widget.location }?.let { paragraphRange(s, it).location } ?: s.length
            Span(start, maxOf(0, stop - start))
        } else {
            val stop = own.location
            val start = ends.lastOrNull { it < widget.location }?.let { paragraphRange(s, it).end } ?: 0
            Span(start, maxOf(0, stop - start))
        }
    }

    private fun isPunctuation(cp: Int) = when (Character.getType(cp).toByte()) {
        Character.CONNECTOR_PUNCTUATION, Character.DASH_PUNCTUATION, Character.START_PUNCTUATION, Character.END_PUNCTUATION,
        Character.INITIAL_QUOTE_PUNCTUATION, Character.FINAL_QUOTE_PUNCTUATION, Character.OTHER_PUNCTUATION -> true
        else -> false
    }

    private fun isSymbol(cp: Int) = when (Character.getType(cp).toByte()) {
        Character.MATH_SYMBOL, Character.CURRENCY_SYMBOL, Character.MODIFIER_SYMBOL, Character.OTHER_SYMBOL -> true
        else -> false
    }

    /** Each grapheme of `text`, as Swift's Characters. */
    private fun graphemes(text: String): List<String> {
        val it = BreakIterator.getCharacterInstance()
        it.setText(text)
        val out = ArrayList<String>()
        var start = it.first()
        var end = it.next()
        while (end != BreakIterator.DONE) { out += text.substring(start, end); start = end; end = it.next() }
        return out
    }

    /** What a `:count` counts in `range`; null for a regex that doesn't compile. */
    fun count(s: CharSequence, range: Span, options: CountOptions, tables: Map<Int, List<List<String>>> = emptyMap(), folded: List<Span> = emptyList()): Int? {
        val lines = countedLines(s, range, options, tables, folded)
        // Widgets, images and links aren't words, sentences or matches, but they do part words.
        val text = lines.joinToString("\n").replace('￼', ' ')
        return when (options.mode) {
            // A line break ends a sentence, as it does in ICU; the JVM's own breaker doesn't know that.
            "sentences" -> text.split('\n').sumOf { line -> pieces(line, BreakIterator.getSentenceInstance(Locale.ROOT)) { p -> p.any { it.isLetterOrDigit() } } }
            "lines" -> lines.count { options.blankLines || !it.all(Char::isWhitespace) }
            "characters" -> graphemes(lines.joinToString("")).count { g ->
                val cp = g.codePointAt(0)
                when {
                    isNewline(g[0]) || g[0] == '￼' -> false
                    Character.isWhitespace(cp) || Character.isSpaceChar(cp) -> options.whitespace
                    isPunctuation(cp) || isSymbol(cp) -> options.punctuation
                    else -> true
                }
            }
            "regex" -> {
                if (options.pattern.isEmpty()) return null
                val flags = java.util.regex.Pattern.MULTILINE or (if (options.ignoreCase) java.util.regex.Pattern.CASE_INSENSITIVE or java.util.regex.Pattern.UNICODE_CASE else 0)
                val regex = runCatching { java.util.regex.Pattern.compile(options.pattern, flags) }.getOrNull() ?: return null
                // Empty matches (`a*` between letters) aren't anything to count.
                val m = regex.matcher(text)
                var n = 0
                while (m.find()) if (m.end() > m.start()) n++
                n
            }
            else -> pieces(text, BreakIterator.getWordInstance(Locale.ROOT)) { p -> p.any { it.isLetterOrDigit() } }
        }
    }

    private fun pieces(text: String, iterator: BreakIterator, counting: (String) -> Boolean): Int {
        iterator.setText(text)
        var count = 0
        var start = iterator.first()
        var end = iterator.next()
        while (end != BreakIterator.DONE) {
            if (counting(text.substring(start, end))) count++
            start = end
            end = iterator.next()
        }
        return count
    }

    /**
     * The text of each paragraph in `range`, leaving out indentation, list markers, heading marks,
     * line breaks and widgets, and headings, code, collapsed sections or tables as `options` says.
     * A table's cells follow its line, each line of a cell a line of its own.
     */
    fun countedLines(s: CharSequence, range: Span, options: CountOptions, tables: Map<Int, List<List<String>>> = emptyMap(), folded: List<Span> = emptyList()): List<String> {
        if (range.length <= 0) return emptyList()
        val blocks = if (options.ignoreCode) CodeParser.fencedBlocks(s) else emptyList()
        val lines = ArrayList<String>()
        fun add(text: String) {
            // A line of nothing but widgets isn't a line at all, even a blank one.
            if (text.contains('￼') && text.all { it == '￼' || it.isWhitespace() }) return
            lines += text
        }
        fun kept(t: CharSequence, content: Span) =
            (if (options.ignoreCode) CodeParser.outside(CodeParser.inlineSpans(t, content), content) else listOf(content))
                .joinToString("") { t.substring(it.location, it.end) }.trim(::isNewline)
        for (para in paragraphs(s, range)) {
            if (options.ignoreCollapsed && folded.any { it.contains(para.location) }) continue
            val prefix = LineParser.parse(s, para)
            var start = maxOf(prefix.contentStart, range.location)
            val marks = HeadingParser.marksRange(s, prefix)
            if (marks != null) {
                if (options.ignoreHeadings) continue
                start = maxOf(start, marks.end)
            }
            if (blocks.any { it.contains(para.location) }) continue
            val end = minOf(prefix.contentEnd, range.end)
            val content = Span(start, maxOf(0, end - start))
            add(kept(s, content))
            if (options.ignoreTables) continue
            for ((location, rows) in tables.toSortedMap()) {
                if (!content.contains(location)) continue
                for (cell in rows.flatten()) for (line in paragraphs(cell)) add(kept(cell, LineParser.parse(cell, line).contentRange))
            }
        }
        return lines
    }
}

object Numbers {
    data class Found(val range: Span, val value: Double, val decimals: Int)

    /**
     * A number standing on its own: not part of a word ("H2O", "v2") or another number. A minus
     * sign counts when nothing is right before it. Thousands may be grouped with commas.
     */
    private val pattern = Regex("""(?<![\p{L}\p{N}_.])(?:-(?=\.?\d))?(?:\d{1,3}(?:,\d{3})+(?!\d)|\d+)?(?:\.\d+)?(?<=\d)(?![\p{N}])""")

    fun find(s: CharSequence, range: Span): List<Found> {
        if (range.length <= 0) return emptyList()
        // Opaque bounds, as NSRegularExpression's are: nothing outside `range` is looked at.
        val m = pattern.toPattern().matcher(s).region(range.location, range.end)
        val out = ArrayList<Found>()
        while (m.find()) {
            val text = m.group()
            val value = text.replace(",", "").toDoubleOrNull() ?: continue
            val decimals = text.indexOf('.').let { if (it < 0) 0 else text.length - it - 1 }
            out += Found(Span(m.start(), m.end() - m.start()), value, decimals)
        }
        return out
    }

    fun formatSum(numbers: List<Found>): String = format(numbers.sumOf { it.value }, decimals = minOf(6, numbers.maxOfOrNull { it.decimals } ?: 0))

    /** With exactly `decimals` places, or up to `maxDecimals` when `decimals` is null. Rounds half up, as the Mac's NumberFormatter does. */
    fun format(value: Double, decimals: Int? = null, maxDecimals: Int = 10): String {
        if (!value.isFinite()) return value.toString()
        // From the shortest decimal that reads back as `value`, as the Mac's formatter rounds.
        var d = BigDecimal(value.toString()).setScale(decimals ?: maxDecimals, RoundingMode.HALF_UP)
        if (decimals == null) d = d.stripTrailingZeros().let { if (it.scale() < 0) it.setScale(0) else it }
        val plain = d.abs().toPlainString()
        val whole = plain.substringBefore('.')
        val fraction = plain.substringAfter('.', "")
        val grouped = whole.reversed().chunked(3).joinToString(",").reversed()
        var text = (if (d.signum() < 0) "-" else "") + grouped + (if (fraction.isNotEmpty()) ".$fraction" else "")
        // Rounding can leave "-0" or "-0.00".
        if (text.startsWith("-") && text.drop(1).all { it == '0' || it == '.' || it == ',' }) text = text.drop(1)
        return text
    }

    fun grouped(n: Int) = format(n.toDouble(), decimals = 0)

    const val SCIENTIFIC_FROM = 1e15
    const val SCIENTIFIC_BELOW = 1e-5

    /** A math answer: in full, or as `1.2346 × 10^20` when it's so big or so small that the full number would be a wall of zeros. */
    fun formatAnswer(value: Double): String {
        val magnitude = abs(value)
        if (!(magnitude >= SCIENTIFIC_FROM || (magnitude > 0 && magnitude < SCIENTIFIC_BELOW))) return format(value)
        var exponent = floor(log10(magnitude)).toInt()
        var mantissa = value / 10.0.pow(exponent)
        // Rounding the mantissa can carry it to 10.
        if (abs(rounded(mantissa * 10_000) / 10_000) >= 10) {
            mantissa /= 10
            exponent += 1
        }
        return format(mantissa, maxDecimals = 4) + " × 10^" + exponent
    }

    /** `value` as a fraction n/d in lowest terms, when it is one with a denominator from 2 to `maxDenominator`. */
    fun fraction(value: Double, maxDenominator: Int = 10_000): Pair<Int, Int>? {
        if (!value.isFinite() || abs(value) >= 1e12 || value == Math.rint(value)) return null
        // Continued fraction convergents of |value|.
        val x = abs(value)
        var h0 = 0L; var h1 = 1L; var k0 = 1L; var k1 = 0L
        var rest = x
        repeat(40) {
            val a = floor(rest).toLong()
            val h2 = a * h1 + h0
            val k2 = a * k1 + k0
            if (k2 > maxDenominator) return null
            h0 = h1; h1 = h2; k0 = k1; k1 = k2
            if (abs(h1.toDouble() / k1.toDouble() - x) <= 1e-9 * maxOf(1.0, x)) {
                return if (k1 > 1) Pair((if (value < 0) -h1 else h1).toInt(), k1.toInt()) else null
            }
            val frac = rest - a
            if (frac <= 1e-12) return null
            rest = 1 / frac
        }
        return null
    }
}

/**
 * A line of a math area, read by its `:=`: `names := values` declares variables, and any other
 * line ending in `=` asks for its answer. Ranges are in the note's text, each without the spaces around it.
 */
class MathLine(s: CharSequence, prefix: LinePrefix) {
    var isDeclaration = false
    var names: List<Span> = emptyList()
    var assignment: Span? = null
    var values: List<Span> = emptyList()
    var expression: Span? = null
    var asks = false

    init {
        var start = prefix.contentStart
        // A heading's marks aren't part of the math.
        HeadingParser.marksRange(s, prefix)?.let { start = maxOf(start, it.end) }
        var end = prefix.contentEnd
        while (end > start && isSpace(s[end - 1])) end--
        if (end > start && s[end - 1] == '=' && (end - 1 == start || s[end - 2] != ':')) {
            asks = true
            end--
        }
        val whole = Span(start, end - start)
        val assign = s.indexOf(":=", start).takeIf { it >= 0 && it + 2 <= end }
        if (assign == null) {
            expression = trimmed(s, whole)
        } else {
            isDeclaration = true
            assignment = Span(assign, 2)
            names = split(s, Span(start, assign - start), digitGrouping = false)
            val right = Span(assign + 2, end - assign - 2)
            if (trimmed(s, right).length > 0) {
                values = split(s, right, digitGrouping = true)
                // `1,2` for two names is two values, though a comma between digits groups them.
                if (values.size < names.size) {
                    val every = split(s, right, digitGrouping = false)
                    if (every.size == names.size) values = every
                }
            }
        }
    }

    /** Which name the caret at `location` (before the `:=`) is in. */
    fun nameIndex(location: Int) = names.indexOfLast { it.location <= location }.coerceAtLeast(0)

    companion object {
        fun isSpace(c: Char) = c == ' ' || c == '\t'

        fun trimmed(s: CharSequence, range: Span): Span {
            var a = range.location
            var b = range.end
            while (a < b && isSpace(s[a])) a++
            while (b > a && isSpace(s[b - 1])) b--
            return Span(a, b - a)
        }

        /** `range` cut at its commas outside parentheses, each piece trimmed. With `digitGrouping`, a comma between two digits groups them instead. */
        fun split(s: CharSequence, range: Span, digitGrouping: Boolean): List<Span> {
            fun isDigit(i: Int) = i >= range.location && i < range.end && s[i] in '0'..'9'
            val pieces = ArrayList<Span>()
            var pieceStart = range.location
            var depth = 0
            for (i in range.location until range.end) {
                when (s[i]) {
                    '(' -> depth++
                    ')' -> depth--
                    ',' -> if (depth <= 0 && !(digitGrouping && isDigit(i - 1) && isDigit(i + 1))) {
                        pieces += trimmed(s, Span(pieceStart, i - pieceStart))
                        pieceStart = i + 1
                    }
                }
            }
            pieces += trimmed(s, Span(pieceStart, range.end - pieceStart))
            return pieces
        }
    }
}

object MathArea {
    class Result {
        val answers = ArrayList<WidgetEngine.Answer>()
        val variables = ArrayList<WidgetEngine.Variable>()
        val terms = ArrayList<WidgetEngine.Term>()
    }

    /** An empty slot in a math line, left by a chosen operation for a number to be typed in. */
    const val PLACEHOLDER = "□"

    /**
     * Walks the lines a math widget can see, top to bottom. `name := expression` sets a variable,
     * and a line ending in `=` gets its answer drawn after it. A line still holding an empty slot
     * gets no answer yet. A declaration whose values don't match its names gets `err`.
     */
    fun evaluate(s: CharSequence, range: Span, options: MathOptions = MathOptions()): Result {
        val result = Result()
        val variables = HashMap<String, Double>()
        for (para in paragraphs(s, range)) {
            val prefix = LineParser.parse(s, para)
            if (prefix.isContentEmpty) continue
            if (options.ignoreHeadings && HeadingParser.marksRange(s, prefix) != null) continue
            val placeholders = placeholderRanges(s, prefix.contentRange)
            result.terms += placeholders.map { WidgetEngine.Term(it, true) }
            val line = MathLine(s, prefix)
            // What this line can use: the variables set before it.
            val known = HashMap(variables)
            fun terms(piece: Span) = MathExpression.termRanges(s.substring(piece.location, piece.end), known)
                .map { WidgetEngine.Term(Span(piece.location + it.location, it.length), false) }
            val answerAt = prefix.contentEnd - 1

            if (line.isDeclaration) {
                val names = line.names.map { MathExpression.variableName(s.substring(it.location, it.end)) }
                // The names being set, and the values' numbers and variables, are Tabbed to.
                line.names.forEachIndexed { i, name -> if (names[i] != null) result.terms += WidgetEngine.Term(name, false) }
                for (v in line.values) result.terms += terms(v)
                val values = line.values.map { MathExpression.evaluate(s.substring(it.location, it.end), known) }
                // Still being typed: a slot to fill, or a name or value not there yet.
                val typing = placeholders.isNotEmpty() || line.values.isEmpty() || (line.names + line.values).any { it.length == 0 }
                if (line.values.size != line.names.size) {
                    if (!typing) result.answers += WidgetEngine.Answer(answerAt, "err")
                    continue
                }
                names.forEachIndexed { i, name ->
                    val value = values[i]
                    if (name == null || value == null) return@forEachIndexed
                    variables[name] = value
                    val spelled = s.substring(line.names[i].location, line.names[i].end).split(Regex("\\s+")).filter { it.isNotEmpty() }.joinToString(" ")
                    val first = result.variables.firstOrNull { it.key == name }?.name ?: spelled
                    result.variables += WidgetEngine.Variable(first, value, para.location, range)
                }
                if (line.asks && placeholders.isEmpty()) {
                    val worked = values.filterNotNull()
                    result.answers += if (worked.size == values.size && names.all { it != null }) {
                        WidgetEngine.Answer(answerAt, worked.joinToString(", ") { answer(it, options) },
                            if (worked.size == 1) worked[0] else null, if (worked.size == 1) prefix.contentRange else null)
                    } else WidgetEngine.Answer(answerAt, "err")
                }
                continue
            }

            // Any other line is worked out when it ends in `=`.
            if (!line.asks) continue
            val expression = line.expression!!
            result.terms += terms(expression)
            if (placeholders.isNotEmpty()) continue
            val value = MathExpression.evaluate(s.substring(expression.location, expression.end), known)
            result.answers += WidgetEngine.Answer(answerAt, value?.let { answer(it, options) } ?: "err", value, prefix.contentRange)
        }
        return result
    }

    fun placeholderRanges(s: CharSequence, range: Span): List<Span> {
        val found = ArrayList<Span>()
        var i = s.indexOf(PLACEHOLDER, range.location)
        while (i >= 0 && i < range.end) { found += Span(i, 1); i = s.indexOf(PLACEHOLDER, i + 1) }
        return found
    }

    /** How an answer is shown: `3.25 (3 + 1/4)` (`-2 - 1/3` below zero), or `3.25 (13/4)` as an improper fraction. */
    fun answer(value: Double, options: MathOptions): String {
        val decimal = Numbers.formatAnswer(value)
        if (!options.fractions) return decimal
        val (n, d) = Numbers.fraction(value) ?: return decimal
        if (options.improper || abs(n) <= d) return "$decimal ($n/$d)"
        return "$decimal (${n / d} ${if (n < 0) "-" else "+"} ${abs(n % d)}/$d)"
    }
}

/** Arithmetic: + − × ÷, ^, %, ! (factorial), parentheses, variables, a few functions and pi. */
object MathExpression {
    sealed class Token {
        data class Num(val value: Double) : Token()
        data class Word(val text: String) : Token()
        data class Op(val c: Char) : Token()
        object Open : Token()
        object Close : Token()
    }

    private class Scanned(val token: Token, val start: Int, val end: Int)

    val functions: Map<String, (Double) -> Double> = mapOf(
        "sqrt" to { x -> kotlin.math.sqrt(x) }, "abs" to { x -> abs(x) },
        "round" to ::rounded,
        "floor" to { x -> floor(x) }, "ceil" to { x -> kotlin.math.ceil(x) }, "ln" to { x -> kotlin.math.ln(x) },
        "log" to { x -> log10(x) }, "exp" to { x -> kotlin.math.exp(x) }, "sin" to { x -> kotlin.math.sin(x) },
        "cos" to { x -> kotlin.math.cos(x) }, "tan" to { x -> kotlin.math.tan(x) },
    )

    val constants = mapOf("pi" to Math.PI, "π" to Math.PI)

    /** n! for a whole number from 0 up (past 170! it's too big to hold, so null). */
    fun factorial(n: Double): Double? {
        if (n < 0 || n != Math.rint(n) || n > 170) return null
        var product = 1.0
        var i = 2.0
        while (i <= n) { product *= i; i += 1 }
        return product
    }

    private fun isNumber(c: Char) = when (Character.getType(c).toByte()) {
        Character.DECIMAL_DIGIT_NUMBER, Character.LETTER_NUMBER, Character.OTHER_NUMBER -> true
        else -> false
    }

    /** A variable's name in its canonical form (lowercased, single spaces), if `text` is one. */
    fun variableName(text: String): String? {
        val words = text.split(Regex("\\s+")).filter { it.isNotEmpty() }.map { it.lowercase() }
        val first = words.firstOrNull()?.firstOrNull() ?: return null
        if (!(first.isLetter() || first == '_') || !words.all { w -> w.all { it.isLetter() || isNumber(it) || it == '_' } }) return null
        val name = words.joinToString(" ")
        return if (functions[name] == null) name else null
    }

    fun tokenize(text: String): List<Token>? = scan(text, lenient = false)?.map { it.token }

    /** Where the numbers in `text` are, as math reads them. */
    fun numberRanges(text: String): List<Span> = termRanges(text, emptyMap())

    /** Where the numbers in `text` are, and the names of `variables` it uses: the longest run of words that names a variable is one name. */
    fun termRanges(text: String, variables: Map<String, Double>): List<Span> {
        val tokens = scan(text, lenient = true) ?: emptyList()
        val found = ArrayList<Span>()
        var i = 0
        while (i < tokens.size) {
            when (tokens[i].token) {
                is Token.Num -> {
                    // A number after a word is part of a name (`x 1`).
                    if (i == 0 || tokens[i - 1].token !is Token.Word) found += Span(tokens[i].start, tokens[i].end - tokens[i].start)
                    i++
                }
                is Token.Word -> {
                    val words = ArrayList<String>()
                    var j = i
                    while (j < tokens.size) { val t = tokens[j].token as? Token.Word ?: break; words += t.text; j++ }
                    val count = (words.size downTo 1).firstOrNull { variables[words.subList(0, it).joinToString(" ")] != null }
                    if (count != null) found += Span(tokens[i].start, tokens[i + count - 1].end - tokens[i].start)
                    i += count ?: 1
                }
                else -> i++
            }
        }
        return found
    }

    /** How tightly an expression holds together, loosest first. */
    enum class Binding { SUM, PRODUCT, NEGATED, POWER, POSTFIX, ATOM }

    /** How tightly `text` holds together: by the loosest operator outside its parentheses. Empty slots count as numbers. */
    fun binding(text: String): Binding {
        val tokens = scan(text.replace(MathArea.PLACEHOLDER, "1"), lenient = true)?.map { it.token } ?: emptyList()
        var loosest = Binding.ATOM
        var depth = 0
        tokens.forEachIndexed { i, token ->
            when {
                token == Token.Open -> depth++
                token == Token.Close -> depth--
                token is Token.Op && depth == 0 -> {
                    val c = token.c
                    val unary = (c == '-' || c == '+') && (i == 0 || isOperatorLike(tokens[i - 1]))
                    val level = when {
                        unary -> Binding.NEGATED
                        c == '+' || c == '-' -> Binding.SUM
                        c == '*' || c == '/' -> Binding.PRODUCT
                        c == '^' -> Binding.POWER
                        else -> Binding.POSTFIX
                    }
                    if (level < loosest) loosest = level
                }
            }
        }
        return loosest
    }

    /** Whether `inserted`, put between `before` and `after`, needs parentheses to be worked out as one piece. */
    fun needsParentheses(inserted: String, before: String, after: String): Boolean {
        val left = scan(before, lenient = true)?.map { it.token } ?: emptyList()
        val right = scan(after, lenient = true)?.map { it.token } ?: emptyList()
        var needed = Binding.SUM
        (left.lastOrNull() as? Token.Op)?.c?.let { c ->
            val unary = left.size == 1 || isOperatorLike(left[left.size - 2])
            val wants = when {
                (c == '-' || c == '+') && unary -> Binding.NEGATED
                c == '+' -> Binding.SUM
                c == '-' || c == '*' -> Binding.PRODUCT
                c == '/' || c == '^' -> Binding.NEGATED
                else -> Binding.SUM // after `%` or `!` nothing reads anyway
            }
            if (wants > needed) needed = wants
        }
        (right.firstOrNull() as? Token.Op)?.c?.let { c ->
            val wants = when (c) {
                '^' -> Binding.POSTFIX
                '%', '!' -> Binding.ATOM
                '*', '/' -> Binding.PRODUCT
                else -> Binding.SUM
            }
            if (wants > needed) needed = wants
        }
        return binding(inserted) < needed
    }

    /** Whether a `-` or `+` after `token` is a sign rather than a sum. */
    private fun isOperatorLike(token: Token) = when (token) {
        is Token.Op -> token.c != '%' && token.c != '!'
        Token.Open -> true
        else -> false
    }

    /** The tokens in `chars`, each with where it came from. A lenient scan skips what it can't read rather than giving up. */
    private fun scan(chars: String, lenient: Boolean): List<Scanned>? {
        val tokens = ArrayList<Scanned>()
        var i = 0
        while (i < chars.length) {
            val c = chars[i]
            if (c.isWhitespace() || c in "$€£¥") { i++; continue }
            if (isNumber(c) || (c == '.' && i + 1 < chars.length && isNumber(chars[i + 1]))) {
                var j = i
                val digits = StringBuilder()
                while (j < chars.length) {
                    val d = chars[j]
                    if (isNumber(d) || d == '.') {
                        digits.append(d)
                        j++
                    } else if (d == ',' && digits.isNotEmpty() && '.' !in digits && j + 3 < chars.length &&
                        (j + 1..j + 3).all { isNumber(chars[it]) } && (j + 4 >= chars.length || !isNumber(chars[j + 4]))) {
                        j++ // a thousands separator
                    } else break
                }
                val value = digits.toString().takeIf { t -> t.all { it in '0'..'9' || it == '.' } }?.toDoubleOrNull()
                if (value != null) tokens += Scanned(Token.Num(value), i, j)
                else if (!lenient) return null
                i = j
                continue
            }
            if (c.isLetter() || c == '_') {
                var j = i
                while (j < chars.length && (chars[j].isLetter() || isNumber(chars[j]) || chars[j] == '_')) j++
                tokens += Scanned(Token.Word(chars.substring(i, j).lowercase()), i, j)
                i = j
                continue
            }
            val token = when (c) {
                '+', '^', '%', '!' -> Token.Op(c)
                '-', '−', '–' -> Token.Op('-')
                '*', '×', '·' -> Token.Op('*')
                '/', '÷' -> Token.Op('/')
                '(' -> Token.Open
                ')' -> Token.Close
                else -> { if (!lenient) return null; i++; continue }
            }
            tokens += Scanned(token, i, i + 1)
            i++
        }
        return tokens
    }

    fun evaluate(text: String, variables: Map<String, Double> = emptyMap()): Double? {
        val tokens = tokenize(text)?.takeIf { it.isNotEmpty() } ?: return null
        val parser = Parser(tokens, variables)
        val value = parser.expression() ?: return null
        return if (parser.index == tokens.size && value.isFinite()) value else null
    }

    private class Parser(val tokens: List<Token>, val variables: Map<String, Double>) {
        var index = 0
        val next get() = tokens.getOrNull(index)

        fun expression(): Double? {
            var value = term() ?: return null
            while (true) {
                val c = (next as? Token.Op)?.c?.takeIf { it == '+' || it == '-' } ?: break
                index++
                val rhs = term() ?: return null
                value = if (c == '+') value + rhs else value - rhs
            }
            return value
        }

        fun term(): Double? {
            var value = unary() ?: return null
            while (true) {
                val c = (next as? Token.Op)?.c?.takeIf { it == '*' || it == '/' } ?: break
                index++
                val rhs = unary() ?: return null
                value = if (c == '*') value * rhs else value / rhs
            }
            return value
        }

        fun unary(): Double? {
            val c = (next as? Token.Op)?.c
            if (c == '-' || c == '+') {
                index++
                val value = unary() ?: return null
                return if (c == '-') -value else value
            }
            return power()
        }

        fun power(): Double? {
            val base = postfix() ?: return null
            if (next == Token.Op('^')) {
                index++
                val exponent = unary() ?: return null
                return base.pow(exponent)
            }
            return base
        }

        fun postfix(): Double? {
            var value = primary() ?: return null
            while (true) {
                val c = (next as? Token.Op)?.c?.takeIf { it == '%' || it == '!' } ?: break
                index++
                value = if (c == '%') value / 100 else factorial(value) ?: return null
            }
            return value
        }

        fun primary(): Double? = when (val t = next) {
            is Token.Num -> { index++; t.value }
            Token.Open -> {
                index++
                val value = expression()
                if (value == null || next != Token.Close) null else { index++; value }
            }
            is Token.Word -> wordValue()
            else -> null
        }

        /** The longest run of words that names a variable, else a function call or a constant. */
        fun wordValue(): Double? {
            val words = ArrayList<String>()
            var j = index
            while (j < tokens.size) { val w = tokens[j] as? Token.Word ?: break; words += w.text; j++ }
            for (count in words.size downTo 1) {
                val value = variables[words.subList(0, count).joinToString(" ")]
                if (value != null) { index += count; return value }
            }
            val word = words[0]
            index++
            val function = functions[word]
            if (function != null && next == Token.Open) {
                val argument = primary() ?: return null
                return function(argument)
            }
            return constants[word]
        }
    }
}

/** Widgets written as text, as the Mac's NoteWidget reads them. */
object WidgetText {
    /** Whether `kind` looks up or down the note. */
    fun hasDirection(kind: String) = kind in listOf("sum", "count", "math", "paste")

    /** Which way it looks when first typed: both ways, except a `:paste`, which writes downwards. */
    fun defaultDirection(kind: String) = if (hasDirection(kind) && kind != "paste") "both" else "down"

    /** Whether `line` is a Markdown horizontal rule: three or more `-`, `*` or `_` and nothing else. */
    fun isMarkdownRule(line: String): Boolean {
        val t = line.trim(' ', '\t')
        return t.length >= 3 && t[0] in "-*_" && t.all { it == t[0] }
    }

    /** Reads a line like `:sum`, `:sum ↑` or `:count up` back into a kind and direction, and `---` into a rule. `alias` names the kind an alias stands for. */
    fun parse(line: String, alias: (String) -> String? = { null }): Pair<String, String>? {
        if (isMarkdownRule(line)) return "hr" to "down"
        val parts = line.trim(' ', '\t').split(' ').filter { it.isNotEmpty() }
        if (parts.size !in 1..2 || !parts[0].startsWith(":")) return null
        val typed = parts[0].drop(1).lowercase()
        val kind = (if (typed == "wc") "count" else typed).takeIf { it in Note.WIDGET_KINDS } ?: alias(typed)?.takeIf { it in Note.WIDGET_KINDS } ?: return null
        if (parts.size == 1) return kind to defaultDirection(kind)
        return when (parts[1].lowercase()) {
            "↕", "both" -> if (defaultDirection(kind) == "both") kind to "both" else null
            "↑", "up" -> if (hasDirection(kind)) kind to "up" else null
            "↓", "down" -> kind to "down"
            "←", "left" -> if (kind == "paste") kind to "left" else null
            "→", "right" -> if (kind == "paste") kind to "right" else null
            else -> null
        }
    }
}
