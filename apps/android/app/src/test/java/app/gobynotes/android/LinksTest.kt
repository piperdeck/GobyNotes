package app.gobynotes.android

import app.gobynotes.android.format.Links
import app.gobynotes.android.format.NoteLinkTarget
import app.gobynotes.android.format.Paste
import org.junit.Assert.assertEquals
import org.junit.Test

/** Links to pages and to other notes (specs/features/links.md). */
class LinksTest {
    private val id = "6F1D2A4E-0B7C-4E39-9A51-2C8D3E4F5A6B"

    @Test fun noteLinks() {
        assertEquals(NoteLinkTarget(id, null), NoteLinkTarget.parse("goby://note/$id"))
        // From before the rename, in lowercase, with a slash; and to a heading.
        assertEquals(NoteLinkTarget(id, null), NoteLinkTarget.parse("Stickler://note/${id.lowercase()}/"))
        assertEquals(NoteLinkTarget(id, "to do+more"), NoteLinkTarget.parse("goby://note/$id#to%20do+more"))
        assertEquals(NoteLinkTarget(id, null), NoteLinkTarget.parse("goby://note/$id#"))
        for (no in listOf("goby://note/", "goby://note/nonsense", "https://example.com/note/$id")) assertEquals(no, null, NoteLinkTarget.parse(no))
    }

    @Test fun titles() {
        assertEquals("Docs", Links.displayTitle(" Docs ", "https://example.com"))
        assertEquals("example.com", Links.displayTitle("", "https://www.example.com/a?b"))
        assertEquals("New Link", Links.displayTitle("", ""))
        assertEquals("Groceries", Links.displayTitle("", "goby://note/$id") { "Groceries" })
        assertEquals("Missing Note", Links.displayTitle("", "goby://note/$id"))
        assertEquals("Missing Heading", Links.displayTitle("", "goby://note/$id#top"))
    }

    @Test fun textThatIsOnlyAnAddress() {
        assertEquals("HTTPS://example.com/a", Paste.webURL("  HTTPS://example.com/a\n"))
        for (no in listOf("see https://example.com", "https://a.com https://b.com", "ftp://a.com", "")) assertEquals(no, null, Paste.webURL(no))
    }
}
