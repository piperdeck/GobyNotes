package app.gobynotes.android

import app.gobynotes.android.format.WidgetEngine
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonObject
import org.junit.Assert.assertEquals
import org.junit.Test
import uniffi.goby_core.OpenNote
import uniffi.goby_core.ParagraphStyle

/**
 * Widgets as the editor has them. What they show is the Rust core's, tested there with the Mac's widget checks
 * (core/src/widgets.rs); here, that the editor's call reaches it.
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
}
