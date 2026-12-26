package app.gobynotes.android.format

import kotlinx.serialization.json.JsonObject
import uniffi.goby_core.NumberFormat

object NumberedLists {
    /** The default format of each of the first three levels of indentation; deeper levels take turns with them. */
    val levelDefaults = listOf("numbers", "lowerLetters", "lowerRoman")

    /** [levelDefaults] as the core's formats. */
    val coreDefaults = levelDefaults.map { NumberFormat(it, "period", true, null) }

    /** A `format` object (a numbered item's own look) as the core's. */
    fun coreFormat(f: JsonObject) = NumberFormat(f.str("style") ?: "numbers", f.str("punctuation") ?: "period",
        f.bool("background") ?: true, f.int("backgroundColor"))
}
