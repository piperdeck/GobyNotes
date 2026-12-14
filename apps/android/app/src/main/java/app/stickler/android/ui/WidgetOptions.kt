package app.stickler.android.ui

import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AssistChip
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.ListItem
import androidx.compose.material3.ListItemDefaults
import androidx.compose.ui.graphics.Color
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import app.stickler.android.editor.NoteEditText
import app.stickler.android.editor.ObjectSpan
import app.stickler.android.format.Completion
import app.stickler.android.format.Completions
import app.stickler.android.format.CountOptions
import app.stickler.android.format.MathOptions
import app.stickler.android.format.Obj
import app.stickler.android.format.Span
import app.stickler.android.format.SumOptions
import app.stickler.android.format.json
import app.stickler.android.format.obj
import app.stickler.android.format.str
import app.stickler.android.format.with
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject

/** Widgets, stamps, math operations or variables on offer at the caret, else the tags; tapping one puts it in. */
@Composable
fun Suggestions(editor: NoteEditText, selection: Int, tags: @Composable () -> Unit) {
    // Compose only recomposes for parameters that are read: `selection` counts changes to the editor's selection.
    if (selection < 0) return
    val text = editor.text ?: return
    val caret = editor.selectionStart
    if (caret < 0 || caret != editor.selectionEnd) return
    val s = app.stickler.android.editor.NoteContent.lines(text)
    val c: Completion = Completions.macros(s, caret, editor.aliases)
        ?: Completions.operations(s, caret, editor.widgetResults)
        ?: Completions.variables(s, caret, editor.widgetResults)
        ?: return tags()
    val muted = MaterialTheme.colorScheme.onSurfaceVariant
    Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(horizontal = 8.dp)) {
        c.rows.forEachIndexed { i, (title, detail) ->
            AssistChip(onClick = {
                when (c) {
                    is Completion.Macros -> editor.insertMacro(c.matches[i], c.range)
                    is Completion.Operations -> editor.applyEdit(Completions.operationEdit(s, c.matches[i], c.range))
                    is Completion.Variables -> c.matches[i].name.let { editor.applyEdit(Completions.Edit(c.range, it, Span(c.range.location + it.length, 0))) }
                }
            }, label = { Text(buildAnnotatedString { append(title); withStyle(SpanStyle(color = muted)) { append("  $detail") } }) },
                modifier = Modifier.padding(end = 8.dp))
        }
    }
}

private fun JsonObject.set(key: String, value: Boolean) = with(key to json(value))

/** A widget's options: which way it looks, and what it counts or adds up. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun WidgetOptionsSheet(editor: NoteEditText, span: ObjectSpan, dismiss: () -> Unit) {
    var widget by remember { mutableStateOf((span.obj as Obj.Widget).json) }
    fun change(w: JsonObject) { widget = w; editor.update(span, w) }
    val kind = widget.str("kind") ?: return
    ModalBottomSheet(dismiss) {
        Column(Modifier.verticalScroll(rememberScrollState()).padding(bottom = 24.dp)) {
            Text(when (kind) { "sum" -> "Sum"; "count" -> "Count"; "math" -> "Math"; else -> "Paste" },
                style = MaterialTheme.typography.titleLarge, modifier = Modifier.padding(start = 24.dp, bottom = 8.dp))
            val directions = if (kind == "paste") listOf("up" to "Up", "down" to "Down") else listOf("both" to "Up & Down", "up" to "Up", "down" to "Down")
            Text("Looks", style = MaterialTheme.typography.labelLarge, modifier = Modifier.padding(start = 24.dp, top = 8.dp, bottom = 8.dp))
            SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth().padding(horizontal = 24.dp)) {
                directions.forEachIndexed { i, (key, name) ->
                    SegmentedButton(widget.str("direction") == key, { change(widget.with("direction" to json(key))) },
                        SegmentedButtonDefaults.itemShape(i, directions.size)) { Text(name) }
                }
            }
            @Composable fun toggle(label: String, on: Boolean, enabled: Boolean = true, set: (Boolean) -> Unit) =
                ListItem(headlineContent = { Text(label) }, colors = ListItemDefaults.colors(containerColor = Color.Transparent), trailingContent = { Switch(on, set, enabled = enabled) },
                    modifier = Modifier.clickable(enabled = enabled) { set(!on) })
            fun sub(key: String, o: JsonObject) = change(widget.with(key to o))
            when (kind) {
                "sum" -> {
                    val o = SumOptions.of(widget.obj("sum"))
                    val base = (widget.obj("sum") ?: JsonObject(emptyMap())).merged(encode(o))
                    toggle("Only the number that ends each line", o.endOfLine) { sub("sum", base.set("endOfLine", it)) }
                    toggle("Leave out tables", o.ignoreTables) { sub("sum", base.set("ignoreTables", it)) }
                    toggle("Leave out code", o.ignoreCode) { sub("sum", base.set("ignoreCode", it)) }
                    toggle("Leave out numbers in quotes", o.ignoreQuotes) { sub("sum", base.set("ignoreQuotes", it)) }
                    toggle("Leave out headings", o.ignoreHeadings) { sub("sum", base.set("ignoreHeadings", it)) }
                    toggle("Leave out collapsed sections", o.ignoreCollapsed) { sub("sum", base.set("ignoreCollapsed", it)) }
                }
                "math" -> {
                    val o = MathOptions.of(widget.obj("math"))
                    val base = (widget.obj("math") ?: JsonObject(emptyMap())).merged(encode(o))
                    toggle("Show fractions", o.fractions) { sub("math", base.set("fractions", it)) }
                    toggle("As improper fractions (13/4)", o.improper, enabled = o.fractions) { sub("math", base.set("improper", it)) }
                    toggle("Leave out headings", o.ignoreHeadings) { sub("math", base.set("ignoreHeadings", it)) }
                }
                "count" -> {
                    val o = CountOptions.of(widget.obj("count"))
                    val base = (widget.obj("count") ?: JsonObject(emptyMap())).merged(encode(o))
                    Row(Modifier.horizontalScroll(rememberScrollState()).padding(horizontal = 24.dp, vertical = 8.dp)) {
                        for (mode in listOf("words", "characters", "lines", "sentences", "regex")) {
                            FilterChip(o.mode == mode, { sub("count", base.with("mode" to json(mode))) },
                                label = { Text(mode.replaceFirstChar(Char::uppercase)) }, modifier = Modifier.padding(end = 8.dp))
                        }
                    }
                    when (o.mode) {
                        "characters" -> {
                            toggle("Count spaces", o.whitespace) { sub("count", base.set("whitespace", it)) }
                            toggle("Count punctuation and symbols", o.punctuation) { sub("count", base.set("punctuation", it)) }
                        }
                        "lines" -> toggle("Count blank lines", o.blankLines) { sub("count", base.set("blankLines", it)) }
                        "regex" -> {
                            var pattern by remember { mutableStateOf(o.pattern) }
                            OutlinedTextField(pattern, { pattern = it; sub("count", base.with("pattern" to json(it))) }, label = { Text("Regular expression") },
                                singleLine = true, modifier = Modifier.fillMaxWidth().padding(horizontal = 24.dp))
                            toggle("Ignore case", o.ignoreCase) { sub("count", base.set("ignoreCase", it)) }
                        }
                    }
                    toggle("Leave out headings", o.ignoreHeadings) { sub("count", base.set("ignoreHeadings", it)) }
                    toggle("Leave out code", o.ignoreCode) { sub("count", base.set("ignoreCode", it)) }
                    toggle("Leave out collapsed sections", o.ignoreCollapsed) { sub("count", base.set("ignoreCollapsed", it)) }
                    toggle("Leave out tables", o.ignoreTables) { sub("count", base.set("ignoreTables", it)) }
                }
                "paste" -> {
                    val overwrite = widget.obj("paste")?.let { it["overwrite"]?.toString() == "true" } == true
                    toggle("Overwrite the next line", overwrite) { on ->
                        sub("paste", JsonObject((widget.obj("paste") ?: JsonObject(emptyMap())) + ("overwrite" to json(on)) - "backAndForth" - "crossed"))
                    }
                }
            }
            if (kind == "paste") Box(Modifier.padding(24.dp)) {
                Text("Android only lets Stickler read the clipboard while this note is open. Copy something in another app, come back to this note, and it's written here.",
                    style = MaterialTheme.typography.bodyMedium)
            }
        }
    }
}

/** `this` with every key of `o` set from it: an options object written whole, as the Mac writes it, keeping keys this version doesn't know. */
private fun JsonObject.merged(o: JsonObject) = with(*o.entries.map { it.key to it.value as JsonElement? }.toTypedArray())

private fun encode(o: SumOptions) = JsonObject(mapOf("endOfLine" to json(o.endOfLine), "ignoreTables" to json(o.ignoreTables), "ignoreCode" to json(o.ignoreCode),
    "ignoreQuotes" to json(o.ignoreQuotes), "ignoreHeadings" to json(o.ignoreHeadings), "ignoreCollapsed" to json(o.ignoreCollapsed)))

private fun encode(o: MathOptions) = JsonObject(mapOf("fractions" to json(o.fractions), "improper" to json(o.improper), "ignoreHeadings" to json(o.ignoreHeadings)))

private fun encode(o: CountOptions) = JsonObject(mapOf("mode" to json(o.mode), "whitespace" to json(o.whitespace), "punctuation" to json(o.punctuation),
    "blankLines" to json(o.blankLines), "pattern" to json(o.pattern), "ignoreCase" to json(o.ignoreCase), "ignoreHeadings" to json(o.ignoreHeadings),
    "ignoreCode" to json(o.ignoreCode), "ignoreCollapsed" to json(o.ignoreCollapsed), "ignoreTables" to json(o.ignoreTables)))
