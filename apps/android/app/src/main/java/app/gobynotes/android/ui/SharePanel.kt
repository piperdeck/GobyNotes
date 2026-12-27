package app.gobynotes.android.ui

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.ListItem
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp
import app.gobynotes.android.sync.Sync
import app.gobynotes.android.sync.words
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import uniffi.goby_core.Profile
import uniffi.goby_core.Share

private fun role(role: String) = when (role) { "owner" -> "Owner"; "editor" -> "Can edit"; else -> "Can view" }

/** Share… (specs/features/sharing.md): who has the note, and, for its owner, sharing it with someone else. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun SharePanel(note: String, dismiss: () -> Unit) {
    val scope = rememberCoroutineScope()
    val entries by Sync.notes.collectAsState()
    val mine = entries[note.uppercase()]?.role
    val me by Sync.profile.collectAsState()
    var shares by remember { mutableStateOf<List<Share>>(emptyList()) }
    var query by remember { mutableStateOf("") }
    var found by remember { mutableStateOf<List<Profile>>(emptyList()) }
    var error by remember { mutableStateOf<String?>(null) }
    fun attempt(block: suspend () -> Unit) = scope.launch { try { block(); error = null } catch (e: Exception) { error = e.words() } }
    LaunchedEffect(note, mine) { if (mine != null) attempt { shares = Sync.server?.shares(note).orEmpty() } }
    LaunchedEffect(query) {
        if (query.isBlank()) { found = emptyList(); return@LaunchedEffect }
        delay(250)
        found = runCatching { Sync.server?.users(query.trim()) }.getOrNull().orEmpty()
            .filter { p -> p.username != me?.username && shares.none { it.user.username == p.username } }
    }

    ModalBottomSheet(dismiss, containerColor = MaterialTheme.colorScheme.surface) {
        Text("Share", style = MaterialTheme.typography.titleLarge, modifier = Modifier.padding(start = 24.dp, bottom = 8.dp))
        when {
            mine == null -> Text("This note hasn't synced yet. Share it once it has.", modifier = Modifier.padding(24.dp))
            else -> LazyColumn {
                if (mine == "owner") {
                    item {
                        OutlinedTextField(query, { query = it }, label = { Text("Share with") }, placeholder = { Text("Username or name") }, singleLine = true,
                            modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp))
                    }
                    items(found, key = { "found-" + it.username }) { p ->
                        var choosing by remember { mutableStateOf(false) }
                        Box {
                            ListItem(leadingContent = { Avatar(p, 32) }, headlineContent = { Text(p.displayName) }, supportingContent = { Text("@" + p.username) },
                                colors = ListItemDefaults.colors(containerColor = Color.Transparent), modifier = Modifier.clickable { choosing = true })
                            DropdownMenu(choosing, { choosing = false }) {
                                for (r in listOf("editor", "viewer")) DropdownMenuItem(text = { Text(role(r)) }, onClick = {
                                    choosing = false; query = ""
                                    attempt { shares = Sync.server?.share(note, p.username, r).orEmpty() }
                                })
                            }
                        }
                    }
                    item { HorizontalDivider(Modifier.padding(vertical = 8.dp)) }
                }
                items(shares, key = { it.user.username }) { s ->
                    var menu by remember { mutableStateOf(false) }
                    val changeable = mine == "owner" && s.role != "owner"
                    ListItem(leadingContent = { Avatar(s.user, 32) },
                        headlineContent = { Text(s.user.displayName + if (s.user.username == me?.username) " (you)" else "") },
                        supportingContent = { Text(role(s.role)) },
                        trailingContent = if (changeable) { {
                            Box {
                                TextButton({ menu = true }) { Text("Change") }
                                DropdownMenu(menu, { menu = false }) {
                                    for (r in listOf("editor", "viewer")) DropdownMenuItem(text = { Text(role(r)) }, onClick = {
                                        menu = false; attempt { shares = Sync.server?.share(note, s.user.username, r).orEmpty() }
                                    })
                                    DropdownMenuItem(text = { Text("Make Owner") }, onClick = {
                                        menu = false; attempt { shares = Sync.server?.share(note, s.user.username, "owner").orEmpty(); Sync.syncNow() }
                                    })
                                    DropdownMenuItem(text = { Text("Remove") }, onClick = {
                                        menu = false; attempt { Sync.server?.unshare(note, s.user.username); shares = Sync.server?.shares(note).orEmpty() }
                                    })
                                }
                            }
                        } } else null,
                        colors = ListItemDefaults.colors(containerColor = Color.Transparent))
                }
                if (mine != "owner") item {
                    Text("Only the owner can share this note.", style = MaterialTheme.typography.bodySmall, modifier = Modifier.padding(24.dp, 8.dp))
                }
            }
        }
        error?.let { Text(it, color = MaterialTheme.colorScheme.error, modifier = Modifier.padding(24.dp, 8.dp)) }
        Box(Modifier.padding(bottom = 32.dp))
    }
}
