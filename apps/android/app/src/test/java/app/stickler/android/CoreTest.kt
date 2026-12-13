package app.stickler.android

import org.automerge.AmValue
import org.automerge.Document
import org.automerge.ObjectId
import org.automerge.ObjectType
import org.junit.Assert.assertEquals
import org.junit.Test
import uniffi.stickler_core.noteDocument
import uniffi.stickler_core.noteDocumentSummary

/** The Rust core (core/, specs/initiatives/rust-core.md) through UniFFI, beside automerge-java, as the Mac's CoreTests. */
class CoreTest {
    @Test fun documentsCrossBetweenTheCoreAndAutomergeJava() {
        val made = noteDocument("a😀b", "piper")
        val doc = Document.load(made)
        val text = doc.get(ObjectId.ROOT, "text").get() as AmValue.Text
        assertEquals("a😀b", doc.text(text.id).get())

        val javaDoc = Document()
        javaDoc.startTransaction().use { tx ->
            tx.spliceText(tx.set(ObjectId.ROOT, "text", ObjectType.TEXT), 0, 0, "x😀")
            tx.commit()
        }
        val summary = noteDocumentSummary(javaDoc.save())
        assertEquals("x😀", summary.text)
        assertEquals(3uL, summary.utf16Length)
        assertEquals("piper", noteDocumentSummary(made).lastMessage)
    }
}
