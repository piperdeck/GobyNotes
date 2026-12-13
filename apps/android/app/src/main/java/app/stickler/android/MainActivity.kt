package app.stickler.android

import android.content.Intent
import android.net.Uri
import android.os.Build
import androidx.compose.foundation.clickable
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.filled.Add
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ListItem
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.style.TextOverflow
import androidx.core.content.IntentCompat
import app.stickler.android.format.Note
import app.stickler.android.format.label
import app.stickler.android.sync.Sync
import kotlinx.coroutines.flow.first
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.StickyNote2
import androidx.compose.material.icons.outlined.Archive
import androidx.compose.material.icons.outlined.Delete
import androidx.compose.material.icons.outlined.Settings
import androidx.compose.material3.DrawerValue
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalDrawerSheet
import androidx.compose.material3.ModalNavigationDrawer
import androidx.compose.material3.NavigationDrawerItem
import androidx.compose.material3.NavigationDrawerItemDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.rememberDrawerState
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.dynamicDarkColorScheme
import androidx.compose.material3.dynamicLightColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.ExperimentalSharedTransitionApi
import androidx.compose.animation.SharedTransitionLayout
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.CompositionLocalProvider
import app.stickler.android.ui.LocalScreenVisibility
import app.stickler.android.ui.LocalSharedTransition
import app.stickler.android.ui.noteBounds
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import app.stickler.android.ui.ArchiveScreen
import app.stickler.android.ui.EditorScreen
import app.stickler.android.ui.HomeScreen
import app.stickler.android.ui.SettingsScreen
import app.stickler.android.ui.SyncScreen

/** Text and images shared to Stickler from another app, waiting for the user to pick a note for them. */
data class Shared(val text: String?, val images: List<String>)

class MainActivity : ComponentActivity() {
    private val shared = mutableStateOf<Shared?>(null)

    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)
        Library.init(applicationContext)
        Sync.init(applicationContext)
        if (savedInstanceState == null) receive(intent)
        setContent { SticklerTheme { App(shared.value) { shared.value = null } } }
    }

    override fun onResume() {
        super.onResume()
        // Android can't keep the connection in the background: coming back catches up.
        Sync.syncNow()
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        receive(intent)
    }

    /** Takes in what was shared: its text (with a subject, if any, above it) and copies of its images, read while Android lets us. */
    private fun receive(intent: Intent?) {
        intent ?: return
        if (intent.action != Intent.ACTION_SEND && intent.action != Intent.ACTION_SEND_MULTIPLE) return
        val uris = if (intent.action == Intent.ACTION_SEND_MULTIPLE) IntentCompat.getParcelableArrayListExtra(intent, Intent.EXTRA_STREAM, Uri::class.java).orEmpty()
            else listOfNotNull(IntentCompat.getParcelableExtra(intent, Intent.EXTRA_STREAM, Uri::class.java))
        val images = if (intent.type?.startsWith("image/") == true) uris.mapNotNull { Library.shared.addImage(this, it) } else emptyList()
        val text = intent.getStringExtra(Intent.EXTRA_TEXT)
        val subject = intent.getStringExtra(Intent.EXTRA_SUBJECT)?.takeIf { it.isNotBlank() && text?.contains(it) != true }
        val all = listOfNotNull(subject, text).joinToString("\n").ifBlank { null }
        if (all != null || images.isNotEmpty()) shared.value = Shared(all, images)
    }
}

@Composable
fun SticklerTheme(content: @Composable () -> Unit) {
    val dark = isSystemInDarkTheme()
    val context = LocalContext.current
    val scheme = when {
        Build.VERSION.SDK_INT >= 31 -> if (dark) dynamicDarkColorScheme(context) else dynamicLightColorScheme(context)
        dark -> darkColorScheme()
        else -> lightColorScheme()
    }
    MaterialTheme(colorScheme = scheme, content = content)
}

/**
 * The screens, as a back stack: one of the drawer's sections (`home`, `archive`, `trash`) at the bottom, then
 * `settings` or `note:<id>` on top.
 */
@OptIn(ExperimentalMaterial3Api::class, ExperimentalSharedTransitionApi::class)
@Composable
fun App(shared: Shared? = null, done: () -> Unit = {}) {
    var stack by rememberSaveable { mutableStateOf(listOf("home")) }
    fun push(screen: String) { stack = stack + screen }
    // A note just made with the + button: it grows out of the button, and its card stays out of the grid until it's closed.
    var fresh by rememberSaveable { mutableStateOf<String?>(null) }
    fun pop() { if (stack.size > 1) { stack = stack.dropLast(1); fresh = null } }
    val drawer = rememberDrawerState(DrawerValue.Closed)
    val scope = rememberCoroutineScope()
    BackHandler(stack.size > 1 && drawer.isClosed) { pop() }
    val top = stack.last()
    val openDrawer: () -> Unit = { scope.launch { drawer.open() } }

    ModalNavigationDrawer(gesturesEnabled = stack.size == 1, drawerState = drawer, drawerContent = {
        ModalDrawerSheet(drawer) {
            Text("Stickler", style = MaterialTheme.typography.titleMedium, modifier = Modifier.padding(28.dp, 24.dp))
            @Composable fun item(label: String, icon: ImageVector, section: String) = NavigationDrawerItem(
                label = { Text(label) }, icon = { Icon(icon, null) }, selected = stack.first() == section,
                onClick = { stack = listOf(section); scope.launch { drawer.close() } },
                modifier = Modifier.padding(NavigationDrawerItemDefaults.ItemPadding))
            item("Active notes", Icons.AutoMirrored.Outlined.StickyNote2, "home")
            item("Archive", Icons.Outlined.Archive, "archive")
            item("Trash", Icons.Outlined.Delete, "trash")
            Spacer(Modifier.weight(1f))
            NavigationDrawerItem(label = { Text("Settings") }, icon = { Icon(Icons.Outlined.Settings, null) }, selected = false,
                onClick = { push("settings"); scope.launch { drawer.close() } },
                modifier = Modifier.padding(NavigationDrawerItemDefaults.ItemPadding).padding(bottom = 12.dp))
        }
    }) {
        // Screens switch at once, except that a note grows out of its card and shrinks back into it (`noteBounds`).
        SharedTransitionLayout {
            AnimatedContent(top, transitionSpec = { EnterTransition.None togetherWith ExitTransition.KeepUntilTransitionsFinished }, label = "screens") { screen ->
                CompositionLocalProvider(LocalSharedTransition provides this@SharedTransitionLayout, LocalScreenVisibility provides this) {
                    when {
                        screen == "home" -> HomeScreen(open = { push("note:$it") }, openNew = { fresh = it; push("note:$it") }, openDrawer = openDrawer, hidden = fresh)
                        screen == "archive" || screen == "trash" -> ArchiveScreen(trash = screen == "trash", open = { push("note:$it") }, openDrawer = openDrawer)
                        screen == "settings" -> SettingsScreen(back = ::pop, openSync = { push("sync") })
                        screen == "sync" -> SyncScreen(back = ::pop)
                        screen.startsWith("note:") -> {
                            val id = screen.removePrefix("note:")
                            Box(Modifier.fillMaxSize().noteBounds(if (id == fresh) "new" else id)) {
                                EditorScreen(id = id, back = ::pop, open = { push("note:$it") })
                            }
                        }
                    }
                }
            }
        }
    }

    // Where something shared goes: a new note, or one picked from the list (the open one first).
    if (shared != null) {
        val context = LocalContext.current
        val library = Library.shared
        val open = top.removePrefix("note:").takeIf { top.startsWith("note:") }
        fun into(id: String) {
            library.incoming.value = Library.Incoming(id, shared.text, shared.images)
            if (top != "note:$id") push("note:$id")
            done()
        }
        ModalBottomSheet(done) {
            Text("Add to Stickler", style = MaterialTheme.typography.titleLarge, modifier = Modifier.padding(start = 24.dp, bottom = 8.dp))
            val notes = library.sorted(library.active).sortedByDescending { it.id == open }
            LazyColumn {
                item {
                    ListItem(headlineContent = { Text("New note") }, leadingContent = { Icon(Icons.Filled.Add, null) },
                        colors = ListItemDefaults.colors(containerColor = Color.Transparent),
                        modifier = Modifier.clickable {
                            scope.launch {
                                val s = Prefs.settings(context).first()
                                val note = Note.new(s.defaultColor, s.defaultFont, s.defaultFontSize)
                                library.save(note)
                                into(note.id)
                            }
                        })
                }
                items(notes, key = { it.id }) { note ->
                    ListItem(headlineContent = { Text(note.label.ifEmpty { "Empty note" }, maxLines = 1, overflow = TextOverflow.Ellipsis) },
                        supportingContent = if (note.id == open) { { Text("Open now") } } else null,
                        colors = ListItemDefaults.colors(containerColor = Color.Transparent),
                        modifier = Modifier.clickable { into(note.id) })
                }
            }
        }
    }
}
