package app.gobynotes.android.format

// What's in the list of widgets: their names and what each does, for the list above the keyboard (which the core
// fills, `NoteEditor.completion`) and for Settings' aliases.

/** What can be made by typing `:name`: a widget, a table, or a date stamp. */
data class Macro(val name: String, val summary: String) {
    companion object {
        /** A table comes before a table of contents, so `:t` still offers it first. */
        val all = listOf(
            Macro("sum", "Adds up the numbers"), Macro("count", "Counts words, lines, sentences…"),
            Macro("math", "Works out sums like 3 + 4 ="), Macro("end", "Stops other widgets looking further"),
            Macro("hr", "A horizontal rule"), Macro("paste", "Writes out what you copy"),
            Macro("numlist", "An item in a numbered list"), Macro("table", "A grid of cells, like a small spreadsheet"),
            Macro("toc", "A table of contents of the headings"), Macro("checklist", "A checklist, with what's done kept apart"),
            Macro("now", "A date and time stamp"), Macro("today", "A date stamp"),
        )

        /**
         * Aliases typed in Settings (several names per macro, separated by commas or spaces),
         * cleaned up as the Mac does: lowercase letters only, never a macro's own name, each claimed once.
         */
        fun aliases(text: Map<String, String>): Map<String, List<String>> {
            val taken = all.map { it.name }.toMutableSet()
            val out = LinkedHashMap<String, MutableList<String>>()
            for (macro in all) {
                val words = (text[macro.name] ?: "").lowercase().split(Regex("[,\\s]+"))
                    .map { it.trimStart(':') }.filter { w -> w.isNotEmpty() && w.all { it.isLetter() } }
                for (w in words) if (taken.add(w)) out.getOrPut(macro.name) { ArrayList() } += w
            }
            return out
        }
    }
}
