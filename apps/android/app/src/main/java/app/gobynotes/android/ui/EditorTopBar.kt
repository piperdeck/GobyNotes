package app.gobynotes.android.ui

import android.content.ClipData
import android.content.ClipboardManager
import android.os.Build
import android.widget.Toast
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Check
import androidx.compose.material.icons.filled.Link
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material.icons.outlined.CloudDone
import androidx.compose.material.icons.outlined.CloudOff
import androidx.compose.material.icons.outlined.CloudSync
import androidx.compose.material.icons.outlined.PauseCircle
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import app.gobynotes.android.editor.NoteEditText
import app.gobynotes.android.format.Note
import app.gobynotes.android.format.json
import app.gobynotes.android.format.title
import app.gobynotes.android.format.with
import app.gobynotes.android.sync.Sync
import uniffi.goby_core.EditInput
import uniffi.goby_core.Peer
import uniffi.goby_core.SyncStatus

/** The sync indicator: who else is here, or a faint icon; choosing it pauses or resumes the note here. */
@Composable
internal fun SyncIndicator(id: String, paused: Boolean, peers: List<Peer>, status: SyncStatus, ink: Color) {
    IconButton({ Sync.setPaused(id, !paused) }) {
        if (peers.isNotEmpty()) Row(horizontalArrangement = Arrangement.spacedBy((-8).dp)) { for (p in peers.take(3)) Avatar(p.user, 24) }
        else {
            val (icon, words) = when {
                paused -> Icons.Outlined.PauseCircle to "Paused"
                status is SyncStatus.Connected -> Icons.Outlined.CloudDone to "Connected"
                status is SyncStatus.Connecting -> Icons.Outlined.CloudSync to "Syncing"
                else -> Icons.Outlined.CloudOff to "Disconnected"
            }
            Icon(icon, "$words. Choose to ${if (paused) "resume" else "pause"} syncing this note.", tint = ink.copy(alpha = 0.45f))
        }
    }
}

/**
 * The note's ⋮ menu. `typing` is what's being typed in: the note's text ([editor]), or a checklist widget's list.
 * `show` opens one of the screen's dialogs.
 */
@Composable
internal fun NoteMenu(note: Note, editor: NoteEditText, typing: NoteEditText, readOnly: Boolean, viewer: Boolean, canShare: Boolean,
                      save: ((Note) -> Note) -> Unit, back: () -> Unit, show: (String) -> Unit) {
    val context = LocalContext.current
    var menu by remember { mutableStateOf(false) }
    Box {
        IconButton({ menu = true }) { Icon(Icons.Filled.MoreVert, "More") }
        DropdownMenu(menu, { menu = false }) {
            @Composable fun item(label: String, enabled: Boolean = true, trailing: (@Composable () -> Unit)? = null, action: () -> Unit) =
                DropdownMenuItem(text = { Text(label) }, onClick = { menu = false; action() }, enabled = enabled, trailingIcon = trailing)
            @Composable fun label(text: String) = Text(text, style = MaterialTheme.typography.labelMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(start = 12.dp, top = 8.dp, bottom = 4.dp))
            if (viewer && note.isActive) {
                item("Share…") { show("share") }
                item("Export…") { show("export") }
            } else if (readOnly) {
                item("Restore") { save { it.restored() }; back() }
                item("Delete permanently") { show("deleteForever") }
                HorizontalDivider()
                item("Export…") { save { it }; show("export") }
            } else {
                item("Set title") { show("title") }
                item(if (note.starred) "Unstar" else "Star") { save { it.with("starred" to json(!it.starred)) } }
                HorizontalDivider()
                label("Font")
                for ((key, name) in listOf("sans" to "Sans serif", "serif" to "Serif", "mono" to "Mono")) {
                    DropdownMenuItem(text = { Text(name) }, onClick = { save { it.with("font" to json(key)) } },
                        trailingIcon = if (note.font == key) { { Icon(Icons.Filled.Check, "Current") } } else null)
                }
                item("Text size…") { show("size") }
                HorizontalDivider()
                label("Color")
                Box(Modifier.padding(horizontal = 8.dp).widthIn(max = 264.dp)) { ColorPicker(note.color) { c -> save { it.with("color" to json(c)) } } }
                HorizontalDivider(Modifier.padding(top = 8.dp))
                item("Copy link to this note") {
                    val clipboard = context.getSystemService(ClipboardManager::class.java)
                    clipboard.setPrimaryClip(ClipData.newPlainText("Note link", "goby://note/${note.id}"))
                    // Android 13 and later confirm a copy themselves.
                    if (Build.VERSION.SDK_INT < 33) Toast.makeText(context, "Link copied", Toast.LENGTH_SHORT).show()
                }
                item("Export…") { save { it }; show("export") }
                if (canShare) item("Share…") { save { it }; show("share") }
                val list = typing.checklist
                if (list != null) item("Dissolve checklist widget") { list.dissolve() }
                else item("Make checklist widget", enabled = editor.isInChecklist) { editor.perform(EditInput.MakeChecklist) }
                HorizontalDivider()
                item("Archive") { save { it.archived() }; back() }
                item("Move to trash") { save { it.trashed() }; back() }
            }
        }
    }
}
