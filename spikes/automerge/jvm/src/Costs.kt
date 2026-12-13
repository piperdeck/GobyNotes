import app.stickler.android.format.AppleJson
import kotlinx.serialization.json.jsonObject
import org.automerge.AmValue
import org.automerge.Document
import org.automerge.ObjectId
import java.io.File
import kotlin.random.Random

// What Automerge as the only stored form would cost (specs/long/2026-12-05-automerge-storage-spike.md): a note's size
// as it's edited, the time to edit and save it, and the time to load a library of notes. JVM, so the Mac's Swift
// binding would differ in speed but not in size.

private fun ms(nanos: Long) = "%.2f ms".format(nanos / 1e6)

/** Types `edits` keystrokes into `doc` (9 in 10 add a letter, 1 in 10 deletes one), `perChange` to each change. */
private fun type(doc: Document, edits: Int, perChange: Int, seed: Int): Long {
    val r = Random(seed)
    val textId = (doc.get(ObjectId.ROOT, "text").get() as AmValue.Text).id
    var editTime = 0L
    var done = 0
    while (done < edits) {
        val t0 = System.nanoTime()
        doc.change { tx ->
            repeat(minOf(perChange, edits - done)) {
                val len = tx.length(textId)
                val at = 1 + r.nextLong(len - 1)
                val isText = tx.get(textId, at).orElse(null) is AmValue.Str
                if (r.nextInt(10) == 0 && isText && len > 50) tx.spliceText(textId, at, 1, "")
                else tx.spliceText(textId, at, 0, ('a' + r.nextInt(26)).toString())
                done++
            }
        }
        editTime += System.nanoTime() - t0
    }
    return editTime / ((edits + perChange - 1) / perChange)
}

fun costs(fixture: File) {
    val json = fixture.readText()
    val note = AppleJson.parse(json).jsonObject
    fun fresh() = Document().also { d -> d.change { fill2(it, note) } }
    println("The note: ${fixture.name}, ${json.toByteArray().size} bytes as JSON; fresh document ${fresh().save().size} bytes")

    for ((edits, perChange) in listOf(1_000 to 1, 1_000 to 50, 10_000 to 1, 10_000 to 50)) {
        val doc = fresh()
        val perEdit = type(doc, edits, perChange, seed = edits + perChange)
        val t0 = System.nanoTime()
        val saved = doc.save()
        val saveTime = System.nanoTime() - t0
        val asJson = AppleJson.write(render2(doc)).toByteArray().size
        println("  $edits keystrokes, $perChange per change: ${saved.size} bytes saved (JSON ${asJson}), " +
            "a change takes ${ms(perEdit)}, a full save ${ms(saveTime)}")
    }

    // A library: every note a document with 1,000 keystrokes of history, loaded and rendered for its title.
    val doc = fresh().also { type(it, 1_000, 10, seed = 1) }
    val bytes = doc.save()
    val asJson = AppleJson.write(render2(doc))
    repeat(3) { Document.load(bytes).let(::render2); AppleJson.parse(asJson) }  // warm up the JIT
    for (n in listOf(70, 1_000)) {
        var t0 = System.nanoTime()
        repeat(n) { render2(Document.load(bytes)) }
        val load = System.nanoTime() - t0
        t0 = System.nanoTime()
        repeat(n) { Document.load(bytes) }
        val loadOnly = System.nanoTime() - t0
        t0 = System.nanoTime()
        repeat(n) { AppleJson.parse(asJson) }
        val parse = System.nanoTime() - t0
        println("  $n notes: loading and rendering documents ${ms(load)} (loading alone ${ms(loadOnly)}), parsing JSON ${ms(parse)}")
    }
}
