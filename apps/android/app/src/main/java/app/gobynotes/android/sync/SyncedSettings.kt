package app.gobynotes.android.sync

import app.gobynotes.android.AppSettings
import app.gobynotes.android.format.Note
import app.gobynotes.android.format.StampFormat
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.doubleOrNull

/** Android's settings as the synced settings' keys (format/Settings.md). Android has only some of them. */
object SyncedSettings {
    private val stampNames = mapOf(
        StampFormat.ISO to "iso", StampFormat.ISO_WEEKDAY to "isoWeekday", StampFormat.RFC3339 to "rfc3339",
        StampFormat.SHORT to "short", StampFormat.MEDIUM to "medium", StampFormat.LONG to "long",
    )

    fun json(s: AppSettings) = JsonObject(mapOf(
        "defaultColor" to JsonPrimitive(s.defaultColor),
        "defaultFont" to JsonPrimitive(s.defaultFont),
        "defaultFontSize" to JsonPrimitive(s.defaultFontSize),
        "autoPairs" to JsonPrimitive(s.autoPairs),
        "spellChecking" to JsonPrimitive(s.spellCheck),
        "stickyHeadings" to JsonPrimitive(s.stickyHeadings),
        "autoChecklistWidgets" to JsonPrimitive(s.autoChecklistWidgets),
        "stampFormat" to JsonPrimitive(stampNames.getValue(s.stampFormat)),
        "widgetAliases" to JsonObject(s.widgetAliases.filterValues { it.isNotBlank() }.mapValues { JsonPrimitive(it.value) }),
    ))

    /** The account's settings applied: a key that's missing, or holds a value Android doesn't understand, is its default. */
    fun apply(account: JsonObject): AppSettings {
        val d = AppSettings()
        fun string(k: String) = (account[k] as? JsonPrimitive)?.takeIf { it.isString }?.content
        fun bool(k: String) = (account[k] as? JsonPrimitive)?.takeIf { !it.isString }?.booleanOrNull
        return AppSettings(
            defaultColor = string("defaultColor")?.takeIf { it in Note.NOTE_COLORS } ?: d.defaultColor,
            defaultFont = string("defaultFont")?.takeIf { it in Note.FONTS } ?: d.defaultFont,
            defaultFontSize = (account["defaultFontSize"] as? JsonPrimitive)?.takeIf { !it.isString }?.doubleOrNull?.takeIf { it > 0 } ?: d.defaultFontSize,
            autoPairs = bool("autoPairs") ?: d.autoPairs,
            spellCheck = bool("spellChecking") ?: d.spellCheck,
            stickyHeadings = bool("stickyHeadings") ?: d.stickyHeadings,
            autoChecklistWidgets = bool("autoChecklistWidgets") ?: d.autoChecklistWidgets,
            stampFormat = string("stampFormat")?.let { n -> stampNames.entries.firstOrNull { it.value == n }?.key } ?: d.stampFormat,
            widgetAliases = (account["widgetAliases"] as? JsonObject)?.mapNotNull { (k, v) ->
                (v as? JsonPrimitive)?.takeIf { it.isString }?.let { k to it.content }
            }?.toMap() ?: d.widgetAliases,
        )
    }

    /** What changed, to send: only the keys the person changed (format/Settings.md, "Write only what changed"). */
    fun changes(old: AppSettings, new: AppSettings): JsonObject {
        val (a, b) = json(old) to json(new)
        return JsonObject(b.filter { (k, v) -> a[k] != v })
    }
}
