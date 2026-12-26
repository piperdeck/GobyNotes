package app.gobynotes.android.editor

import android.view.KeyEvent
import app.gobynotes.android.format.Marker
import app.gobynotes.android.format.Obj
import app.gobynotes.android.format.obj
import uniffi.goby_core.EditInput

// A hardware keyboard's keys.

/** Does what a Ctrl shortcut does; false when it isn't one of the note's. */
internal fun NoteEditText.shortcut(keyCode: Int, event: KeyEvent): Boolean {
    val shift = event.isShiftPressed
    val alt = event.isAltPressed
    when {
        keyCode == KeyEvent.KEYCODE_Z -> if (shift) redo() else undo()
        keyCode == KeyEvent.KEYCODE_Y && !shift -> redo()
        keyCode == KeyEvent.KEYCODE_B && !shift -> toggle("bold")
        keyCode == KeyEvent.KEYCODE_I && !shift -> toggle("italic")
        keyCode == KeyEvent.KEYCODE_X && shift -> toggle("strike")
        keyCode == KeyEvent.KEYCODE_H && shift -> toggle("highlight")
        keyCode == KeyEvent.KEYCODE_C && alt -> toggleCode()
        keyCode == KeyEvent.KEYCODE_BACKSLASH -> clearFormatting()
        keyCode == KeyEvent.KEYCODE_K -> onLinkShortcut()
        alt && keyCode in listOf(KeyEvent.KEYCODE_0, KeyEvent.KEYCODE_1, KeyEvent.KEYCODE_2, KeyEvent.KEYCODE_3) ->
            setHeading(keyCode - KeyEvent.KEYCODE_0)
        shift && keyCode == KeyEvent.KEYCODE_7 -> toggleMarker(Marker.BULLET)
        shift && keyCode == KeyEvent.KEYCODE_L -> toggleMarker(Marker.UNCHECKED)
        keyCode == KeyEvent.KEYCODE_APOSTROPHE -> toggleMarker(Marker.QUOTE)
        keyCode == KeyEvent.KEYCODE_RIGHT_BRACKET -> indent(1)
        keyCode == KeyEvent.KEYCODE_LEFT_BRACKET -> indent(-1)
        keyCode == KeyEvent.KEYCODE_DEL -> perform(EditInput.DeleteWordBackward)
        keyCode == KeyEvent.KEYCODE_FORWARD_DEL -> perform(EditInput.DeleteWordForward)
        else -> return false
    }
    return true
}

/** Does what Tab, Alt and the arrows do in a note, without Ctrl; false when the key is Android's to handle. */
internal fun NoteEditText.keyDown(keyCode: Int, event: KeyEvent): Boolean {
    when {
        keyCode == KeyEvent.KEYCODE_TAB && !event.isAltPressed -> { perform(if (event.isShiftPressed) EditInput.Backtab else EditInput.Tab); return true }
        // Out of a checklist widget, past its first line or its last.
        checklist != null && !event.isShiftPressed && !event.isAltPressed && selectionStart == selectionEnd && when (keyCode) {
            KeyEvent.KEYCODE_DPAD_UP -> caretIsAt(top = true)
            KeyEvent.KEYCODE_DPAD_DOWN -> caretIsAt(top = false)
            KeyEvent.KEYCODE_DPAD_LEFT -> selectionStart == 0
            KeyEvent.KEYCODE_DPAD_RIGHT -> selectionStart >= lastPlace
            else -> false
        } -> { leaveChecklist(below = keyCode == KeyEvent.KEYCODE_DPAD_DOWN || keyCode == KeyEvent.KEYCODE_DPAD_RIGHT); return true }
        event.isAltPressed && keyCode == KeyEvent.KEYCODE_DPAD_UP -> { moveLines(up = true); return true }
        event.isAltPressed && keyCode == KeyEvent.KEYCODE_DPAD_DOWN -> { moveLines(up = false); return true }
    }
    return false
}

/** Goes out of the list, to the line after the widget (at its start) or the one before (at its end). Where there's no
 * text there, an empty line is made; another checklist widget is gone into instead (as the Mac's `leaveBlock`). */
internal fun NoteEditText.leaveChecklist(below: Boolean) {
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
internal fun NoteEditText.caretIsAt(top: Boolean): Boolean {
    val l = layout ?: return false
    val line = l.getLineForOffset(selectionStart)
    return if (top) line == 0 else line == l.getLineForOffset(lastPlace)
}
