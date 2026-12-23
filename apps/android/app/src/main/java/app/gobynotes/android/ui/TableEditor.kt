package app.gobynotes.android.ui

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.outlined.TableChart
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Slider
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import app.gobynotes.android.AppSettings
import app.gobynotes.android.Library
import app.gobynotes.android.editor.NoteEditText
import app.gobynotes.android.editor.ObjectSpan
import uniffi.goby_core.TableEdit
import app.gobynotes.android.format.Links
import app.gobynotes.android.format.Markdown
import app.gobynotes.android.format.Note
import app.gobynotes.android.format.Obj
import app.gobynotes.android.format.Span
import app.gobynotes.android.format.Styled
import app.gobynotes.android.format.TableModel
import app.gobynotes.android.format.double
import app.gobynotes.android.format.json
import app.gobynotes.android.format.str
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.doubleOrNull

/**
 * The table editor: the table full screen as a grid. The tapped cell is edited in place, with the note's formatting
 * toolbar; the Table menu adds, deletes, moves, freezes and sizes rows and columns, and puts an image in a cell.
 * `done` gets the table as edited, when the editor closes.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun TableEditor(note: NoteEditText, span: ObjectSpan, settings: AppSettings, done: () -> Unit) {
    val context = LocalContext.current
    val dark = isSystemInDarkTheme()
    // Where the table is in the note, kept as the note changes; each change to it is the note's, through its editor.
    val mark = remember { note.markTable(span) }
    DisposableEffect(mark) { onDispose { mark?.let(note::unmarkTable) } }
    fun at(): Int? = mark?.let(note::tableAt)
    /** Counts changes to the table, so the grid is drawn again. */
    var version by remember { mutableIntStateOf(0) }
    val table = remember(version) { at()?.let(note::tableJson) } ?: run { LaunchedEffect(Unit) { done() }; return }
    var row by remember { mutableIntStateOf(0) }
    var column by remember { mutableIntStateOf(0) }
    val selection = remember { mutableIntStateOf(0) }
    var menu by remember { mutableStateOf(false) }
    var sizing by remember { mutableStateOf<Boolean?>(null) }
    val markdown = Markdown(settings.stampFormat)
    val ink = MaterialTheme.colorScheme.onSurface

    // The cell being edited has an editor of its own from the core, and each edit to it goes back into the note.
    val cellEditor = remember {
        NoteEditText(context).apply {
            onSelection = { selection.intValue++ }
            highlightColor = { Palette.highlight(it, dark) }
        }
    }
    cellEditor.onChanged = {
        val a = at(); val cell = cellEditor.editor
        if (a != null && cell != null) { note.putCell(a, row, column, cell); version++ }
    }
    /** Edits the cell at `r`, `c` (kept within the table). */
    fun open(r: Int, c: Int) {
        val a = at() ?: return done()
        val t = note.tableJson(a) ?: return done()
        row = r.coerceIn(0, TableModel.rows(t) - 1); column = c.coerceIn(0, TableModel.columns(t) - 1)
        cellEditor.loadCell(note.cellEditor(a, row, column) ?: return done())
    }
    fun select(r: Int, c: Int) {
        open(r, c)
        // Once the cell's editor is in place: focus, and the keyboard up.
        cellEditor.post {
            cellEditor.requestFocus()
            context.getSystemService(android.view.inputmethod.InputMethodManager::class.java).showSoftInput(cellEditor, 0)
        }
    }
    LaunchedEffect(Unit) { open(0, 0) }
    /** A change to the table's rows, columns and sizes, as the core makes it, then the cell at `r`, `c` edited. */
    fun change(edit: TableEdit, r: Int = row, c: Int = column) {
        val a = at() ?: return done()
        note.editTable(a, edit)
        version++
        open(r, c)
    }
    /** A change the table screen makes itself (an image in a cell, a grid pasted), recorded in the note. */
    fun change(r: Int = row, c: Int = column, edit: (JsonObject) -> JsonObject) {
        val a = at() ?: return done()
        val t = note.tableJson(a) ?: return done()
        note.text?.getSpans(a, a + 1, ObjectSpan::class.java)?.firstOrNull()?.let { note.update(it, edit(t)) }
        version++
        open(r, c)
    }
    cellEditor.apply {
        setTextColor(ink.toArgb())
        textSize = 16f
        // No folding margin in a cell.
        if (paddingLeft != 0) setPadding(0, 0, 0, 0)
        onPasteGrid = { text -> change { TableModel.pasteGrid(it, row, column, text) }; true }
    }
    val imagePicker = rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia()) { uri ->
        uri ?: return@rememberLauncherForActivityResult
        val file = Library.shared.addImage(context, uri) ?: return@rememberLauncherForActivityResult
        change { TableModel.setImage(it, row, column, file) }
    }

    fun close() = done()

    Dialog(::close, DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false)) {
        Surface(Modifier.fillMaxSize()) { Column(Modifier.fillMaxSize().imePadding()) {
            TopAppBar(title = { Text("Table") }, navigationIcon = { IconButton(::close) { Icon(Icons.Filled.Close, "Done") } }, actions = {
                Box {
                    IconButton({ menu = true }) { Icon(Icons.Outlined.TableChart, "Table") }
                    DropdownMenu(menu, { menu = false }) {
                        @Composable fun item(label: String, enabled: Boolean = true, action: () -> Unit) =
                            DropdownMenuItem(text = { Text(label) }, enabled = enabled, onClick = { menu = false; action() })
                        val rows = TableModel.rows(table); val columns = TableModel.columns(table)
                        item("Insert row above") { change(TableEdit.InsertRow(row.toUInt()), row) }
                        item("Insert row below") { change(TableEdit.InsertRow((row + 1).toUInt()), row + 1) }
                        item("Insert column left") { change(TableEdit.InsertColumn(column.toUInt()), c = column) }
                        item("Insert column right") { change(TableEdit.InsertColumn((column + 1).toUInt()), c = column + 1) }
                        HorizontalDivider()
                        item("Move row up", row > 0) { change(TableEdit.MoveRow(row.toUInt(), (row - 1).toUInt()), row - 1) }
                        item("Move row down", row < rows - 1) { change(TableEdit.MoveRow(row.toUInt(), (row + 1).toUInt()), row + 1) }
                        item("Move column left", column > 0) { change(TableEdit.MoveColumn(column.toUInt(), (column - 1).toUInt()), c = column - 1) }
                        item("Move column right", column < columns - 1) { change(TableEdit.MoveColumn(column.toUInt(), (column + 1).toUInt()), c = column + 1) }
                        HorizontalDivider()
                        val frozenRows = (table["frozenRows"] as? JsonPrimitive)?.content?.toIntOrNull() ?: 0
                        val frozenColumns = (table["frozenColumns"] as? JsonPrimitive)?.content?.toIntOrNull() ?: 0
                        if (frozenRows > 0) item("Unfreeze rows") { change(TableEdit.FreezeRows(0u)) }
                        if (row < 3 && row < rows - 1) item("Freeze rows up to this one") { change(TableEdit.FreezeRows((row + 1).toUInt())) }
                        if (frozenColumns > 0) item("Unfreeze columns") { change(TableEdit.FreezeColumns(0u)) }
                        if (column < 3 && column < columns - 1) item("Freeze columns up to this one") { change(TableEdit.FreezeColumns((column + 1).toUInt())) }
                        HorizontalDivider()
                        item("Column width…") { sizing = true }
                        item("Row height…") { sizing = false }
                        HorizontalDivider()
                        if (TableModel.image(table, row, column) == null) item("Image in this cell…") {
                            imagePicker.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly))
                        } else item("Remove the image") { change { TableModel.setImage(it, row, column, null) } }
                        HorizontalDivider()
                        item("Delete row", rows > 1) { change(TableEdit.RemoveRows(row.toUInt(), row.toUInt())) }
                        item("Delete column", columns > 1) { change(TableEdit.RemoveColumns(column.toUInt(), column.toUInt())) }
                    }
                }
            })
            // The grid, scrolling both ways. shortcut: frozen rows and columns are tinted here but scroll with the rest; pin them if big tables need it.
            Box(Modifier.weight(1f).fillMaxWidth().verticalScroll(rememberScrollState()).horizontalScroll(rememberScrollState()).padding(16.dp)) {
                val cells = TableModel.cells(table)
                val widths = table["columnWidths"] as? JsonArray
                val heights = table["rowHeights"] as? JsonArray
                val frozenRows = (table["frozenRows"] as? JsonPrimitive)?.content?.toIntOrNull() ?: 0
                val frozenColumns = (table["frozenColumns"] as? JsonPrimitive)?.content?.toIntOrNull() ?: 0
                Column(Modifier.border(1.dp, MaterialTheme.colorScheme.outlineVariant)) {
                    cells.forEachIndexed { r, cellsInRow ->
                        // Every cell in a row as tall as the tallest.
                        Row(Modifier.height(IntrinsicSize.Min)) {
                            cellsInRow.forEachIndexed { c, _ ->
                                val w = (widths?.getOrNull(c) as? JsonPrimitive)?.doubleOrNull?.dp ?: 140.dp
                                val h = (heights?.getOrNull(r) as? JsonPrimitive)?.doubleOrNull?.dp ?: 48.dp
                                val selected = r == row && c == column
                                val tint = if (r < frozenRows || c < frozenColumns) MaterialTheme.colorScheme.surfaceContainerHigh else Color.Transparent
                                Box(Modifier.width(w).fillMaxHeight().heightIn(min = h).background(tint)
                                    .border(if (selected) 2.dp else 0.5.dp, if (selected) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.outlineVariant)
                                    .clickable(enabled = !selected) { select(r, c) }.padding(horizontal = 8.dp, vertical = 6.dp)) {
                                    val image = TableModel.image(table, r, c)
                                    when {
                                        image != null -> CellImage(image.str("file") ?: "")
                                        selected -> AndroidView({ cellEditor }, Modifier.fillMaxWidth())
                                        else -> Text(cellText(table, r, c, markdown, dark), style = MaterialTheme.typography.bodyLarge,
                                            fontWeight = if (r < frozenRows) FontWeight.Bold else null)
                                    }
                                }
                            }
                        }
                    }
                }
            }
            Toolbar(cellEditor, selection, linkDialog = {}, image = { imagePicker.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly)) })
        } }
        sizing?.let { isColumn ->
            val key = if (isColumn) "columnWidths" else "rowHeights"
            val index = if (isColumn) column else row
            SizeDialog(isColumn, ((table[key] as? JsonArray)?.getOrNull(index) as? JsonPrimitive)?.doubleOrNull, { sizing = null }) { points ->
                change(if (isColumn) TableEdit.SetWidths(index.toUInt(), index.toUInt(), points) else TableEdit.SetHeights(index.toUInt(), index.toUInt(), points))
            }
        }
    }
}

/** A cell's text as it's shown: its formatting, links as their titles, stamps and widgets written out. */
private fun cellText(table: JsonObject, r: Int, c: Int, markdown: Markdown, dark: Boolean): AnnotatedString {
    val note = Note.new().with(*TableModel.cellNote(table, r, c).entries.map { it.key to it.value }.toTypedArray())
    val s = Styled.of(note)
    s.spellOut({ o -> when (o) {
        is Obj.Link -> Links.displayTitle(o.json.str("title") ?: "", o.json.str("url") ?: "")
        is Obj.Stamp -> markdown.stampText(o.json).removeSurrounding("[", "]")
        is Obj.Widget -> markdown.widgetText(o.json)
        else -> ""
    } })
    return buildAnnotatedString {
        append(s.toString().replace('\u2028', '\n'))
        s.attrs.forEachIndexed { i, a ->
            val style = SpanStyle(
                fontWeight = if (a.bold) FontWeight.Bold else null, fontStyle = if (a.italic) FontStyle.Italic else null,
                textDecoration = if (a.strike) TextDecoration.LineThrough else null,
                background = a.highlight?.let { Color(Palette.highlight(it, dark)) } ?: Color.Unspecified)
            if (a.bold || a.italic || a.strike || a.highlight != null) addStyle(style, i, i + 1)
        }
    }
}

/** An image a cell holds instead of text: it fills the cell. */
@Composable
private fun CellImage(file: String) {
    val bitmap = remember(file) { runCatching { android.graphics.BitmapFactory.decodeFile(Library.shared.imageFile(file).path) }.getOrNull() }
    if (bitmap == null) Text(file.substringAfterLast('.').uppercase() + " image", style = MaterialTheme.typography.bodySmall)
    else Image(bitmap.asImageBitmap(), null, contentScale = ContentScale.Fit, modifier = Modifier.fillMaxWidth().heightIn(max = 160.dp))
}

/** A column's width or a row's height, in points, or no limit. */
@Composable
private fun SizeDialog(column: Boolean, current: Double?, dismiss: () -> Unit, set: (Double?) -> Unit) {
    var value by remember { mutableFloatStateOf((current ?: if (column) 140.0 else 48.0).toFloat()) }
    AlertDialog(dismiss, title = { Text(if (column) "Column width" else "Row height") }, text = {
        Column {
            Text("${value.toInt()} pt")
            Slider(value, { value = it }, valueRange = if (column) 40f..480f else 24f..320f)
        }
    }, confirmButton = { TextButton({ set(value.toInt().toDouble()); dismiss() }) { Text("Set") } },
        dismissButton = { TextButton({ set(null); dismiss() }) { Text(if (column) "Fit the text" else "Fit the text") } })
}
