import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.int
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import org.automerge.AmValue
import org.automerge.ObjectId
import org.automerge.ObjectType
import org.automerge.Read
import org.automerge.Transaction

// The storage spike's model (specs/long/2026-12-05-automerge-storage-spike.md): a note as an Automerge document whose
// text holds only what's shown. Every paragraph starts with a block (a map in the text, as JS's splitBlock makes),
// replacing its "\n" and its marker or heading marks; tabs stay in the text. Paragraph-level data lives in the block's
// attrs: the numbered item's options, the heading anchor, the fold, the smart-checklist item. Code-block lines are
// "paragraph" blocks with their text untouched, so fences stay text. Everything else is mapping version 1 (Mapping.kt).
// To compare with today's files, the document is rendered back to a formatVersion 1 note.

/** A paragraph of a formatVersion 1 note: where it starts (UTF-16), its tabs, and its style. */
private data class Para(val start: Int, val indent: Int, val prefix: Int, val type: String, val attrs: Map<String, JsonElement>)

private fun paragraphs(text: String): List<Para> {
    val starts = listOf(0) + text.indices.filter { text[it] == '\n' }.map { it + 1 }
    val lines = text.split("\n")
    // Fenced code blocks: a fence line opens one and the next closes it; a fence with no partner is text.
    val fence = Regex("^\t*```[A-Za-z0-9+#_.\\-]*$")
    val inCode = BooleanArray(lines.size)
    var open: Int? = null
    for ((i, l) in lines.withIndex()) if (fence.matches(l)) {
        val o = open
        if (o == null) open = i else { for (k in o..i) inCode[k] = true; open = null }
    }
    return lines.mapIndexed { i, line ->
        val indent = line.takeWhile { it == '\t' }.length
        val rest = line.substring(indent)
        fun p(prefix: Int, type: String, attrs: Map<String, JsonElement> = emptyMap()) = Para(starts[i], indent, prefix, type, attrs)
        when {
            inCode[i] -> p(0, "paragraph")
            rest.startsWith("> ") -> p(2, "quote")
            rest.startsWith("• ") -> p(2, "bullet")
            rest.startsWith("[ ] ") -> p(4, "checklist", mapOf("checked" to JsonPrimitive(false)))
            rest.startsWith("[x] ") || rest.startsWith("[X] ") -> p(4, "checklist", mapOf("checked" to JsonPrimitive(true)))
            rest.startsWith("￼ ") -> p(2, "numbered")
            else -> {
                val level = rest.takeWhile { it == '#' }.length
                if (level in 1..6 && rest.length > level && rest[level] == ' ') p(level + 1, "heading", mapOf("level" to JsonPrimitive(level)))
                else p(0, "paragraph")
            }
        }
    }
}

/** Fills `tx` with `note` (formatVersion 1) in the block model. */
fun fill2(tx: Transaction, note: JsonObject) {
    val text = note["text"]?.jsonPrimitive?.content ?: ""
    val paras = paragraphs(text)
    val starts = paras.associateBy { it.start }
    fun loc(e: JsonElement) = (e as? JsonObject)?.get("location")?.jsonPrimitive?.int ?: e.jsonPrimitive.int
    fun without(e: JsonElement) = JsonObject(e.jsonObject - "location")

    // Paragraph-level data comes out of mapping 1's object lists and goes into the blocks.
    val extra = HashMap<Int, MutableMap<String, JsonElement>>()
    val v1 = note.toMutableMap()
    fun take(key: String, name: String, belongs: (JsonElement) -> Boolean, value: (JsonElement) -> JsonElement, at: (JsonElement) -> Int) {
        val list = note[key] as? JsonArray ?: return
        val (moved, kept) = list.partition(belongs)
        for (e in moved) extra.getOrPut(at(e)) { mutableMapOf() }[name] = value(e)
        if (kept.isEmpty()) v1.remove(key) else v1[key] = JsonArray(kept)
    }
    take("anchors", "anchor", { loc(it) in starts }, ::without, ::loc)
    take("collapsed", "collapsed", { loc(it) in starts }, { JsonPrimitive(true) }, ::loc)
    take("checklist", "checklistItem", { it.jsonObject["kind"]?.jsonPrimitive?.content == "item" && loc(it) in starts }, ::without, ::loc)
    val numbered = paras.filter { it.type == "numbered" }.associateBy { it.start + it.indent }
    take("widgets", "numlist", { loc(it) in numbered }, ::without) { numbered.getValue(loc(it)).start }
    fill(tx, JsonObject(v1))

    val textId = (tx.get(ObjectId.ROOT, "text").get() as AmValue.Text).id
    val off = Offsets(text)
    // From the last paragraph back, so earlier offsets still hold.
    for ((i, p) in paras.withIndex().reversed()) {
        val markerAt = off.toDoc(p.start + p.indent)
        if (p.prefix > 0) tx.spliceText(textId, markerAt, off.toDoc(p.start + p.indent + p.prefix) - markerAt, "")
        // The block goes in after the "\n", which then goes: inserted where a formatting run ends (before the
        // "\n"), a block would take the run's mark, since marks expand after.
        val at = if (i == 0) 0L else off.toDoc(p.start)
        val block = tx.insert(textId, at, ObjectType.MAP)
        if (i > 0) tx.spliceText(textId, at - 1, 1, "")
        tx.set(block, "type", p.type)
        tx.set(block, "parents", ObjectType.LIST)
        val attrs = tx.set(block, "attrs", ObjectType.MAP)
        for ((k, v) in p.attrs + extra[p.start].orEmpty()) putValue(tx, attrs, k, v)
    }
}

/** The document rendered back to a formatVersion 1 note. */
fun render2(doc: Read): JsonObject {
    val textId = (doc.get(ObjectId.ROOT, "text").get() as AmValue.Text).id
    val shown = doc.text(textId).get()
    val out = StringBuilder()
    val toV1 = IntArray(shown.codePointCount(0, shown.length) + 1)
    val located = HashMap<String, MutableList<Pair<Int, JsonElement>>>()
    fun add(key: String, at: Int, e: JsonElement) = located.getOrPut(key) { mutableListOf() }.add(at to e)
    var i = 0      // index in the document (code points)
    var u = 0      // UTF-16 index in `shown`
    var first = true
    while (u < shown.length) {
        val cp = shown.codePointAt(u)
        val block = if (cp == 0xFFFC) doc.get(textId, i.toLong()).orElse(null) as? AmValue.Map else null
        toV1[i] = out.length
        if (block == null) { out.appendCodePoint(cp); i++; u += Character.charCount(cp); continue }
        if (!first) out.append('\n')
        first = false
        val paraStart = out.length
        val type = str(doc, doc.get(block.id, "type").orElse(null))
        val attrs = (doc.get(block.id, "attrs").orElse(null) as? AmValue.Map)?.let { a ->
            doc.mapEntries(a.id).get().associate { it.key to valueOf(doc, it.value) }
        } ?: emptyMap()
        i++; u++
        // Tabs come first in a formatVersion 1 line, then the marker.
        while (u < shown.length && shown[u] == '\t') { toV1[i] = out.length; out.append('\t'); i++; u++ }
        val markerAt = out.length
        out.append(when (type) {
            "quote" -> "> "
            "bullet" -> "• "
            "checklist" -> if (attrs["checked"]?.jsonPrimitive?.content == "true") "[x] " else "[ ] "
            "numbered" -> "￼ "
            "heading" -> "#".repeat(attrs["level"]?.jsonPrimitive?.content?.toDouble()?.toInt() ?: 1) + " "
            else -> ""
        })
        fun at(e: JsonElement, location: Int) = JsonObject(mapOf("location" to JsonPrimitive(location)) + e.jsonObject)
        attrs["numlist"]?.let { add("widgets", markerAt, at(it, markerAt)) }
        attrs["anchor"]?.let { add("anchors", paraStart, at(it, paraStart)) }
        attrs["checklistItem"]?.let { add("checklist", paraStart, at(it, paraStart)) }
        if (attrs["collapsed"] != null) add("collapsed", paraStart, JsonPrimitive(paraStart))
    }
    toV1[i] = out.length

    val note = render(doc, out.toString()) { toV1[it.toInt()] }.toMutableMap()
    for ((key, list) in located) {
        val all = (note[key] as? JsonArray).orEmpty().map { e -> ((e as? JsonObject)?.get("location") ?: e).jsonPrimitive.int to e } + list
        note[key] = JsonArray(all.sortedBy { it.first }.map { it.second })
    }
    return JsonObject(note)
}

private fun str(doc: Read, v: AmValue?): String = when (v) {
    is AmValue.Str -> v.value
    is AmValue.Text -> doc.text(v.id).get()  // JS writes a block's strings as texts
    else -> ""
}
