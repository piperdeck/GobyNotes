package app.gobynotes.android

import android.content.Context
import androidx.datastore.preferences.core.Preferences
import androidx.datastore.preferences.core.booleanPreferencesKey
import androidx.datastore.preferences.core.doublePreferencesKey
import androidx.datastore.preferences.core.edit
import androidx.datastore.preferences.core.stringPreferencesKey
import androidx.datastore.preferences.preferencesDataStore
import app.gobynotes.android.format.Note
import app.gobynotes.android.format.StampFormat
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.map
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive

/** The app's settings, with the Mac's defaults (Settings.swift). */
data class AppSettings(
    val defaultColor: String = "yellow",
    val defaultFont: String = "sans",
    val defaultFontSize: Double = Note.DEFAULT_FONT_SIZE,
    val autoPairs: Boolean = true,
    val spellCheck: Boolean = true,
    /** Headings stick to the top of a note as it scrolls, while their section shows. */
    val stickyHeadings: Boolean = true,
    val stampFormat: StampFormat = StampFormat.ISO,
    /** Other names for each widget, as typed in Settings, by the name they stand for. */
    val widgetAliases: Map<String, String> = emptyMap(),
    /** Giving lines the checklist style, or pasting them, makes a checklist widget (features/checklist-widget.md). */
    val autoChecklistWidgets: Boolean = true,
)

private val Context.dataStore by preferencesDataStore("settings")

object Prefs {
    private val color = stringPreferencesKey("defaultColor")
    private val font = stringPreferencesKey("defaultFont")
    private val size = doublePreferencesKey("defaultFontSize")
    private val autoPairs = booleanPreferencesKey("autoPairs")
    private val spellCheck = booleanPreferencesKey("spellCheck")
    private val stickyHeadings = booleanPreferencesKey("stickyHeadings")
    private val stampFormat = stringPreferencesKey("stampFormat")
    private val widgetAliases = stringPreferencesKey("widgetAliases")
    private val autoChecklistWidgets = booleanPreferencesKey("autoChecklistWidgets")

    private fun aliases(text: String?): Map<String, String> = text?.let {
        runCatching { Json.parseToJsonElement(it).jsonObject.mapValues { (_, v) -> v.jsonPrimitive.content } }.getOrNull()
    } ?: emptyMap()

    fun settings(context: Context): Flow<AppSettings> = context.dataStore.data.map { p: Preferences ->
        val d = AppSettings()
        AppSettings(
            defaultColor = p[color]?.takeIf { it in Note.NOTE_COLORS } ?: d.defaultColor,
            defaultFont = p[font]?.takeIf { it in Note.FONTS } ?: d.defaultFont,
            defaultFontSize = p[size]?.takeIf { it > 0 } ?: d.defaultFontSize,
            autoPairs = p[autoPairs] ?: d.autoPairs,
            spellCheck = p[spellCheck] ?: d.spellCheck,
            stickyHeadings = p[stickyHeadings] ?: d.stickyHeadings,
            stampFormat = p[stampFormat]?.let { runCatching { StampFormat.valueOf(it) }.getOrNull() } ?: d.stampFormat,
            widgetAliases = aliases(p[widgetAliases]),
            autoChecklistWidgets = p[autoChecklistWidgets] ?: d.autoChecklistWidgets,
        )
    }

    /** Changes the settings; returns them before and after. */
    suspend fun update(context: Context, change: (AppSettings) -> AppSettings): Pair<AppSettings, AppSettings> {
        var before = AppSettings()
        var after = AppSettings()
        context.dataStore.edit { p ->
            val d = AppSettings()
            val now = AppSettings(
                p[color] ?: d.defaultColor, p[font] ?: d.defaultFont, p[size] ?: d.defaultFontSize,
                p[autoPairs] ?: d.autoPairs, p[spellCheck] ?: d.spellCheck, p[stickyHeadings] ?: d.stickyHeadings,
                p[stampFormat]?.let { runCatching { StampFormat.valueOf(it) }.getOrNull() } ?: d.stampFormat,
                aliases(p[widgetAliases]), autoChecklistWidgets = p[autoChecklistWidgets] ?: d.autoChecklistWidgets,
            )
            val new = change(now)
            before = now
            after = new
            p[color] = new.defaultColor
            p[font] = new.defaultFont
            p[size] = new.defaultFontSize
            p[autoPairs] = new.autoPairs
            p[spellCheck] = new.spellCheck
            p[stickyHeadings] = new.stickyHeadings
            p[stampFormat] = new.stampFormat.name
            p[autoChecklistWidgets] = new.autoChecklistWidgets
            p[widgetAliases] = JsonObject(new.widgetAliases.filterValues { it.isNotBlank() }.mapValues { JsonPrimitive(it.value) }).toString()
        }
        return before to after
    }
}
