package app.stickler.android.format

import kotlinx.serialization.json.JsonObject
import uniffi.stickler_core.OpenNote
import uniffi.stickler_core.TableCells
import uniffi.stickler_core.TextSpan
import uniffi.stickler_core.WidgetDisplay
import uniffi.stickler_core.WidgetInput

// What the editor still keeps of widgets itself: their options, as the options sheet edits them, and the text of a
// widget line (`:sum ↑`) for paste and export. What widgets show is the Rust core's (core/src/widgets.rs, through
// `OpenNote.widgets`).

/** The text after the `:math` that an empty slot (`□`) holds, left by a chosen operation for a number to be typed in. */
const val MATH_PLACEHOLDER = "\u25A1"

private fun Span.intersects(o: Span) = maxOf(location, o.location) < minOf(end, o.end)

/** What the widgets show, worked out by the Rust core (`OpenNote.widgets`, core/src/widgets.rs), as the editor reads it. */
object WidgetEngine {
    data class Variable(val name: String, val value: Double, val line: Int, val area: Span) { val key get() = name.lowercase() }
    data class Answer(val location: Int, val text: String)

    data class Results(
        /** What each widget shows, by its location. */
        val values: Map<Int, String> = emptyMap(),
        /** Answers to `… =` lines: the answer and the character it is drawn after. */
        val answers: List<Answer> = emptyList(),
        /** Every variable set in a math area, in the order they're set. */
        val variables: List<Variable> = emptyList(),
        /** The text each `:math` can see. */
        val mathAreas: List<Span> = emptyList(),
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
            r.variables.map { Variable(it.name, it.value, it.line.toInt(), span(it.area)) },
            r.mathAreas.map(::span),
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
