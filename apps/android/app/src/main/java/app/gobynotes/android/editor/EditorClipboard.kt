package app.gobynotes.android.editor

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.graphics.Typeface
import android.os.PersistableBundle
import android.text.Html
import android.text.SpannableStringBuilder
import android.text.style.StrikethroughSpan
import android.text.style.StyleSpan
import app.gobynotes.android.Library
import app.gobynotes.android.format.LineParser
import app.gobynotes.android.format.Markdown
import app.gobynotes.android.format.Note
import app.gobynotes.android.format.NoteHtml
import app.gobynotes.android.format.Obj
import app.gobynotes.android.format.Paste
import app.gobynotes.android.format.Span
import app.gobynotes.android.format.Styled
import app.gobynotes.android.format.json
import app.gobynotes.android.format.obj
import app.gobynotes.android.format.paragraphRange
import app.gobynotes.android.format.paragraphs
import app.gobynotes.android.format.str
import app.gobynotes.android.format.with
import kotlinx.serialization.json.JsonObject
import uniffi.goby_core.EditInput
import uniffi.goby_core.FirstLine
import uniffi.goby_core.OpenNote
import uniffi.goby_core.PastePiece
import uniffi.goby_core.WidgetInput

// Copying, pasting, and the `:paste` widgets that write down what's copied elsewhere.

/** The key of a copied note fragment in a clip's extras. */
private const val FRAGMENT = "app.gobynotes.fragment"

/**
 * Puts the selection on the clipboard: Markdown for other apps' plain text, HTML for their rich text, and the
 * note fragment itself (in the clip's extras) so a paste into Goby gets everything back.
 */
internal fun NoteEditText.copyToClipboard(start: Int, end: Int) {
    val e = text ?: return
    val piece = SpannableStringBuilder(e, start, end)
    // The first line keeps its style when it's copied from the start of its text.
    if (start > LineParser.parse(e, paragraphRange(e, start)).contentStart) NoteContent.setStyle(piece, 0, null)
    val fragment = NoteContent.note(Note.new(), piece)
    var markdown = Markdown(stampFormat).export(fragment)
    if (markdown.endsWith("\n") && !e.substring(start, end).endsWith("\n")) markdown = markdown.dropLast(1)
    val clip = ClipData.newHtmlText("Note", markdown, NoteHtml.of(fragment, Markdown(stampFormat)))
    clip.description.extras = PersistableBundle().apply { putString(FRAGMENT, fragment.encode()) }
    (context.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager).setPrimaryClip(clip)
}

/** Pastes what's on the clipboard, as the core makes it: Goby's own copy as it was, other apps' rich text with
 * its formatting, plain text with its Markdown made structure (or as it is, with `plain`), and images. */
internal fun NoteEditText.pasteClip(clip: ClipData, plain: Boolean) {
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
    val spanned = Html.fromHtml(html, Html.FROM_HTML_MODE_COMPACT)
    val raw = spanned.toString()
    val s = Styled(raw)
    for (span in spanned.getSpans(0, spanned.length, Any::class.java)) {
        val a = spanned.getSpanStart(span); val b = spanned.getSpanEnd(span)
        when {
            span is StyleSpan && span.style and Typeface.BOLD != 0 -> s.update(Span(a, b - a)) { it.copy(bold = true) }
            span is StyleSpan && span.style and Typeface.ITALIC != 0 -> s.update(Span(a, b - a)) { it.copy(italic = true) }
            span is StrikethroughSpan -> s.update(Span(a, b - a)) { it.copy(strike = true) }
        }
    }
    // Line breaks made plain (keeping each character's formatting), and trailing blank lines from paragraphs dropped.
    for (i in s.length - 1 downTo 0) if (s.chars[i] in "\r\u2028\u2029\uFFFC\u0000") s.replace(i, 1, if (s.chars[i] == '\uFFFC' || s.chars[i] == '\u0000') "" else "\n", s.attrs[i])
    while (s.length > 0 && s.chars[s.length - 1] == '\n') s.replace(s.length - 1, 1, "")
    return s
}

/**
 * Writes what's been copied since the last look into every `:paste` in the note, as the Mac's checkClipboard
 * does: each inserts a line or overwrites the next one, and moves on past it. One undoable step.
 */
internal fun NoteEditText.checkClipboard() {
    if (readOnly) return
    val pasteWidgets = pasteWidgets()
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
internal fun NoteEditText.writeCopied(raw: String, pasteWidgets: List<ObjectSpan> = pasteWidgets()) {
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

internal fun NoteEditText.pasteWidgets(): List<ObjectSpan> = text?.let { e -> e.getSpans(0, e.length, ObjectSpan::class.java).filter { (it.obj as? Obj.Widget)?.json?.str("kind") == "paste" } }.orEmpty()

/** Writes `entry` where the `:paste` on `span` points, as the core places it (`OpenNote.pasteEdit`), carrying the widget along. */
internal fun NoteEditText.pasteEntry(entry: Styled, span: ObjectSpan) {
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

internal fun NoteEditText.switchToInsert(span: ObjectSpan) {
    val json = span.obj.json
    span.obj = Obj.Widget(json.with("paste" to JsonObject((json.obj("paste") ?: JsonObject(emptyMap())) + ("overwrite" to json(false)) - "backAndForth" - "crossed")))
}

/** Whether the character at `i` is a widget or a table, which keep to lines of their own. */
internal fun NoteEditText.isLineBlock(i: Int): Boolean {
    val e = text ?: return false
    if (i < 0 || i >= e.length || e[i] != '\uFFFC') return false
    val o = e.getSpans(i, i + 1, ObjectSpan::class.java).firstOrNull()?.obj ?: return false
    return o is Obj.Table || (o is Obj.Widget && o.json.str("kind") != "numlist")
}
