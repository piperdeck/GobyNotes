package app.gobynotes.android.editor

import android.text.Editable
import android.text.SpanWatcher
import android.text.Spannable
import android.text.SpannableStringBuilder
import android.text.TextWatcher
import app.gobynotes.android.format.LineSource
import app.gobynotes.android.format.Span
import app.gobynotes.android.format.StoredStyle
import java.util.IdentityHashMap

/**
 * The editor's text: its lines' styles are [LineStyleMark]s, which the parsers read ([LineSource]). It keeps the range
 * whose paragraphs' styles, objects or text changed since the editor last told the core ([changed]), as the Mac's
 * `NSTextStorage.editedRange`.
 */
class NoteText(source: CharSequence) : SpannableStringBuilder(source), LineSource {
    override fun storedStyle(paragraphStart: Int): StoredStyle = NoteContent.style(this, paragraphStart)?.stored ?: StoredStyle()

    /** What changed since the core was last told ([changed]), and since the text was last styled ([restyled]). */
    private val forCore = Changed()
    private val forStyle = Changed()

    /** The range changed since the last call, cleared, or null when nothing has. */
    fun changed(): Span? = forCore.take(length)
    /** The range changed since the last call to this, cleared, or null when nothing has. */
    fun restyled(): Span? = forStyle.take(length)

    private fun change(a: Int, b: Int) { forCore.add(a, b); forStyle.add(a, b) }

    /** A range of the text that changed, moved along by the edits after it. */
    private class Changed {
        var start = -1
        var end = -1
        fun add(a: Int, b: Int) { if (start < 0) { start = a; end = b } else { start = minOf(start, a); end = maxOf(end, b) } }
        fun take(length: Int): Span? {
            if (start < 0) return null
            val a = start.coerceIn(0, length)
            return Span(a, end.coerceIn(a, length) - a).also { start = -1 }
        }
        /** The text from `start` to `end` was replaced by `inserted` characters. */
        fun replaced(from: Int, to: Int, inserted: Int) {
            if (start < 0) return
            val delta = inserted - (to - from)
            if (start >= to) start += delta else if (start > from) start = from
            if (end >= to) end += delta else if (end > from) end = from + inserted
        }
    }

    override fun replace(start: Int, end: Int, tb: CharSequence?, tbstart: Int, tbend: Int): SpannableStringBuilder {
        val inserted = tbend - tbstart
        // What changed before moves along with the text.
        forCore.replaced(start, end, inserted)
        forStyle.replaced(start, end, inserted)
        change(start, start + inserted)
        // Watchers' own edits (the editor's, after the keyboard's) happen inside this one.
        val outer = moving
        moving = intArrayOf(end, inserted - (end - start))
        try { return super.replace(start, end, tb, tbstart, tbend) } finally { moving = outer }
    }

    override fun setSpan(what: Any?, start: Int, end: Int, flags: Int) {
        super.setSpan(layoutWatcher(what), start, end, flags)
        if (what is LineStyleMark || what is ObjectSpan) change(start, end)
    }

    override fun removeSpan(what: Any?) {
        if (what is LineStyleMark || what is ObjectSpan) getSpanStart(what).takeIf { it >= 0 }?.let { change(it, getSpanEnd(what)) }
        super.removeSpan(if (what is SpanWatcher) watchers.remove(what) ?: what else what)
    }

    // MARK: The layout's watcher

    /** The edit being made: where the text it replaced ended, and how much longer it made the text. */
    private var moving: IntArray? = null
    /** The layout's watchers, by the stand-ins set in their place ([layoutWatcher]). */
    private val watchers = IdentityHashMap<Any, LayoutWatcher>()

    /**
     * `what`, unless it's a `DynamicLayout`'s watcher, which gets a stand-in that passes on all it's told but the moves of
     * spans wholly after an edit, which Android reports for every one of them. The layout lays out again the text under
     * each one that can change the layout (every size, typeface and replacement span, and [LineMarker]), twice, and
     * the text under them hasn't changed: the layout moves its lines along with the edit itself. Those were most of a
     * keystroke's time in the middle of a long note.
     */
    private fun layoutWatcher(what: Any?): Any? {
        if (what !is SpanWatcher || what !is TextWatcher || what is LayoutWatcher || what.javaClass.name != "android.text.DynamicLayout\$ChangeWatcher") return what
        return watchers.getOrPut(what) { LayoutWatcher(what) }
    }

    private inner class LayoutWatcher(val watcher: Any) : TextWatcher, SpanWatcher {
        private val text = watcher as TextWatcher
        private val spans = watcher as SpanWatcher
        override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) = text.beforeTextChanged(s, start, count, after)
        override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) = text.onTextChanged(s, start, before, count)
        override fun afterTextChanged(s: Editable?) = text.afterTextChanged(s)
        override fun onSpanAdded(s: Spannable?, what: Any?, start: Int, end: Int) = spans.onSpanAdded(s, what, start, end)
        override fun onSpanRemoved(s: Spannable?, what: Any?, start: Int, end: Int) = spans.onSpanRemoved(s, what, start, end)
        override fun onSpanChanged(s: Spannable?, what: Any?, ostart: Int, oend: Int, nstart: Int, nend: Int) {
            val m = moving
            if (m != null && ostart >= m[0] && nstart - ostart == m[1] && nend - oend == m[1]) return
            spans.onSpanChanged(s, what, ostart, oend, nstart, nend)
        }
    }

    // The layout asks for its own watchers (to take an old layout's away): it's given them, not their stand-ins.
    override fun getSpanStart(what: Any?): Int = super.getSpanStart(if (what is SpanWatcher) watchers[what] ?: what else what)
    override fun getSpanEnd(what: Any?): Int = super.getSpanEnd(if (what is SpanWatcher) watchers[what] ?: what else what)
    override fun getSpanFlags(what: Any?): Int = super.getSpanFlags(if (what is SpanWatcher) watchers[what] ?: what else what)

    override fun <T : Any?> getSpans(queryStart: Int, queryEnd: Int, kind: Class<T>?): Array<T> {
        val found = super.getSpans(queryStart, queryEnd, kind)
        // Only a query for the layout's watcher's own class (which the stand-in isn't) needs it added.
        val watcher = watchers.keys.firstOrNull() ?: return found
        if (kind == null || !kind.isInstance(watcher) || kind.isAssignableFrom(LayoutWatcher::class.java)) return found
        val own = super.getSpans(queryStart, queryEnd, LayoutWatcher::class.java).map { it.watcher }
        @Suppress("UNCHECKED_CAST")
        val out = java.lang.reflect.Array.newInstance(kind, found.size + own.size) as Array<T>
        found.copyInto(out)
        own.forEachIndexed { i, w -> out[found.size + i] = kind.cast(w) }
        return out
    }
}
