package app.gobynotes.android.ui

import android.content.ActivityNotFoundException
import android.app.Activity
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.os.Build
import android.widget.Toast
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material.icons.automirrored.filled.ArrowRight
import androidx.compose.material.icons.filled.Check
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.FlexibleBottomAppBar
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.ListItem
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.ModalBottomSheet
import androidx.core.content.FileProvider
import java.io.File
import android.content.Intent
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import android.graphics.Typeface
import android.net.Uri
import android.util.TypedValue
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.wrapContentHeight
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.distinctUntilChanged
import androidx.compose.material.icons.outlined.PauseCircle
import androidx.compose.material.icons.outlined.CloudSync
import androidx.compose.material.icons.outlined.CloudOff
import androidx.compose.material.icons.outlined.CloudDone
import uniffi.goby_core.SyncStatus
import app.gobynotes.android.sync.Sync
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.automirrored.filled.Redo
import androidx.compose.material.icons.automirrored.filled.Undo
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
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material.icons.filled.Title
import androidx.compose.material.icons.outlined.Image
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.AssistChip
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.IconToggleButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Slider
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.IntState
import androidx.compose.runtime.snapshotFlow
import kotlinx.coroutines.flow.collectLatest
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalLifecycleOwner
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.viewinterop.AndroidView
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import app.gobynotes.android.AppSettings
import app.gobynotes.android.Library
import app.gobynotes.android.LinkFetcher
import app.gobynotes.android.Prefs
import app.gobynotes.android.editor.ChecklistView
import app.gobynotes.android.editor.EditorColors
import app.gobynotes.android.editor.NoteContent
import app.gobynotes.android.editor.NoteEditText
import app.gobynotes.android.editor.NoteScroller
import app.gobynotes.android.editor.ObjectSpan
import app.gobynotes.android.format.Macro
import app.gobynotes.android.format.keptOffset
import app.gobynotes.android.format.Markdown
import app.gobynotes.android.format.Marker
import app.gobynotes.android.format.Note
import app.gobynotes.android.format.NoteLinkTarget
import app.gobynotes.android.format.Obj
import app.gobynotes.android.format.TagParser
import app.gobynotes.android.format.json
import app.gobynotes.android.format.str
import app.gobynotes.android.format.title
import app.gobynotes.android.format.with
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.serialization.json.JsonObject
import uniffi.goby_core.EditInput

/** A note, full screen in its color. Archived and trashed notes open read-only, with Restore. */
@OptIn(ExperimentalMaterial3Api::class, ExperimentalFoundationApi::class)
@Composable
fun EditorScreen(id: String, back: () -> Unit, open: (String) -> Unit) {
    val library = Library.shared
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val dark = isSystemInDarkTheme()
    val settings by Prefs.settings(context).collectAsState(AppSettings())
    var note by remember { mutableStateOf(library.note(id)) }
    val current = note ?: run { LaunchedEffect(Unit) { back() }; return }
    // Sync (specs/apps/android.md, "Sync"): this person's role in the note, who else is in it, and whether it's paused.
    val account by Sync.account.collectAsState()
    val entries by Sync.notes.collectAsState()
    val allPeers by Sync.peers.collectAsState()
    val pausedNotes by Sync.paused.collectAsState()
    val syncStatus by Sync.status.collectAsState()
    val role = entries[id.uppercase()]?.role
    val viewer = role == "viewer"
    val paused = id.uppercase() in pausedNotes
    val peers = if (paused) emptyList() else allPeers[id.uppercase()].orEmpty()
    val readOnly = !current.isActive || viewer
    // Counts of the editor's changes and selection changes: read only where they're needed (the toolbar, the lists
    // above the keyboard, the save, presence), so a keystroke doesn't compose the whole screen again.
    val changes = remember { mutableIntStateOf(0) }
    val selection = remember { mutableIntStateOf(0) }
    var received by remember { mutableIntStateOf(0) }
    var history by remember { mutableIntStateOf(0) }
    var menu by remember { mutableStateOf(false) }
    var dialog by remember { mutableStateOf<String?>(null) }
    var editing by remember { mutableStateOf<ObjectSpan?>(null) }
    var widgetOptions by remember { mutableStateOf<ObjectSpan?>(null) }
    var stampSheet by remember { mutableStateOf<ObjectSpan?>(null) }
    var imageSheet by remember { mutableStateOf<ObjectSpan?>(null) }
    var tableEditing by remember { mutableStateOf<ObjectSpan?>(null) }
    var checklistOptions by remember { mutableStateOf<ChecklistView?>(null) }
    var doneOptions by remember { mutableStateOf<ChecklistView?>(null) }
    val paper = Palette.note(current.color, dark)
    val ink = Palette.onNote(dark)
    val markdown = Markdown(settings.stampFormat, noteTitle = { t -> library.note(t.note)?.let { library.label(it.id) } })

    val editor = remember {
        NoteEditText(context).apply {
            highlightColor = { Palette.highlight(it, dark) }
            this.library = library.core
            // Before the editor opens: opened with smart checklists off, it would take the note's Done sections apart,
            // and setting them on afterwards would put them back, writing both (doubling lines when two devices open it).
            smartChecklists = current.json.bool("smartChecklists") ?: settings.smartChecklists
            load(current)
            onChanged = { changes.intValue++ }
            onSelection = { selection.intValue++ }
            onHistory = { history++ }
            markClipboardSeen()
        }
    }
    val scroller = remember { NoteScroller(context, editor) }
    // What's being typed in, which the toolbar acts on: the note's text, or a checklist widget's list.
    var typing by remember { mutableStateOf(editor) }

    // The note as the editor last wrote it, which is what writing it again would give.
    val written = remember { arrayOfNulls<Note>(1) }

    /** Takes the editor's text into the note and saves it, if anything changed. */
    fun save(change: (Note) -> Note = { it }) {
        val base = note ?: return
        // The keyboard re-sends text it hasn't changed, and the editor writes ranges in its own order: the
        // note only changes when what the editor holds differs from the note as the editor would write it (the
        // note itself, when it was the editor's: making it again costs a long note tens of milliseconds a save).
        val fromEditor = if (readOnly) base else editor.content(base)
        val unchanged = fromEditor == base || (base !== written[0] && fromEditor == NoteContent.note(base, NoteContent.editable(base) { 0 }))
        val edited = change(if (unchanged) base else fromEditor)
        if (edited == base) return
        note = edited.modified()
        written[0] = note
        editor.trace("save: ${note!!.text.length} characters")
        library.save(note!!)
    }

    fun leave() {
        save()
        // A new note left empty goes away again.
        note?.let { if (library.summary(it.id)?.isBlank != false && it.customTitle.isBlank() && it.createdAt == it.modifiedAt) library.delete(it.id) }
        back()
    }

    // While others are in the note, changes go up about every 100 ms (specs/features/live-editing.md).
    // The library's editor writes what's typed itself: a pause only sets modifiedAt, off the main thread (touch).
    val saveNow by rememberUpdatedState { if (editor.isBound && !readOnly) library.touch(id) else save() }
    val othersHere by rememberUpdatedState(peers.isNotEmpty())
    LaunchedEffect(Unit) {
        snapshotFlow { changes.intValue }.collectLatest { if (it > 0) { delay(if (othersHere) 100 else 500); saveNow() } }
    }
    // Changes from elsewhere go into the open note in place. Before they're read, what's waiting here is saved, so the
    // two merge; text typed in the moment between that save and the change arriving is typed again into it.
    // shortcut: only text is carried over that way, not a style changed in that moment, and keys arriving in bursts of
    // a few milliseconds (adb's `input text`) can still lose one on a Pixel 8 Pro, though typing at a person's pace
    // didn't; put changes in as edits of the text (as the Mac's NoteTextView+Changes does) when the editing rules move
    // into the core (rust-core step 8).
    DisposableEffect(id) {
        // Sync saves what's waiting before it takes a change in: the library's editor has written it all already, and
        // a save there would hold the main thread for sync's (and sync for it).
        if (!editor.isBound) Sync.flushers[id] = { save() }
        onDispose { Sync.flushers.remove(id); Sync.leave(id); editor.close() }
    }
    LaunchedEffect(id) {
        library.notes.map { it[id] }.distinctUntilChanged().collect { stored ->
            if (stored == note) return@collect
            val saved = note?.text
            // (Only an editor that isn't the library's needs what was typed meanwhile: the library's has it already.)
            val typed = if (saved != null && stored != null && !readOnly && !editor.isBound) editor.content(note!!).text.takeIf { it != saved } else null
            note = stored
            if (stored == null) return@collect
            editor.loadFromElsewhere(stored, typed?.let { app.gobynotes.android.format.retype(saved!!, it, stored.text) })
            received++
        }
    }
    // Cursors are sent and read as offsets in the note's text, against the note as last saved or received, which is
    // what the others have seen: typing here that hasn't gone up yet is left out of what's sent, and others' cursors are
    // moved along by it.
    val currentNote by rememberUpdatedState(note)
    LaunchedEffect(role, note) {
        val synced = note?.text ?: return@LaunchedEffect
        snapshotFlow { selection.intValue }.collect {
            val now = editor.text.toString()
            fun at(i: Int) = keptOffset(now, synced, i)
            // Typing in a checklist widget is being at the widget.
            val (a, b) = editor.editingChecklist?.at?.let { it to it + 1 } ?: (editor.selectionStart to editor.selectionEnd)
            Sync.present(id, listOf(at(a) until at(b)))
        }
    }
    // Read again when the note changes elsewhere, since others' cursors moved with their own changes; not when it's
    // saved here, since what they sent was about the note before it.
    LaunchedEffect(peers, received) {
        val synced = currentNote?.text ?: return@LaunchedEffect
        val now = editor.text.toString()
        fun at(i: UInt) = keptOffset(synced, now, i.toInt())
        editor.remoteCursors = peers.flatMap { p ->
            val color = runCatching { android.graphics.Color.parseColor(p.user.color) }.getOrDefault(android.graphics.Color.GRAY)
            p.ranges.map { r -> at(r.location).let { a -> NoteEditText.RemoteCursor(a, at(r.location + r.length) - a, color) } }
        }
    }
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    DisposableEffect(lifecycle) {
        // `:paste` widgets write what was copied elsewhere when the note comes back, and copies made while it's open.
        val clipboard = context.getSystemService(ClipboardManager::class.java)
        val clipListener = ClipboardManager.OnPrimaryClipChangedListener { editor.checkClipboard() }
        clipboard.addPrimaryClipChangedListener(clipListener)
        val observer = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_STOP) save()
            if (event == Lifecycle.Event.ON_RESUME) editor.checkClipboard()
        }
        lifecycle.addObserver(observer)
        onDispose {
            lifecycle.removeObserver(observer); clipboard.removePrimaryClipChangedListener(clipListener); save()
            // The editor's view goes away while it has the keyboard, which would otherwise stay up over the next screen.
            (context as? Activity)?.window?.let { WindowCompat.getInsetsController(it, it.decorView).hide(WindowInsetsCompat.Type.ime()) }
        }
    }
    androidx.activity.compose.BackHandler { leave() }

    editor.apply {
        this.readOnly = readOnly
        // Setting a key listener resets the input type, so only ever take it away (for archived notes).
        if (readOnly && keyListener != null) keyListener = null
        autoPairs = settings.autoPairs
        if (stickyHeadings != settings.stickyHeadings) stickyHeadings = settings.stickyHeadings
        autoChecklistWidgets = settings.autoChecklistWidgets
        onEditing = { typing = it; selection.intValue++ }
        onChecklistOptions = { checklistOptions = it }
        onDoneOptions = { doneOptions = it }
        stickyBackground = paper.toArgb()
        // Only set what changed: resetting the font, size or spacing lays the text out again, which ends a selection
        // and its handles, and this runs on every selection change.
        if (currentTextColor != ink.toArgb()) setTextColor(ink.toArgb())
        if (currentHintTextColor != ink.copy(alpha = 0.5f).toArgb()) setHintTextColor(ink.copy(alpha = 0.5f).toArgb())
        if (hint != "Note") hint = "Note"
        val face = when (current.font) { "serif" -> Typeface.SERIF; "mono" -> Typeface.MONOSPACE; else -> Typeface.SANS_SERIF }
        if (typeface != face) typeface = face
        val size = TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_SP, current.fontSize.toFloat(), resources.displayMetrics)
        if (textSize != size) setTextSize(TypedValue.COMPLEX_UNIT_SP, current.fontSize.toFloat())
        // Extra room between lines as a fixed amount: a multiplier would also stretch an image's line by a quarter of its height.
        val spacing = size * 0.3f
        if (lineSpacingExtra != spacing || lineSpacingMultiplier != 1f) setLineSpacing(spacing, 1f)
        highlightColor = { Palette.highlight(it, dark) }
        val accent = MaterialTheme.colorScheme.primary.toArgb()
        val colors = EditorColors(
            onNote = ink.toArgb(), muted = ink.copy(alpha = 0.6f).toArgb(), outline = ink.copy(alpha = 0.3f).toArgb(),
            tonal = ink.copy(alpha = 0.09f).toArgb(), accent = accent, code = ink.copy(alpha = 0.06f).toArgb(),
            disabled = ink.copy(alpha = 0.38f).toArgb(), divider = ink.copy(alpha = 0.14f).toArgb())
        // The styler puts colors into the spans it makes, and the note was styled when the editor was made, before
        // these were known (or before dark mode changed): styled again with them.
        if (renderer.colors != colors) { renderer.colors = colors; restyle() }
        renderer.noteTitle = { library.note(it)?.let { n -> library.label(n.id) } }
        onLinkTap = { url ->
            val target = NoteLinkTarget.parse(url)
            if (target != null) { save(); if (library.note(target.note) != null) open(target.note) }
            else try { context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url))) } catch (_: ActivityNotFoundException) {}
        }
        onObjectLongPress = { if (!readOnly) { if (it.obj is Obj.Widget && it.obj.json.str("kind") in listOf("sum", "count", "math", "paste")) widgetOptions = it
            else if (it.obj is Obj.Stamp) stampSheet = it else if (it.obj is Obj.Image) imageSheet = it
            else if (it.obj is Obj.Table) tableEditing = it else editing = it } }
        onWidgetTap = { widgetOptions = it }
        onStampTap = { stampSheet = it }
        onTableTap = { tableEditing = it }
        onLinkShortcut = { dialog = "link" }
        onPasteWidgetAdded = {
            val prefs = context.getSharedPreferences("once", Context.MODE_PRIVATE)
            if (!prefs.getBoolean("pasteExplained", false)) { prefs.edit().putBoolean("pasteExplained", true).apply(); dialog = "pasteExplained" }
        }
        stampFormat = settings.stampFormat
        aliases = Macro.aliases(settings.widgetAliases)
        onPasteURL = { span -> fetch(editor, span, scope) }
        styleChecklists()
    }
    // What was shared to Goby for this note goes in at its end, as an edit that can be undone.
    val incoming by library.incoming.collectAsState()
    LaunchedEffect(incoming) {
        val shared = incoming?.takeIf { it.note == id && !readOnly } ?: return@LaunchedEffect
        library.incoming.value = null
        shared.text?.takeIf { it.isNotBlank() }?.let { text ->
            val url = NoteEditText.webURL(text)
            editor.moveToEnd()
            if (url != null) editor.insertObject(Obj.Link(JsonObject(mapOf("url" to json(url), "title" to json(""))))).let { if (it != null) fetch(editor, it, scope) }
            else editor.appendText(text)
        }
        for (file in shared.images) { editor.moveToEnd(); editor.insertObject(Obj.Image(JsonObject(mapOf("file" to json(file), "alignment" to json("left"))))) }
    }
    LaunchedEffect(settings.spellCheck) { editor.setSpellCheck(settings.spellCheck); editor.styleChecklists() }

    val imagePicker = rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia()) { uri ->
        uri ?: return@rememberLauncherForActivityResult
        val file = library.addImage(context, uri) ?: return@rememberLauncherForActivityResult
        typing.insertObject(Obj.Image(JsonObject(mapOf("file" to json(file), "alignment" to json("left")))))
    }

    Column(Modifier.fillMaxSize().background(paper).imePadding()) {
        TopAppBar(
            colors = TopAppBarDefaults.topAppBarColors(containerColor = paper, titleContentColor = ink, navigationIconContentColor = ink, actionIconContentColor = ink),
            navigationIcon = { IconButton(::leave) { Icon(Icons.AutoMirrored.Filled.ArrowBack, "Back") } },
            title = {
                Text(current.title, maxLines = 1, overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp).clickable(enabled = !readOnly) { dialog = "title" }.wrapContentHeight(Alignment.CenterVertically))
            },
            actions = {
                // The sync indicator: who else is here, or a faint icon; choosing it pauses or resumes the note here.
                if (account != null && (role != null || paused)) {
                    IconButton({ Sync.setPaused(id, !paused) }) {
                        if (peers.isNotEmpty()) Row(horizontalArrangement = Arrangement.spacedBy((-8).dp)) { for (p in peers.take(3)) Avatar(p.user, 24) }
                        else {
                            val (icon, words) = when {
                                paused -> Icons.Outlined.PauseCircle to "Paused"
                                syncStatus is SyncStatus.Connected -> Icons.Outlined.CloudDone to "Connected"
                                syncStatus is SyncStatus.Connecting -> Icons.Outlined.CloudSync to "Syncing"
                                else -> Icons.Outlined.CloudOff to "Disconnected"
                            }
                            Icon(icon, "$words. Choose to ${if (paused) "resume" else "pause"} syncing this note.", tint = ink.copy(alpha = 0.45f))
                        }
                    }
                }
                if (!readOnly) {
                    IconButton(editor::undo, enabled = history >= 0 && editor.canUndo) { Icon(Icons.AutoMirrored.Filled.Undo, "Undo") }
                    IconButton(editor::redo, enabled = history >= 0 && editor.canRedo) { Icon(Icons.AutoMirrored.Filled.Redo, "Redo") }
                }
                Box {
                    IconButton({ menu = true }) { Icon(Icons.Filled.MoreVert, "More") }
                    DropdownMenu(menu, { menu = false }) {
                        @Composable fun item(label: String, enabled: Boolean = true, trailing: (@Composable () -> Unit)? = null, action: () -> Unit) =
                            DropdownMenuItem(text = { Text(label) }, onClick = { menu = false; action() }, enabled = enabled, trailingIcon = trailing)
                        @Composable fun label(text: String) = Text(text, style = MaterialTheme.typography.labelMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(start = 12.dp, top = 8.dp, bottom = 4.dp))
                        if (viewer && current.isActive) {
                            item("Share…") { dialog = "share" }
                            item("Export…") { dialog = "export" }
                        } else if (readOnly) {
                            item("Restore") { save { it.restored() }; back() }
                            item("Delete permanently") { dialog = "deleteForever" }
                            HorizontalDivider()
                            item("Export…") { save(); dialog = "export" }
                        } else {
                            item("Set title") { dialog = "title" }
                            item(if (current.starred) "Unstar" else "Star") { save { it.with("starred" to json(!it.starred)) } }
                            HorizontalDivider()
                            label("Font")
                            for ((key, name) in listOf("sans" to "Sans serif", "serif" to "Serif", "mono" to "Mono")) {
                                DropdownMenuItem(text = { Text(name) }, onClick = { save { it.with("font" to json(key)) } },
                                    trailingIcon = if (current.font == key) { { Icon(Icons.Filled.Check, "Current") } } else null)
                            }
                            item("Text size…") { dialog = "size" }
                            HorizontalDivider()
                            label("Color")
                            Box(Modifier.padding(horizontal = 8.dp).widthIn(max = 264.dp)) { ColorPicker(current.color) { c -> save { it.with("color" to json(c)) } } }
                            HorizontalDivider(Modifier.padding(top = 8.dp))
                            item("Copy link to this note") {
                                val clipboard = context.getSystemService(ClipboardManager::class.java)
                                clipboard.setPrimaryClip(ClipData.newPlainText("Note link", "goby://note/${current.id}"))
                                // Android 13 and later confirm a copy themselves.
                                if (Build.VERSION.SDK_INT < 33) Toast.makeText(context, "Link copied", Toast.LENGTH_SHORT).show()
                            }
                            item("Export…") { save(); dialog = "export" }
                            if (account != null) item("Share…") { save(); dialog = "share" }
                            val list = typing.checklist
                            if (list != null) item("Dissolve checklist widget") { list.dissolve() }
                            else item("Make checklist widget", enabled = editor.isInChecklist) { editor.perform(EditInput.MakeChecklist) }
                            HorizontalDivider()
                            item("Archive") { save { it.archived() }; back() }
                            item("Move to trash") { save { it.trashed() }; back() }
                        }
                    }
                }
            },
        )
        // Compose doesn't clip a view to its bounds: without this the note would show over the app bar as it scrolls.
        AndroidView({ scroller }, Modifier.weight(1f).fillMaxWidth().padding(end = 8.dp).clipToBounds())
        if (!readOnly) {
            Suggestions(typing, selection) { TagSuggestions(typing, selection) }
            Toolbar(typing, selection, linkDialog = { dialog = "link" }, image = {
                imagePicker.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly))
            })
        } else Box(Modifier.navigationBarsPadding())
    }

    when (dialog) {
        "share" -> SharePanel(id) { dialog = null }
        "title" -> TextDialog("Title", current.customTitle, "Leave empty for no title", { dialog = null }) { t ->
            save { it.with("customTitle" to json(t.trim())) }
        }
        "export" -> ModalBottomSheet({ dialog = null }) {
            Text("Export as", style = MaterialTheme.typography.titleMedium, modifier = Modifier.padding(start = 24.dp, bottom = 8.dp))
            for ((name, ext) in listOf("Markdown" to "md", "Plain text" to "txt")) {
                ListItem(headlineContent = { Text(name) }, supportingContent = { Text(".$ext") },
                    modifier = Modifier.clickable { dialog = null; share(context, note!!, markdown, ext) })
            }
            Box(Modifier.padding(bottom = 24.dp))
        }
        "size" -> AlertDialog({ dialog = null }, confirmButton = { TextButton({ dialog = null }) { Text("Done") } }, title = { Text("Text size") }, text = {
            Column {
                Text("${current.fontSize.toInt()} pt")
                Slider(current.fontSize.toFloat(), { v -> save { it.with("fontSize" to json(v.toInt().toDouble())) } }, valueRange = 10f..36f)
            }
        })
        "link" -> LinkDialog(null, { dialog = null }) { url, title ->
            val span = typing.insertObject(Obj.Link(JsonObject(mapOf("url" to json(url), "title" to json(title)))))
            if (title.isBlank() && span != null) fetch(editor, span, scope)
        }
        "pasteExplained" -> AlertDialog({ dialog = null }, title = { Text("Paste widget") },
            text = { Text("Android only lets Goby read the clipboard while this note is open. Copy something in another app, come back to this note, and it's written here.") },
            confirmButton = { TextButton({ dialog = null }) { Text("OK") } })
        "deleteForever" -> AlertDialog({ dialog = null }, title = { Text("Delete this note permanently?") }, text = { Text("This can't be undone.") },
            confirmButton = { TextButton({ dialog = null; library.delete(current.id); back() }) { Text("Delete") } },
            dismissButton = { TextButton({ dialog = null }) { Text("Cancel") } })
    }
    tableEditing?.let { span -> TableEditor(editor, span, settings) { tableEditing = null } }
    imageSheet?.let { ImageSheet(editor.owner(it), it) { imageSheet = null } }
    checklistOptions?.let { view -> Actions("Checklist", { checklistOptions = null },
        (if (view.hasDoneSection) "Remove the Done section" else "Show a Done section") to view::toggleDoneSection,
        "Dissolve checklist widget" to view::dissolve) }
    doneOptions?.let { view -> Actions("Done", { doneOptions = null }, "Uncheck all items" to view::uncheckAll, "Delete checked items" to view::deleteAll) }
    stampSheet?.let { StampSheet(editor.owner(it), it, settings.stampFormat) { stampSheet = null } }
    widgetOptions?.let { WidgetOptionsSheet(editor, it) { widgetOptions = null } }
    editing?.let { span ->
        val obj = span.obj
        if (obj is Obj.Link) LinkDialog(obj.json, { editing = null }, remove = { editor.owner(span).remove(span) }) { url, title ->
            editor.owner(span).update(span, obj.json.with("url" to json(url), "title" to json(title)))
        } else AlertDialog({ editing = null }, title = { Text(objectName(obj)) },
            text = { Text("Editing this comes in a later version of Goby for Android.") },
            confirmButton = { TextButton({ editing = null }) { Text("Done") } },
            dismissButton = { TextButton({ editor.owner(span).remove(span); editing = null }) { Text("Remove") } })
    }
}

/** A sheet of things to do. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun Actions(title: String, dismiss: () -> Unit, vararg actions: Pair<String, () -> Unit>) = ModalBottomSheet(dismiss) {
    Text(title, style = MaterialTheme.typography.titleMedium, modifier = Modifier.padding(start = 24.dp, bottom = 8.dp))
    for ((name, action) in actions) ListItem(headlineContent = { Text(name) },
        colors = ListItemDefaults.colors(containerColor = Color.Transparent), modifier = Modifier.clickable { dismiss(); action() })
    Box(Modifier.padding(bottom = 24.dp))
}

private fun objectName(o: Obj) = when (o) {
    is Obj.Image -> "Image"; is Obj.Table -> "Table"; is Obj.Stamp -> "Date stamp"; is Obj.Widget -> "Widget"; is Obj.Check -> "Checklist"; is Obj.Link -> "Link"; is Obj.Tag -> "Tag"
}

/**
 * Writes the note in the chosen format and hands it to Android's share sheet. Plain text is the same Markdown in a
 * `.txt` file, as the Mac exports it.
 */
private fun share(context: Context, note: Note, markdown: Markdown, ext: String) {
    val dir = File(context.cacheDir, "exports").apply { deleteRecursively(); mkdirs() }
    val file = File(dir, Library.shared.label(note.id).ifEmpty { "Note" }.take(60).replace(Regex("[/\\\\:]"), "-") + ".$ext")
    file.writeText(markdown.export(note))
    val uri = FileProvider.getUriForFile(context, context.packageName + ".files", file)
    val send = Intent(Intent.ACTION_SEND).setType(if (ext == "md") "text/markdown" else "text/plain")
        .putExtra(Intent.EXTRA_STREAM, uri).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
    context.startActivity(Intent.createChooser(send, null))
}

/** Fetches a link's title and icon, and puts them in its chip. */
private fun fetch(editor: NoteEditText, span: ObjectSpan, scope: kotlinx.coroutines.CoroutineScope) {
    val url = span.obj.json.str("url") ?: return
    scope.launch {
        val page = LinkFetcher.fetch(url)
        val json = span.obj.json
        if (page.title == null && page.icon == null) return@launch
        editor.owner(span).update(span, json.with(
            "title" to (if ((json.str("title") ?: "").isBlank() && page.title != null) json(page.title) else json["title"]),
            "icon" to (page.icon?.let { json(it) } ?: json["icon"])), step = false)
    }
}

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
private fun TagSuggestions(editor: NoteEditText, selection: IntState) {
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

@Composable
private fun TextDialog(title: String, initial: String, hint: String, dismiss: () -> Unit, done: (String) -> Unit) {
    var value by remember { mutableStateOf(initial) }
    AlertDialog(dismiss, title = { Text(title) }, text = { OutlinedTextField(value, { value = it }, placeholder = { Text(hint) }, singleLine = true) },
        confirmButton = { TextButton({ done(value); dismiss() }) { Text("Save") } }, dismissButton = { TextButton(dismiss) { Text("Cancel") } })
}

/** Adds a link, or edits one: its address and title. */
@Composable
private fun LinkDialog(link: JsonObject?, dismiss: () -> Unit, remove: (() -> Unit)? = null, done: (String, String) -> Unit) {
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
