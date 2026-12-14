package app.stickler.android.editor

import android.text.Editable
import android.text.SpannableStringBuilder
import android.text.Spanned
import app.stickler.android.format.LineParser
import app.stickler.android.format.Marker
import app.stickler.android.format.Note
import app.stickler.android.format.Obj
import app.stickler.android.format.Span
import app.stickler.android.format.bool
import app.stickler.android.format.json
import app.stickler.android.format.parseDate
import app.stickler.android.format.stampDisplay
import app.stickler.android.format.str
import app.stickler.android.format.with
import kotlinx.serialization.json.JsonObject
import java.time.Instant
import java.util.UUID

/**
 * Smart checklists (specs/features/smart-checklists.md): consecutive checklist lines form a group, and checked items move
 * to a Done section at its end. A port of the Mac's `SmartChecklists` (SmartChecklists.swift: `Work`, `normalized`,
 * `dissolved`), with its names, on the editor's text: lines move whole, with their styles, formatting and objects. A
 * Done section's header is a line holding one U+FFFC with a `done` check; a copy of an unchecked item is a checklist
 * line holding one U+FFFC with a `copy` check (its item's `id` and `text`); an item with a copy has that `id` in its
 * line's style.
 * shortcut: in Kotlin, as the Mac's is in Swift; it moves into the core with the editing rules (rust-core step 8).
 */
object SmartChecklists {
    /** One line of the text, as smart checklists see it. */
    class Line(val range: Span, val indent: Int, val isCheckbox: Boolean, val isHeader: Boolean, val copyID: String?, val inCode: Boolean, val isBlank: Boolean)

    /** A run of checklist lines: lines `first until end`, the shallowest at `base`. */
    class Group(val first: Int, val end: Int, val base: Int)

    private fun indentOf(s: CharSequence, a: Int, b: Int): Int { var i = a; while (i < b && s[i] == '\t') i++; return i - a }
    private fun contentEnd(s: CharSequence, a: Int, b: Int) = if (b > a && s[b - 1] == '\n') b - 1 else b

    /** The check object (a Done header or a copy) on the character at `at`, if any. */
    private fun check(s: Spanned, at: Int): JsonObject? =
        (s.getSpans(at, at + 1, ObjectSpan::class.java).firstOrNull { s.getSpanStart(it) == at }?.obj as? Obj.Check)?.json

    /** What a line from `a` to `b` is: its style, and the check alone on it. */
    private fun describe(s: Spanned, a: Int, b: Int): Triple<JsonObject?, Int, JsonObject?> {
        val indent = indentOf(s, a, b)
        val end = contentEnd(s, a, b)
        return Triple(NoteContent.style(s, a)?.json, indent, if (end - (a + indent) == 1) check(s, a + indent) else null)
    }

    fun lines(s: Spanned, code: List<Span>): List<Line> {
        val out = ArrayList<Line>()
        for (start in Note.lineStarts(s)) {
            val end = NoteContent.lineEnd(s, start)
            if (end == start) continue
            val (style, indent, one) = describe(s, start, end)
            val box = style?.str("style") == "checklist"
            val header = !box && one?.str("kind") == "done"
            val copy = if (box) one?.takeIf { it.str("kind") == "copy" }?.str("id") else null
            val blank = !box && !header && s.subSequence(start + indent, contentEnd(s, start, end)).isBlank()
            out += Line(Span(start, end - start), indent, box, header, copy, code.any { start >= it.location && start < it.end }, blank)
        }
        return out
    }

    /**
     * The checklist groups: each starts at a checklist line or a Done header, and takes in the checklist lines and
     * headers after it that are indented at least as deep, and the lines nested deeper under them. A blank line, or any
     * other line as shallow, ends it.
     */
    fun groups(lines: List<Line>): List<Group> {
        val groups = ArrayList<Group>()
        var i = 0
        while (i < lines.size) {
            val first = lines[i]
            if (first.inCode || !(first.isCheckbox || first.isHeader)) { i++; continue }
            val base = first.indent
            var j = i + 1
            while (j < lines.size) {
                val line = lines[j]
                if (line.inCode || line.isBlank) break
                if (line.isCheckbox || line.isHeader) { if (line.indent < base) break } else if (line.indent <= base) break
                j++
            }
            groups += Group(i, j, base)
            i = j
        }
        return groups
    }

    fun newID() = UUID.randomUUID().toString().take(8).lowercase()

    /** One line of a group (its own text, with its spans) and the lines nested under it. */
    class Node(var line: SpannableStringBuilder) {
        val children = ArrayList<Node>()
        private val described get() = describe(line, 0, line.length)
        val indent get() = indentOf(line, 0, line.length)
        val style get() = described.first
        val isCheckbox get() = style?.str("style") == "checklist"
        val isChecked get() = isCheckbox && style?.bool("checked") == true
        val copy get() = if (isCheckbox) described.third?.takeIf { it.str("kind") == "copy" } else null
        val copyID get() = copy?.str("id")
        val isCopy get() = copy != null
        val isHeader get() = !isCheckbox && described.third?.str("kind") == "done"
        var itemID: String?
            get() = style?.str("id")
            set(value) {
                val st = style ?: return
                NoteContent.setStyle(line, 0, if (value == null) JsonObject(st - "id") else st.with("id" to json(value)))
            }
        val all: List<Node> get() = listOf(this) + children.flatMap { it.all }

        fun setChecked(checked: Boolean) {
            val st = style ?: return
            if (isCheckbox && isChecked != checked) NoteContent.setStyle(line, 0, st.with("checked" to json(checked)))
        }

        /** Moves the line and everything under it so the line is `to` deep. */
        fun reindent(to: Int) {
            val delta = to - indent
            if (delta != 0) for (node in all) node.setIndent(node.indent + delta)
        }

        private fun setIndent(indent: Int) {
            val old = this.indent
            val new = indent.coerceIn(0, LineParser.MAX_INDENT)
            if (new != old) line.replace(0, old, "\t".repeat(new))
        }
    }

    fun forest(lines: List<SpannableStringBuilder>): MutableList<Node> {
        val roots = ArrayList<Node>()
        val stack = ArrayList<Node>()
        for (line in lines) {
            val node = Node(line)
            while (stack.isNotEmpty() && stack.last().indent >= node.indent) stack.removeAt(stack.size - 1)
            if (stack.isNotEmpty()) stack.last().children += node else roots += node
            stack += node
        }
        return roots
    }

    /** An item's text as a copy shows it: its characters, with chips, tags and date stamps written out. */
    fun copyText(item: Node): String {
        val l = item.line
        val out = StringBuilder()
        for (i in item.indent until contentEnd(l, 0, l.length)) {
            if (l[i] != '￼') { out.append(l[i]); continue }
            val o = l.getSpans(i, i + 1, ObjectSpan::class.java).firstOrNull()?.obj
            out.append(when (o) {
                is Obj.Link -> o.json.str("title")?.ifEmpty { null } ?: o.json.str("url") ?: ""
                is Obj.Tag -> "#" + (o.json.str("name") ?: "")
                is Obj.Stamp -> stampDisplay(parseDate(o.json.str("date")) ?: Instant.EPOCH, o.json.str("kind") ?: "now")
                else -> ""
            })
        }
        return out.toString()
    }

    /** A copy line of `item`, `indent` deep. */
    fun copyLine(item: Node, id: String, indent: Int): SpannableStringBuilder {
        val s = SpannableStringBuilder("\t".repeat(indent) + "￼\n")
        val copy = JsonObject(mapOf("kind" to json("copy"), "id" to json(id), "text" to json(copyText(item))))
        s.setSpan(ObjectSpan(Obj.Check(copy)), indent, indent + 1, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
        NoteContent.setStyle(s, 0, NoteContent.styleFor(Marker.UNCHECKED))
        return s
    }

    /** A copy made into an item of its own again, with the text it last showed. */
    fun itemLine(fromCopy: Node, checked: Boolean): SpannableStringBuilder {
        val s = SpannableStringBuilder("\t".repeat(fromCopy.indent) + (fromCopy.copy?.str("text") ?: "") + "\n")
        NoteContent.setStyle(s, 0, NoteContent.styleFor(if (checked) Marker.CHECKED else Marker.UNCHECKED))
        return s
    }

    /** A Done section's header, `indent` deep, collapsed to begin with. */
    fun headerLine(indent: Int): SpannableStringBuilder {
        val s = SpannableStringBuilder("\t".repeat(indent) + "￼\n")
        s.setSpan(ObjectSpan(Obj.Check(JsonObject(mapOf("kind" to json("done"))))), indent, indent + 1, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
        s.setSpan(PlaceMark("collapsed", JsonObject(emptyMap())), 0, 0, Spanned.SPAN_MARK_MARK)
        return s
    }

    /** One group being put in order: its unchecked items (`active`) and its Done section (`done`). */
    class Work(lines: List<SpannableStringBuilder>, base: Int) {
        var active: MutableList<Node>
        var done: MutableList<Node>
        val header: SpannableStringBuilder?
        val base: Int

        init {
            val activeLines = ArrayList<SpannableStringBuilder>()
            val doneLines = ArrayList<SpannableStringBuilder>()
            var header: SpannableStringBuilder? = null
            for (line in lines) {
                when {
                    // Two Done sections in one group (two groups that have met) become one.
                    Node(line).isHeader -> if (header == null) header = line
                    header == null -> activeLines += line
                    else -> doneLines += line
                }
            }
            this.header = header
            this.base = activeLines.firstOrNull()?.let { Node(it).indent } ?: header?.let { Node(it).indent } ?: base
            active = forest(activeLines)
            done = forest(doneLines)
        }

        fun activeItem(id: String) = active.flatMap { it.all }.firstOrNull { it.itemID == id && !it.isCopy }

        fun append(node: Node, under: Node?, inDone: Boolean) {
            node.reindent(under?.let { it.indent + 1 } ?: base)
            when { under != null -> under.children += node; inDone -> done += node; else -> active += node }
        }

        fun run(checkingCopies: Set<String>) {
            // A copy anywhere but a Done section is just an item.
            for (node in active.flatMap { it.all }) if (node.isCopy) node.line = itemLine(node, false)
            for (id in checkingCopies) checkCopy(id)
            bringOutUnchecked(done, emptyList())
            // A copy whose item has gone becomes a checked item of its own.
            for (node in done.flatMap { it.all }) if (node.isCopy && activeItem(node.copyID!!) == null) node.line = itemLine(node, true)
            putAwayChecked(active, emptyList())
            mergeCopies(done)
            dropEmptyCopies(done)
            for (node in done) node.reindent(base)
            // Items keep an id only while they have a copy.
            val copied = done.flatMap { it.all }.mapNotNull { it.copyID }.toSet()
            for (node in active.flatMap { it.all }) if (node.itemID?.let { it !in copied } == true) node.itemID = null
            for (node in done.flatMap { it.all }) if (!node.isCopy && node.itemID != null) node.itemID = null
            // Copies show their items as they are now.
            for (node in done.flatMap { it.all }) {
                val copy = node.copy ?: continue
                val item = activeItem(copy.str("id")!!) ?: continue
                val text = copyText(item)
                if (copy.str("text") != text) {
                    val span = node.line.getSpans(0, node.line.length, ObjectSpan::class.java).firstOrNull { (it.obj as? Obj.Check)?.json === copy } ?: continue
                    span.obj = Obj.Check(copy.with("text" to json(text)))
                }
            }
        }

        /** Checking a copy checks its item, which moves to where the copy was, bringing what's still under it along. */
        private fun checkCopy(id: String) {
            val copy = done.flatMap { it.all }.firstOrNull { it.copyID == id } ?: return
            val item = activeItem(id) ?: return
            remove(item, active)
            for (node in item.all) if (node.isCheckbox) node.setChecked(true)
            item.itemID = null
            item.reindent(copy.indent)
            copy.line = item.line
            copy.children += item.children
        }

        /**
         * Unchecked items in the Done section go back to the end of the group, or under the item they were nested in. A
         * checked item an unchecked one was nested in is unchecked too, and goes back with it, leaving a copy for what's
         * still checked under it.
         */
        private fun bringOutUnchecked(list: MutableList<Node>, path: List<Node>) {
            var k = 0
            while (k < list.size) {
                val node = list[k]
                if (node.isCheckbox && !node.isChecked && !node.isCopy) {
                    list.removeAt(k)
                    append(node, activeCounterpart(path), inDone = false)
                } else {
                    if (node.isCheckbox) bringOutUnchecked(node.children, path + node)
                    k++
                }
            }
        }

        private fun activeCounterpart(path: List<Node>): Node? {
            var current: Node? = null
            for (node in path) {
                node.copyID?.let { id -> activeItem(id) }?.let { current = it; continue }
                if (node.isCopy) node.line = itemLine(node, true)
                val item = Node(SpannableStringBuilder(node.line))
                item.setChecked(false)
                val id = newID()
                item.itemID = id
                append(item, current, inDone = false)
                node.line = copyLine(item, id, node.indent)
                current = item
            }
            return current
        }

        /** Checked items whose items are all checked go to the end of the Done section, under copies of the unchecked
         * items they're nested in. */
        private fun putAwayChecked(list: MutableList<Node>, path: List<Node>) {
            var k = 0
            while (k < list.size) {
                val node = list[k]
                if (!node.isCheckbox) { k++; continue }
                if (node.isChecked && node.all.all { !it.isCheckbox || it.isChecked }) {
                    list.removeAt(k)
                    putAway(node, path)
                } else {
                    putAwayChecked(node.children, path + node)
                    k++
                }
            }
        }

        private fun putAway(node: Node, path: List<Node>) {
            var parent: Node? = null
            for (item in path) {
                val id = item.itemID ?: newID()
                item.itemID = id
                val siblings = parent?.children ?: done
                val existing = siblings.firstOrNull { it.copyID == id }
                parent = existing ?: Node(copyLine(item, id, parent?.let { it.indent + 1 } ?: base)).also { append(it, parent, inDone = true) }
            }
            // An item with a copy already takes over what's under the copy.
            node.itemID?.let { id ->
                done.flatMap { it.all }.firstOrNull { it.copyID == id }?.let { copy ->
                    remove(copy, done)
                    for (child in copy.children) child.reindent(node.indent + 1)
                    node.children.addAll(0, copy.children)
                }
                node.itemID = null
            }
            append(node, parent, inDone = true)
        }

        fun assemble(): SpannableStringBuilder {
            val out = SpannableStringBuilder()
            for (node in active.flatMap { it.all }) out.append(node.line)
            if (done.isEmpty()) return out
            val headerNode = Node(header ?: headerLine(base))
            headerNode.reindent(base)
            out.append(headerNode.line)
            for (node in done.flatMap { it.all }) out.append(node.line)
            return out
        }

        companion object {
            fun remove(node: Node, list: MutableList<Node>): Boolean {
                if (list.removeAll { it === node }) return true
                return list.any { remove(node, it.children) }
            }

            fun mergeCopies(list: MutableList<Node>) {
                val kept = ArrayList<Node>()
                val byID = HashMap<String, Node>()
                for (node in list) {
                    val id = node.copyID
                    val first = id?.let { byID[it] }
                    if (first != null) {
                        for (child in node.children) child.reindent(first.indent + 1)
                        first.children += node.children
                    } else {
                        if (id != null) byID[id] = node
                        kept += node
                    }
                }
                list.clear(); list += kept
                for (node in list) mergeCopies(node.children)
            }

            fun dropEmptyCopies(list: MutableList<Node>) {
                for (node in list) dropEmptyCopies(node.children)
                list.removeAll { it.isCopy && it.children.isEmpty() }
            }
        }
    }

    /** The spans that are the note's data, moved with their lines. */
    private val kinds = listOf(LineStyleMark::class.java, ObjectSpan::class.java, PlaceMark::class.java, BoldMark::class.java,
        ItalicMark::class.java, StrikeMark::class.java, HighlightMark::class.java)

    /** Whether `rebuilt` is what's at `range` of `e` already: its text, its lines' styles and its objects. */
    private fun same(e: Spanned, range: Span, rebuilt: Spanned): Boolean {
        if (e.subSequence(range.location, range.end).toString() != rebuilt.toString()) return false
        for (start in Note.lineStarts(rebuilt)) {
            if (NoteContent.style(rebuilt, start)?.json != NoteContent.style(e, range.location + start)?.json) return false
        }
        for (i in rebuilt.indices) if (rebuilt[i] == '￼') {
            val a = rebuilt.getSpans(i, i + 1, ObjectSpan::class.java).firstOrNull()?.obj?.json
            val b = e.getSpans(range.location + i, range.location + i + 1, ObjectSpan::class.java).firstOrNull()?.obj?.json
            if (a != b) return false
        }
        return true
    }

    /** `range` of `e` replaced by `rebuilt`, the note's spans in it going with the old text. Only the text that differs
     * is replaced: the caret, and the keyboard's word in progress, anywhere else in the group stay where they are
     * (replaced text takes them to its start, the group's first item). */
    private fun put(e: Editable, range: Span, rebuilt: SpannableStringBuilder) {
        for (kind in kinds) for (span in e.getSpans(range.location, range.end, kind)) {
            if (e.getSpanStart(span) >= range.location && e.getSpanEnd(span) <= range.end) e.removeSpan(span)
        }
        val old = e.subSequence(range.location, range.end).toString()
        val new = rebuilt.toString()
        val prefix = old.commonPrefixWith(new).length
        var suffix = 0
        while (suffix < minOf(old.length, new.length) - prefix && old[old.length - 1 - suffix] == new[new.length - 1 - suffix]) suffix++
        e.replace(range.location + prefix, range.end - suffix, new, prefix, new.length - suffix)
        for (kind in kinds) for (span in rebuilt.getSpans(0, rebuilt.length, kind)) {
            e.setSpan(span, range.location + rebuilt.getSpanStart(span), range.location + rebuilt.getSpanEnd(span), rebuilt.getSpanFlags(span))
        }
    }

    /** Each line of a group, with a line break at its end. */
    private fun groupLines(e: Spanned, found: List<Line>, g: Group) = (g.first until g.end).map { i ->
        SpannableStringBuilder(e, found[i].range.location, found[i].range.end).also { if (it.isEmpty() || it[it.length - 1] != '\n') it.append("\n") }
    }

    /**
     * Puts every checklist group in `e` in order (see [Work]); `checkingCopies` are copies whose checkboxes were just
     * checked. Returns whether anything changed.
     */
    fun normalized(e: Editable, code: List<Span>, checkingCopies: Set<String> = emptySet()): Boolean {
        val found = lines(e, code)
        val groups = groups(found)
        if (groups.isEmpty()) return false
        // An item's id is only ever on one line: copies made from a copy of the text get new ones.
        val seen = HashSet<String>()
        for (line in found) if (line.isCheckbox && line.copyID == null) {
            val st = NoteContent.style(e, line.range.location)?.json ?: continue
            val id = st.str("id") ?: continue
            if (!seen.add(id)) NoteContent.setStyle(e, line.range.location, JsonObject(st - "id"))
        }
        var changed = false
        for (g in groups.reversed()) {
            val range = Span(found[g.first].range.location, found[g.end - 1].range.end - found[g.first].range.location)
            val hadNewline = e[range.end - 1] == '\n'
            val work = Work(groupLines(e, found, g), g.base)
            work.run(checkingCopies)
            val rebuilt = work.assemble()
            // At the very end of the note, a Done section keeps a line after it to type on.
            if (!hadNewline && work.done.isEmpty() && rebuilt.isNotEmpty()) rebuilt.delete(rebuilt.length - 1, rebuilt.length)
            if (same(e, range, rebuilt)) continue
            put(e, range, rebuilt)
            changed = true
        }
        return changed
    }

    /** `e` with every Done section taken apart again, as with smart checklists off: checked items go back under the
     * items their copies stood for, or to the end of their group. Returns whether anything changed. */
    fun dissolved(e: Editable, code: List<Span>): Boolean {
        val found = lines(e, code)
        val groups = groups(found).filter { g -> (g.first until g.end).any { found[it].isHeader } }
        for (g in groups.reversed()) {
            val range = Span(found[g.first].range.location, found[g.end - 1].range.end - found[g.first].range.location)
            val hadNewline = e[range.end - 1] == '\n'
            val work = Work(groupLines(e, found, g), g.base)
            fun mergeBack(node: Node, parent: Node?) {
                val item = node.copyID?.let { work.activeItem(it) }
                if (item != null) {
                    for (child in node.children) mergeBack(child, item)
                } else {
                    if (node.isCopy) node.line = itemLine(node, true)
                    val children = node.children.toList()
                    node.children.clear()
                    work.append(node, parent, inDone = false)
                    for (child in children) mergeBack(child, node)
                }
            }
            for (node in work.done.toList()) mergeBack(node, null)
            work.done = ArrayList()
            for (node in work.active.flatMap { it.all }) node.itemID = null
            val rebuilt = work.assemble()
            if (!hadNewline && rebuilt.isNotEmpty()) rebuilt.delete(rebuilt.length - 1, rebuilt.length)
            put(e, range, rebuilt)
        }
        return groups.isNotEmpty()
    }
}
