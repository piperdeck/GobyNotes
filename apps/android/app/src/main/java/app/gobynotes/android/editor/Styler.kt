package app.gobynotes.android.editor

import android.graphics.Paint
import android.text.Spannable
import android.text.Spanned
import android.text.style.LeadingMarginSpan
import android.text.style.ReplacementSpan
import app.gobynotes.android.format.CodeParser
import app.gobynotes.android.format.LineParser
import app.gobynotes.android.format.Marker
import app.gobynotes.android.format.NumberedLists
import app.gobynotes.android.format.Obj
import app.gobynotes.android.format.Span
import app.gobynotes.android.format.TableModel
import app.gobynotes.android.format.WidgetEngine
import app.gobynotes.android.format.paragraphRange
import app.gobynotes.android.format.paragraphs
import uniffi.goby_core.OpenNote
import uniffi.goby_core.TextSpan

/** How the note's text looks, worked out again from the text after every change. */
object Styler {
    /** A display span wanted over `start until end`: made new, or ([restyle]) the one already there. */
    private class Wanted(var span: Display, val start: Int, val end: Int) { var kept = false }

    /**
     * Works out the display spans the text should have, and changes only those that differ from the ones it has:
     * Android lays out again the text under each span set or taken away. Spans that depend on more than their own
     * paragraph ([Display.whole]) are worked out for the whole note; the others only for the paragraphs `changed`
     * touched (where the text, a line's style or an object changed since the last restyle, null for none) and those
     * whose numbered label changed, unless `all` is true or the code blocks or folds changed. `core` answers about
     * the text's structure (its code blocks, folds, quotes and numbering); `text` is `s` with its lines' styles, read
     * once ([NoteContent.lines]); `textPaint` measures numbered items' labels, for the room they need. `mismatch`, in a
     * debug build, is told where the spans differ from what styling every paragraph would give. Returns whether it
     * changed any.
     */
    fun restyle(s: Spannable, text: CharSequence, renderer: ObjectRenderer, density: Float, core: OpenNote, textPaint: Paint? = null,
                changed: Span? = null, all: Boolean = true, mismatch: ((String) -> Unit)? = null): Boolean {
        // (Read from the plain string: much quicker than through the lines' styles, character by character.)
        val paras = paragraphs(text.toString())
        val objects = s.getSpans(0, s.length, ObjectSpan::class.java)
        objects.forEach { it.renderer = renderer }
        val labels = core.numbering(NumberedLists.coreDefaults, emptyList()).associate { (it.location + it.indent).toInt() to it.label }

        // What the widgets show, and math's answers.
        val widgets = objects.mapNotNull { o -> (o.obj as? Obj.Widget)?.json?.let { s.getSpanStart(o) to it } }.toMap()
        val tables = objects.mapNotNull { o -> (o.obj as? Obj.Table)?.json?.let { s.getSpanStart(o) to TableModel.cells(it) } }.toMap()
        // A checklist widget's line folds only its Done, which its view shows.
        val checklists = objects.filter { it.obj.isChecklist }.map { NoteContent.lineStart(s, s.getSpanStart(it)) }.toSet()
        val foldedLines = s.getSpans(0, s.length, PlaceMark::class.java).filter { it.key == "collapsed" }.map { s.getSpanStart(it) }.toSet()
        val collapsedStarts = foldedLines - checklists
        val folded = merged(core.foldSections(collapsedStarts.sorted().map { it.toUInt() }).map { span(it.hidden) })
        val results = WidgetEngine.evaluate(core, widgets, tables, folded)
        // A chip whose value changed is measured and drawn again: Android only lays out and redraws text whose spans change.
        val before = renderer.results.values
        renderer.results = results
        val reset = ArrayList<Int>()
        for (o in objects) {
            val at = s.getSpanStart(o)
            if (o.obj is Obj.Widget && before[at] != results.values[at]) { s.removeSpan(o); s.setSpan(o, at, at + 1, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE); reset += at }
        }
        val blocks = core.fencedBlocks().map(::span)

        // The paragraphs to style again (null: all of them), from what was styled last time.
        val regions = if (all) null else regions(text, changed, renderer, labels, blocks, folded)
        renderer.numberLabels = labels
        renderer.blocks = blocks
        renderer.styledLength = text.length
        // Folding: a chevron beside every paragraph with something under it (asked once for them all).
        renderer.foldable = if (!renderer.folds) emptySet() else core.foldSections(paras.map { it.location.toUInt() }).map { it.paragraph.location.toInt() }.toHashSet().also { it -= checklists }
        renderer.collapsed = collapsedStarts
        renderer.folded = folded

        val input = Input(text, renderer, density, textPaint, objects.associateBy { s.getSpanStart(it) }, blocks, folded)
        val global = wantedWhole(input, core, results)
        val local = ArrayList<Wanted>()
        for (para in paras) if (regions == null || regions.any { para.location >= it.location && para.location < maxOf(it.end, it.location + 1) }) wantedIn(input, para, local)
        // Lines in collapsed sections have no margins.
        val hidden = hiddenStarts(text, folded)
        if (hidden.isNotEmpty()) { global.removeAll { it.span is LeadingMarginSpan && it.start in hidden }; local.removeAll { it.span is LeadingMarginSpan && it.start in hidden } }

        // The spans already right stay; the rest go, and the new ones are set, in order.
        // Not every span in the note: those set for the whole note last time (any whose text went are gone), and those
        // starting in the paragraphs styled again.
        val hadGlobal: List<Display>
        val hadLocal: List<Display>
        if (regions == null) {
            val had = s.getSpans(0, s.length, Display::class.java)
            hadGlobal = had.filter { it.whole }; hadLocal = had.filter { !it.whole }
        } else {
            hadGlobal = renderer.wholeSpans.filter { s.getSpanStart(it) >= 0 }
            hadLocal = regions.flatMap { r ->
                val end = maxOf(r.end, r.location + 1)
                s.getSpans(r.location, end, Display::class.java).filter { !it.whole && s.getSpanStart(it) in r.location until end }
            }
        }
        val fresh = ArrayList<Wanted>()
        var changedAny = reset.isNotEmpty()
        for ((have, want) in listOf(hadGlobal to global, hadLocal to local)) {
            val byKey = HashMap<Triple<Any, Int, Int>, ArrayDeque<Display>>()
            for (span in have) byKey.getOrPut(Triple(span.key, s.getSpanStart(span), s.getSpanEnd(span))) { ArrayDeque() }.add(span)
            for (w in want) {
                val kept = byKey[Triple(w.span.key, w.start, w.end)]?.removeFirstOrNull()
                if (kept != null) { w.span = kept; w.kept = true } else fresh += w
            }
            for (left in byKey.values) for (span in left) { s.removeSpan(span); changedAny = true }
        }
        for (w in fresh) { s.setSpan(w.span, w.start, w.end, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE); changedAny = true }
        // A folded line's Hidden is set after its own replacements (a chip, an image, inline code), so it's the one
        // Android uses: one kept from before goes after any set since in its range.
        val since = fresh.filter { it.span is ReplacementSpan }.map { it.start } + reset
        if (since.isNotEmpty()) for (w in global) {
            val h = w.span as? Hidden ?: continue
            if (h.fold && w.kept && since.any { it >= w.start && it < w.end }) { s.removeSpan(h); s.setSpan(h, w.start, w.end, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE) }
        }

        renderer.wholeSpans = global.map { it.span }

        if (mismatch != null && regions != null) {
            // Every paragraph styled, as a check on the ones left be.
            val every = ArrayList<Wanted>()
            for (para in paras) wantedIn(input, para, every)
            every.removeAll { it.span is LeadingMarginSpan && it.start in hidden }
            fun counts(list: List<Triple<Any, Int, Int>>) = list.groupingBy { it }.eachCount()
            val want = counts((global + every).map { Triple(it.span.key, it.start, it.end) })
            val have = counts(s.getSpans(0, s.length, Display::class.java).map { Triple(it.key, s.getSpanStart(it), s.getSpanEnd(it)) })
            if (want != have) mismatch("display spans after styling $regions of ${text.length}: missing ${want.keys - have.keys}, extra ${have.keys - want.keys}")
        }
        return changedAny
    }

    /** What every display span is worked out from. */
    private class Input(val text: CharSequence, val renderer: ObjectRenderer, val density: Float, val textPaint: Paint?,
                        val objectsAt: Map<Int, ObjectSpan>, val blocks: List<Span>, val folded: List<Span>) {
        fun inCode(at: Int) = blocks.any { at >= it.location && at < it.end }
    }

    /** The spans that depend on more than one paragraph, for the whole note. */
    private fun wantedWhole(input: Input, core: OpenNote, results: WidgetEngine.Results): ArrayList<Wanted> {
        val out = ArrayList<Wanted>()
        fun add(span: Display, start: Int, end: Int) { if (end > start) out += Wanted(span, start, end) }
        val (text, renderer, density) = Triple(input.text, input.renderer, input.density)
        val colors = renderer.colors
        for (a in results.answers) if (a.location in text.indices && text[a.location] != '\uFFFC') add(Answer(a.text) { renderer.colors.onNote }, a.location, a.location + 1)
        for (block in input.blocks) {
            add(CodePanel(colors.code, density * 8), block.location, block.end)
            add(Mono(), block.location, block.end)
        }
        for (run in core.quoteRuns(0u, text.length.toUInt())) for (line in run.lines) {
            val para = span(line.paragraph)
            add(QuoteBar((line.indent - run.base).toInt() + 1, colors.accent, (density * 16).toInt(), density * 4), para.location, para.end)
        }
        // Collapsed sections' lines hidden. Added last, so a hidden line's own replacement (a chip, an image) gives way.
        for (range in input.folded) for (para in paragraphs(text, range)) {
            add(ZeroHeight(), para.location, para.end)
            add(Hidden(fold = true), para.location, para.end - if (para.end > para.location && text[para.end - 1] == '\n') 1 else 0)
        }
        return out
    }

    /** The spans of one paragraph that depend on it alone, added to `out`. */
    private fun wantedIn(input: Input, para: Span, out: MutableList<Wanted>) {
        fun add(span: Display, start: Int, end: Int) { if (end > start) out += Wanted(span, start, end) }
        val (text, renderer, density) = Triple(input.text, input.renderer, input.density)
        val colors = renderer.colors
        for (i in para.location until para.end) if (text[i] == '\uFFFC' && i !in input.objectsAt) add(Placeholder(colors.outline, density), i, i + 1)
        val tab = (density * 28).toInt()
        val room = (density * 28).toInt()
        val p = LineParser.parse(text, para)
        val code = input.inCode(para.location)
        val marker = p.marker
        if (!code && marker != null && marker != Marker.QUOTE) {
            // The indentation is the marker's room's: the tabs take none, so the item's lines all start after it.
            if (p.indent > 0) add(Hidden(), p.start, p.start + p.indent)
            val label = if (marker == Marker.NUMBERED) renderer.numberLabels[p.markerLocation] else null
            // A wider label than usual (`VIII.`) moves its item's text along.
            val width = if (label != null) maxOf(room, (density * 6 + (input.textPaint?.measureText(label) ?: (label.length * density * 8))).toInt()) else room
            // An image fits what's left of the line.
            val image = input.objectsAt[p.contentStart]?.takeIf { it.obj is Obj.Image }?.also { it.inset = p.indent * tab + width }
            add(LineMarker(p.indent * tab, width, marker, label, colors, density, atTop = image != null), para.location, maxOf(para.end, para.location + 1).coerceAtMost(text.length))
            if (marker == Marker.CHECKED || para.location in renderer.faded) add(Faded(colors.disabled), p.contentStart, p.contentEnd)
        } else if (p.indent > 0) for (k in 1..p.indent) add(Tabs(k * tab), para.location, para.end)
        if (code) return
        if (p.heading > 0) {
            // Material's Headline Small, Title Large and Title Medium, scaled from the body size; then bold
            // at the body size and below, like the Mac's.
            add(HeadingSize(when (p.heading) { 1 -> 1.5f; 2 -> 1.375f; 3 -> 1.125f; 4 -> 1f; 5 -> 0.9f; else -> 0.85f }), p.contentStart, p.contentEnd)
            if (p.heading >= 3) add(HeadingWeight(), p.contentStart, p.contentEnd)
        }
        for (c in CodeParser.inlineSpans(text, p.contentRange)) add(InlineCode(colors.code, density * 4), c.location, c.end)
    }

    private fun hiddenStarts(text: CharSequence, folded: List<Span>): Set<Int> {
        val out = HashSet<Int>()
        for (range in folded) for (para in paragraphs(text, range)) out += para.location
        return out
    }

    /**
     * The paragraphs to style again after a change to the text from `changed.location` to `changed.end` (where it is
     * now), or null when the code blocks or folds changed, which can change any paragraph: those the change touched,
     * and those whose numbered label changed. What was styled last time is moved along by the change to compare.
     */
    private fun regions(text: CharSequence, changed: Span?, renderer: ObjectRenderer, labels: Map<Int, String>, blocks: List<Span>, folded: List<Span>): List<Span>? {
        val old = renderer.styledLength
        if (old < 0) return null
        val delta = text.length - old
        val (from, to) = if (changed != null) changed.location to changed.end else 0 to 0
        // Where a position in the text styled last time can be now: before the change, after it, or (at its edge) either.
        fun now(k: Int): List<Int> = if (changed == null) listOf(k) else buildList { if (k <= from) add(k); if (k >= to - delta) add(k + delta) }
        fun same(was: List<Span>, now: List<Span>) = was.size == now.size &&
            was.zip(now).all { (a, b) -> b.location in now(a.location) && b.end in now(a.end) }
        if (!same(renderer.blocks, blocks) || !same(renderer.folded, folded)) return null
        val out = ArrayList<Span>()
        fun touch(at: Int) { if (at in 0..text.length) out += paragraphRange(text, at) }
        if (changed != null) {
            var at = paragraphRange(text, from.coerceIn(0, text.length))
            out += at
            while (at.end <= to && at.end < text.length) { at = paragraphRange(text, at.end); out += at }
        }
        val matched = HashSet<Int>()
        for ((k, label) in renderer.numberLabels) {
            val here = now(k).firstOrNull { labels[it] == label }
            if (here != null) matched += here else now(k).forEach(::touch)
        }
        for (k in labels.keys - matched) touch(k)
        return merged(out)
    }

    private fun span(t: TextSpan) = Span(t.location.toInt(), t.length.toInt())

    /** Ranges merged where they touch or overlap, in order. */
    private fun merged(ranges: List<Span>): List<Span> {
        val out = ArrayList<Span>()
        for (r in ranges.sortedBy { it.location }) {
            val last = out.lastOrNull()
            if (last != null && r.location <= last.end) out[out.size - 1] = Span(last.location, maxOf(last.end, r.end) - last.location)
            else out += r
        }
        return out
    }
}
