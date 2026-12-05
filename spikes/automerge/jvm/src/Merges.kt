import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.jsonPrimitive
import org.automerge.AmValue
import org.automerge.Document
import org.automerge.ObjectId
import org.automerge.ObjectType
import org.automerge.Transaction

// Concurrent edits to line styles, in mapping version 1 (markers in the text) and in the storage spike's block model
// (Mapping2.kt). Each scenario forks one document into two devices, edits both, merges, and prints the note's text.

private fun note(text: String) = JsonObject(mapOf("text" to JsonPrimitive(text), "bold" to JsonArray(emptyList()), "italic" to JsonArray(emptyList())))

private fun textOf(tx: Transaction) = (tx.get(ObjectId.ROOT, "text").get() as AmValue.Text).id

/** Mapping 1, as small as a text diff makes it: at `offset` from where `anchor` starts, deletes `delete` characters and inserts `insert`. */
private fun Transaction.edit(anchor: String, offset: Int, delete: Int, insert: String) {
    val t = textOf(this)
    val s = text(t).get()
    val at = s.indexOf(anchor).also { require(it >= 0) { "no $anchor in $s" } } + offset
    spliceText(t, s.codePointCount(0, at).toLong(), delete.toLong(), insert)
}

/** The block model: the block of paragraph `k` (0-based) and its index in the text. */
private fun Transaction.block(k: Int): Pair<ObjectId, Long> {
    val t = textOf(this)
    var n = -1
    for (i in 0 until length(t)) {
        val b = get(t, i).orElse(null) as? AmValue.Map ?: continue
        if (++n == k) return b.id to i
    }
    error("no paragraph $k")
}

private fun Transaction.style(k: Int, type: String, attrs: Map<String, Any> = emptyMap()) {
    val (b, _) = block(k)
    set(b, "type", type)
    val a = (get(b, "attrs").get() as AmValue.Map).id
    for ((key, v) in attrs) when (v) { is Boolean -> set(a, key, v); is Int -> set(a, key, v); else -> set(a, key, v.toString()) }
}

/** The block model: types `s` at offset `at` in paragraph `k`'s text. */
private fun Transaction.type(k: Int, at: Int, s: String) { val (_, i) = block(k); spliceText(textOf(this), i + 1 + at, 0, s) }

/** The block model: a new paragraph at offset `at` in paragraph `k`, with `k`'s style (Return). */
private fun Transaction.split(k: Int, at: Int) {
    val (b, i) = block(k)
    val type = (get(b, "type").get() as AmValue.Str).value
    val nb = insert(textOf(this), i + 1 + at, ObjectType.MAP)
    set(nb, "type", type); set(nb, "parents", ObjectType.LIST); set(nb, "attrs", ObjectType.MAP)
}

/** The block model: paragraph `k` joined onto the one before it (Backspace at its start). */
private fun Transaction.join(k: Int) { val (_, i) = block(k); delete(textOf(this), i) }

private class Scenario(val name: String, val text: String, val v1: Pair<(Transaction) -> Unit, (Transaction) -> Unit>, val v2: Pair<(Transaction) -> Unit, (Transaction) -> Unit>)

fun merges() {
    val list = "Shopping\n• milk\n• eggs"
    val scenarios = listOf(
        Scenario("Two style changes: A makes milk a checklist, B a quote", list,
            { tx: Transaction -> tx.edit("• milk", 0, 2, "[ ] ") } to { tx: Transaction -> tx.edit("• milk", 0, 2, "> ") },
            { tx: Transaction -> tx.style(1, "checklist", mapOf("checked" to false)) } to { tx: Transaction -> tx.style(1, "quote") }),
        Scenario("Typing vs style: A types \"oat \" before milk, B makes it a heading", list,
            { tx: Transaction -> tx.edit("milk", 0, 0, "oat ") } to { tx: Transaction -> tx.edit("• milk", 0, 2, "# ") },
            { tx: Transaction -> tx.type(1, 0, "oat ") } to { tx: Transaction -> tx.style(1, "heading", mapOf("level" to 1)) }),
        Scenario("Two heading levels: A makes the H1 an H2, B an H3", "# Shopping\nmilk",
            { tx: Transaction -> tx.edit("# ", 0, 0, "#") } to { tx: Transaction -> tx.edit("# ", 0, 0, "##") },
            { tx: Transaction -> tx.style(0, "heading", mapOf("level" to 2)) } to { tx: Transaction -> tx.style(0, "heading", mapOf("level" to 3)) }),
        Scenario("Split vs style: A presses Return in mi|lk, B checks milk", list,
            { tx: Transaction -> tx.edit("milk", 2, 0, "\n• ") } to { tx: Transaction -> tx.edit("• milk", 0, 2, "[x] ") },
            { tx: Transaction -> tx.split(1, 2) } to { tx: Transaction -> tx.style(1, "checklist", mapOf("checked" to true)) }),
        Scenario("Join vs style: A joins eggs onto milk, B checks eggs", list,
            { tx: Transaction -> tx.edit("\n• eggs", 0, 3, "") } to { tx: Transaction -> tx.edit("• eggs", 0, 2, "[x] ") },
            { tx: Transaction -> tx.join(2) } to { tx: Transaction -> tx.style(2, "checklist", mapOf("checked" to true)) }),
    )
    for (s in scenarios) {
        println(s.name)
        for ((label, model) in listOf("markers in text" to Triple(::fill, { d: Document -> render(d) }, s.v1), "blocks" to Triple(::fill2, { d: Document -> render2(d) }, s.v2))) {
            val base = Document()
            base.change { model.first(it, note(s.text)) }
            val a = base.fork(); val b = base.fork()
            a.change(model.third.first); b.change(model.third.second)
            a.merge(b); b.merge(a)
            val ta = model.second(a)["text"]!!.jsonPrimitive.content
            val tb = model.second(b)["text"]!!.jsonPrimitive.content
            check(ta == tb, "$label: both devices agree")
            println("        $label: ${ta.replace("\n", " ⏎ ")}")
        }
    }
}
