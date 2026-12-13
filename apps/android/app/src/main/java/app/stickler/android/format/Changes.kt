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

/**
 * Text typed in an open note while a change from elsewhere was on its way: `saved` is the note as last saved, `typed`
 * the editor's text since, and `incoming` the note from elsewhere. Gives the typing as a replacement of `incoming`'s
 * range `start until end` with `text`, where `keptOffset` puts it, or null when there's nothing to carry over.
 */
data class Retype(val start: Int, val end: Int, val text: String)

fun retype(saved: String, typed: String, incoming: String): Retype? {
    val prefix = saved.commonPrefixWith(typed).length
    var suffix = 0
    while (suffix < minOf(saved.length, typed.length) - prefix && saved[saved.length - 1 - suffix] == typed[typed.length - 1 - suffix]) suffix++
    val text = typed.substring(prefix, typed.length - suffix)
    // An object's character stands for a span the text alone can't carry.
    if (text.contains('￼') || (text.isEmpty() && prefix == saved.length - suffix)) return null
    val start = keptOffset(saved, incoming, prefix)
    val end = keptOffset(saved, incoming, saved.length - suffix).coerceAtLeast(start)
    return Retype(start, end, text)
}

/**
 * Offsets between a note's text as the editor keeps it (formatVersion 1: markers, heading marks and tags' names in it)
 * and its file's and the server's (formatVersion 2), whose offsets presence uses (format/SyncFormat.md, `/api/live`).
 * The second is the first less those characters, with a U+FFFC for each tag's `#`. A caret inside a marker goes to the
 * line's start, and a line's start to just after its marker.
 *
 * shortcut: matches the two texts character by character, so on a line whose text starts with what its marker ends
 * with (`# # x`) a caret can land a character or two off; goes when the editor keeps formatVersion 2 in memory
 * (specs/initiatives/rust-core.md, steps 4–5), when the two are the same text.
 */
class FileOffsets(memory: String, file: String) {
    private val toFile = IntArray(memory.length + 1)
    private val toMemory = IntArray(file.length + 1) { memory.length }

    init {
        var j = 0
        for (i in memory.indices) {
            toFile[i] = j
            if (j < file.length && (memory[i] == file[j] || memory[i] == '#' && file[j] == '￼')) toMemory[j++] = i
        }
        toFile[memory.length] = j
    }

    fun file(offset: Int) = toFile[offset.coerceIn(0, toFile.size - 1)]
    fun memory(offset: Int) = toMemory[offset.coerceIn(0, toMemory.size - 1)]
}

/** Where an offset is after `start until start + before` was replaced by `count` characters (as `keptOffset`). */
fun shiftedOffset(offset: Int, start: Int, before: Int, count: Int): Int = when {
    offset <= start -> offset
    offset >= start + before -> offset + count - before
    else -> start
}
