package app.gobynotes.android

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.text.Html
import android.util.Base64
import java.io.ByteArrayOutputStream
import java.net.HttpURLConnection
import java.net.URL
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/** A web page's title (`og:title`, else `<title>`) and icon, as a link chip stores them. */
object LinkFetcher {
    /** The Mac stores icons 64 pixels square (LinkChip.iconPixels). */
    private const val ICON_PIXELS = 64

    data class Page(val title: String?, val icon: String?)

    suspend fun fetch(address: String): Page = withContext(Dispatchers.IO) {
        val html = runCatching { String(get(address, 512 * 1024), Charsets.UTF_8) }.getOrNull() ?: return@withContext Page(null, null)
        fun meta(property: String) = Regex("""<meta[^>]+(?:property|name)\s*=\s*["']$property["'][^>]*>""", RegexOption.IGNORE_CASE).find(html)?.value
            ?.let { Regex("""content\s*=\s*["']([^"']*)["']""", RegexOption.IGNORE_CASE).find(it)?.groupValues?.get(1) }
        val title = (meta("og:title") ?: Regex("""<title[^>]*>([\s\S]*?)</title>""", RegexOption.IGNORE_CASE).find(html)?.groupValues?.get(1))
            ?.let { Html.fromHtml(it, Html.FROM_HTML_MODE_LEGACY).toString().trim().replace(Regex("\\s+"), " ") }
            ?.takeIf { it.isNotEmpty() }
        val links = Regex("""<link[^>]+>""", RegexOption.IGNORE_CASE).findAll(html).map { it.value }.toList()
        fun href(tag: String) = Regex("""href\s*=\s*["']([^"']+)["']""", RegexOption.IGNORE_CASE).find(tag)?.groupValues?.get(1)
        fun rel(tag: String) = Regex("""rel\s*=\s*["']([^"']+)["']""", RegexOption.IGNORE_CASE).find(tag)?.groupValues?.get(1)?.lowercase() ?: ""
        val candidates = links.filter { rel(it).contains("apple-touch-icon") }.mapNotNull(::href) +
            links.filter { rel(it).split(' ').contains("icon") }.mapNotNull(::href) + listOf("/favicon.ico")
        val icon = candidates.firstNotNullOfOrNull { href ->
            runCatching {
                val bytes = get(URL(URL(address), Html.fromHtml(href, Html.FROM_HTML_MODE_LEGACY).toString()).toString(), 1024 * 1024)
                BitmapFactory.decodeByteArray(bytes, 0, bytes.size)?.let(::png)
            }.getOrNull()
        }
        Page(title, icon)
    }

    private fun png(bitmap: Bitmap): String {
        val scaled = Bitmap.createScaledBitmap(bitmap, ICON_PIXELS, ICON_PIXELS, true)
        val out = ByteArrayOutputStream()
        scaled.compress(Bitmap.CompressFormat.PNG, 100, out)
        return Base64.encodeToString(out.toByteArray(), Base64.NO_WRAP)
    }

    private fun get(address: String, limit: Int): ByteArray {
        val c = URL(address).openConnection() as HttpURLConnection
        c.connectTimeout = 8000; c.readTimeout = 8000
        c.instanceFollowRedirects = true
        c.setRequestProperty("User-Agent", "Mozilla/5.0 (Linux; Android) Goby")
        try {
            if (c.responseCode !in 200..299) error("HTTP ${c.responseCode}")
            return c.inputStream.use { input ->
                val out = ByteArrayOutputStream()
                val buf = ByteArray(16 * 1024)
                while (out.size() < limit) { val n = input.read(buf); if (n < 0) break; out.write(buf, 0, n) }
                out.toByteArray()
            }
        } finally { c.disconnect() }
    }
}
