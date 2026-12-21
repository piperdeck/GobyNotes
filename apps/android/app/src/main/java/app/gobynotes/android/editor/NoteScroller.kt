package app.gobynotes.android.editor

import android.content.Context
import android.view.ViewGroup
import android.widget.ScrollView

/**
 * The note's scrolling, Android's own: dragging, flinging, catching a fling and dragging on, and the caret kept in
 * view as it moves. The editor is its one child, as tall as its text, with room past the last line.
 */
class NoteScroller(context: Context, val editor: NoteEditText) : ScrollView(context) {
    init {
        isFillViewport = true
        // Room past the end (features/editing.md).
        setPadding(0, 0, 0, (resources.displayMetrics.density * 48).toInt())
        clipToPadding = false
        addView(editor, ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        // Stuck headings are drawn at the top of what's shown.
        setOnScrollChangeListener { _, _, _, _, _ -> editor.invalidate() }
    }

    /** Shorter (the keyboard opening): a caret that was in view and is now under the keyboard is scrolled back into
     * view, just far enough. A caret that was scrolled away stays where it is. */
    override fun onSizeChanged(w: Int, h: Int, oldw: Int, oldh: Int) {
        super.onSizeChanged(w, h, oldw, oldh)
        val l = editor.layout ?: return
        val at = editor.selectionEnd
        if (h >= oldh || !editor.hasFocus() || at < 0) return
        val bottom = l.getLineBottom(l.getLineForOffset(at)) + editor.totalPaddingTop
        if (bottom in (scrollY + h + 1)..(scrollY + oldh)) editor.bringPointIntoView(at)
    }
}
