package app.gobynotes.android.format

import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle
import java.util.Locale

/** How a stamp is written for other apps, between square brackets, as on the Mac (DateStamp.swift). */
enum class StampFormat(val title: String) {
    ISO("ISO 8601"), ISO_WEEKDAY("ISO 8601 with weekday"), RFC3339("ISO 8601 with seconds and time zone"),
    SHORT("System, short"), MEDIUM("System, medium"), LONG("System, long");

    fun string(date: Instant, kind: String, zone: ZoneId = ZoneId.systemDefault()): String {
        val time = kind == "now"
        val f = when (this) {
            ISO -> DateTimeFormatter.ofPattern(if (time) "yyyy-MM-dd HH:mm" else "yyyy-MM-dd", Locale.ROOT)
            ISO_WEEKDAY -> DateTimeFormatter.ofPattern(if (time) "yyyy-MM-dd EEE HH:mm" else "yyyy-MM-dd EEE", Locale.US)
            RFC3339 -> DateTimeFormatter.ofPattern(if (time) "yyyy-MM-dd'T'HH:mm:ssXXX" else "yyyy-MM-dd", Locale.ROOT)
            else -> {
                val style = when (this) { SHORT -> FormatStyle.SHORT; MEDIUM -> FormatStyle.MEDIUM; else -> FormatStyle.LONG }
                if (time) DateTimeFormatter.ofLocalizedDateTime(style, FormatStyle.SHORT) else DateTimeFormatter.ofLocalizedDate(style)
            }
        }
        return f.withZone(zone).format(date).replace('\u202F', ' ').replace('\u00A0', ' ')
    }
}
