package app.gobynotes.android.editor

import android.annotation.SuppressLint
import android.content.ClipboardManager
import android.content.Context
import android.content.pm.ApplicationInfo
import android.graphics.Canvas
import android.graphics.PointF
import android.graphics.Rect
import android.os.SystemClock
import android.text.Editable
import android.text.InputType
import android.text.Selection
import android.text.Spannable
import android.text.SpannableStringBuilder
import android.text.Spanned
import android.text.TextUtils
import android.text.TextWatcher
import android.util.Log
import android.util.TypedValue
import android.view.Gravity
import android.view.HapticFeedbackConstants
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.inputmethod.BaseInputConnection
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputConnection
import android.view.inputmethod.InputConnectionWrapper
import android.view.inputmethod.InputMethodManager
import android.widget.EditText
import android.widget.ScrollView
import app.gobynotes.android.format.CodeParser
import app.gobynotes.android.format.LineParser
import app.gobynotes.android.format.Marker
import app.gobynotes.android.format.Note
import app.gobynotes.android.format.NumberedLists
import app.gobynotes.android.format.Obj
import app.gobynotes.android.format.Paste
import app.gobynotes.android.format.Retype
import app.gobynotes.android.format.Span
import app.gobynotes.android.format.StampFormat
import app.gobynotes.android.format.StyledLines
import app.gobynotes.android.format.commonEnds
import app.gobynotes.android.format.json
import app.gobynotes.android.format.obj
import app.gobynotes.android.format.outside
import app.gobynotes.android.format.paragraphRange
import app.gobynotes.android.format.paragraphs
import app.gobynotes.android.format.shiftedOffset
import app.gobynotes.android.format.str
import app.gobynotes.android.format.with
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.jsonObject
import uniffi.goby_core.CellCaret
import uniffi.goby_core.CompletionInfo
import uniffi.goby_core.DoneInfo
import uniffi.goby_core.EditEffect
import uniffi.goby_core.EditInput
import uniffi.goby_core.EditResult
import uniffi.goby_core.EditSettings
import uniffi.goby_core.ListRow
import uniffi.goby_core.NoteEditor
import uniffi.goby_core.NoteLibrary
import uniffi.goby_core.OpenNote
import uniffi.goby_core.RecordedEdit
import uniffi.goby_core.TableEdit
import uniffi.goby_core.TextChange
import uniffi.goby_core.TextSpan
import uniffi.goby_core.WidgetAlias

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
    internal val density = resources.displayMetrics.density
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
    internal var applying = false
    /**
     * The note as the core keeps it (core/src/open_note.rs), which answers questions about its structure from the text
     * on screen: every edit to the text goes to it as it's made ([TextWatcher.onTextChanged]), and the styles of the
     * paragraphs a change touched after it ([syncCore]).
     */
    var core = OpenNote("", emptyList())
        private set
    /** The note's editor, which decides what every edit does (made by [load]). */
    var editor: NoteEditor? = null
    /** The library whose note this shows ([load]): its editor is the library's, so each edit goes into the note's
     * documents as it's made, and changes from elsewhere come in from them ([loadFromElsewhere]). */
    var library: NoteLibrary? = null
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
    internal val page get() = parent as? NotePage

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
        if (textSize != note.textSize) setTextSize(TypedValue.COMPLEX_UNIT_PX, note.textSize)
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

    override fun onFocusChanged(focused: Boolean, direction: Int, previouslyFocusedRect: Rect?) {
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
    fun showDone(info: DoneInfo) {
        val starts = ArrayList<Int>().apply { add(0); info.whole.text.forEachIndexed { i, c -> if (c == '\n') add(i + 1) } }
        renderer.faded = starts.zip(info.rows).filter { it.second.context }.map { it.first }.toSet()
        showAll(info.whole)
    }

    /** Shows and edits what `list`, the editor of a checklist widget's list, holds. */
    fun loadList(list: NoteEditor) {
        editor = list
        showAll(list.whole())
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
        for (code in codeIn(e, 0, e.length)) for (kind in FORMATS) removeFormat(kind, code.location, code.end)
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
    private fun listCursor(): Pair<UInt?, List<CellCaret>> {
        val view = editingChecklist ?: return null to emptyList()
        return view.at.toUInt() to view.list.selection().map { CellCaret(0u, 0u, it) }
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

    var remoteCursors: List<RemoteCursor> = emptyList()
        set(value) { if (field != value) { field = value; invalidate() } }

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
    internal fun structure(): OpenNote { syncCore(); return core }

    internal fun span(t: TextSpan) = Span(t.location.toInt(), t.length.toInt())

    /** Whether the paragraph starting at a location is in a fenced code block. */
    internal fun codeTest(): (Int) -> Boolean {
        val blocks = structure().fencedBlocks().map(::span)
        return { loc -> blocks.any { loc >= it.location && loc < it.end } }
    }

    /** What folding the paragraph starting at `start` hides, or null when nothing's under it. */
    internal fun hidden(start: Int): Span? = structure().hiddenRange(start.toUInt())?.let(::span)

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

    internal val debuggable = context.applicationInfo.flags and ApplicationInfo.FLAG_DEBUGGABLE != 0
    internal fun miss(what: String) { coreMismatches += what; Log.w("Goby", "core mismatch: $what") }

    internal var lines: StyledLines? = null
    /** The text with its lines' styles, as of the last restyle. */
    internal fun lines() = lines ?: NoteContent.lines(text!!).also { lines = it }

    internal var headings: List<Pair<Int, Int>>? = null
    /** The headings shown and outside code, as where they start and their level, in order, as of the last restyle. */
    internal fun headings(): List<Pair<Int, Int>> = headings ?: run {
        val s = lines()
        val code = codeTest()
        val folded = renderer.folded
        paragraphs(s).mapNotNull { p ->
            if (p.length <= 0 || code(p.location) || folded.any { p.location >= it.location && p.location < it.end }) return@mapNotNull null
            LineParser.parse(s, p).heading.takeIf { it > 0 }?.let { p.location to it }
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
        if (debuggable) trace("core: at ${c.location} ${c.length} → ${c.text.replace("\n", "⏎")} lines ${c.lines.map { "${it.style}${if (it.folded) " folded" else ""}" }}")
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
    internal fun viewEdit(also: () -> List<Int> = { emptyList() }, change: () -> Unit) {
        val e = text ?: return
        val was = e.substring(0, coreLength(e))
        val before = selection()
        applying = true
        try { change(); NoteContent.tidyTrailer(e) } finally { applying = false }
        val now = e.substring(0, coreLength(e))
        val (a, z) = commonEnds(was, now)
        var start = a; var end = now.length - z
        for (i in also().filter { it in 0 until now.length }) { start = minOf(start, i); end = maxOf(end, i + 1) }
        recordEdit(start, end - start + (was.length - now.length), end - start, before)
    }

    /** Giving lines the checklist style, or pasting them, makes a checklist widget of them (Settings). */
    var autoChecklistWidgets = true
        set(value) { if (field != value) { field = value; updateSettings() } }

    // MARK: Typing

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
        val (a, z) = commonEnds(old, new)
        val r = Span(start + a, old.length - a - z)
        val t = new.substring(a, new.length - z)
        val now = SystemClock.uptimeMillis()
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

    /** Code blocks and inline code overlapping start..end. */
    internal fun codeIn(e: CharSequence, start: Int, end: Int): List<Span> {
        val blocks = structure().fencedBlocks().map(::span)
        if (TextUtils.indexOf(e, '`', start) < 0) return blocks.filter { it.location < maxOf(end, start + 1) && it.end > start }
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

    internal fun spanAt(i: Int): ObjectSpan? = text?.getSpans(i, i + 1, ObjectSpan::class.java)?.firstOrNull { text!!.getSpanStart(it) == i }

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
            perform(EditInput.PasteNote(Note.new().with("text" to json("\uFFFC"), "images" to JsonArray(listOf(image))).encode()))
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

    // MARK: Paste widgets

    /** Called the first time a `:paste` is added from here, to explain what Android allows. */
    var onPasteWidgetAdded: () -> Unit = {}
    /** When the newest clip this note has seen was made, so only newer copies are written. */
    internal var lastClip = -1L

    /** Notes the clip on the clipboard now as seen: what was copied before the note opened isn't written. */
    fun markClipboardSeen() {
        val cm = context.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
        lastClip = runCatching { cm.primaryClipDescription?.timestamp }.getOrNull() ?: 0L
    }

    // MARK: Hardware keyboard

    /** Ctrl shortcuts, as the Mac's ⌘ ones. */
    var onLinkShortcut: () -> Unit = {}

    override fun onKeyShortcut(keyCode: Int, event: KeyEvent) = (!readOnly && shortcut(keyCode, event)) || super.onKeyShortcut(keyCode, event)

    override fun onKeyDown(keyCode: Int, event: KeyEvent) = (!readOnly && !event.isCtrlPressed && keyDown(keyCode, event)) || super.onKeyDown(keyCode, event)

    /** Return, Backspace and other keys a keyboard app sends are done at once, as the text it commits is: Android queues
     * them, so a letter typed right after a Return went in before it. One the note doesn't take goes Android's way. */
    override fun onCreateInputConnection(outAttrs: EditorInfo): InputConnection? {
        val connection = super.onCreateInputConnection(outAttrs) ?: return null
        return object : InputConnectionWrapper(connection, false) {
            override fun sendKeyEvent(event: KeyEvent) = dispatchKeyEvent(event) || super.sendKeyEvent(event)
        }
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
            copyToClipboard(start, end)
            if (id == android.R.id.cut && !readOnly) perform(EditInput.DeleteSelection)
            return true
        }
        if (id != android.R.id.paste && id != android.R.id.pasteAsPlainText) return super.onTextContextMenuItem(id)
        if (readOnly) return true
        val clip = (context.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager).primaryClip ?: return true
        pasteClip(clip, plain = id == android.R.id.pasteAsPlainText)
        return true
    }

    /** Set by the editor screen to fetch a pasted link's title and icon. */
    var onPasteURL: (ObjectSpan) -> Unit = {}

    override fun onDraw(canvas: Canvas) {
        super.onDraw(canvas)
        drawOver(canvas)
    }

    // MARK: Taps

    internal val images = ImageResizer(this)
    private var lastTouchX = 0f
    private var lastTouchY = 0f
    private var downAt = 0L

    override fun onTouchEvent(event: MotionEvent): Boolean {
        lastTouchX = event.x; lastTouchY = event.y
        if (images.touch(event)) return true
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

    // MARK: Tracing

    /** Debug builds: each edit, change from elsewhere and save, in the log (`adb logcat -s GobyEdit`), for finding what
     * goes wrong while typing in a note open elsewhere too. */
    fun trace(what: String) { if (debuggable) Log.d("GobyEdit", what) }
    internal fun composing(s: CharSequence): String {
        val t = s as? Spannable ?: return "-"
        val a = BaseInputConnection.getComposingSpanStart(t)
        return if (a < 0) "none" else "$a-${BaseInputConnection.getComposingSpanEnd(t)}"
    }

    // MARK: Scrolling

    /** The note scrolls in Android's own ScrollView ([NoteScroller]), which drags, flings and keeps the caret in view,
     * the editor as tall as its text. On its own (in tests), the editor scrolls itself. */
    private val host get() = (page?.parent ?: parent) as? ScrollView
    /** The top of what's on screen, in the editor's coordinates. */
    val shownTop get() = host?.scrollY ?: scrollY
    internal val shownHeight get() = host?.height ?: height
    /** Scrolls the note so `y` (the editor's coordinates) is at the top of the screen. */
    internal fun scrollNoteTo(y: Int) { host?.scrollTo(0, y) ?: scrollTo(0, y) }

    /** Never sideways: the text wraps, so anything wider than the note (a long chip) is cut off rather than slid to.
     * In a ScrollView, never itself: the ScrollView scrolls it. */
    override fun scrollTo(x: Int, y: Int) = super.scrollTo(0, if (host != null) 0 else y)

    // MARK: Sticky headings

    /** Whether headings stick to the top as the note scrolls (Settings). */
    var stickyHeadings = true
        set(v) { field = v; invalidate() }
    /** The note's color, drawn behind a stuck heading so the text scrolling under it doesn't show through. */
    var stickyBackground = 0xFFFFFFFF.toInt()

    /** The headings stuck at the last draw. */
    var stuck: List<StickyHeading> = emptyList()
        internal set

    /** The box a finger went down on, and where. The text sees none of that touch, so the caret, the selection, the focus
     * and the keyboard stay as they are. */
    private var pressedBox: Int? = null
    private var pressedAt = PointF()

    private fun pressBox(event: MotionEvent): Boolean {
        if (event.actionMasked == MotionEvent.ACTION_DOWN) { pressedBox = boxAt(event.x, event.y); pressedAt.set(event.x, event.y) }
        val start = pressedBox ?: return false
        if (event.actionMasked == MotionEvent.ACTION_UP && Math.hypot((event.x - pressedAt.x).toDouble(), (event.y - pressedAt.y).toDouble()) < density * 24)
            doneOf?.toggleDone(start) ?: toggleChecked(start)
        if (event.actionMasked == MotionEvent.ACTION_UP || event.actionMasked == MotionEvent.ACTION_CANCEL) pressedBox = null
        return true
    }

    /** Checks or unchecks the checklist item on the line starting at `start`, as tapping its box does. */
    internal fun toggleChecked(start: Int) { perform(EditInput.ToggleChecked(false, start.toUInt())) }

    companion object {

        /** The straight openers whose pairs close themselves, when that's on. */
        private val PAIRS = listOf("(", "[", "{", "\"", "'", "`")

    }
}
