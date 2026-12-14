package app.stickler.android.format

// What the editor offers above the keyboard while something is typed: widgets and stamps after
// a `:` (NoteMacro and the completion candidates in the Mac's NoteTextView+Widgets.swift and
// +Stamps.swift), math operations after an `@` (MathOperation.swift) and variables in a math area.

/** What can be made by typing `:name`: a widget, a table, or a date stamp. */
data class Macro(val name: String, val summary: String) {
    val isStamp get() = name == "now" || name == "today"

    companion object {
        /** A table comes before a table of contents, so `:t` still offers it first. */
        val all = listOf(
            Macro("sum", "Adds up the numbers"), Macro("count", "Counts words, lines, sentences…"),
            Macro("math", "Works out sums like 3 + 4 ="), Macro("end", "Stops other widgets looking further"),
            Macro("hr", "A horizontal rule"), Macro("paste", "Writes out what you copy"),
            Macro("numlist", "An item in a numbered list"), Macro("table", "A grid of cells, like a small spreadsheet"),
            Macro("toc", "A table of contents of the headings"),
            Macro("now", "A date and time stamp"), Macro("today", "A date stamp"),
        )

        /**
         * Aliases typed in Settings (several names per macro, separated by commas or spaces),
         * cleaned up as the Mac does: lowercase letters only, never a macro's own name, each claimed once.
         */
        fun aliases(text: Map<String, String>): Map<String, List<String>> {
            val taken = all.map { it.name }.toMutableSet()
            val out = LinkedHashMap<String, MutableList<String>>()
            for (macro in all) {
                val words = (text[macro.name] ?: "").lowercase().split(Regex("[,\\s]+"))
                    .map { it.trimStart(':') }.filter { w -> w.isNotEmpty() && w.all { it.isLetter() } }
                for (w in words) if (taken.add(w)) out.getOrPut(macro.name) { ArrayList() } += w
            }
            return out
        }
    }
}

/** Something math can do, pasted in with an empty slot (`□`) for each number it needs. */
data class MathOperation(val template: String, val name: String, val keywords: List<String>) {
    /** Whether the template's first slot can be filled by a number or name already typed before it. */
    val takesOperandBefore get() = template.startsWith(MATH_PLACEHOLDER)

    companion object {
        val all = listOf(
            MathOperation("□ + □", "Add", listOf("add", "plus", "sum")),
            MathOperation("□ − □", "Subtract", listOf("subtract", "minus", "difference", "less")),
            MathOperation("□ × □", "Multiply", listOf("multiply", "times", "product")),
            MathOperation("□ ÷ □", "Divide", listOf("divide", "over", "quotient")),
            MathOperation("□^□", "Power", listOf("power", "exponent", "raise")),
            MathOperation("□^2", "Square", listOf("square", "squared")),
            MathOperation("sqrt(□)", "Square root", listOf("sqrt", "square root", "root")),
            MathOperation("□% × □", "Percent of", listOf("percent", "percentage")),
            MathOperation("□!", "Factorial", listOf("factorial")),
            MathOperation("(□)", "Parentheses", listOf("parentheses", "brackets", "group")),
            MathOperation("abs(□)", "Absolute value", listOf("abs", "absolute value")),
            MathOperation("round(□)", "Round", listOf("round")),
            MathOperation("floor(□)", "Round down", listOf("floor", "round down")),
            MathOperation("ceil(□)", "Round up", listOf("ceil", "ceiling", "round up")),
            MathOperation("ln(□)", "Natural log", listOf("ln", "natural log", "logarithm")),
            MathOperation("log(□)", "Log base 10", listOf("log", "logarithm")),
            MathOperation("exp(□)", "e to the power", listOf("exp", "exponential", "e")),
            MathOperation("sin(□)", "Sine (radians)", listOf("sin", "sine")),
            MathOperation("cos(□)", "Cosine (radians)", listOf("cos", "cosine")),
            MathOperation("tan(□)", "Tangent (radians)", listOf("tan", "tangent")),
            MathOperation("pi", "Pi", listOf("pi")),
        )

        /** The operations whose name or keywords start with `query` (any word of them). */
        fun matching(query: String): List<MathOperation> {
            val q = query.lowercase()
            if (q.isEmpty()) return all
            return all.filter { op -> (listOf(op.name.lowercase()) + op.keywords).any { p -> p.startsWith(q) || p.split(' ').any { it.startsWith(q) } } }
        }
    }
}

/** A list offered at the caret: what a choice replaces, and the rows. */
sealed class Completion {
    abstract val range: Span
    abstract val rows: List<Pair<String, String>>

    data class Macros(override val range: Span, val query: String, val matches: List<Macro>, val offered: List<String>) : Completion() {
        override val rows get() = matches.mapIndexed { i, m -> ":" + offered[i] to (if (offered[i] == m.name) m.summary else "${m.summary} (:${m.name})") }
    }
    data class Operations(override val range: Span, val query: String, val matches: List<MathOperation>) : Completion() {
        override val rows get() = matches.map { it.template to it.name }
    }
    data class Variables(override val range: Span, val query: String, val matches: List<WidgetEngine.Variable>) : Completion() {
        override val rows get() = matches.map { it.name to "= " + uniffi.stickler_core.formatNumber(it.value) }
    }
}

object Completions {
    private fun inCode(s: CharSequence, prefix: LinePrefix) = CodeParser.codeTest(s)(prefix.start)

    private fun offered(m: Macro, query: String, aliases: Map<String, List<String>>): String? {
        val q = query.lowercase()
        if (m.name.startsWith(q)) return m.name
        return aliases[m.name].orEmpty().firstOrNull { it.startsWith(q) }
    }

    /** The macro typed as `name` (after the colon): by its own name or one of its aliases. */
    fun macroNamed(name: String, aliases: Map<String, List<String>>): Macro? {
        val n = name.lowercase()
        val own = aliases.entries.firstOrNull { n in it.value }?.key ?: n
        return Macro.all.firstOrNull { it.name == own }
    }

    /** The widgets offered for a line holding only `:` and letters with the caret at its end, or the stamps for `:name` where a word starts mid-line. */
    fun macros(s: CharSequence, caret: Int, aliases: Map<String, List<String>>): Completion.Macros? {
        stamps(s, caret, aliases)?.let { return it }
        val prefix = LineParser.parse(s, caret)
        if (prefix.marker != null || caret != prefix.contentEnd || prefix.isContentEmpty || inCode(s, prefix)) return null
        val content = s.substring(prefix.contentStart, prefix.contentEnd)
        if (!content.startsWith(":")) return null
        val query = content.drop(1)
        if (!query.all { it.isLetter() }) return null
        val matches = Macro.all.filter { offered(it, query, aliases) != null }
        if (matches.isEmpty()) return null
        return Completion.Macros(Span(prefix.start, prefix.contentEnd - prefix.start), query, matches, matches.map { offered(it, query, aliases)!! })
    }

    private fun stamps(s: CharSequence, caret: Int, aliases: Map<String, List<String>>): Completion.Macros? {
        if (caret <= 0) return null
        val prefix = LineParser.parse(s, caret)
        if (caret <= prefix.contentStart || caret > prefix.contentEnd || inCode(s, prefix)) return null
        if (CodeParser.inlineSpans(s, prefix.contentRange).any { caret > it.location && caret < it.end }) return null
        var start = caret
        while (start > prefix.contentStart && s[start - 1].isLetter()) start--
        if (start >= caret || start <= prefix.contentStart || s[start - 1] != ':') return null
        val colon = start - 1
        if (colon > prefix.contentStart) {
            // Only where a word could start: after a space or an opening bracket or quote.
            val before = s[colon - 1]
            if (!(before == ' ' || before == '\t' || before in "([{\"'“‘")) return null
        } else if (prefix.marker == null && caret == prefix.contentEnd) return null // A line of its own: the whole list.
        if (caret < prefix.contentEnd && s[caret].isLetterOrDigit()) return null
        val query = s.substring(start, caret)
        val matches = Macro.all.filter { it.isStamp && offered(it, query, aliases) != null }
        if (matches.isEmpty()) return null
        return Completion.Macros(Span(colon, caret - colon), query, matches, matches.map { offered(it, query, aliases)!! })
    }

    /** The math area holding `location`, if any. */
    fun mathArea(results: WidgetEngine.Results, location: Int) = results.mathAreas.firstOrNull { location >= it.location && location <= it.end }

    /** The operations offered for an `@` typed in a math area, narrowed by the letters after it. An `@` after a letter or digit is left alone (an email address). */
    fun operations(s: CharSequence, caret: Int, results: WidgetEngine.Results): Completion.Operations? {
        val prefix = LineParser.parse(s, caret)
        if (caret <= prefix.contentStart || caret > prefix.contentEnd || inCode(s, prefix) || mathArea(results, caret) == null) return null
        val typed = s.substring(prefix.contentStart, caret)
        val at = typed.lastIndexOf('@')
        if (at < 0) return null
        val query = typed.substring(at + 1)
        if (query.length > 16 || !query.all { it.isLetter() }) return null
        if (at > 0) typed[at - 1].let { if (it.isLetterOrDigit() || it == '_' || it == '.' || it == '@') return null }
        val matches = MathOperation.matching(query)
        if (matches.isEmpty()) return null
        return Completion.Operations(Span(prefix.contentStart + at, typed.length - at), query, matches)
    }

    private fun isWordChar(c: Char) = c.isLetterOrDigit() || c == '_'

    /** The variables set above the caret's line in its math area, matching the name being typed (the longest typed run that matches). */
    fun variables(s: CharSequence, caret: Int, results: WidgetEngine.Results): Completion.Variables? {
        if (results.variables.isEmpty()) return null
        val prefix = LineParser.parse(s, caret)
        if (caret <= prefix.contentStart || caret > prefix.contentEnd || inCode(s, prefix)) return null
        if (caret < prefix.contentEnd && isWordChar(s[caret])) return null
        val known = ArrayList<WidgetEngine.Variable>()
        for (v in results.variables) {
            if (v.line >= prefix.start || prefix.start < v.area.location || prefix.start > v.area.end) continue
            val i = known.indexOfFirst { it.key == v.key }
            if (i >= 0) known[i] = known[i].copy(value = v.value) else known += v
        }
        if (known.isEmpty()) return null
        val typed = s.substring(prefix.contentStart, caret)
        if (typed.isEmpty() || !isWordChar(typed.last())) return null
        var runStart = typed.length
        while (runStart > 0 && (isWordChar(typed[runStart - 1]) || typed[runStart - 1] == ' ')) runStart--
        for (start in runStart until typed.length) {
            if (!(typed[start].isLetter() || typed[start] == '_') || (start > 0 && isWordChar(typed[start - 1]))) continue
            val query = typed.substring(start)
            val normalized = query.split(' ').filter { it.isNotEmpty() }.joinToString(" ").lowercase()
            val matches = known.filter { it.key.startsWith(normalized) && it.key != normalized }
            if (matches.isEmpty()) continue
            return Completion.Variables(Span(caret - query.length, query.length), query, matches)
        }
        return null
    }

    /** An edit: replace `range` with `text`, then select `selection`. */
    data class Edit(val range: Span, val text: String, val selection: Span)

    /**
     * The text an operation puts in place of `range`, and what to select after: its first empty slot,
     * or the caret after it. A number or name just before takes the first slot of `□ + □` and the like,
     * and an operation at the end of a line without an `=` gets ` =` so its answer shows.
     */
    fun operationEdit(s: CharSequence, op: MathOperation, range: Span, wrapping: String? = null): Edit {
        val prefix = LineParser.parse(s, range.location)
        var r = range
        val before = s.substring(prefix.contentStart, range.location)
        val after = s.substring(range.end, maxOf(range.end, prefix.contentEnd))
        var text = op.template
        if (!wrapping.isNullOrEmpty()) {
            val slot = text.indexOf(MATH_PLACEHOLDER)
            text = if (slot >= 0) text.replaceRange(slot, slot + 1, wrapping) else "$wrapping × $text"
        } else {
            val trimmed = before.trim(' ', '\t')
            val endsWithSpace = before.lastOrNull()?.isWhitespace() == true
            val hasOperand = trimmed.lastOrNull()?.let { it.isLetterOrDigit() || it in ")!%_π□" } ?: false
            if (hasOperand) {
                if (op.takesOperandBefore) {
                    text = text.drop(1)
                    if (text.firstOrNull() == ' ') {
                        if (endsWithSpace) text = text.drop(1)
                    } else if (endsWithSpace) {
                        // `12 @` and Factorial is `12!`.
                        val spaces = before.length - before.trimEnd().length
                        r = Span(r.location - spaces, r.length + spaces)
                    }
                } else text = (if (endsWithSpace) "" else " ") + "× " + text
            }
        }
        // Anything put in the middle of an expression is worked out as one piece.
        val first = text.firstOrNull { !it.isWhitespace() }
        if (first != null && first !in "+−×÷^!%") {
            val left = before.lastIndexOf('=').let { if (it >= 0) before.substring(it + 1) else before }
            val right = after.indexOf('=').let { if (it >= 0) after.substring(0, it) else after }
            if (uniffi.stickler_core.mathNeedsParentheses(text, left, right)) text = "($text)"
        }
        val body = text.length
        if (after.isBlank() && !(before + after).contains('=')) text += " ="
        val slot = text.indexOf(MATH_PLACEHOLDER)
        val selection = if (slot >= 0) Span(r.location + slot, 1) else Span(r.location + body, 0)
        return Edit(r, text, selection)
    }
}
