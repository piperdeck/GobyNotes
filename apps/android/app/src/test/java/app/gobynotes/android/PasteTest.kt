package app.gobynotes.android

import app.gobynotes.android.format.Obj
import app.gobynotes.android.format.Paste
import app.gobynotes.android.format.Styled
import app.gobynotes.android.format.str
import app.gobynotes.android.format.int
import app.gobynotes.android.format.bool
import org.junit.Assert.assertEquals
import org.junit.Test

/** What a `:paste` writes of copied text, as the Mac's paste does (`NoteEditText.writeCopied`). */
class PasteTest {
    private fun convert(text: String, first: Paste.FirstLine = Paste.FirstLine.CONVERT): Styled =
        Styled(Paste.sanitize(text)).also { Paste.makeChips(it); Paste.makeTables(it); Paste.normalizeLists(it, first) }

    @Test fun linksBecomeChips() {
        val lone = convert("  https://example.com/x  ")
        assertEquals("￼", lone.toString())
        assertEquals("https://example.com/x", lone.attrs[0].obj!!.json.str("url"))
        val md = convert("see [Docs](https://d.io/a) and [x](ftp://no)")
        assertEquals("see ￼ and [x](ftp://no)", md.toString())
        assertEquals("Docs", (md.attrs[4].obj as Obj.Link).json.str("title"))
    }

    @Test fun tables() {
        val s = convert("| a | b |\n| --- | :-: |\n| 1 | x\\|y |\nend")
        val table = s.objects().map { it.second }.filterIsInstance<Obj.Table>().single()
        assertEquals("""[["a","b"],["1","x|y"]]""", table.json["cells"].toString())
        assertEquals("￼\nend", s.toString())
    }

    /** Each line's style, as its name (a heading's with its level, a checked item's with `x`), or null for body text. */
    private fun styles(s: Styled) = app.gobynotes.android.format.Note.lineStarts(s.chars).map { at ->
        s.lineStyle(at)?.let { it.str("style") + (it.int("level") ?: "") + (if (it.bool("checked") == true) "x" else "") }
    }

    @Test fun listsAndQuotes() {
        val s = convert("- one\n  - two\n- [ ] task\n* [x] done\n> quote\n> > deeper\n1. step\n## Head")
        assertEquals("one\n\ttwo\ntask\ndone\nquote\n\tdeeper\nstep\nHead", s.toString())
        assertEquals(listOf("bullet", "bullet", "checklist", "checklistx", "quote", "quote", "numbered", "heading2"), styles(s))
        // The first line joins the line it's pasted into: converted, or stripped.
        convert("- one\n- two", Paste.FirstLine.STRIP).let { assertEquals("one\ntwo", it.toString()); assertEquals(listOf(null, "bullet"), styles(it)) }
        // Code stays as it is.
        assertEquals("```\n- x\n```", convert("```\n- x\n```").toString())
    }
}
