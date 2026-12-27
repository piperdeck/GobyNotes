package app.gobynotes.android

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.ImageDecoder
import android.media.ExifInterface
import android.os.Build
import java.io.File
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt

/** Reads the pictures of images' files, upright: a photo's file says which way up it goes. */
object Images {
    /** Image formats Android doesn't show: kept as they are, and shown as their type. */
    private val UNSHOWN = setOf("tiff", "tif", "pdf", "svg")

    private fun canShow(file: File) = file.isFile && file.extension.lowercase() !in UNSHOWN

    /** An image's width and height, upright, from its file's header: a few bytes read, not the picture decoded. */
    fun size(file: File): Pair<Int, Int>? {
        if (!canShow(file)) return null
        val bounds = bounds(file)
        if (bounds.outWidth <= 0 || bounds.outHeight <= 0) return null
        // ImageDecoder turns a photo upright from its orientation; the header's size doesn't.
        val turned = Build.VERSION.SDK_INT >= 28 &&
            runCatching { ExifInterface(file.path).getAttributeInt(ExifInterface.TAG_ORIENTATION, 1) }.getOrDefault(1) in 5..8
        return if (turned) bounds.outHeight to bounds.outWidth else bounds.outWidth to bounds.outHeight
    }

    /** An image's picture, no wider than about `maxWidth`; null when it can't be shown. */
    fun decode(file: File, maxWidth: Int): Bitmap? = if (!canShow(file)) null else runCatching {
        if (Build.VERSION.SDK_INT >= 28) {
            ImageDecoder.decodeBitmap(ImageDecoder.createSource(file)) { d, info, _ ->
                val scale = min(1f, maxWidth.toFloat() / info.size.width)
                d.setTargetSize(max(1, (info.size.width * scale).roundToInt()), max(1, (info.size.height * scale).roundToInt()))
                d.allocator = ImageDecoder.ALLOCATOR_SOFTWARE
            }
        } else {
            // shortcut: photos aren't turned upright below Android 9; turn them by their ExifInterface if those devices matter.
            val width = bounds(file).outWidth
            var sample = 1
            while (width / (sample * 2) >= maxWidth) sample *= 2
            BitmapFactory.decodeFile(file.path, BitmapFactory.Options().apply { inSampleSize = sample })
        }
    }.getOrNull()?.also { it.prepareToDraw() }

    private fun bounds(file: File) = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        .also { runCatching { BitmapFactory.decodeFile(file.path, it) } }
}
