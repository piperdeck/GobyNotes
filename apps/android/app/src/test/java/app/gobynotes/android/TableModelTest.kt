package app.gobynotes.android

import app.gobynotes.android.format.Note
import app.gobynotes.android.format.TableModel
import app.gobynotes.android.format.json
import app.gobynotes.android.format.objects
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import java.io.File

/** The table editor's changes to a table, on the shared `table.json` fixture. */
class TableModelTest {
    private val table: JsonObject = run {
        val dir = generateSequence(File("").absoluteFile) { it.parentFile }.map { File(it, "format/fixtures/notes") }.first { it.isDirectory }
        Note.load(File(dir, "table.json").readText())!!.tables.single()
    }

    @Test fun insertingARowMovesEverythingBelowIt() {
        val t = TableModel.insertRow(table, 1)
        assertEquals(listOf(listOf("Item", "Price", "When"), listOf("", "", ""), listOf("Tea ￼", "3.50", "￼"), listOf("￼", "", "x")), TableModel.cells(t))
        assertEquals(listOf(2), t.objects("links").map { it["row"].toString().toInt() })
        assertEquals("[null,null,44,null]", t["rowHeights"].toString())
        assertEquals("{}", (t["formatting"] as JsonArray)[1].let { (it as JsonArray)[0] }.toString())
        // Keys this version doesn't know about the table stay.
        assertEquals(table.keys - setOf("cells", "formatting", "rowHeights", "links", "stamps", "images", "widgets"),
            t.keys - setOf("cells", "formatting", "rowHeights", "links", "stamps", "images", "widgets"))
    }

    @Test fun deletingAColumnDropsItsObjects() {
        val t = TableModel.deleteColumn(table, 0)
        assertEquals(listOf(listOf("Price", "When"), listOf("3.50", "￼"), listOf("", "x")), TableModel.cells(t))
        assertNull(t["links"])
        assertEquals(listOf(0), t.objects("images").map { it["column"].toString().toInt() })
        assertEquals("[null,80.5]", t["columnWidths"].toString())
        // The frozen column was the deleted one's count: still 1, as long as one column scrolls.
        assertEquals(1, t["frozenColumns"].toString().toInt())
    }

    @Test fun movingAndFreezing() {
        val t = TableModel.moveRow(table, 1, 1)
        assertEquals(listOf("￼", "", "x"), TableModel.cells(t)[1])
        assertEquals(listOf(2), t.objects("links").map { it["row"].toString().toInt() })
        assertEquals(table, TableModel.moveRow(table, 0, -1))
        assertEquals(2, TableModel.freeze(table, rows = true, count = 2)["frozenRows"].toString().toInt())
        assertNull(TableModel.freeze(table, rows = true, count = 0)["frozenRows"])
    }

    @Test fun cellsRoundTripThroughTheNoteEditor() {
        for (r in 0 until 3) for (c in 0 until 3) assertEquals(table, TableModel.setCell(table, r, c, TableModel.cellNote(table, r, c)))
        val cell = TableModel.cellNote(table, 1, 0)
        assertEquals("[[0,3,\"pink\"]]", cell["highlights"].toString())
        val bold = TableModel.setCell(table, 1, 1, JsonObject(mapOf("text" to json("4.00"), "bold" to JsonArray(listOf(JsonArray(listOf(json(0), json(4))))))))
        assertEquals("4.00", TableModel.cells(bold)[1][1])
        assertEquals("{\"bold\":[[0,4]]}", ((bold["formatting"] as JsonArray)[1] as JsonArray)[1].toString())
    }

    @Test fun pastingTabSeparatedTextFillsCells() {
        val t = TableModel.pasteGrid(table, 2, 2, "a\tb\nc\td\n")
        assertEquals(listOf(listOf("Item", "Price", "When", ""), listOf("Tea ￼", "3.50", "￼", ""), listOf("￼", "", "a", "b"), listOf("", "", "c", "d")), TableModel.cells(t))
    }
}
