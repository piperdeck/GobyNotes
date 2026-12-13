package app.stickler.android.format

/**
 * Where an offset in `old` is in `new`, after a change made elsewhere: it stays after the character it followed
 * (specs/apps/android.md, "Sync"). Only the part between the texts' common start and end changed; an offset inside
 * it goes to the change's start.
 */
fun keptOffset(old: String, new: String, offset: Int): Int {
    val prefix = old.commonPrefixWith(new).length
    val suffix = minOf(old.length, new.length).minus(prefix).coerceAtLeast(0).let { room ->
        var n = 0
        while (n < room && old[old.length - 1 - n] == new[new.length - 1 - n]) n++
        n
    }
    return when {
        offset <= prefix -> offset
        offset >= old.length - suffix -> offset + new.length - old.length
        else -> prefix
    }.coerceIn(0, new.length)
}
