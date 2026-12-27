package app.gobynotes.android.ui

import android.graphics.Bitmap
import android.util.LruCache
import androidx.compose.animation.AnimatedVisibilityScope
import androidx.compose.animation.ExperimentalSharedTransitionApi
import androidx.compose.animation.SharedTransitionScope
import androidx.compose.animation.core.CubicBezierEasing
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Check
import androidx.compose.material.icons.filled.Star
import androidx.compose.material.icons.outlined.Delete
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.ListItem
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.gobynotes.android.Images
import app.gobynotes.android.Library
import app.gobynotes.android.format.Note
import app.gobynotes.android.format.str
import app.gobynotes.android.format.title
import app.gobynotes.android.sync.Sync
import java.time.Duration
import java.time.Instant
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.filter
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.onSubscription
import kotlinx.coroutines.withContext

/** The screen transition the note cards and the editor take part in, set by `App`; null where there's none. */
@OptIn(ExperimentalSharedTransitionApi::class)
val LocalSharedTransition = compositionLocalOf<SharedTransitionScope?> { null }
val LocalScreenVisibility = compositionLocalOf<AnimatedVisibilityScope?> { null }

/**
 * Pairs a note's card in a grid with the open note: opening grows the card to fill the screen, and closing
 * shrinks it back. Neither is scaled: the card's contents fade out at their size while the open note's fade in
 * at full size, clipped to the growing shape.
 */
@OptIn(ExperimentalSharedTransitionApi::class)
@Composable
fun Modifier.noteBounds(id: String): Modifier {
    val shared = LocalSharedTransition.current ?: return this
    val visibility = LocalScreenVisibility.current ?: return this
    val shape = CardDefaults.shape
    return with(shared) {
        this@noteBounds.sharedBounds(rememberSharedContentState("note:$id"), visibility,
            // The incoming side fades in faster than the outgoing side fades out, so the grid doesn't show through mid-way.
            enter = fadeIn(tween(110)), exit = fadeOut(tween(220)),
            // Material's emphasized easing: a quick start that settles gently.
            boundsTransform = { _, _ -> tween(220, easing = CubicBezierEasing(0.2f, 0f, 0f, 1f)) },
            resizeMode = SharedTransitionScope.ResizeMode.scaleToBounds(ContentScale.None, Alignment.TopStart),
            clipInOverlayDuringTransition = OverlayClip(shape))
    }
}

/** A note's card: its color, title, the start of its text, and its first image. */
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun NoteCard(note: Note, selected: Boolean = false, onClick: () -> Unit, onLongClick: () -> Unit, modifier: Modifier = Modifier) {
    val dark = isSystemInDarkTheme()
    Card(
        colors = CardDefaults.cardColors(containerColor = Palette.note(note.color, dark), contentColor = Palette.onNote(dark)),
        modifier = modifier.fillMaxWidth()
            .then(if (selected) Modifier.border(2.dp, Palette.note(note.color, !dark), CardDefaults.shape) else Modifier)
            .clip(CardDefaults.shape)
            .combinedClickable(onClick = onClick, onLongClick = onLongClick),
    ) {
        val image = note.images.firstOrNull()?.str("file")
        if (image != null) Thumbnail(image)
        Column(Modifier.padding(16.dp)) {
            Row(verticalAlignment = Alignment.Top) {
                if (note.title.isNotEmpty()) Text(note.title, style = MaterialTheme.typography.titleMedium, maxLines = 3,
                    overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
                else Spacer(Modifier.weight(1f))
                if (note.starred) Icon(Icons.Filled.Star, "Starred", Modifier.size(18.dp).padding(start = 4.dp))
            }
            val preview = remember(note) { Library.shared.summary(note.id)?.lines.orEmpty().joinToString("\n") }
            if (preview.isNotEmpty()) {
                if (note.title.isNotEmpty()) Spacer(Modifier.padding(top = 6.dp))
                Text(preview, style = MaterialTheme.typography.bodyMedium, maxLines = 8, overflow = TextOverflow.Ellipsis)
            }
            // A note someone else shared with this person says whose it is (specs/features/sharing.md).
            val entries by Sync.notes.collectAsState()
            entries[note.id.uppercase()]?.takeIf { it.role != "owner" }?.owner?.let { owner ->
                Spacer(Modifier.padding(top = 6.dp))
                Text("Shared by ${owner.displayName}", style = MaterialTheme.typography.labelSmall)
            }
            note.trashedAt?.let {
                val days = Note.TRASH_DAYS - Duration.between(it, Instant.now()).toDays()
                Spacer(Modifier.padding(top = 6.dp))
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Icon(Icons.Outlined.Delete, null, Modifier.size(14.dp))
                    Text(" Deleted in ${days.coerceAtLeast(0)} days", style = MaterialTheme.typography.labelSmall)
                }
            }
        }
    }
}

/** Cards' images, decoded once: a card scrolled back into view shows its image at once, so the grid doesn't move
 * under the finger as it arrives. */
private val thumbnails = object : LruCache<String, Bitmap>(32 * 1024 * 1024) {
    override fun sizeOf(key: String, value: Bitmap) = value.allocationByteCount
}

@Composable
private fun Thumbnail(file: String) {
    val bitmap by produceState(thumbnails.get(file), file) {
        if (value != null) return@produceState
        val library = Library.shared
        // Tried again when its file comes, for a note that came before its image.
        value = library.imagesArrived.onSubscription { emit(file) }.filter { it == file }
            .map { withContext(Dispatchers.IO) { Images.decode(library.imageFile(file), 720) } }.filterNotNull().first()
            .also { thumbnails.put(file, it) }
    }
    bitmap?.let {
        Image(it.asImageBitmap(), null, contentScale = ContentScale.Crop, modifier = Modifier.fillMaxWidth().heightIn(max = 160.dp))
    }
}

/** A row of note colors to pick from. */
@Composable
fun ColorPicker(selected: String, pick: (String) -> Unit) {
    val dark = isSystemInDarkTheme()
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        for (name in Note.NOTE_COLORS) {
            Column(Modifier.size(48.dp).clip(CircleShape).clickable { pick(name) }.semantics { contentDescription = name.replaceFirstChar(Char::uppercase) },
                verticalArrangement = Arrangement.Center, horizontalAlignment = Alignment.CenterHorizontally) {
                Column(Modifier.size(36.dp).clip(CircleShape).background(Palette.note(name, dark))
                    .border(1.dp, MaterialTheme.colorScheme.outline, CircleShape),
                    verticalArrangement = Arrangement.Center, horizontalAlignment = Alignment.CenterHorizontally) {
                    if (name == selected) Icon(Icons.Filled.Check, null, tint = Palette.onNote(dark), modifier = Modifier.size(20.dp))
                }
            }
        }
    }
}

/** A filter of the tags in use, as a dropdown. */
@Composable
fun TagMenu(expanded: Boolean, dismiss: () -> Unit, pick: (String?) -> Unit) {
    DropdownMenu(expanded, dismiss) {
        DropdownMenuItem(text = { Text("All tags") }, onClick = { pick(null); dismiss() })
        for ((tag, count) in Library.shared.tagCounts()) {
            DropdownMenuItem(text = { Text("#$tag  ($count)") }, onClick = { pick(tag); dismiss() })
        }
    }
}

@Composable
fun SearchField(query: String, change: (String) -> Unit, modifier: Modifier = Modifier) {
    OutlinedTextField(query, change, placeholder = { Text("Search, or #tag") }, singleLine = true,
        shape = RoundedCornerShape(28.dp), modifier = modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 4.dp))
}

/** A thing to do, in a bottom sheet. */
@Composable
fun SheetItem(label: String, action: () -> Unit) = ListItem(headlineContent = { Text(label) },
    colors = ListItemDefaults.colors(containerColor = Color.Transparent), modifier = Modifier.clickable(onClick = action))
