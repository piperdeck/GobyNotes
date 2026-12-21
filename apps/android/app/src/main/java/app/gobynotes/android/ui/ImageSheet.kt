package app.gobynotes.android.ui

import android.content.ContentValues
import android.content.Context
import android.content.Intent
import android.graphics.BitmapFactory
import android.os.Build
import android.provider.MediaStore
import android.widget.Toast
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.ListItem
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.core.content.FileProvider
import app.gobynotes.android.Library
import app.gobynotes.android.editor.NoteEditText
import app.gobynotes.android.editor.ObjectSpan
import app.gobynotes.android.format.Obj
import app.gobynotes.android.format.double
import app.gobynotes.android.format.json
import app.gobynotes.android.format.obj
import app.gobynotes.android.format.str
import app.gobynotes.android.format.with
import kotlinx.serialization.json.JsonObject
import java.io.File

/** What a long-pressed image can do. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ImageSheet(editor: NoteEditText, span: ObjectSpan, dismiss: () -> Unit) {
    val context = LocalContext.current
    var image by remember { mutableStateOf((span.obj as Obj.Image).json) }
    var cropping by remember { mutableStateOf(false) }
    fun change(j: JsonObject) { image = j; editor.update(span, j) }
    val file = image.str("file") ?: ""

    if (cropping) {
        CropEditor(file, image.obj("crop"), { cropping = false; dismiss() }) { crop -> change(image.with("crop" to crop)); dismiss() }
        return
    }
    ModalBottomSheet(dismiss) {
        Column(Modifier.padding(bottom = 24.dp)) {
            Text("Image", style = MaterialTheme.typography.titleLarge, modifier = Modifier.padding(start = 24.dp, bottom = 8.dp))
            @Composable fun item(label: String, action: () -> Unit) = ListItem(headlineContent = { Text(label) },
                colors = ListItemDefaults.colors(containerColor = Color.Transparent), modifier = Modifier.clickable(onClick = action))
            if (image.double("maxWidth") != null) item("Fill width") { change(image.with("maxWidth" to null)) }
            Text("Alignment", style = MaterialTheme.typography.labelLarge, modifier = Modifier.padding(start = 24.dp, top = 8.dp, bottom = 8.dp))
            val alignments = listOf("left" to "Left", "center" to "Center", "right" to "Right")
            SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth().padding(horizontal = 24.dp)) {
                alignments.forEachIndexed { i, (key, name) ->
                    SegmentedButton((image.str("alignment") ?: "left") == key, { change(image.with("alignment" to json(key))) },
                        SegmentedButtonDefaults.itemShape(i, alignments.size)) { Text(name) }
                }
            }
            Text("Background", style = MaterialTheme.typography.labelLarge, modifier = Modifier.padding(start = 24.dp, top = 16.dp, bottom = 4.dp))
            Row(Modifier.horizontalScroll(rememberScrollState()).padding(horizontal = 24.dp)) {
                for ((key, name) in listOf(null to "None", "white" to "White", "light" to "Light", "gray" to "Gray", "dark" to "Dark", "black" to "Black")) {
                    FilterChip(image.str("background") == key, { change(image.with("background" to key?.let(::json))) }, label = { Text(name) },
                        modifier = Modifier.padding(end = 8.dp))
                }
            }
            HorizontalDivider(Modifier.padding(top = 8.dp))
            item("Crop…") { cropping = true }
            if (image.obj("crop") != null) item("Remove crop") { change(image.with("crop" to null)) }
            item("Share") { shareImage(context, file); dismiss() }
            item("Save to device") { saveImage(context, file); dismiss() }
            item("Delete") { editor.remove(span); dismiss() }
        }
    }
}

private fun mime(file: String) = when (file.substringAfterLast('.').lowercase()) {
    "jpeg", "jpg" -> "image/jpeg"; "gif" -> "image/gif"; "webp" -> "image/webp"; "heic" -> "image/heic"; "svg" -> "image/svg+xml"
    "tiff", "tif" -> "image/tiff"; "pdf" -> "application/pdf"; else -> "image/png"
}

/** Hands the image file to another app through the share sheet. */
private fun shareImage(context: Context, file: String) {
    val dir = File(context.cacheDir, "exports").apply { deleteRecursively(); mkdirs() }
    val copy = File(dir, file).also { Library.shared.imageFile(file).copyTo(it, overwrite = true) }
    val uri = FileProvider.getUriForFile(context, context.packageName + ".files", copy)
    context.startActivity(Intent.createChooser(Intent(Intent.ACTION_SEND).setType(mime(file)).putExtra(Intent.EXTRA_STREAM, uri)
        .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION), null))
}

/** Saves the image to Pictures/Goby. */
private fun saveImage(context: Context, file: String) {
    // shortcut: below Android 10 saving needs the storage permission, which Goby doesn't ask for; ask for it if older devices need this.
    if (Build.VERSION.SDK_INT < 29) { Toast.makeText(context, "Saving images needs Android 10 or later", Toast.LENGTH_SHORT).show(); return }
    val values = ContentValues().apply {
        put(MediaStore.Images.Media.DISPLAY_NAME, file)
        put(MediaStore.Images.Media.MIME_TYPE, mime(file))
        put(MediaStore.Images.Media.RELATIVE_PATH, "Pictures/Goby")
    }
    val saved = runCatching {
        val uri = context.contentResolver.insert(MediaStore.Images.Media.EXTERNAL_CONTENT_URI, values)!!
        context.contentResolver.openOutputStream(uri)!!.use { out -> Library.shared.imageFile(file).inputStream().use { it.copyTo(out) } }
    }.isSuccess
    Toast.makeText(context, if (saved) "Saved to Pictures" else "Couldn't save the image", Toast.LENGTH_SHORT).show()
}

/** A full-screen crop editor: drag the edges or corners, or the middle to move the crop. Crops are fractions, from the top left. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun CropEditor(file: String, crop: JsonObject?, cancel: () -> Unit, done: (JsonObject?) -> Unit) {
    val bitmap = remember(file) {
        val f = Library.shared.imageFile(file)
        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeFile(f.path, bounds)
        var sample = 1
        while (bounds.outWidth / (sample * 2) >= 2048) sample *= 2
        BitmapFactory.decodeFile(f.path, BitmapFactory.Options().apply { inSampleSize = sample })
    }
    var rect by remember {
        mutableStateOf(crop?.let { Rect((it.double("x") ?: 0.0).toFloat(), (it.double("y") ?: 0.0).toFloat(),
            ((it.double("x") ?: 0.0) + (it.double("width") ?: 1.0)).toFloat(), ((it.double("y") ?: 0.0) + (it.double("height") ?: 1.0)).toFloat()) }
            ?: Rect(0f, 0f, 1f, 1f))
    }
    Dialog(cancel, DialogProperties(usePlatformDefaultWidth = false)) {
        Column(Modifier.fillMaxSize().background(Color.Black)) {
            TopAppBar(title = { Text("Crop") }, navigationIcon = { TextButton(cancel) { Text("Cancel") } }, actions = {
                TextButton({ rect = Rect(0f, 0f, 1f, 1f) }) { Text("Reset") }
                TextButton({
                    val whole = rect.left <= 0.001f && rect.top <= 0.001f && rect.right >= 0.999f && rect.bottom >= 0.999f
                    done(if (whole) null else JsonObject(mapOf("x" to json(rect.left.toDouble()), "y" to json(rect.top.toDouble()),
                        "width" to json(rect.width.toDouble()), "height" to json(rect.height.toDouble()))))
                }) { Text("Done") }
            })
            if (bitmap == null) { Text("This image can't be shown, so it can't be cropped here.", color = Color.White, modifier = Modifier.padding(24.dp)); return@Column }
            // Kept clear of the screen's edges, where a drag would be the system's Back gesture.
            BoxWithConstraints(Modifier.fillMaxSize().padding(horizontal = 40.dp, vertical = 24.dp)) {
                val density = LocalDensity.current
                val boxW = with(density) { maxWidth.toPx() }; val boxH = with(density) { maxHeight.toPx() }
                val scale = minOf(boxW / bitmap.width, boxH / bitmap.height)
                val w = bitmap.width * scale; val h = bitmap.height * scale
                val origin = Offset((boxW - w) / 2, (boxH - h) / 2)
                val grab = with(density) { 28.dp.toPx() }
                val minSize = 0.05f
                Image(bitmap.asImageBitmap(), null, contentScale = ContentScale.Fit, modifier = Modifier.fillMaxSize())
                var handle by remember { mutableStateOf("") }
                Canvas(Modifier.fillMaxSize().pointerInput(w, h) {
                    detectDragGestures(onDragStart = { p ->
                        val r = Rect(origin.x + rect.left * w, origin.y + rect.top * h, origin.x + rect.right * w, origin.y + rect.bottom * h)
                        val near = { a: Float, b: Float -> kotlin.math.abs(a - b) < grab }
                        handle = buildString {
                            if (near(p.y, r.top)) append('t') else if (near(p.y, r.bottom)) append('b')
                            if (near(p.x, r.left)) append('l') else if (near(p.x, r.right)) append('r')
                        }.ifEmpty { if (r.contains(p)) "m" else "" }
                    }) { change, drag ->
                        change.consume()
                        val dx = drag.x / w; val dy = drag.y / h
                        var (l, t, rr, b) = listOf(rect.left, rect.top, rect.right, rect.bottom)
                        if (handle == "m") {
                            val mx = dx.coerceIn(-l, 1 - rr); val my = dy.coerceIn(-t, 1 - b)
                            l += mx; rr += mx; t += my; b += my
                        } else {
                            if ('l' in handle) l = (l + dx).coerceIn(0f, rr - minSize)
                            if ('r' in handle) rr = (rr + dx).coerceIn(l + minSize, 1f)
                            if ('t' in handle) t = (t + dy).coerceIn(0f, b - minSize)
                            if ('b' in handle) b = (b + dy).coerceIn(t + minSize, 1f)
                        }
                        rect = Rect(l, t, rr, b)
                    }
                }) {
                    val r = Rect(origin.x + rect.left * w, origin.y + rect.top * h, origin.x + rect.right * w, origin.y + rect.bottom * h)
                    val shade = Color.Black.copy(alpha = 0.55f)
                    drawRect(shade, origin, Size(w, r.top - origin.y))
                    drawRect(shade, Offset(origin.x, r.bottom), Size(w, origin.y + h - r.bottom))
                    drawRect(shade, Offset(origin.x, r.top), Size(r.left - origin.x, r.height))
                    drawRect(shade, Offset(r.right, r.top), Size(origin.x + w - r.right, r.height))
                    drawRect(Color.White, r.topLeft, r.size, style = Stroke(2.dp.toPx()))
                    val c = 16.dp.toPx(); val sw = 4.dp.toPx()
                    for ((x, y, sx, sy) in listOf(listOf(r.left, r.top, 1f, 1f), listOf(r.right, r.top, -1f, 1f), listOf(r.left, r.bottom, 1f, -1f), listOf(r.right, r.bottom, -1f, -1f))) {
                        drawLine(Color.White, Offset(x, y), Offset(x + c * sx, y), sw)
                        drawLine(Color.White, Offset(x, y), Offset(x, y + c * sy), sw)
                    }
                }
                Box(Modifier.size(0.dp))
            }
        }
    }
}
