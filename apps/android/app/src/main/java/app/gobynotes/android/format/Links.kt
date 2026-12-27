package app.gobynotes.android.format

import java.net.URI
import java.net.URLDecoder
import java.util.UUID

/** Where a link to a note goes: `goby://note/<id>` (or `stickler://note/<id>`, from before the rename), or a heading in it, `…#<anchor>`. */
data class NoteLinkTarget(val note: String, val fragment: String?) {
    companion object {
        fun parse(url: String): NoteLinkTarget? {
            val prefix = listOf("goby://note/", "stickler://note/").firstOrNull { url.lowercase().startsWith(it) } ?: return null
            if (url.length <= prefix.length) return null
            var rest = url.substring(prefix.length)
            var fragment: String? = null
            rest.indexOf('#').takeIf { it >= 0 }?.let {
                fragment = runCatching { URLDecoder.decode(rest.substring(it + 1).replace("+", "%2B"), "UTF-8") }.getOrNull()
                rest = rest.substring(0, it)
            }
            rest = rest.removeSuffix("/")
            val id = runCatching { UUID.fromString(rest) }.getOrNull() ?: return null
            return NoteLinkTarget(id.toString().uppercase(), fragment?.takeIf { it.isNotEmpty() })
        }
    }
}

object Links {
    /** What a link chip shows: its title, else for a note link what it links to, else the page's host. */
    fun displayTitle(title: String, url: String, noteTitle: (NoteLinkTarget) -> String? = { null }): String {
        val trimmed = title.trim()
        if (trimmed.isNotEmpty()) return trimmed
        NoteLinkTarget.parse(url)?.let { target ->
            noteTitle(target)?.takeIf { it.isNotEmpty() }?.let { return it }
            return if (target.fragment != null) "Missing Heading" else "Missing Note"
        }
        val host = runCatching { URI(url).host }.getOrNull()
        if (!host.isNullOrEmpty()) return host.removePrefix("www.")
        return url.ifEmpty { "New Link" }
    }
}
