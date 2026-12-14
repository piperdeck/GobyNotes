package app.stickler.android

import app.stickler.android.format.CodeParser
import app.stickler.android.format.CountOptions
import app.stickler.android.format.LineParser
import app.stickler.android.format.MathExpression
import app.stickler.android.format.MathLine
import app.stickler.android.format.MathOptions
import app.stickler.android.format.Numbers
import app.stickler.android.format.Span
import app.stickler.android.format.SumOptions
import app.stickler.android.format.WidgetEngine
import app.stickler.android.format.WidgetEngine.Widget
import app.stickler.android.format.WidgetText
import app.stickler.android.format.paragraphs
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import kotlin.math.abs

/**
 * The Mac's widget engine checks (WidgetEngineTests, the engine parts of WidgetEditorTests and
 * MathHelperTests, and Bugs7Tests.mathDeclaresWithColonEquals), with the same inputs and answers.
 */
class WidgetEngineTest {
    /** `text` with a widget in place of each line that spells one, as the Mac's NoteDocument.makeWidgets makes them. */
    private fun widgets(text: String): Pair<String, List<Widget>> {
        val code = CodeParser.fencedBlocks(text)
        val found = paragraphs(text).mapNotNull { para ->
            val p = LineParser.parse(text, para)
            if (p.marker != null || code.any { para.location >= it.location && para.location < it.end }) return@mapNotNull null
            val (kind, direction) = WidgetText.parse(text.substring(p.contentStart, p.contentEnd)) ?: return@mapNotNull null
            Triple(Span(para.location, p.contentEnd - para.location), kind, direction)
        }
        val s = StringBuilder(text)
        val out = ArrayList<Widget>()
        var shift = 0
        for ((range, kind, direction) in found) {
            val at = range.location - shift
            s.replace(at, at + range.length, "￼")
            out += Widget(at, kind, direction)
            shift += range.length - 1
        }
        return s.toString() to out
    }

    private fun all(s: String) = Span(0, s.length)
    private fun sub(s: String, r: Span) = s.substring(r.location, r.end)

    @Test fun findsStandaloneNumbers() {
        val s = "rent 1,200.50 and 10-5, H2O v2 -3 .5 3kg"
        assertEquals(listOf(1200.5, 10.0, 5.0, -3.0, 0.5, 3.0), Numbers.find(s, all(s)).map { it.value })
    }

    @Test fun sumLooksDownToEnd() {
        val (s, found) = widgets("above 100\n:sum ↓\n1\n2.5\n:end\n1000")
        val results = WidgetEngine.evaluate(s, found)
        assertEquals("3.5", results.values[found[0].location])
        assertEquals(2, results.highlights.size)
    }

    @Test fun sumLooksUp() {
        val (s, found) = widgets("4\n:end\n1\n2\n:sum ↑\n100")
        assertEquals("up", found[1].direction)
        assertEquals("3", WidgetEngine.evaluate(s, found).values[found[1].location])
    }

    @Test fun numbersKnowWhichSumsSawThem() {
        val (s, found) = widgets("5\n:sum ↑\n:sum ↓\n7\n:sum ↑")
        val results = WidgetEngine.evaluate(s, found)
        val sums = found.map { it.location }
        assertEquals("12", results.values[found[2].location])
        assertEquals(listOf(sums[1], sums[2]), results.highlights.first { sub(s, it.range) == "7" }.sums)
        assertEquals(listOf(sums[0], sums[2]), results.highlights.first { sub(s, it.range) == "5" }.sums)
    }

    @Test fun sumsCountMathAnswersAsNumbers() {
        fun evaluate(text: String, options: SumOptions = SumOptions()): Triple<String, List<Widget>, WidgetEngine.Results> {
            val (s, found) = widgets(text)
            val with = found.map { if (it.kind == "sum") it.copy(sum = options) else it }
            return Triple(s, with, WidgetEngine.evaluate(s, with))
        }
        val text = ":sum\n:math\n2 + 3 =\n10\n4 / 0 =\n1 + □ =\nx = 6\n7 * 2 ="
        val (s, found, results) = evaluate(text)
        assertEquals("54", results.values[found[0].location])
        val numbers = results.highlights.map { sub(s, it.range) }
        assertTrue("2" in numbers && "3" in numbers && "10" in numbers)
        val answer = results.answers.first { it.text == "5" }
        assertEquals(listOf(found[0].location), results.answerSums[answer.location])
        val (_, endFound, endResults) = evaluate(text, SumOptions(endOfLine = true))
        assertEquals("35", endResults.values[endFound[0].location])
        val (_, plain, plainResults) = evaluate("2.5 + 3 =\n:sum ↑\n:math ↑", SumOptions(endOfLine = true))
        assertEquals("5.5", plainResults.values[plain[0].location])
        val (_, others, otherResults) = evaluate("2 + 3 =\n:sum ↑")
        assertEquals("5", otherResults.values[others[0].location])
    }

    @Test fun sumOptionsChooseWhatCounts() {
        fun total(text: String, options: SumOptions = SumOptions(), tables: Map<Int, List<List<String>>> = emptyMap()): String? {
            val (s, found) = widgets(text)
            return WidgetEngine.evaluate(s, found.map { it.copy(sum = options) }, tables).values[found[0].location]
        }
        val text = ":sum\n3 apples 2\n7 pears\nrent 100.\n`5` and \"6\" and “8” 1"
        assertEquals("113", total(text))
        assertEquals("103", total(text, SumOptions(endOfLine = true)))
        assertEquals("132", total(text, SumOptions(ignoreCode = false, ignoreQuotes = false)))
        assertEquals("0", total(":sum\nitem 4 `9`", SumOptions(endOfLine = true)))
        val table = ":sum\n1\n￼"
        val cells = mapOf(4 to listOf(listOf("10", "x 20"), listOf("`30`", "")))
        assertEquals("1", total(table, tables = cells))
        assertEquals("31", total(table, SumOptions(ignoreTables = false), cells))
        assertEquals("31", total(table, SumOptions(endOfLine = true, ignoreTables = false), cells))
        val (s, _) = widgets(table)
        val sum = Widget(0, "sum", "down", sum = SumOptions(ignoreTables = false))
        val spots = WidgetEngine.evaluate(s, listOf(sum), cells).tableHighlights
        assertEquals(listOf(0), spots[WidgetEngine.TableSpot(4, 0, 0, Span(0, 2))])
        assertEquals(listOf(0), spots[WidgetEngine.TableSpot(4, 0, 1, Span(2, 2))])
        assertEquals(2, spots.size)
    }

    @Test fun sumsLeaveOutCodeBlocks() {
        val (s, found) = widgets(":sum\n1\n```\n20\n```\n300 `4`")
        assertEquals("301", WidgetEngine.evaluate(s, found).values[found[0].location])
        val (t, math) = widgets(":sum\n:math\n1 + 1 =\n```\n2 + 2 =\n```")
        assertEquals("4", WidgetEngine.evaluate(t, math).values[math[0].location])
    }

    @Test fun countsWords() {
        val (s, found) = widgets(":count\nThe quick brown fox.\n# jumps over\n:end\nnot these")
        assertEquals("6", WidgetEngine.evaluate(s, found).values[found[0].location])
    }

    @Test fun evaluatesExpressions() {
        assertEquals(7.0, MathExpression.evaluate("3+4"))
        assertEquals(14.0, MathExpression.evaluate("2 + 3 × 4"))
        assertEquals(20.0, MathExpression.evaluate("(2 + 3) * 4"))
        assertEquals(-4.0, MathExpression.evaluate("-2^2"))
        assertEquals(512.0, MathExpression.evaluate("2^3^2"))
        assertEquals(30.0, MathExpression.evaluate("200 * 15%"))
        assertEquals(300.0, MathExpression.evaluate("$1,200 / 4"))
        assertEquals(6.0, MathExpression.evaluate("sqrt(16) + abs(-2)"))
        assertNull(MathExpression.evaluate("1/0"))
        assertNull(MathExpression.evaluate("3 +"))
        assertEquals(4.0, MathExpression.evaluate("carrots", mapOf("carrots" to 4.0)))
        assertEquals(3.0, MathExpression.evaluate("carrot price * 2", mapOf("carrot price" to 1.5)))
    }

    @Test fun mathAreaAnswersAndAssigns() {
        val (s, found) = widgets(":math\ncarrots := 4\nprice =\ncarrots =\nCarrots * 3 =\n3+4=\ntotal := carrots + 1 =\noops + 1 =\n5 / 0 =\nsqrt(-1) =\n3 + =\njust text\n:end\n1+1=")
        val results = WidgetEngine.evaluate(s, found)
        assertEquals(listOf("err", "4", "12", "7", "5", "err", "err", "err", "err"), results.answers.map { it.text })
        assertEquals("=", s.substring(results.answers[1].location, results.answers[1].location + 1))
    }

    @Test fun formatsNumbers() {
        assertEquals("1,234,567", Numbers.format(1234567.0))
        assertEquals("0.3", Numbers.format(0.1 + 0.2))
        assertEquals("2.50", Numbers.format(2.5, decimals = 2))
        assertEquals("0.00", Numbers.format(-0.0001, decimals = 2))
    }

    @Test fun factorials() {
        assertEquals(120.0, MathExpression.evaluate("5!"))
        assertEquals(1.0, MathExpression.evaluate("0!"))
        assertEquals(7.0, MathExpression.evaluate("3! + 1"))
        assertEquals(6.0, MathExpression.evaluate("(2+1)!"))
        assertEquals(72.0, MathExpression.evaluate("2 * 3!^2"))
        assertEquals(-6.0, MathExpression.evaluate("-3!"))
        assertEquals(720.0, MathExpression.evaluate("3!!"))
        assertNull(MathExpression.evaluate("2.5!"))
        assertNull(MathExpression.evaluate("(-1)!"))
        assertNull(MathExpression.evaluate("171!"))
    }

    @Test fun hugeAndTinyAnswersAreScientific() {
        assertEquals("123,456,789", Numbers.formatAnswer(123456789.0))
        assertEquals("1 × 10^15", Numbers.formatAnswer(1e15))
        assertEquals("-2.5 × 10^20", Numbers.formatAnswer(-2.5e20))
        assertEquals("1.5511 × 10^25", Numbers.formatAnswer(MathExpression.factorial(25.0)!!))
        assertEquals("0.0001", Numbers.formatAnswer(0.0001))
        assertEquals("1.234 × 10^-6", Numbers.formatAnswer(0.000001234))
        assertEquals("1 × 10^21", Numbers.formatAnswer(9.99999e20))
        assertEquals("0", Numbers.formatAnswer(0.0))
        assertTrue(abs(MathExpression.evaluate("1.5 × 10^25 / 10^24")!! - 15) < 1e-9)
    }

    @Test fun fractionsWhenTheyAreExact() {
        assertEquals(3 to 4, Numbers.fraction(0.75))
        assertEquals(-7 to 3, Numbers.fraction(-7.0 / 3))
        assertEquals(3 to 10, Numbers.fraction(0.1 + 0.2))
        assertNull(Numbers.fraction(2.0))
        assertNull(Numbers.fraction(Math.PI))
        assertNull(Numbers.fraction(kotlin.math.sqrt(2.0)))
        val (s, found) = widgets(":math\n3 / 4 =\n1/3 + 1/6 =\n6 / 3 =\nsqrt(2) =\n3 + 1/4 =\n0 - 7/3 =")
        assertEquals(listOf("0.75", "0.5", "2", "1.4142135624", "3.25"), WidgetEngine.evaluate(s, found).answers.map { it.text }.take(5))
        val texts = WidgetEngine.evaluate(s, listOf(found[0].copy(math = MathOptions(fractions = true)))).answers.map { it.text }
        assertEquals(listOf("0.75 (3/4)", "0.5 (1/2)", "2", "1.4142135624", "3.25 (3 + 1/4)"), texts.take(5))
        assertTrue(texts[5].endsWith(" (-2 - 1/3)"))
        assertEquals("3.25 (13/4)", WidgetEngine.evaluate(s, listOf(found[0].copy(math = MathOptions(fractions = true, improper = true)))).answers.map { it.text }[4])
    }

    @Test fun parsesWidgetLines() {
        assertEquals("count" to "both", WidgetText.parse(":count ↕"))
        assertNull(WidgetText.parse(":paste ↕"))
        assertEquals("paste" to "down", WidgetText.parse(":paste"))
        assertEquals("count" to "up", WidgetText.parse(":wc ↑"))
        assertEquals("sum" to "up", WidgetText.parse(":add ↑") { if (it == "add") "sum" else null })
    }

    @Test fun countsReachIntoTablesNotWidgets() {
        val s = "a￼b c\n￼\nHidden line\nlast"
        val tables = mapOf(6 to listOf(listOf("two words", "x"), listOf("one\nmore line")))
        val folded = listOf(Span(8, 12))
        fun count(o: CountOptions) = WidgetEngine.count(s, all(s), o, tables, folded)
        assertEquals(8, count(CountOptions(mode = "characters", ignoreCollapsed = true, ignoreTables = true)))
        assertEquals(6, count(CountOptions(mode = "words", ignoreTables = true)))
        assertEquals(12, count(CountOptions(mode = "words")))
        assertEquals(10, count(CountOptions(mode = "words", ignoreCollapsed = true)))
        assertEquals(3, count(CountOptions(mode = "lines", blankLines = true, ignoreTables = true)))
        assertEquals(7, count(CountOptions(mode = "lines")))
        assertEquals(2, count(CountOptions(mode = "regex", pattern = "line")))
    }

    @Test fun countModes() {
        val s = "# Title\nOne. Two, `three`!\n\n```\ncode line\n```\nfour cats Cat"
        fun count(o: CountOptions) = WidgetEngine.count(s, all(s), o)
        assertEquals(6, count(CountOptions(mode = "lines")))
        assertEquals(7, count(CountOptions(mode = "lines", blankLines = true)))
        assertEquals(2, count(CountOptions(mode = "lines", ignoreHeadings = true, ignoreCode = true)))
        assertEquals(5, count(CountOptions(mode = "sentences")))
        assertEquals(6, count(CountOptions(mode = "words", ignoreCode = true)))
        assertEquals(17, count(CountOptions(mode = "characters", whitespace = false, punctuation = false, ignoreHeadings = true, ignoreCode = true)))
        assertEquals(1, count(CountOptions(mode = "regex", pattern = "cat")))
        assertEquals(2, count(CountOptions(mode = "regex", pattern = "cat", ignoreCase = true)))
        assertEquals(4, count(CountOptions(mode = "regex", pattern = "^\\w+")))
        assertEquals(0, count(CountOptions(mode = "regex", pattern = "x*")))
        assertNull(count(CountOptions(mode = "regex", pattern = "(")))
        assertNull(count(CountOptions(mode = "regex")))
    }

    @Test fun wordCountCanCountCharacters() {
        val (s, found) = widgets(":count\n# Big day\n• two words\n\t[ ] ok :sum")
        fun value(o: CountOptions) = WidgetEngine.evaluate(s, listOf(found[0].copy(count = o))).values[0]
        assertEquals("6", value(CountOptions()))
        assertEquals("23", value(CountOptions(mode = "characters")))
        assertEquals("20", value(CountOptions(mode = "characters", whitespace = false)))
    }

    @Test fun sumsAndMathCanIgnoreHeadings() {
        val (s, found) = widgets(":sum\n# 5 =\n3")
        assertEquals("8", WidgetEngine.evaluate(s, found).values[found[0].location])
        assertEquals("3", WidgetEngine.evaluate(s, listOf(found[0].copy(sum = SumOptions(ignoreHeadings = true)))).values[found[0].location])
        val (m, maths) = widgets(":math\n# 1 + 1 =\n2 + 2 =")
        assertEquals(listOf("4"), WidgetEngine.evaluate(m, maths).answers.map { it.text })
        assertEquals(listOf("2", "4"), WidgetEngine.evaluate(m, listOf(maths[0].copy(math = MathOptions(ignoreHeadings = false)))).answers.map { it.text })
    }

    @Test fun directionsSetWhatASumSees() {
        val (s, found) = widgets("1\n:end\n5\n:sum\n7")
        val sum = found[1]
        assertEquals("both", sum.direction)
        assertEquals("12", WidgetEngine.evaluate(s, found).values[sum.location])
        assertEquals("5", WidgetEngine.evaluate(s, listOf(found[0], sum.copy(direction = "up"))).values[sum.location])
        assertEquals("7", WidgetEngine.evaluate(s, listOf(found[0], sum.copy(direction = "down"))).values[sum.location])
    }

    @Test fun findsTheNumbersMathWorksWith() {
        val (s, found) = widgets(":math\nx := 2 + 1,200.5\nnote 5 here\nmeeting at 3 = fun\nx * 4 =\n□ + 7 =\n:end\n8 + 9 =")
        val results = WidgetEngine.evaluate(s, found)
        assertEquals(listOf("x", "2", "1,200.5", "x", "4", "□", "7"), results.terms.map { sub(s, it.range) })
        assertEquals(listOf(false, false, false, false, false, true, false), results.terms.map { it.isPlaceholder })
        assertEquals(listOf("4,810"), results.answers.map { it.text })
        assertEquals(1, results.mathAreas.size)
        assertEquals(listOf(Span(6, 3), Span(13, 2)), MathExpression.numberRanges("x2 + €3.5 ÷ (10)"))
    }

    @Test fun variablesAreTermsToo() {
        val (s, found) = widgets(":math\nhourly rate := 20\nx := 3\nx := x + 1\nHourly Rate * x2 + sqrt(x) + pi + y =\n")
        val terms = WidgetEngine.evaluate(s, found).terms.map { sub(s, it.range) }
        assertEquals(listOf("hourly rate", "20", "x", "3", "x", "x", "1", "Hourly Rate", "x"), terms)
    }

    @Test fun mathDeclaresWithColonEquals() {
        val (s, found) = widgets(":math\nfoo, bar, baz := 1, 2, 3\nfoo + bar * baz =\nw, h := 1,200, 2 * foo\nw / h =\nx, y := y, x =\na, b := 1, 2, 3\nq = 5\nq =\nc, d := 1,2 =\ne := □\nf, g := 4, \n")
        val results = WidgetEngine.evaluate(s, found)
        assertEquals(listOf("7", "600", "err", "err", "err", "1, 2"), results.answers.map { it.text })
        assertEquals(listOf("foo", "bar", "baz", "w", "h", "c", "d", "f"), results.variables.map { it.name })
        val line = s.indexOf("foo, bar, baz := 1, 2, 3")
        for ((offset, length) in listOf(0 to 3, 5 to 3, 10 to 3, 17 to 1, 20 to 1, 23 to 1)) {
            assertTrue(results.terms.any { it.range == Span(line + offset, length) && !it.isPlaceholder })
        }
        val values = "x, y := 1,200, max(1, 2)"
        val parsed = MathLine(values, LineParser.parse(values, 0))
        assertTrue(parsed.isDeclaration && parsed.names.size == 2 && !parsed.asks)
        assertEquals(listOf("1,200", "max(1, 2)"), parsed.values.map { sub(values, it) })
    }

    @Test fun operationsKnowWhenTheyNeedParentheses() {
        assertTrue(MathExpression.needsParentheses("□ + □", "", " ^ 2"))
        assertTrue(!MathExpression.needsParentheses("sqrt(□)", "", " ^ 2"))
        assertTrue(MathExpression.needsParentheses("□ + □", "10 − ", ""))
        assertTrue(!MathExpression.needsParentheses("□ × □", "10 − ", ""))
        assertTrue(!MathExpression.needsParentheses("□ + □", "10 + ", ""))
        assertTrue(MathExpression.needsParentheses("□ × □", "8 ÷ ", ""))
        assertTrue(MathExpression.needsParentheses("□ + □", "", "!"))
        assertTrue(!MathExpression.needsParentheses("□!", "", " ^ 2"))
    }

    @Test fun typedFirstLabels() {
        assertEquals("numbers" to "period", app.stickler.android.format.NumberedLists.typedStart("1."))
        assertEquals("lowerRoman" to "parentheses", app.stickler.android.format.NumberedLists.typedStart("(i)"))
        assertEquals("upperRoman" to "dash", app.stickler.android.format.NumberedLists.typedStart("I–"))
        assertEquals("upperLetters" to "parenthesis", app.stickler.android.format.NumberedLists.typedStart("A)"))
        assertEquals(null, app.stickler.android.format.NumberedLists.typedStart("2."))
        assertEquals(null, app.stickler.android.format.NumberedLists.typedStart("b)"))
    }
}
