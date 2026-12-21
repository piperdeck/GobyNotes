package app.gobynotes.android.ui

import androidx.compose.ui.graphics.Color

/**
 * Android's own colors for the stored color names: tonal note backgrounds in the spirit of
 * Android's notes apps, with light and dark values, and highlights that stay recognizably
 * yellow, green, blue, pink and purple in both modes. Not the Mac's RGB values.
 */
object Palette {
    private val notes = mapOf(
        "yellow" to (0xFFFFF3C4 to 0xFF4A4118),
        "coral" to (0xFFFFDAD3 to 0xFF5B2D26),
        "peach" to (0xFFFFE3C8 to 0xFF56391F),
        "mint" to (0xFFD0F4E4 to 0xFF1F4A3B),
        "sage" to (0xFFDEEBD0 to 0xFF35452C),
        "fog" to (0xFFE2E7ED to 0xFF3B4149),
        "storm" to (0xFFCCD8EA to 0xFF2D3C53),
        "dusk" to (0xFFE4D9F3 to 0xFF42365B),
        "blossom" to (0xFFFBDAEA to 0xFF5A2F46),
        "clay" to (0xFFEDDDD0 to 0xFF4C3B2F),
        "chalk" to (0xFFF5F3EF to 0xFF3A3936),
    )

    private val highlights = mapOf(
        "yellow" to (0xFFFFE87A to 0xFF7A6800),
        "green" to (0xFFB8F0B2 to 0xFF2F6B35),
        "blue" to (0xFFB8DAFF to 0xFF235089),
        "pink" to (0xFFFFC4DF to 0xFF7E3058),
        "purple" to (0xFFDDCAFF to 0xFF56428F),
    )

    fun note(name: String, dark: Boolean): Color = Color((notes[name] ?: notes.getValue("yellow")).let { if (dark) it.second else it.first })

    fun highlight(name: String, dark: Boolean): Int = ((highlights[name] ?: highlights.getValue("yellow")).let { if (dark) it.second else it.first }).toInt()

    fun onNote(dark: Boolean) = if (dark) Color(0xFFECE6DA) else Color(0xFF1F1C14)
}
