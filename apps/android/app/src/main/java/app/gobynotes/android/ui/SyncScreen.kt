package app.gobynotes.android.ui

import android.graphics.BitmapFactory
import android.text.format.DateUtils
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ListItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import app.gobynotes.android.sync.Sync
import kotlinx.coroutines.launch
import uniffi.goby_core.Device
import uniffi.goby_core.FoundServer
import uniffi.goby_core.Profile
import uniffi.goby_core.SyncStatus
import uniffi.goby_core.SyncFailure

/** A failure in words to show. */
fun Throwable.words(): String = when (this) {
    is SyncFailure.Server -> detail
    is SyncFailure.Other -> detail
    else -> message ?: "Something went wrong."
}

/** Settings ▸ Sync (specs/features/sync.md, "Connecting" and "While connected"). */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun SyncScreen(back: () -> Unit) {
    val account by Sync.account.collectAsState()
    Scaffold(topBar = {
        TopAppBar(title = { Text("Sync") }, navigationIcon = { IconButton(back) { Icon(Icons.AutoMirrored.Filled.ArrowBack, "Back") } })
    }) { padding ->
        Box(Modifier.padding(padding)) { if (account == null) Connect() else Connected() }
    }
}

@Composable
private fun Connect() {
    val scope = rememberCoroutineScope()
    var address by remember { mutableStateOf(Sync.lastAddress) }
    var found by remember { mutableStateOf<FoundServer?>(null) }
    var invite by remember { mutableStateOf(false) }
    var code by remember { mutableStateOf("") }
    var displayName by remember { mutableStateOf("") }
    var username by remember { mutableStateOf(Sync.lastUsername) }
    var password by remember { mutableStateOf("") }
    // The password is a temporary one from the admin: the person chooses their own to go on.
    var choosingPassword by remember { mutableStateOf(false) }
    var newPassword by remember { mutableStateOf("") }
    var newPasswordAgain by remember { mutableStateOf("") }
    var error by remember { mutableStateOf<String?>(null) }
    var busy by remember { mutableStateOf(false) }
    var pending by remember { mutableStateOf<Sync.Pending?>(null) }
    fun attempt(block: suspend () -> Unit) {
        busy = true; error = null
        scope.launch { try { block() } catch (e: Exception) { error = e.words() } finally { busy = false } }
    }
    suspend fun signIn(server: FoundServer) {
        val name = username.trim()
        if (choosingPassword) {
            Sync.replaceTemporaryPassword(server, name, password, newPassword)
            password = newPassword; newPassword = ""; newPasswordAgain = ""; choosingPassword = false
        }
        try { pending = Sync.signIn(server, name, password, if (invite) code.trim() to displayName.trim() else null) } catch (e: SyncFailure.Server) {
            if (e.code != "password_change_required") throw e
            choosingPassword = true
        }
    }
    val field = Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 4.dp)

    LazyColumn {
        item { Header("Goby Server") }
        item {
            Text("Sync your notes between your devices, and share them, through a Goby Server you or someone you trust runs.",
                style = MaterialTheme.typography.bodyMedium, modifier = Modifier.padding(horizontal = 16.dp, vertical = 4.dp))
        }
        item {
            OutlinedTextField(address, { address = it; found = null; choosingPassword = false }, label = { Text("Server address") }, placeholder = { Text("notes.example.com") },
                singleLine = true, keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri), modifier = field)
        }
        val server = found
        if (server == null) item {
            Button({ attempt {
                val s = Sync.lookUp(address)
                // Replaced even when none is saved, so one server's password is never offered to another.
                password = Sync.savedPassword(s.address, username) ?: ""
                found = s
            } }, enabled = !busy && address.isNotBlank(), modifier = field) { Text("Look Up") }
        } else {
            item { ListItem(headlineContent = { Text(server.info.name) }, supportingContent = { Text(server.address) }) }
            if (!choosingPassword) item {
                Row(Modifier.padding(horizontal = 16.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    if (invite) OutlinedButton({ invite = false }) { Text("Sign In Instead") } else OutlinedButton({ invite = true }) { Text("I Have an Invite") }
                }
            }
            if (invite) {
                item { OutlinedTextField(code, { code = it }, label = { Text("Invite code") }, singleLine = true, modifier = field) }
                item { OutlinedTextField(displayName, { displayName = it }, label = { Text("Your name") }, singleLine = true, modifier = field) }
            }
            item { OutlinedTextField(username, { username = it; choosingPassword = false }, label = { Text("Username") }, singleLine = true, modifier = field) }
            item {
                OutlinedTextField(password, { password = it }, label = { Text(if (choosingPassword) "Temporary password" else "Password") }, singleLine = true, visualTransformation = PasswordVisualTransformation(),
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password), modifier = field)
            }
            if (choosingPassword) {
                item {
                    OutlinedTextField(newPassword, { newPassword = it }, label = { Text("New password") },
                        supportingText = { Text("Your password is a temporary one. Choose your own, at least 10 characters, to keep using this account.") },
                        singleLine = true, visualTransformation = PasswordVisualTransformation(),
                        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password), modifier = field)
                }
                item {
                    OutlinedTextField(newPasswordAgain, { newPasswordAgain = it }, label = { Text("New password again") }, singleLine = true,
                        visualTransformation = PasswordVisualTransformation(), keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password), modifier = field)
                }
            }
            item {
                Button({ attempt { signIn(server) } },
                    enabled = !busy && username.isNotBlank() && password.isNotEmpty() && (!invite || code.isNotBlank()) &&
                        (!choosingPassword || (newPassword.length >= 10 && newPassword == newPasswordAgain)), modifier = field) {
                    Text(if (choosingPassword) "Change Password and Sign In" else if (invite) "Join" else "Sign In")
                }
            }
        }
        error?.let { item { Text(it, color = MaterialTheme.colorScheme.error, modifier = Modifier.padding(16.dp)) } }
    }

    // The first sync: what it will do, with the choice to start afresh with the server's notes (spec, "Connecting", step 4).
    pending?.let { p ->
        val plan = p.plan
        fun notes(n: UInt) = if (n == 1u) "1 note" else "$n notes"
        val text = when {
            plan.serverIsEmpty -> "Upload ${notes(plan.upload)} from this device to ${p.account.serverName}?"
            else -> "Upload ${notes(plan.upload)} from this device and download ${notes(plan.download)} from ${p.account.serverName}?"
        }
        AlertDialog({ Sync.cancel(p); pending = null },
            title = { Text("Start Syncing") },
            text = { Text("$text Your notes are backed up on this device first.") },
            confirmButton = { TextButton({ Sync.begin(p, replace = false); pending = null }) { Text("Sync") } },
            dismissButton = {
                Row {
                    if (!plan.serverIsEmpty) TextButton({ Sync.begin(p, replace = true); pending = null }) { Text("Use the Server's Notes") }
                    TextButton({ Sync.cancel(p); pending = null }) { Text("Cancel") }
                }
            })
    }
}

/** The connection state in words (spec, "While connected"). */
fun SyncStatus.words(): String = when (this) {
    SyncStatus.Connected -> "Connected"
    SyncStatus.Connecting -> "Connecting…"
    SyncStatus.Offline -> "Offline · changes saved here"
    is SyncStatus.Failed -> message
}

@Composable
private fun Connected() {
    val scope = rememberCoroutineScope()
    val context = LocalContext.current
    val account by Sync.account.collectAsState()
    val status by Sync.status.collectAsState()
    val lastSynced by Sync.lastSynced.collectAsState()
    val lastError by Sync.lastError.collectAsState()
    val me by Sync.me.collectAsState()
    val profile by Sync.profile.collectAsState()
    var devices by remember { mutableStateOf<List<Device>>(emptyList()) }
    var dialog by remember { mutableStateOf<String?>(null) }
    var error by remember { mutableStateOf<String?>(null) }
    val a = account ?: return
    fun refresh() = scope.launch { devices = runCatching { Sync.server?.devices() }.getOrNull().orEmpty(); Sync.refreshAccount() }
    fun attempt(block: suspend () -> Unit) = scope.launch { try { block(); error = null } catch (e: Exception) { error = e.words() } }
    LaunchedEffect(a) { refresh() }
    val photoPicker = rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia()) { uri ->
        val bytes = uri?.let { context.contentResolver.openInputStream(it)?.use { s -> s.readBytes() } } ?: return@rememberLauncherForActivityResult
        attempt { Sync.server?.updateProfile(null, null, bytes, false); Sync.refreshAccount() }
    }

    LazyColumn {
        item { Header(a.serverName) }
        item {
            ListItem(headlineContent = { Text(status.words()) },
                supportingContent = { Text(lastError ?: lastSynced?.let { "Last synced " + DateUtils.getRelativeTimeSpanString(it.toEpochMilli()) } ?: a.server) })
        }
        if (status is SyncStatus.Failed) item {
            Button({ Sync.signOut() }, modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp)) { Text("Sign In Again") }
        } else item {
            OutlinedButton({ Sync.syncNow() }, modifier = Modifier.padding(horizontal = 16.dp)) { Text("Sync Now") }
        }

        item { Header("You") }
        profile?.let { p ->
            item {
                ListItem(leadingContent = { Avatar(p) }, headlineContent = { Text(p.displayName) }, supportingContent = { Text("@" + p.username) },
                    modifier = Modifier.clickable { dialog = "name" })
            }
            item {
                ListItem(headlineContent = { Text("Color") }, supportingContent = {
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.padding(top = 8.dp)) {
                        for (c in PROFILE_COLORS) Box(Modifier.size(28.dp).clip(CircleShape).background(Color(android.graphics.Color.parseColor(c)))
                            .clickable { attempt { Sync.server?.updateProfile(null, c, null, false); Sync.refreshAccount() } }) {
                            if (c.equals(p.color, ignoreCase = true)) Box(Modifier.size(10.dp).clip(CircleShape).background(Color.White).align(Alignment.Center))
                        }
                    }
                })
            }
            item {
                Row(Modifier.padding(horizontal = 16.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    OutlinedButton({ photoPicker.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly)) }) { Text("Choose Photo") }
                    if (p.photo != null) OutlinedButton({ attempt { Sync.server?.updateProfile(null, null, null, true); Sync.refreshAccount() } }) { Text("Remove Photo") }
                }
            }
        }
        me?.let { m ->
            item {
                val used = android.text.format.Formatter.formatShortFileSize(context, m.used.toLong())
                val text = m.quota?.let { "$used of " + android.text.format.Formatter.formatShortFileSize(context, it.toLong()) } ?: used
                ListItem(headlineContent = { Text("Storage") }, supportingContent = { Text("$text used") })
            }
        }
        item { ListItem(headlineContent = { Text("Change Password") }, modifier = Modifier.clickable { dialog = "password" }) }

        item { Header("Devices") }
        item { ListItem(headlineContent = { Text(a.deviceName) }, supportingContent = { Text("This device · tap to rename") }, modifier = Modifier.clickable { dialog = "device" }) }
        for (d in devices.filter { it.current != true }) item(key = d.id) {
            ListItem(headlineContent = { Text(d.name) }, supportingContent = { Text(listOfNotNull(d.platform, d.appVersion).joinToString(" · ")) },
                trailingContent = { TextButton({ attempt { Sync.server?.signOut(d.id); refresh() } }) { Text("Sign Out") } })
        }

        item {
            Text("Beta: Your notes are encrypted on their way to the server. Whoever runs the server can read them, so don’t store anything you wouldn’t want them to see.",
                style = MaterialTheme.typography.bodySmall, modifier = Modifier.padding(16.dp))
        }
        item { OutlinedButton({ dialog = "signOut" }, modifier = Modifier.padding(horizontal = 16.dp, vertical = 8.dp)) { Text("Sign Out") } }
        error?.let { item { Text(it, color = MaterialTheme.colorScheme.error, modifier = Modifier.padding(16.dp)) } }
    }

    when (dialog) {
        "name" -> TextDialog("Your Name", profile?.displayName ?: "", { dialog = null }) { v -> attempt { Sync.server?.updateProfile(v, null, null, false); Sync.refreshAccount() } }
        "device" -> TextDialog("This Device's Name", a.deviceName, { dialog = null }) { v -> attempt { Sync.renameDevice(v) } }
        "password" -> PasswordDialog({ dialog = null }) { current, new -> attempt { Sync.changePassword(current, new) } }
        "signOut" -> {
            val shared = Sync.sharedNoteCount
            AlertDialog({ dialog = null }, title = { Text("Sign Out?") },
                text = {
                    Text("Your own notes stay on this device." +
                        if (shared > 0) " ${if (shared == 1) "1 note" else "$shared notes"} others shared with you will be removed from it." else "")
                },
                confirmButton = { TextButton({ dialog = null; Sync.signOut() }) { Text("Sign Out") } },
                dismissButton = { TextButton({ dialog = null }) { Text("Cancel") } })
        }
    }
}

/** The colors a profile can have, as the Mac offers them. */
private val PROFILE_COLORS = listOf("#E5484D", "#F76B15", "#D6A000", "#30A46C", "#12A594", "#0090FF", "#6E56CF", "#D6409F")

@Composable
fun Avatar(profile: Profile, size: Int = 40) {
    val photo = Sync.photo(profile)
    val color = runCatching { Color(android.graphics.Color.parseColor(profile.color)) }.getOrDefault(Color.Gray)
    val image = remember(photo) { photo?.let { BitmapFactory.decodeByteArray(it, 0, it.size)?.asImageBitmap() } }
    Box(Modifier.size(size.dp).clip(CircleShape).background(color), contentAlignment = Alignment.Center) {
        if (image != null) Image(image, null, contentScale = ContentScale.Crop, modifier = Modifier.size(size.dp))
        else Text(profile.displayName.take(1).uppercase(), color = Color.White, style = MaterialTheme.typography.titleMedium)
    }
}

@Composable
private fun TextDialog(title: String, initial: String, dismiss: () -> Unit, done: (String) -> Unit) {
    var value by remember { mutableStateOf(initial) }
    AlertDialog(dismiss, title = { Text(title) },
        text = { OutlinedTextField(value, { value = it }, singleLine = true) },
        confirmButton = { TextButton({ dismiss(); done(value.trim()) }, enabled = value.isNotBlank()) { Text("Save") } },
        dismissButton = { TextButton(dismiss) { Text("Cancel") } })
}

@Composable
private fun PasswordDialog(dismiss: () -> Unit, done: (String, String) -> Unit) {
    var current by remember { mutableStateOf("") }
    var new by remember { mutableStateOf("") }
    AlertDialog(dismiss, title = { Text("Change Password") },
        text = {
            Column {
                OutlinedTextField(current, { current = it }, label = { Text("Current password") }, singleLine = true, visualTransformation = PasswordVisualTransformation())
                OutlinedTextField(new, { new = it }, label = { Text("New password") }, supportingText = { Text("At least 10 characters") },
                    singleLine = true, visualTransformation = PasswordVisualTransformation())
            }
        },
        confirmButton = { TextButton({ dismiss(); done(current, new) }, enabled = current.isNotEmpty() && new.length >= 10) { Text("Change") } },
        dismissButton = { TextButton(dismiss) { Text("Cancel") } })
}
