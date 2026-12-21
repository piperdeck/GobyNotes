package app.gobynotes.android

import app.gobynotes.android.format.Markdown
import app.gobynotes.android.format.Note
import app.gobynotes.android.format.StampFormat
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File
import java.time.ZoneOffset

/**
 * The shared note fixtures in format/fixtures/notes, as the Mac's FormatConformanceTests checks
 * them: each `<name>.json` loads, saves back as the same bytes (or as `<name>.saved.json`), and
 * exports as `<name>.expected.md`.
 */
class FormatConformanceTest {
    private val dir = generateSequence(File("").absoluteFile) { it.parentFile }
        .map { File(it, "format/fixtures/notes") }.first { it.isDirectory }

    private val fixtures = dir.listFiles()!!.filter { it.name.endsWith(".json") && !it.name.endsWith(".saved.json") }.sortedBy { it.name }

    @Test fun everyFixtureLoadsSavesAndExports() {
        assertTrue(fixtures.size >= 5)
        val markdown = Markdown(StampFormat.ISO, ZoneOffset.UTC, widgetChar = ":")
        for (file in fixtures) {
            val note = Note.load(file.readText())
            assertNotNull("${file.name} doesn't load", note)
            val saved = File(dir, file.name.removeSuffix(".json") + ".saved.json").takeIf { it.exists() } ?: file
            assertEquals("${file.name} doesn't save back as ${saved.name}", saved.readText(), note!!.encode())
            val md = File(dir, file.name.removeSuffix(".json") + ".expected.md")
            if (md.exists()) assertEquals("${file.name} doesn't export as ${md.name}", md.readText(), markdown.export(note))
        }
    }

    @Test fun savingTwiceChangesNothing() {
        for (file in fixtures) {
            val once = Note.load(file.readText())!!.encode()
            assertEquals(file.name, once, Note.load(once)!!.encode())
        }
    }
}
