package app.stickler.android.editor

import app.stickler.android.format.keptOffset
import app.stickler.android.format.shiftedOffset

import android.annotation.SuppressLint
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.text.Editable
import android.text.InputType
import android.text.SpannableStringBuilder
import android.text.Spanned
import android.text.TextWatcher
import android.view.Gravity
import android.view.MotionEvent
import android.view.VelocityTracker
import android.widget.EditText
import app.stickler.android.format.CodeParser
import app.stickler.android.format.Completions
import app.stickler.android.format.Markdown
import app.stickler.android.format.NoteHtml
import app.stickler.android.format.Paste
import app.stickler.android.format.StampFormat
import app.stickler.android.format.Styled
import app.stickler.android.Library
import app.stickler.android.format.Macro
import app.stickler.android.format.Span
import app.stickler.android.format.WidgetText
import app.stickler.android.format.outside
import app.stickler.android.format.bool
import app.stickler.android.format.obj
import app.stickler.android.format.with
import app.stickler.android.format.isoDate
import kotlinx.serialization.json.JsonArray
import java.time.Instant
import app.stickler.android.format.HeadingParser
import app.stickler.android.format.LineParser
import app.stickler.android.format.Marker
import app.stickler.android.format.Note
import app.stickler.android.format.NumberedLists
import app.stickler.android.format.Obj
import app.stickler.android.format.json
import app.stickler.android.format.paragraphRange
import app.stickler.android.format.paragraphs
import app.stickler.android.format.str
import kotlinx.serialization.json.JsonObject

/**
 * The note editor's text surface. Every object is a U+FFFC with an [ObjectSpan] holding its
 * saved JSON; formatting is [BoldMark] and friends; everything else is drawn by the [Styler]
 * and never saved.
 */
@SuppressLint("AppCompatCustomView", "ClickableViewAccessibility")
class NoteEditText(context: Context) : EditText(context) {
    private val density = resources.displayMetrics.density
    val renderer = ObjectRenderer(density) { (width - totalPaddingLeft - totalPaddingRight).takeIf { it > 0 } ?: resources.displayMetrics.widthPixels }
    var highlightColor: (String) -> Int = { 0x66FFEB3B }
    var autoPairs = true
    /** The highlight color the toolbar's highlighter uses. */
    var highlight = "yellow"
    var onChanged: () -> Unit = {}
    /** Nullable: EditText reports selection changes from its own constructor, before this is set. */
    var onSelection: (() -> Unit)? = null
    var onLinkTap: (String) -> Unit = {}
    var onObjectLongPress: (ObjectSpan) -> Unit = {}
    /** A tap on a widget chip that has options (a sum, count, math or paste). */
    var onWidgetTap: (ObjectSpan) -> Unit = {}
    var onStampTap: (ObjectSpan) -> Unit = {}
    var onTableTap: (ObjectSpan) -> Unit = {}
    /** In a table cell: tab-separated text pasted here fills cells instead; returns whether it did. */
    var onPasteGrid: ((String) -> Boolean)? = null
    /** Aliases for widget names, from Settings. */
    var aliases: Map<String, List<String>> = emptyMap()
    /** What the widgets show and math's answers, as of the last change. */
    val widgetResults get() = renderer.results
    var readOnly = false
        set(value) {
            field = value
            showSoftInputOnFocus = !value
            isCursorVisible = !value
        }

    private data class Fmt(val bold: Boolean = false, val italic: Boolean = false, val strike: Boolean = false, val highlight: String? = null)
    /** Formatting toggled on the toolbar with nothing selected, for what's typed next at `pendingAt`. */
    private var pending: Fmt? = null
    private var pendingAt = -1
    private var applying = false
    private var edit: Triple<Int, Int, Int>? = null
    private var replaced: CharSequence = ""
    private var replacedFormats: List<Fmt> = emptyList()
    private var formatBefore = Fmt()
    /**
     * The note as the core keeps it (core/src/open_note.rs), which answers questions about its structure: every edit to
     * the text goes to it as it's made ([TextWatcher.onTextChanged]), and the styles of the paragraphs a change touched
     * after it ([syncCore]).
     */
    var core = uniffi.stickler_core.OpenNote("", emptyList())
        private set
    /** In a debug build, where the core's answers and the Kotlin parsers' differed ([checkCore]). */
    val coreMismatches = ArrayList<String>()
    /** Line styles around an edit, as they were before it: see [settle]. */
    private var stylesBefore: Before? = null

    init {
        // The text keeps its lines' styles as spans the parsers read (NoteText).
        setEditableFactory(object : Editable.Factory() { override fun newEditable(source: CharSequence) = NoteText(source) })
        gravity = Gravity.TOP or Gravity.START
        background = null
        // Room in the left margin for folding chevrons, and on the right for the caret and letters that lean past their
        // width, which would otherwise be cut off at the edge.
        setPadding((density * 24).toInt(), paddingTop, (density * 8).toInt(), paddingBottom)
        inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_MULTI_LINE or InputType.TYPE_TEXT_FLAG_CAP_SENTENCES or InputType.TYPE_TEXT_FLAG_AUTO_CORRECT
        setHorizontallyScrolling(false)
        addTextChangedListener(object : TextWatcher {
            override fun beforeTextChanged(s: CharSequence, start: Int, count: Int, after: Int) {
                if (applying) return
                // Typing in one streak is one step to undo.
                val now = android.os.SystemClock.uptimeMillis()
                if (now - lastTyped > 1000 || !typingStep) remember(typing = true)
                lastTyped = now
                replaced = SpannableStringBuilder(s, start, start + count)
                replacedFormats = (start until start + count).map { format(it) }
                formatBefore = typingFormat(start)
                stylesBefore = capture(s as Spanned, start, count, after)
            }
            override fun onTextChanged(s: CharSequence, start: Int, before: Int, count: Int) {
                // Others' cursors stay with the characters they're beside until they say where they've moved.
                if (remoteCursors.isNotEmpty()) remoteCursors = remoteCursors.map { c ->
                    val a = shiftedOffset(c.location, start, before, count)
                    c.copy(location = a, length = shiftedOffset(c.location + c.length, start, before, count) - a)
                }
                core.edit(start.toUInt(), before.toUInt(), s.subSequence(start, start + count).toString())
                trace("edit at $start: ${before} → ${count} ${s.subSequence(start, start + count).toString().replace("\n", "⏎")}${if (applying) " (ours)" else ""}, composing ${composing(s)}")
                if (!applying) edit = Triple(start, before, count)
            }
            override fun afterTextChanged(e: Editable) {
                if (applying) return
                val (start, before, count) = edit ?: return
                edit = null
                // Typing was remembered before it changed the text.
                changing(record = false) { typed(e, start, before, count) }
            }
        })
        setOnLongClickListener { objectAt(lastTouchX, lastTouchY)?.let { onObjectLongPress(it); true } ?: false }
    }

    fun setSpellCheck(on: Boolean) {
        inputType = if (on) inputType and InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS.inv() or InputType.TYPE_TEXT_FLAG_AUTO_CORRECT
        else inputType and InputType.TYPE_TEXT_FLAG_AUTO_CORRECT.inv() or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
    }

    fun load(note: Note) {
        applying = true
        setText(NoteContent.editable(note, highlightColor), BufferType.EDITABLE)
        applying = false
        reloadCore()
        restyle()
    }

    fun content(base: Note): Note = NoteContent.note(base, text!!)

    /** The note as it changed elsewhere, put in place as an edit of only what changed, so the keyboard's word in
     * progress isn't lost or typed again: the caret and selection stay after the characters they followed, and the
     * scroll stays. */
    /** `typed`: text typed here while the change was on its way, put into it first (`retype`), so it's never taken out
     * and typed again under the keyboard's word in progress, which then lost letters or repeated them. */
    fun loadFromElsewhere(note: Note, typed: app.stickler.android.format.Retype? = null) {
        val e = text ?: return load(note)
        val old = e.toString()
        val fresh = NoteContent.editable(note, highlightColor)
        if (typed != null && typed.end <= fresh.length) fresh.replace(typed.start, typed.end, typed.text)
        trace("from elsewhere: ${old.length} → ${fresh.length} characters, typed again ${typed?.let { "${it.text.length} at ${it.start}" } ?: "none"}, composing ${composing(e)}")
        val new = fresh.toString()
        val (start, end) = selectionStart to selectionEnd
        val scroll = scrollY
        val prefix = old.commonPrefixWith(new).length
        var suffix = 0
        while (suffix < minOf(old.length, new.length) - prefix && old[old.length - 1 - suffix] == new[new.length - 1 - suffix]) suffix++
        applying = true
        if (prefix < old.length - suffix || prefix < new.length - suffix) e.replace(prefix, old.length - suffix, new, prefix, new.length - suffix)
        // The note's own data (formatting, objects, line marks) anywhere may have changed too: it's taken whole.
        for (kind in noteSpans) for (span in e.getSpans(0, e.length, kind)) e.removeSpan(span)
        for (kind in noteSpans) for (span in fresh.getSpans(0, fresh.length, kind)) e.setSpan(span, fresh.getSpanStart(span), fresh.getSpanEnd(span), fresh.getSpanFlags(span))
        applying = false
        syncCore()
        restyle()
        if (start >= 0) setSelection(keptOffset(old, new, start), keptOffset(old, new, end))
        scrollTo(scrollX, scroll)
    }

    private val noteSpans = listOf(BoldMark::class.java, ItalicMark::class.java, StrikeMark::class.java, HighlightMark::class.java,
        ObjectSpan::class.java, PlaceMark::class.java, LineStyleMark::class.java)

    /** Another device's cursor or selection in the note, in its person's color (specs/features/live-editing.md), at
     * offsets in this editor's text. */
    data class RemoteCursor(val location: Int, val length: Int, val color: Int)
    var remoteCursors: List<RemoteCursor> = emptyList()
        set(value) { if (field != value) { field = value; invalidate() } }

    private fun drawRemoteCursors(canvas: android.graphics.Canvas, l: android.text.Layout) {
        val n = text?.length ?: return
        val paint = android.graphics.Paint()
        canvas.save()
        canvas.translate(totalPaddingLeft.toFloat(), totalPaddingTop.toFloat())
        for (c in remoteCursors) {
            val start = c.location.coerceIn(0, n)
            val end = (c.location + c.length).coerceIn(start, n)
            if (end > start) {
                val path = android.graphics.Path()
                l.getSelectionPath(start, end, path)
                paint.color = c.color and 0x00FFFFFF or 0x40000000
                canvas.drawPath(path, paint)
            }
            val line = l.getLineForOffset(end)
            val x = l.getPrimaryHorizontal(end)
            paint.color = c.color
            canvas.drawRect(x - density, l.getLineTop(line).toFloat(), x + density, l.getLineBottom(line).toFloat(), paint)
        }
        canvas.restore()
    }

    fun restyle() {
        val e = text ?: return
        applying = true
        consolidate(e)
        lines = null
        // Code never carries formatting, so none comes back when its backticks go (as on the Mac).
        for (code in codeIn(e, 0, e.length)) for (kind in FORMATS) remove(kind, code.location, code.end)
        Styler.restyle(e, renderer, density, structure(), paint)
        applying = false
        checkCore()
        // Spans changed size: lay the text out again.
        requestLayout(); invalidate()
    }

    /** Runs `change` as one edit of ours, then restyles and reports the change. */
    private fun changing(record: Boolean = true, change: () -> Unit) {
        if (!applying && record) remember(typing = false)
        val was = applying
        applying = true
        try { change() } finally { applying = was }
        if (!was) {
            text?.let {
                applying = true
                if (smartChecklists) tidyChecklists()
                NoteContent.tidyStyles(it); NoteContent.tidyTrailer(it)
                applying = false
            }
            syncCore(); dropStaleFolds(); restyle(); onChanged()
        }
    }

    /** The core's note, told the styles of what's changed so far: for questions about the text as it is now. */
    private fun structure(): uniffi.stickler_core.OpenNote { syncCore(); return core }

    private fun span(t: uniffi.stickler_core.TextSpan) = Span(t.location.toInt(), t.length.toInt())

    /** Whether the paragraph starting at a location is in a fenced code block. */
    private fun codeTest(): (Int) -> Boolean {
        val blocks = structure().fencedBlocks().map(::span)
        return { loc -> blocks.any { loc >= it.location && loc < it.end } }
    }

    /** What folding the paragraph starting at `start` hides, or null when nothing's under it. */
    private fun hidden(start: Int): Span? = structure().hiddenRange(start.toUInt())?.let(::span)

    /** The core's note made afresh for the whole text (on loading it, or undoing). */
    private fun reloadCore() {
        val e = text ?: return
        core.destroy()
        core = NoteContent.coreNote(e)
        (e as? NoteText)?.changed()
    }

    /** Tells the core the styles of the paragraphs that changed since it was last told. */
    private fun syncCore() {
        val e = text as? NoteText ?: return
        val changed = e.changed() ?: return
        core.setStyles(NoteContent.paragraphStyles(e, changed))
    }

    /**
     * In a debug build, checks the core's answers against the Kotlin parsers still used elsewhere, as the Mac's
     * `coreMismatches` does (specs/long/2026-12-13-open-note.md): the text, and code blocks (the widget engine's and
     * paste's, until step 6). Differences go in [coreMismatches], which the device tests fail on.
     */
    private fun checkCore() {
        if (context.applicationInfo.flags and android.content.pm.ApplicationInfo.FLAG_DEBUGGABLE == 0) return
        val e = text ?: return
        val s = NoteContent.lines(e)
        fun miss(what: String) { coreMismatches += what; android.util.Log.w("Stickler", "core mismatch: $what") }
        if (core.text() != s.text) { miss("text: ${core.text().takeLast(20)} / ${s.text.takeLast(20)}"); return }
        val blocks = core.fencedBlocks().map { Span(it.location.toInt(), it.length.toInt()) }
        if (blocks != app.stickler.android.format.CodeParser.fencedBlocks(s)) miss("code blocks $blocks")
    }

    private var lines: app.stickler.android.format.StyledLines? = null
    /** The text with its lines' styles, as of the last restyle. */
    private fun lines() = lines ?: NoteContent.lines(text!!).also { lines = it }

    // MARK: Line styles

    /** What [settle] needs of the lines an edit touches, read before it. */
    private class Before(
        /** The style of the line the edit starts in, and of the one it ends in. */
        val first: JsonObject?, val last: JsonObject?,
        /** It starts at a line's start. */
        val atStart: Boolean,
        /** It takes whole lines away, from a line's start through a line break. */
        val wholeLines: Boolean,
        /** The styles there before it: any others are the inserted text's own. */
        val old: Set<LineStyleMark>,
        /** A Backspace at the start of a styled line's text, which takes its style off instead (lists.md, headings.md). */
        val unstyle: Boolean,
    )

    private fun capture(s: Spanned, start: Int, count: Int, after: Int): Before {
        val line = NoteContent.lineStart(s, start)
        val endLine = NoteContent.lineStart(s, start + count)
        val next = start + 1
        val nextLine = NoteContent.lineStart(s, next)
        val unstyle = count == 1 && after == 0 && next <= s.length && NoteContent.style(s, nextLine) != null &&
            (nextLine until next).all { s[it] == '\t' } && (next == nextLine || s[start] == '\t')
        return Before(
            NoteContent.style(s, line)?.json, NoteContent.style(s, endLine)?.json, start == line,
            start == line && count > 1 && s[start + count - 1] == '\n',
            s.getSpans(line, start + count, LineStyleMark::class.java).toSet(), unstyle,
        )
    }

    /**
     * Gives the lines an edit touched their styles: the line it starts in keeps its own (the one it ends in, when it took
     * whole lines away), even when it's joined to the next; new lines it makes are body text, or the inserted text's own;
     * and whole lines inserted at a line's start go above it, the line keeping its style. Return carries a list on itself
     * ([newLine]).
     */
    private fun settle(e: Editable, start: Int, before: Int, count: Int, b: Before) {
        if (b.unstyle) {
            e.insert(start, replaced)
            NoteContent.setStyle(e, NoteContent.lineStart(e, start + 1), null)
            setSelection(start + 1)
            return
        }
        val end = start + count
        val starts = ArrayList<Int>().apply {
            add(NoteContent.lineStart(e, start))
            for (i in start until end) if (e[i] == '\n') add(i + 1)
        }
        fun inserted(at: Int) = e.getSpans(at, at, LineStyleMark::class.java).firstOrNull { e.getSpanStart(it) == at && it !in b.old }?.json
        val kept = if (b.wholeLines) b.last else b.first
        // Lines inserted in front of a line's text (an empty line's is the end of a list).
        val linesInserted = count > 0 && e[end - 1] == '\n' && hasText(e, end)
        val styles = starts.mapIndexed { i, at ->
            when {
                b.atStart && linesInserted -> if (i == starts.lastIndex) kept else inserted(at)
                i == 0 -> (if (b.atStart) inserted(at) else null) ?: kept
                else -> inserted(at)
            }
        }
        for ((i, at) in starts.withIndex()) NoteContent.setStyle(e, at, styles[i], trailer = true)
    }

    /** Whether the line starting at `start` has any text (the trailer isn't). */
    private fun hasText(e: CharSequence, start: Int) = (start until NoteContent.lineEnd(e, start)).any { e[it] != '\n' && e[it] != NoteContent.TRAILER }

    /**
     * A list's first label and a space typed at a line's start (`1. `, `a) `, `(i) `…): a numbered item that looks like
     * it (in its own format unless that's its indent's default), of its own even right under another list.
     */
    private fun startNumbered(e: Editable, p: app.stickler.android.format.LinePrefix, start: Int, typed: Pair<String, String>) {
        val default = NumberedLists.levelDefaults[p.indent % 3] to "period"
        var style = JsonObject(mapOf("style" to json("numbered")) + if (typed == default) emptyMap() else mapOf("format" to
            JsonObject(mapOf("style" to json(typed.first), "punctuation" to json(typed.second), "background" to json(true)))))
        if (continuesAbove(e, p.start, p.indent)) style = style.with("start" to json("restart"))
        trigger(e, Span(p.contentStart, start + 1 - p.contentStart), style)
    }

    /** Whether a numbered item at `indent` on the line starting at `line` would count on from one above it. */
    private fun continuesAbove(e: Editable, line: Int, indent: Int): Boolean {
        var at = line
        while (at > 0) {
            at = NoteContent.lineStart(e, at - 1)
            val q = LineParser.parse(e, paragraphRange(e, at))
            if (q.indent > indent) continue
            return q.indent == indent && q.marker == Marker.NUMBERED
        }
        return false
    }

    /** Takes the characters a typed trigger was made of away, and gives the line `style`. Undo puts the characters back. */
    private fun trigger(e: Editable, chars: Span, style: JsonObject?) {
        remember(typing = false)
        e.delete(chars.location, chars.end)
        NoteContent.setStyle(e, NoteContent.lineStart(e, chars.location), style, trailer = true)
    }

    // MARK: Undo

    private class Snapshot(val text: CharSequence, val selStart: Int, val selEnd: Int)
    private val undoStack = ArrayList<Snapshot>()
    private val redoStack = ArrayList<Snapshot>()
    private var lastTyped = 0L
    private var typingStep = false
    /** Called when what can be undone or redone changes. */
    var onHistory: () -> Unit = {}
    val canUndo get() = undoStack.isNotEmpty()
    val canRedo get() = redoStack.isNotEmpty()

    /** The note's text with its own spans (formatting, objects, marks), each object copied, since objects change in place. */
    private fun snapshot(): Snapshot {
        val e = text!!
        val copy = NoteText(e.toString())
        for (span in e.getSpans(0, e.length, Any::class.java)) {
            val kept: Any = when (span) {
                is ObjectSpan -> ObjectSpan(span.obj)
                is BoldMark, is ItalicMark, is StrikeMark, is HighlightMark, is PlaceMark, is LineStyleMark -> span
                else -> continue
            }
            copy.setSpan(kept, e.getSpanStart(span), e.getSpanEnd(span), e.getSpanFlags(span))
        }
        return Snapshot(copy, selectionStart, selectionEnd)
    }

    /** Keeps the state before a change, for undo. */
    private fun remember(typing: Boolean) {
        if (text == null || readOnly) return
        undoStack += snapshot()
        if (undoStack.size > 200) undoStack.removeAt(0)
        redoStack.clear()
        typingStep = typing
        if (!typing) lastTyped = 0
        onHistory()
    }

    private fun restore(s: Snapshot) {
        applying = true
        setText(SpannableStringBuilder(s.text).also { c ->
            // Each restore gets objects of its own, so later changes don't reach back into history.
            for (o in c.getSpans(0, c.length, ObjectSpan::class.java)) {
                val a = c.getSpanStart(o); val b = c.getSpanEnd(o); val f = c.getSpanFlags(o)
                c.removeSpan(o); c.setSpan(ObjectSpan(o.obj), a, b, f)
            }
        }, BufferType.EDITABLE)
        applying = false
        reloadCore()
        setSelection(s.selStart.coerceIn(0, length()), s.selEnd.coerceIn(0, length()))
        typingStep = false
        restyle()
        onChanged()
        onHistory()
    }

    fun undo() { val s = undoStack.removeLastOrNull() ?: return; redoStack += snapshot(); restore(s) }
    fun redo() { val s = redoStack.removeLastOrNull() ?: return; undoStack += snapshot(); restore(s) }

    // MARK: Folding

    /** A collapsed paragraph left with nothing under it isn't collapsed any more (after an edit, never just on opening). */
    private fun dropStaleFolds() {
        val e = text ?: return
        for (m in e.getSpans(0, e.length, PlaceMark::class.java)) if (m.key == "collapsed" && hidden(e.getSpanStart(m)) == null) e.removeSpan(m)
    }

    /** Collapses or expands the paragraph starting at `start`; a caret it would hide goes to the end of that paragraph. */
    fun toggleFold(start: Int) {
        val e = text ?: return
        val marks = e.getSpans(start, start, PlaceMark::class.java).filter { it.key == "collapsed" && e.getSpanStart(it) == start }
        changing {
            if (marks.isNotEmpty()) marks.forEach(e::removeSpan)
            else e.setSpan(PlaceMark("collapsed", JsonObject(emptyMap())), start, start, Spanned.SPAN_MARK_MARK)
        }
        keepCaretVisible()
    }

    /** Moves a caret inside a collapsed section to the end of the line that hides it. */
    private fun keepCaretVisible() {
        val e = text ?: return
        val at = selectionStart
        val hidden = renderer.folded.firstOrNull { at >= it.location && at < it.end } ?: return
        setSelection(LineParser.parse(e, hidden.location - 1).contentEnd)
    }

    override fun onSelectionChanged(selStart: Int, selEnd: Int) {
        super.onSelectionChanged(selStart, selEnd)
        // Never after the trailer: what's typed there goes before it, on its line.
        @Suppress("UNNECESSARY_SAFE_CALL") text?.let { e ->
            if (e.isNotEmpty() && e[e.length - 1] == NoteContent.TRAILER && (selStart == e.length || selEnd == e.length) && NoteContent.style(e, e.length - 1) != null) {
                setSelection(minOf(selStart, e.length - 1), minOf(selEnd, e.length - 1)); return
            }
        }
        if (selStart != pendingAt) pending = null
        // EditText reports a selection from its own constructor, before the renderer exists.
        @Suppress("SENSELESS_COMPARISON", "UNNECESSARY_SAFE_CALL")
        val folded = (renderer as ObjectRenderer?)?.folded ?: return
        invalidate()
        if (selStart == selEnd && folded.any { selStart >= it.location && selStart < it.end }) { keepCaretVisible(); return }
        onSelection?.invoke()
    }

    // MARK: Formatting

    private fun format(i: Int): Fmt {
        val e = text ?: return Fmt()
        fun has(kind: Class<*>) = e.getSpans(i, i + 1, kind).any { e.getSpanStart(it) <= i && e.getSpanEnd(it) > i }
        val h = e.getSpans(i, i + 1, HighlightMark::class.java).firstOrNull { e.getSpanStart(it) <= i && e.getSpanEnd(it) > i }
        return Fmt(has(BoldMark::class.java), has(ItalicMark::class.java), has(StrikeMark::class.java), h?.color)
    }

    private val FORMATS = listOf(BoldMark::class.java, ItalicMark::class.java, StrikeMark::class.java, HighlightMark::class.java)

    /** Code blocks and inline code overlapping start..end. */
    private fun codeIn(e: CharSequence, start: Int, end: Int): List<Span> {
        val blocks = structure().fencedBlocks().map(::span)
        val inline = paragraphs(e).filter { p -> p.location <= end && p.end >= start && blocks.none { p.location >= it.location && p.location < it.end } }
            .flatMap { CodeParser.inlineSpans(e, LineParser.parse(e, it).contentRange) }
        return (blocks + inline).filter { it.location < maxOf(end, start + 1) && it.end > start }.sortedBy { it.location }
    }

    /** The code a caret at `at` types into: its code block, or the inline code it's between the backticks of. */
    private fun codeAt(e: CharSequence, at: Int): Span? = codeIn(e, at, at).firstOrNull {
        codeTest()(paragraphRange(e, at).location) || (at > it.location && at < it.end)
    }

    /** Whether formatting can apply here: some of the selected lines are outside code blocks. */
    fun canFormat(): Boolean {
        val e = text ?: return false
        val inBlock = codeTest()
        return selectedParagraphs().any { !inBlock(it) }
    }

    /** Whether all the selection's text outside code has `kind`. */
    private fun coveredOutsideCode(e: Editable, start: Int, end: Int, kind: Class<*>, match: (Any) -> Boolean = { true }): Boolean {
        val pieces = CodeParser.outside(codeIn(e, start, end), Span(start, end - start))
        return pieces.isNotEmpty() && pieces.all { NoteContent.covered(e, it.location, it.end, kind, match) }
    }

    /** What's typed at `at` looks like: toggled on the toolbar there, else the character before it, unless a line starts there. Nothing in code. */
    private fun typingFormat(at: Int): Fmt {
        pending?.takeIf { pendingAt == at }?.let { return it }
        val e = text ?: return Fmt()
        if (codeAt(e, at) != null) return Fmt()
        if (at == 0 || e[at - 1] == '\n' || e[at - 1] == '\uFFFC') return Fmt()
        return format(at - 1)
    }

    private fun apply(f: Fmt, start: Int, end: Int) {
        val e = text ?: return
        if (end <= start) return
        val flags = Spanned.SPAN_EXCLUSIVE_EXCLUSIVE
        if (f.bold) e.setSpan(BoldMark(), start, end, flags)
        if (f.italic) e.setSpan(ItalicMark(), start, end, flags)
        if (f.strike) e.setSpan(StrikeMark(), start, end, flags)
        f.highlight?.let { e.setSpan(HighlightMark(it, highlightColor(it)), start, end, flags) }
    }

    /** One span per run of each kind of formatting, so typing doesn't pile them up. */
    private fun consolidate(e: Editable) {
        for (kind in listOf(BoldMark::class.java, ItalicMark::class.java, StrikeMark::class.java)) {
            val spans = e.getSpans(0, e.length, kind)
            if (spans.size < 2) continue
            val on = BooleanArray(e.length)
            for (s in spans) { for (i in e.getSpanStart(s) until e.getSpanEnd(s)) on[i] = true; e.removeSpan(s) }
            for ((a, b) in NoteContent.runsOf(on.size) { on[it] }) e.setSpan(kind.getDeclaredConstructor().newInstance(), a, b, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
        }
        val highlights = e.getSpans(0, e.length, HighlightMark::class.java)
        if (highlights.size > 1) {
            val colors = arrayOfNulls<String>(e.length)
            for (h in highlights) { for (i in e.getSpanStart(h) until e.getSpanEnd(h)) colors[i] = h.color; e.removeSpan(h) }
            var i = 0
            while (i < colors.size) {
                val c = colors[i]
                if (c == null) { i++; continue }
                var j = i
                while (j < colors.size && colors[j] == c) j++
                e.setSpan(HighlightMark(c, highlightColor(c)), i, j, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
                i = j
            }
        }
    }

    private fun remove(kind: Class<*>, start: Int, end: Int) {
        val e = text ?: return
        for (s in e.getSpans(start, end, kind)) {
            val a = e.getSpanStart(s); val b = e.getSpanEnd(s)
            if (b <= start || a >= end) continue
            e.removeSpan(s)
            val make = { if (s is HighlightMark) HighlightMark(s.color, highlightColor(s.color)) else s.javaClass.getDeclaredConstructor().newInstance() }
            if (a < start) e.setSpan(make(), a, start, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
            if (b > end) e.setSpan(make(), end, b, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
        }
    }

    /** Bold, italic, strikethrough or a highlight: on for the selection unless it's all on already; with nothing selected, for what's typed next. */
    fun toggle(kind: String) {
        val e = text ?: return
        val start = selectionStart.coerceAtLeast(0); val end = selectionEnd.coerceAtLeast(0)
        val cls = when (kind) { "bold" -> BoldMark::class.java; "italic" -> ItalicMark::class.java; "strike" -> StrikeMark::class.java; else -> HighlightMark::class.java }
        if (!canFormat()) return
        if (start == end) {
            // A caret in inline code steps out of it: before it from its start, past it from anywhere else.
            codeAt(e, start)?.let { code -> setSelection(if (start <= code.location + ticks(e, code.location)) code.location else code.end) }
            val at = selectionStart
            val f = typingFormat(at)
            pending = when (kind) {
                "bold" -> f.copy(bold = !f.bold); "italic" -> f.copy(italic = !f.italic); "strike" -> f.copy(strike = !f.strike)
                else -> f.copy(highlight = if (f.highlight == highlight) null else highlight)
            }
            pendingAt = at
            onSelection?.invoke()
            return
        }
        changing {
            val match: (Any) -> Boolean = { kind != "highlight" || (it as HighlightMark).color == highlight }
            val on = coveredOutsideCode(e, start, end, cls, match)
            if (!on) {
                // Turning formatting on takes code off: inline code in the selection loses its backticks (the selection follows).
                val inBlock = codeTest()
                for (code in codeIn(e, start, end).filter { !inBlock(paragraphRange(e, it.location).location) }.reversed()) {
                    val n = ticks(e, code.location)
                    e.delete(code.end - n, code.end); e.delete(code.location, code.location + n)
                }
            }
            val a = selectionStart; val b = selectionEnd
            remove(cls, a, b)
            if (!on) when (kind) {
                "bold" -> apply(Fmt(bold = true), a, b)
                "italic" -> apply(Fmt(italic = true), a, b)
                "strike" -> apply(Fmt(strike = true), a, b)
                else -> apply(Fmt(highlight = highlight), a, b)
            }
        }
    }

    /** Whether the toolbar should show `kind` as on, at the caret or across the selection. */
    fun isOn(kind: String): Boolean {
        val e = text ?: return false
        val start = selectionStart.coerceAtLeast(0); val end = selectionEnd.coerceAtLeast(0)
        if (start == end) {
            val f = typingFormat(start)
            return when (kind) { "bold" -> f.bold; "italic" -> f.italic; "strike" -> f.strike; else -> f.highlight != null }
        }
        val cls = when (kind) { "bold" -> BoldMark::class.java; "italic" -> ItalicMark::class.java; "strike" -> StrikeMark::class.java; else -> HighlightMark::class.java }
        return coveredOutsideCode(e, start, end, cls)
    }

    private fun ticks(e: CharSequence, at: Int): Int { var n = 0; while (at + n < e.length && e[at + n] == '`') n++; return n }

    // MARK: Typing

    private val pairs = mapOf('(' to ')', '[' to ']', '{' to '}', '"' to '"', '\'' to '\'', '`' to '`', '“' to '”', '‘' to '’')

    private class AutoCloser

    private fun typed(e: Editable, start: Int, before: Int, count: Int) {
        val inserted = e.subSequence(start, start + count).toString()
        // Formatting: text the keyboard only re-sent keeps its own; new text takes what's typed there.
        val kept = replaced.toString().commonPrefixWith(inserted).length
        for (i in 0 until kept) apply(replacedFormats[i], start + i, start + i + 1)
        // A line break takes no formatting: a new line starts without it.
        if (inserted != "\n") apply(formatBefore, start + kept, start + count)
        stylesBefore?.let { b -> stylesBefore = null; settle(e, start, before, count, b); if (b.unstyle) return }
        if (count != 1) return
        val ch = inserted[0]
        val p = LineParser.parse(e, paragraphRange(e, start))
        val inCode = codeTest()(p.start)
        if (before == 0 && ch != '\n') {
            // Typing right after a widget starts a new line first; typing right before one pushes it down a line.
            if (start > 0 && isLineBlock(start - 1) && (start + 1 == e.length || e[start + 1] == '\n')) {
                e.insert(start, "\n"); return
            }
            if (isLineBlock(start + 1) && (start == 0 || e[start - 1] == '\n')) {
                e.insert(start + 1, "\n"); setSelection(start + 1); return
            }
        }
        // A space right after a widget's whole name (`:sum `) makes the widget.
        if (ch == ' ' && before == 0) {
            val typedText = NoteContent.lines(e).let { it.withText(it.text.removeRange(start, start + 1)) }
            val c = Completions.macros(typedText, start, aliases)
            val macro = c?.let { Completions.macroNamed(it.query, aliases) }
            if (c != null && macro != null && macro in c.matches) {
                e.delete(start, start + 1)
                insertMacro(macro, c.range)
                return
            }
        }
        when {
            // Typing an opener with something selected wraps it.
            before > 0 && ch in pairs && !inCode -> {
                val inner = SpannableStringBuilder(replaced)
                e.replace(start, start + 1, SpannableStringBuilder().append(ch).append(inner).append(pairs.getValue(ch)))
                setSelection(start + 1, start + 1 + inner.length)
            }
            before > 0 -> {}
            ch == '\n' -> newLine(e, start)
            inCode -> {}
            // Stepping over a closer that was put there automatically.
            start + 1 < e.length && e[start + 1] == ch && e.getSpans(start + 1, start + 2, AutoCloser::class.java).isNotEmpty() -> {
                e.getSpans(start + 1, start + 2, AutoCloser::class.java).forEach(e::removeSpan)
                e.delete(start + 1, start + 2)
            }
            // Typed triggers make the line's style, and are thrown away (formatting.md, "Markdown characters").
            ch == ' ' && p.marker == null && p.heading == 0 && start == p.contentStart + 1 && e[p.contentStart] in "*-" ->
                trigger(e, Span(p.contentStart, 2), NoteContent.styleFor(Marker.BULLET))
            ch == '[' && p.marker == null && p.heading == 0 && start == p.contentStart + 1 && e[p.contentStart] == '-' ->
                trigger(e, Span(p.contentStart, 2), NoteContent.styleFor(Marker.UNCHECKED))
            ch == '[' && p.marker == Marker.BULLET && start == p.contentStart ->
                trigger(e, Span(start, 1), NoteContent.styleFor(Marker.UNCHECKED))
            ch == ' ' && p.marker == null && p.heading == 0 && start > p.contentStart &&
                NumberedLists.typedStart(e.substring(p.contentStart, start)) != null ->
                startNumbered(e, p, start, NumberedLists.typedStart(e.substring(p.contentStart, start))!!)
            ch == ' ' && p.marker != Marker.QUOTE && start == p.contentStart + 1 && e[p.contentStart] == '>' ->
                trigger(e, Span(p.contentStart, 2), NoteContent.styleFor(Marker.QUOTE))
            ch == ' ' && p.marker == null && start in p.contentStart + 1..p.contentStart + HeadingParser.MAX_LEVEL &&
                (p.contentStart until start).all { e[it] == '#' } ->
                trigger(e, Span(p.contentStart, start + 1 - p.contentStart), NoteContent.styleFor(null, start - p.contentStart))
            autoPairs && ch in pairs && (start + 1 >= e.length || e[start + 1].isWhitespace() || e[start + 1] in ")]}") &&
                (ch !in "\"'`‘“" || start == 0 || !e[start - 1].isLetterOrDigit()) -> {
                e.insert(start + 1, pairs.getValue(ch).toString())
                e.setSpan(AutoCloser(), start + 1, start + 2, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
                setSelection(start + 1)
            }
        }
    }

    /** Return: continues a list or quote, ends one on an empty item, and finishes a code fence or a `---` rule. */
    private fun newLine(e: Editable, at: Int) {
        val p = LineParser.parse(e, paragraphRange(e, at))
        val tabs = "\t".repeat(p.indent)
        val fences = paragraphs(e).filter { it.location < at && CodeParser.isFence(e, LineParser.parse(e, it)) }
        val opening = CodeParser.isFence(e, p) && fences.size % 2 == 1 && paragraphs(e).none { it.location > at && CodeParser.isFence(e, LineParser.parse(e, it)) }
        val inCode = codeTest()(p.start)
        when {
            opening -> { e.insert(at + 1, "$tabs\n$tabs```"); setSelection(at + 1 + tabs.length) }
            inCode -> { e.insert(at + 1, tabs); setSelection(at + 1 + tabs.length) }
            p.marker == null && p.heading == 0 && e.substring(p.contentStart, p.contentEnd) == "---" -> {
                e.replace(p.contentStart, p.contentEnd, "\uFFFC")
                val widget = ObjectSpan(Obj.Widget(JsonObject(mapOf("kind" to json("hr"), "direction" to json("down")))))
                e.setSpan(widget, p.contentStart, p.contentStart + 1, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
            }
            (p.marker != null || p.heading > 0) && p.isContentEmpty && (p.heading > 0 || hasText(e, at + 1)) -> {
                // Return at the start of a heading's or an item's text moves it down a line.
                val style = NoteContent.style(e, p.start)?.json
                NoteContent.setStyle(e, p.start, null)
                e.insert(at + 1, tabs)
                NoteContent.setStyle(e, at + 1, style, trailer = true)
                setSelection(at + 1 + tabs.length)
            }
            p.marker != null && p.isContentEmpty -> {
                // Return on an empty item ends the list: its style and the new line go.
                e.delete(at, at + 1)
                NoteContent.setStyle(e, p.start, null)
            }
            p.marker != null -> {
                // The next item: the same style (unchecked, and a numbered one counting on in the same format), indented alike.
                val style = NoteContent.style(e, p.start)?.json
                val next = when (p.marker) {
                    Marker.UNCHECKED, Marker.CHECKED -> NoteContent.styleFor(Marker.UNCHECKED)
                    Marker.NUMBERED -> JsonObject(mapOf("style" to json("numbered")) + (style?.get("format")?.let { mapOf("format" to it) } ?: emptyMap()))
                    else -> NoteContent.styleFor(p.marker)
                }
                e.insert(at + 1, tabs)
                NoteContent.setStyle(e, at + 1, next, trailer = true)
                setSelection(at + 1 + tabs.length)
            }
            p.indent > 0 -> { e.insert(at + 1, tabs); setSelection(at + 1 + tabs.length) }
        }
    }

    // MARK: Widgets

    /** Whether the character at `i` is a widget or a table, which keep to lines of their own. */
    private fun isLineBlock(i: Int): Boolean {
        val e = text ?: return false
        if (i < 0 || i >= e.length || e[i] != '\uFFFC') return false
        val o = e.getSpans(i, i + 1, ObjectSpan::class.java).firstOrNull()?.obj ?: return false
        return o is Obj.Table || (o is Obj.Widget && o.json.str("kind") != "numlist")
    }

    /** Replaces `range` (what was typed) with what the macro makes: a widget on its own line, a numbered item, a table or a date stamp. */
    fun insertMacro(macro: Macro, range: Span) = changing {
        val e = text!!
        when {
            macro.isStamp -> {
                e.replace(range.location, range.end, "\uFFFC")
                e.setSpan(ObjectSpan(Obj.Stamp(JsonObject(mapOf("kind" to json(macro.name), "date" to json(isoDate(Instant.now())))))),
                    range.location, range.location + 1, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
                if (range.location + 1 >= e.length || e[range.location + 1] != ' ') e.insert(range.location + 1, " ")
                setSelection(range.location + 2)
            }
            macro.name == "numlist" -> {
                val p = LineParser.parse(e, paragraphRange(e, range.location))
                e.delete(p.contentStart, range.end)
                NoteContent.setStyle(e, p.start, NoteContent.styleFor(Marker.NUMBERED), trailer = true)
                setSelection(p.contentStart)
            }
            else -> {
                val obj: Obj = if (macro.name == "table") Obj.Table(JsonObject(mapOf("cells" to JsonArray(listOf(JsonArray(listOf(json(""))))))))
                    else Obj.Widget(JsonObject(mapOf("kind" to json(macro.name), "direction" to json(WidgetText.defaultDirection(macro.name)))))
                e.replace(range.location, range.end, "\uFFFC")
                // Formatting typed on the line doesn't go with the widget.
                for (kind in listOf(BoldMark::class.java, ItalicMark::class.java, StrikeMark::class.java, HighlightMark::class.java)) remove(kind, range.location, range.location + 1)
                e.setSpan(ObjectSpan(obj), range.location, range.location + 1, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
                val end = range.location + 1
                // The caret goes on an empty line below it: the next one, if that's empty already.
                val reuse = end < e.length && e[end] == '\n' && (end + 1 == e.length || e[end + 1] == '\n')
                if (if (obj is Obj.Table) end >= e.length || e[end] != '\n' else !reuse) e.insert(end, "\n")
                setSelection((range.location + 2).coerceAtMost(e.length))
                if (macro.name == "paste") post { onPasteWidgetAdded() }
            }
        }
    }

    // MARK: Paste widgets

    /** Called the first time a `:paste` is added from here, to explain what Android allows. */
    var onPasteWidgetAdded: () -> Unit = {}
    /** When the newest clip this note has seen was made, so only newer copies are written. */
    private var lastClip = -1L

    /** Notes the clip on the clipboard now as seen: what was copied before the note opened isn't written. */
    fun markClipboardSeen() {
        val cm = context.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
        lastClip = runCatching { cm.primaryClipDescription?.timestamp }.getOrNull() ?: 0L
    }

    /**
     * Writes what's been copied since the last look into every `:paste` in the note, as the Mac's checkClipboard
     * does: each inserts a line or overwrites the next one, and moves on past it. One undoable step.
     */
    fun checkClipboard() {
        if (readOnly) return
        val e = text ?: return
        val pasteWidgets = e.getSpans(0, e.length, ObjectSpan::class.java).filter { (it.obj as? Obj.Widget)?.json?.str("kind") == "paste" }
        val cm = context.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
        val description = runCatching { cm.primaryClipDescription }.getOrNull() ?: return
        if (description.timestamp <= lastClip) return
        lastClip = description.timestamp
        if (pasteWidgets.isEmpty()) return
        val clip = cm.primaryClip ?: return
        val raw = Paste.sanitize((0 until clip.itemCount).joinToString("\n") { clip.getItemAt(it).coerceToText(context).toString() }).trim('\n')
        if (raw.isBlank()) return
        changing {
            for (widget in pasteWidgets) {
                val entry = Styled(raw)
                val links = Paste.makeChips(entry)
                Paste.makeTables(entry)
                pasteEntry(entry, widget)
                for (span in e.getSpans(0, e.length, ObjectSpan::class.java)) if (links.any { it === span.obj }) post { onPasteURL(span) }
            }
        }
    }

    private fun isEndLine(e: CharSequence, para: Span): Boolean {
        val p = LineParser.parse(e, para)
        if (p.contentEnd - p.contentStart != 1) return false
        return (objectAt(p.contentStart) as? Obj.Widget)?.json?.str("kind") == "end"
    }

    private fun objectAt(i: Int): Obj? = text?.getSpans(i, i + 1, ObjectSpan::class.java)?.firstOrNull { text!!.getSpanStart(it) == i }?.obj

    private fun isBlockLine(e: CharSequence, para: Span): Boolean {
        val p = LineParser.parse(e, para)
        return p.contentEnd - p.contentStart == 1 && (isLineBlock(p.contentStart) || objectAt(p.contentStart) is Obj.Image)
    }

    /** Where a `:paste` writes next: null to insert a line, the line to overwrite (and block lines skipped on the way), or "end" at an `:end`. */
    private sealed class Target { object Insert : Target(); object AtEnd : Target(); class Overwrite(val line: Span, val skipping: Span?) : Target() }

    private fun pasteTarget(e: CharSequence, location: Int, widget: JsonObject): Target {
        if (widget.obj("paste")?.bool("overwrite") != true) return Target.Insert
        val down = widget.str("direction") !in listOf("up", "left")
        var para = paragraphRange(e, location)
        var skipped: Span? = null
        while (true) {
            if (down) { if (para.end >= e.length) return Target.Insert; para = paragraphRange(e, para.end) }
            else { if (para.location == 0) return Target.Insert; para = paragraphRange(e, para.location - 1) }
            if (isEndLine(e, para)) return Target.AtEnd
            if (isBlockLine(e, para)) { skipped = skipped?.let { Span(minOf(it.location, para.location), maxOf(it.end, para.end) - minOf(it.location, para.location)) } ?: para; continue }
            return Target.Overwrite(para, skipped)
        }
    }

    private fun switchToInsert(span: ObjectSpan) {
        val json = span.obj.json
        span.obj = Obj.Widget(json.with("paste" to JsonObject((json.obj("paste") ?: JsonObject(emptyMap())) + ("overwrite" to json(false)) - "backAndForth" - "crossed")))
    }

    /** Writes `entry` where the `:paste` on `span` points, carrying the widget along. */
    private fun pasteEntry(entry: Styled, span: ObjectSpan) {
        val e = text!!
        val location = e.getSpanStart(span)
        if (location < 0) return
        if (pasteTarget(e, location, span.obj.json) == Target.AtEnd) switchToInsert(span)
        val own = LineParser.parse(e, paragraphRange(e, location))
        val down = span.obj.json.str("direction") !in listOf("up", "left")
        fun body(p: Span): CharSequence = e.subSequence(p.location, if (p.end > p.location && e[p.end - 1] == '\n') p.end - 1 else p.end)
        when (val target = pasteTarget(e, location, span.obj.json)) {
            Target.AtEnd -> return
            Target.Insert -> {
                // The new line keeps the widget's indentation.
                Paste.normalizeLists(entry, Paste.FirstLine.CONVERT)
                val line = SpannableStringBuilder("\t".repeat(own.indent)).append(NoteContent.spannable(entry, highlightColor))
                if (down) e.insert(own.start, line.append("\n")) else e.insert(own.contentEnd, SpannableStringBuilder("\n").append(line))
            }
            is Target.Overwrite -> {
                val p = LineParser.parse(e, target.line)
                val written = SpannableStringBuilder(body(target.line))
                val hasBlocks = entry.objects().any { (_, o) -> o is Obj.Image || o is Obj.Table }
                if (hasBlocks) { written.clear(); written.append(NoteContent.spannable(entry, highlightColor)) }
                else {
                    // The line keeps its indentation, list marker and heading marks.
                    Paste.normalizeLists(entry, if (p.marker == null) Paste.FirstLine.CONVERT else Paste.FirstLine.STRIP)
                    val keep = (HeadingParser.marksRange(e, p)?.end ?: p.contentStart) - p.start
                    written.replace(keep, written.length, NoteContent.spannable(entry, highlightColor))
                }
                val ownLine = e.subSequence(own.start, own.contentEnd)
                val between = target.skipping?.let { listOf(body(it)) }.orEmpty()
                val (range, lines) = if (down) Span(own.start, target.line.end - own.start) to (between + listOf(written, ownLine))
                    else Span(target.line.location, own.paragraphRange.end - target.line.location) to (listOf(ownLine, written) + between)
                val replacement = SpannableStringBuilder()
                lines.forEachIndexed { i, l -> if (i > 0) replacement.append("\n"); replacement.append(l) }
                if (range.end > 0 && e[range.end - 1] == '\n') replacement.append("\n")
                e.replace(range.location, range.end, replacement)
                // Moved along with the write: up against an `:end` now, it inserts from here on.
                val moved = e.getSpans(0, e.length, ObjectSpan::class.java).firstOrNull { it.obj.json === span.obj.json || it === span }
                if (moved != null && pasteTarget(e, e.getSpanStart(moved), moved.obj.json) == Target.AtEnd) switchToInsert(moved)
            }
        }
    }

    /** Replaces a range with text and selects what's given: a math operation, or a variable's whole name. */
    fun applyEdit(edit: Completions.Edit) = changing {
        val e = text!!
        e.replace(edit.range.location, edit.range.end, edit.text)
        setSelection(edit.selection.location, edit.selection.end)
    }

    // MARK: Lines

    /** The paragraphs the selection touches. */
    private fun selectedParagraphs(): List<Int> {
        val e = text ?: return emptyList()
        val start = selectionStart.coerceAtLeast(0); val end = selectionEnd.coerceAtLeast(start)
        val last = if (end > start) end - 1 else end
        return paragraphs(e).map { it.location }.filter { it in paragraphRange(e, start).location..paragraphRange(e, last).location }
            .ifEmpty { listOf(paragraphRange(e, start).location) }
    }

    /** Edits each selected paragraph, last first so locations hold, keeping the selection on the same text. */
    private fun eachParagraph(starts: List<Int> = selectedParagraphs(), change: (Editable, Int) -> Unit) = changing {
        val e = text!!
        for (start in starts.sortedDescending()) change(e, start)
    }

    /** The selected lines outside code blocks: a code block is its lines' text style, so others don't apply there. */
    private fun styledParagraphs(): List<Int> {
        val e = text ?: return emptyList()
        val inBlock = codeTest()
        return selectedParagraphs().filterNot(inBlock)
    }

    /** Makes a line body text. */
    private fun clearStyle(e: Editable, start: Int) = NoteContent.setStyle(e, NoteContent.lineStart(e, start), null)

    /** Sets `marker` on each selected line, or takes it off when they all have it. */
    fun toggleMarker(marker: Marker) {
        val e = text ?: return
        val starts = styledParagraphs().ifEmpty { return }
        val all = starts.all { LineParser.parse(e, paragraphRange(e, it)).marker.let { m -> m == marker || (marker.isCheckbox && m?.isCheckbox == true) } }
        eachParagraph(starts) { ed, start -> NoteContent.setStyle(ed, NoteContent.lineStart(ed, start), if (all) null else NoteContent.styleFor(marker), trailer = true) }
    }

    /** Body → H1 → … → H6 → body, on each selected line. */
    fun cycleHeading() {
        eachParagraph(styledParagraphs().ifEmpty { return }) { e, start ->
            val level = LineParser.parse(e, paragraphRange(e, start)).heading
            NoteContent.setStyle(e, NoteContent.lineStart(e, start), NoteContent.styleFor(null, (level + 1) % (HeadingParser.MAX_LEVEL + 1)), trailer = true)
        }
    }

    /** Indents (or outdents) the selected lines and the lines nested under them. */
    fun indent(by: Int) {
        val e = text ?: return
        val starts = selectedParagraphs().toMutableList()
        val all = paragraphs(e).map { it.location }
        val lastIndent = LineParser.parse(e, paragraphRange(e, starts.last())).indent
        for (next in all.filter { it > starts.last() }) {
            if (LineParser.parse(e, paragraphRange(e, next)).indent > lastIndent) starts += next else break
        }
        eachParagraph(starts) { ed, start ->
            val indent = LineParser.parse(ed, paragraphRange(ed, start)).indent
            if (by > 0 && indent < LineParser.MAX_INDENT) ed.insert(start, "\t")
            if (by < 0 && indent > 0) ed.delete(start, start + 1)
        }
    }

    /** Sets each selected line to heading `level` (1…6), or body text with 0. */
    fun setHeading(level: Int) = eachParagraph(styledParagraphs().ifEmpty { return }) { e, start ->
        NoteContent.setStyle(e, NoteContent.lineStart(e, start), NoteContent.styleFor(null, level), trailer = true)
    }

    /** Takes bold, italic, strikethrough and highlighting off the selection. */
    fun clearFormatting() {
        val start = selectionStart; val end = selectionEnd
        if (start >= end) { pending = Fmt(); pendingAt = start; return }
        changing { for (kind in listOf(BoldMark::class.java, ItalicMark::class.java, StrikeMark::class.java, HighlightMark::class.java)) remove(kind, start, end) }
    }

    /** Where the lines nested deeper than the paragraph starting at `start` end. */
    private fun childrenEnd(e: CharSequence, block: Span): Int {
        val base = LineParser.parse(e, paragraphRange(e, block.location)).indent
        var end = block.end
        while (end < e.length) {
            val next = paragraphRange(e, end)
            if (next.length <= 0 || LineParser.parse(e, next).indent <= base) break
            end = next.end
        }
        return end
    }

    /**
     * Swaps the selected lines, with the lines nested under them (and any they hide), with the line above or
     * below, hopping over a sibling's nested lines as a whole, as the Mac's moveLines does.
     */
    fun moveLines(up: Boolean) {
        val e = text ?: return
        val starts = selectedParagraphs()
        var block = Span(starts.first(), paragraphRange(e, starts.last()).end - starts.first())
        renderer.folded.firstOrNull { it.location == block.end }?.let { block = Span(block.location, it.end - block.location) }
        block = Span(block.location, maxOf(block.end, childrenEnd(e, block)) - block.location)
        val level = LineParser.parse(e, paragraphRange(e, block.location)).indent
        var neighbor: Span
        if (up) {
            if (block.location == 0) return
            neighbor = paragraphRange(e, block.location - 1)
            var start = neighbor.location
            while (start > 0 && LineParser.parse(e, paragraphRange(e, start)).indent > level) start = paragraphRange(e, start - 1).location
            if (start < neighbor.location) neighbor = Span(start, block.location - start)
        } else {
            if (block.end >= e.length) return
            neighbor = paragraphRange(e, block.end)
            if (LineParser.parse(e, neighbor).indent == level) neighbor = Span(neighbor.location, childrenEnd(e, neighbor) - neighbor.location)
        }
        val (first, second) = if (up) neighbor to block else block to neighbor
        val selStart = selectionStart; val selEnd = selectionEnd
        changing {
            val upper = SpannableStringBuilder(e.subSequence(first.location, first.end))
            val lower = SpannableStringBuilder(e.subSequence(second.location, second.end))
            // The lower one may lack a newline (at the end of the note); after the swap it goes between them.
            if (!lower.endsWith("\n")) { lower.append("\n"); upper.delete(upper.length - 1, upper.length) }
            e.replace(first.location, second.end, SpannableStringBuilder(lower).append(upper))
            val moved = if (up) first.location else first.location + lower.length
            val delta = moved - block.location
            setSelection((selStart + delta).coerceIn(0, e.length), (selEnd + delta).coerceIn(0, e.length))
        }
    }

    /** Backticks around the selection, a fenced block around several lines, or a pair to type into. */
    fun toggleCode() = changing {
        val e = text!!
        val start = selectionStart; val end = selectionEnd
        when {
            start == end -> { e.insert(start, "``"); setSelection(start + 1) }
            e.substring(start, end).contains('\n') -> {
                // The lines become a code block, their one text style: markers and heading marks go first.
                for (p in styledParagraphs().sortedDescending()) clearStyle(e, p)
                val a = paragraphRange(e, selectionStart).location
                val b = LineParser.parse(e, paragraphRange(e, maxOf(a, selectionEnd - 1))).contentEnd
                e.insert(b, "\n```"); e.insert(a, "```\n")
            }
            else -> { e.insert(end, "`"); e.insert(start, "`"); setSelection(start + 1, end + 1) }
        }
    }

    // MARK: Objects

    /** Puts an object at the caret, in place of the selection. Images and other blocks go on a line of their own. */
    fun insertObject(obj: Obj): ObjectSpan = ObjectSpan(obj).also { span ->
        changing {
            val e = text!!
            var at = selectionStart.coerceAtLeast(0)
            e.delete(at, selectionEnd.coerceAtLeast(at))
            val block = obj is Obj.Image || obj is Obj.Table
            if (block && at > 0 && e[at - 1] != '\n') { e.insert(at, "\n"); at++ }
            e.insert(at, "\uFFFC")
            e.setSpan(span, at, at + 1, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
            if (block && (at + 1 >= e.length || e[at + 1] != '\n')) e.insert(at + 1, "\n")
            setSelection((if (block) at + 2 else at + 1).coerceAtMost(e.length))
        }
    }

    /** Makes `start until end` (a `#` and what was typed after it) the tag `name`. */
    fun insertTag(start: Int, end: Int, name: String) = changing {
        val e = text!!
        e.replace(start, end, "\uFFFC")
        e.setSpan(ObjectSpan(Obj.Tag(JsonObject(mapOf("name" to json(name))))), start, start + 1, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
        setSelection(start + 1)
    }

    /** Puts the caret at the end of the note, on a line of its own. */
    fun moveToEnd() {
        val e = text ?: return
        if (e.isNotEmpty() && e[e.length - 1] != '\n') changing { e.append("\n") }
        setSelection(e.length)
    }

    /** Adds text at the end of the note, on new lines, as one change. */
    fun appendText(t: String) {
        moveToEnd()
        changing { val e = text!!; e.append(t.replace("\r\n", "\n").replace("\uFFFC", "")); setSelection(e.length) }
    }

    /** Changes an object's saved data (a link's title once it's fetched, say). */
    fun update(span: ObjectSpan, json: JsonObject) {
        val e = text ?: return
        val at = e.getSpanStart(span)
        if (at < 0) return
        span.obj = when (span.obj) {
            is Obj.Link -> Obj.Link(json); is Obj.Image -> Obj.Image(json); is Obj.Widget -> Obj.Widget(json)
            is Obj.Table -> Obj.Table(json); is Obj.Stamp -> Obj.Stamp(json); is Obj.Check -> Obj.Check(json); is Obj.Tag -> Obj.Tag(json)
        }
        changing { e.removeSpan(span); e.setSpan(span, at, at + 1, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE) }
    }

    fun remove(span: ObjectSpan) {
        val e = text ?: return
        val at = e.getSpanStart(span)
        if (at >= 0) changing { e.delete(at, at + 1) }
    }

    // MARK: Hardware keyboard

    /** Ctrl shortcuts, as the Mac's ⌘ ones. */
    var onLinkShortcut: () -> Unit = {}

    override fun onKeyShortcut(keyCode: Int, event: android.view.KeyEvent): Boolean {
        if (readOnly) return super.onKeyShortcut(keyCode, event)
        val shift = event.isShiftPressed
        val alt = event.isAltPressed
        when {
            keyCode == android.view.KeyEvent.KEYCODE_Z -> if (shift) redo() else undo()
            keyCode == android.view.KeyEvent.KEYCODE_Y && !shift -> redo()
            keyCode == android.view.KeyEvent.KEYCODE_B && !shift -> toggle("bold")
            keyCode == android.view.KeyEvent.KEYCODE_I && !shift -> toggle("italic")
            keyCode == android.view.KeyEvent.KEYCODE_X && shift -> toggle("strike")
            keyCode == android.view.KeyEvent.KEYCODE_H && shift -> toggle("highlight")
            keyCode == android.view.KeyEvent.KEYCODE_C && alt -> toggleCode()
            keyCode == android.view.KeyEvent.KEYCODE_BACKSLASH -> clearFormatting()
            keyCode == android.view.KeyEvent.KEYCODE_K -> onLinkShortcut()
            alt && keyCode in listOf(android.view.KeyEvent.KEYCODE_0, android.view.KeyEvent.KEYCODE_1, android.view.KeyEvent.KEYCODE_2, android.view.KeyEvent.KEYCODE_3) ->
                setHeading(keyCode - android.view.KeyEvent.KEYCODE_0)
            shift && keyCode == android.view.KeyEvent.KEYCODE_7 -> toggleMarker(Marker.BULLET)
            shift && keyCode == android.view.KeyEvent.KEYCODE_L -> toggleMarker(Marker.UNCHECKED)
            keyCode == android.view.KeyEvent.KEYCODE_APOSTROPHE -> toggleMarker(Marker.QUOTE)
            keyCode == android.view.KeyEvent.KEYCODE_RIGHT_BRACKET -> indent(1)
            keyCode == android.view.KeyEvent.KEYCODE_LEFT_BRACKET -> indent(-1)
            else -> return super.onKeyShortcut(keyCode, event)
        }
        return true
    }

    override fun onKeyDown(keyCode: Int, event: android.view.KeyEvent): Boolean {
        if (!readOnly && !event.isCtrlPressed) {
            when {
                keyCode == android.view.KeyEvent.KEYCODE_TAB && !event.isAltPressed -> { indent(if (event.isShiftPressed) -1 else 1); return true }
                event.isAltPressed && keyCode == android.view.KeyEvent.KEYCODE_DPAD_UP -> { moveLines(up = true); return true }
                event.isAltPressed && keyCode == android.view.KeyEvent.KEYCODE_DPAD_DOWN -> { moveLines(up = false); return true }
            }
        }
        return super.onKeyDown(keyCode, event)
    }

    // MARK: Paste

    /** How stamps are written in copied text. */
    var stampFormat = StampFormat.ISO

    override fun onTextContextMenuItem(id: Int): Boolean {
        if (id == android.R.id.undo) { undo(); return true }
        if (id == android.R.id.redo) { redo(); return true }
        if (id == android.R.id.copy || id == android.R.id.cut) {
            val start = selectionStart; val end = selectionEnd
            if (start < 0 || end <= start) return super.onTextContextMenuItem(id)
            copy(start, end)
            if (id == android.R.id.cut && !readOnly) changing { text!!.delete(start, end) }
            return true
        }
        if (id != android.R.id.paste && id != android.R.id.pasteAsPlainText) return super.onTextContextMenuItem(id)
        if (readOnly) return true
        val clip = (context.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager).primaryClip ?: return true
        paste(clip, plain = id == android.R.id.pasteAsPlainText)
        return true
    }

    /**
     * Puts the selection on the clipboard: Markdown for other apps' plain text, HTML for their rich text, and the
     * note fragment itself (in the clip's extras) so a paste into Stickler gets everything back.
     */
    private fun copy(start: Int, end: Int) {
        val e = text ?: return
        // The first line keeps its style when it's copied from the start of its text.
        val from = start
        val piece = SpannableStringBuilder(e, from, end)
        if (from > LineParser.parse(e, paragraphRange(e, from)).contentStart) NoteContent.setStyle(piece, 0, null)
        val fragment = NoteContent.note(Note.new(), piece)
        var markdown = Markdown(stampFormat).export(fragment)
        if (markdown.endsWith("\n") && !e.substring(from, end).endsWith("\n")) markdown = markdown.dropLast(1)
        val clip = ClipData.newHtmlText("Note", markdown, NoteHtml.of(fragment, Markdown(stampFormat)))
        clip.description.extras = android.os.PersistableBundle().apply { putString(FRAGMENT, fragment.encode()) }
        (context.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager).setPrimaryClip(clip)
    }

    private fun paste(clip: ClipData, plain: Boolean) {
        val e = text!!
        val start = selectionStart.coerceAtLeast(0); val end = selectionEnd.coerceAtLeast(start)
        val p = LineParser.parse(e, paragraphRange(e, start))
        val inCode = codeTest()(p.start) || CodeParser.inlineSpans(e, p.contentRange).any { start > it.location && start < it.end }
        // Copied from Stickler: everything as it was.
        val fragment = if (plain) null else clip.description.extras?.getString(FRAGMENT)?.let(Note::load)
        val incoming: SpannableStringBuilder
        val links = ArrayList<Obj.Link>()
        if (fragment != null) {
            incoming = NoteContent.editable(fragment, highlightColor)
            incoming.getSpans(0, incoming.length, PlaceMark::class.java).forEach(incoming::removeSpan)
            // An empty last line's style has nowhere to go in the middle of a note.
            if (incoming.endsWith(NoteContent.TRAILER.toString())) { NoteContent.setStyle(incoming, incoming.length - 1, null); incoming.delete(incoming.length - 1, incoming.length) }
        } else {
            // Images: each on a line of its own.
            val images = (0 until clip.itemCount).mapNotNull { i -> clip.getItemAt(i).uri?.takeIf { context.contentResolver.getType(it)?.startsWith("image/") == true } }
            if (images.isNotEmpty()) {
                for (uri in images) Library.shared.addImage(context, uri)?.let { insertObject(Obj.Image(JsonObject(mapOf("file" to json(it), "alignment" to json("left"))))) }
                return
            }
            val pastedText = (0 until clip.itemCount).joinToString("\n") { clip.getItemAt(it).coerceToText(context).toString() }
            if ('\t' in pastedText && onPasteGrid?.invoke(Paste.sanitize(pastedText)) == true) return
            val html = if (plain) null else (0 until clip.itemCount).firstNotNullOfOrNull { clip.getItemAt(it).htmlText }
            val styled = if (html != null) fromHtml(html) else Styled(Paste.sanitize((0 until clip.itemCount).joinToString("\n") { clip.getItemAt(it).coerceToText(context).toString() }))
            // Plain text takes on what's being typed, as typing would.
            if (html == null) typingFormat(start).let { f -> styled.update(Span(0, styled.length)) { a -> a.copy(bold = f.bold, italic = f.italic, strike = f.strike, highlight = if (inCode) null else f.highlight) } }
            val mode = when (start) {
                p.start -> Paste.FirstLine.CONVERT
                p.contentStart -> if (p.marker == null) Paste.FirstLine.CONVERT else Paste.FirstLine.STRIP
                else -> Paste.FirstLine.KEEP
            }
            links += Paste.convert(styled, mode, inCode, stampFormat) { a -> aliases.entries.firstOrNull { a in it.value }?.key }
            incoming = NoteContent.spannable(styled, highlightColor)
        }
        insertPasted(incoming, start, end)
        // Pasted addresses get their pages' titles and icons.
        for (span in e.getSpans(start, start + incoming.length, ObjectSpan::class.java)) if (links.any { it === span.obj }) onPasteURL(span)
    }

    /** Puts pasted text (with its lines' styles) in place of `start until end`, as typing would ([settle]). */
    internal fun insertPasted(incoming: CharSequence, start: Int = selectionStart, end: Int = selectionEnd) = changing {
        val e = text!!
        val b = capture(e, start, end - start, incoming.length)
        e.replace(start, end, incoming)
        settle(e, start, end - start, incoming.length, b)
        setSelection((start + incoming.length).coerceAtMost(e.length))
    }

    /** Rich text from another app: its characters, with bold, italic and strikethrough. */
    private fun fromHtml(html: String): Styled {
        val spanned = android.text.Html.fromHtml(html, android.text.Html.FROM_HTML_MODE_COMPACT)
        val raw = spanned.toString()
        val s = Styled(raw)
        for (span in spanned.getSpans(0, spanned.length, Any::class.java)) {
            val a = spanned.getSpanStart(span); val b = spanned.getSpanEnd(span)
            when {
                span is android.text.style.StyleSpan && span.style and android.graphics.Typeface.BOLD != 0 -> s.update(Span(a, b - a)) { it.copy(bold = true) }
                span is android.text.style.StyleSpan && span.style and android.graphics.Typeface.ITALIC != 0 -> s.update(Span(a, b - a)) { it.copy(italic = true) }
                span is android.text.style.StrikethroughSpan -> s.update(Span(a, b - a)) { it.copy(strike = true) }
            }
        }
        // Line breaks made plain (keeping each character's formatting), and trailing blank lines from paragraphs dropped.
        for (i in s.length - 1 downTo 0) if (s.chars[i] in "\r\u2028\u2029\uFFFC\u0000") s.replace(i, 1, if (s.chars[i] == '\uFFFC' || s.chars[i] == '\u0000') "" else "\n", s.attrs[i])
        while (s.length > 0 && s.chars[s.length - 1] == '\n') s.replace(s.length - 1, 1, "")
        return s
    }

    /** Set by the editor screen to fetch a pasted link's title and icon. */
    var onPasteURL: (ObjectSpan) -> Unit = {}

    // MARK: Taps

    private var lastTouchX = 0f
    private var lastTouchY = 0f
    private var downAt = 0L

    override fun onTouchEvent(event: MotionEvent): Boolean {
        lastTouchX = event.x; lastTouchY = event.y
        if (resize(event)) return true
        if (scrolling(event)) return true
        if (event.action == MotionEvent.ACTION_DOWN) downAt = event.eventTime
        // A stuck heading's chevron folds it, leaving it where it is on screen.
        stuckChevronAt(event.x, event.y)?.let { h ->
            if (event.action == MotionEvent.ACTION_UP && event.eventTime - downAt < 400) toggleStuckFold(h)
            return true
        }
        // A tap on a chevron is the margin's alone: the text doesn't see it, so nothing gets selected.
        if (foldAt(event.x, event.y) != null) {
            if (event.action == MotionEvent.ACTION_UP && event.eventTime - downAt < 400) foldAt(event.x, event.y)?.let(::toggleFold)
            return true
        }
        if (event.action == MotionEvent.ACTION_UP && event.eventTime - downAt < 400) {
            if (toggleCheckbox(event.x, event.y)) return true
            val span = objectAt(event.x, event.y)
            val obj = span?.obj
            if (obj is Obj.Link) { obj.json.str("url")?.let(onLinkTap); return true }
            if (obj is Obj.Stamp && !readOnly) { onStampTap(span); return true }
            if (obj is Obj.Table && !readOnly) { onTableTap(span); return true }
            if (obj is Obj.Widget && !readOnly && obj.json.str("kind") in listOf("sum", "count", "math", "paste")) { onWidgetTap(span); return true }
        }
        return super.onTouchEvent(event)
    }

    private fun offsetAt(x: Float, y: Float): Int = getOffsetForPosition(x, y)

    /** Material's expand_more (open) or chevron_right (collapsed), in the left margin beside each paragraph with lines under it. */
    override fun onDraw(canvas: android.graphics.Canvas) {
        super.onDraw(canvas)
        val l = layout ?: return
        // Compose doesn't clip the editor's view to its bounds, so what's drawn here would show over the app bar and
        // toolbar: everything stays in the view, and what goes with lines of text stays where the text is shown.
        canvas.save()
        canvas.clipRect(scrollX, scrollY, scrollX + width, scrollY + height)
        canvas.save()
        canvas.clipRect(scrollX, scrollY + extendedPaddingTop, scrollX + width, scrollY + height - extendedPaddingBottom)
        if (remoteCursors.isNotEmpty()) drawRemoteCursors(canvas, l)
        val paint = android.graphics.Paint(android.graphics.Paint.ANTI_ALIAS_FLAG).apply {
            color = renderer.colors.muted; style = android.graphics.Paint.Style.STROKE; strokeWidth = density * 2
            strokeCap = android.graphics.Paint.Cap.ROUND; strokeJoin = android.graphics.Paint.Join.ROUND
        }
        fun chevron(start: Int, dy: Float = 0f) {
            val d = density * 3.5f
            val cx = totalPaddingLeft - density * 12
            val cy = totalPaddingTop + l.getLineBaseline(l.getLineForOffset(start)) - textSize * 0.35f + dy
            val path = android.graphics.Path()
            if (start in renderer.collapsed) { path.moveTo(cx - d / 2, cy - d); path.lineTo(cx + d / 2, cy); path.lineTo(cx - d / 2, cy + d) }
            else { path.moveTo(cx - d, cy - d / 2); path.lineTo(cx, cy + d / 2); path.lineTo(cx + d, cy - d / 2) }
            canvas.drawPath(path, paint)
        }
        for (start in renderer.foldable) {
            if (renderer.folded.any { start >= it.location && start < it.end }) continue
            chevron(start)
        }
        canvas.restore()
        // Stuck headings, innermost first so one being pushed up slides under the ones above it: the note's color,
        // then the text laid out again where the heading is drawn, then its chevron.
        stuck = stickyHeadingsNow()
        val paperPaint = android.graphics.Paint().apply { color = stickyBackground }
        for (h in stuck.asReversed()) {
            canvas.save()
            canvas.clipRect(scrollX.toFloat(), h.top, (scrollX + width).toFloat(), h.top + h.height)
            canvas.drawPaint(paperPaint)
            chevron(h.start, h.offset)
            // The layout draws every line its clip touches, rounded out to whole pixels: ending a pixel short keeps the
            // line below (and a chip or widget on it drawn taller than its line) out of the band.
            canvas.clipRect(scrollX.toFloat(), h.top, (scrollX + width).toFloat(), h.top + h.height - 1)
            canvas.translate(totalPaddingLeft.toFloat(), totalPaddingTop + h.offset)
            l.draw(canvas)
            canvas.restore()
        }
        // The resize handle of an image beside the caret.
        resizing?.let { (span, r) ->
            val w = resizeWidth ?: return@let
            val left = when (span.obj.json.str("alignment")) { "center" -> r.centerX() - w / 2; "right" -> r.right - w; else -> r.left }
            val outline = android.graphics.Paint(android.graphics.Paint.ANTI_ALIAS_FLAG).apply { color = renderer.colors.accent; style = android.graphics.Paint.Style.STROKE; strokeWidth = density * 2 }
            canvas.drawRect(left, r.top, left + w, r.top + r.height() * w / r.width(), outline)
        }
        // The handle can sit in the system's back-gesture zone at the screen's edge: dragging it mustn't go Back.
        val near = imageNearCaret()
        if (android.os.Build.VERSION.SDK_INT >= 29) {
            val g = (density * 32).toInt()
            systemGestureExclusionRects = near?.let { (span, r) -> handlePoint(span, r).let { h ->
                listOf(android.graphics.Rect(h.x.toInt() - g, h.y.toInt() - scrollY - g, h.x.toInt() + g, h.y.toInt() - scrollY + g)) } } ?: emptyList()
        }
        near?.let { (span, r) ->
            val h = handlePoint(span, r)
            val fill = android.graphics.Paint(android.graphics.Paint.ANTI_ALIAS_FLAG).apply { color = renderer.colors.accent }
            canvas.drawCircle(h.x, h.y, density * 7, fill)
            fill.color = 0xFFFFFFFF.toInt()
            canvas.drawCircle(h.x, h.y, density * 3, fill)
        }
        canvas.restore()
    }

    // MARK: Smart checklists

    /** Smart checklists on for this note (its own setting, or the app's): checked items move to a Done section.
     * Turning them off puts the checked items back. */
    var smartChecklists = false
        set(value) {
            if (field == value) return
            field = value
            val e = text ?: return
            changing(record = false) { if (value) tidyChecklists() else SmartChecklists.dissolved(e, structure().fencedBlocks().map(::span)) }
        }

    private class CaretMark

    /** Puts the checklist groups in order ([SmartChecklists.normalized]), the caret staying with its text: if its line
     * went into a Done section, it stays above it instead. Part of the edit it follows, for undo. */
    private fun tidyChecklists(checkingCopies: Set<String> = emptySet()) {
        val e = text ?: return
        val code = structure().fencedBlocks().map(::span)
        fun doneSections(): List<Pair<Int, Int>> {
            val lines = SmartChecklists.lines(e, code)
            return SmartChecklists.groups(lines).mapNotNull { g ->
                val h = (g.first until g.end).firstOrNull { lines[it].isHeader } ?: return@mapNotNull null
                lines[h].range.location to lines[g.end - 1].range.end
            }
        }
        val (a, b) = selectionStart to selectionEnd
        val wasDone = doneSections().any { (h, end) -> a > h && a < end }
        val marks = listOf(CaretMark(), CaretMark())
        if (a >= 0) { e.setSpan(marks[0], a, a, Spanned.SPAN_MARK_MARK); e.setSpan(marks[1], b, b, Spanned.SPAN_MARK_MARK) }
        val changed = SmartChecklists.normalized(e, code, checkingCopies)
        val (na, nb) = e.getSpanStart(marks[0]) to e.getSpanEnd(marks[1])
        marks.forEach(e::removeSpan)
        if (!changed || a < 0 || na < 0) return
        val section = doneSections().firstOrNull { (h, end) -> na > h && na < end }
        if (section != null && !wasDone) setSelection(maxOf(0, section.first - 1)) else setSelection(na, maxOf(na, nb))
    }

    // MARK: Tracing

    /** Debug builds: each edit, change from elsewhere and save, in the log (`adb logcat -s StickEdit`), for finding what
     * goes wrong while typing in a note open elsewhere too. */
    private val tracing = context.applicationInfo.flags and android.content.pm.ApplicationInfo.FLAG_DEBUGGABLE != 0
    fun trace(what: String) { if (tracing) android.util.Log.d("StickEdit", what) }
    private fun composing(s: CharSequence): String {
        val t = s as? android.text.Spannable ?: return "-"
        val a = android.view.inputmethod.BaseInputConnection.getComposingSpanStart(t)
        return if (a < 0) "none" else "$a-${android.view.inputmethod.BaseInputConnection.getComposingSpanEnd(t)}"
    }

    // MARK: Scrolling

    /**
     * A drag up or down scrolls the note, and flings it on with what speed it had (a text view neither flings nor
     * keeps from putting the caret where a drag began). A drag that starts before a long press is the note's: the text
     * view's own gesture is cancelled, so no caret is dropped and nothing is selected. A touch that stops a fling is
     * only that. Returns whether it took the event.
     */
    private fun scrolling(event: MotionEvent): Boolean {
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                stoppingFling = !scroller.isFinished
                scroller.forceFinished(true)
                dragging = false
                downY = event.y; lastY = event.y
                velocity?.recycle(); velocity = VelocityTracker.obtain().apply { addMovement(event) }
                return stoppingFling
            }
            MotionEvent.ACTION_MOVE -> {
                velocity?.addMovement(event)
                if (stoppingFling) return true
                if (!dragging && kotlin.math.abs(event.y - downY) > touchSlop && event.eventTime - event.downTime < longPressTimeout) {
                    dragging = true
                    cancelLongPress()
                    super.onTouchEvent(MotionEvent.obtain(event).apply { action = MotionEvent.ACTION_CANCEL })
                    parent?.requestDisallowInterceptTouchEvent(true)
                }
                if (!dragging) return false
                scrollTo(0, (scrollY + (lastY - event.y)).toInt().coerceIn(0, maxScroll()))
                lastY = event.y
                return true
            }
            MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> {
                val was = dragging || stoppingFling
                if (dragging && event.actionMasked == MotionEvent.ACTION_UP) {
                    velocity?.addMovement(event)
                    velocity?.computeCurrentVelocity(1000, maxFling.toFloat())
                    val vy = velocity?.yVelocity?.toInt() ?: 0
                    if (kotlin.math.abs(vy) > minFling) {
                        scroller.fling(0, scrollY, 0, -vy, 0, 0, 0, maxScroll())
                        postInvalidateOnAnimation()
                    }
                }
                dragging = false; stoppingFling = false
                velocity?.recycle(); velocity = null
                return was
            }
        }
        return dragging || stoppingFling
    }

    private val scroller = android.widget.OverScroller(context)
    /** Whether the note is still moving from a fling. */
    val isFlinging get() = !scroller.isFinished
    private var velocity: android.view.VelocityTracker? = null
    private var dragging = false
    private var stoppingFling = false
    private var downY = 0f
    private var lastY = 0f
    private val touchSlop = android.view.ViewConfiguration.get(context).scaledTouchSlop
    private val minFling = android.view.ViewConfiguration.get(context).scaledMinimumFlingVelocity
    private val maxFling = android.view.ViewConfiguration.get(context).scaledMaximumFlingVelocity
    private val longPressTimeout = android.view.ViewConfiguration.getLongPressTimeout()

    /** Room kept below the caret, and past the note's last line. */
    private val comfort get() = (density * 48).toInt()

    /** How far the note scrolls: to its last line, and a little past it. */
    private fun maxScroll() = maxOf(0, (layout?.height ?: 0) + totalPaddingTop + totalPaddingBottom + comfort - height)

    override fun computeScroll() {
        if (scroller.computeScrollOffset()) {
            scrollTo(0, scroller.currY)
            postInvalidateOnAnimation()
        } else super.computeScroll()
    }

    /** Never sideways: the text wraps, so anything wider than the note (a long chip) is cut off rather than slid to. */
    override fun scrollTo(x: Int, y: Int) = super.scrollTo(0, y)

    /** The caret kept some room above the bottom, as typing near it scrolls (features/editing.md, "Room past the end"). */
    override fun bringPointIntoView(offset: Int): Boolean {
        val moved = super.bringPointIntoView(offset)
        val l = layout ?: return moved
        val bottom = l.getLineBottom(l.getLineForOffset(offset)) + totalPaddingTop + comfort
        val visible = scrollY + height - totalPaddingBottom
        if (bottom > visible && scroller.isFinished) { scrollTo(0, minOf(scrollY + bottom - visible, maxScroll())); return true }
        return moved
    }

    /** Smaller (the keyboard came up): the caret is brought back into view, where it would otherwise be under the keyboard. */
    override fun onSizeChanged(w: Int, h: Int, oldw: Int, oldh: Int) {
        super.onSizeChanged(w, h, oldw, oldh)
        if (h < oldh && hasFocus() && selectionEnd >= 0) post { bringPointIntoView(selectionEnd) }
    }

    // MARK: Resizing images

    /** An image beside the caret, with where it's drawn on screen (view coordinates, less scrolling). */
    private fun imageNearCaret(): Pair<ObjectSpan, android.graphics.RectF>? {
        val e = text ?: return null
        val l = layout ?: return null
        if (readOnly || selectionStart != selectionEnd) return null
        for (i in listOf(selectionStart, selectionStart - 1)) {
            if (i < 0 || i >= e.length || e[i] != '\uFFFC') continue
            val span = e.getSpans(i, i + 1, ObjectSpan::class.java).firstOrNull()?.takeIf { it.obj is Obj.Image } ?: continue
            val r = renderer.imageRect(span.obj.json, renderer.blockWidth())
            val line = l.getLineForOffset(i)
            r.offset(totalPaddingLeft + l.getPrimaryHorizontal(i), (totalPaddingTop + l.getLineBaseline(line)).toFloat() - r.height())
            return span to r
        }
        return null
    }

    /** Where an image's resize handle is: its bottom corner, the left one for an image aligned right. */
    private fun handlePoint(span: ObjectSpan, r: android.graphics.RectF) =
        android.graphics.PointF(if (span.obj.json.str("alignment") == "right") r.left else r.right, r.bottom)

    private var resizing: Pair<ObjectSpan, android.graphics.RectF>? = null
    /** The width an image being resized would have, drawn as an outline until the drag ends. */
    private var resizeWidth: Float? = null

    /** Dragging an image's handle sets its width, in points (1 pt = 1 dp), or the note's full width. */
    private fun resize(event: MotionEvent): Boolean {
        when (event.action) {
            MotionEvent.ACTION_DOWN -> {
                val (span, r) = imageNearCaret() ?: return false
                val h = handlePoint(span, r)
                if (kotlin.math.hypot(event.x - h.x, event.y + scrollY - h.y) > density * 28) return false
                resizing = span to r
                parent?.requestDisallowInterceptTouchEvent(true)
                return true
            }
            MotionEvent.ACTION_MOVE -> {
                val (span, r) = resizing ?: return false
                val x = event.x
                val width = when (span.obj.json.str("alignment")) { "center" -> 2 * (x - r.centerX()); "right" -> r.right - x; else -> x - r.left }
                resizeWidth = width.coerceIn(density * 48, renderer.blockWidth().toFloat())
                invalidate()
                return true
            }
            MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> {
                val (span, _) = resizing ?: return false
                resizing = null
                val w = resizeWidth
                resizeWidth = null
                // Only a finished drag changes the image: laying the note out again mid-drag would end the touch.
                if (event.action == MotionEvent.ACTION_UP && w != null) {
                    val full = renderer.blockWidth().toFloat()
                    update(span, if (w >= full - density) span.obj.json.with("maxWidth" to null) else span.obj.json.with("maxWidth" to json((w / density).toInt().toDouble())))
                }
                invalidate()
                return true
            }
        }
        return resizing != null
    }

    // MARK: Sticky headings

    /** Whether headings stick to the top as the note scrolls (Settings). */
    var stickyHeadings = true
        set(v) { field = v; invalidate() }
    /** The note's color, drawn behind a stuck heading so the text scrolling under it doesn't show through. */
    var stickyBackground = 0xFFFFFFFF.toInt()

    /** A heading stuck to the top: where its lines start, where they're laid out and how tall they are, and where they're drawn instead (content coordinates). */
    class Sticky(val start: Int, val natural: Float, val height: Float, val top: Float) { val offset get() = top - natural }

    /** The headings stuck at the last draw. */
    var stuck: List<Sticky> = emptyList()
        private set

    /**
     * The headings stuck to the top, outermost first: each heading whose line has scrolled up under the ones above it,
     * while some of its open section still shows. A heading whose section is ending is pushed up, with the ones inside it.
     * shortcut: walks back from the top to the enclosing headings on every draw; cache the heading list if long notes scroll slowly.
     */
    fun stickyHeadingsNow(): List<Sticky> {
        val e = text ?: return emptyList()
        val l = layout ?: return emptyList()
        if (!stickyHeadings || e.isEmpty()) return emptyList()
        val s = lines()
        val code = codeTest()
        val folded = renderer.folded
        fun shown(i: Int) = folded.none { i >= it.location && i < it.end }
        fun level(p: Span) = if (p.length <= 0 || code(p.location)) 0 else HeadingParser.level(s, LineParser.parse(s, p))
        val pad = totalPaddingTop.toFloat()
        val top = scrollY.toFloat()
        fun lineTop(i: Int) = l.getLineTop(l.getLineForOffset(i)) + pad
        fun lineBottom(i: Int) = l.getLineBottom(l.getLineForOffset(i)) + pad
        val first = paragraphRange(s, l.getLineStart(l.getLineForVertical(maxOf(0, scrollY - totalPaddingTop))))

        // The headings the top line is inside, from the outermost.
        val ancestors = ArrayList<Span>()
        var min = HeadingParser.MAX_LEVEL + 1
        var para = first
        while (min > 1) {
            val lv = if (shown(para.location)) level(para) else 0
            if (lv in 1 until min) { ancestors.add(0, para); min = lv }
            if (para.location == 0) break
            para = paragraphRange(s, para.location - 1)
        }

        class Entry(val start: Int, val level: Int, val natural: Float, val height: Float, val bottom: Float)
        var stack = listOf<Entry>()
        fun height(entries: List<Entry>) = entries.sumOf { it.height.toDouble() }.toFloat()
        /** Adds `p` to the stack if it's a heading under it; false once headings are below it. */
        fun consider(p: Span): Boolean {
            val lv = level(p)
            if (lv == 0 || p.location !in renderer.foldable || p.location in renderer.collapsed) return true
            val section = hidden(p.location) ?: return true
            val kept = stack.filter { it.level < lv }
            val natural = lineTop(p.location)
            if (natural >= top + height(kept)) return false
            var last = section.end - 1
            folded.firstOrNull { last >= it.location && last < it.end }?.let { last = maxOf(0, it.location - 1) }
            stack = kept + Entry(p.location, lv, natural, lineBottom(maxOf(p.location, p.end - 1)) - natural, lineBottom(last))
            return true
        }
        ancestors.forEach { consider(it) }
        // Headings just below the top that have scrolled up under the stack.
        var next = first.end
        while (next < s.length) {
            val hidden = folded.firstOrNull { next >= it.location && next < it.end }
            if (hidden != null) { next = hidden.end; continue }
            val p = paragraphRange(s, next)
            next = p.end
            if (lineTop(p.location) >= top + height(stack) || !consider(p)) break
        }

        val result = ArrayList<Sticky>()
        var limit = top
        for (entry in stack) {
            val y = minOf(limit, entry.bottom - entry.height)
            limit = y + entry.height
            if (y > entry.natural && limit > top) result += Sticky(entry.start, entry.natural, entry.height, y)
        }
        return result
    }

    /** The stuck heading whose chevron is under a point (view coordinates). */
    private fun stuckChevronAt(x: Float, y: Float): Sticky? {
        if (x > totalPaddingLeft + density * 8) return null
        val at = y + scrollY
        return stuck.firstOrNull { at >= it.top && at < it.top + it.height }
    }

    /** Folds or unfolds a stuck heading, scrolling so it stays where it is on screen. */
    private fun toggleStuckFold(h: Sticky) {
        val fromTop = h.top - scrollY
        toggleFold(h.start)
        val l = layout ?: return
        scrollTo(0, maxOf(0, (l.getLineTop(l.getLineForOffset(h.start)) + totalPaddingTop - fromTop).toInt()))
        invalidate()
    }

    /** The paragraph whose chevron is under a point in the left margin, if it can be collapsed. */
    private fun foldAt(x: Float, y: Float): Int? {
        if (x > totalPaddingLeft + density * 8) return null
        val e = text ?: return null
        val l = layout ?: return null
        val line = l.getLineForVertical((y - totalPaddingTop + scrollY).toInt())
        val start = paragraphRange(e, l.getLineStart(line)).location
        return start.takeIf { it in renderer.foldable && l.getLineForOffset(it) == line }
    }

    /** A tap on a checklist box (anywhere in its 48dp target) checks or unchecks it. */
    private fun toggleCheckbox(x: Float, y: Float): Boolean {
        val e = text ?: return false
        val l = layout ?: return false
        val line = l.getLineForVertical((y - totalPaddingTop + scrollY).toInt())
        val p = LineParser.parse(e, paragraphRange(e, l.getLineStart(line)))
        if (p.marker?.isCheckbox != true || l.getLineForOffset(p.start) != line) return false
        // The box is drawn in the line's leading room, after its indentation.
        val marker = e.getSpans(p.start, p.start, LineMarker::class.java).firstOrNull() ?: return false
        val left = totalPaddingLeft + marker.indent
        if (x < left - density * 9 || x > left + density * 39) return false
        toggleChecked(p.start)
        cancelLongPress()
        return true
    }

    /** Checks or unchecks the checklist item on the line starting at `start`, as tapping its box does. */
    internal fun toggleChecked(start: Int) {
        val e = text ?: return
        val p = LineParser.parse(e, paragraphRange(e, start))
        val style = NoteContent.style(e, p.start) ?: return
        val copy = (e.getSpans(p.contentStart, p.contentStart + 1, ObjectSpan::class.java).firstOrNull()?.obj as? Obj.Check)?.json
            ?.takeIf { it.str("kind") == "copy" && p.contentEnd - p.contentStart == 1 }
        val checking = p.marker != Marker.CHECKED
        changing {
            if (smartChecklists && copy != null) {
                // A copy's box checks the item it stands for, which then lives only in the Done section.
                tidyChecklists(setOf(copy.str("id") ?: ""))
                return@changing
            }
            NoteContent.setStyle(e, p.start, style.json.with("checked" to json(checking)), trailer = true)
            // With smart checklists, checking an item checks everything under it too.
            if (smartChecklists && checking) {
                var at = NoteContent.lineEnd(e, p.start)
                while (at < e.length) {
                    val q = LineParser.parse(e, paragraphRange(e, at))
                    if (q.indent <= p.indent) break
                    NoteContent.style(e, at)?.json?.takeIf { it.str("style") == "checklist" }?.let { NoteContent.setStyle(e, at, it.with("checked" to json(true))) }
                    at = NoteContent.lineEnd(e, at)
                }
            }
        }
    }

    /** The object drawn under a point, if any. */
    private fun objectAt(x: Float, y: Float): ObjectSpan? {
        val e = text ?: return null
        val l = layout ?: return null
        val off = offsetAt(x, y)
        for (i in listOf(off, off - 1)) {
            if (i < 0 || i >= e.length || e[i] != '\uFFFC') continue
            val span = e.getSpans(i, i + 1, ObjectSpan::class.java).firstOrNull() ?: continue
            val line = l.getLineForOffset(i)
            val left = l.getPrimaryHorizontal(i) + totalPaddingLeft
            val right = left + span.getSize(paint, e, i, i + 1, null)
            val top = l.getLineTop(line) + totalPaddingTop - scrollY
            val bottom = l.getLineBottom(line) + totalPaddingTop - scrollY
            if (x in left..right && y in top.toFloat()..bottom.toFloat()) return span
        }
        return null
    }

    companion object {
        /** The key of a copied note fragment in a clip's extras. */
        const val FRAGMENT = "app.stickler.fragment"

        /** The address if `text` is nothing but one web address. */
        fun webURL(text: String): String? = text.trim().takeIf { Regex("""(?i)https?://\S+""").matches(it) }
    }
}
