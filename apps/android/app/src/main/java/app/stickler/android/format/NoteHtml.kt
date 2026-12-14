package app.stickler.android.format

/**
 * A note (or a copied piece of one) as simple HTML, for other apps' rich text: bold, italic,
 * strikethrough, highlights and links, line by line. Images are left out, and widgets, tables and
 * stamps are written as the Markdown export writes them.
 * shortcut: not the Mac's NoteHTML (headings, lists and tables as HTML); port that when pasting rich text from Stickler into other apps needs more.
 */
object NoteHtml {
    private val highlightCss = mapOf("yellow" to "#fff59d", "green" to "#c5e1a5", "blue" to "#b3e5fc", "pink" to "#f8bbd0", "purple" to "#e1bee7")

    private fun escape(text: String) = text.replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;").replace("\"", "&quot;")

    fun of(note: Note, markdown: Markdown): String {
        val s = Styled.marked(note)
        s.spellOut({ o -> if (o is Obj.Tag) "#" + (o.json.str("name") ?: "") else null })
        for ((loc, o) in s.objects().reversed()) if (o is Obj.Image) s.replace(loc, if (loc + 1 < s.length && s.chars[loc + 1] == '\n') 2 else 1, "")
        s.spellOut({ o -> if (o is Obj.Widget) (if (o.json.str("kind") == "numlist") "" else markdown.widgetText(o.json)) else null })
        s.spellOut({ o -> if (o is Obj.Table) markdown.table(o.json) else null }, plain = true)
        s.spellOut({ o -> if (o is Obj.Stamp) markdown.stampText(o.json) else null })
        s.spellOut({ o -> if (o is Obj.Check) (if (o.json.str("kind") == "done") "Done" else o.json.str("text") ?: "") else null })
        val out = StringBuilder()
        var i = 0
        while (i < s.length) {
            val a = s.attrs[i]
            val link = a.obj as? Obj.Link
            if (link != null) {
                val url = link.json.str("url") ?: ""
                out.append("<a href=\"").append(escape(url)).append("\">").append(escape(Links.displayTitle(link.json.str("title") ?: "", url))).append("</a>")
                i++
                continue
            }
            // A run of characters formatted alike.
            var j = i
            while (j < s.length && s.attrs[j].obj == null && s.attrs[j].copy() == a && s.chars[j] != '\n') j++
            if (j == i) { out.append("<br>"); i++; continue }
            var run = escape(s.chars.substring(i, j)).replace("\t", "&emsp;")
            if (a.bold) run = "<b>$run</b>"
            if (a.italic) run = "<i>$run</i>"
            if (a.strike) run = "<s>$run</s>"
            a.highlight?.let { run = "<span style=\"background-color:${highlightCss[it] ?: "#fff59d"}\">$run</span>" }
            out.append(run)
            i = j
        }
        return out.toString()
    }
}
