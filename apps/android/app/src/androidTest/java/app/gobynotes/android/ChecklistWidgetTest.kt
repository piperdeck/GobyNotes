package app.gobynotes.android

import android.view.KeyEvent
import android.view.MotionEvent
import android.view.View.MeasureSpec
import android.view.inputmethod.EditorInfo
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import app.gobynotes.android.editor.ChecklistView
import app.gobynotes.android.editor.NoteEditText
import app.gobynotes.android.editor.boxAt
import app.gobynotes.android.editor.NoteScroller
import app.gobynotes.android.editor.ObjectSpan
import app.gobynotes.android.format.Note
import app.gobynotes.android.format.Obj
import app.gobynotes.android.format.bool
import app.gobynotes.android.format.int
import app.gobynotes.android.format.objects
import app.gobynotes.android.format.str
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import uniffi.goby_core.EditInput
import uniffi.goby_core.TextSpan

/** Checklist widgets (specs/features/checklist-widget.md), on a device, as the Mac's `ChecklistWidgetTests`. */
@RunWith(AndroidJUnit4::class)
class ChecklistWidgetTest {
    private val instrumentation = InstrumentationRegistry.getInstrumentation()
    private val context = instrumentation.targetContext
    private val pages = ArrayList<Page>()

    /** A note in its scroller, laid out as on a phone. */
    private inner class Page(note: Note, library: Boolean = false) {
        val e = NoteEditText(context).also { Library.init(context); if (library) it.library = Library.shared.core; it.load(note) }
        val scroller = NoteScroller(context, e)
        init { pages += this; layOut() }
        fun layOut() {
            scroller.measure(MeasureSpec.makeMeasureSpec(1080, MeasureSpec.EXACTLY), MeasureSpec.makeMeasureSpec(1800, MeasureSpec.EXACTLY))
            scroller.layout(0, 0, 1080, 1800)
        }
        val views get() = e.checklists.values.sortedBy { it.at }
        val view get() = views.single()
        val list get() = view.list

        /** The note's lines, a widget as its items: `[x]` checked, `[ ]` not, nested ones after `>`. */
        fun shown(): List<String> = lines(e.content(Note.new()))
        fun lines(n: Note): List<String> {
            val widgets = n.json.objects("widgets").associateBy { it.int("location") }
            val styles = n.styles.associateBy { it.int("line") }
            val starts = Note.lineStarts(n.text)
            return n.text.split("\n").mapIndexed { k, line ->
                val indent = line.takeWhile { it == '\t' }.length
                val inside = widgets[starts[k] + indent]?.takeIf { it.str("kind") == "checklist" }?.get("content") as? JsonObject
                if (inside != null) return@mapIndexed "{" + lines(Note.new().with(*inside.entries.map { it.key to it.value }.toTypedArray())).joinToString("|") + "}"
                ">".repeat(indent) + when (styles[k]?.str("style")) { "checklist" -> if (styles[k]?.bool("checked") == true) "[x] " else "[ ] "; null -> ""; else -> styles[k]?.str("style") + " " } + line.drop(indent)
            }
        }
        /** What the list's own view shows. */
        fun listed(v: ChecklistView = view) = v.list.text!!.substring(0, v.list.lastPlace)
        fun focus(at: Int = list.lastPlace, v: ChecklistView = view) = v.focus(listOf(TextSpan(at.toUInt(), 0u)))
        fun key(on: NoteEditText, code: Int) = on.onKeyDown(code, KeyEvent(KeyEvent.ACTION_DOWN, code))
    }

    private fun onMain(body: () -> Unit) {
        instrumentation.runOnMainSync(body)
        instrumentation.runOnMainSync { for (p in pages) for (e in listOf(p.e) + p.views.flatMap { listOf(it.list, it.done) }) assertEquals(emptyList<String>(), e.coreMismatches) }
    }

    private fun type(e: NoteEditText, text: String) { for (ch in text) { val at = e.selectionStart; e.text!!.replace(at, e.selectionEnd, ch.toString()) } }
    private fun backspace(e: NoteEditText) { val at = e.selectionStart; e.text!!.delete(at - 1, at) }

    private fun items(vararg lines: String, before: String = "", after: String = ""): Note {
        val text = lines.joinToString("\n") { l -> "\t".repeat(l.takeWhile { it == '>' }.length) + l.trimStart('>').removePrefix("x ").removePrefix("- ") }
        val styles = lines.mapIndexedNotNull { k, l ->
            val t = l.trimStart('>')
            if (t.startsWith("- ")) null else JsonObject(mapOf("line" to JsonPrimitive(k), "style" to JsonPrimitive("checklist"), "checked" to JsonPrimitive(t.startsWith("x "))))
        }
        val content = JsonObject(mapOf("text" to JsonPrimitive(text), "styles" to JsonArray(styles)))
        return Note.new().with("text" to JsonPrimitive("$before\uFFFC$after"), "collapsed" to JsonArray(listOf(JsonPrimitive(before.count { it == '\n' }))), "widgets" to JsonArray(listOf(JsonObject(mapOf(
            "location" to JsonPrimitive(before.length), "kind" to JsonPrimitive("checklist"), "content" to content)))))
    }

    /** `- [ ` makes a widget with the keyboard in it; typing, Return and Backspace are the list's, and undo the note's. */
    @Test fun typingMakesAndFillsAWidget() = onMain {
        val p = Page(Note.new().with("text" to JsonPrimitive("Shopping\n")))
        p.e.requestFocus()
        p.e.setSelection(9)
        p.e.toggleMarker(app.gobynotes.android.format.Marker.UNCHECKED)
        // (Below a widget at the end, there's a line to type on.)
        assertEquals(listOf("Shopping", "{[ ] }", ""), p.shown())
        assertTrue(p.list.isFocused)
        type(p.list, "milk\neggs")
        assertEquals(listOf("Shopping", "{[ ] milk|[ ] eggs}", ""), p.shown())
        assertEquals(9, p.list.selectionStart)
        backspace(p.list)
        assertEquals(listOf("Shopping", "{[ ] milk|[ ] egg}", ""), p.shown())
        val steps = p.shown()
        p.list.undo()
        assertTrue(p.shown() != steps)
        p.list.redo()
        assertEquals(steps, p.shown())
        assertEquals("milk\negg", p.listed())
        assertTrue(p.list.isFocused)
        p.layOut()
        assertTrue(p.view.height > 0)
        assertTrue("${p.e.layout.height} for ${p.view.height}", p.e.layout.height >= p.view.height)
    }

    /** `;checklist` makes one, and turned off in Settings, the style is only a style until the command. */
    @Test fun byItsNameAndByCommand() = onMain {
        val p = Page(Note.new())
        p.e.requestFocus()
        type(p.e, ";checklist ")
        assertEquals(listOf("{[ ] }", ""), p.shown())
        assertTrue(p.list.isFocused)
        val q = Page(Note.new().with("text" to JsonPrimitive("a\nb")))
        q.e.autoChecklistWidgets = false
        q.e.setSelection(0, 3)
        q.e.toggleMarker(app.gobynotes.android.format.Marker.UNCHECKED)
        assertEquals(listOf("[ ] a", "[ ] b"), q.shown())
        q.e.perform(EditInput.MakeChecklist)
        assertEquals(listOf("{[ ] a|[ ] b}", ""), q.shown())
        q.view.dissolve()
        assertEquals(listOf("[ ] a", "[ ] b", ""), q.shown())
        assertEquals(0, q.e.checklists.size)
    }

    /** A keyboard that composes words goes on composing in the list. */
    @Test fun composingInTheList() = onMain {
        val p = Page(items("milk"))
        p.focus()
        val ic = p.list.onCreateInputConnection(EditorInfo())!!
        ic.commitText("\n", 1)
        for (w in listOf("e", "eg", "egg")) ic.setComposingText(w, 1)
        assertEquals(5, android.view.inputmethod.BaseInputConnection.getComposingSpanStart(p.list.text!!))
        ic.setComposingText("eggs", 1)
        ic.finishComposingText()
        assertEquals(listOf("{[ ] milk|[ ] eggs}"), p.shown())
        // Return on the empty item goes out below the widget, where the keyboard goes on.
        ic.commitText("\n", 1)
        ic.commitText("\n", 1)
        assertEquals(listOf("{[ ] milk|[ ] eggs}", ""), p.shown())
        assertTrue(p.e.isFocused)
        type(p.e, "after")
        assertEquals(listOf("{[ ] milk|[ ] eggs}", "after"), p.shown())
    }

    private fun tap(e: NoteEditText, x: Float, y: Float) {
        for (action in listOf(MotionEvent.ACTION_DOWN, MotionEvent.ACTION_UP)) MotionEvent.obtain(0, 50, action, x, y, 0).also { e.onTouchEvent(it); it.recycle() }
    }
    private fun lineY(e: NoteEditText, line: Int) = e.totalPaddingTop + (e.layout.getLineTop(line) + e.layout.getLineBottom(line)) / 2f

    /** Checking an item puts it in Done, which starts folded; there it can be unchecked and deleted. */
    @Test fun doneIsWorkedOut() = onMain {
        val p = Page(items("milk", "bread", ">brown", ">white", "eggs"))
        val density = context.resources.displayMetrics.density
        tap(p.list, density * 10, lineY(p.list, 0))
        tap(p.list, density * 38, lineY(p.list, 1))
        assertEquals(listOf("{[x] milk|[ ] bread|>[x] brown|>[ ] white|[ ] eggs}"), p.shown())
        assertEquals("bread\n\twhite\neggs", p.listed())
        assertTrue(p.view.isFolded)
        p.layOut()
        val folded = p.view.height
        p.view.toggleFold()
        p.layOut()
        assertTrue(!p.view.isFolded && p.view.height > folded)
        // `bread` is there only for what's under it.
        assertEquals("milk\nbread\n\tbrown", p.view.done.text.toString())
        assertEquals(listOf(false, true, false), p.view.rows.map { it.context })
        // Its ✕, and a tap on its box.
        tap(p.view.done, p.view.done.width - density * 20, lineY(p.view.done, 2))
        assertEquals(listOf("{[x] milk|[ ] bread|>[ ] white|[ ] eggs}"), p.shown())
        p.layOut()
        tap(p.view.done, density * 10, lineY(p.view.done, 0))
        assertEquals(listOf("{[ ] milk|[ ] bread|>[ ] white|[ ] eggs}"), p.shown())
        assertEquals("milk\nbread\n\twhite\neggs", p.listed())
        p.e.undo()
        assertEquals("bread\n\twhite\neggs", p.listed())
        p.view.toggleDoneSection()
        assertEquals("milk\nbread\n\twhite\neggs", p.listed())
        p.view.toggleDoneSection()
        p.view.deleteAll()
        assertEquals(listOf("{[ ] bread|>[ ] white|[ ] eggs}"), p.shown())
    }

    /** The arrow keys go in and out, and a caret put beside the widget goes into its list. */
    @Test fun arrowsGoInAndOut() = onMain {
        val p = Page(items("milk", "eggs", before = "a\n", after = "\nb"))
        p.e.requestFocus()
        p.e.setSelection(1)
        p.e.setSelection(2)
        assertTrue(p.list.isFocused)
        assertEquals(0, p.list.selectionStart)
        assertTrue(p.key(p.list, KeyEvent.KEYCODE_DPAD_UP))
        assertTrue(p.e.isFocused)
        assertEquals(1, p.e.selectionStart)
        p.focus()
        assertTrue(p.key(p.list, KeyEvent.KEYCODE_DPAD_RIGHT))
        assertEquals(4, p.e.selectionStart)
        p.e.setSelection(3)
        assertTrue(p.list.isFocused)
        assertEquals(9, p.list.selectionStart)
        // Nothing below: a line is made.
        val q = Page(items("milk"))
        q.focus()
        q.key(q.list, KeyEvent.KEYCODE_DPAD_DOWN)
        assertEquals(listOf("{[ ] milk}", ""), q.shown())
        assertEquals(2, q.e.selectionStart)
        q.focus(0)
        q.key(q.list, KeyEvent.KEYCODE_DPAD_UP)
        assertEquals(listOf("", "{[ ] milk}", ""), q.shown())
        assertEquals(0, q.e.selectionStart)
    }

    /** Taking an item's style off splits the widget there; put back, the parts are one again; each is one undo step. */
    @Test fun splittingAndMerging() = onMain {
        val p = Page(items("a", "b", "c"))
        p.focus(2)
        p.list.toggleMarker(app.gobynotes.android.format.Marker.UNCHECKED)
        assertEquals(listOf("{[ ] a}", "b", "{[ ] c}"), p.shown())
        assertTrue(p.e.isFocused)
        assertEquals(2, p.e.checklists.size)
        assertEquals(listOf("a", "c"), p.views.map { p.listed(it) })
        p.e.toggleMarker(app.gobynotes.android.format.Marker.UNCHECKED)
        assertEquals(listOf("{[ ] a|[ ] b|[ ] c}"), p.shown())
        assertTrue(p.list.isFocused)
        p.e.undo()
        assertEquals(listOf("{[ ] a}", "b", "{[ ] c}"), p.shown())
        p.e.undo()
        assertEquals(listOf("{[ ] a|[ ] b|[ ] c}"), p.shown())
        assertEquals("a\nb\nc", p.listed())
    }

    /** From one item to another, whole items are selected, copied and cut. */
    @Test fun selectionsAcrossItemsAreWhole() = onMain {
        val p = Page(items("milk", "eggs", "bread"))
        p.focus(0)
        p.list.setSelection(1, 3)
        assertEquals(1 to 3, p.list.selectionStart to p.list.selectionEnd)
        p.list.setSelection(2, 7)
        assertEquals(0 to 10, p.list.selectionStart to p.list.selectionEnd)
        p.list.perform(EditInput.DeleteSelection)
        assertEquals(listOf("{[ ] bread}"), p.shown())
        p.list.undo()
        assertEquals(listOf("{[ ] milk|[ ] eggs|[ ] bread}"), p.shown())
    }

    /** Deleting the line beside the widget puts the caret in its list. */
    @Test fun deletingTheLineBeside() = onMain {
        val p = Page(items("milk", "eggs", before = "\n", after = "\n"))
        p.e.requestFocus()
        p.e.setSelection(3)
        backspace(p.e)
        assertEquals(listOf("", "{[ ] milk|[ ] eggs}"), p.shown())
        assertEquals(true to 9, p.list.isFocused to p.list.selectionStart)
        p.e.requestFocus()
        p.e.setSelection(0)
        p.e.text!!.delete(0, 1)
        assertEquals(listOf("{[ ] milk|[ ] eggs}"), p.shown())
        assertEquals(true to 0, p.list.isFocused to p.list.selectionStart)
    }

    /** An image put in is an item, no wider than what's left of its line, and changing it is the note's edit. */
    @Test fun imagesAsItems() {
        val file = "list${System.nanoTime()}.png"
        Library.init(context)
        val f = Library.shared.imageFile(file).apply { parentFile?.mkdirs() }
        f.outputStream().use { android.graphics.Bitmap.createBitmap(4000, 2000, android.graphics.Bitmap.Config.ARGB_8888).compress(android.graphics.Bitmap.CompressFormat.PNG, 100, it) }
        onMain {
            val p = Page(items("milk", "eggs"))
            p.focus(4)
            p.list.insertObject(Obj.Image(JsonObject(mapOf("file" to JsonPrimitive(file), "alignment" to JsonPrimitive("left")))))
            assertEquals(listOf("{[ ] milk|[ ] \uFFFC|[ ] eggs}"), p.shown())
            p.layOut()
            val l = p.list.layout
            for (i in 0 until l.lineCount) assertTrue("line $i: ${l.getLineRight(i)} of ${l.width}", l.getLineRight(i) <= l.width)
            val span = p.list.text!!.getSpans(0, p.list.length(), ObjectSpan::class.java).single()
            assertEquals(p.list, p.e.owner(span))
            p.e.owner(span).update(span, JsonObject(span.obj.json + ("maxWidth" to JsonPrimitive(100))))
            assertTrue(p.e.content(Note.new()).json.toString().contains("\"maxWidth\":100"))
            p.e.undo()
            assertTrue(!p.e.content(Note.new()).json.toString().contains("maxWidth"))
        }
        f.delete()
    }

    /** A box takes a finger that's a little off it, or slow, and ticking leaves the caret and the focus alone. */
    @Test fun tickingIsEasyAndKeepsTheCaret() = onMain {
        val p = Page(items("milk", "a long item that wraps over more than the one line there is room for on a phone, twice over even", ">brown", "eggs", "x tea", before = "above\n"))
        val dp = context.resources.displayMetrics.density
        /** In the widget's own coordinates: `dx` and `dy` dp from the middle of the box on `line` of the list. */
        fun touch(line: Int, dx: Int, dy: Int, indent: Int = 0, held: Long = 50) {
            val y = p.list.top + p.list.totalPaddingTop + p.list.layout.getLineTop(line) + p.list.lineHeight / 2f + dy * dp
            for ((action, time) in listOf(MotionEvent.ACTION_DOWN to 0L, MotionEvent.ACTION_UP to held))
                MotionEvent.obtain(0, time, action, p.list.left + (11 + indent + dx) * dp, y, 0).also { p.view.dispatchTouchEvent(it); it.recycle() }
            p.layOut()
        }
        val lines = p.list.layout.lineCount
        assertTrue("$lines", lines >= 6)
        p.focus()
        p.list.setSelection(p.list.text.toString().indexOf("eggs") + 2)
        fun check(what: String, vararg items: String) {
            assertEquals(what, listOf("above", "{" + items.joinToString("|") + "}"), p.shown())
            assertTrue(what, p.list.isFocused)
            assertEquals(what, p.list.text.toString().indexOf("eggs") + 2, p.list.selectionStart)
            assertEquals(what, p.list.selectionStart, p.list.selectionEnd)
        }
        val long = "a long item that wraps over more than the one line there is room for on a phone, twice over even"
        touch(0, -25, -10) // beside the list, and above it
        check("beside", "[x] milk", "[ ] $long", ">[ ] brown", "[ ] eggs", "[x] tea")
        touch(0, 0, 18) // beside the item's second line
        check("below", "[x] milk", "[x] $long", ">[x] brown", "[ ] eggs", "[x] tea")
        p.view.toggleFold(); p.layOut()
        // In Done.
        tap(p.view.done, 11 * dp, lineY(p.view.done, 0))
        p.layOut()
        check("in Done", "[ ] milk", "[x] $long", ">[x] brown", "[ ] eggs", "[x] tea")
        touch(0, 0, 0, held = 900)
        check("held", "[x] milk", "[x] $long", ">[x] brown", "[ ] eggs", "[x] tea")
        // On the item's text, it's a tap in the text.
        assertEquals(null, p.list.boxAt(60 * dp, lineY(p.list, 0)))
    }

    /** In the note itself too, where the caret can be on another line, or in another line's words. */
    @Test fun tickingInTheNoteKeepsTheCaret() = onMain {
        fun style(line: Int, name: String) = JsonObject(mapOf("line" to JsonPrimitive(line), "style" to JsonPrimitive(name)))
        val p = Page(Note.new().with("text" to JsonPrimitive("above\nmilk\n\tbread\nbelow\npoint"),
            "styles" to JsonArray(listOf(style(1, "checklist"), style(2, "checklist"), style(4, "bullet")))))
        val dp = context.resources.displayMetrics.density
        p.e.requestFocus()
        p.e.setSelection(1, 3)
        val x = p.e.totalPaddingLeft.toFloat()
        tap(p.e, x + 4 * dp, lineY(p.e, 1))
        assertEquals(listOf("above", "[x] milk", ">[ ] bread", "below", "point").take(4), p.shown().take(4))
        assertEquals(1 to 3, p.e.selectionStart to p.e.selectionEnd)
        // Words, and other markers, aren't a box's.
        assertEquals(null, p.e.boxAt(x + 8 * dp, lineY(p.e, 0)))
        assertEquals(null, p.e.boxAt(x + 8 * dp, lineY(p.e, 3)))
        assertEquals(null, p.e.boxAt(x + 9 * dp, lineY(p.e, 4)))
        // The nearest of two boxes.
        assertEquals(6, p.e.boxAt(x + 11 * dp, lineY(p.e, 1) + 8 * dp))
        assertEquals(11, p.e.boxAt(x + 39 * dp, lineY(p.e, 2)))
    }

    /** Dragging a handle across items pulses once for each item it takes in, not for each character it passes. */
    @Test fun handlesPulseOncePerItem() = onMain {
        val p = Page(items("milk", "bread", "eggs"))
        p.focus(0)
        val pulses = (6..14).count { p.list.setSelection(1, it); p.list.handleMovedSelection() }
        assertEquals(0 to 15, p.list.selectionStart to p.list.selectionEnd)
        assertEquals(2, pulses)
        // Android asks for the pulse this way.
        p.list.setSelection(1, 3)
        p.list.performHapticFeedback(android.view.HapticFeedbackConstants.TEXT_HANDLE_MOVE)
        assertEquals(false, p.list.handleMovedSelection())
    }

    /** A viewer sees the list and opens its Done, and changes nothing. */
    @Test fun readOnly() = onMain {
        val p = Page(items("milk", "x eggs"))
        val density = context.resources.displayMetrics.density
        p.e.readOnly = true
        p.e.styleChecklists()
        p.layOut()
        tap(p.list, density * 10, lineY(p.list, 0))
        p.view.toggleFold()
        p.layOut()
        tap(p.view.done, density * 10, lineY(p.view.done, 0))
        tap(p.view.done, p.view.done.width - density * 20, lineY(p.view.done, 0))
        assertEquals(listOf("{[ ] milk|[x] eggs}"), p.shown())
        assertEquals(null, p.list.keyListener)
    }

    /** Sums see inside, unless told not to. */
    @Test fun sumsSeeInside() = onMain {
        val note = items("milk 3", "eggs 4", after = "\n\uFFFC")
        val sum = Json.parseToJsonElement("""{"location": 2, "kind": "sum", "direction": "up"}""")
        val p = Page(note.with("widgets" to JsonArray(note.json.objects("widgets") + (sum as JsonObject))))
        assertEquals("7", p.e.widgetResults.values[2])
        p.focus()
        type(p.list, "0")
        assertEquals("43", p.e.widgetResults.values[2])
    }

    /** In the library's editors: each edit in the list goes into the note's documents, and another's comes in with the
     * keyboard's word in progress left alone. */
    @Test fun listsCatchUpWithChangesFromElsewhere() = onMain {
        Library.init(context)
        val library = Library.shared
        val saved = items("milk", "eg", before = "Shopping\n")
        library.save(saved)
        fun stored() = Note.fromJson(library.core.note(saved.id)!!)
        val here = Page(stored(), library = true)
        val there = Page(stored(), library = true)
        here.focus()
        val ic = here.list.onCreateInputConnection(EditorInfo())!!
        ic.setComposingRegion(5, 7)
        ic.setComposingText("egg", 1)
        there.focus(4)
        there.e.loadFromElsewhere(stored())
        type(there.list, " 2%")
        here.e.loadFromElsewhere(stored())
        assertEquals("milk 2%\negg", here.listed())
        assertEquals(11, here.list.selectionStart)
        ic.setComposingText("eggs", 1)
        ic.finishComposingText()
        there.e.loadFromElsewhere(stored())
        for (p in listOf(here, there)) assertEquals(listOf("Shopping", "{[ ] milk 2%|[ ] eggs}"), p.shown())
        assertTrue(there.list.isFocused)
        assertEquals(7, there.list.selectionStart)
        pages.clear()
        here.e.close(); there.e.close()
        library.delete(saved.id)
    }

    /** A keyboard app sends Return as a key, and the letters after it as text: they go in in that order. */
    @Test fun returnFromTheKeyboardComesBeforeWhatFollows() {
        val p = Page(items("milk", "bread", before = "for the week\n"))
        onMain {
            for ((view, at) in listOf(p.list to 4, p.e to 12)) {
                view.setSelection(at)
                val keyboard = view.onCreateInputConnection(EditorInfo())!!
                keyboard.commitText(" 2", 1)
                for (action in listOf(KeyEvent.ACTION_DOWN, KeyEvent.ACTION_UP)) keyboard.sendKeyEvent(KeyEvent(action, KeyEvent.KEYCODE_ENTER))
                keyboard.commitText("oats", 1)
            }
            assertEquals("milk 2\noats\nbread", p.listed())
            assertEquals(listOf("for the week 2", "oats"), p.shown().take(2))
        }
    }

    /** Waits for the keyboard to show for `view`: until it has connected to it, keys typed can be lost. */
    private fun awaitKeyboard(view: android.view.View) {
        for (i in 1..200) if (view.rootWindowInsets?.isVisible(android.view.WindowInsets.Type.ime()) != true) Thread.sleep(50)
    }

    /** In a real window: the widget shown with its Done open, below a heading that sticks, for looking at. */
    @Test fun inAWindow() {
        Library.init(context)
        Library.shared.imageFile("window.png").apply { parentFile?.mkdirs() }.outputStream().use {
            android.graphics.Bitmap.createBitmap(400, 300, android.graphics.Bitmap.Config.ARGB_8888).apply { eraseColor(0xFF5588CC.toInt()) }.compress(android.graphics.Bitmap.CompressFormat.PNG, 100, it) }
        val activity = instrumentation.startActivitySync(android.content.Intent(context, MainActivity::class.java).addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK))
        lateinit var e: NoteEditText
        lateinit var scroller: NoteScroller
        instrumentation.runOnMainSync {
            val note = items("milk", "x bread", "a long item that wraps over more than the one line there's room for on a phone, twice over even", ">x brown", ">white", ">- a note",
                before = "Shopping\nfor the week\n", after = "\nafter\n" + (1..60).joinToString("\n") { "line $it" })
                .with("styles" to JsonArray(listOf(JsonObject(mapOf("line" to JsonPrimitive(0), "style" to JsonPrimitive("heading"), "level" to JsonPrimitive(1))))))
            e = NoteEditText(context).also { it.load(note) }
            e.stickyBackground = 0xFFFFF59D.toInt()
            scroller = NoteScroller(activity, e).also { it.setBackgroundColor(0xFFFFF59D.toInt()); it.fitsSystemWindows = true }
            activity.setContentView(scroller)
            // An image as an item, its box level with its top.
            val v = e.checklists.values.single()
            v.focus(listOf(TextSpan(4u, 0u)))
            v.list.insertObject(Obj.Image(JsonObject(mapOf("file" to JsonPrimitive("window.png"), "alignment" to JsonPrimitive("left"), "maxWidth" to JsonPrimitive(120)))))
            e.checklists.values.single().toggleFold()
        }
        instrumentation.waitForIdleSync()
        fun shoot(name: String) {
            Thread.sleep(700)
            val shot = instrumentation.uiAutomation.takeScreenshot()
            java.io.File(context.getExternalFilesDir(null), name).outputStream().use { shot.compress(android.graphics.Bitmap.CompressFormat.PNG, 90, it) }
        }
        shoot("list1.png")
        val view = e.checklists.values.single()
        instrumentation.runOnMainSync {
            view.focus(listOf(TextSpan(4u, 0u)))
            context.getSystemService(android.view.inputmethod.InputMethodManager::class.java).showSoftInput(view.list, 0)
        }
        awaitKeyboard(view.list)
        shoot("list2.png")
        // Typed through the system, as a hardware keyboard's.
        instrumentation.sendStringSync(" 2")
        instrumentation.sendKeyDownUpSync(KeyEvent.KEYCODE_ENTER)
        instrumentation.sendStringSync("oats")
        // The keyboard hands keys on in its own time, but in order.
        for (i in 1..40) if (!view.list.text.toString().startsWith("milk 2\noats")) Thread.sleep(50)
        instrumentation.runOnMainSync { assertEquals("milk 2\noats", view.list.text.toString().lines().take(2).joinToString("\n")) }
        shoot("list3.png")
        instrumentation.runOnMainSync { scroller.scrollTo(0, 500) }
        shoot("list4.png")
        instrumentation.runOnMainSync {
            assertEquals(emptyList<String>(), e.coreMismatches + view.list.coreMismatches + view.done.coreMismatches)
            activity.finish()
        }
    }
}
