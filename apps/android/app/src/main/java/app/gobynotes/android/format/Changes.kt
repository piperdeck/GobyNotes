package app.gobynotes.android.format

/**
 * Where an offset in `old` is in `new`, after a change made elsewhere: it stays after the character it followed
 * (specs/apps/android.md, "Sync"). Only the part between the texts' common start and end changed; an offset inside
 * it goes to the change's start.
 */
fun keptOffset(old: String, new: String, offset: Int): Int {
    val (prefix, suffix) = commonEnds(old, new)
    return when {
        offset <= prefix -> offset
        offset >= old.length - suffix -> offset + new.length - old.length
        else -> prefix
    }.coerceIn(0, new.length)
}

/**
 * Text typed in an open note while a change from elsewhere was on its way: `saved` is the note as last saved, `typed`
 * the editor's text since, and `incoming` the note from elsewhere. Gives the typing as a replacement of `incoming`'s
 * range `start until end` with `text`, where `keptOffset` puts it, or null when there's nothing to carry over.
 */
data class Retype(val start: Int, val end: Int, val text: String)

fun retype(saved: String, typed: String, incoming: String): Retype? {
    val (prefix, suffix) = commonEnds(saved, typed)
    val text = typed.substring(prefix, typed.length - suffix)
    // An object's character stands for a span the text alone can't carry.
    if (text.contains('￼') || (text.isEmpty() && prefix == saved.length - suffix)) return null
    val start = keptOffset(saved, incoming, prefix)
    val end = keptOffset(saved, incoming, saved.length - suffix).coerceAtLeast(start)
    return Retype(start, end, text)
}

/** Where an offset is after `start until start + before` was replaced by `count` characters (as `keptOffset`). */
fun shiftedOffset(offset: Int, start: Int, before: Int, count: Int): Int = when {
    offset <= start -> offset
    offset >= start + before -> offset + count - before
    else -> start
}

/** How many characters `old` and `new` share at their start, and at their end past those: what's between is what changed.
 * Never half a surrogate pair. */
fun commonEnds(old: String, new: String): Pair<Int, Int> {
    val room = minOf(old.length, new.length)
    var a = 0
    while (a < room && old[a] == new[a]) a++
    var z = 0
    while (z < room - a && old[old.length - 1 - z] == new[new.length - 1 - z]) z++
    if (a > 0 && old[a - 1].isHighSurrogate()) a--
    if (z > 0 && old[old.length - z].isLowSurrogate()) z--
    return a to z
}
