import org.automerge.AmValue
import org.automerge.Document
import org.automerge.ObjectId
import org.automerge.ObjectType
import java.io.File

/**
 * Blocks probe (specs/long/2026-12-05-automerge-storage-spike.md). automerge-java 0.0.9 has no splitBlock or spans,
 * but a block is only a map inserted into the text: this reads JS's blocks and writes its own with plain inserts.
 */
fun blocks(jsFile: File, out: File) {
    val js = Document.load(jsFile.readBytes())
    val textId = (js.get(ObjectId.ROOT, "text").get() as AmValue.Text).id
    val text = js.text(textId).get()
    println("JVM reads JS's text: ${text.replace("\n", "\\n")}")
    for ((i, c) in text.withIndex()) if (c == '￼') {
        val block = js.get(textId, i.toLong()).orElse(null)
        val map = block as? AmValue.Map
        println("  at $i: ${block?.javaClass?.simpleName} ${map?.let { m -> js.mapEntries(m.id).get().associate { it.key to it.value.toString() } }}")
    }

    val doc = Document()
    doc.change { tx ->
        val t = tx.set(ObjectId.ROOT, "text", ObjectType.TEXT)
        tx.spliceText(t, 0, 0, "Groceriesmilk")
        fun block(at: Long, type: String, attrs: Map<String, Any>) {
            val b = tx.insert(t, at, ObjectType.MAP)
            tx.set(b, "type", type)
            tx.set(b, "parents", ObjectType.LIST)
            val a = tx.set(b, "attrs", ObjectType.MAP)
            for ((k, v) in attrs) when (v) { is Int -> tx.set(a, k, v); is Boolean -> tx.set(a, k, v); else -> tx.set(a, k, v.toString()) }
        }
        block(9, "bullet", emptyMap())
        block(0, "heading", mapOf("level" to 1))
    }
    out.writeBytes(doc.save())
    println("JVM wrote ${out.name}")
}
