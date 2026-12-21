package app.gobynotes.android

import android.os.SystemClock
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import app.gobynotes.android.editor.NoteEditText
import app.gobynotes.android.format.Note
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import org.junit.Test
import org.junit.runner.RunWith

/**
 * How long a keystroke takes in a long note (about 42,000 characters, as the Mac's `TypingPerf`), typed in its middle,
 * with the editor laid out. Reports milliseconds per keystroke in the instrumentation's output; asserts nothing.
 * Debug build on a Pixel 8 Pro, 2026-12-13: 6.3 s on `main` (formatVersion 1 in memory), 1.1 s with stage 2, nearly all
 * of it the Styler setting every display span again.
 */
@RunWith(AndroidJUnit4::class)
class TypingPerf {
    @Test fun typingInALongNote() {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val block = "Heading\nsome text with a sum of 12 and 30\nbullet item\nchecked item\n> a quote\nplain line of body text here\n"
        val text = block.repeat(420)
        val styles = (0 until 420).flatMap { k -> listOf(
            JsonObject(mapOf("line" to JsonPrimitive(k * 6), "style" to JsonPrimitive("heading"), "level" to JsonPrimitive(2))),
            JsonObject(mapOf("line" to JsonPrimitive(k * 6 + 2), "style" to JsonPrimitive("bullet"))),
            JsonObject(mapOf("line" to JsonPrimitive(k * 6 + 3), "style" to JsonPrimitive("checklist"), "checked" to JsonPrimitive(true))),
            JsonObject(mapOf("line" to JsonPrimitive(k * 6 + 4), "style" to JsonPrimitive("quote"))),
        ) }
        val note = Note.new().with("text" to JsonPrimitive(text), "styles" to JsonArray(styles))
        var perKey = 0.0
        InstrumentationRegistry.getInstrumentation().runOnMainSync {
            Library.init(context)
            val e = NoteEditText(context)
            e.layoutParams = android.view.ViewGroup.LayoutParams(1080, 2000)
            e.load(note)
            e.measure(android.view.View.MeasureSpec.makeMeasureSpec(1080, android.view.View.MeasureSpec.EXACTLY),
                android.view.View.MeasureSpec.makeMeasureSpec(2000, android.view.View.MeasureSpec.EXACTLY))
            e.layout(0, 0, 1080, 2000)
            e.setSelection(text.length / 2)
            val keys = "the quick brown fox jumps over the lazy dog ".repeat(2)
            val start = SystemClock.elapsedRealtimeNanos()
            for (ch in keys) { val at = e.selectionStart; e.text!!.replace(at, at, ch.toString()) }
            perKey = (SystemClock.elapsedRealtimeNanos() - start) / 1e6 / keys.length
        }
        android.util.Log.i("TypingPerf", "%.2f ms a keystroke, %d characters".format(perKey, text.length))
        InstrumentationRegistry.getInstrumentation().sendStatus(0, android.os.Bundle().apply { putString("perf", "%.2f ms a keystroke ".format(perKey)) })
    }
}
