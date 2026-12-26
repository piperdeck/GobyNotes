package app.gobynotes.android.ui

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.filled.Title
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import app.gobynotes.android.format.str
import app.gobynotes.android.format.title
import kotlinx.serialization.json.JsonObject

/** A sheet of things to do. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun Actions(title: String, dismiss: () -> Unit, vararg actions: Pair<String, () -> Unit>) = ModalBottomSheet(dismiss) {
    Text(title, style = MaterialTheme.typography.titleMedium, modifier = Modifier.padding(start = 24.dp, bottom = 8.dp))
    for ((name, action) in actions) SheetItem(name) { dismiss(); action() }
    Box(Modifier.padding(bottom = 24.dp))
}

@Composable
internal fun TextDialog(title: String, initial: String, hint: String, dismiss: () -> Unit, done: (String) -> Unit) {
    var value by remember { mutableStateOf(initial) }
    AlertDialog(dismiss, title = { Text(title) }, text = { OutlinedTextField(value, { value = it }, placeholder = { Text(hint) }, singleLine = true) },
        confirmButton = { TextButton({ done(value); dismiss() }) { Text("Save") } }, dismissButton = { TextButton(dismiss) { Text("Cancel") } })
}

/** Adds a link, or edits one: its address and title. */
@Composable
internal fun LinkDialog(link: JsonObject?, dismiss: () -> Unit, remove: (() -> Unit)? = null, done: (String, String) -> Unit) {
    var url by remember { mutableStateOf(link?.str("url") ?: "") }
    var title by remember { mutableStateOf(link?.str("title") ?: "") }
    AlertDialog(dismiss, title = { Text(if (link == null) "Add link" else "Edit link") }, text = {
        Column {
            OutlinedTextField(url, { url = it }, label = { Text("Address") }, singleLine = true)
            OutlinedTextField(title, { title = it }, label = { Text("Title") }, placeholder = { Text("From the page") }, singleLine = true,
                modifier = Modifier.padding(top = 8.dp))
        }
    }, confirmButton = {
        TextButton({ if (url.isNotBlank()) done(if (url.contains("://")) url.trim() else "https://" + url.trim(), title); dismiss() }) { Text("Save") }
    }, dismissButton = {
        Row {
            if (remove != null) TextButton({ remove(); dismiss() }) { Text("Remove") }
            TextButton(dismiss) { Text("Cancel") }
        }
    })
}
