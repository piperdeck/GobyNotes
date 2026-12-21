package app.gobynotes.android.format

import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle

// What a note shows. Titles, previews, tags and search are the Rust core's (`Library.summary` and `search`); these are
// what Android decides itself.

/** What a stamp's chip shows, in the device's locale. */
fun stampDisplay(date: Instant, kind: String, zone: ZoneId = ZoneId.systemDefault()): String =
    (if (kind == "now") DateTimeFormatter.ofLocalizedDateTime(FormatStyle.MEDIUM, FormatStyle.SHORT) else DateTimeFormatter.ofLocalizedDate(FormatStyle.MEDIUM))
        .withZone(zone).format(date)

/** The title the user gave the note; a note has none until then. */
val Note.title: String get() = customTitle.trim()
