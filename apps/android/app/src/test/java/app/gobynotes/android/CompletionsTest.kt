package app.gobynotes.android

import app.gobynotes.android.format.Macro
import org.junit.Assert.assertEquals
import org.junit.Test

/** Settings' aliases for the list of widgets. (What the list offers, and what choosing from it does, are the core's,
 * tested there: core/src/editor/tests.rs.) */
class CompletionsTest {
    @Test fun aliasesAreCleanedUp() {
        val aliases = Macro.aliases(mapOf("sum" to "Total, :add, sum, x1", "count" to "add words", "table" to "grid"))
        assertEquals(mapOf("sum" to listOf("total", "add"), "count" to listOf("words"), "table" to listOf("grid")), aliases)
    }
}
