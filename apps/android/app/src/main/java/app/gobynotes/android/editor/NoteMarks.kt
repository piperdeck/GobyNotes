package app.gobynotes.android.editor

import android.graphics.Typeface
import android.text.style.BackgroundColorSpan
import android.text.style.StrikethroughSpan
import android.text.style.StyleSpan
import app.gobynotes.android.format.Note
import app.gobynotes.android.format.StoredStyle
import app.gobynotes.android.format.str
import kotlinx.serialization.json.JsonObject

// The note's own data in the editor's text, as spans. Everything else the editor adds is
// display-only (see Styler) and never saved.

/** User formatting: saved as `bold`, `italic`, `strikethrough` and `highlights`. */
class BoldMark : StyleSpan(Typeface.BOLD)
class ItalicMark : StyleSpan(Typeface.ITALIC)
class StrikeMark : StrikethroughSpan()
class HighlightMark(val color: String, argb: Int) : BackgroundColorSpan(argb)

/** A line start that the note records (an anchor or a folded line). */
class PlaceMark(val key: String, val json: JsonObject)

/**
 * A line's style, when it isn't body text: its `styles` entry without `line` (format/NoteFormat.md, "Lines"), so keys this
 * version doesn't know are kept. Set over the whole line, its line break included, and read from where the line starts.
 */
class LineStyleMark(val json: JsonObject) {
    val stored: StoredStyle get() = Note.storedStyle(json)
    val style: String? get() = json.str("style")
}
