# Goby synced settings

**Settings version 1.** The settings that follow a person from device to device through Goby Server (`specs/features/settings.md` and `specs/features/sync.md`), and how every app reads and writes them. They're one JSON object per account, read with `GET /api/settings` and changed with `PUT /api/settings` ([SyncFormat.md](SyncFormat.md), "Protocol"). [`schema/settings.schema.json`](schema/settings.schema.json) checks them, and [`fixtures/settings/settings.json`](fixtures/settings/settings.json) holds an example of every key.

A setting is synced unless it's about the device's screen, platform, files or keyboard. So these stay on each device, and are never in the object: appearance (light, dark, match system), font families, the default note size, auto-hiding title bars, the PDF stylesheet path, global keyboard shortcuts, the device's name, and window state such as All Notes' layout and sort.

## Keys

Every key is optional: a missing key has its default.

| Key | Type | Default | Meaning | On the Mac (user defaults) |
| --- | --- | --- | --- | --- |
| `defaultColor` | string | `yellow` | A new note's color, one of the note format's `color` values | `defaultColor` |
| `defaultFont` | string | `sans` | A new note's font: `sans`, `serif` or `mono` | `defaultFont` |
| `defaultFontSize` | number | `14` | A new note's text size, in points | `defaultFontSize` |
| `autoPairs` | bool | `true` | Typing an opening character types its closing one too | `autoPairs` |
| `autoPairsOff` | array of strings | `[]` | Pairs that don't, when `autoPairs` is on: `doubleQuotes`, `singleQuotes`, `parentheses`, `brackets`, `braces`, `angleBrackets`, `backticks` | `autoPairsOff` |
| `spellChecking` | bool | `true` | Check spelling while typing | `disableSpellcheck`, the opposite way round |
| `autoChecklistWidgets` | bool | `true` | Giving lines the checklist style, and pasting checklists, makes checklist widgets. (It replaces `smartChecklists`, which older apps still write and newer ones keep and ignore.) | `autoChecklistWidgets` |
| `codeLineNumbers` | bool | `true` | Number the lines of code blocks | `codeLineNumbers` |
| `stickyHeadings` | bool | `true` | Headings stick to the top of a note as it scrolls | `stickyHeadings` |
| `widgetAliases` | object | `{}` | Other names for widgets, by the name they stand for, as typed (see below) | `widgetAliases` |
| `stampFormat` | string | `iso` | How `:now` and `:today` stamps are written as text (see below) | `stampFormat` |
| `stampCustomDateTime` | string | `yyyy-MM-dd HH:mm` | A `:now` stamp's pattern, with `stampFormat` `custom` | `stampCustomDateTime` |
| `stampCustomDate` | string | `yyyy-MM-dd` | A `:today` stamp's pattern, with `stampFormat` `custom` | `stampCustomDate` |
| `numlistLevels` | array of objects | see below | How a new numbered list looks at each of the first three levels of indentation | `numlistLevels` (JSON data) |
| `tagColors` | object | `{}` | Tags' colors, by the tag's name in lower case without `#`: `red`, `orange`, `yellow`, `green`, `teal`, `blue`, `purple`, `pink` or `gray` | `TagColors` |
| `highlightColor` | string | `yellow` | The highlighter's color: `yellow`, `green`, `blue`, `pink` or `purple` | `highlightColor` |

**`widgetAliases`** maps a name (`sum`, `count`, `math`, `end`, `hr`, `paste`, `numlist`, `table`, `toc`, `now`, `today`) to the aliases for it as the person typed them, for example `{"sum": "total, tot"}`. Every app reads them the same way: lower case, split at commas and whitespace, with leading colons dropped, keeping only words made of letters that aren't a name themselves. When two names claim the same alias, the first in the order above keeps it. The text is kept as typed, so Settings shows it as it was typed on another device.

**`stampFormat`**:

| Value | `:now` | `:today` |
| --- | --- | --- |
| `iso` | `2026-11-19 14:30` | `2026-11-19` |
| `isoWeekday` | `2026-11-19 Thu 14:30` (as Org mode writes them) | `2026-11-19 Thu` |
| `rfc3339` | `2026-11-19T14:30:00-08:00` | `2026-11-19` |
| `short`, `medium`, `long` | The system's style in the device's language, the date and a short time | The date alone |
| `custom` | `stampCustomDateTime` | `stampCustomDate` |

`iso`, `isoWeekday` and `rfc3339` are always in English and the Gregorian calendar. Custom patterns are [Unicode date patterns](https://unicode.org/reports/tr35/tr35-dates.html#Date_Field_Symbol_Table), which Apple's `DateFormatter` and Android's `java.time` both read for the usual fields (`yyyy MM dd HH mm ss EEE a`). An empty pattern means the default.

**`numlistLevels`** is up to three objects, for indentation levels 0, 1 and 2; deeper levels take turns with them. Each is a numbered list's `format` from the note format (`{style, punctuation, background, backgroundColor?}`; see "Widget" in [NoteFormat.md](NoteFormat.md)). The default is `numbers`, `lowerLetters` and `lowerRoman`, each with `period` and `background: true`. A missing level has its default.

## Reading and writing

- **Write only what changed.** `PUT /api/settings` merges the keys it's given into the account's object, and `null` removes a key (back to its default). A device sends the keys the person just changed, never the whole object, so two devices changing different settings at once both keep their change. A key's value is replaced whole: two devices changing different tags' colors at the same moment keep only the last.
- **Keep what you don't know.** A device never removes a key it doesn't know, and a value it doesn't understand (a color added later, say) means the default on that device, without being written back. That's how a later settings version adds things.
- **Following changes.** When another device changes the settings, a device gets a `settings` notice on `/api/live` and reads them again. It also reads them when it connects.
- **First connection.** When a device first connects to an account whose settings object is empty, it sends its own settings. Otherwise it takes the account's.

## Versions

The settings version is recorded here. Adding a key, or a value to a key's list, is a minor change older apps ignore. A key whose meaning changes gets a new name instead.
