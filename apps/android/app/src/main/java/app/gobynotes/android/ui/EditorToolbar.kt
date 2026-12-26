package app.gobynotes.android.ui

import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.FormatIndentDecrease
import androidx.compose.material.icons.automirrored.filled.FormatIndentIncrease
import androidx.compose.material.icons.automirrored.filled.FormatListBulleted
import androidx.compose.material.icons.filled.BorderColor
import androidx.compose.material.icons.filled.Checklist
import androidx.compose.material.icons.filled.Code
import androidx.compose.material.icons.filled.FormatBold
import androidx.compose.material.icons.filled.FormatItalic
import androidx.compose.material.icons.filled.FormatQuote
import androidx.compose.material.icons.filled.Link
import androidx.compose.material.icons.filled.Title
import androidx.compose.material.icons.outlined.Image
import androidx.compose.material3.AssistChip
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.FlexibleBottomAppBar
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.IconToggleButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.IntState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp
import app.gobynotes.android.Library
import app.gobynotes.android.editor.NoteEditText
import app.gobynotes.android.editor.ObjectSpan
import app.gobynotes.android.format.Marker
import app.gobynotes.android.format.Note
import app.gobynotes.android.format.Obj
import app.gobynotes.android.format.TagParser
import kotlinx.coroutines.flow.map

/** The formatting toolbar, docked above the keyboard. */
@OptIn(ExperimentalFoundationApi::class, ExperimentalMaterial3ExpressiveApi::class)
@Composable
internal fun Toolbar(editor: NoteEditText, selection: IntState, linkDialog: () -> Unit, image: () -> Unit) {
    // Compose only recomposes for what's read: `selection` counts changes to the editor's selection.
    if (selection.intValue < 0) return
    var colors by remember { mutableStateOf(false) }
    val dark = isSystemInDarkTheme()
    FlexibleBottomAppBar(horizontalArrangement = Arrangement.Start, contentPadding = PaddingValues(horizontal = 4.dp)) {
        Row(Modifier.horizontalScroll(rememberScrollState()), verticalAlignment = Alignment.CenterVertically) {
            IconButton({ editor.indent(1) }) { Icon(Icons.AutoMirrored.Filled.FormatIndentIncrease, "Indent") }
            IconButton({ editor.indent(-1) }) { Icon(Icons.AutoMirrored.Filled.FormatIndentDecrease, "Outdent") }
            // In a code block, formatting isn't available.
            val canFormat = editor.canFormat()
            IconToggleButton(editor.isOn("bold"), { editor.toggle("bold") }, enabled = canFormat) { Icon(Icons.Filled.FormatBold, "Bold") }
            IconToggleButton(editor.isOn("italic"), { editor.toggle("italic") }, enabled = canFormat) { Icon(Icons.Filled.FormatItalic, "Italic") }
            Box {
                Box(Modifier.size(48.dp).clip(CircleShape).combinedClickable(enabled = canFormat, onClick = { editor.toggle("highlight") }, onLongClick = { colors = true },
                    onClickLabel = "Highlight", onLongClickLabel = "Highlight color"), contentAlignment = Alignment.Center) {
                    Icon(Icons.Filled.BorderColor, "Highlight (long-press for its color)", tint = Color(Palette.highlight(editor.highlight, dark)).copy(alpha = if (canFormat) 1f else 0.38f))
                }
                DropdownMenu(colors, { colors = false }) {
                    for (c in Note.HIGHLIGHT_COLORS) DropdownMenuItem(
                        text = { Text(c.replaceFirstChar(Char::uppercase)) },
                        leadingIcon = { Box(Modifier.size(20.dp).clip(CircleShape).background(Color(Palette.highlight(c, dark)))) },
                        onClick = { editor.highlight = c; colors = false; editor.toggle("highlight") })
                }
            }
            // A checklist widget holds items, bullets and body text only.
            val inList = editor.checklist != null
            IconButton(editor::toggleCode, enabled = !inList) { Icon(Icons.Filled.Code, "Code") }
            IconButton(editor::cycleHeading, enabled = !inList) { Icon(Icons.Filled.Title, "Heading") }
            IconButton({ editor.toggleMarker(Marker.BULLET) }) { Icon(Icons.AutoMirrored.Filled.FormatListBulleted, "Bulleted list") }
            IconButton({ editor.toggleMarker(Marker.UNCHECKED) }) { Icon(Icons.Filled.Checklist, "Checklist") }
            IconButton({ editor.toggleMarker(Marker.QUOTE) }, enabled = !inList) { Icon(Icons.Filled.FormatQuote, "Quote") }
            IconButton(linkDialog) { Icon(Icons.Filled.Link, "Link") }
            IconButton(image) { Icon(Icons.Outlined.Image, "Image") }
        }
    }
}

/**
 * The tags used in any note, offered while a `#tag` is typed, with `Create` first for a new one (specs/features/tags.md):
 * choosing one makes the tag. Put away without choosing, what was typed stays text.
 */
@Composable
internal fun TagSuggestions(editor: NoteEditText, selection: IntState) {
    if (selection.intValue < 0) return
    val text = editor.text ?: return
    val caret = editor.selectionStart
    if (caret < 1 || caret != editor.selectionEnd) return
    var start = caret
    while (start > 0 && TagParser.isNameCharacter(text[start - 1])) start--
    if (start < 1 || text[start - 1] != '#') return
    val hash = start - 1
    val afterTag = hash > 0 && text.getSpans(hash - 1, hash, ObjectSpan::class.java).any { it.obj is Obj.Tag }
    if (!(hash == 0 || text[hash - 1].isWhitespace() || text[hash - 1] in "([{\"'“‘«" || afterTag)) return
    val typed = text.substring(start, caret)
    val known = Library.shared.tagCounts().map { it.first }.filter { TagParser.key(it).startsWith(TagParser.key(typed)) }.take(12)
    val create = typed.takeIf { t -> t.any { it.isLetter() } && known.none { TagParser.key(it) == TagParser.key(t) } }
    if (known.isEmpty() && create == null) return
    Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(horizontal = 8.dp)) {
        create?.let { name -> AssistChip(onClick = { editor.insertTag(hash, caret, name) }, label = { Text("Create \"$name\"") }, modifier = Modifier.padding(end = 8.dp)) }
        for (tag in known) AssistChip(onClick = { editor.insertTag(hash, caret, tag) }, label = { Text("#$tag") }, modifier = Modifier.padding(end = 8.dp))
    }
}
