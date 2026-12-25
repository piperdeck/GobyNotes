package app.gobynotes.android.ui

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
import androidx.compose.material3.OutlinedButton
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
import app.gobynotes.android.editor.ChecklistView
import app.gobynotes.android.editor.NoteEditText
import app.gobynotes.android.editor.ObjectSpan
import app.gobynotes.android.format.Macro
import app.gobynotes.android.format.CountOptions
import app.gobynotes.android.format.MathOptions
import app.gobynotes.android.format.Obj
import app.gobynotes.android.format.Span
import app.gobynotes.android.format.SumOptions
import app.gobynotes.android.format.json
import app.gobynotes.android.format.obj
import app.gobynotes.android.format.str
import app.gobynotes.android.format.with
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.jsonObject

/** Widgets, stamps, math operations or variables on offer at the caret, else the tags; tapping one puts it in. */
@Composable
fun Suggestions(editor: NoteEditText, selection: androidx.compose.runtime.IntState, tags: @Composable () -> Unit) {
    // Compose only recomposes for what's read: `selection` counts changes to the editor's selection.
    if (selection.intValue < 0) return
    val text = editor.text ?: return
    val caret = editor.selectionStart
    if (caret < 0 || caret != editor.selectionEnd) return
    val c = editor.completion()?.takeIf { it.kind != "tags" } ?: return tags()
    // (title, detail, what choosing it completes)
    val rows: List<Triple<String, String, String>> = when (c.kind) {
        "widgets", "stamps" -> editor.macros(c.query, c.kind == "stamps").map { m ->
            val summary = Macro.all.firstOrNull { it.name == m.name }?.summary ?: ""
            Triple(editor.widgetChar + m.alias, if (m.alias == m.name) summary else "$summary (${editor.widgetChar}${m.name})", m.name)
        }
        "operations" -> uniffi.goby_core.mathOperations(c.query).map { Triple(it.title, it.detail, it.detail) }
        "variables" -> editor.variables((c.range.location + c.range.length).toInt()).map { Triple(it.title, "= " + it.detail, it.title) }
        else -> return tags()
    }
    if (rows.isEmpty()) return tags()
    val muted = MaterialTheme.colorScheme.onSurfaceVariant
    Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(horizontal = 8.dp)) {
        for ((title, detail, name) in rows) {
            AssistChip(onClick = { editor.complete(name) }, label = { Text(buildAnnotatedString { append(title); withStyle(SpanStyle(color = muted)) { append("  $detail") } }) },
                modifier = Modifier.padding(end = 8.dp))
        }
    }
}


/** An option that's on or off, in a sheet. */
@Composable
private fun Toggle(label: String, on: Boolean, enabled: Boolean = true, set: (Boolean) -> Unit) =
    ListItem(headlineContent = { Text(label) }, colors = ListItemDefaults.colors(containerColor = Color.Transparent), trailingContent = { Switch(on, set, enabled = enabled) },
        modifier = Modifier.clickable(enabled = enabled) { set(!on) })

/** A checklist widget's options: whether it has a Done section, and dissolving it. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ChecklistOptionsSheet(view: ChecklistView, dismiss: () -> Unit) {
    var hasDone by remember { mutableStateOf(view.hasDoneSection) }
    ModalBottomSheet(dismiss) {
        Text("Checklist", style = MaterialTheme.typography.titleLarge, modifier = Modifier.padding(start = 24.dp, bottom = 8.dp))
        Toggle("Done section", hasDone) { view.toggleDoneSection(); hasDone = view.hasDoneSection }
        OutlinedButton({ dismiss(); view.dissolve() }, Modifier.fillMaxWidth().padding(start = 24.dp, end = 24.dp, top = 8.dp, bottom = 24.dp)) {
            Text("Dissolve checklist widget")
        }
    }
}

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
                    SegmentedButton(widget.str("direction") == key, { change(widgetWith(widget, "direction", json(key))) },
                        SegmentedButtonDefaults.itemShape(i, directions.size)) { Text(name) }
                }
            }
            // The core sets an option, writing its group whole and keeping keys this version doesn't know.
            fun option(key: String, value: JsonElement) = change(widgetWith(widget, key, value))
            when (kind) {
                "sum" -> {
                    val o = SumOptions.of(widget.obj("sum"))
                    Toggle("Only the number that ends each line", o.endOfLine) { option("sum.endOfLine", json(it)) }
                    Toggle("Leave out tables", o.ignoreTables) { option("sum.ignoreTables", json(it)) }
                    Toggle("Leave out checklist widgets", o.ignoreChecklistWidgets) { option("sum.ignoreChecklistWidgets", json(it)) }
                    Toggle("Leave out code", o.ignoreCode) { option("sum.ignoreCode", json(it)) }
                    Toggle("Leave out numbers in quotes", o.ignoreQuotes) { option("sum.ignoreQuotes", json(it)) }
                    Toggle("Leave out headings", o.ignoreHeadings) { option("sum.ignoreHeadings", json(it)) }
                    Toggle("Leave out collapsed sections", o.ignoreCollapsed) { option("sum.ignoreCollapsed", json(it)) }
                }
                "math" -> {
                    val o = MathOptions.of(widget.obj("math"))
                    Toggle("Show fractions", o.fractions) { option("math.fractions", json(it)) }
                    Toggle("As improper fractions (13/4)", o.improper, enabled = o.fractions) { option("math.improper", json(it)) }
                    Toggle("Leave out headings", o.ignoreHeadings) { option("math.ignoreHeadings", json(it)) }
                }
                "count" -> {
                    val o = CountOptions.of(widget.obj("count"))
                    Row(Modifier.horizontalScroll(rememberScrollState()).padding(horizontal = 24.dp, vertical = 8.dp)) {
                        for (mode in listOf("words", "characters", "lines", "sentences", "regex")) {
                            FilterChip(o.mode == mode, { option("count.mode", json(mode)) },
                                label = { Text(mode.replaceFirstChar(Char::uppercase)) }, modifier = Modifier.padding(end = 8.dp))
                        }
                    }
                    when (o.mode) {
                        "characters" -> {
                            Toggle("Count spaces", o.whitespace) { option("count.whitespace", json(it)) }
                            Toggle("Count punctuation and symbols", o.punctuation) { option("count.punctuation", json(it)) }
                        }
                        "lines" -> Toggle("Count blank lines", o.blankLines) { option("count.blankLines", json(it)) }
                        "regex" -> {
                            var pattern by remember { mutableStateOf(o.pattern) }
                            OutlinedTextField(pattern, { pattern = it; option("count.pattern", json(it)) }, label = { Text("Regular expression") },
                                singleLine = true, modifier = Modifier.fillMaxWidth().padding(horizontal = 24.dp))
                            Toggle("Ignore case", o.ignoreCase) { option("count.ignoreCase", json(it)) }
                        }
                    }
                    Toggle("Leave out headings", o.ignoreHeadings) { option("count.ignoreHeadings", json(it)) }
                    Toggle("Leave out code", o.ignoreCode) { option("count.ignoreCode", json(it)) }
                    Toggle("Leave out collapsed sections", o.ignoreCollapsed) { option("count.ignoreCollapsed", json(it)) }
                    Toggle("Leave out tables", o.ignoreTables) { option("count.ignoreTables", json(it)) }
                    Toggle("Leave out checklist widgets", o.ignoreChecklistWidgets) { option("count.ignoreChecklistWidgets", json(it)) }
                }
                "paste" -> {
                    val overwrite = widget.obj("paste")?.let { it["overwrite"]?.toString() == "true" } == true
                    Toggle("Overwrite the next line", overwrite) { on ->
                        // Switching it stops going back and forth.
                        change(JsonObject(widgetWith(widgetWith(widget, "paste.backAndForth", JsonNull), "paste.overwrite", json(on))))
                    }
                }
            }
            if (kind == "paste") Box(Modifier.padding(24.dp)) {
                Text("Android only lets Goby read the clipboard while this note is open. Copy something in another app, come back to this note, and it's written here.",
                    style = MaterialTheme.typography.bodyMedium)
            }
        }
    }
}

/** `widget` with an option set (`direction`, or `<group>.<name>`), by the core. */
private fun widgetWith(widget: JsonObject, key: String, value: JsonElement): JsonObject =
    Json.parseToJsonElement(uniffi.goby_core.widgetWithOption(widget.toString(), key, value.toString())).jsonObject
