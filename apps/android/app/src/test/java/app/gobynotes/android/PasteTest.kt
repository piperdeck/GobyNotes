package app.gobynotes.android

import app.gobynotes.android.format.Obj
import app.gobynotes.android.format.Paste
import app.gobynotes.android.format.StampFormat
import app.gobynotes.android.format.Styled
import app.gobynotes.android.format.str
import app.gobynotes.android.format.int
import app.gobynotes.android.format.bool
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.time.LocalDateTime
import java.time.ZoneOffset

/** Pasted text turned into note content, as the Mac's paste does. */
class PasteTest {
    private fun convert(text: String, first: Paste.FirstLine = Paste.FirstLine.CONVERT): Styled =
        Styled(Paste.sanitize(text)).also { Paste.convert(it, first, inCode = false, stampFormat = StampFormat.ISO) }

    @Test fun highlights() {
        val s = convert("a ==bright== b `==code==`")
        assertEquals("a bright b `==code==`", s.toString())
        assertEquals("yellow", s.attrs[2].highlight)
        assertNull(s.attrs[0].highlight)
    }

    @Test fun linksBecomeChips() {
        val lone = convert("  https://example.com/x  ")
        assertEquals("￼", lone.toString())
        assertEquals("https://example.com/x", lone.attrs[0].obj!!.json.str("url"))
        val md = convert("see [Docs](https://d.io/a) and [x](ftp://no)")
        assertEquals("see ￼ and [x](ftp://no)", md.toString())
        assertEquals("Docs", (md.attrs[4].obj as Obj.Link).json.str("title"))
    }

    @Test fun stampsAndWidgetsAndTables() {
        val s = convert("due [2026-11-19 14:30] or [2026-11-20]\n:sum ↑\n---\n| a | b |\n| --- | :-: |\n| 1 | x\\|y |\nend")
        val objects = s.objects().map { it.second }
        assertEquals(listOf("now", "today"), objects.filterIsInstance<Obj.Stamp>().map { it.json.str("kind") })
        assertEquals(listOf("sum" to "up", "hr" to "down"), objects.filterIsInstance<Obj.Widget>().map { it.json.str("kind") to it.json.str("direction") })
        val table = objects.filterIsInstance<Obj.Table>().single()
        assertEquals("""[["a","b"],["1","x|y"]]""", table.json["cells"].toString())
        assertEquals("due ￼ or ￼\n￼\n￼\n￼\nend", s.toString())
        val date = (objects[0] as Obj.Stamp).json.str("date")!!
        assertEquals(LocalDateTime.of(2026, 11, 19, 14, 30).atZone(java.time.ZoneId.systemDefault()).toInstant().toString().replace(".000", ""), date)
        assertNull(Paste.parseStamp("hello world", StampFormat.ISO))
        assertEquals("today", Paste.parseStamp("2026-01-02", StampFormat.ISO, ZoneOffset.UTC)!!.first)
    }

    /** Each line's style, as its name (a heading's with its level, a checked item's with `x`), or null for body text. */
    private fun styles(s: Styled) = app.gobynotes.android.format.Note.lineStarts(s.chars).map { at ->
        s.lineStyle(at)?.let { it.str("style") + (it.int("level") ?: "") + (if (it.bool("checked") == true) "x" else "") }
    }

    @Test fun listsAndQuotes() {
        val s = convert("- one\n  - two\n- [ ] task\n* [x] done\n> quote\n> > deeper\n1. step\n## Head")
        assertEquals("one\n\ttwo\ntask\ndone\nquote\n\tdeeper\nstep\nHead", s.toString())
        assertEquals(listOf("bullet", "bullet", "checklist", "checklistx", "quote", "quote", "numbered", "heading2"), styles(s))
        // The first line joins the line it's pasted into: converted, stripped or kept as it was.
        convert("- one\n- two", Paste.FirstLine.STRIP).let { assertEquals("one\ntwo", it.toString()); assertEquals(listOf(null, "bullet"), styles(it)) }
        convert("- one\n- two", Paste.FirstLine.KEEP).let { assertEquals("- one\ntwo", it.toString()); assertEquals(listOf(null, "bullet"), styles(it)) }
        // Code stays as it is.
        assertEquals("```\n- x\n```", convert("```\n- x\n```").toString())
    }
}
