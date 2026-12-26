package app.gobynotes.android.editor

import uniffi.goby_core.CompletionInfo
import uniffi.goby_core.EditEffect
import uniffi.goby_core.EditInput
import uniffi.goby_core.EditResult
import uniffi.goby_core.EditSettings
import uniffi.goby_core.FirstLine
import uniffi.goby_core.LineInfo
import uniffi.goby_core.ListRow
import uniffi.goby_core.NoteEditor
import uniffi.goby_core.PastePiece
import uniffi.goby_core.RecordedEdit
import uniffi.goby_core.TableEdit
import uniffi.goby_core.TextChange
import uniffi.goby_core.TextSpan
import uniffi.goby_core.WidgetAlias
import uniffi.goby_core.WidgetInput
import app.gobynotes.android.format.Retype
import app.gobynotes.android.format.shiftedOffset

import android.annotation.SuppressLint
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.text.Editable
import android.text.InputType
import android.text.Selection
import android.text.SpannableStringBuilder
import android.text.Spanned
import android.text.TextWatcher
import android.view.Gravity
import android.view.HapticFeedbackConstants
import android.view.MotionEvent
import android.view.inputmethod.BaseInputConnection
import android.view.inputmethod.InputMethodManager
import android.widget.EditText
import app.gobynotes.android.format.CodeParser
import app.gobynotes.android.format.Markdown
import app.gobynotes.android.format.NoteHtml
import app.gobynotes.android.format.Paste
import app.gobynotes.android.format.StampFormat
import app.gobynotes.android.format.Styled
import app.gobynotes.android.Library
import app.gobynotes.android.format.Span
import app.gobynotes.android.format.obj
import app.gobynotes.android.format.with
import app.gobynotes.android.format.LineParser
import app.gobynotes.android.format.HeadingParser
import app.gobynotes.android.format.outside
import app.gobynotes.android.format.Marker
import app.gobynotes.android.format.Note
import app.gobynotes.android.format.NumberedLists
import app.gobynotes.android.format.Obj
import app.gobynotes.android.format.json
import app.gobynotes.android.format.paragraphRange
import app.gobynotes.android.format.paragraphs
import app.gobynotes.android.format.str
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.jsonObject

/**
 * The note editor's text surface. Every object is a U+FFFC with an [ObjectSpan] holding its saved JSON; formatting is
 * [BoldMark] and friends; everything else is drawn by the [Styler] and never saved.
 *
 * What an edit does is the Rust core's (`NoteEditor`, core/src/editor/; specs/old/edit-api.md): it holds the
 * note's text, formatting, objects and lines' data, decides what each input does, and keeps undo. The view sends it what
 * the person did ([perform]) and makes the changes it gives back ([apply]). What the keyboard types goes into the text
 * as Android puts it there, and is then sent to the core as the input it amounts to ([typed]): when the core does just
 * that, the text stays as the keyboard left it, so the word it's composing isn't disturbed; otherwise the keyboard's
 * edit is taken back and the core's made instead. Edits the view makes itself (a `:paste` writing, an object changed in
 * place) are recorded in the core as they are ([recordEdit]).
 */
@SuppressLint("AppCompatCustomView", "ClickableViewAccessibility")
class NoteEditText(context: Context) : EditText(context) {
    private val density = resources.displayMetrics.density
    // Before its first layout the view has no width yet: the screen's, less the same padding, is its best guess.
    val renderer = ObjectRenderer(density) { (if (width > 0) width else resources.displayMetrics.widthPixels) - totalPaddingLeft - totalPaddingRight }.also { it.onImageReady = ::imageReady }
    var highlightColor: (String) -> Int = { 0x66FFEB3B }
    /** Brackets and quotes close themselves (Settings). */
    var autoPairs = true
        set(value) { if (field != value) { field = value; updateSettings() } }
    /** What starts the list of widgets (specs/features/widgets.md). */
    var widgetChar = ";"
        set(value) { if (field != value) { field = value; updateSettings() } }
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
        set(value) { if (field != value) { field = value; updateSettings() } }
    /** What the widgets show and math's answers, as of the last change. */
    val widgetResults get() = renderer.results
    var readOnly = false
        set(value) {
            field = value
            showSoftInputOnFocus = !value
            isCursorVisible = !value
        }

    /** Set while the view's text is changed by the core's changes, or by the view itself, rather than by the keyboard. */
    private var applying = false
    /**
     * The note as the core keeps it (core/src/open_note.rs), which answers questions about its structure from the text
     * on screen: every edit to the text goes to it as it's made ([TextWatcher.onTextChanged]), and the styles of the
     * paragraphs a change touched after it ([syncCore]).
     */
    var core = uniffi.goby_core.OpenNote("", emptyList())
        private set
    /** The note's editor, which decides what every edit does (made by [load]). */
    var editor: NoteEditor? = null
    /** The library whose note this shows ([load]): its editor is the library's, so each edit goes into the note's
     * documents as it's made, and changes from elsewhere come in from them ([loadFromElsewhere]). */
    var library: uniffi.goby_core.NoteLibrary? = null
    /** Whether its editor is the library's ([load]), which writes each edit into the note as it's made. */
    var isBound = false
        private set
    private var sentSettings: EditSettings? = null

    // MARK: Checklist widgets

    /** The checklist widget this is the list of, or shows what's Done of. */
    var checklist: ChecklistView? = null
    var doneOf: ChecklistView? = null
    /** Each checklist widget's view, by its object. */
    val checklists = LinkedHashMap<ObjectSpan, ChecklistView>()
    /** Its ⋮ button, and its Done's. */
    var onChecklistOptions: (ChecklistView) -> Unit = {}
    var onDoneOptions: (ChecklistView) -> Unit = {}
    /** The note's text or one of its lists' has taken the keyboard. */
    var onEditing: (NoteEditText) -> Unit = {}
    private val page get() = parent as? NotePage

    /** The end of the text, as the core has it. */
    val lastPlace get() = text?.let(::coreLength) ?: 0

    /** The editor whose text `span` is in: the note's, or a checklist widget's. */
    fun owner(span: ObjectSpan): NoteEditText =
        checklists.values.flatMap { listOf(it.list, it.done) }.firstOrNull { (it.text?.getSpanStart(span) ?: -1) >= 0 } ?: this

    fun checklistAt(at: Int): ChecklistView? = spanAt(at)?.let { checklists[it] }

    /** The list being typed in, if one is. */
    val editingChecklist get() = checklists.values.firstOrNull { it.list.isFocused }

    /** Makes, brings up to date and takes away the checklist widgets' views, after a change to the text. */
    private fun updateChecklists() {
        val e = text ?: return
        if (checklist != null || doneOf != null || editor == null) return
        val found = e.getSpans(0, e.length, ObjectSpan::class.java).filter { it.obj.isChecklist }
        if (found.isEmpty() && checklists.isEmpty()) return
        for (gone in checklists.keys - found.toSet()) checklists.remove(gone)?.let { view ->
            // Its text goes with it, so the keyboard moves on to the note first.
            if (view.list.isFocused || view.done.isFocused) requestFocus()
            page?.removeView(view)
            view.list.close()
        }
        for (span in found) {
            val view = checklists[span]
            if (view != null) { view.update(); continue }
            val list = editor?.checklistEditor(e.getSpanStart(span).toUInt()) ?: continue
            ChecklistView(span, this, list).let { checklists[span] = it; page?.addView(it) }
        }
        fitChecklists()
        page?.requestLayout()
    }

    /** Has each checklist widget's line as tall as its view. Returns whether any changed. */
    fun fitChecklists(): Boolean {
        val e = text ?: return false
        var changed = false
        for ((span, view) in checklists) {
            val height = view.heightAt(renderer.blockWidth())
            val at = e.getSpanStart(span)
            if (span.height == height || at < 0) continue
            span.height = height
            changed = true
            val was = applying
            applying = true
            e.removeSpan(span); e.setSpan(span, at, at + 1, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
            applying = was
        }
        return changed
    }

    /** Gives the checklist widgets the note's look and settings, after they're set. */
    fun styleChecklists() { for (view in checklists.values) view.takeStyle() }

    /** Looks and behaves as `note` does. Only what changed is set: setting any of it lays the text out again. */
    fun takeStyle(note: NoteEditText) {
        readOnly = note.readOnly || doneOf != null
        if (readOnly && keyListener != null) keyListener = null
        else if (!readOnly && inputType != note.inputType) inputType = note.inputType
        if (currentTextColor != note.currentTextColor) setTextColor(note.currentTextColor)
        if (typeface != note.typeface) typeface = note.typeface
        if (textSize != note.textSize) setTextSize(android.util.TypedValue.COMPLEX_UNIT_PX, note.textSize)
        if (lineSpacingExtra != note.lineSpacingExtra) setLineSpacing(note.lineSpacingExtra, 1f)
        highlightColor = note.highlightColor
        highlight = note.highlight
        stampFormat = note.stampFormat
        renderer.noteTitle = note.renderer.noteTitle
        autoPairs = note.autoPairs
        aliases = note.aliases
        widgetChar = note.widgetChar
        if (renderer.colors != note.renderer.colors) { renderer.colors = note.renderer.colors; restyle() }
    }

    /** What happens in a list is the note's to answer. */
    fun forwardTo(note: NoteEditText) {
        onSelection = { note.onSelection?.invoke() }
        onLinkTap = { note.onLinkTap(it) }
        onStampTap = { note.onStampTap(it) }
        onObjectLongPress = { note.onObjectLongPress(it) }
        onLinkShortcut = { note.onLinkShortcut() }
        onPasteURL = { note.onPasteURL(it) }
    }

    override fun onFocusChanged(focused: Boolean, direction: Int, previouslyFocusedRect: android.graphics.Rect?) {
        super.onFocusChanged(focused, direction, previouslyFocusedRect)
        if (focused) (checklist?.note ?: this).let { it.onEditing(this) }
    }

    /** Shows `whole`, all of a list's text, in place of what's there. */
    fun showAll(whole: TextChange) {
        applying = true
        try {
            setText(NoteText(""), BufferType.EDITABLE)
            make(text!!, whole)
        } finally { applying = false }
        reloadCore()
        restyle()
        verifyCore()
    }

    /** Shows a widget's Done, its lines that aren't done themselves faded. */
    fun showDone(info: uniffi.goby_core.DoneInfo) {
        val starts = ArrayList<Int>().apply { add(0); info.whole.text.forEachIndexed { i, c -> if (c == '\n') add(i + 1) } }
        renderer.faded = starts.zip(info.rows).filter { it.second.context }.map { it.first }.toSet()
        showAll(info.whole)
    }

    /** Shows and edits what `list`, the editor of a checklist widget's list, holds. */
    fun loadList(list: NoteEditor) {
        editor = list
        showAll(list.whole())
    }

    /** Goes out of the list, to the line after the widget (at its start) or the one before (at its end). Where there's no
     * text there, an empty line is made; another checklist widget is gone into instead (as the Mac's `leaveBlock`). */
    private fun leaveChecklist(below: Boolean) {
        val view = checklist ?: return
        val note = view.note
        val e = note.text ?: return
        val at = view.at
        if (at < 0) return
        fun isBlock(i: Int) = i < e.length && (note.isLineBlock(i) || note.spanAt(i)?.obj is Obj.Image)
        val (line, caret) = if (below) {
            val next = NoteContent.lineEnd(e, at)
            if (next <= at + 1) null to at + 1 else next to next
        } else {
            val start = NoteContent.lineStart(e, at)
            if (start == 0) null to 0 else NoteContent.lineStart(e, start - 1).let { it to start - 1 }
        }
        line?.let(note::checklistAt)?.let { return it.enter(fromAbove = below) }
        note.requestFocus()
        if (line != null && !isBlock(line)) { note.setSelection(caret); return }
        // A line to type on, between the two.
        val between = if (below) line ?: caret else NoteContent.lineStart(e, at)
        note.viewEdit { note.text!!.insert(between, "\n") }
        note.setSelection(if (below && line == null) between + 1 else between)
    }

    /** Whether the caret is on the text's first line on screen, or its last. */
    private fun caretIsAt(top: Boolean): Boolean {
        val l = layout ?: return false
        val line = l.getLineForOffset(selectionStart)
        return if (top) line == 0 else line == l.getLineForOffset(lastPlace)
    }

    /** In a debug build, where the core's answers and the Kotlin parsers' differed, or the core's note and the view's
     * ([checkCore], [verifyCore]). */
    val coreMismatches = ArrayList<String>()
    /** What the keyboard is changing, read before it does (see [typed]). */
    private var keyed: Keyed? = null
    private var edit: Triple<Int, Int, Int>? = null

    init {
        // The text keeps its lines' styles as spans the parsers read (NoteText).
        setEditableFactory(object : Editable.Factory() { override fun newEditable(source: CharSequence) = NoteText(source) })
        gravity = Gravity.TOP or Gravity.START
        background = null
        // Room in the left margin for folding chevrons, and on the right for the caret and letters that lean past their
        // width, which would otherwise be cut off at the edge.
        setPadding((density * 24).toInt(), paddingTop, (density * 8).toInt(), paddingBottom)
        // Taller than the screen, it would be scrolled to its top or bottom as it's chosen.
        revealOnFocusHint = false
        inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_MULTI_LINE or InputType.TYPE_TEXT_FLAG_CAP_SENTENCES or InputType.TYPE_TEXT_FLAG_AUTO_CORRECT
        setHorizontallyScrolling(false)
        addTextChangedListener(object : TextWatcher {
            override fun beforeTextChanged(s: CharSequence, start: Int, count: Int, after: Int) {
                if (applying || editor == null) return
                val sp = s as Spanned
                val a = NoteContent.lineStart(s, start)
                val b = NoteContent.lineEnd(s, start + count)
                keyed = Keyed(s.subSequence(start, start + count).toString(), Selection.getSelectionStart(sp), Selection.getSelectionEnd(sp), noteSpans(sp, a, b), a, b)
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
                val (start, _, count) = edit ?: return
                edit = null
                val k = keyed ?: return
                keyed = null
                typed(e, k, start, count)
            }
        })
        setOnLongClickListener { objectAt(lastTouchX, lastTouchY)?.let { onObjectLongPress(it); true } ?: false }
    }

    fun setSpellCheck(on: Boolean) {
        inputType = if (on) inputType and InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS.inv() or InputType.TYPE_TEXT_FLAG_AUTO_CORRECT
        else inputType and InputType.TYPE_TEXT_FLAG_AUTO_CORRECT.inv() or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
    }

    /** Shows `note`, and gives the core its content, with nothing to undo. */
    fun load(note: Note) {
        applying = true
        setText(NoteContent.editable(note, highlightColor), BufferType.EDITABLE)
        applying = false
        reloadCore()
        val e = text!!
        // Code never carries formatting (as the Mac's styler has it): none is kept there.
        applying = true
        for (code in codeIn(e, 0, e.length)) for (kind in FORMATS) remove(kind, code.location, code.end)
        applying = false
        editor?.destroy()
        val settings = coreSettings().also { sentSettings = it }
        val bound = library?.let { runCatching { it.open(note.id, settings) }.getOrNull() }
        isBound = bound != null
        editor = (bound ?: NoteEditor(note.encode(), settings)).also {
            // What the view shows, which is what the core edits from now on.
            val n = coreLength(e)
            it.load(fragment(e, 0, n), lineInfos(e, Span(0, n)))
        }
        restyle()
        verifyCore()
    }

    /** The cursor in a list, for the core to keep in place through a change from elsewhere. */
    private fun listCursor(): Pair<UInt?, List<uniffi.goby_core.CellCaret>> {
        val view = editingChecklist ?: return null to emptyList()
        return view.at.toUInt() to view.list.selection().map { uniffi.goby_core.CellCaret(0u, 0u, it) }
    }

    fun content(base: Note): Note = NoteContent.note(base, text!!)

    /**
     * The note as it changed elsewhere, put in place as the core's changes, so the keyboard's word in progress isn't lost
     * or typed again, the selection stays with the characters it was beside, undo carries on through it, and the scroll
     * stays. `typed`: text typed here while the change was on its way, put into it first (`retype`), so it's never taken
     * out and typed again under the keyboard's word in progress.
     */
    fun loadFromElsewhere(note: Note, typed: Retype? = null) {
        val ed = editor ?: return load(note)
        if (isBound) {
            // What reached the note's documents, from their patches, so each change goes where it was made; what's
            // typed here is in the documents already.
            trace("from elsewhere: catching up, composing ${composing(text!!)}")
            val scroll = shownTop
            val result = try { listCursor().let { (at, cells) -> ed.catchUp(selection(), at, cells) } } catch (e: Exception) { return load(note) }
            apply(result, selection())
            scrollNoteTo(scroll)
            return
        }
        var incoming = note
        if (typed != null) {
            val fresh = NoteContent.editable(note, highlightColor)
            if (typed.end <= fresh.length) { fresh.replace(typed.start, typed.end, typed.text); incoming = NoteContent.note(note, fresh) }
        }
        trace("from elsewhere: ${coreLength(text!!)} → ${incoming.text.length} characters, typed again ${typed?.let { "${it.text.length} at ${it.start}" } ?: "none"}, composing ${composing(text!!)}")
        val scroll = shownTop
        val result = try { listCursor().let { (at, cells) -> ed.receive(incoming.encode(), selection(), at, cells) } } catch (e: Exception) { return load(note) }
        apply(result, selection())
        scrollNoteTo(scroll)
    }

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

    /** Styles the whole text again (after loading it, or a change of colors). */
    fun restyle() = restyle(all = true)

    /** Styles the text again: with `all` false, only what changed since the last time (and what that changes). */
    private fun restyle(all: Boolean) {
        val e = text ?: return
        applying = true
        consolidate(e)
        headings = null
        val styled = NoteContent.lines(e).also { lines = it }
        val since = (e as? NoteText)?.restyled()
        val check = if (debuggable && e.length <= VERIFIED) ::miss else null
        val changed = Styler.restyle(e, styled, renderer, density, structure(), paint, since, all, check)
        applying = false
        checkCore()
        // Spans changed size: lay the text out again.
        if (changed) requestLayout()
        updateChecklists()
        invalidate()
    }

    /** After the text changed: the core's mirror told, the text styled again, and the change reported. */
    private fun changed() { syncCore(); restyle(all = false); onChanged() }

    /** The core's note, told the styles of what's changed so far: for questions about the text as it is now. */
    private fun structure(): uniffi.goby_core.OpenNote { syncCore(); return core }

    private fun span(t: TextSpan) = Span(t.location.toInt(), t.length.toInt())

    /** Whether the paragraph starting at a location is in a fenced code block. */
    private fun codeTest(): (Int) -> Boolean {
        val blocks = structure().fencedBlocks().map(::span)
        return { loc -> blocks.any { loc >= it.location && loc < it.end } }
    }

    /** What folding the paragraph starting at `start` hides, or null when nothing's under it. */
    private fun hidden(start: Int): Span? = structure().hiddenRange(start.toUInt())?.let(::span)

    /** The core's note made afresh for the whole text (on loading it). */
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

    private val debuggable get() = context.applicationInfo.flags and android.content.pm.ApplicationInfo.FLAG_DEBUGGABLE != 0
    private fun miss(what: String) { coreMismatches += what; android.util.Log.w("Goby", "core mismatch: $what") }

    /**
     * In a debug build, checks the core's mirror has the editor's text, as the Mac's `coreMismatches` does
     * (specs/long/2026-12-13-open-note.md). Differences go in [coreMismatches], which the device tests fail on.
     */
    private fun checkCore() {
        if (!debuggable) return
        val e = text ?: return
        if (e.length > VERIFIED) return
        val s = lines()
        if (core.text() != s.text) miss("text: ${core.text().takeLast(20)} / ${s.text.takeLast(20)}")
    }

    /**
     * In a debug build, whether the view holds exactly what the core's editor does: text, lines' data, formatting and
     * where objects are (as the Mac's `verifyCore`). Differences go in [coreMismatches].
     * shortcut: skipped in notes over [VERIFIED] characters (the device tests' are smaller), since debug builds are the
     * ones used every day and it costs a long note tens of milliseconds a keystroke; raise it for a run if a mismatch is
     * ever suspected only in long notes.
     */
    private fun verifyCore() {
        if (!debuggable) return
        val ed = editor ?: return
        val e = text ?: return
        val n = coreLength(e)
        if (n > VERIFIED) return
        val whole = ed.whole()
        val mine = e.substring(0, n)
        if (whole.text != mine) return miss("the core's text ${whole.text.takeLast(40)} isn't the view's ${mine.takeLast(40)}")
        val lines = lineInfos(e, Span(0, n))
        if (lines.size != whole.lines.size) return miss("the core has ${whole.lines.size} lines, the view ${lines.size}: $mine")
        for ((k, pair) in whole.lines.zip(lines).withIndex()) {
            val (a, b) = pair
            if (parsed(a.style) != parsed(b.style) || parsed(a.anchor) != parsed(b.anchor) || a.folded != b.folded) return miss("line $k is $a in the core and $b in the view: $mine")
        }
        val note = NoteContent.note(Note.new(), e)
        fun spans(kind: String) = whole.marks.filter { it.kind == kind }.map { Span(it.location.toInt(), it.length.toInt()) }
        if (spans("bold") != note.bold || spans("italic") != note.italic || spans("strikethrough") != note.strikethrough) miss("formatting differs: $mine")
        val objects = e.getSpans(0, n, ObjectSpan::class.java).map { e.getSpanStart(it) }.sorted()
        if (whole.objects.map { it.location.toInt() }.sorted() != objects) miss("objects differ: $mine")
    }

    private fun parsed(json: String?): JsonObject? = json?.let { Json.parseToJsonElement(it).jsonObject }

    private var lines: app.gobynotes.android.format.StyledLines? = null
    /** The text with its lines' styles, as of the last restyle. */
    private fun lines() = lines ?: NoteContent.lines(text!!).also { lines = it }

    private var headings: List<Pair<Int, Int>>? = null
    /** The headings shown and outside code, as where they start and their level, in order, as of the last restyle. */
    private fun headings(): List<Pair<Int, Int>> = headings ?: run {
        val s = lines()
        val code = codeTest()
        val folded = renderer.folded
        paragraphs(s).mapNotNull { p ->
            if (p.length <= 0 || code(p.location) || folded.any { p.location >= it.location && p.location < it.end }) return@mapNotNull null
            HeadingParser.level(s, LineParser.parse(s, p)).takeIf { it > 0 }?.let { p.location to it }
        }
    }.also { headings = it }

    // MARK: The core's editor

    private fun coreSettings() = EditSettings(
        autoPairs = if (autoPairs) PAIRS else emptyList(),
        smartQuotes = null,
        tabTypesTab = false,
        numberedFormats = NumberedLists.coreDefaults,
        widgetChar = widgetChar,
        widgetAliases = aliases.flatMap { (name, list) -> list.map { WidgetAlias(it, name) } }.sortedWith(compareBy({ it.name }, { it.alias })),
        autoChecklistWidgets = autoChecklistWidgets,
    )

    /** Gives the core the settings, if any has changed. */
    private fun updateSettings() {
        val ed = editor ?: return
        val settings = coreSettings()
        if (settings == sentSettings) return
        sentSettings = settings
        ed.setSettings(settings)
    }

    /** How long the core's text is: the view's, less the [NoteContent.TRAILER]. */
    private fun coreLength(e: CharSequence): Int {
        val n = e.length
        return if (n > 0 && e[n - 1] == NoteContent.TRAILER && NoteContent.lineStart(e, n - 1) == n - 1) n - 1 else n
    }

    /** The selection, as the core takes it. */
    fun selection(): List<TextSpan> {
        val e = text ?: return emptyList()
        val n = coreLength(e)
        val a = selectionStart.coerceIn(0, n); val b = selectionEnd.coerceIn(a, n)
        return listOf(TextSpan(a.toUInt(), (b - a).toUInt()))
    }

    /** Does what the person did, at the selection (or at `at`). Null when there's no editor (or it's read only). */
    fun perform(input: EditInput, at: Span? = null): EditResult? {
        val ed = editor ?: return null
        if (readOnly) return null
        val sent = at?.let { listOf(TextSpan(it.location.toUInt(), it.length.toUInt())) } ?: selection()
        checklist?.let { view ->
            val step = view.input(input, sent) ?: return null
            if (step.inside) apply(step.list, sent)
            view.took(step)
            return step.list
        }
        val result = ed.input(input, sent)
        apply(result, sent)
        return result
    }

    /** Makes the changes an edit gave, and puts the selection where it says (unless `select` is false). `sent`: the
     * selection the edit was made at, which the view keeps when the edit leaves it be. */
    internal fun apply(result: EditResult, sent: List<TextSpan>? = null, select: Boolean = true) {
        val e = text ?: return
        if (result.changes.isNotEmpty()) {
            applying = true
            try { for (c in result.changes) make(e, c) } finally { applying = false }
            changed()
        }
        if (select && result.selection.isNotEmpty() && !(result.changes.isEmpty() && result.selection == sent)) {
            val s = result.selection[0]
            val a = s.location.toInt().coerceIn(0, e.length)
            setSelection(a, (a + s.length.toInt()).coerceIn(a, e.length))
            // The caret goes in a checklist widget (one just made, or one an undo was in).
            if (result.cells.isNotEmpty()) checklistAt(a)?.focus(result.cells.map { it.span })
        }
        if (EditEffect.BEEP in result.effects) performHapticFeedback(HapticFeedbackConstants.LONG_PRESS)
        verifyCore()
        onHistory()
        onSelection?.invoke()
    }

    /** Makes one of the core's changes to the text. */
    private fun make(e: Editable, c: TextChange) {
        if (tracing) trace("core: at ${c.location} ${c.length} → ${c.text.replace("\n", "⏎")} lines ${c.lines.map { "${it.style}${if (it.folded) " folded" else ""}" }}")
        val at = c.location.toInt()
        if (takeChecklist(e, at, c)) return
        if (c.length > 0u || c.text.isNotEmpty()) e.replace(at, at + c.length.toInt(), c.text)
        give(e, at, c)
        giveLines(e, at, at + c.text.length, c.lines)
        NoteContent.tidyTrailer(e)
    }

    /** Whether a change is only to what a checklist widget holds, which is then its object's: the text stays as it is, so
     * the note isn't laid out again. */
    private fun takeChecklist(e: Editable, at: Int, c: TextChange): Boolean {
        if (c.length != 1u || c.text != "\uFFFC" || c.marks.isNotEmpty() || c.lines.size != 1) return false
        val span = spanAt(at)?.takeIf { it.obj.isChecklist } ?: return false
        val o = c.objects.singleOrNull()?.takeIf { it.list == "widgets" } ?: return false
        val new = Obj.Widget(Json.parseToJsonElement(o.json).jsonObject)
        val (was, now) = lineInfo(e, NoteContent.lineStart(e, at)) to c.lines[0]
        if (!new.isChecklist || parsed(was.style) != parsed(now.style) || parsed(was.anchor) != parsed(now.anchor) || was.folded != now.folded) return false
        span.obj = new
        return true
    }

    /** Gives the change's text, at `at` in the view, exactly its formatting and objects. */
    private fun give(e: Editable, at: Int, c: TextChange) {
        val end = at + c.text.length
        if (end <= at) return
        for (kind in FORMATS) remove(kind, at, end)
        for (o in e.getSpans(at, end, ObjectSpan::class.java)) if (e.getSpanStart(o) in at until end) e.removeSpan(o)
        val flags = Spanned.SPAN_EXCLUSIVE_EXCLUSIVE
        for (m in c.marks) {
            val a = at + m.location.toInt(); val b = a + m.length.toInt()
            when {
                m.kind == "bold" -> e.setSpan(BoldMark(), a, b, flags)
                m.kind == "italic" -> e.setSpan(ItalicMark(), a, b, flags)
                m.kind == "strikethrough" -> e.setSpan(StrikeMark(), a, b, flags)
                m.kind.startsWith("highlight-") -> m.kind.removePrefix("highlight-").let { e.setSpan(HighlightMark(it, highlightColor(it)), a, b, flags) }
            }
        }
        for (o in c.objects) {
            val obj = obj(o.list, Json.parseToJsonElement(o.json).jsonObject) ?: continue
            val a = at + o.location.toInt()
            e.setSpan(objectSpan(obj), a, a + 1, flags)
        }
    }

    /** Gives the lines from the one holding `at` through the one holding `end` their data, in order. */
    private fun giveLines(e: Editable, at: Int, end: Int, lines: List<LineInfo>) {
        var start = NoteContent.lineStart(e, at)
        for (m in e.getSpans(start, end, PlaceMark::class.java)) if (e.getSpanStart(m) in start..end) e.removeSpan(m)
        // Every style there goes, the empty ones of lines the change took away (left at its start) too.
        for (m in e.getSpans(start, end, LineStyleMark::class.java)) if (e.getSpanStart(m) in start..end) e.removeSpan(m)
        for ((k, line) in lines.withIndex()) {
            if (k > 0) {
                val next = NoteContent.lineEnd(e, start)
                if (next == start || e[next - 1] != '\n') break
                start = next
            }
            NoteContent.setStyle(e, start, parsed(line.style), trailer = true)
            parsed(line.anchor)?.let { e.setSpan(PlaceMark("anchors", it), start, start, Spanned.SPAN_MARK_MARK) }
            if (line.folded) e.setSpan(PlaceMark("collapsed", JsonObject(emptyMap())), start, start, Spanned.SPAN_MARK_MARK)
        }
    }

    /** A span for an object, ready to draw: Android measures its line as soon as it's in the text. */
    private fun objectSpan(o: Obj) = ObjectSpan(o).also { it.renderer = renderer }

    /** The object a list holds, as the view keeps it. */
    private fun obj(list: String, json: JsonObject): Obj? = when (list) {
        "links" -> Obj.Link(json); "images" -> Obj.Image(json); "widgets" -> Obj.Widget(json); "tables" -> Obj.Table(json)
        "stamps" -> Obj.Stamp(json); "checklist" -> Obj.Check(json); "tags" -> Obj.Tag(json); else -> null
    }

    private fun listName(o: Obj) = when (o) {
        is Obj.Link -> "links"; is Obj.Image -> "images"; is Obj.Widget -> "widgets"; is Obj.Table -> "tables"
        is Obj.Stamp -> "stamps"; is Obj.Check -> "checklist"; is Obj.Tag -> "tags"
    }

    /** The data of the line starting at `start`, as the core keeps it. */
    private fun lineInfo(e: Spanned, start: Int): LineInfo {
        val marks = e.getSpans(start, start, PlaceMark::class.java).filter { e.getSpanStart(it) == start }
        return LineInfo(NoteContent.style(e, start)?.json?.toString(), marks.firstOrNull { it.key == "anchors" }?.json?.toString(), marks.any { it.key == "collapsed" })
    }

    /** The data of every line from the one holding `range`'s start through the one holding its end. */
    private fun lineInfos(e: Spanned, range: Span): List<LineInfo> {
        val out = ArrayList<LineInfo>()
        var at = NoteContent.lineStart(e, range.location)
        while (true) {
            out += lineInfo(e, at)
            val next = NoteContent.lineEnd(e, at)
            if (next == at || e[next - 1] != '\n' || next > range.end) break
            at = next
        }
        return out
    }

    /** The view's text from `a` to `b` as a note, for the core: its characters, formatting and objects. */
    private fun fragment(e: Spanned, a: Int, b: Int): String = NoteContent.fragment(if (a == 0 && b == coreLength(e)) e else SpannableStringBuilder(e, a, b))

    /** The note's own spans from `a` to `b` (formatting, objects, lines' styles and marks), copied, over its text. */
    private fun noteSpans(s: Spanned, a: Int, b: Int): SpannableStringBuilder {
        val copy = SpannableStringBuilder(s.subSequence(a, b).toString())
        for (span in s.getSpans(a, b, Any::class.java)) {
            val kept: Any = when (span) {
                is ObjectSpan -> objectSpan(span.obj)
                is BoldMark -> BoldMark(); is ItalicMark -> ItalicMark(); is StrikeMark -> StrikeMark()
                is HighlightMark -> HighlightMark(span.color, highlightColor(span.color))
                is LineStyleMark, is PlaceMark -> span
                else -> continue
            }
            val x = maxOf(s.getSpanStart(span), a) - a
            val y = minOf(s.getSpanEnd(span), b) - a
            if (span is PlaceMark) { if (x < b - a) copy.setSpan(kept, x, x, Spanned.SPAN_MARK_MARK); continue }
            if (y <= x) continue
            copy.setSpan(kept, x, y, if (span is LineStyleMark) Spanned.SPAN_INCLUSIVE_EXCLUSIVE else Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
        }
        return copy
    }

    /** Gives the core an edit the view has just made itself to the text from `at` (`old` characters of it before, `new`
     * now), with the selection before it. */
    private fun recordEdit(at: Int, old: Int, new: Int, before: List<TextSpan>, how: RecordedEdit = RecordedEdit.STEP) {
        val ed = editor ?: return
        val e = text ?: return
        checklist?.let { view ->
            changed()
            return view.record(at, old, fragment(e, at, at + new), lineInfos(e, Span(at, new)), before, selection(), how)
        }
        ed.record(at.toUInt(), old.toUInt(), fragment(e, at, at + new), lineInfos(e, Span(at, new)), before, selection(), how, emptyList(), emptyList())
        changed()
        verifyCore()
        onHistory()
    }

    /** Runs `change`, an edit the view makes itself, and records it: everything that changed in the text, and the
     * characters at `also` (objects it changed in place). */
    private fun viewEdit(also: () -> List<Int> = { emptyList() }, change: () -> Unit) {
        val e = text ?: return
        val was = e.substring(0, coreLength(e))
        val before = selection()
        applying = true
        try { change(); NoteContent.tidyTrailer(e) } finally { applying = false }
        val now = e.substring(0, coreLength(e))
        var a = 0
        while (a < was.length && a < now.length && was[a] == now[a]) a++
        var z = 0
        while (z < was.length - a && z < now.length - a && was[was.length - 1 - z] == now[now.length - 1 - z]) z++
        var start = a; var end = now.length - z
        for (i in also().filter { it in 0 until now.length }) { start = minOf(start, i); end = maxOf(end, i + 1) }
        recordEdit(start, end - start + (was.length - now.length), end - start, before)
    }

    /** Giving lines the checklist style, or pasting them, makes a checklist widget of them (Settings). */
    var autoChecklistWidgets = true
        set(value) { if (field != value) { field = value; updateSettings() } }

    // MARK: Typing

    /** What the keyboard is about to change: the characters it replaces, the selection, and the note's spans over the
     * lines it touches, from `from` to `to`, for taking its edit back. */
    private class Keyed(val old: String, val selStart: Int, val selEnd: Int, val spans: SpannableStringBuilder, val from: Int, val to: Int)

    private var lastTyped = 0L

    /**
     * The keyboard has replaced `k.old` at `start` with `count` characters: sends the core what that amounts to, the
     * characters it actually changed (keyboards send a word's letters again as they compose it): typing, Return, or
     * Backspace or Delete. When the core does exactly that, the keyboard's text stays and only gets its formatting and
     * lines' data from the core; otherwise the keyboard's edit is taken back and the core's made.
     */
    private fun typed(e: Editable, k: Keyed, start: Int, count: Int) {
        val ed = editor ?: return
        val new = e.substring(start, start + count)
        val old = k.old
        var a = 0
        while (a < old.length && a < new.length && old[a] == new[a]) a++
        var z = 0
        while (z < old.length - a && z < new.length - a && old[old.length - 1 - z] == new[new.length - 1 - z]) z++
        // Never half a surrogate pair.
        if (a > 0 && Character.isHighSurrogate(old[a - 1])) a--
        if (z > 0 && Character.isLowSurrogate(old[old.length - z])) z--
        val r = Span(start + a, old.length - a - z)
        val t = new.substring(a, new.length - z)
        val now = android.os.SystemClock.uptimeMillis()
        if (now - lastTyped > 1000) (checklist?.note?.editor ?: ed).breakRun()
        lastTyped = now
        if (r.length == 0 && t.isEmpty()) {
            // Only sent again: the characters keep what they had.
            applying = true
            copySpans(k, start, count, 0, old.length)
            applying = false
            changed()
            return
        }
        val caret = k.selStart == k.selEnd
        val oneChar = r.length == 1 || (r.length == 2 && Character.isHighSurrogate(old[a]))
        val (input, at) = when {
            t.isEmpty() && caret && oneChar && k.selStart == r.end -> EditInput.Backspace to Span(r.end, 0)
            t.isEmpty() && caret && oneChar && k.selStart == r.location -> EditInput.Delete to Span(r.location, 0)
            t.isEmpty() -> EditInput.Backspace to r
            t == "\n" -> EditInput.Return to r
            else -> EditInput.Type(t, null) to r
        }
        val sent = listOf(TextSpan(at.location.toUInt(), at.length.toUInt()))
        // In a checklist widget's list, the edit is the note's too, once this text has its part.
        val step = checklist?.let { it.input(input, sent) ?: return }
        val result = step?.list ?: ed.input(input, sent)
        val c = result.changes.singleOrNull()
        if (step?.inside != false && c != null && c.location.toInt() == r.location && c.length.toInt() == r.length && c.text == t) {
            applying = true
            try {
                copySpans(k, start, count, 0, a)
                copySpans(k, start, count, old.length - z, z)
                give(e, r.location, c)
                giveLines(e, r.location, r.location + t.length, c.lines)
                NoteContent.tidyTrailer(e)
            } finally { applying = false }
            changed()
            verifyCore()
            onHistory()
            onSelection?.invoke()
            // Deleting the line beside a checklist widget goes into its list.
            if (result.cells.isNotEmpty()) result.selection.firstOrNull()?.let { checklistAt(it.location.toInt()) }?.focus(result.cells.map { it.span })
        } else {
            applying = true
            try { takeBack(e, k, start, count) } finally { applying = false }
            if (step?.inside == false) { changed(); checklist?.took(step); return }
            apply(result, null)
            // An edit that came to nothing leaves the selection where it was.
            if (result.changes.isEmpty() && result.selection.isEmpty()) setSelection(k.selStart.coerceIn(0, e.length), k.selEnd.coerceIn(0, e.length))
        }
        if (step != null) checklist?.took(step)
    }

    /** Gives `n` characters the keyboard sent again, from `offset` in what it replaced (now at `start`), the formatting
     * and objects they had. */
    private fun copySpans(k: Keyed, start: Int, count: Int, offset: Int, n: Int) {
        val e = text ?: return
        if (n <= 0) return
        val from = start - k.from + offset
        val to = start + (if (offset == 0) 0 else count - (k.old.length - offset))
        for (kind in FORMATS) remove(kind, to, to + n)
        for (o in e.getSpans(to, to + n, ObjectSpan::class.java)) if (e.getSpanStart(o) in to until to + n) e.removeSpan(o)
        val s = k.spans
        for (span in s.getSpans(from, from + n, Any::class.java)) {
            if (span is LineStyleMark || span is PlaceMark) continue
            val x = maxOf(s.getSpanStart(span), from); val y = minOf(s.getSpanEnd(span), from + n)
            if (y <= x) continue
            val copy: Any = when (span) {
                is ObjectSpan -> objectSpan(span.obj); is BoldMark -> BoldMark(); is ItalicMark -> ItalicMark(); is StrikeMark -> StrikeMark()
                is HighlightMark -> HighlightMark(span.color, highlightColor(span.color)); else -> continue
            }
            e.setSpan(copy, to + x - from, to + y - from, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
        }
    }

    /** Takes the keyboard's edit back: the lines it touched as they were, with their spans. */
    private fun takeBack(e: Editable, k: Keyed, start: Int, count: Int) {
        val end = k.to + count - k.old.length
        for (span in e.getSpans(k.from, end, Any::class.java)) {
            val a = e.getSpanStart(span); val b = e.getSpanEnd(span)
            when (span) {
                is LineStyleMark -> if (a < end && b > k.from || a == k.from) e.removeSpan(span)
                is PlaceMark -> if (a in k.from until end) e.removeSpan(span)
                is ObjectSpan, is BoldMark, is ItalicMark, is StrikeMark, is HighlightMark -> if (a >= k.from && b <= end) e.removeSpan(span)
            }
        }
        e.replace(k.from, end, k.spans)
        NoteContent.tidyTrailer(e)
    }

    // MARK: Undo

    /** Called when what can be undone or redone changes. */
    var onHistory: () -> Unit = {}
    val canUndo: Boolean get() = (checklist?.note?.editor ?: editor)?.canUndo() == true
    val canRedo: Boolean get() = (checklist?.note?.editor ?: editor)?.canRedo() == true

    fun undo() = history(redo = false)
    fun redo() = history(redo = true)

    private fun history(redo: Boolean) {
        checklist?.let { return it.note.history(redo) }
        val ed = editor ?: return
        if (readOnly || !(if (redo) ed.canRedo() else ed.canUndo())) return
        // The keyboard's word in progress is over: what it was composing may not be there any more.
        val typing = editingChecklist?.list
        (typing ?: this).text?.let { BaseInputConnection.removeComposingSpans(it) }
        val result = if (redo) ed.redo() else ed.undo()
        if (typing != null && result.cells.isEmpty()) requestFocus()
        apply(result)
        context.getSystemService(InputMethodManager::class.java)?.restartInput(editingChecklist?.list ?: this)
    }

    // MARK: Folding

    /** Collapses or expands the paragraph starting at `start`; a caret it would hide goes to the end of that paragraph. */
    fun toggleFold(start: Int) {
        val ed = editor ?: return
        apply(ed.input(EditInput.ToggleFold(false), listOf(TextSpan(start.toUInt(), 0u))), select = false)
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
        // EditText reports a selection from its own constructor, before the renderer exists.
        @Suppress("SENSELESS_COMPARISON", "UNNECESSARY_SAFE_CALL")
        val folded = (renderer as ObjectRenderer?)?.folded ?: return
        invalidate()
        // From one item of a checklist widget to another, whole items are selected.
        if (checklist != null && !applying && selStart != selEnd && maxOf(selStart, selEnd) <= lastPlace) {
            val (a, b) = minOf(selStart, selEnd) to maxOf(selStart, selEnd)
            val whole = editor?.listSelection(TextSpan(a.toUInt(), (b - a).toUInt()))?.let(::span)
            if (whole != null && (whole.location != a || whole.end != b)) { setSelection(whole.location, whole.end); return }
        }
        // A caret beside a checklist widget goes into its list, from the side it came.
        val from = lastCaret
        lastCaret = selStart
        if (selStart == selEnd && !applying && isFocused && checklists.isNotEmpty()) text?.let { e ->
            checklistAt(NoteContent.lineStart(e, selStart).let { a -> (a until NoteContent.lineEnd(e, a)).firstOrNull { e[it] != '\t' } ?: a })
        }?.takeIf { it.visibility == VISIBLE }?.let { it.enter(fromAbove = from <= selStart); return }
        if (selStart == selEnd && folded.any { selStart >= it.location && selStart < it.end }) { keepCaretVisible(); return }
        onSelection?.invoke()
    }

    private var lastCaret = 0

    private var lastPulse: Pair<Int, Int>? = null

    /** Whether the selection isn't the one a dragged handle last pulsed for. */
    internal fun handleMovedSelection(): Boolean {
        val now = selectionStart to selectionEnd
        return (now != lastPulse).also { lastPulse = now }
    }

    /** Android pulses for every character a dragged handle passes, though the selection only grows by whole items. */
    override fun performHapticFeedback(feedbackConstant: Int, flags: Int): Boolean {
        if (feedbackConstant == HapticFeedbackConstants.TEXT_HANDLE_MOVE && !handleMovedSelection()) return false
        return super.performHapticFeedback(feedbackConstant, flags)
    }

    // MARK: Formatting

    private val FORMATS = listOf(BoldMark::class.java, ItalicMark::class.java, StrikeMark::class.java, HighlightMark::class.java)

    /** Code blocks and inline code overlapping start..end. */
    private fun codeIn(e: CharSequence, start: Int, end: Int): List<Span> {
        val blocks = structure().fencedBlocks().map(::span)
        if (android.text.TextUtils.indexOf(e, '`', start) < 0) return blocks.filter { it.location < maxOf(end, start + 1) && it.end > start }
        val inline = paragraphs(e).filter { p -> p.location <= end && p.end >= start && blocks.none { p.location >= it.location && p.location < it.end } }
            .flatMap { CodeParser.inlineSpans(e, LineParser.parse(e, it).contentRange) }
        return (blocks + inline).filter { it.location < maxOf(end, start + 1) && it.end > start }.sortedBy { it.location }
    }

    /** Whether formatting can apply here: some of the selected lines are outside code blocks. */
    fun canFormat(): Boolean {
        val e = text ?: return false
        val start = selectionStart.coerceAtLeast(0); val end = selectionEnd.coerceAtLeast(start)
        val last = paragraphRange(e, if (end > start) end - 1 else end).location
        val inBlock = codeTest()
        // The selected paragraphs only, not the whole note's: the toolbar asks after every keystroke.
        var at = paragraphRange(e, start)
        while (true) {
            if (!inBlock(at.location)) return true
            if (at.location >= last || at.end <= at.location || at.end > e.length) return false
            at = paragraphRange(e, at.end)
        }
    }

    /** Whether all the selection's text outside code has `kind`. */
    private fun coveredOutsideCode(e: Editable, start: Int, end: Int, kind: Class<*>, match: (Any) -> Boolean = { true }): Boolean {
        val pieces = CodeParser.outside(codeIn(e, start, end), Span(start, end - start))
        return pieces.isNotEmpty() && pieces.all { NoteContent.covered(e, it.location, it.end, kind, match) }
    }

    /** One span per run of each kind of formatting, so typing doesn't pile them up. Left be when no two touch, as after
     * nearly every keystroke: changing them would lay the text under them out again. */
    private fun consolidate(e: Editable) {
        fun separate(spans: Array<out Any>, same: (Any, Any) -> Boolean = { _, _ -> true }): Boolean {
            val sorted = spans.sortedBy { e.getSpanStart(it) }
            return sorted.zipWithNext().none { (a, b) -> e.getSpanStart(b) <= e.getSpanEnd(a) && (same(a, b) || e.getSpanStart(b) < e.getSpanEnd(a)) }
        }
        for (kind in kotlin.collections.listOf(BoldMark::class.java, ItalicMark::class.java, StrikeMark::class.java)) {
            val spans = e.getSpans(0, e.length, kind)
            if (spans.size < 2 || separate(spans)) continue
            val on = BooleanArray(e.length)
            for (s in spans) { for (i in e.getSpanStart(s) until e.getSpanEnd(s)) on[i] = true; e.removeSpan(s) }
            for ((a, b) in NoteContent.runsOf(on.size) { on[it] }) e.setSpan(kind.getDeclaredConstructor().newInstance(), a, b, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
        }
        val highlights = e.getSpans(0, e.length, HighlightMark::class.java)
        if (highlights.size > 1 && !separate(highlights) { a, b -> (a as HighlightMark).color == (b as HighlightMark).color }) {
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

    /** The core's name for the toolbar's `kind`. */
    private fun kindName(kind: String) = when (kind) { "strike" -> "strikethrough"; "highlight" -> "highlight-$highlight"; else -> kind }

    /** Bold, italic, strikethrough or a highlight: on for the selection unless it's all on already; with nothing selected, for what's typed next. */
    fun toggle(kind: String) {
        if (!canFormat()) return
        perform(EditInput.ToggleFormat(kindName(kind)))
    }

    /** Whether the toolbar should show `kind` as on, at the caret or across the selection. */
    fun isOn(kind: String): Boolean {
        val e = text ?: return false
        val start = selectionStart.coerceAtLeast(0); val end = selectionEnd.coerceAtLeast(0)
        if (start == end) {
            val kinds = editor?.typingKinds(start.coerceAtMost(coreLength(e)).toUInt()) ?: return false
            return if (kind == "highlight") kinds.any { it.startsWith("highlight-") } else kindName(kind) in kinds
        }
        val cls = when (kind) { "bold" -> BoldMark::class.java; "italic" -> ItalicMark::class.java; "strike" -> StrikeMark::class.java; else -> HighlightMark::class.java }
        return coveredOutsideCode(e, start, end, cls)
    }

    /** Takes bold, italic, strikethrough and highlighting off the selection, or off what's typed next. */
    fun clearFormatting() { perform(EditInput.ClearFormatting) }

    // MARK: Lists to choose from

    /** What a list could complete at the caret (widgets, stamps, math's operations or variables, tags), as the core finds it. */
    fun completion(): CompletionInfo? {
        val e = text ?: return null
        val at = selectionStart
        if (editor == null || readOnly || at < 0 || at != selectionEnd || at > coreLength(e)) return null
        if (BaseInputConnection.getComposingSpanStart(e) >= 0 && BaseInputConnection.getComposingSpanEnd(e) != at) return null
        return editor?.completion(at.toUInt())
    }

    /** The widgets (or stamps) whose names or aliases start with `query`. */
    fun macros(query: String, stampsOnly: Boolean): List<WidgetAlias> = editor?.macros(query, stampsOnly) ?: emptyList()

    /** The math variables on offer at `at`: their names and values. */
    fun variables(at: Int): List<ListRow> = editor?.variables(at.toUInt()) ?: emptyList()

    /** Chooses `name` from the list at the caret. */
    fun complete(name: String) {
        perform(EditInput.Complete(name))
        if (name == "paste") post { onPasteWidgetAdded() }
    }

    // MARK: Lines

    /** Whether the selection starts on a checklist item. */
    val isInChecklist get() = text?.let { NoteContent.style(it, NoteContent.lineStart(it, selectionStart))?.style } == "checklist"

    /** Sets `marker` on each selected line, or takes it off when they all have it. */
    fun toggleMarker(marker: Marker) {
        val kind = when (marker) { Marker.BULLET -> "bullet"; Marker.QUOTE -> "quote"; Marker.NUMBERED -> "numbered"; else -> "checklist" }
        perform(EditInput.ToggleList(kind))
    }

    /** Body → H1 → … → H6 → body, on the selected lines. */
    fun cycleHeading() {
        val e = text ?: return
        val style = editor?.textStyle(selectionStart.coerceIn(0, coreLength(e)).toUInt()) ?: return
        val level = if (style.startsWith("heading")) style.removePrefix("heading").toIntOrNull() ?: 0 else 0
        perform(EditInput.SetHeading(((level + 1) % 7).toUByte()))
    }

    /** Indents (`by` 1) or outdents (-1) the selected lines and the lines nested under them. */
    fun indent(by: Int) { perform(if (by > 0) EditInput.Indent else EditInput.Outdent) }

    /** Sets each selected line to heading `level` (1…6), or body text with 0. */
    fun setHeading(level: Int) { perform(EditInput.SetHeading(level.toUByte())) }

    /** Swaps the selected lines, with the lines nested under them, with the line above or below. */
    fun moveLines(up: Boolean) { perform(if (up) EditInput.MoveLinesUp else EditInput.MoveLinesDown) }

    /** Backticks around the selection, a fenced block around several lines, or a pair to type into. */
    fun toggleCode() { perform(EditInput.ToggleCode) }

    // MARK: Objects

    /** Where the objects of `list` an edit put in are once it's made. */
    private fun placed(result: EditResult, list: String): List<Int> {
        val out = ArrayList<Int>()
        for (c in result.changes) {
            val at = c.location.toInt(); val end = at + c.length.toInt(); val delta = c.text.length - c.length.toInt()
            val moved = out.mapNotNull { if (it >= end) it + delta else if (it >= at) null else it }
            out.clear(); out += moved
            for (o in c.objects) if (o.list == list) out += at + o.location.toInt()
        }
        return out
    }

    private fun spanAt(i: Int): ObjectSpan? = text?.getSpans(i, i + 1, ObjectSpan::class.java)?.firstOrNull { text!!.getSpanStart(it) == i }

    /** An image's picture is decoded: its spans are set again, which is what makes Android draw their lines again (a
     * view's invalidate alone redraws the text as it was recorded). Their size is the same, from the file's header, unless the file has only
     * just come ([imageArrived]). */
    private fun imageReady(file: String) {
        val e = text ?: return
        // Not laid out (gone, or not yet shown): it's drawn as it is when it is.
        if (layout == null || layoutParams == null) return
        applying = true
        for (o in e.getSpans(0, e.length, ObjectSpan::class.java)) {
            if ((o.obj as? Obj.Image)?.json?.str("file") != file) continue
            val at = e.getSpanStart(o)
            e.removeSpan(o); e.setSpan(o, at, at + 1, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
        }
        applying = false
        invalidate()
    }

    /** An image's file has come through sync, after the note it's in: it's drawn, here and in the checklist widgets, as
     * tall as it is. */
    fun imageArrived(file: String) {
        for (view in listOf(this) + checklists.values.flatMap { listOf(it.list, it.done) }) {
            view.renderer.imageArrived(file)
            view.imageReady(file)
        }
    }

    /** Puts an object at the caret, in place of the selection; images and other blocks go on a line of their own. Gives
     * its span, once it's there. */
    fun insertObject(obj: Obj): ObjectSpan? {
        val list = listName(obj)
        // In a checklist widget an image is an item, which the core makes of what's pasted.
        if (checklist != null && obj is Obj.Image) {
            val image = JsonObject(obj.json + ("location" to json(0)))
            perform(EditInput.PasteNote(Note.new().with("text" to json("\uFFFC"), "images" to kotlinx.serialization.json.JsonArray(listOf(image))).encode()))
            return null
        }
        val result = perform(EditInput.InsertObject(list, obj.json.toString())) ?: return null
        return placed(result, list).lastOrNull()?.let(::spanAt)
    }

    /** Makes `start until end` (a `#` and what was typed after it) the tag `name`. */
    fun insertTag(start: Int, end: Int, name: String) {
        perform(EditInput.InsertObject("tags", JsonObject(mapOf("name" to json(name))).toString()), Span(start, end - start))
    }

    /** Puts the caret at the end of the note, on a line of its own. */
    fun moveToEnd() {
        val e = text ?: return
        val n = coreLength(e)
        requestFocus()
        if (n > 0 && e[n - 1] != '\n') perform(EditInput.Type("\n", null), Span(n, 0)) else setSelection(n)
    }

    /** Adds text at the end of the note, on new lines, as one change. */
    fun appendText(t: String) {
        moveToEnd()
        perform(EditInput.Type(t.replace("\r\n", "\n").replace("\uFFFC", ""), null))
    }

    /** Changes an object's saved data (a link's title once it's fetched, an image's size, a widget's options). `step`:
     * it's an undo step of its own; otherwise it's no step at all (a title fetched for a link). */
    fun update(span: ObjectSpan, json: JsonObject, step: Boolean = true) {
        val e = text ?: return
        val at = e.getSpanStart(span)
        if (at < 0) return
        val before = selection()
        span.obj = when (span.obj) {
            is Obj.Link -> Obj.Link(json); is Obj.Image -> Obj.Image(json); is Obj.Widget -> Obj.Widget(json)
            is Obj.Table -> Obj.Table(json); is Obj.Stamp -> Obj.Stamp(json); is Obj.Check -> Obj.Check(json); is Obj.Tag -> Obj.Tag(json)
        }
        applying = true
        e.removeSpan(span); e.setSpan(span, at, at + 1, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
        applying = false
        recordEdit(at, 1, 1, before, if (step) RecordedEdit.STEP else RecordedEdit.UNRECORDED)
    }

    fun remove(span: ObjectSpan) {
        val at = text?.getSpanStart(span) ?: return
        if (at >= 0) perform(EditInput.DeleteSelection, Span(at, 1))
    }

    // MARK: Tables

    /** Marks where a table is while it's edited on its own screen, as the note changes around it. */
    private class TableMark

    /** Starts keeping track of the table on `span`, for [tableAt]. */
    fun markTable(span: ObjectSpan): Any? {
        val e = text ?: return null
        val at = e.getSpanStart(span)
        if (at < 0) return null
        // Exclusive at its start, so text put in front moves it on; inclusive at its end, so it outlasts the table's
        // character being replaced when the table changes.
        return TableMark().also { e.setSpan(it, at, at + 1, Spanned.SPAN_EXCLUSIVE_INCLUSIVE) }
    }

    /** Where the table marked by `mark` is now, if it's still there. */
    fun tableAt(mark: Any): Int? {
        val e = text ?: return null
        val at = e.getSpanStart(mark)
        return at.takeIf { it >= 0 && it < e.length && (spanAt(it)?.obj is Obj.Table) }
    }

    fun unmarkTable(mark: Any) { text?.removeSpan(mark) }

    /** The table at `at`, as the note holds it. */
    fun tableJson(at: Int): JsonObject? = (spanAt(at)?.obj as? Obj.Table)?.json

    /** An editor of its own for a cell of the table at `at` (specs/old/edit-api.md, decision 5). */
    fun cellEditor(at: Int, row: Int, column: Int): NoteEditor? = editor?.cellEditor(at.toUInt(), row.toUInt(), column.toUInt())

    /** Puts a cell back into the note from its editor, after an edit to it: a run of these is one undo step. */
    fun putCell(at: Int, row: Int, column: Int, cell: NoteEditor) {
        val ed = editor ?: return
        apply(ed.setCell(at.toUInt(), row.toUInt(), column.toUInt(), cell, selection()), select = false)
    }

    /** Changes the table at `at`: rows, columns, sizes, freezing. */
    fun editTable(at: Int, edit: TableEdit) {
        val ed = editor ?: return
        ed.breakRun()
        apply(ed.editTable(at.toUInt(), edit, selection()), select = false)
    }

    /** Lets the note's editor go: a library's writes what's left of its edits. */
    fun close() {
        for (view in checklists.values) view.list.close()
        editor?.destroy()
        editor = null
        isBound = false
    }

    /** Shows what `cell`, a table cell's editor, holds, and edits it from now on. */
    fun loadCell(cell: NoteEditor) {
        applying = true
        setText(NoteText(""), BufferType.EDITABLE)
        val e = text!!
        make(e, cell.whole())
        applying = false
        editor?.destroy()
        editor = cell
        isBound = false
        sentSettings = coreSettings()
        reloadCore()
        restyle()
        verifyCore()
    }

    // MARK: Widgets

    /** Whether the character at `i` is a widget or a table, which keep to lines of their own. */
    private fun isLineBlock(i: Int): Boolean {
        val e = text ?: return false
        if (i < 0 || i >= e.length || e[i] != '\uFFFC') return false
        val o = e.getSpans(i, i + 1, ObjectSpan::class.java).firstOrNull()?.obj ?: return false
        return o is Obj.Table || (o is Obj.Widget && o.json.str("kind") != "numlist")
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
        writeCopied(raw, pasteWidgets)
    }

    /** Writes `raw`, copied, into each of `pasteWidgets`. One undoable step. */
    internal fun writeCopied(raw: String, pasteWidgets: List<ObjectSpan> = text!!.let { e ->
        e.getSpans(0, e.length, ObjectSpan::class.java).filter { (it.obj as? Obj.Widget)?.json?.str("kind") == "paste" } }) {
        val e = text!!
        val links = ArrayList<Obj.Link>()
        viewEdit(also = { pasteWidgets.map { e.getSpanStart(it) } }) {
            for (widget in pasteWidgets) {
                val entry = Styled(raw)
                links += Paste.makeChips(entry)
                Paste.makeTables(entry)
                pasteEntry(entry, widget)
            }
        }
        for (span in e.getSpans(0, e.length, ObjectSpan::class.java)) if (links.any { it === span.obj }) post { onPasteURL(span) }
    }

    private fun switchToInsert(span: ObjectSpan) {
        val json = span.obj.json
        span.obj = Obj.Widget(json.with("paste" to JsonObject((json.obj("paste") ?: JsonObject(emptyMap())) + ("overwrite" to json(false)) - "backAndForth" - "crossed")))
    }

    /** Writes `entry` where the `:paste` on `span` points, as the core places it (`OpenNote.pasteEdit`), carrying the widget along. */
    private fun pasteEntry(entry: Styled, span: ObjectSpan) {
        val e = text!!
        val location = e.getSpanStart(span)
        if (location < 0) return
        // Lines holding only one of these are hopped over; an `:end` stops overwriting.
        val blocks = ArrayList<UInt>(); val ends = ArrayList<UInt>()
        for (o in e.getSpans(0, e.length, ObjectSpan::class.java)) {
            val at = e.getSpanStart(o)
            if (at < 0 || !(isLineBlock(at) || o.obj is Obj.Image)) continue
            blocks += at.toUInt()
            if ((o.obj as? Obj.Widget)?.json?.str("kind") == "end") ends += at.toUInt()
        }
        val copiedBlocks = entry.objects().any { (_, o) -> o is Obj.Image || o is Obj.Table }
        val edit = structure().pasteEdit(WidgetInput(location.toUInt(), span.obj.json.toString()), blocks, ends, copiedBlocks) ?: return
        val replacement = SpannableStringBuilder()
        // Lines written into that keep a paragraph's style: where each starts in `replacement`, and the style.
        val styles = ArrayList<Pair<Int, JsonObject>>()
        var lineStart = 0
        for (piece in edit.pieces) when (piece) {
            is PastePiece.Existing -> replacement.append(e.subSequence(piece.span.location.toInt(), (piece.span.location + piece.span.length).toInt()))
            is PastePiece.Break -> { replacement.append("\n"); lineStart = replacement.length }
            is PastePiece.Indent -> replacement.append("\t".repeat(piece.tabs.toInt()))
            is PastePiece.Copied -> {
                when (piece.firstLine) {
                    FirstLine.CONVERT -> Paste.normalizeLists(entry, Paste.FirstLine.CONVERT)
                    FirstLine.STRIP -> Paste.normalizeLists(entry, Paste.FirstLine.STRIP)
                    FirstLine.UNTOUCHED -> {}
                }
                replacement.append(NoteContent.spannable(entry, highlightColor))
                piece.styleOf?.let { NoteContent.style(e, it.toInt())?.json }?.let { styles += lineStart to it }
            }
        }
        val start = edit.range.location.toInt()
        e.replace(start, start + edit.range.length.toInt(), replacement)
        for ((at, style) in styles) NoteContent.setStyle(e, start + at, style)
        NoteContent.tidyStyles(e)
        // Up against an `:end`, it inserts from here on.
        if (edit.thenInsert) e.getSpans(0, e.length, ObjectSpan::class.java).firstOrNull { it === span || it.obj.json === span.obj.json }?.let(::switchToInsert)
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
            alt && keyCode in kotlin.collections.listOf(android.view.KeyEvent.KEYCODE_0, android.view.KeyEvent.KEYCODE_1, android.view.KeyEvent.KEYCODE_2, android.view.KeyEvent.KEYCODE_3) ->
                setHeading(keyCode - android.view.KeyEvent.KEYCODE_0)
            shift && keyCode == android.view.KeyEvent.KEYCODE_7 -> toggleMarker(Marker.BULLET)
            shift && keyCode == android.view.KeyEvent.KEYCODE_L -> toggleMarker(Marker.UNCHECKED)
            keyCode == android.view.KeyEvent.KEYCODE_APOSTROPHE -> toggleMarker(Marker.QUOTE)
            keyCode == android.view.KeyEvent.KEYCODE_RIGHT_BRACKET -> indent(1)
            keyCode == android.view.KeyEvent.KEYCODE_LEFT_BRACKET -> indent(-1)
            keyCode == android.view.KeyEvent.KEYCODE_DEL -> perform(EditInput.DeleteWordBackward)
            keyCode == android.view.KeyEvent.KEYCODE_FORWARD_DEL -> perform(EditInput.DeleteWordForward)
            else -> return super.onKeyShortcut(keyCode, event)
        }
        return true
    }

    /** Return, Backspace and other keys a keyboard app sends are done at once, as the text it commits is: Android queues
     * them, so a letter typed right after a Return went in before it. One the note doesn't take goes Android's way. */
    override fun onCreateInputConnection(outAttrs: android.view.inputmethod.EditorInfo): android.view.inputmethod.InputConnection? {
        val connection = super.onCreateInputConnection(outAttrs) ?: return null
        return object : android.view.inputmethod.InputConnectionWrapper(connection, false) {
            override fun sendKeyEvent(event: android.view.KeyEvent) = dispatchKeyEvent(event) || super.sendKeyEvent(event)
        }
    }

    override fun onKeyDown(keyCode: Int, event: android.view.KeyEvent): Boolean {
        if (!readOnly && !event.isCtrlPressed) {
            when {
                keyCode == android.view.KeyEvent.KEYCODE_TAB && !event.isAltPressed -> { perform(if (event.isShiftPressed) EditInput.Backtab else EditInput.Tab); return true }
                // Out of a checklist widget, past its first line or its last.
                checklist != null && !event.isShiftPressed && !event.isAltPressed && selectionStart == selectionEnd && when (keyCode) {
                    android.view.KeyEvent.KEYCODE_DPAD_UP -> caretIsAt(top = true)
                    android.view.KeyEvent.KEYCODE_DPAD_DOWN -> caretIsAt(top = false)
                    android.view.KeyEvent.KEYCODE_DPAD_LEFT -> selectionStart == 0
                    android.view.KeyEvent.KEYCODE_DPAD_RIGHT -> selectionStart >= lastPlace
                    else -> false
                } -> { leaveChecklist(below = keyCode == android.view.KeyEvent.KEYCODE_DPAD_DOWN || keyCode == android.view.KeyEvent.KEYCODE_DPAD_RIGHT); return true }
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
            if (id == android.R.id.cut && !readOnly) perform(EditInput.DeleteSelection)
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
     * note fragment itself (in the clip's extras) so a paste into Goby gets everything back.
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

    /** Pastes what's on the clipboard, as the core makes it: Goby's own copy as it was, other apps' rich text with
     * its formatting, plain text with its Markdown made structure (or as it is, with `plain`), and images. */
    private fun paste(clip: ClipData, plain: Boolean) {
        // Copied from Goby: everything as it was.
        val fragment = if (plain) null else clip.description.extras?.getString(FRAGMENT)
        val result = if (fragment != null) perform(EditInput.PasteNote(fragment)) else {
            // Images: each on a line of its own.
            val images = (0 until clip.itemCount).mapNotNull { i -> clip.getItemAt(i).uri?.takeIf { context.contentResolver.getType(it)?.startsWith("image/") == true } }
            if (images.isNotEmpty()) {
                for (uri in images) Library.shared.addImage(context, uri)?.let { insertObject(Obj.Image(it)) }
                return
            }
            val pastedText = Paste.sanitize((0 until clip.itemCount).joinToString("\n") { clip.getItemAt(it).coerceToText(context).toString() })
            if ('\t' in pastedText && onPasteGrid?.invoke(pastedText) == true) return
            val html = if (plain) null else (0 until clip.itemCount).firstNotNullOfOrNull { clip.getItemAt(it).htmlText }
            if (html != null) perform(EditInput.PasteRich(NoteContent.note(Note.new(), NoteContent.spannable(fromHtml(html), highlightColor)).encode()))
            else perform(EditInput.Paste(pastedText, plain))
        } ?: return
        // Pasted addresses get their pages' titles and icons.
        for (at in placed(result, "links")) spanAt(at)?.takeIf { (it.obj.json.str("title") ?: "").isEmpty() }?.let(onPasteURL)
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
        if (pressBox(event)) return true
        // Nor does it see a tap on a done item's ✕.
        doneItemAt(event.x, event.y)?.let {
            if (event.action == MotionEvent.ACTION_UP && event.eventTime - downAt < 400) doneOf?.deleteDone(it)
            return true
        }
        if (event.action == MotionEvent.ACTION_UP && event.eventTime - downAt < 400) {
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
        canvas.clipRect(0, shownTop, width, shownTop + shownHeight)
        canvas.save()
        canvas.clipRect(0, maxOf(shownTop, scrollY + extendedPaddingTop), width, minOf(shownTop + shownHeight, scrollY + height - extendedPaddingBottom))
        if (remoteCursors.isNotEmpty()) drawRemoteCursors(canvas, l)
        val paint = android.graphics.Paint(android.graphics.Paint.ANTI_ALIAS_FLAG).apply {
            color = renderer.colors.muted; style = android.graphics.Paint.Style.STROKE; strokeWidth = density * 2
            strokeCap = android.graphics.Paint.Cap.ROUND; strokeJoin = android.graphics.Paint.Join.ROUND
        }
        fun chevron(start: Int, dy: Float = 0f) {
            val cx = totalPaddingLeft - density * 12
            val cy = totalPaddingTop + l.getLineBaseline(l.getLineForOffset(start)) - textSize * 0.35f + dy
            drawChevron(canvas, cx, cy, density, start in renderer.collapsed, paint)
        }
        // Only those on screen: a long note has hundreds.
        val from = l.getLineStart(l.getLineForVertical(maxOf(0, shownTop - totalPaddingTop)))
        val to = l.getLineEnd(l.getLineForVertical(shownTop + shownHeight - totalPaddingTop))
        for (start in renderer.foldable) {
            if (start < from || start > to || renderer.folded.any { start >= it.location && start < it.end }) continue
            chevron(start)
        }
        doneOf?.let { view -> for (line in 0 until l.lineCount) {
            val start = l.getLineStart(line)
            if (NoteContent.lineStart(text!!, start) != start || !view.canDelete(start)) continue
            val (cx, cy) = width - totalPaddingRight / 2f to totalPaddingTop + l.getLineTop(line) + textSize * 0.65f
            val d = density * 4
            canvas.drawLine(cx - d, cy - d, cx + d, cy + d, paint); canvas.drawLine(cx - d, cy + d, cx + d, cy - d, paint)
        } }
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

    /** The note scrolls in Android's own ScrollView ([NoteScroller]), which drags, flings and keeps the caret in view,
     * the editor as tall as its text. On its own (in tests), the editor scrolls itself. */
    private val host get() = (page?.parent ?: parent) as? android.widget.ScrollView
    /** The top of what's on screen, in the editor's coordinates. */
    val shownTop get() = host?.scrollY ?: scrollY
    private val shownHeight get() = host?.height ?: height
    /** Scrolls the note so `y` (the editor's coordinates) is at the top of the screen. */
    private fun scrollNoteTo(y: Int) { host?.scrollTo(0, y) ?: scrollTo(0, y) }

    /** Never sideways: the text wraps, so anything wider than the note (a long chip) is cut off rather than slid to.
     * In a ScrollView, never itself: the ScrollView scrolls it. */
    override fun scrollTo(x: Int, y: Int) = super.scrollTo(0, if (host != null) 0 else y)

    // MARK: Resizing images

    /** An image beside the caret, with where it's drawn on screen (view coordinates, less scrolling). */
    private fun imageNearCaret(): Pair<ObjectSpan, android.graphics.RectF>? {
        val e = text ?: return null
        val l = layout ?: return null
        if (readOnly || selectionStart != selectionEnd) return null
        for (i in listOf(selectionStart, selectionStart - 1)) {
            if (i < 0 || i >= e.length || e[i] != '\uFFFC') continue
            val span = e.getSpans(i, i + 1, ObjectSpan::class.java).firstOrNull()?.takeIf { it.obj is Obj.Image } ?: continue
            val r = renderer.imageRect(span.obj.json, renderer.blockWidth(span.inset))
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
                resizeWidth = width.coerceIn(density * 48, renderer.blockWidth(span.inset).toFloat())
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
                    val full = renderer.blockWidth(span.inset).toFloat()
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
     */
    fun stickyHeadingsNow(): List<Sticky> {
        val e = text ?: return emptyList()
        val l = layout ?: return emptyList()
        if (!stickyHeadings || e.isEmpty()) return emptyList()
        val s = lines()
        val code = codeTest()
        val folded = renderer.folded
        fun level(p: Span) = if (p.length <= 0 || code(p.location)) 0 else HeadingParser.level(s, LineParser.parse(s, p))
        val pad = totalPaddingTop.toFloat()
        val top = shownTop.toFloat()
        fun lineTop(i: Int) = l.getLineTop(l.getLineForOffset(i)) + pad
        fun lineBottom(i: Int) = l.getLineBottom(l.getLineForOffset(i)) + pad
        val first = paragraphRange(s, l.getLineStart(l.getLineForVertical(maxOf(0, shownTop - totalPaddingTop))))

        // The headings the top line is inside, from the outermost.
        val ancestors = ArrayList<Span>()
        var min = HeadingParser.MAX_LEVEL + 1
        for ((start, lv) in headings().asReversed()) {
            if (start > first.location || lv >= min) continue
            ancestors.add(0, paragraphRange(s, start)); min = lv
            if (min == 1) break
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
        val fromTop = h.top - shownTop
        toggleFold(h.start)
        val l = layout ?: return
        scrollNoteTo(maxOf(0, (l.getLineTop(l.getLineForOffset(h.start)) + totalPaddingTop - fromTop).toInt()))
        invalidate()
    }

    /** The paragraph whose chevron is under a point in the left margin, if it can be collapsed. */
    private fun foldAt(x: Float, y: Float): Int? {
        if (x > totalPaddingLeft + density * 8) return null
        val e = text ?: return null
        val l = layout ?: return null
        val line = l.getLineForVertical((y - totalPaddingTop + scrollY).toInt())
        val start = paragraphRange(e, l.getLineStart(line)).location
        // A checkbox starts where the margin ends, and is its own to tap.
        if (x > totalPaddingLeft && LineParser.parse(e, paragraphRange(e, start)).marker?.isCheckbox == true) return null
        return start.takeIf { it in renderer.foldable && l.getLineForOffset(it) == line }
    }

    /** The checklist item whose box is nearest a point, by where its line starts, if it's near enough to be meant. A
     * finger is bigger than a line, so the point can be on the line above or below, but not on that line's own text. */
    internal fun boxAt(x: Float, y: Float): Int? {
        val e = text ?: return null
        val l = layout ?: return null
        val at = y + scrollY
        if ((doneOf?.note ?: this).readOnly || stuck.lastOrNull()?.let { at < it.top + it.height } == true) return null
        val (tx, ty) = x - totalPaddingLeft to at - totalPaddingTop
        fun marker(start: Int) = e.getSpans(start, start, LineMarker::class.java).firstOrNull { e.getSpanStart(it) == start }
        val touched = l.getLineForVertical(ty.toInt())
        val own = NoteContent.lineStart(e, l.getLineStart(touched))
        val reach = density * 24
        var best: Int? = null
        var nearest = Float.MAX_VALUE
        for (line in l.getLineForVertical((ty - reach).toInt())..l.getLineForVertical((ty + reach).toInt())) {
            val start = l.getLineStart(line)
            // (A line in a collapsed section has no height.)
            if (NoteContent.lineStart(e, start) != start || l.getLineBottom(line) == l.getLineTop(line)) continue
            if (LineParser.parse(e, paragraphRange(e, start)).marker?.isCheckbox != true) continue
            val left = (marker(start) ?: continue).indent
            // Level with the line's middle, or with an image's top.
            val dy = ty - l.getLineTop(line) - minOf(l.getLineBottom(line) - l.getLineTop(line), lineHeight) / 2f
            if (Math.abs(dy) > reach || tx < left - reach || tx > left + density * 39) continue
            if (line != touched && tx >= (marker(own)?.indent?.takeIf { own != start }?.toFloat() ?: l.getPrimaryHorizontal(l.getLineStart(touched)))
                && LineParser.parse(e, paragraphRange(e, own)).marker?.isCheckbox != true) continue
            val far = Math.hypot((tx - left - density * 11).toDouble(), dy.toDouble()).toFloat()
            if (far < nearest) { nearest = far; best = start }
        }
        return best
    }

    /** The box a finger went down on, and where. The text sees none of that touch, so the caret, the selection, the focus
     * and the keyboard stay as they are. */
    private var pressedBox: Int? = null
    private var pressedAt = android.graphics.PointF()

    private fun pressBox(event: MotionEvent): Boolean {
        if (event.actionMasked == MotionEvent.ACTION_DOWN) { pressedBox = boxAt(event.x, event.y); pressedAt.set(event.x, event.y) }
        val start = pressedBox ?: return false
        if (event.actionMasked == MotionEvent.ACTION_UP && Math.hypot((event.x - pressedAt.x).toDouble(), (event.y - pressedAt.y).toDouble()) < density * 24)
            doneOf?.toggleDone(start) ?: toggleChecked(start)
        if (event.actionMasked == MotionEvent.ACTION_UP || event.actionMasked == MotionEvent.ACTION_CANCEL) pressedBox = null
        return true
    }

    /** The item of a checklist widget's Done whose ✕ is under a point, by where its line starts. */
    private fun doneItemAt(x: Float, y: Float): Int? {
        val view = doneOf ?: return null
        val l = layout ?: return null
        if (x < width - totalPaddingRight) return null
        val line = l.getLineForVertical((y - totalPaddingTop).toInt())
        val start = l.getLineStart(line)
        return start.takeIf { NoteContent.lineStart(text!!, it) == it && view.canDelete(it) }
    }

    /** Checks or unchecks the checklist item on the line starting at `start`, as tapping its box does. */
    internal fun toggleChecked(start: Int) { perform(EditInput.ToggleChecked(false, start.toUInt())) }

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
        /** A fold's chevron, around `cx`, `cy`. */
        fun drawChevron(canvas: android.graphics.Canvas, cx: Float, cy: Float, density: Float, collapsed: Boolean, paint: android.graphics.Paint) {
            val d = density * 3.5f
            val path = android.graphics.Path()
            if (collapsed) { path.moveTo(cx - d / 2, cy - d); path.lineTo(cx + d / 2, cy); path.lineTo(cx - d / 2, cy + d) }
            else { path.moveTo(cx - d, cy - d / 2); path.lineTo(cx, cy + d / 2); path.lineTo(cx + d, cy - d / 2) }
            canvas.drawPath(path, paint)
        }

        /** The longest note a debug build checks against the core after every edit ([verifyCore], [checkCore]). */
        private const val VERIFIED = 4_000

        /** The straight openers whose pairs close themselves, when that's on. */
        private val PAIRS = listOf("(", "[", "{", "\"", "'", "`")

        /** The key of a copied note fragment in a clip's extras. */
        const val FRAGMENT = "app.gobynotes.fragment"

        /** The address if `text` is nothing but one web address. */
        fun webURL(text: String): String? = text.trim().takeIf { Regex("""(?i)https?://\S+""").matches(it) }
    }
}
