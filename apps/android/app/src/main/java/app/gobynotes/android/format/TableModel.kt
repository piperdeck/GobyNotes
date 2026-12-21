package app.gobynotes.android.format

import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive

/**
 * A table as its saved JSON (NoteFormat.md, "Table"), and what the table editor does to it. Every change
 * keeps the parts in step (cells, formatting, column widths and row heights, frozen rows and columns,
 * and the images, links, widgets and stamps in cells) and keeps keys this version doesn't know.
 */
object TableModel {
    private val flatLists = listOf("images", "links", "widgets", "stamps")

    fun cells(t: JsonObject): List<List<String>> =
        t.array("cells")?.map { row -> (row as? JsonArray)?.map { (it as? JsonPrimitive)?.content ?: "" } ?: emptyList() }
            ?.takeIf { it.isNotEmpty() && it[0].isNotEmpty() } ?: listOf(listOf(""))

    fun rows(t: JsonObject) = cells(t).size
    fun columns(t: JsonObject) = cells(t).maxOf { it.size }

    /**
     * The table rebuilt with `rows` × `columns` cells, each new row and column taken from the old one
     * `rowFrom` and `columnFrom` name (null for a new, empty one). Objects in cells that are gone are dropped.
     */
    fun remap(t: JsonObject, rows: Int, columns: Int, rowFrom: (Int) -> Int?, columnFrom: (Int) -> Int?): JsonObject {
        val old = cells(t)
        val formatting = t.array("formatting")
        fun cell(grid: JsonArray?, r: Int?, c: Int?): JsonElement? = if (r == null || c == null) null else ((grid?.getOrNull(r) as? JsonArray)?.getOrNull(c))
        val newCells = JsonArray((0 until rows).map { r -> JsonArray((0 until columns).map { c ->
            json(rowFrom(r)?.let { or -> columnFrom(c)?.let { oc -> old.getOrNull(or)?.getOrNull(oc) } } ?: "")
        }) })
        val newFormatting = JsonArray((0 until rows).map { r -> JsonArray((0 until columns).map { c ->
            cell(formatting, rowFrom(r), columnFrom(c)) ?: JsonObject(emptyMap())
        }) })
        fun sizes(key: String, count: Int, from: (Int) -> Int?): JsonArray? {
            val list = t.array(key)
            val out = (0 until count).map { i -> from(i)?.let { list?.getOrNull(it) } ?: JsonNull }
            return JsonArray(out).takeIf { a -> a.any { it !is JsonNull } }
        }
        val changes = ArrayList<Pair<String, JsonElement?>>()
        changes += "cells" to newCells
        changes += "formatting" to newFormatting.takeIf { g -> g.any { row -> (row as JsonArray).any { (it as JsonObject).isNotEmpty() } } }
        changes += "columnWidths" to sizes("columnWidths", columns, columnFrom)
        changes += "rowHeights" to sizes("rowHeights", rows, rowFrom)
        for (key in flatLists) {
            val moved = t.objects(key).mapNotNull { o ->
                val r = (0 until rows).firstOrNull { rowFrom(it) == o.int("row") } ?: return@mapNotNull null
                val c = (0 until columns).firstOrNull { columnFrom(it) == o.int("column") } ?: return@mapNotNull null
                o.with("row" to json(r), "column" to json(c))
            }
            changes += key to JsonArray(moved).takeIf { it.isNotEmpty() }
        }
        for ((key, count) in listOf("frozenRows" to rows, "frozenColumns" to columns)) {
            val f = minOf(t.int(key) ?: 0, count - 1, 3)
            changes += key to (if (f > 0) json(f) else null)
        }
        return t.with(*changes.toTypedArray())
    }

    private val same: (Int) -> Int? = { it }

    fun insertRow(t: JsonObject, at: Int) = remap(t, rows(t) + 1, columns(t), { if (it < at) it else if (it == at) null else it - 1 }, same)
    fun insertColumn(t: JsonObject, at: Int) = remap(t, rows(t), columns(t) + 1, same) { if (it < at) it else if (it == at) null else it - 1 }
    fun deleteRow(t: JsonObject, at: Int) = if (rows(t) <= 1) t else remap(t, rows(t) - 1, columns(t), { if (it < at) it else it + 1 }, same)
    fun deleteColumn(t: JsonObject, at: Int) = if (columns(t) <= 1) t else remap(t, rows(t), columns(t) - 1, same) { if (it < at) it else it + 1 }

    /** Swaps row `at` with the next one (`by` = 1) or the one before (`by` = -1). */
    fun moveRow(t: JsonObject, at: Int, by: Int): JsonObject {
        val to = at + by
        if (to !in 0 until rows(t)) return t
        return remap(t, rows(t), columns(t), { if (it == at) to else if (it == to) at else it }, same)
    }

    fun moveColumn(t: JsonObject, at: Int, by: Int): JsonObject {
        val to = at + by
        if (to !in 0 until columns(t)) return t
        return remap(t, rows(t), columns(t), same) { if (it == at) to else if (it == to) at else it }
    }

    /** Freezes the first `count` rows (or columns), 0 to 3, always leaving one that scrolls. */
    fun freeze(t: JsonObject, rows: Boolean, count: Int): JsonObject {
        val f = minOf(count, 3, (if (rows) rows(t) else columns(t)) - 1).coerceAtLeast(0)
        return t.with((if (rows) "frozenRows" else "frozenColumns") to (if (f > 0) json(f) else null))
    }

    /** A column's width or a row's height, in points; null for no limit. */
    fun setSize(t: JsonObject, column: Boolean, index: Int, points: Double?): JsonObject {
        val key = if (column) "columnWidths" else "rowHeights"
        val count = if (column) columns(t) else rows(t)
        val list = (0 until count).map { i -> if (i == index) (points?.let(::json) ?: JsonNull) else (t.array(key)?.getOrNull(i) ?: JsonNull) }
        return t.with(key to JsonArray(list).takeIf { a -> a.any { it !is JsonNull } })
    }

    /**
     * One cell as a note's content (`text`, `bold`, `italic`, `strikethrough`, `highlights`, and the links,
     * widgets and stamps in it, without `row` and `column`), so the note editor can edit it.
     */
    fun cellNote(t: JsonObject, r: Int, c: Int): JsonObject {
        val f = ((t.array("formatting")?.getOrNull(r) as? JsonArray)?.getOrNull(c) as? JsonObject) ?: JsonObject(emptyMap())
        val highlights = f.entries.filter { it.key.startsWith("highlight-") }.flatMap { (k, v) ->
            (v as? JsonArray).orEmpty().mapNotNull { (it as? JsonArray)?.let { s -> JsonArray(s + json(k.removePrefix("highlight-"))) } }
        }
        fun here(key: String) = JsonArray(t.objects(key).filter { it.int("row") == r && it.int("column") == c }.map { JsonObject(it - "row" - "column") })
        return JsonObject(mapOf(
            "text" to json(cells(t).getOrNull(r)?.getOrNull(c) ?: ""),
            "bold" to (f["bold"] ?: JsonArray(emptyList())), "italic" to (f["italic"] ?: JsonArray(emptyList())),
            "strikethrough" to (f["strikethrough"] ?: JsonArray(emptyList())), "highlights" to JsonArray(highlights),
            "links" to here("links"), "widgets" to here("widgets"), "stamps" to here("stamps"),
        ))
    }

    /** The table with one cell's content taken from `note` (as `cellNote` gives it), keeping the cell's formatting kinds this version doesn't know. */
    fun setCell(t: JsonObject, r: Int, c: Int, note: JsonObject): JsonObject {
        val cells = cells(t).map { it.toMutableList() }.toMutableList()
        cells[r][c] = note.str("text") ?: ""
        val oldF = ((t.array("formatting")?.getOrNull(r) as? JsonArray)?.getOrNull(c) as? JsonObject) ?: JsonObject(emptyMap())
        val f = LinkedHashMap<String, JsonElement>()
        for ((k, v) in oldF) if (k !in listOf("bold", "italic", "strikethrough") && !k.startsWith("highlight-")) f[k] = v
        for (k in listOf("bold", "italic", "strikethrough")) note.array(k)?.takeIf { it.isNotEmpty() }?.let { f[k] = it }
        for (h in note.array("highlights").orEmpty()) {
            val a = h as? JsonArray ?: continue
            val color = (a.getOrNull(2) as? JsonPrimitive)?.content ?: "yellow"
            f["highlight-$color"] = JsonArray(((f["highlight-$color"] as? JsonArray).orEmpty()) + listOf(JsonArray(a.take(2))))
        }
        val grid = (0 until cells.size).map { rr -> (0 until cells[0].size).map { cc ->
            if (rr == r && cc == c) JsonObject(f) else ((t.array("formatting")?.getOrNull(rr) as? JsonArray)?.getOrNull(cc) ?: JsonObject(emptyMap()))
        } }
        val changes = ArrayList<Pair<String, JsonElement?>>()
        changes += "cells" to JsonArray(cells.map { row -> JsonArray(row.map(::json)) })
        changes += "formatting" to JsonArray(grid.map { JsonArray(it) }).takeIf { g -> grid.any { row -> row.any { (it as JsonObject).isNotEmpty() } } }
        for (key in listOf("links", "widgets", "stamps")) {
            val others = t.objects(key).filter { !(it.int("row") == r && it.int("column") == c) }
            val mine = note.objects(key).map { it.with("row" to json(r), "column" to json(c)) }
            changes += key to JsonArray((others + mine).sortedWith(compareBy({ it.int("row") }, { it.int("column") }, { it.int("location") }))).takeIf { it.isNotEmpty() }
        }
        return t.with(*changes.toTypedArray())
    }

    /** Tab-separated text pasted into a cell fills cells from that one, adding rows and columns as needed. */
    fun pasteGrid(t: JsonObject, r: Int, c: Int, text: String): JsonObject {
        val grid = text.trimEnd('\n').split('\n').map { it.split('\t') }
        var table = t
        val rows = maxOf(rows(t), r + grid.size)
        val columns = maxOf(columns(t), c + grid.maxOf { it.size })
        table = remap(table, rows, columns, { if (it < rows(t)) it else null }) { if (it < columns(t)) it else null }
        grid.forEachIndexed { dr, line -> line.forEachIndexed { dc, value ->
            table = setCell(table, r + dr, c + dc, JsonObject(mapOf("text" to json(value))))
        } }
        return table
    }

    /** The image a cell holds instead of text, if any. */
    fun image(t: JsonObject, r: Int, c: Int) = t.objects("images").firstOrNull { it.int("row") == r && it.int("column") == c }

    fun setImage(t: JsonObject, r: Int, c: Int, file: String?): JsonObject {
        val others = t.objects("images").filter { !(it.int("row") == r && it.int("column") == c) }
        val mine = file?.let { listOf(JsonObject(mapOf("row" to json(r), "column" to json(c), "file" to json(it)))) }.orEmpty()
        return t.with("images" to JsonArray(others + mine).takeIf { it.isNotEmpty() })
    }
}
