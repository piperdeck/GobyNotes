package app.stickler.android

import app.stickler.android.format.Completions
import app.stickler.android.format.Macro
import app.stickler.android.format.MathOperation
import app.stickler.android.format.Span
import app.stickler.android.format.WidgetEngine
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

/** The lists the editor offers, with the Mac's WidgetEditorTests and MathHelperTests expectations. */
class CompletionsTest {
    /** `text` with each `:math` line as a widget, and what the engine makes of it. */
    private fun math(text: String, direction: String = "both"): Pair<String, WidgetEngine.Results> {
        val s = text.replace(":math", "￼")
        val widgets = Regex("￼").findAll(s).associate { it.range.first to
            kotlinx.serialization.json.Json.parseToJsonElement("""{"kind": "math", "direction": "$direction"}""").let { j -> j as kotlinx.serialization.json.JsonObject } }
        // Text with no styles (`OpenNote` with none: every line body text), as the core reads it.
        val core = uniffi.stickler_core.OpenNote(s, emptyList())
        return s to WidgetEngine.evaluate(core, widgets, emptyMap(), emptyList()).also { core.destroy() }
    }

    @Test fun colonOffersWidgets() {
        assertEquals(Macro.all, Completions.macros(":", 1, emptyMap())?.matches)
        assertEquals(listOf("sum"), Completions.macros(":s", 2, emptyMap())?.matches?.map { it.name })
        assertNull(Completions.macros(":sx", 3, emptyMap()))
        assertNull(Completions.macros("time :s", 7, emptyMap()))
        assertNull(Completions.macros("```\n:s\n```", 6, emptyMap()))
        // Stamps mid-line.
        assertEquals(listOf("now"), Completions.macros("time :n", 7, emptyMap())?.matches?.map { it.name })
        assertEquals(Span(5, 2), Completions.macros("time :n", 7, emptyMap())?.range)
    }

    @Test fun aliasesWorkLikeNames() {
        val aliases = Macro.aliases(mapOf("sum" to "Total, :add, sum, x1", "count" to "add words", "table" to "grid"))
        assertEquals(mapOf("sum" to listOf("total", "add"), "count" to listOf("words"), "table" to listOf("grid")), aliases)
        assertEquals("sum", Completions.macroNamed("TOTAL", aliases)?.name)
        assertEquals("table", Completions.macroNamed("grid", aliases)?.name)
        val c = Completions.macros(":to", 3, aliases)!!
        assertEquals(listOf("sum", "toc", "today"), c.matches.map { it.name })
        assertEquals(":total", c.rows.first().first)
        assertEquals(":count", Completions.macros(":cou", 4, aliases)!!.rows.first().first)
    }

    @Test fun atOffersOperationsInMathAreas() {
        val (s, results) = math(":math\n@")
        assertEquals(MathOperation.all, Completions.operations(s, s.length, results)?.matches)
        val (t, r2) = math(":math\n@sq")
        assertEquals(listOf("Square", "Square root"), Completions.operations(t, t.length, r2)?.matches?.map { it.name })
        val (u, r3) = math(":math\n@sqx")
        assertNull(Completions.operations(u, u.length, r3))
        val (v, r4) = math(":math\nme@")
        assertNull(Completions.operations(v, v.length, r4))
        assertNull(Completions.operations("plain @", 7, WidgetEngine.Results()))
    }

    private fun choose(name: String, line: String, typed: Boolean = true, selecting: String? = null): String {
        val (s, results) = math(":math\n$line")
        val op = MathOperation.all.first { it.name == name }
        val range = if (selecting != null) s.indexOf(selecting, 2).let { Span(it, selecting.length) }
            else Completions.operations(s, s.length, results)!!.range
        val edit = Completions.operationEdit(s, op, range, wrapping = selecting)
        return s.replaceRange(edit.range.location, edit.range.end, edit.text).substring(2)
    }

    @Test fun aNumberBeforeTakesTheFirstSlot() {
        assertEquals("□ + □ =", choose("Add", "@"))
        assertEquals("12 + □ =", choose("Add", "12 @plu"))
        assertEquals("5! =", choose("Factorial", "5 @fact"))
        assertEquals("x := 2 × sqrt(□)", choose("Square root", "x := 2 @sqrt"))
        assertEquals("2 × (□ + □) =", choose("Add", "2 × @"))
    }

    @Test fun operationsKeepTheirPlaceInTheExpression() {
        assertEquals("(□ + □) ^ 2 =", choose("Add", "□ ^ 2 =", selecting = "□"))
        assertEquals("(4 + □) ^ 2 =", choose("Add", "4 ^ 2 =", selecting = "4"))
        assertEquals("(□^□) ^ 2 =", choose("Power", "□ ^ 2 =", selecting = "□"))
        assertEquals("sqrt(□) ^ 2 =", choose("Square root", "□ ^ 2 =", selecting = "□"))
        assertEquals("□! ^ 2 =", choose("Factorial", "□ ^ 2 =", selecting = "□"))
        assertEquals("10 − (□ + □) =", choose("Add", "10 − □ =", selecting = "□"))
        assertEquals("10 − □ × □ =", choose("Multiply", "10 − □ =", selecting = "□"))
        assertEquals("10 + □ + □ =", choose("Add", "10 + □ =", selecting = "□"))
        assertEquals("8 ÷ (□ × □) =", choose("Multiply", "8 ÷ □ =", selecting = "□"))
        assertEquals("2 × (□ − □) + 1 =", choose("Subtract", "2 × □ + 1 =", selecting = "□"))
        assertEquals("(□ + □)! =", choose("Add", "□! =", selecting = "□"))
        assertEquals("x = (□ + □) × 3", choose("Add", "x = □ × 3", selecting = "□"))
        assertEquals("(□ + □) × 3 =", choose("Add", "(□) × 3 =", selecting = "□"))
        assertEquals("sqrt(□ + □) =", choose("Add", "sqrt(□) =", selecting = "□"))
        assertEquals("□ + □ =", choose("Add", "□ =", selecting = "□"))
    }

    @Test fun offersVariablesInMathArea() {
        val (s, results) = math(":math\ncarrots := 4\nCarrot price := 2.5\ncar")
        assertEquals(listOf("carrots", "Carrot price"), Completions.variables(s, s.length, results)?.matches?.map { it.name })
        val (t, r2) = math(":math\ncarrots := 4\nCarrot price := 2.5\ncarrot p")
        val c = Completions.variables(t, t.length, r2)!!
        assertEquals(listOf("Carrot price"), c.matches.map { it.name })
        assertEquals("= 2.5", c.rows.first().second)
        // Only from earlier lines of the area; an exact name needs no completing.
        val (u, r3) = math("total := 3\n:math\nx := 1\nto", "down")
        assertNull(Completions.variables(u, u.length, r3))
        val (v, r4) = math(":math\nx := 1\nx")
        assertNull(Completions.variables(v, v.length, r4))
    }
}
