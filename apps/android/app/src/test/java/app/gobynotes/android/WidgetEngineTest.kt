package app.gobynotes.android

import app.gobynotes.android.format.WidgetEngine
import app.gobynotes.android.format.WidgetText
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import uniffi.goby_core.OpenNote
import uniffi.goby_core.ParagraphStyle

/**
 * Widgets as the editor has them. What they show is the Rust core's, tested there with the Mac's widget checks
 * (core/src/widgets.rs); here, that the editor's call reaches it, and what Android still reads itself.
 */
class WidgetEngineTest {
    @Test fun theCoreWorksOutWhatWidgetsShow() {
        // ":math", "2 + 3 =", a heading "1 + 1 =" (math leaves headings out), ":sum ↑".
        val text = "\uFFFC\n2 + 3 =\n1 + 1 =\n\uFFFC"
        val core = OpenNote(text, listOf(ParagraphStyle(10u, "heading", 1u, false, null, false)))
        fun json(s: String) = Json.parseToJsonElement(s).jsonObject
        val results = WidgetEngine.evaluate(core, mapOf(0 to json("""{"kind": "math", "direction": "down"}"""),
            18 to json("""{"kind": "sum", "direction": "up", "sum": {"endOfLine": true}}""")), emptyMap(), emptyList())
        assertEquals(listOf(WidgetEngine.Answer(8, "5")), results.answers)
        assertEquals("5", results.values[18])
        core.destroy()
    }

    @Test fun parsesWidgetLines() {
        assertEquals("count" to "both", WidgetText.parse(":count ↕"))
        assertNull(WidgetText.parse(":paste ↕"))
        assertEquals("paste" to "down", WidgetText.parse(":paste"))
        assertEquals("count" to "up", WidgetText.parse(":wc ↑"))
        assertEquals("sum" to "up", WidgetText.parse(":add ↑") { if (it == "add") "sum" else null })
    }

    @Test fun typedFirstLabels() {
        assertEquals("numbers" to "period", app.gobynotes.android.format.NumberedLists.typedStart("1."))
        assertEquals("lowerRoman" to "parentheses", app.gobynotes.android.format.NumberedLists.typedStart("(i)"))
        assertEquals("upperRoman" to "dash", app.gobynotes.android.format.NumberedLists.typedStart("I–"))
        assertEquals("upperLetters" to "parenthesis", app.gobynotes.android.format.NumberedLists.typedStart("A)"))
        assertEquals(null, app.gobynotes.android.format.NumberedLists.typedStart("2."))
        assertEquals(null, app.gobynotes.android.format.NumberedLists.typedStart("b)"))
    }
}
