package app.gobynotes.android

import app.gobynotes.android.format.Note
import app.gobynotes.android.format.TableModel
import app.gobynotes.android.format.json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import org.junit.Assert.assertEquals
import org.junit.Test
import java.io.File

/** What the table editor still changes in a table itself (rows, columns and sizes are the core's `editTable`), on the shared `table.json` fixture. */
class TableModelTest {
    private val table: JsonObject = run {
        val dir = generateSequence(File("").absoluteFile) { it.parentFile }.map { File(it, "format/fixtures/notes") }.first { it.isDirectory }
        Note.load(File(dir, "table.json").readText())!!.tables.single()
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
