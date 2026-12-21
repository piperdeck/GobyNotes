package app.gobynotes.android

import app.gobynotes.android.format.HeadingParser
import org.junit.Assert.assertEquals
import org.junit.Test

/** Headings run from `# ` to `###### `; more "#"s, or none followed by a space, are text. */
class HeadingParserTest {
    private fun level(line: String) = HeadingParser.level(line, 0, line.length)

    @Test
    fun sixLevels() {
        for (n in 1..6) assertEquals(n, level("#".repeat(n) + " Title"))
        assertEquals(0, level("####### Seven"))
        assertEquals(0, level("####no space"))
    }
}
