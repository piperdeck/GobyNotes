package app.stickler.android.format

/** Which paragraphs can be collapsed, and what collapsing them hides: the Mac's FoldParser (Folding.swift). */
object Folding {
    /**
     * What collapsing the paragraph starting at `start` would hide, or null when it has nothing under it.
     * A heading hides everything up to the next heading of the same or a higher level, except blank
     * lines just before it. Any other paragraph hides the lines straight after it that are indented
     * deeper. `isDone` says whether a location holds a Done section's header.
     */
    fun hidden(s: CharSequence, start: Int, isDone: (Int) -> Boolean = { false }): Span? {
        if (start !in 0..s.length) return null
        val para = paragraphRange(s, start)
        val end = para.end
        val code = CodeParser.codeTest(s)
        if (para.length <= 0 || end >= s.length || !isNewline(s[end - 1]) || code(para.location)) return null
        val prefix = LineParser.parse(s, para)
        if (isDoneHeader(prefix, isDone)) return doneItems(s, para, prefix.indent, code, isDone)
        val level = HeadingParser.level(s, prefix)
        var loc = end
        var last = end
        while (loc < s.length) {
            val next = paragraphRange(s, loc)
            if (next.length <= 0) break
            val line = LineParser.parse(s, next)
            if (level > 0) {
                val nextLevel = if (code(next.location)) 0 else HeadingParser.level(s, line)
                if (nextLevel in 1..level) break
                if (!isBlank(s, line)) last = next.end
            } else {
                if (line.indent <= prefix.indent) break
                last = next.end
            }
            loc = next.end
        }
        return if (last > end) Span(end, last - end) else null
    }

    private fun isDoneHeader(p: LinePrefix, isDone: (Int) -> Boolean) = p.marker == null && p.contentRange.length == 1 && isDone(p.contentStart)

    private fun doneItems(s: CharSequence, header: Span, base: Int, code: (Int) -> Boolean, isDone: (Int) -> Boolean): Span? {
        val end = header.end
        var loc = end
        while (loc < s.length) {
            val next = paragraphRange(s, loc)
            if (next.length <= 0 || code(next.location)) break
            val line = LineParser.parse(s, next)
            if (line.marker?.isCheckbox == true || isDoneHeader(line, isDone)) {
                if (line.indent < base) break
            } else if (line.indent <= base || isBlank(s, line)) break
            loc = next.end
        }
        return if (loc > end) Span(end, loc - end) else null
    }

    fun isBlank(s: CharSequence, line: LinePrefix) = line.marker == null && s.substring(line.contentStart, maxOf(line.contentStart, line.contentEnd)).isBlank()

    /** Ranges merged where they touch or overlap, in order. */
    fun merged(ranges: List<Span>): List<Span> {
        val out = ArrayList<Span>()
        for (r in ranges.sortedBy { it.location }) {
            val last = out.lastOrNull()
            if (last != null && r.location <= last.end) out[out.size - 1] = Span(last.location, maxOf(last.end, r.end) - last.location)
            else out += r
        }
        return out
    }
}
