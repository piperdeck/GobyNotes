package app.gobynotes.android.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.staggeredgrid.LazyStaggeredGridScope
import androidx.compose.foundation.lazy.staggeredgrid.LazyVerticalStaggeredGrid
import androidx.compose.foundation.lazy.staggeredgrid.StaggeredGridCells
import androidx.compose.foundation.lazy.staggeredgrid.StaggeredGridItemSpan
import androidx.compose.foundation.lazy.staggeredgrid.items
import androidx.compose.foundation.text.input.clearText
import androidx.compose.foundation.text.input.rememberTextFieldState
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Menu
import androidx.compose.material.icons.filled.Star
import androidx.compose.material.icons.outlined.Archive
import androidx.compose.material.icons.outlined.Delete
import androidx.compose.material.icons.outlined.Palette
import androidx.compose.material.icons.outlined.Search
import androidx.compose.material.icons.outlined.StarBorder
import androidx.compose.material.icons.outlined.Tag
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.ExpandedFullScreenSearchBar
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.FabPosition
import androidx.compose.material3.HorizontalFloatingToolbar
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.IconToggleButton
import androidx.compose.material3.InputChip
import androidx.compose.material3.FloatingActionButtonDefaults
import androidx.compose.material3.FloatingToolbarDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.MediumFloatingActionButton
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SearchBar
import androidx.compose.material3.SearchBarDefaults
import androidx.compose.material3.SearchBarValue
import androidx.compose.material3.SnackbarDuration
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.SnackbarResult
import androidx.compose.material3.SwipeToDismissBox
import androidx.compose.material3.SwipeToDismissBoxValue
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.rememberSearchBarState
import androidx.compose.material3.rememberSwipeToDismissBoxState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import app.gobynotes.android.Library
import app.gobynotes.android.Prefs
import app.gobynotes.android.format.Note
import app.gobynotes.android.format.TagParser
import app.gobynotes.android.format.json
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch

/** All Notes: the open notes as cards, starred ones first, each group most recently changed first. */
@OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun HomeScreen(open: (String) -> Unit, openNew: (String) -> Unit, openDrawer: () -> Unit, hidden: String? = null) {
    val library = Library.shared
    val all by library.notes.collectAsState()
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val snackbar = remember { SnackbarHostState() }
    var tag by rememberSaveable { mutableStateOf<String?>(null) }
    var tagMenu by remember { mutableStateOf(false) }
    var selected by remember { mutableStateOf(setOf<String>()) }
    var colorDialog by remember { mutableStateOf(false) }
    val search = rememberSearchBarState()
    val query = rememberTextFieldState()

    val notes = remember(all, tag, hidden) {
        library.sorted(all.values.filter { it.isActive && it.id != hidden }).filter { note ->
            tag == null || library.tags(note.id).any { TagParser.key(it) == TagParser.key(tag!!) }
        }
    }
    val (starred, others) = remember(notes) { notes.partition { it.starred } }
    val picked = selected.mapNotNull { all[it] }
    fun plural(n: Int) = if (n == 1) "Note" else "$n notes"

    /** Saves a change made from here to each of `notes`, with Undo when there's a message. */
    fun change(notes: List<Note>, message: String?, changed: (Note) -> Note) {
        notes.forEach { library.save(changed(it)) }
        if (message != null) scope.launch {
            if (snackbar.showSnackbar(message, "Undo", duration = SnackbarDuration.Short) == SnackbarResult.ActionPerformed) notes.forEach(library::save)
        }
    }

    val inputField = @Composable {
        SearchBarDefaults.InputField(
            textFieldState = query, searchBarState = search, onSearch = {},
            placeholder = { Text("Search all notes") },
            leadingIcon = { Icon(Icons.Outlined.Search, null) },
            trailingIcon = if (search.currentValue == SearchBarValue.Expanded) { {
                IconButton({ if (query.text.isEmpty()) scope.launch { search.animateToCollapsed() } else query.clearText() }) { Icon(Icons.Filled.Close, "Clear") }
            } } else null,
        )
    }

    Scaffold(
        topBar = {
            TopAppBar(
                title = { SearchBar(search, inputField, Modifier.fillMaxWidth()) },
                navigationIcon = { IconButton(openDrawer) { Icon(Icons.Filled.Menu, "Menu") } },
                actions = {
                    if (selected.isEmpty()) Box {
                        IconToggleButton(tag != null, { tagMenu = true }) { Icon(Icons.Outlined.Tag, "Filter by tag") }
                        TagMenu(tagMenu, { tagMenu = false }) { tag = it }
                    }
                },
            )
        },
        floatingActionButtonPosition = FabPosition.End,
        floatingActionButton = {
            // While selecting, the actions with Cancel at their end, where the new-note button was.
            if (selected.isNotEmpty()) HorizontalFloatingToolbar(expanded = true, floatingActionButton = {
                FloatingToolbarDefaults.VibrantFloatingActionButton({ selected = emptySet() }) { Icon(Icons.Filled.Close, "Cancel") }
            }) {
                val allStarred = picked.all { it.starred }
                IconButton({ change(picked, null) { it.with("starred" to json(!allStarred)) } }) {
                    Icon(if (allStarred) Icons.Outlined.StarBorder else Icons.Filled.Star, if (allStarred) "Unstar" else "Star")
                }
                IconButton({ colorDialog = true }) { Icon(Icons.Outlined.Palette, "Color") }
                IconButton({ change(picked, "${plural(picked.size)} archived") { it.archived() }; selected = emptySet() }) { Icon(Icons.Outlined.Archive, "Archive") }
                IconButton({ change(picked, "${plural(picked.size)} moved to the trash") { it.trashed() }; selected = emptySet() }) { Icon(Icons.Outlined.Delete, "Delete") }
            } else MediumFloatingActionButton({
                scope.launch {
                    val s = Prefs.settings(context).first()
                    val note = Note.new(s.defaultColor, s.defaultFont, s.defaultFontSize)
                    library.save(note)
                    openNew(note.id)
                }
            }, Modifier.noteBounds("new")) { Icon(Icons.Filled.Add, "New note", Modifier.size(FloatingActionButtonDefaults.MediumIconSize)) }
        },
        snackbarHost = { SnackbarHost(snackbar) },
    ) { padding ->
        LazyVerticalStaggeredGrid(
            columns = StaggeredGridCells.Adaptive(168.dp),
            contentPadding = PaddingValues(start = 12.dp, end = 12.dp, top = padding.calculateTopPadding() + 12.dp, bottom = padding.calculateBottomPadding() + 104.dp),
            verticalItemSpacing = 12.dp,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
            // A tap on empty space ends selecting; taps on cards are theirs.
            modifier = Modifier.fillMaxSize().then(if (selected.isEmpty()) Modifier else Modifier.pointerInput(Unit) { detectTapGestures { selected = emptySet() } }),
        ) {
            tag?.let { t ->
                item(span = StaggeredGridItemSpan.FullLine) {
                    Box { InputChip(true, { tag = null }, label = { Text("#$t") }, trailingIcon = { Icon(Icons.Filled.Close, "Clear filter") }) }
                }
            }
            if (notes.isEmpty()) item(span = StaggeredGridItemSpan.FullLine) {
                Text(if (tag == null) "No notes yet. Tap + to write one." else "No notes match.",
                    style = MaterialTheme.typography.bodyLarge, modifier = Modifier.padding(20.dp))
            }
            val archive = { note: Note -> change(listOf(note), "Note archived") { it.archived() } }
            cards(starred, selected, { selected = it }, open, archive)
            // A full-width break, so the unstarred notes start below every starred one rather than filling in beside them.
            if (starred.isNotEmpty() && others.isNotEmpty()) item(span = StaggeredGridItemSpan.FullLine) { Spacer(Modifier.height(4.dp)) }
            cards(others, selected, { selected = it }, open, archive)
        }
    }

    // Search covers every note that isn't in the trash, archived ones included.
    ExpandedFullScreenSearchBar(search, inputField) {
        val terms = query.text.split(Regex("\\s+")).filter { it.isNotEmpty() }
        val found = if (terms.isEmpty()) emptyList() else library.sorted(library.search(terms, all.values.filter { !it.isTrashed }))
        LazyVerticalStaggeredGrid(
            columns = StaggeredGridCells.Adaptive(168.dp),
            contentPadding = PaddingValues(12.dp),
            verticalItemSpacing = 12.dp,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            if (terms.isNotEmpty() && found.isEmpty()) item(span = StaggeredGridItemSpan.FullLine) {
                Text("No notes match.", style = MaterialTheme.typography.bodyLarge, modifier = Modifier.padding(8.dp))
            }
            items(found, key = { it.id }) { note -> NoteCard(note, onClick = { open(note.id) }, onLongClick = {}) }
        }
    }

    BackHandler(selected.isNotEmpty()) { selected = emptySet() }
    if (colorDialog && picked.isNotEmpty()) AlertDialog({ colorDialog = false }, confirmButton = { TextButton({ colorDialog = false }) { Text("Done") } },
        title = { Text("Color") }, text = {
            ColorPicker(picked.map { it.color }.distinct().singleOrNull() ?: "") { c -> change(picked, null) { it.with("color" to json(c)) } }
        })
}

/** Note cards that open on a tap, start or extend a selection on a long press, and archive when swiped away (except while selecting). */
@OptIn(ExperimentalMaterial3Api::class)
private fun LazyStaggeredGridScope.cards(notes: List<Note>, selected: Set<String>, select: (Set<String>) -> Unit, open: (String) -> Unit, archive: (Note) -> Unit) {
    items(notes, key = { it.id }) { note ->
        val swipe = rememberSwipeToDismissBoxState()
        SwipeToDismissBox(swipe, backgroundContent = {}, gesturesEnabled = selected.isEmpty(), onDismiss = {
            if (it != SwipeToDismissBoxValue.Settled) archive(note)
        }) {
            fun toggle() = select(if (note.id in selected) selected - note.id else selected + note.id)
            NoteCard(note, note.id in selected, onClick = { if (selected.isEmpty()) open(note.id) else toggle() }, onLongClick = ::toggle, modifier = Modifier.noteBounds(note.id))
        }
    }
}
