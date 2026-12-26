package app.gobynotes.android.ui

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.material3.OutlinedTextField
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import app.gobynotes.android.format.Macro

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.selection.selectable
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ListItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Slider
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import app.gobynotes.android.AppSettings
import app.gobynotes.android.Prefs
import app.gobynotes.android.sync.Sync
import app.gobynotes.android.format.StampFormat
import kotlinx.coroutines.launch
import java.time.Instant

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun SettingsScreen(back: () -> Unit, openSync: () -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val loaded by Prefs.settings(context).collectAsState(null)
    val s = loaded ?: AppSettings()
    fun update(change: (AppSettings) -> AppSettings) {
        scope.launch { Prefs.update(context, change).let { (old, new) -> Sync.settingsChanged(old, new) } }
    }

    Scaffold(topBar = {
        TopAppBar(title = { Text("Settings") }, navigationIcon = { IconButton(back) { Icon(Icons.AutoMirrored.Filled.ArrowBack, "Back") } })
    }) { padding ->
        LazyColumn(contentPadding = padding) {
            item {
                val account by Sync.account.collectAsState()
                val status by Sync.status.collectAsState()
                ListItem(headlineContent = { Text("Sync") },
                    supportingContent = { Text(account?.let { "${it.serverName} · ${status.words()}" } ?: "Off") },
                    modifier = Modifier.clickable(onClick = openSync))
            }
            item { Header("New notes") }
            item { ListItem(headlineContent = { Text("Color") }, supportingContent = { ColorPicker(s.defaultColor) { c -> update { it.copy(defaultColor = c) } } }) }
            item {
                ListItem(headlineContent = { Text("Font") }, supportingContent = {
                    val fonts = listOf("sans" to "Sans-Serif", "serif" to "Serif", "mono" to "Mono")
                    SingleChoiceSegmentedButtonRow(Modifier.padding(top = 8.dp)) {
                        fonts.forEachIndexed { i, (key, name) ->
                            SegmentedButton(s.defaultFont == key, { update { it.copy(defaultFont = key) } }, SegmentedButtonDefaults.itemShape(i, fonts.size)) { Text(name) }
                        }
                    }
                })
            }
            item {
                ListItem(headlineContent = { Text("Text size: ${s.defaultFontSize.toInt()} pt") }, supportingContent = {
                    Slider(s.defaultFontSize.toFloat(), { v -> update { it.copy(defaultFontSize = v.toInt().toDouble()) } }, valueRange = 10f..36f)
                })
            }
            item { Header("Editing") }
            item {
                ListItem(headlineContent = { Text("Close brackets and quotes") }, supportingContent = { Text("Typing ( [ { \" ' or ` adds its partner") },
                    trailingContent = { Switch(s.autoPairs, { v -> update { it.copy(autoPairs = v) } }) })
            }
            item {
                ListItem(headlineContent = { Text("Check spelling") },
                    trailingContent = { Switch(s.spellCheck, { v -> update { it.copy(spellCheck = v) } }) })
            }
            item {
                ListItem(headlineContent = { Text("Sticky headings") }, supportingContent = { Text("As you scroll, the headings you're reading under stay at the top") },
                    trailingContent = { Switch(s.stickyHeadings, { v -> update { it.copy(stickyHeadings = v) } }) })
            }
            item {
                ListItem(headlineContent = { Text("Automatically create checklist widgets") }, supportingContent = { Text("When you make a line a checklist item, or paste a checklist") },
                    trailingContent = { Switch(s.autoChecklistWidgets, { v -> update { it.copy(autoChecklistWidgets = v) } }) })
            }
            item { Header("Date stamps") }
            item { Text("How date stamps are written when a note is exported or shared.", style = MaterialTheme.typography.bodyMedium, modifier = Modifier.padding(horizontal = 16.dp)) }
            for (format in StampFormat.entries) item {
                ListItem(
                    headlineContent = { Text(format.title) },
                    supportingContent = { Text("[" + format.string(Instant.now(), "now") + "]") },
                    leadingContent = { RadioButton(s.stampFormat == format, null) },
                    modifier = Modifier.selectable(s.stampFormat == format, role = Role.RadioButton) { update { it.copy(stampFormat = format) } },
                )
            }
            item { Header("Widgets") }
            item { Text("Other names to type a widget by, separated by commas or spaces.", style = MaterialTheme.typography.bodyMedium, modifier = Modifier.padding(horizontal = 16.dp)) }
            for (macro in Macro.all) item(key = "alias-" + macro.name) {
                var value by remember(loaded == null) { mutableStateOf(s.widgetAliases[macro.name] ?: "") }
                OutlinedTextField(value, { v -> value = v; update { it.copy(widgetAliases = it.widgetAliases + (macro.name to v)) } },
                    label = { Text(":" + macro.name) }, placeholder = { Text("Aliases") }, singleLine = true,
                    modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 4.dp))
            }
            item { Box(Modifier.padding(bottom = 32.dp)) }
        }
    }
}

@Composable
internal fun Header(text: String) {
    Column(Modifier.padding(start = 16.dp, top = 24.dp, bottom = 8.dp)) {
        Text(text, style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.primary)
    }
}
