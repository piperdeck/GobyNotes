package app.gobynotes.android.ui

import android.content.Context
import android.content.Intent
import android.util.Log
import android.widget.Toast
import androidx.core.content.FileProvider
import app.gobynotes.android.Library
import java.io.File

/** A name for a file a note is exported to, without its extension: its title, or its first line. */
fun exportName(id: String) = Library.shared.label(id).ifEmpty { "Note" }.take(60).replace(Regex("[/\\\\:]"), "-")

/** Hands a file, made by `write`, to another app through the share sheet. */
fun shareFile(context: Context, name: String, type: String, write: (File) -> Unit) {
    val folder = File(context.cacheDir, "exports").apply { deleteRecursively(); mkdirs() }
    val file = File(folder, name)
    try { write(file) } catch (e: Exception) {
        Log.w("Goby", "Couldn't share $name", e)
        Toast.makeText(context, "Couldn't share $name", Toast.LENGTH_SHORT).show()
        return
    }
    val uri = FileProvider.getUriForFile(context, context.packageName + ".files", file)
    context.startActivity(Intent.createChooser(Intent(Intent.ACTION_SEND).setType(type).putExtra(Intent.EXTRA_STREAM, uri)
        .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION), null))
}
