import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.int
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonPrimitive
import org.automerge.AmValue
import org.automerge.Document
import org.automerge.ExpandMark
import org.automerge.ObjectId
import org.automerge.ObjectType
import org.automerge.Read
import org.automerge.Transaction

// The same mapping as swift/Sources/spike/Mapping.swift (see its header). automerge-java counts text in code points, so every
// offset goes through Offsets.

val rangeMarks = mapOf("bold" to "bold", "italic" to "italic", "strikethrough" to "strikethrough", "highlights" to "highlight")
val locatedKeys = listOf("links", "images", "widgets", "tables", "stamps", "checklist", "anchors", "collapsed")

const val objectMark = "obj:"
fun newObjectId() = java.util.UUID.randomUUID().toString().take(8).uppercase()

class Offsets(private val text: String) {
    fun toDoc(utf16: Int): Long = text.codePointCount(0, utf16).toLong()
    fun fromDoc(n: Long): Int = text.offsetByCodePoints(0, n.toInt())
}

// Note → document

fun fill(tx: Transaction, note: JsonObject) {
    val text = note["text"]?.jsonPrimitive?.content ?: ""
    val textId = tx.set(ObjectId.ROOT, "text", ObjectType.TEXT)
    tx.spliceText(textId, 0, 0, text)
    val off = Offsets(text)

    for ((key, name) in rangeMarks) {
        for (r in note[key]?.jsonArray ?: JsonArray(emptyList())) {
            val a = r.jsonArray
            val loc = a[0].jsonPrimitive.int
            val len = a[1].jsonPrimitive.int
            val start = off.toDoc(loc)
            val end = off.toDoc(loc + len)
            if (a.size > 2) tx.mark(textId, start, end, name, a[2].jsonPrimitive.content, ExpandMark.AFTER)
            else tx.mark(textId, start, end, name, true, ExpandMark.AFTER)
        }
    }

    val objects = tx.set(ObjectId.ROOT, "objects", ObjectType.MAP)
    val length = tx.length(textId)
    for (key in locatedKeys) {
        val list = note[key] as? JsonArray ?: continue
        val mapId = tx.set(objects, key, ObjectType.MAP)
        for (item in list) {
            val fields = (item as? JsonObject)?.toMutableMap() ?: mutableMapOf()
            val loc = (fields.remove("location") ?: item).jsonPrimitive.int
            val id = newObjectId()
            val element = tx.set(mapId, id, ObjectType.MAP)
            val at = off.toDoc(loc)
            if (at >= length) tx.set(element, "end", true)
            else tx.mark(textId, at, at + 1, objectMark + id, true, ExpandMark.NONE)
            for ((k, v) in fields) put(tx, element, k, v)
        }
    }

    val props = tx.set(ObjectId.ROOT, "props", ObjectType.MAP)
    for ((k, v) in note) if (k != "text" && k !in rangeMarks && k !in locatedKeys) put(tx, props, k, v)
}

fun putValue(tx: Transaction, obj: ObjectId, key: String, v: JsonElement) = put(tx, obj, key, v)
fun valueOf(doc: Read, v: AmValue): JsonElement = value(doc, v)

private fun put(tx: Transaction, obj: ObjectId, key: String, v: JsonElement) {
    when (v) {
        is JsonNull -> tx.setNull(obj, key)
        is JsonPrimitive -> when {
            v.isString -> tx.set(obj, key, v.content)
            v.booleanOrNull != null -> tx.set(obj, key, v.booleanOrNull!!)
            else -> v.content.toLongOrNull()?.let { tx.set(obj, key, org.automerge.NewValue.integer(it)) }
                ?: tx.set(obj, key, v.content.toDouble())
        }
        is JsonArray -> fillObject(tx, tx.set(obj, key, ObjectType.LIST), v)
        is JsonObject -> fillObject(tx, tx.set(obj, key, ObjectType.MAP), v)
    }
}

private fun insert(tx: Transaction, obj: ObjectId, i: Long, v: JsonElement) {
    when (v) {
        is JsonNull -> tx.insertNull(obj, i)
        is JsonPrimitive -> when {
            v.isString -> tx.insert(obj, i, v.content)
            v.booleanOrNull != null -> tx.insert(obj, i, v.booleanOrNull!!)
            else -> v.content.toLongOrNull()?.let { tx.insert(obj, i, org.automerge.NewValue.integer(it)) }
                ?: tx.insert(obj, i, v.content.toDouble())
        }
        is JsonArray -> fillObject(tx, tx.insert(obj, i, ObjectType.LIST), v)
        is JsonObject -> fillObject(tx, tx.insert(obj, i, ObjectType.MAP), v)
    }
}

private fun fillObject(tx: Transaction, obj: ObjectId, v: JsonElement) {
    when (v) {
        is JsonArray -> v.forEachIndexed { i, e -> insert(tx, obj, i.toLong(), e) }
        is JsonObject -> for ((k, e) in v) put(tx, obj, k, e)
        else -> {}
    }
}

// Document → note

fun render(doc: Read, v1Text: String? = null, fromDoc: ((Long) -> Int)? = null): JsonObject {
    val textId = (doc.get(ObjectId.ROOT, "text").get() as AmValue.Text).id
    val text = v1Text ?: doc.text(textId).get()
    val from = fromDoc ?: Offsets(text)::fromDoc
    val note = mutableMapOf<String, JsonElement>("text" to JsonPrimitive(text))

    (doc.get(ObjectId.ROOT, "props").orElse(null) as? AmValue.Map)?.let { props ->
        for (e in doc.mapEntries(props.id).get()) note[e.key] = value(doc, e.value)
    }

    val ranges = mutableMapOf<String, MutableList<JsonArray>>()
    val places = mutableMapOf<String, Int>()  // object ID → UTF-16 location
    for (m in doc.marks(textId)) {
        if (m.name.startsWith(objectMark)) { places[m.name.removePrefix(objectMark)] = from(m.start); continue }
        val key = rangeMarks.entries.firstOrNull { it.value == m.name }?.key ?: continue
        val loc = from(m.start)
        val len = from(m.end) - loc
        val v = m.value
        val entry = when {
            v is AmValue.Str -> JsonArray(listOf(JsonPrimitive(loc), JsonPrimitive(len), JsonPrimitive(v.value)))
            v is AmValue.Bool && v.value -> JsonArray(listOf(JsonPrimitive(loc), JsonPrimitive(len)))
            else -> continue
        }
        ranges.getOrPut(key) { mutableListOf() }.add(entry)
    }
    for (key in listOf("bold", "italic")) note[key] = JsonArray(emptyList())  // always written, even when empty
    for ((key, list) in ranges) note[key] = JsonArray(list.sortedBy { it[0].jsonPrimitive.int })

    (doc.get(ObjectId.ROOT, "objects").orElse(null) as? AmValue.Map)?.let { objects ->
        for (entry in doc.mapEntries(objects.id).get()) {
            val mapId = (entry.value as? AmValue.Map)?.id ?: continue
            val out = mutableListOf<Pair<Int, JsonElement>>()
            for (element in doc.mapEntries(mapId).get()) {
                val e = (element.value as? AmValue.Map)?.id ?: continue
                val fields = mutableMapOf<String, JsonElement>()
                for (f in doc.mapEntries(e).get()) if (f.key != "end") fields[f.key] = value(doc, f.value)
                val atEnd = doc.get(e, "end").isPresent
                // No mark: its character was deleted, so the object was too.
                var location = (if (atEnd) text.length else places[element.key]) ?: continue
                // Not on a U+FFFC: it marks a paragraph, so it's wherever that paragraph now starts.
                if (!atEnd && text[location] != '\uFFFC') while (location > 0 && text[location - 1] != '\n') location--
                if (entry.key == "collapsed") out.add(location to JsonPrimitive(location))
                else { fields["location"] = JsonPrimitive(location); out.add(location to JsonObject(fields)) }
            }
            if (out.isNotEmpty()) note[entry.key] = JsonArray(out.sortedBy { it.first }.map { it.second })
        }
    }
    return JsonObject(note)
}

private fun value(doc: Read, v: AmValue): JsonElement = when (v) {
    is AmValue.Str -> JsonPrimitive(v.value)
    is AmValue.Int -> JsonPrimitive(v.value)
    is AmValue.UInt -> JsonPrimitive(v.value)
    is AmValue.F64 -> JsonPrimitive(v.value)
    is AmValue.Bool -> JsonPrimitive(v.value)
    is AmValue.Null -> JsonNull
    is AmValue.List -> JsonArray(doc.listItems(v.id).get().map { value(doc, it) })
    is AmValue.Map -> JsonObject(doc.mapEntries(v.id).get().associate { it.key to value(doc, it.value) })
    is AmValue.Text -> JsonPrimitive(doc.text(v.id).get())
    else -> error("unexpected value $v")
}

/** The note as the mapping is expected to give it back: range lists sorted by location. */
fun canonical(note: JsonObject): JsonObject = JsonObject(note.mapValues { (k, v) ->
    if (k in rangeMarks) JsonArray(v.jsonArray.sortedBy { it.jsonArray[0].jsonPrimitive.int }) else v
})

fun Document.change(block: (Transaction) -> Unit) {
    val tx = startTransaction()
    block(tx)
    tx.commit()
}
