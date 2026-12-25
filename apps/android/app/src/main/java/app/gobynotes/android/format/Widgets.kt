package app.gobynotes.android.format

import kotlinx.serialization.json.JsonObject
import uniffi.goby_core.OpenNote
import uniffi.goby_core.TableCells
import uniffi.goby_core.TextSpan
import uniffi.goby_core.WidgetDisplay
import uniffi.goby_core.WidgetInput

// What the editor still keeps of widgets itself: their options, as the options sheet edits them. What widgets show is the Rust core's (core/src/widgets.rs, through
// `OpenNote.widgets`).

/** What the widgets show, worked out by the Rust core (`OpenNote.widgets`, core/src/widgets.rs), as the editor reads it. */
object WidgetEngine {
    data class Answer(val location: Int, val text: String)

    data class Results(
        /** What each widget shows, by its location. */
        val values: Map<Int, String> = emptyMap(),
        /** Answers to `… =` lines: the answer and the character it is drawn after. */
        val answers: List<Answer> = emptyList(),
        /** Each widget as the core has it drawn: what it is and shows, without the words around it. */
        val displays: Map<Int, WidgetDisplay> = emptyMap(),
    )

    private fun span(t: TextSpan) = Span(t.location.toInt(), t.length.toInt())

    /** `widgets` by their locations; `tables`' cells by theirs; `folded` the text collapsed sections hide. */
    fun evaluate(core: OpenNote, widgets: Map<Int, JsonObject>, tables: Map<Int, List<List<String>>>, folded: List<Span>): Results {
        val r = core.widgets(widgets.map { (at, w) -> WidgetInput(at.toUInt(), w.toString()) },
            tables.map { (at, cells) -> TableCells(at.toUInt(), cells) }, folded.map { TextSpan(it.location.toUInt(), it.length.toUInt()) },
            emptyList()) // objects' text: for tables of contents' entries, which Android doesn't draw yet
        return Results(
            r.values.associate { it.location.toInt() to it.text },
            r.answers.map { Answer(it.location.toInt(), it.text) },
            r.displays.associateBy { it.location.toInt() },
        )
    }
}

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

private fun Span.intersects(o: Span) = maxOf(location, o.location) < minOf(end, o.end)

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
    val ignoreTables: Boolean = false, val ignoreChecklistWidgets: Boolean = false,
) {
    companion object {
        fun of(o: JsonObject?): CountOptions {
            val d = CountOptions()
            o ?: return d
            return CountOptions(o.str("mode") ?: if (o.bool("characters") == true) "characters" else "words",
                o.bool("whitespace") ?: d.whitespace, o.bool("punctuation") ?: d.punctuation, o.bool("blankLines") ?: d.blankLines,
                o.str("pattern") ?: d.pattern, o.bool("ignoreCase") ?: d.ignoreCase, o.bool("ignoreHeadings") ?: d.ignoreHeadings,
                o.bool("ignoreCode") ?: d.ignoreCode, o.bool("ignoreCollapsed") ?: d.ignoreCollapsed, o.bool("ignoreTables") ?: d.ignoreTables,
                o.bool("ignoreChecklistWidgets") ?: d.ignoreChecklistWidgets)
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
    val ignoreChecklistWidgets: Boolean = false,
) {
    companion object {
        fun of(o: JsonObject?): SumOptions {
            val d = SumOptions()
            o ?: return d
            return SumOptions(o.bool("endOfLine") ?: d.endOfLine, o.bool("ignoreTables") ?: d.ignoreTables, o.bool("ignoreCode") ?: d.ignoreCode,
                o.bool("ignoreQuotes") ?: d.ignoreQuotes, o.bool("ignoreHeadings") ?: d.ignoreHeadings, o.bool("ignoreCollapsed") ?: d.ignoreCollapsed,
                o.bool("ignoreChecklistWidgets") ?: d.ignoreChecklistWidgets)
        }
    }
}
