package app.gobynotes.android

import android.graphics.Bitmap
import android.text.Spanned
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.View
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import app.gobynotes.android.editor.NoteContent
import app.gobynotes.android.editor.NoteEditText
import app.gobynotes.android.editor.StickyHeading
import app.gobynotes.android.editor.stickyHeadingsNow
import app.gobynotes.android.editor.writeCopied
import app.gobynotes.android.format.Note
import app.gobynotes.android.format.NumberedLists
import app.gobynotes.android.format.Obj
import app.gobynotes.android.format.double
import app.gobynotes.android.format.int
import app.gobynotes.android.format.bool
import app.gobynotes.android.format.str
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

/** Editor behaviours, on a device: the fixtures come in as assets (see app/build.gradle.kts). */
@RunWith(AndroidJUnit4::class)
class EditorTest {
    private val context = InstrumentationRegistry.getInstrumentation().targetContext
    private fun fixture(name: String) = Note.load(InstrumentationRegistry.getInstrumentation().context.assets.open(name).reader().readText())!!

    private val editors = ArrayList<NoteEditText>()
    private fun editor(note: Note) = NoteEditText(context).also { Library.init(context); it.load(note); editors += it }

    /** The core's answers matched the Kotlin parsers' after every change, in every editor the test made. */
    @org.junit.After fun coreAgreed() {
        InstrumentationRegistry.getInstrumentation().runOnMainSync { for (e in editors) assertEquals(emptyList<String>(), e.coreMismatches) }
    }

    /** A note of `text`, with `styles` by line: `"h2"` a heading, else the style's name. */
    private fun note(text: String, vararg styles: Pair<Int, String>) = Note.new().with(
        "text" to JsonPrimitive(text),
        "styles" to JsonArray(styles.map { (line, style) ->
            JsonObject(mapOf("line" to JsonPrimitive(line)) + if (style.startsWith("h")) mapOf("style" to JsonPrimitive("heading"), "level" to JsonPrimitive(style.drop(1).toInt()))
                else mapOf("style" to JsonPrimitive(style)))
        }))

    private fun styles(e: NoteEditText) = e.content(Note.new()).styles.map { (it.int("line") ?: -1) to (it.str("style") + (it.int("level") ?: "")) }

    /** Backspace at the caret, as a keyboard sends it. */
    private fun backspace(e: NoteEditText) { val at = e.selectionStart; e.text!!.delete(at - 1, at) }

    /** Types `text` at the caret, a character at a time. Call on the main thread. */
    private fun type(e: NoteEditText, text: String) {
        for (ch in text) { val at = e.selectionStart; e.text!!.replace(at, e.selectionEnd, ch.toString()) }
    }

    /** Only the paragraphs an edit touches are styled again, and what that changes elsewhere is too: numbers after a
     * new item, everything after a code fence typed or taken away, a fold, lines joined. After each, the debug build's
     * check (every paragraph styled, compared) finds the same spans ([coreAgreed]). */
    @Test fun stylingOnlyWhatChangedMatchesStylingItAll() {
        InstrumentationRegistry.getInstrumentation().runOnMainSync {
            val e = editor(note("Title\none\ntwo\nthree\n> quoted\nplain `code` here\nTail", 0 to "h2", 1 to "numbered", 2 to "numbered", 3 to "numbered", 4 to "quote"))
            e.setSelection(9) // the end of "one"
            type(e, "\nnew")       // a new numbered item: those after it are numbered again
            e.setSelection(e.text!!.indexOf("plain"))
            type(e, "```\n")       // a fence opened: the rest is code
            backspace(e); backspace(e); backspace(e); backspace(e) // and gone again
            e.toggleFold(0)          // the heading folds everything under it
            e.toggleFold(0)
            e.setSelection(e.text!!.indexOf("two"))
            backspace(e)             // "two" joins the line above
            e.setSelection(e.text!!.indexOf("quoted"))
            type(e, "more ")
            e.cycleHeading()         // a style changed by the toolbar
            assertEquals(emptyList<String>(), e.coreMismatches)
        }
    }

    /** An image's picture is decoded off the main thread; its line is as tall before as after, from the file's header. */
    @Test fun imagesAreDecodedOffTheMainThread() {
        val file = "offmain${System.nanoTime()}.png"
        Library.init(context)
        val f = Library.shared.imageFile(file).apply { parentFile?.mkdirs() }
        f.outputStream().use { android.graphics.Bitmap.createBitmap(400, 200, android.graphics.Bitmap.Config.ARGB_8888).compress(android.graphics.Bitmap.CompressFormat.PNG, 100, it) }
        lateinit var e: NoteEditText
        var before = 0
        val image = JsonObject(mapOf("file" to JsonPrimitive(file), "location" to JsonPrimitive(1), "alignment" to JsonPrimitive("left")))
        InstrumentationRegistry.getInstrumentation().runOnMainSync {
            e = editor(Note.new().with("text" to JsonPrimitive("a\uFFFC\nb"), "images" to JsonArray(listOf(image))))
            e.layoutParams = android.view.ViewGroup.LayoutParams(1080, android.view.ViewGroup.LayoutParams.WRAP_CONTENT)
            e.measure(android.view.View.MeasureSpec.makeMeasureSpec(1080, android.view.View.MeasureSpec.EXACTLY), android.view.View.MeasureSpec.makeMeasureSpec(0, android.view.View.MeasureSpec.UNSPECIFIED))
            e.layout(0, 0, 1080, e.measuredHeight)
            before = e.layout.height
            assertTrue(!e.renderer.decoded(file))
        }
        val until = android.os.SystemClock.uptimeMillis() + 5000
        while (android.os.SystemClock.uptimeMillis() < until) {
            var done = false
            InstrumentationRegistry.getInstrumentation().runOnMainSync { done = e.renderer.decoded(file) }
            if (done) break
            Thread.sleep(20)
        }
        InstrumentationRegistry.getInstrumentation().runOnMainSync {
            assertTrue(e.renderer.decoded(file))
            assertEquals(before, e.layout.height)
            // Twice as wide as tall, at the line's width.
            assertEquals(e.renderer.blockWidth() / 2f, e.renderer.imageRect(image, e.renderer.blockWidth()).height(), 1f)
        }
        f.delete()
    }

    /** A note can come through sync before its image: the image shows once its file is here, on a line as tall as it. */
    @Test fun anImageShowsWhenItsFileArrives() {
        val file = "arrives${System.nanoTime()}.png"
        Library.init(context)
        val f = Library.shared.imageFile(file).apply { parentFile?.mkdirs() }
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        lateinit var e: NoteEditText
        fun layOut() {
            e.measure(android.view.View.MeasureSpec.makeMeasureSpec(1080, android.view.View.MeasureSpec.EXACTLY), android.view.View.MeasureSpec.makeMeasureSpec(0, android.view.View.MeasureSpec.UNSPECIFIED))
            e.layout(0, 0, 1080, e.measuredHeight)
        }
        var before = 0
        val image = JsonObject(mapOf("file" to JsonPrimitive(file), "location" to JsonPrimitive(1), "alignment" to JsonPrimitive("left")))
        instrumentation.runOnMainSync {
            e = editor(Note.new().with("text" to JsonPrimitive("a\uFFFC\nb"), "images" to JsonArray(listOf(image))))
            e.layoutParams = android.view.ViewGroup.LayoutParams(1080, android.view.ViewGroup.LayoutParams.WRAP_CONTENT)
            layOut()
            before = e.layout.height
        }
        f.outputStream().use { android.graphics.Bitmap.createBitmap(400, 400, android.graphics.Bitmap.Config.ARGB_8888).compress(android.graphics.Bitmap.CompressFormat.PNG, 100, it) }
        instrumentation.runOnMainSync {
            e.imageArrived(file)
            layOut()
            val width = e.renderer.blockWidth()
            assertEquals(width.toFloat(), e.renderer.imageRect(image, width).height(), 1f)
            assertTrue("${e.layout.height} from $before", e.layout.height > before + width / 2)
        }
        val until = android.os.SystemClock.uptimeMillis() + 5000
        var decoded = false
        while (!decoded && android.os.SystemClock.uptimeMillis() < until) {
            instrumentation.runOnMainSync { decoded = e.renderer.decoded(file) }
            Thread.sleep(20)
        }
        assertTrue(decoded)
        f.delete()
    }

    /** A photo taken on its side is the same way up everywhere: in a note, on a card, in a table and as it's cropped. */
    @Test fun photosAreUpright() {
        val f = java.io.File(context.cacheDir, "turned.jpeg")
        f.outputStream().use { android.graphics.Bitmap.createBitmap(400, 200, android.graphics.Bitmap.Config.ARGB_8888).compress(android.graphics.Bitmap.CompressFormat.JPEG, 90, it) }
        android.media.ExifInterface(f.path).apply { setAttribute(android.media.ExifInterface.TAG_ORIENTATION, "6"); saveAttributes() }
        assertEquals(200 to 400, Images.size(f))
        val picture = Images.decode(f, 100)!!
        assertEquals(100 to 200, picture.width to picture.height)
        f.delete()
    }

    /** As the Mac's unknownKeysSurviveEditing: typing before everything keeps every unknown key, and moves every object. */
    @Test fun unknownKeysSurviveEditing() {
        val note = fixture("unknown.json")
        lateinit var edited: Note
        InstrumentationRegistry.getInstrumentation().runOnMainSync {
            val e = editor(note)
            e.setSelection(0)
            type(e, "Hi ")
            edited = e.content(note)
        }
        assertTrue(edited.text.startsWith("Hi Future"))
        for (key in listOf("links", "images", "stamps", "tables")) {
            assertEquals(key, note.json[key].toString().let { (note.json.getValue(key) as kotlinx.serialization.json.JsonArray).map { o -> (o as kotlinx.serialization.json.JsonObject).int("location")!! + 3 } },
                (edited.json.getValue(key) as kotlinx.serialization.json.JsonArray).map { o -> (o as kotlinx.serialization.json.JsonObject).int("location") })
        }
        assertEquals(note.json["futureNoteKey"], edited.json["futureNoteKey"])
        assertEquals("fraction", edited.images.first().let { (it["crop"] as kotlinx.serialization.json.JsonObject).str("unit") })
        assertEquals(note.tables.first().minus("location"), edited.tables.first().minus("location"))
        assertEquals(1, edited.anchors.size); assertEquals(1, edited.checklist.size)
    }

    /** formatVersion 2's line styles survive editing: an unknown style, unknown keys on a known one, a checklist item's id. */
    @Test fun lineStylesSurviveEditing() {
        val note = fixture("styles.json")
        lateinit var edited: Note
        InstrumentationRegistry.getInstrumentation().runOnMainSync {
            // Unfolded, so the end of the note shows (a caret in a folded section moves out of it).
            val e = editor(note.with("collapsed" to null))
            e.setSelection(e.text!!.length)
            type(e, "!")
            edited = e.content(note)
        }
        fun styles(n: Note) = kotlinx.serialization.json.Json.parseToJsonElement(n.encode()).let { (it as kotlinx.serialization.json.JsonObject)["styles"] }
        assertTrue(edited.text.endsWith("!"))
        assertEquals(styles(note), styles(edited))
    }

    /** Loaded and taken back without an edit, every fixture's content is what it was (objects in text order). */
    @Test fun editorKeepsEveryFixture() {
        for (name in InstrumentationRegistry.getInstrumentation().context.assets.list("")!!.filter { it.endsWith(".json") && !it.endsWith(".saved.json") }) {
            val note = fixture(name)
            InstrumentationRegistry.getInstrumentation().runOnMainSync {
                val s = NoteContent.editable(note) { 0 }
                val back = NoteContent.note(note, s as Spanned)
                assertEquals(name, note.text, back.text)
                assertEquals(name, note.bold.sortedBy { it.location }, back.bold)
                assertEquals(name, note.widgets.sortedBy { it.int("location") }, back.widgets)
            }
        }
    }

    @Test fun typingTriggersAndReturnInLists() {
        InstrumentationRegistry.getInstrumentation().runOnMainSync {
            val note = Note.new()
            val e = editor(note)
            e.autoChecklistWidgets = false // checklist lines as lines (ChecklistWidgetTest has the widgets)
            type(e, "- milk\nbread\n\n-[eggs")
            assertEquals("milk\nbread\neggs", e.text.toString())
            assertEquals(listOf(0 to "bullet", 1 to "bullet", 2 to "checklist"), styles(e))
        }
    }

    /** Typed triggers set the style and are thrown away; undo straight after brings the characters back as text. */
    @Test fun typedTriggersAreThrownAway() {
        InstrumentationRegistry.getInstrumentation().runOnMainSync {
            val e = editor(Note.new())
            type(e, "## Plan\n> said")
            assertEquals("Plan\nsaid", e.text.toString())
            assertEquals(listOf(0 to "heading2", 1 to "quote"), styles(e))
            val e2 = editor(Note.new())
            type(e2, "# ")
            e2.undo()
            assertEquals("# ", e2.text.toString())
            assertEquals(emptyList<Pair<Int, String>>(), styles(e2))
        }
    }

    /** A list's first label and a space start a numbered list that looks like it, of its own under another. */
    @Test fun typedLabelsStartNumberedLists() {
        InstrumentationRegistry.getInstrumentation().runOnMainSync {
            val e = editor(Note.new())
            type(e, "1. one\ntwo\n\na) again")
            assertEquals("one\ntwo\nagain", e.text.toString())
            val styles = e.content(Note.new()).styles
            assertEquals(listOf("numbered", "numbered", "numbered"), styles.map { it.str("style") })
            assertEquals(null, styles[0]["format"])
            assertEquals("restart", styles[2].str("start"))
            assertEquals("lowerLetters", (styles[2]["format"] as JsonObject).str("style"))
        }
    }

    /** Backspace at a styled line's start takes its style off; on a body line it joins it to the line above, which keeps its style. */
    @Test fun backspaceAndJoiningLines() {
        InstrumentationRegistry.getInstrumentation().runOnMainSync {
            val e = editor(note("one\ntwo\n\nthree", 0 to "bullet", 1 to "h1", 2 to "checklist"))
            e.setSelection(4)
            backspace(e)
            assertEquals("one\ntwo\n\nthree", e.text.toString())
            assertEquals(listOf(0 to "bullet", 2 to "checklist"), styles(e))
            backspace(e)
            assertEquals("onetwo\n\nthree", e.text.toString())
            assertEquals(listOf(0 to "bullet", 1 to "checklist"), styles(e))
            // An empty line joined to: it keeps its style.
            e.setSelection(e.text.toString().indexOf("three"))
            backspace(e)
            assertEquals("onetwo\nthree", e.text.toString())
            assertEquals(listOf(0 to "bullet", 1 to "checklist"), styles(e))
        }
    }

    /** Return at a heading's start moves it down; on an empty item it ends the list; a heading retyped whole keeps its style. */
    @Test fun returnAndRetyping() {
        InstrumentationRegistry.getInstrumentation().runOnMainSync {
            val e = editor(note("Title\nitem\n", 0 to "h1", 1 to "bullet", 2 to "bullet"))
            e.setSelection(0)
            type(e, "\n")
            assertEquals(listOf(1 to "heading1", 2 to "bullet", 3 to "bullet"), styles(e))
            e.setSelection(e.text!!.length)
            type(e, "\n")
            assertEquals("\nTitle\nitem\n", e.text.toString())
            assertEquals(listOf(1 to "heading1", 2 to "bullet"), styles(e))
            e.setSelection(1, 6)
            type(e, "New")
            assertEquals(listOf(1 to "heading1", 2 to "bullet"), styles(e))
        }
    }

    /** A line has one text style, and code never mixes with formatting (specs/features/formatting.md). */
    @Test fun textStylesAndFormattingAroundCode() {
        InstrumentationRegistry.getInstrumentation().runOnMainSync {
            val text = "Title\n```\ncode\n```\nsee `x` here"
            val note = note(text, 0 to "h1")
            val e = editor(note)
            // In a code block: no list markers, no headings, no formatting.
            e.setSelection(text.indexOf("code") + 1)
            e.toggleMarker(app.gobynotes.android.format.Marker.BULLET)
            e.cycleHeading()
            assertTrue(!e.canFormat())
            e.toggle("bold")
            assertEquals(text, e.text.toString())
            // A heading made a bullet stops being a heading.
            e.setSelection(2)
            e.toggleMarker(app.gobynotes.android.format.Marker.BULLET)
            assertEquals(listOf(0 to "bullet"), styles(e))
            // Bold over inline code takes the code off and bolds it all.
            val see = e.text.toString().indexOf("see")
            e.setSelection(see, e.text!!.length)
            e.toggle("bold")
            assertEquals("see x here", e.text.toString().substring(see))
            assertEquals(listOf(app.gobynotes.android.format.Span(see, 10)), e.content(note).bold)
            // Lines made into a code block lose their styles.
            e.setSelection(0, e.text.toString().indexOf("\n") + 1)
            e.toggleCode()
            assertTrue(e.text.toString().startsWith("```\nTitle\n```\n```\ncode"))
            assertEquals(emptyList<Pair<Int, String>>(), styles(e))
        }
    }

    /** Dragging the handle of the image beside the caret sets its width when the finger lifts; dragged past the edge, it fills the note. */
    @Test fun draggingAnImagesHandleResizesIt() {
        InstrumentationRegistry.getInstrumentation().runOnMainSync {
            val e = editor(Note.new())
            e.layoutParams = android.view.ViewGroup.LayoutParams(1080, 1500)
            e.measure(View.MeasureSpec.makeMeasureSpec(1080, View.MeasureSpec.EXACTLY), View.MeasureSpec.makeMeasureSpec(1500, View.MeasureSpec.EXACTLY))
            e.layout(0, 0, 1080, 1500)
            Library.shared.imageFile("resized.png").apply { parentFile?.mkdirs() }.outputStream().use {
                Bitmap.createBitmap(200, 100, Bitmap.Config.ARGB_8888).compress(Bitmap.CompressFormat.PNG, 100, it) }
            val span = e.insertObject(Obj.Image(JsonObject(mapOf("file" to JsonPrimitive("resized.png"), "maxWidth" to JsonPrimitive(100)))))!!
            val at = e.text!!.getSpanStart(span)
            val density = context.resources.displayMetrics.density
            fun drag(from: Float, to: Float) {
                e.measure(View.MeasureSpec.makeMeasureSpec(1080, View.MeasureSpec.EXACTLY), View.MeasureSpec.makeMeasureSpec(1500, View.MeasureSpec.EXACTLY))
                e.layout(0, 0, 1080, 1500)
                e.setSelection(at)
                val left = e.totalPaddingLeft + e.layout!!.getPrimaryHorizontal(at)
                val y = (e.totalPaddingTop + e.layout!!.getLineBaseline(e.layout!!.getLineForOffset(at))).toFloat()
                for ((action, x) in listOf(MotionEvent.ACTION_DOWN to from, MotionEvent.ACTION_MOVE to to, MotionEvent.ACTION_UP to to))
                    MotionEvent.obtain(0, 0, action, left + x * density, y, 0).let { e.onTouchEvent(it); it.recycle() }
            }
            drag(100f, 150f)
            assertEquals(150.0, span.obj.json.double("maxWidth")!!, 1.0)
            drag(150f, 5000f)
            assertEquals(null, span.obj.json["maxWidth"])
            Library.shared.imageFile("resized.png").delete()
        }
    }

    /** Ctrl's shortcuts do what the Mac's ⌘ ones do, and nothing in a note that's read only. */
    @Test fun ctrlShortcuts() {
        InstrumentationRegistry.getInstrumentation().runOnMainSync {
            val e = editor(note("one\ntwo"))
            fun ctrl(key: Int, more: Int = 0) = e.onKeyShortcut(key, KeyEvent(0, 0, KeyEvent.ACTION_DOWN, key, 0, KeyEvent.META_CTRL_ON or more))
            e.setSelection(0, 3)
            assertTrue(ctrl(KeyEvent.KEYCODE_B))
            assertTrue(e.isOn("bold"))
            assertTrue(ctrl(KeyEvent.KEYCODE_2, KeyEvent.META_ALT_ON))
            assertEquals(listOf(0 to "heading2"), styles(e))
            ctrl(KeyEvent.KEYCODE_Z); ctrl(KeyEvent.KEYCODE_Z)
            assertTrue(styles(e).isEmpty() && !e.isOn("bold"))
            ctrl(KeyEvent.KEYCODE_Z, KeyEvent.META_SHIFT_ON)
            assertTrue(e.isOn("bold"))
            e.readOnly = true
            ctrl(KeyEvent.KEYCODE_B)
            assertTrue(e.isOn("bold"))
        }
    }

    /** Headings stick under each other at the top while their section shows, and the next one pushes them up; a stuck heading folded stays put. */
    @Test fun stickyHeadings() {
        InstrumentationRegistry.getInstrumentation().runOnMainSync {
            val body = (1..20).joinToString("\n") { "line $it" }
            val e = editor(note("A\n$body\nB\n$body\nC\n$body", 0 to "h1", 21 to "h2", 42 to "h1"))
            e.measure(android.view.View.MeasureSpec.makeMeasureSpec(1080, android.view.View.MeasureSpec.EXACTLY),
                android.view.View.MeasureSpec.makeMeasureSpec(600, android.view.View.MeasureSpec.EXACTLY))
            e.layout(0, 0, 1080, 600)
            val s = e.text.toString()
            val l = e.layout!!
            fun top(i: Int) = l.getLineTop(l.getLineForOffset(i)) + e.totalPaddingTop
            val b = s.indexOf("\nB\n") + 1; val c = s.indexOf("\nC\n") + 1
            fun stuck(y: Int): List<StickyHeading> { e.scrollTo(0, y); return e.stickyHeadingsNow() }

            assertTrue(stuck(0).isEmpty())
            assertEquals(listOf(0), stuck((top(0) + top(b)) / 2).map { it.start })
            val both = stuck(top(b) + 40)
            assertEquals(listOf(0, b), both.map { it.start })
            assertEquals(both[0].top + both[0].height, both[1].top, 0.5f)
            assertTrue(stuck(top(c) - 40).all { it.top + it.height <= top(c) + 0.5f })
            assertEquals(listOf(c), stuck(top(c) + 40).map { it.start })
            e.stickyHeadings = false
            assertTrue(stuck(top(b) + 40).isEmpty())
        }
    }

    /** Draws a note with every list style into the app's cache (`render.png`), to look at: markers in the margin. */
    @Test fun rendersLineStyles() {
        InstrumentationRegistry.getInstrumentation().runOnMainSync {
            val e = editor(note("Heading\nbullet\n\tnested bullet that is long enough to wrap onto a second line\ntodo\ndone\none\ntwo\nquoted\nbody\n",
                0 to "h1", 1 to "bullet", 2 to "bullet", 3 to "checklist", 5 to "numbered", 6 to "numbered", 7 to "quote", 9 to "bullet"))
            e.content(Note.new()).styles.size.let { assertEquals(8, it) }
            e.text!!.let { t -> NoteContent.setStyle(t, t.indexOf("done"), JsonObject(mapOf("style" to JsonPrimitive("checklist"), "checked" to JsonPrimitive(true)))) }
            e.restyle()
            e.textSize = 18f
            e.setTextColor(0xFF000000.toInt())
            e.measure(android.view.View.MeasureSpec.makeMeasureSpec(1080, android.view.View.MeasureSpec.EXACTLY),
                android.view.View.MeasureSpec.makeMeasureSpec(1400, android.view.View.MeasureSpec.EXACTLY))
            e.layout(0, 0, 1080, 1400)
            val bitmap = android.graphics.Bitmap.createBitmap(1080, 1400, android.graphics.Bitmap.Config.ARGB_8888)
            android.graphics.Canvas(bitmap).also { it.drawColor(0xFFFFF59D.toInt()); e.draw(it) }
            java.io.File(context.cacheDir, "render.png").outputStream().use { bitmap.compress(android.graphics.Bitmap.CompressFormat.PNG, 100, it) }
        }
    }

    /** The core's note follows the editor's: its text, and the structure it answers with. */
    @Test fun coreMirrorsTheEditor() {
        InstrumentationRegistry.getInstrumentation().runOnMainSync {
            val e = editor(Note.new())
            type(e, "1. one\ntwo\n\n```\ncode\n```\n> said\n# Head\nbody")
            assertEquals(e.text.toString(), e.core.text())
            assertEquals(1, e.core.fencedBlocks().size)
            assertEquals(listOf("1.", "2."), e.core.numbering(NumberedLists.coreDefaults, emptyList()).map { it.label })
            assertEquals(1, e.core.quoteRuns(0u, e.text!!.length.toUInt()).size)
            e.undo(); e.undo()
            assertEquals(e.text.toString(), e.core.text())
        }
    }

    /** Every fixture, edited here and there: the core agrees with the Kotlin parsers after each edit ([coreAgreed]). */
    @Test fun coreAgreesOnEveryFixture() {
        for (name in InstrumentationRegistry.getInstrumentation().context.assets.list("")!!.filter { it.endsWith(".json") && !it.endsWith(".saved.json") }) {
            InstrumentationRegistry.getInstrumentation().runOnMainSync {
                val e = editor(fixture(name).with("collapsed" to null))
                val n = e.text!!.length
                for (at in listOf(0, n / 3, n / 2, 2 * n / 3).distinct()) {
                    e.setSelection(at.coerceAtMost(e.text!!.length))
                    type(e, "x\n")
                    backspace(e)
                    if (e.selectionStart > 0) backspace(e)
                }
                assertEquals(name, e.text.toString(), e.core.text())
            }
        }
    }

    /** As the Mac's overwritesUntilEndThenInserts: a `:paste` overwrites the next line, keeping its indentation and style, until an `:end`, then inserts. */
    @Test fun pasteWidgetOverwritesUntilEndThenInserts() {
        fun widget(location: Int, json: String) = kotlinx.serialization.json.Json.parseToJsonElement(json).let { JsonObject((it as JsonObject) + ("location" to JsonPrimitive(location))) }
        val note = note("a\n\uFFFC\n\tb\n\uFFFC\nc", 2 to "bullet").with("widgets" to JsonArray(listOf(
            widget(2, """{"kind": "paste", "direction": "down", "paste": {"overwrite": true}}"""), widget(7, """{"kind": "end", "direction": "down"}"""))))
        InstrumentationRegistry.getInstrumentation().runOnMainSync {
            val e = editor(note)
            e.writeCopied("X")
            var edited = e.content(Note.new())
            assertEquals("a\n\tX\n\uFFFC\n\uFFFC\nc", edited.text)
            assertEquals(listOf(1 to "bullet"), styles(e))
            // Up against the `:end` now, it inserts from here on.
            assertEquals(false, (edited.json.getValue("widgets") as JsonArray).map { it as JsonObject }.first { it.str("kind") == "paste" }
                .let { (it["paste"] as JsonObject).bool("overwrite") })
            e.writeCopied("Y")
            edited = e.content(Note.new())
            assertEquals("a\n\tX\nY\n\uFFFC\n\uFFFC\nc", edited.text)
        }
    }

    /** Pasted Markdown becomes styled lines, whole lines going above the line pasted at; copied, they're Markdown again. */
    @Test fun pasteAndCopyKeepStyles() {
        InstrumentationRegistry.getInstrumentation().runOnMainSync {
            val e = editor(note("x", 0 to "h2"))
            e.setSelection(0)
            e.perform(uniffi.goby_core.EditInput.Paste("- a\n1. b\n> c\n", false))
            assertEquals("a\nb\nc\nx", e.text.toString())
            assertEquals(listOf(0 to "bullet", 1 to "numbered", 2 to "quote", 3 to "heading2"), styles(e))
            assertEquals("- a\n1. b\n> c\n## x\n", app.gobynotes.android.format.Markdown().export(e.content(Note.new())))
        }
    }

    /** Undoing a paste takes back its formatting first, then the text (specs/features/copy-and-paste.md). */
    @Test fun undoingAPasteGivesItsPlainTextFirst() {
        InstrumentationRegistry.getInstrumentation().runOnMainSync {
            val e = editor(Note.new())
            e.perform(uniffi.goby_core.EditInput.Paste("- **one**", false))
            assertEquals("one", e.text.toString())
            e.undo()
            assertEquals("- **one**", e.text.toString())
            e.undo()
            assertEquals("", e.text.toString())
        }
    }

    /** `;` and a widget's name, then a space, makes the widget (specs/features/widgets.md); undo gives the typing back. */
    @Test fun typedWidgetNames() {
        InstrumentationRegistry.getInstrumentation().runOnMainSync {
            val e = editor(Note.new())
            type(e, "1 2\n;sum ")
            assertEquals(listOf("sum"), e.content(Note.new()).widgets.map { it.str("kind") })
            assertEquals("3", e.widgetResults.values.values.single())
            e.undo()
            assertEquals("1 2\n;sum", e.text.toString())
            e.redo()
            assertEquals(1, e.content(Note.new()).widgets.size)
        }
    }

    /** A table's cell is edited by the core's editor for it, and put back into the note after each edit: a cell keeps to
     * one line, and the table's changes are the note's to undo. */
    @Test fun tableCellsAreEditedThroughTheCore() {
        InstrumentationRegistry.getInstrumentation().runOnMainSync {
            val table = kotlinx.serialization.json.Json.parseToJsonElement("""{"location": 0, "cells": [["a", "b"], ["c", "d"]]}""") as JsonObject
            val e = editor(Note.new().with("text" to JsonPrimitive("\uFFFC"), "tables" to JsonArray(listOf(table))))
            val span = e.text!!.getSpans(0, 1, app.gobynotes.android.editor.ObjectSpan::class.java).single()
            val mark = e.markTable(span)!!
            val at = e.tableAt(mark)!!
            fun cell(r: Int, c: Int) = app.gobynotes.android.format.TableModel.cellNote(e.tableJson(at)!!, r, c)["text"].let { (it as JsonPrimitive).content }
            val cellView = NoteEditText(context).also { editors += it }
            cellView.onChanged = { e.putCell(at, 0, 0, cellView.editor!!) }
            cellView.loadCell(e.cellEditor(at, 0, 0)!!)
            cellView.setSelection(1)
            type(cellView, "x\n(")
            assertEquals(false, cell(0, 0).contains('\n'))
            assertTrue(cell(0, 0), cell(0, 0).startsWith("ax"))
            e.editTable(at, uniffi.goby_core.TableEdit.InsertRow(1u))
            assertEquals(3, app.gobynotes.android.format.TableModel.rows(e.tableJson(at)!!))
            e.undo()
            assertEquals(2, app.gobynotes.android.format.TableModel.rows(e.tableJson(at)!!))
            e.undo()
            assertEquals("a", cell(0, 0))
            e.unmarkTable(mark)
        }
    }

    /** Widgets show what the core works out, and follow edits. */
    @Test fun widgetsShowTheCoresAnswers() {
        InstrumentationRegistry.getInstrumentation().runOnMainSync {
            fun widget(at: Int, kind: String) = JsonObject(mapOf("location" to JsonPrimitive(at), "kind" to JsonPrimitive(kind), "direction" to JsonPrimitive("down")))
            val e = editor(Note.new().with("text" to JsonPrimitive("\uFFFC\n\uFFFC\n2 + 3 =\n4"),
                "widgets" to JsonArray(listOf(widget(0, "sum"), widget(2, "math")))))
            assertEquals("5", e.widgetResults.answers.single().text)
            // As the chips draw them: what each is and shows, from the core.
            assertEquals(listOf("sum" to "14", "math" to ""), listOf(0, 2).map { e.widgetResults.displays[it]!!.let { d -> d.kind to d.value } })
            // A sum adds every number in a line it sees, a math answer too: 2 + 3 + 5 + 4.
            assertEquals("14", e.widgetResults.values[0])
            e.setSelection(e.text!!.length)
            type(e, "0")
            assertEquals("50", e.widgetResults.values[0])
        }
    }

    /** Draws a note from the library (its id in the `note` argument) at the screen's width into the cache (`note.png`), to look at. */
    @Test fun rendersALibraryNote() {
        val id = InstrumentationRegistry.getArguments().getString("note") ?: return
        val file = java.io.File(context.filesDir, "library/Notes/$id.json")
        if (!file.exists()) return
        InstrumentationRegistry.getInstrumentation().runOnMainSync {
            val e = editor(Note.load(file.readText())!!)
            val width = context.resources.displayMetrics.widthPixels - (16 * context.resources.displayMetrics.density).toInt()
            e.layoutParams = android.view.ViewGroup.LayoutParams(width, 2600)
            e.setTextSize(android.util.TypedValue.COMPLEX_UNIT_SP, 14f)
            e.setTextColor(0xFF000000.toInt())
            e.measure(android.view.View.MeasureSpec.makeMeasureSpec(width, android.view.View.MeasureSpec.EXACTLY),
                android.view.View.MeasureSpec.makeMeasureSpec(2600, android.view.View.MeasureSpec.EXACTLY))
            e.layout(0, 0, width, 2600)
            val l = e.layout!!
            val widest = (0 until l.lineCount).maxOf { l.getLineRight(it) }
            android.util.Log.i("Goby", "layout width ${l.width}, widest line ${widest}, view ${e.width - e.totalPaddingLeft - e.totalPaddingRight}")
            val bitmap = android.graphics.Bitmap.createBitmap(width, 2600, android.graphics.Bitmap.Config.ARGB_8888)
            android.graphics.Canvas(bitmap).also { it.drawColor(0xFFFFF59D.toInt()); e.draw(it) }
            java.io.File(context.cacheDir, "note.png").outputStream().use { bitmap.compress(android.graphics.Bitmap.CompressFormat.PNG, 100, it) }
        }
    }

    /** Indented list items wrap within the note's width after an edit restyles them, not past its right edge. */
    @Test fun indentedItemsWrapWithinTheWidth() {
        InstrumentationRegistry.getInstrumentation().runOnMainSync {
            val e = editor(note("Bugs\n\tWhen you create a new empty checklist item between two headers, the second header shifts up\n\t\tWhen choosing direction, option to toggle all directions independently and capture",
                1 to "checklist", 2 to "checklist"))
            e.layoutParams = android.view.ViewGroup.LayoutParams(1300, 2000)
            e.measure(android.view.View.MeasureSpec.makeMeasureSpec(1300, android.view.View.MeasureSpec.EXACTLY),
                android.view.View.MeasureSpec.makeMeasureSpec(2000, android.view.View.MeasureSpec.EXACTLY))
            e.layout(0, 0, 1300, 2000)
            e.setSelection(e.text!!.length)
            type(e, "s")
            val l = e.layout!!
            for (i in 0 until l.lineCount) assertTrue("line $i is ${l.getLineMax(i)} wide in ${l.width}", l.getLineMax(i) <= l.width)
        }
    }

    /** In its ScrollView, a drag scrolls the note without moving the caret, a quick one flings on, and a touch that
     * catches the fling drags on from there; the note never scrolls sideways. */
    @Test fun scrollingNeverMovesTheCaret() {
        InstrumentationRegistry.getInstrumentation().runOnMainSync {
            val e = editor(Note.new().with("text" to JsonPrimitive((1..200).joinToString("\n") { "line $it" })))
            val v = app.gobynotes.android.editor.NoteScroller(context, e)
            v.measure(android.view.View.MeasureSpec.makeMeasureSpec(1080, android.view.View.MeasureSpec.EXACTLY),
                android.view.View.MeasureSpec.makeMeasureSpec(1200, android.view.View.MeasureSpec.EXACTLY))
            v.layout(0, 0, 1080, 1200)
            e.setSelection(3)
            var t = 0L
            fun touch(action: Int, y: Float) = android.view.MotionEvent.obtain(0, t, action, 500f, y, 0).also { v.dispatchTouchEvent(it); it.recycle() }
            fun drag(from: Float) {
                touch(android.view.MotionEvent.ACTION_DOWN, from)
                for (k in 1..10) { t += 8; touch(android.view.MotionEvent.ACTION_MOVE, from - k * 60) }
                t += 8; touch(android.view.MotionEvent.ACTION_UP, from - 600)
                t += 100
            }
            drag(1000f)
            assertEquals(3, e.selectionStart)
            val first = v.scrollY
            assertTrue("scrolled $first", first >= 500)
            // The fling is under way (no frames run here): the next drag catches it and goes on.
            drag(1000f)
            assertEquals(3, e.selectionStart)
            assertTrue("scrolled on ${v.scrollY} from $first", v.scrollY >= first + 500)
            e.scrollTo(200, 300)
            assertEquals(0, e.scrollX)
            assertEquals(0, e.scrollY)
        }
    }

    /** A change from elsewhere, with letters typed meanwhile, goes in as one edit: the keyboard's word in progress is
     * left alone, and nothing typed is lost or repeated. */
    @Test fun changesFromElsewhereLeaveTheWordInProgress() {
        InstrumentationRegistry.getInstrumentation().runOnMainSync {
            val saved = note("Shopping\nmil", 1 to "checklist")
            val e = editor(saved)
            e.setSelection(e.text!!.length)
            // The keyboard is composing "mil", and its next letter comes after the save, as a keyboard sends it.
            val ic = e.onCreateInputConnection(android.view.inputmethod.EditorInfo())!!
            ic.setComposingRegion(e.text!!.length - 3, e.text!!.length)
            ic.setComposingText("milk", 1)
            // Meanwhile the Mac changed the first line.
            val incoming = note("Shopping list\nmil", 1 to "checklist")
            val typed = app.gobynotes.android.format.retype(saved.text, e.content(saved).text, incoming.text)
            e.loadFromElsewhere(incoming, typed)
            // The keyboard goes on with its word.
            ic.setComposingText("milks", 1)
            ic.finishComposingText()
            assertEquals("Shopping list\nmilks", e.text.toString())
            assertEquals(listOf(1 to "checklist"), styles(e))
        }
    }

    /** A note's screen's editor is the library's: each edit goes into the note's documents as it's made, and a change
     * from elsewhere comes in from them, where it was made, with the keyboard's word in progress left alone. */
    @Test fun aLibrarysEditorsWriteEachEditAndCatchUp() {
        InstrumentationRegistry.getInstrumentation().runOnMainSync {
            Library.init(context)
            val library = Library.shared
            val saved = note("Shopping\nmil", 1 to "checklist")
            library.save(saved)
            fun bound() = NoteEditText(context).also { it.library = library.core; it.load(saved); editors += it }
            fun stored() = Note.fromJson(library.core.note(saved.id)!!)
            val here = bound()
            val there = bound()
            here.setSelection(here.text!!.length)
            val ic = here.onCreateInputConnection(android.view.inputmethod.EditorInfo())!!
            ic.setComposingRegion(here.text!!.length - 3, here.text!!.length)
            ic.setComposingText("milk", 1)
            assertEquals("Shopping\nmilk", stored().text)
            // Meanwhile the other editor changes the first line, from the note as it was.
            there.setSelection(8)
            type(there, " list")
            assertEquals("Shopping list\nmilk", stored().text)
            here.loadFromElsewhere(stored())
            ic.setComposingText("milks", 1)
            ic.finishComposingText()
            there.loadFromElsewhere(stored())
            for (e in listOf(here, there)) {
                assertEquals("Shopping list\nmilks", e.text.toString())
                assertEquals(listOf(1 to "checklist"), styles(e))
            }
            assertEquals("Shopping list\nmilks", stored().text)
            here.close(); there.close()
            library.delete(saved.id)
        }
    }

    /** A pause in typing in the library's editor only sets the note's `modifiedAt` (`Library.touch`, off the main
     * thread); the note it gives back, taken in as the screen takes a change, leaves the text, the caret and the
     * keyboard's word in progress alone. */
    @Test fun aPauseTouchesTheNoteAndLeavesTheTyping() {
        InstrumentationRegistry.getInstrumentation().runOnMainSync {
            Library.init(context)
            val library = Library.shared
            val saved = note("Shopping\nmil", 1 to "checklist").with("modifiedAt" to kotlinx.serialization.json.JsonPrimitive("2026-01-01T00:00:00Z"))
            library.save(saved)
            val e = NoteEditText(context).also { it.library = library.core; it.load(saved); editors += it }
            e.setSelection(e.text!!.length)
            val ic = e.onCreateInputConnection(android.view.inputmethod.EditorInfo())!!
            ic.setComposingRegion(e.text!!.length - 3, e.text!!.length)
            ic.setComposingText("milk", 1)
            library.touch(saved.id)
            library.core.note(saved.id) // waits for the writer
            val touched = library.note(saved.id)!!
            assertEquals("Shopping\nmilk", touched.text)
            assertTrue(touched.modifiedAt > saved.modifiedAt)
            e.loadFromElsewhere(touched)
            assertEquals("Shopping\nmilk", e.text.toString())
            assertEquals(e.text!!.length, e.selectionStart)
            ic.setComposingText("milks", 1)
            ic.finishComposingText()
            assertEquals("Shopping\nmilks", Note.fromJson(library.core.note(saved.id)!!).text)
            assertEquals(listOf(1 to "checklist"), styles(e))
            e.close()
            library.delete(saved.id)
        }
    }

    /** Typing as a keyboard that composes words does: the word being composed stays composing as letters reach the
     * core, and what the core does differently (a trigger, a pair, a list carried on) still happens. */
    @Test fun typingThroughAComposingKeyboard() {
        InstrumentationRegistry.getInstrumentation().runOnMainSync {
            val e = editor(Note.new())
            val ic = e.onCreateInputConnection(android.view.inputmethod.EditorInfo())!!
            fun composing() = android.view.inputmethod.BaseInputConnection.getComposingSpanStart(e.text!!)
            ic.commitText("-", 1); ic.commitText(" ", 1)
            for (w in listOf("m", "mi", "mil")) ic.setComposingText(w, 1)
            assertEquals(0, composing())
            ic.setComposingText("milk", 1)
            assertEquals("milk", e.text.toString())
            assertEquals(0, composing())
            ic.finishComposingText()
            ic.commitText("\n", 1)
            ic.commitText("(", 1)
            assertEquals("milk\n()", e.text.toString())
            assertEquals(6, e.selectionStart)
            ic.setComposingText("oat", 1)
            ic.setComposingText("oats", 1)
            ic.commitText("oats", 1)
            ic.commitText(")", 1)
            assertEquals("milk\n(oats)", e.text.toString())
            assertEquals(listOf(0 to "bullet", 1 to "bullet"), styles(e))
            // A keyboard's Backspace at the start of an item's text takes its bullet off.
            e.setSelection(5)
            ic.deleteSurroundingText(1, 0)
            assertEquals("milk\n(oats)", e.text.toString())
            assertEquals(listOf(0 to "bullet"), styles(e))
            // Undo goes back a step at a time.
            e.undo()
            assertEquals(listOf(0 to "bullet", 1 to "bullet"), styles(e))
            // An indented one loses its indentation first.
            e.perform(uniffi.goby_core.EditInput.Indent)
            assertEquals("milk\n\t(oats)", e.text.toString())
            ic.deleteSurroundingText(1, 0)
            assertEquals("milk\n(oats)", e.text.toString())
            assertEquals(listOf(0 to "bullet", 1 to "bullet"), styles(e))
            assertEquals(5, e.selectionStart)
        }
    }
}
