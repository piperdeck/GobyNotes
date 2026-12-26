package app.gobynotes.android.ui

import android.util.Log
import android.widget.Toast
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.staggeredgrid.LazyVerticalStaggeredGrid
import androidx.compose.foundation.lazy.staggeredgrid.StaggeredGridCells
import androidx.compose.foundation.lazy.staggeredgrid.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Menu
import androidx.compose.material.icons.filled.Restore
import androidx.compose.material.icons.outlined.Delete
import androidx.compose.material.icons.outlined.FileDownload
import androidx.compose.material.icons.outlined.Search
import androidx.compose.material.icons.outlined.Tag
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.documentfile.provider.DocumentFile
import app.gobynotes.android.AppSettings
import app.gobynotes.android.Library
import app.gobynotes.android.Prefs
import app.gobynotes.android.format.Markdown
import app.gobynotes.android.format.TagParser
import app.gobynotes.android.format.title
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** Archived notes, newest first, or the trash. Tap to read; long-press to select several. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ArchiveScreen(trash: Boolean, open: (String) -> Unit, openDrawer: () -> Unit) {
    val library = Library.shared
    val all by library.notes.collectAsState()
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val settings by Prefs.settings(context).collectAsState(AppSettings())
    var searching by rememberSaveable { mutableStateOf(false) }
    var query by rememberSaveable { mutableStateOf("") }
    var tag by rememberSaveable { mutableStateOf<String?>(null) }
    var tagMenu by remember { mutableStateOf(false) }
    var selected by remember { mutableStateOf(setOf<String>()) }
    var confirm by remember { mutableStateOf(false) }

    val terms = query.split(Regex("\\s+")).filter { it.isNotEmpty() }
    val shown = remember(all, trash, tag) {
        all.values.filter { if (trash) it.isTrashed else it.isArchived }
            .map { it to (if (trash) it.trashedAt else it.archivedAt) }.sortedByDescending { it.second }.map { it.first }
            .filter { tag == null || Library.shared.tags(it.id).any { t -> TagParser.key(t) == TagParser.key(tag!!) } }
    }
    val notes = if (terms.isEmpty()) shown else Library.shared.search(terms, shown)

    val exportTo = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocumentTree()) { uri ->
        val folder = uri?.let { DocumentFile.fromTreeUri(context, it) } ?: return@rememberLauncherForActivityResult
        val markdown = Markdown(settings.stampFormat)
        val exported = selected.mapNotNull { all[it] }
        selected = emptySet()
        scope.launch {
            val failed = withContext(Dispatchers.IO) {
                exported.count { note ->
                    runCatching {
                        val file = folder.createFile("text/markdown", exportName(note.id) + ".md")!!
                        context.contentResolver.openOutputStream(file.uri)!!.use { it.write(markdown.export(note).toByteArray()) }
                    }.onFailure { Log.w("Goby", "Note ${note.id} not exported", it) }.isFailure
                }
            }
            if (failed > 0) Toast.makeText(context, "Couldn't export ${if (failed == 1) "1 note" else "$failed notes"}", Toast.LENGTH_LONG).show()
        }
    }

    Scaffold(topBar = {
        Column {
            if (selected.isEmpty()) TopAppBar(
                title = { Text(if (trash) "Trash" else "Archive") },
                navigationIcon = { IconButton(openDrawer) { Icon(Icons.Filled.Menu, "Menu") } },
                actions = {
                    IconButton({ searching = !searching; if (!searching) query = "" }) { Icon(if (searching) Icons.Filled.Close else Icons.Outlined.Search, "Search") }
                    Box {
                        IconButton({ tagMenu = true }) { Icon(Icons.Outlined.Tag, "Filter by tag") }
                        TagMenu(tagMenu, { tagMenu = false }) { tag = it }
                    }
                },
            ) else TopAppBar(
                title = { Text("${selected.size} selected") },
                navigationIcon = { IconButton({ selected = emptySet() }) { Icon(Icons.Filled.Close, "Clear selection") } },
                actions = {
                    IconButton({ selected.forEach { id -> all[id]?.let { library.save(it.restored()) } }; selected = emptySet() }) { Icon(Icons.Filled.Restore, "Restore") }
                    IconButton({ exportTo.launch(null) }) { Icon(Icons.Outlined.FileDownload, "Export as Markdown") }
                    IconButton({ confirm = true }) { Icon(Icons.Outlined.Delete, "Delete permanently") }
                },
            )
            if (searching) SearchField(query, { query = it })
        }
    }) { padding ->
        if (notes.isEmpty()) Box(Modifier.padding(padding).padding(32.dp)) {
            Text(if (trash) "The trash is empty. Notes stay here for 30 days." else "No archived notes.", style = MaterialTheme.typography.bodyLarge)
        }
        LazyVerticalStaggeredGrid(
            columns = StaggeredGridCells.Adaptive(168.dp),
            contentPadding = PaddingValues(start = 12.dp, end = 12.dp, top = padding.calculateTopPadding() + 4.dp, bottom = padding.calculateBottomPadding() + 24.dp),
            verticalItemSpacing = 12.dp, horizontalArrangement = Arrangement.spacedBy(12.dp), modifier = Modifier.fillMaxSize(),
        ) {
            items(notes, key = { it.id }) { note ->
                fun toggle() { selected = if (note.id in selected) selected - note.id else selected + note.id }
                NoteCard(note, selected = note.id in selected, onClick = { if (selected.isEmpty()) open(note.id) else toggle() }, onLongClick = ::toggle, modifier = Modifier.noteBounds(note.id))
            }
        }
    }

    if (confirm) AlertDialog({ confirm = false },
        title = { Text(if (selected.size == 1) "Delete this note permanently?" else "Delete ${selected.size} notes permanently?") },
        text = { Text("This can't be undone.") },
        confirmButton = { TextButton({ selected.forEach(library::delete); selected = emptySet(); confirm = false }) { Text("Delete") } },
        dismissButton = { TextButton({ confirm = false }) { Text("Cancel") } })
}
