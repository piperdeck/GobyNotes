package app.gobynotes.android.editor

import android.content.Context
import android.graphics.Canvas
import android.graphics.Paint
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup
import app.gobynotes.android.format.Obj
import app.gobynotes.android.format.bool
import app.gobynotes.android.format.str
import uniffi.goby_core.DoneInfo
import uniffi.goby_core.DoneRow
import uniffi.goby_core.EditInput
import uniffi.goby_core.EditResult
import uniffi.goby_core.LineInfo
import uniffi.goby_core.ListEdit
import uniffi.goby_core.NoteEditor
import uniffi.goby_core.RecordedEdit
import uniffi.goby_core.TextSpan

/** Whether an object is a checklist widget (specs/features/checklist-widget.md). */
val Obj.isChecklist get() = this is Obj.Widget && json.str("kind") == "checklist"

/**
 * What the note's ScrollView scrolls: the note's editor, and each checklist widget's view laid over its character, whose
 * line is as tall as the view ([ObjectSpan.height]).
 */
class NotePage(context: Context, val editor: NoteEditText) : ViewGroup(context) {
    init {
        addView(editor)
        editor.checklists.values.forEach(::addView)
    }

    override fun onMeasure(widthSpec: Int, heightSpec: Int) {
        editor.fitChecklists()
        editor.measure(widthSpec, heightSpec)
        setMeasuredDimension(editor.measuredWidth, editor.measuredHeight)
    }

    override fun onLayout(changed: Boolean, l: Int, t: Int, r: Int, b: Int) {
        editor.layout(0, 0, r - l, b - t)
        // Its width is known only now.
        if (editor.fitChecklists()) post(::requestLayout)
        place()
    }

    /** Puts each widget's view over its line. */
    fun place() {
        val layout = editor.layout ?: return
        for ((span, view) in editor.checklists) {
            val at = editor.text?.getSpanStart(span) ?: -1
            if (at < 0) continue
            val isFolded = editor.renderer.folded.any { at >= it.location && at < it.end }
            view.visibility = if (isFolded) INVISIBLE else VISIBLE
            val x = editor.totalPaddingLeft + layout.getPrimaryHorizontal(at).toInt()
            val y = editor.totalPaddingTop + layout.getLineTop(layout.getLineForOffset(at))
            if (view.left != x || view.top != y || view.width != view.measuredWidth || view.height != view.measuredHeight || view.isLayoutRequested)
                view.layout(x, y, x + view.measuredWidth, y + view.measuredHeight)
        }
    }

    /** Where the headings stuck to the top end: what's under them doesn't show or take touches. */
    val stuckBottom get() = editor.stuck.lastOrNull()?.let { it.top + it.height } ?: 0f

    override fun drawChild(canvas: Canvas, child: View, drawingTime: Long): Boolean {
        if (child === editor || stuckBottom <= child.top) return super.drawChild(canvas, child, drawingTime)
        canvas.save()
        canvas.clipRect(0f, stuckBottom, width.toFloat(), height.toFloat())
        return super.drawChild(canvas, child, drawingTime).also { canvas.restore() }
    }
}

/**
 * A checklist widget, as the Mac's `ChecklistView`: its list is a [NoteEditText] of its own on the core's editor for the
 * list, whose edits are made in the note (`inputAtChecklist`), so undo is the note's. What's Done is worked out by the
 * core, and shown in another that can't be typed in, under a header that folds it.
 */
class ChecklistView(val span: ObjectSpan, val note: NoteEditText, editor: NoteEditor) : ViewGroup(note.context) {
    private val density = resources.displayMetrics.density
    private fun dp(v: Int) = (density * v).toInt()

    val list = NoteEditText(context)
    val done = NoteEditText(context)
    private val header = DoneHeader()
    private val options = DotsButton("Checklist options") { note.onChecklistOptions(this) }

    /** What the list shows of the widget, and where its editor thinks that is. */
    private var shown: Obj? = null
    private var editorAt = -1
    /** The list's own edit is going into the note: its text has it already. */
    private var isOwnEdit = false
    /** The list's text isn't what its editor holds (an edit there put it all somewhere else). */
    private var isStale = false
    private var doneInfo: DoneInfo? = null
    /** What each line of `done` is. */
    val rows: List<DoneRow> get() = doneInfo?.rows ?: emptyList()

    /** Where the widget is in the note. */
    val at get() = note.text?.getSpanStart(span) ?: -1
    /** Whether its Done is folded away, as the widget's line is (for this person). */
    var isFolded = true
        private set
    /** Whether checked items go in a Done section, for everyone with the note. */
    val hasDoneSection get() = span.obj.json.bool("doneSection") != false

    init {
        setWillNotDraw(false)
        // A tap inside the border, beside the text, is the list's rather than the note's under it.
        setOnClickListener { focus(listOf(TextSpan(list.lastPlace.toUInt(), 0u))) }
        for (view in listOf(list, done)) {
            view.setPadding(0, 0, 0, 0)
            view.stickyHeadings = false
            view.renderer.folds = false
            addView(view)
        }
        // Room for each item's ✕.
        done.setPadding(0, 0, dp(40), 0)
        addView(header)
        addView(options)
        list.checklist = this
        done.doneOf = this
        // Taller than the screen, a list would be scrolled to its top or bottom as it's chosen.
        list.revealOnFocusHint = false
        done.revealOnFocusHint = false
        list.loadList(editor)
        editorAt = at
        shown = span.obj
        list.forwardTo(note)
        done.forwardTo(note)
        takeStyle()
        update()
    }

    // MARK: Following the note

    /** Shows the widget as the note now has it. */
    fun update() {
        val at = at
        if (at < 0) return
        if (isOwnEdit) shown = span.obj
        else if (shown !== span.obj || isStale) refresh()
        val e = note.text ?: return
        isFolded = e.getSpans(at, at, PlaceMark::class.java).any { it.key == "collapsed" && e.getSpanStart(it) == NoteContent.lineStart(e, at) }
        val info = note.editor?.doneRows(at.toUInt())?.takeIf { it.rows.isNotEmpty() }
        val isShown = info != null && !isFolded
        if (info != null && isShown && (info != doneInfo || done.visibility != VISIBLE)) {
            done.showDone(info)
        }
        doneInfo = info
        header.count = info?.let { i -> i.rows.zip(i.whole.lines).count { (row, line) -> !row.context && line.style?.contains("\"checklist\"") == true } } ?: 0
        header.show(isFolded)
        header.visibility = if (info == null) GONE else VISIBLE
        done.visibility = if (isShown) VISIBLE else GONE
    }

    /** Has the list's editor and view as the note's widget is. */
    private fun refresh() {
        val ed = list.editor ?: return
        val selection = list.selection()
        val result = note.editor?.refreshChecklist(ed, at.toUInt(), selection) ?: return
        editorAt = at
        shown = span.obj
        if (isStale) { isStale = false; list.showAll(ed.whole()) } else list.apply(result, selection)
    }

    /** What the list takes from its note: how it looks, and its settings. */
    fun takeStyle() {
        for (view in listOf(list, done)) view.takeStyle(note)
        options.visibility = if (note.readOnly) GONE else VISIBLE
        header.takeStyle()
        options.invalidate()
        invalidate()
    }

    // MARK: Editing

    /** Does `input` at `sent` in the list, giving what it did, for the list to make its part of; then [took]. */
    fun input(input: EditInput, sent: List<TextSpan>): ListEdit? {
        val ed = list.editor ?: return null
        prepare()
        return note.editor?.inputAtChecklist(ed, input, sent)
    }

    /** Gives the note an edit the list's view has made itself. */
    fun record(at: Int, old: Int, with: String, lines: List<LineInfo>, before: List<TextSpan>, after: List<TextSpan>, how: RecordedEdit) {
        val ed = list.editor ?: return
        prepare()
        val step = note.editor?.recordAtChecklist(ed, at.toUInt(), old.toUInt(), with, lines, before, after, how) ?: return
        if (step.inside) list.apply(step.list, after)
        took(step)
    }

    /** The core knows where the widget is now. */
    private fun prepare() { if (editorAt != at) refresh() }

    /** Makes in the note what an edit in the list gave it, once the list has its own part. */
    fun took(step: ListEdit) {
        if (!step.inside) {
            // Out into the note.
            isStale = true
            note.requestFocus()
            note.apply(step.edit)
            return
        }
        editorAt = step.at.toInt()
        isOwnEdit = editorAt == at
        // The note's own cursor stays where it is.
        note.apply(step.edit.copy(selection = emptyList(), cells = emptyList()))
        isOwnEdit = false
        // The widget may have split, and the caret gone on in the other part.
        note.checklistAt(step.at.toInt())?.takeIf { it !== this }?.focus(step.list.selection)
    }

    /** Puts the cursor in the list. */
    fun focus(selection: List<TextSpan>) {
        list.requestFocus()
        val s = selection.firstOrNull() ?: return
        val n = list.lastPlace
        val a = s.location.toInt().coerceIn(0, n)
        list.setSelection(a, (a + s.length.toInt()).coerceIn(a, n))
    }

    /** Goes into the list from above or below. */
    fun enter(fromAbove: Boolean) = focus(listOf(TextSpan((if (fromAbove) 0 else list.lastPlace).toUInt(), 0u)))

    // MARK: Done

    private fun act(input: EditInput) { note.perform(input) }

    fun toggleFold() {
        val at = at
        if (at < 0) return
        note.toggleFold(NoteContent.lineStart(note.text!!, at))
    }

    /** The row of the line of `done` starting at `start`. */
    private fun row(start: Int): DoneRow? = rows.getOrNull(done.text!!.substring(0, start).count { it == '\n' })

    /** Whether the line of `done` starting at `start` can be deleted: it's done, and an item. */
    fun canDelete(start: Int) = !note.readOnly && row(start)?.context == false && NoteContent.style(done.text!!, start)?.style == "checklist"

    fun toggleDone(start: Int) { row(start)?.let { act(EditInput.ToggleChecklistItem(at.toUInt(), it.line)) } }
    fun deleteDone(start: Int) { row(start)?.let { act(EditInput.DeleteChecklistItem(at.toUInt(), it.line)) } }
    fun uncheckAll() = act(EditInput.UncheckChecklistDone(at.toUInt()))
    fun deleteAll() = act(EditInput.DeleteChecklistDone(at.toUInt()))
    fun toggleDoneSection() = act(EditInput.SetChecklistDone(at.toUInt(), !hasDoneSection))

    /** Puts the items back as ordinary lines of the note. */
    fun dissolve() {
        note.requestFocus()
        act(EditInput.DissolveChecklist(at.toUInt()))
    }

    // MARK: Layout and drawing

    private val pad = dp(8)
    /** Room to the left of the text, where Done's chevron is, and to its right, where the ⋮ buttons are. */
    private val margin = dp(24)
    private val button = dp(40)

    /** Lays it out `width` wide, giving its height. */
    fun heightAt(width: Int): Int {
        measure(MeasureSpec.makeMeasureSpec(width, MeasureSpec.EXACTLY), MeasureSpec.makeMeasureSpec(0, MeasureSpec.UNSPECIFIED))
        return measuredHeight
    }

    override fun onMeasure(widthSpec: Int, heightSpec: Int) {
        val width = MeasureSpec.getSize(widthSpec)
        fun exactly(v: Int) = MeasureSpec.makeMeasureSpec(maxOf(0, v), MeasureSpec.EXACTLY)
        val any = MeasureSpec.makeMeasureSpec(0, MeasureSpec.UNSPECIFIED)
        fun text(view: NoteEditText, w: Int): Int {
            view.renderer.fixedWidth = w - view.totalPaddingLeft - view.totalPaddingRight
            view.measure(exactly(w), any)
            return view.measuredHeight
        }
        var y = pad + maxOf(text(list, width - margin - button), button)
        options.measure(exactly(button), exactly(button))
        if (header.visibility != GONE) { header.measure(exactly(width), exactly(button)); y += button }
        if (done.visibility != GONE) y += text(done, width - margin)
        setMeasuredDimension(width, y + pad)
    }

    override fun onLayout(changed: Boolean, l: Int, t: Int, r: Int, b: Int) {
        fun put(view: View, x: Int, y: Int) = view.layout(x, y, x + view.measuredWidth, y + view.measuredHeight)
        val top = pad + maxOf(0, (button - list.measuredHeight) / 2)
        put(list, margin, top)
        // Level with the first line.
        put(options, r - l - button, top + ((list.layout?.getLineBottom(0) ?: button) - button) / 2)
        var y = pad + maxOf(list.measuredHeight, button)
        if (header.visibility != GONE) { put(header, 0, y); y += button }
        if (done.visibility != GONE) put(done, margin, y)
    }

    private val outline = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.STROKE; strokeWidth = density }
    override fun onDraw(canvas: Canvas) {
        outline.color = note.renderer.colors.outline
        val half = density / 2
        canvas.drawRoundRect(half, half + density * 2, width - half, height - half - density * 2, density * 12, density * 12, outline)
    }

    /** The list, or its Done, with the box a finger is on. */
    private var pressed: NoteEditText? = null

    /** Under a stuck heading, a touch is the heading's. */
    override fun dispatchTouchEvent(event: MotionEvent): Boolean {
        if (event.actionMasked == MotionEvent.ACTION_DOWN) {
            if (event.y + top < ((parent as? NotePage)?.stuckBottom ?: 0f)) return false
            val onHeader = header.visibility != GONE && event.y >= header.top && event.y < header.bottom
            pressed = listOf(list, done).firstOrNull { !onHeader && it.visibility == VISIBLE && it.boxAt(event.x - it.left, event.y - it.top) != null }
        }
        // A box can be tapped from just outside the list it's in.
        pressed?.let { view ->
            val moved = MotionEvent.obtain(event).apply { offsetLocation(-view.left.toFloat(), -view.top.toFloat()) }
            view.onTouchEvent(moved)
            moved.recycle()
            if (event.actionMasked == MotionEvent.ACTION_UP || event.actionMasked == MotionEvent.ACTION_CANCEL) pressed = null
            return true
        }
        return super.dispatchTouchEvent(event)
    }

    private fun ink() = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = note.renderer.colors.muted }

    /** Material's more_vert, opening a sheet. */
    private inner class DotsButton(label: String, action: () -> Unit) : View(context) {
        init { contentDescription = label; setOnClickListener { action() } }
        override fun onDraw(canvas: Canvas) {
            for (k in -1..1) canvas.drawCircle(width / 2f, height / 2f + k * density * 6, density * 2, ink())
        }
    }

    /** Done's header: "Done" and how many items it holds, with a chevron, which folds it, and a menu for them all. */
    private inner class DoneHeader : ViewGroup(context) {
        var count = 0
        private var folded = true
        private val label = Paint(Paint.ANTI_ALIAS_FLAG)
        private val menu = DotsButton("Done options") { note.onDoneOptions(this@ChecklistView) }

        init {
            setWillNotDraw(false)
            addView(menu)
            setOnClickListener { toggleFold() }
        }

        fun takeStyle() {
            label.typeface = note.typeface
            label.textSize = note.textSize
            menu.visibility = if (note.readOnly) GONE else VISIBLE
            invalidate()
        }

        fun show(folded: Boolean) {
            this.folded = folded
            contentDescription = "Done, $count ${if (count == 1) "item" else "items"}, ${if (folded) "collapsed" else "expanded"}"
            invalidate()
        }

        override fun onMeasure(widthSpec: Int, heightSpec: Int) {
            val square = MeasureSpec.makeMeasureSpec(button, MeasureSpec.EXACTLY)
            menu.measure(square, square)
            setMeasuredDimension(MeasureSpec.getSize(widthSpec), MeasureSpec.getSize(heightSpec))
        }
        override fun onLayout(changed: Boolean, l: Int, t: Int, r: Int, b: Int) = menu.layout(r - l - button, 0, r - l, b - t)

        override fun onDraw(canvas: Canvas) {
            val muted = ink()
            label.color = muted.color
            val cy = height / 2f
            canvas.drawText("Done  $count", margin.toFloat() + density * 4, cy - (label.ascent() + label.descent()) / 2, label)
            muted.apply { style = Paint.Style.STROKE; strokeWidth = density * 2; strokeCap = Paint.Cap.ROUND; strokeJoin = Paint.Join.ROUND }
            NoteEditText.drawChevron(canvas, density * 14, cy, density, folded, muted)
        }
    }
}
