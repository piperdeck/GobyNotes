package app.gobynotes.android.editor

import android.content.Context
import android.graphics.Rect
import android.view.ViewGroup
import android.widget.ScrollView

/**
 * The note's scrolling, Android's own: dragging, flinging, catching a fling and dragging on, and the caret kept in
 * view as it moves. The editor is in its one child ([NotePage]), as tall as its text, with room past the last line.
 */
class NoteScroller(context: Context, val editor: NoteEditText) : ScrollView(context) {
    private val page = NotePage(context, editor)

    init {
        isFillViewport = true
        // Room past the end (features/editing.md).
        setPadding(0, 0, 0, (resources.displayMetrics.density * 48).toInt())
        clipToPadding = false
        addView(page, ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        // Stuck headings are drawn at the top of what's shown.
        setOnScrollChangeListener { _, _, _, _, _ -> editor.invalidate(); page.invalidate() }
    }

    /** Shorter (the keyboard opening): a caret that was in view and is now under the keyboard is scrolled back into
     * view, just far enough. A caret that was scrolled away stays where it is. */
    override fun onSizeChanged(w: Int, h: Int, oldw: Int, oldh: Int) {
        // Android's would scroll a list taller than the screen to its top.
        val was = scrollY
        super.onSizeChanged(w, h, oldw, oldh)
        scrollTo(0, was)
        val typing = editor.editingChecklist?.list ?: editor.takeIf { it.isFocused } ?: return
        val l = typing.layout ?: return
        val at = typing.selectionEnd
        if (h >= oldh || at < 0) return
        val caret = Rect(0, 0, 1, l.getLineBottom(l.getLineForOffset(at)) + typing.totalPaddingTop)
        page.offsetDescendantRectToMyCoords(typing, caret)
        if (caret.bottom in (scrollY + h + 1)..(scrollY + oldh)) typing.bringPointIntoView(at)
    }
}
