//! What each widget shows: a `:sum`'s total, a `:count`'s number, and `:math`'s answers, variables and terms, worked out
//! from the text it can see (specs/features/widgets.md, sum.md, count.md, math.md). A port of the Mac's
//! `WidgetEngine.swift` (`WidgetEngine`, `Numbers`, `MathLine`, `MathArea`, `MathExpression`), keeping its names so the
//! two can be read side by side. Ranges are UTF-16, as everywhere in Goby.

use crate::parse::{Span, code_parser, heading_parser, is_newline, line_parser, paragraph_range};
use fancy_regex::Regex;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::OnceLock;
use unicode_segmentation::UnicodeSegmentation;

const OBJECT_CHAR: char = '\u{FFFC}';

// MARK: Lines

/// A paragraph as the widgets read it: its text without indentation, list marker or heading marks, and its heading level.
#[derive(Debug, Clone, Copy)]
pub struct Line {
    pub paragraph: Span,
    pub content: Span,
    pub heading: usize,
}

/// Where the widgets read lines from: the open note (styles kept beside its text), or text in formatVersion 1's form
/// (markers and heading marks in its characters), as table cells and the tests have it.
pub trait Lines {
    fn text(&self) -> &[u16];
    fn line(&self, paragraph: Span) -> Line;
    fn fenced_blocks(&self) -> Vec<Span>;
    /// Whether a cell of the table at `table` is a heading, which widgets that ignore headings skip.
    fn is_heading_cell(&self, _table: usize, _row: usize, _column: usize) -> bool { false }
    /// Every paragraph, in order.
    fn paragraphs(&self) -> Vec<Span> { paragraphs_in(self.text(), Span::new(0, self.text().len())) }
}

/// Text in formatVersion 1's form, its styles in its characters.
pub struct Marked<'a>(pub &'a [u16]);

impl Lines for Marked<'_> {
    fn text(&self) -> &[u16] { self.0 }
    fn line(&self, paragraph: Span) -> Line {
        let p = line_parser::parse(self.0, paragraph);
        let heading = heading_parser::level(self.0, &p);
        let start = p.content_start() + if heading > 0 { heading + 1 } else { 0 };
        Line { paragraph, content: Span::new(start, p.content_end.saturating_sub(start)), heading }
    }
    fn fenced_blocks(&self) -> Vec<Span> { code_parser::fenced_blocks(self.0) }
}

/// The paragraphs of `range` in `s`, as `NSString.paragraphs(in:)` walks them.
pub fn paragraphs_in(s: &[u16], range: Span) -> Vec<Span> {
    let mut out = Vec::new();
    let mut at = range.location;
    let end = range.end().min(s.len());
    while at < end {
        let p = paragraph_range(s, at);
        if p.end() <= at { break; }
        at = p.end();
        out.push(p);
    }
    out
}

/// The pieces of `range` outside `code`.
fn outside(code: &[Span], range: Span) -> Vec<Span> {
    let mut pieces = Vec::new();
    let mut at = range.location;
    for c in code {
        if !c.intersects(&range) { continue; }
        if c.location > at { pieces.push(Span::new(at, c.location - at)); }
        at = at.max(c.end());
    }
    if at < range.end() { pieces.push(Span::new(at, range.end() - at)); }
    pieces
}

fn sub(s: &[u16], r: Span) -> String { String::from_utf16_lossy(&s[r.location..r.end().min(s.len())]) }

/// `NSString`-style: the UTF-16 offset of each byte offset that starts a character in `text`, and of its end.
fn utf16_offsets(text: &str) -> Vec<usize> {
    let mut offsets = vec![0; text.len() + 1];
    let mut n = 0;
    for (b, c) in text.char_indices() {
        offsets[b] = n;
        n += c.len_utf16();
    }
    offsets[text.len()] = n;
    offsets
}

// MARK: Widgets

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind { Sum, Count, Math, End, Hr, Paste, Numlist, Toc, Checklist, Unknown }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction { Down, Up, Left, Right, Both }

impl Direction {
    /// Up or down: left counts as up, right as down.
    pub fn vertical(self) -> Direction { match self { Direction::Up | Direction::Left => Direction::Up, _ => Direction::Down } }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SumOptions {
    pub end_of_line: bool,
    pub ignore_tables: bool,
    pub ignore_code: bool,
    pub ignore_quotes: bool,
    pub ignore_headings: bool,
    pub ignore_collapsed: bool,
    /// Leaves out checklist widgets' items, never lines of the note styled as items.
    pub ignore_checklist_widgets: bool,
}

impl Default for SumOptions {
    fn default() -> Self {
        SumOptions { end_of_line: false, ignore_tables: true, ignore_code: true, ignore_quotes: true, ignore_headings: false, ignore_collapsed: false, ignore_checklist_widgets: false }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct MathOptions {
    pub fractions: bool,
    pub improper: bool,
    pub ignore_headings: bool,
}

impl Default for MathOptions {
    fn default() -> Self { MathOptions { fractions: false, improper: false, ignore_headings: true } }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CountMode { Words, Characters, Lines, Sentences, Regex }

#[derive(Debug, Clone, PartialEq)]
pub struct CountOptions {
    pub mode: CountMode,
    pub whitespace: bool,
    pub punctuation: bool,
    pub blank_lines: bool,
    pub pattern: String,
    pub ignore_case: bool,
    pub ignore_headings: bool,
    pub ignore_code: bool,
    pub ignore_collapsed: bool,
    pub ignore_tables: bool,
    /// As `SumOptions`' one.
    pub ignore_checklist_widgets: bool,
}

impl Default for CountOptions {
    fn default() -> Self {
        CountOptions {
            mode: CountMode::Words, whitespace: true, punctuation: true, blank_lines: false, pattern: String::new(),
            ignore_case: false, ignore_headings: false, ignore_code: false, ignore_collapsed: false, ignore_tables: false,
            ignore_checklist_widgets: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Widget {
    pub location: usize,
    pub kind: Kind,
    pub direction: Direction,
    pub count: CountOptions,
    pub math: MathOptions,
    pub sum: SumOptions,
    /// A checklist widget's lines, and whether each is in Done.
    pub list: std::rc::Rc<Vec<(Vec<u16>, bool)>>,
    /// A checklist widget's Done is folded.
    pub done_folded: bool,
}

type Json = serde_json::Value;

fn flag(o: Option<&Json>, key: &str, default: bool) -> bool { o.and_then(|o| o.get(key)).and_then(Json::as_bool).unwrap_or(default) }

impl Widget {
    pub fn new(location: usize, kind: Kind, direction: Direction) -> Widget {
        Widget { location, kind, direction, count: CountOptions::default(), math: MathOptions::default(), sum: SumOptions::default(), list: Default::default(), done_folded: false }
    }

    /// A widget as a note file has it (format/NoteFormat.md, "Widget"), at `location`. A count was `:wc` before it
    /// could count more than words; a kind this version doesn't know is `Unknown`, and sees nothing.
    pub fn from_json(location: usize, json: &Json) -> Widget {
        let kind = match json.get("kind").and_then(Json::as_str).unwrap_or("") {
            "sum" => Kind::Sum, "count" | "wc" => Kind::Count, "math" => Kind::Math, "end" => Kind::End, "hr" => Kind::Hr,
            "paste" => Kind::Paste, "numlist" => Kind::Numlist, "toc" => Kind::Toc, "checklist" => Kind::Checklist, _ => Kind::Unknown,
        };
        let default = if matches!(kind, Kind::Sum | Kind::Count | Kind::Math) { Direction::Both } else { Direction::Down };
        let direction = match json.get("direction").and_then(Json::as_str) {
            Some("down") => Direction::Down, Some("up") => Direction::Up, Some("left") => Direction::Left,
            Some("right") => Direction::Right, Some("both") => Direction::Both, _ => default,
        };
        let mut w = Widget::new(location, kind, direction);
        let sum = json.get("sum");
        let d = SumOptions::default();
        w.sum = SumOptions {
            end_of_line: flag(sum, "endOfLine", d.end_of_line), ignore_tables: flag(sum, "ignoreTables", d.ignore_tables),
            ignore_code: flag(sum, "ignoreCode", d.ignore_code), ignore_quotes: flag(sum, "ignoreQuotes", d.ignore_quotes),
            ignore_headings: flag(sum, "ignoreHeadings", d.ignore_headings), ignore_collapsed: flag(sum, "ignoreCollapsed", d.ignore_collapsed),
            ignore_checklist_widgets: flag(sum, "ignoreChecklistWidgets", d.ignore_checklist_widgets),
        };
        let math = json.get("math");
        let d = MathOptions::default();
        w.math = MathOptions {
            fractions: flag(math, "fractions", d.fractions), improper: flag(math, "improper", d.improper),
            ignore_headings: flag(math, "ignoreHeadings", d.ignore_headings),
        };
        let count = json.get("count");
        let d = CountOptions::default();
        // Before modes, `characters: true` counted characters rather than words.
        let old = if flag(count, "characters", false) { CountMode::Characters } else { CountMode::Words };
        let mode = match count.and_then(|c| c.get("mode")).and_then(Json::as_str) {
            Some("words") => CountMode::Words, Some("characters") => CountMode::Characters, Some("lines") => CountMode::Lines,
            Some("sentences") => CountMode::Sentences, Some("regex") => CountMode::Regex, _ => old,
        };
        w.count = CountOptions {
            mode, whitespace: flag(count, "whitespace", d.whitespace), punctuation: flag(count, "punctuation", d.punctuation),
            blank_lines: flag(count, "blankLines", d.blank_lines),
            pattern: count.and_then(|c| c.get("pattern")).and_then(Json::as_str).unwrap_or("").to_string(),
            ignore_case: flag(count, "ignoreCase", d.ignore_case), ignore_headings: flag(count, "ignoreHeadings", d.ignore_headings),
            ignore_code: flag(count, "ignoreCode", d.ignore_code), ignore_collapsed: flag(count, "ignoreCollapsed", d.ignore_collapsed),
            ignore_tables: flag(count, "ignoreTables", d.ignore_tables),
            ignore_checklist_widgets: flag(count, "ignoreChecklistWidgets", d.ignore_checklist_widgets),
        };
        if kind == Kind::Checklist && let Some(json) = json.as_object() { w.list = crate::editor::list_lines(json).into(); }
        w
    }
}

/// A number a math line works with, or an empty slot (`□`) for one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Term { pub range: Span, pub is_placeholder: bool }

#[derive(Debug, Clone, PartialEq)]
pub struct Variable {
    /// As first typed, with single spaces.
    pub name: String,
    pub value: f64,
    /// The start of the line that sets it.
    pub line: usize,
    /// The math area it belongs to.
    pub area: Span,
}

impl Variable {
    pub fn key(&self) -> String { self.name.to_lowercase() }
}

/// A number in a table's cell: the table's location, the cell, and where in its text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TableSpot { pub table: usize, pub row: usize, pub column: usize, pub range: Span }

#[derive(Debug, Clone, PartialEq)]
pub struct Highlight {
    pub range: Span,
    /// Where each sum that saw it is.
    pub sums: Vec<usize>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Answer {
    /// The character it's drawn after.
    pub location: usize,
    pub text: String,
    /// What it works out to; none for `err`.
    pub value: Option<f64>,
    /// The line's content, which a sum that sees the answer adds up as just the answer.
    pub line: Option<Span>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Results {
    /// What each widget shows, by its location.
    pub values: BTreeMap<usize, String>,
    /// Numbers sums have seen, each with the location of every sum that saw it, in order.
    pub highlights: Vec<Highlight>,
    /// Numbers in tables' cells that sums have seen (and in checklist widgets, each line of the list a row), with the location of every sum that saw each.
    pub table_highlights: BTreeMap<TableSpot, Vec<usize>>,
    /// Answers to `… =` lines.
    pub answers: Vec<Answer>,
    /// The sums that added each answer up (rather than the numbers in its line), by the answer's location.
    pub answer_sums: BTreeMap<usize, Vec<usize>>,
    /// Every variable set in a math area, in the order they're set.
    pub variables: Vec<Variable>,
    /// The numbers math works with, and the empty slots waiting for one, in order.
    pub terms: Vec<Term>,
    /// The text each `:math` can see.
    pub math_areas: Vec<Span>,
}

/// The lines of the checklist widgets a sum or count sees in `range`, each with its widget's place and its number in the
/// list. `ignore_collapsed`: not those folded away, in the note or in a Done.
fn list_lines<'a>(widgets: &[&'a Widget], range: Span, folded: &[Span], ignore_collapsed: bool) -> Vec<(usize, usize, &'a [u16])> {
    widgets.iter().filter(|w| w.kind == Kind::Checklist && range.contains(w.location))
        .filter(|w| !(ignore_collapsed && folded.iter().any(|f| f.contains(w.location))))
        .flat_map(|w| w.list.iter().enumerate().filter(move |(_, (_, done))| !(*done && w.done_folded && ignore_collapsed))
            .map(move |(k, (text, _))| (w.location, k, &text[..])))
        .collect()
}

/// Works out what every widget in a note shows. Each widget looks up or down the note, paragraph by paragraph, to the
/// end of the note or the first `:end` in the way. `tables` holds the text of each table's cells, by the table's
/// location, for sums and counts that look in tables. `folded` is the text hidden in collapsed sections.
pub fn evaluate(source: &dyn Lines, widgets: &[Widget], tables: &BTreeMap<usize, Vec<Vec<String>>>, folded: &[Span]) -> Results {
    let s = source.text();
    let mut results = Results::default();
    if widgets.is_empty() { return results; }
    let mut sorted: Vec<&Widget> = widgets.iter().collect();
    sorted.sort_by_key(|w| w.location);
    let ends: Vec<usize> = sorted.iter().filter(|w| w.kind == Kind::End).map(|w| w.location).collect();

    // Math first, so sums can add up its answers.
    for widget in sorted.iter().filter(|w| w.kind == Kind::Math) {
        let range = sightline(widget, &ends, s);
        let area = math_area::evaluate(source, range, &widget.math);
        results.math_areas.push(range);
        results.answers.extend(area.answers);
        results.variables.extend(area.variables);
        results.terms.extend(area.terms);
    }
    // Two math areas can see the same line.
    let mut answers_seen = HashSet::new();
    let mut answered: Vec<Answer> = results.answers.iter().filter(|a| a.value.is_some() && answers_seen.insert(a.location)).cloned().collect();
    answered.sort_by_key(|a| a.location);

    let code_blocks = if sorted.iter().any(|w| w.kind == Kind::Sum) { source.fenced_blocks() } else { Vec::new() };
    let mut seen: HashMap<Span, Vec<usize>> = HashMap::new();
    let mut table_seen: BTreeMap<TableSpot, Vec<usize>> = BTreeMap::new();
    for widget in &sorted {
        let range = sightline(widget, &ends, s);
        match widget.kind {
            Kind::Sum => {
                let options = &widget.sum;
                let mut numbers: Vec<numbers::Found> = Vec::new();
                for para in paragraphs_in(s, range) {
                    if options.ignore_code && code_blocks.iter().any(|b| b.contains(para.location)) { continue; }
                    if options.ignore_collapsed && folded.iter().any(|f| f.contains(para.location)) { continue; }
                    let line = source.line(para);
                    if options.ignore_headings && line.heading > 0 { continue; }
                    // A math answer is a number at the end of its line, like any other.
                    let first = answered.partition_point(|a| a.location < para.location);
                    let answer = answered.get(first).filter(|a| para.contains(a.location));
                    let mut found = sum_numbers(s, line.content, options, answer.is_some());
                    for n in &found { seen.entry(n.range).or_default().push(widget.location); }
                    if let Some(answer) = answer {
                        results.answer_sums.entry(answer.location).or_default().push(widget.location);
                        let value = answer.value.unwrap_or(0.0);
                        let written = numbers::format(value, None, 10);
                        let decimals = written.find('.').map_or(0, |i| written.len() - i - 1);
                        found.push(numbers::Found { range: Span::new(answer.location, 0), value, decimals });
                    }
                    numbers.extend(found);
                }
                // Tables' cells, when the sum looks in them.
                if !options.ignore_tables {
                    for (&location, rows) in tables {
                        if !range.contains(location) || (options.ignore_collapsed && folded.iter().any(|f| f.contains(location))) { continue; }
                        for (r, row) in rows.iter().enumerate() {
                            for (c, cell) in row.iter().enumerate() {
                                if options.ignore_headings && source.is_heading_cell(location, r, c) { continue; }
                                let text: Vec<u16> = cell.encode_utf16().collect();
                                let mut at = 0;
                                while at < text.len() {
                                    let line = paragraph_range(&text, at);
                                    at = line.end();
                                    let mut content = line;
                                    while content.length > 0 && is_newline(text[content.end() - 1]) { content.length -= 1; }
                                    for number in sum_numbers(&text, content, options, false) {
                                        table_seen.entry(TableSpot { table: location, row: r, column: c, range: number.range }).or_default().push(widget.location);
                                        numbers.push(number);
                                    }
                                }
                            }
                        }
                    }
                }
                // Checklist widgets' items, each seen as a table's row would be.
                if !options.ignore_checklist_widgets {
                    for (location, k, text) in list_lines(&sorted, range, folded, options.ignore_collapsed) {
                        for number in sum_numbers(text, Span::new(0, text.len()), options, false) {
                            table_seen.entry(TableSpot { table: location, row: k, column: 0, range: number.range }).or_default().push(widget.location);
                            numbers.push(number);
                        }
                    }
                }
                results.values.insert(widget.location, numbers::format_sum(&numbers));
            }
            Kind::Count => {
                // A regex that doesn't compile counts nothing.
                let lists = if widget.count.ignore_checklist_widgets { Vec::new() } else { list_lines(&sorted, range, folded, widget.count.ignore_collapsed) };
                let value = count(source, range, &widget.count, tables, &lists, folded).map(numbers::grouped).unwrap_or_else(|| "?".into());
                results.values.insert(widget.location, value);
            }
            _ => {}
        }
    }
    let mut highlights: Vec<Highlight> = seen.into_iter().map(|(range, sums)| Highlight { range, sums }).collect();
    highlights.sort_by_key(|h| h.range.location);
    results.highlights = highlights;
    results.table_highlights = table_seen;
    results.answers.sort_by_key(|a| a.location);
    // Two math areas can see the same line.
    results.terms.sort_by_key(|t| t.range.location);
    let mut terms_seen = HashSet::new();
    results.terms.retain(|t| terms_seen.insert(t.range.location));
    results
}

/// The numbers a sum adds up in one line's text (`line`): all of them, or only the one that ends the line, leaving out
/// any in backticks or quotation marks as `options` say. `ends_with_number` says something after the text (a math
/// answer) ends the line instead.
pub fn sum_numbers(s: &[u16], line: Span, options: &SumOptions, ends_with_number: bool) -> Vec<numbers::Found> {
    // The numbers in a line depend on nothing but its text, so they're remembered by it (`LINE_NUMBERS`).
    let text = &s[line.location..line.end().min(s.len())];
    let mut found: Vec<numbers::Found> = LINE_NUMBERS.with(|cache| {
        let mut cache = cache.borrow_mut();
        if cache.len() > 100_000 { cache.clear(); }
        cache.entry(line_key(0, text)).or_insert_with(|| numbers::find(text, Span::new(0, text.len()))).iter()
            .map(|n| numbers::Found { range: Span::new(line.location + n.range.location, n.range.length), ..n.clone() }).collect()
    });
    if options.end_of_line {
        if ends_with_number { return Vec::new(); }
        // Only a number with nothing after it but spaces or closing punctuation.
        let Some(last) = found.last().cloned() else { return Vec::new() };
        let rest = sub(s, Span::new(last.range.end(), line.end() - last.range.end()));
        if !rest.chars().all(|c| c.is_whitespace() || ".,;:!?)]}%\"”'’`".contains(c)) { return Vec::new(); }
        found = vec![last];
    }
    let mut excluded = Vec::new();
    if options.ignore_code { excluded.extend(code_parser::inline_spans(s, line)); }
    if options.ignore_quotes { excluded.extend(quoted_spans(s, line)); }
    found.retain(|n| !excluded.iter().any(|e| e.intersects(&n.range)));
    found
}

/// The stretches of `range` in double quotation marks, straight or curly, marks included.
pub fn quoted_spans(s: &[u16], range: Span) -> Vec<Span> {
    let mut spans = Vec::new();
    let mut open: Option<usize> = None;
    let mut curly = false;
    for i in range.location..range.end() {
        match s[i] {
            0x22 => {
                if let (Some(start), false) = (open, curly) {
                    spans.push(Span::new(start, i + 1 - start));
                    open = None;
                } else if open.is_none() {
                    open = Some(i);
                    curly = false;
                }
            }
            0x201C => if open.is_none() { open = Some(i); curly = true; },
            0x201D => if let (Some(start), true) = (open, curly) {
                spans.push(Span::new(start, i + 1 - start));
                open = None;
            },
            _ => {}
        }
    }
    spans
}

/// The text a widget can see: whole paragraphs, from beside it to the end of the note or the nearest `:end` in its
/// direction. Looking both ways, its own line is in the middle.
pub fn sightline(widget: &Widget, ends: &[usize], s: &[u16]) -> Span {
    let own = paragraph_range(s, widget.location);
    if widget.direction == Direction::Both {
        let mut up = widget.clone();
        up.direction = Direction::Up;
        let mut down = widget.clone();
        down.direction = Direction::Down;
        let (a, b) = (sightline(&up, ends, s), sightline(&down, ends, s));
        let start = a.location.min(b.location);
        return Span::new(start, a.end().max(b.end()) - start);
    }
    match widget.direction.vertical() {
        Direction::Up => {
            let stop = own.location;
            let start = ends.iter().rev().find(|e| **e < widget.location).map_or(0, |e| paragraph_range(s, *e).end());
            Span::new(start, stop.saturating_sub(start))
        }
        _ => {
            let start = own.end();
            let stop = ends.iter().find(|e| **e > widget.location).map_or(s.len(), |e| paragraph_range(s, *e).location);
            Span::new(start, stop.saturating_sub(start))
        }
    }
}

/// What a `:count` counts in `range`; none for a regex that doesn't compile.
pub fn count(source: &dyn Lines, range: Span, options: &CountOptions, tables: &BTreeMap<usize, Vec<Vec<String>>>, lists: &[(usize, usize, &[u16])], folded: &[Span]) -> Option<usize> {
    let lines = counted_lines(source, range, options, tables, lists, folded);
    let has_alphanumeric = |p: &str| p.chars().any(char::is_alphanumeric);
    // Words, sentences and characters, line by line: a line break ends a word and a sentence, so the line's own count is
    // its part of the whole, which depends on nothing but its text, and is remembered (`LINE_COUNTS`).
    let per_line = |count: &dyn Fn(&str) -> usize| -> usize {
        let mode = match options.mode { CountMode::Words => 0, CountMode::Sentences => 1, _ => 2 + options.whitespace as u8 * 2 + options.punctuation as u8 };
        LINE_COUNTS.with(|cache| {
            let mut cache = cache.borrow_mut();
            if cache.len() > 100_000 { cache.clear(); }
            lines.iter().map(|line| *cache.entry(line_key(mode, line)).or_insert_with(|| count(line))).sum()
        })
    };
    Some(match options.mode {
        // Widgets, images and links aren't words or sentences, but they do part words.
        CountMode::Words => per_line(&|line| line.replace(OBJECT_CHAR, " ").split_word_bounds().filter(|p| has_alphanumeric(p)).count()),
        CountMode::Sentences => per_line(&|line| line.replace(OBJECT_CHAR, " ").split_sentence_bounds().filter(|p| has_alphanumeric(p)).count()),
        CountMode::Lines => lines.iter().filter(|l| options.blank_lines || !l.chars().all(char::is_whitespace)).count(),
        CountMode::Characters => per_line(&|line| line.graphemes(true).filter(|g| {
            let c = g.chars().next().unwrap_or(' ');
            if is_newline_char(c) || c == OBJECT_CHAR { return false; }
            if c.is_whitespace() { return options.whitespace; }
            // Punctuation and symbols: whatever isn't a letter, a digit, whitespace or a control character.
            if !c.is_alphanumeric() && !c.is_control() { return options.punctuation; }
            true
        }).count()),
        CountMode::Regex => {
            // Widgets, images and links aren't matches. A pattern can span lines, so it reads them all at once.
            let text = lines.join("\n").replace(OBJECT_CHAR, " ");
            if options.pattern.is_empty() { return None; }
            let pattern = format!("(?m{}){}", if options.ignore_case { "i" } else { "" }, options.pattern);
            REGEXES.with(|cache| {
                let mut cache = cache.borrow_mut();
                if cache.len() > 100 { cache.clear(); }
                // Empty matches (`a*` between letters) aren't anything to count.
                let regex = cache.entry(pattern).or_insert_with_key(|p| Regex::new(p).ok()).as_ref()?;
                Some(regex.find_iter(&text).map_while(Result::ok).filter(|m| m.end() > m.start()).count())
            })?
        }
    })
}

thread_local! {
    /// What `count` has counted in a line, by its mode (and for characters, its options) and the line's text.
    static LINE_COUNTS: std::cell::RefCell<HashMap<u64, usize>> = std::cell::RefCell::new(HashMap::new());
    /// The patterns `count` has compiled (none: it doesn't compile), which takes longer than most searches with them.
    static REGEXES: std::cell::RefCell<HashMap<String, Option<Regex>>> = std::cell::RefCell::new(HashMap::new());
    /// The numbers in a line's text, where they are counted from its start (`numbers::find`), by its text.
    static LINE_NUMBERS: std::cell::RefCell<HashMap<u64, Vec<numbers::Found>>> = std::cell::RefCell::new(HashMap::new());
}

/// A line's text (and what it's counted for) as a cache's key: a 64-bit hash, so the caches keep no copies of the text.
fn line_key<T: std::hash::Hash + ?Sized>(kind: u8, text: &T) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    kind.hash(&mut h);
    text.hash(&mut h);
    h.finish()
}

fn is_newline_char(c: char) -> bool { matches!(c, '\n' | '\r' | '\u{0B}' | '\u{0C}' | '\u{85}' | '\u{2028}' | '\u{2029}') }

/// The text of each paragraph in `range`, leaving out indentation, list markers, heading marks, line breaks and widgets
/// (images and links too), and headings, code, collapsed sections or tables as `options` says. A table's cells follow
/// its line, each line of a cell a line of its own.
pub fn counted_lines(source: &dyn Lines, range: Span, options: &CountOptions, tables: &BTreeMap<usize, Vec<Vec<String>>>, lists: &[(usize, usize, &[u16])], folded: &[Span]) -> Vec<String> {
    let s = source.text();
    if range.length == 0 { return Vec::new(); }
    let blocks = if options.ignore_code { source.fenced_blocks() } else { Vec::new() };
    let mut lines: Vec<String> = Vec::new();
    let mut add = |text: String| {
        // A line of nothing but widgets isn't a line at all, even a blank one.
        if text.contains(OBJECT_CHAR) && text.chars().all(|c| c == OBJECT_CHAR || c.is_whitespace()) { return; }
        lines.push(text);
    };
    let kept = |s: &[u16], content: Span| -> String {
        let pieces = if options.ignore_code { outside(&code_parser::inline_spans(s, content), content) } else { vec![content] };
        pieces.iter().map(|p| sub(s, *p)).collect::<String>().trim_matches(is_newline_char).to_string()
    };
    for para in paragraphs_in(s, range) {
        if options.ignore_collapsed && folded.iter().any(|f| f.contains(para.location)) { continue; }
        let line = source.line(para);
        if line.heading > 0 && options.ignore_headings { continue; }
        let start = line.content.location.max(range.location);
        if blocks.iter().any(|b| b.contains(para.location)) { continue; }
        let end = line.content.end().min(range.end());
        let content = Span::new(start, end.saturating_sub(start));
        add(kept(s, content));
        for (_, _, text) in lists.iter().filter(|l| content.contains(l.0)) {
            let tabs = text.iter().take_while(|c| **c == 0x09).count();
            add(kept(text, Span::new(tabs, text.len() - tabs)));
        }
        if options.ignore_tables { continue; }
        for (&location, rows) in tables {
            if !content.contains(location) { continue; }
            for (r, c, cell) in rows.iter().enumerate().flat_map(|(r, row)| row.iter().enumerate().map(move |(c, cell)| (r, c, cell))) {
                if options.ignore_headings && source.is_heading_cell(location, r, c) { continue; }
                let cell: Vec<u16> = cell.encode_utf16().collect();
                for p in crate::parse::paragraphs(&cell) {
                    add(kept(&cell, line_parser::parse(&cell, p).content()));
                }
            }
        }
    }
    lines
}

// MARK: Numbers

pub mod numbers {
    use super::*;

    #[derive(Debug, Clone, PartialEq)]
    pub struct Found {
        pub range: Span,
        pub value: f64,
        pub decimals: usize,
    }

    /// A number standing on its own: not part of a word ("H2O", "v2") or another number. A minus sign counts when nothing
    /// is right before it ("-5", but "10-5" is 10 and 5). Thousands may be grouped with commas. The Mac's pattern:
    pub const PATTERN: &str = r"(?<![\p{L}\p{N}_.])(?:-(?=\.?\d))?(?:\d{1,3}(?:,\d{3})+(?!\d)|\d+)?(?:\.\d+)?(?<=\d)(?![\p{N}])";

    /// The numbers in `range`, as `PATTERN` finds them, by hand: the regex's look-around made a sum cost milliseconds per
    /// line. Tried at each place in turn, each part the pattern's way: longest first, backing off in its order.
    /// Lines with no ASCII digit are skipped: a number in other digits wouldn't read as one (Rust's parse, like Swift's
    /// `Double`, takes ASCII digits only).
    pub fn find(s: &[u16], range: Span) -> Vec<Found> {
        let end = range.end().min(s.len());
        if range.length == 0 || !s[range.location..end].iter().any(|c| (0x30..=0x39).contains(c)) { return Vec::new(); }
        let chars: Vec<(usize, char)> = char_indices(&s[range.location..end]);
        let digit = |k: usize| chars.get(k).is_some_and(|(_, c)| is_decimal_digit(*c));
        let at = |k: usize| chars.get(k).map(|(_, c)| *c);
        let mut out = Vec::new();
        let mut k = 0;
        while k < chars.len() {
            let before_ok = k == 0 || !at(k - 1).is_some_and(|c| c.is_alphabetic() || c.is_numeric() || c == '_' || c == '.');
            let matched = if before_ok { match_at(k, &digit, &at) } else { None };
            let Some(stop) = matched else { k += 1; continue };
            let offset = |k: usize| if k < chars.len() { chars[k].0 } else { end - range.location };
            let written: String = chars[k..stop].iter().map(|(_, c)| *c).collect();
            if let Ok(value) = written.replace(',', "").parse::<f64>() {
                let decimals = written.find('.').map_or(0, |i| written.len() - i - 1);
                out.push(Found { range: Span::new(range.location + offset(k), offset(stop) - offset(k)), value, decimals });
            }
            k = stop;
        }
        out
    }

    /// Where `PATTERN`'s match starting at `k` ends, if one does (its look-behind already holds).
    fn match_at(k: usize, digit: &dyn Fn(usize) -> bool, at: &dyn Fn(usize) -> Option<char>) -> Option<usize> {
        let digits_from = |i: usize| { let mut j = i; while digit(j) { j += 1; } j - i };
        // The sign, when a digit follows it (straight away, or after a point).
        let signed = at(k) == Some('-') && (digit(k + 1) || (at(k + 1) == Some('.') && digit(k + 2)));
        let start = if signed { k + 1 } else { k };
        // The whole part's choices, in the order the pattern tries them: grouped thousands (most groups first, each
        // with 3, 2 or 1 leading digits), then plain digits (most first), then none.
        let mut wholes: Vec<usize> = Vec::new();
        for lead in (1..=3).rev() {
            if digits_from(start) < lead { continue; }
            let mut groups = Vec::new();
            let mut j = start + lead;
            while at(j) == Some(',') && (1..=3).all(|d| digit(j + d)) { j += 4; groups.push(j); }
            // Each number of groups, most first, that no digit follows.
            for end in groups.iter().rev() { if !digit(*end) { wholes.push(*end); } }
        }
        for n in (1..=digits_from(start)).rev() { wholes.push(start + n); }
        wholes.push(start);
        for whole in wholes {
            // The decimals: as many digits as there are, then fewer, then none.
            let mut ends: Vec<usize> = Vec::new();
            if at(whole) == Some('.') { for n in (1..=digits_from(whole + 1)).rev() { ends.push(whole + 1 + n); } }
            ends.push(whole);
            for stop in ends {
                // It ends in a digit, and no number follows it.
                if stop > k && digit(stop - 1) && !at(stop).is_some_and(char::is_numeric) { return Some(stop); }
            }
        }
        None
    }

    /// `\d`: a decimal digit, in any script, as the pattern's is.
    fn is_decimal_digit(c: char) -> bool {
        static DIGIT: OnceLock<Regex> = OnceLock::new();
        c.is_ascii_digit() || (!c.is_ascii() && c.is_numeric() && DIGIT.get_or_init(|| Regex::new(r"^\d$").unwrap()).is_match(c.encode_utf8(&mut [0; 4])).unwrap_or(false))
    }

    /// Each character of UTF-16 `s` with its offset.
    fn char_indices(s: &[u16]) -> Vec<(usize, char)> {
        let mut out = Vec::with_capacity(s.len());
        let mut i = 0;
        for c in char::decode_utf16(s.iter().copied()) {
            let c = c.unwrap_or('\u{FFFD}');
            out.push((i, c));
            i += c.len_utf16();
        }
        out
    }

    pub fn format_sum(numbers: &[Found]) -> String {
        let total: f64 = numbers.iter().map(|n| n.value).sum();
        format(total, Some(numbers.iter().map(|n| n.decimals).max().unwrap_or(0).min(6)), 10)
    }

    /// With exactly `decimals` places, or up to `max_decimals` when it's none: grouped with commas, rounded half up
    /// from the number's shortest decimal form, as the Mac's `NumberFormatter` (en_US_POSIX) writes it.
    pub fn format(value: f64, decimals: Option<usize>, max_decimals: usize) -> String {
        let places = decimals.unwrap_or(max_decimals);
        let shortest = format!("{}", value.abs());
        let (int_part, frac_part) = shortest.split_once('.').unwrap_or((&shortest, ""));
        let mut int: Vec<u8> = int_part.bytes().map(|b| b - b'0').collect();
        let mut frac: Vec<u8> = frac_part.bytes().map(|b| b - b'0').collect();
        if frac.len() > places {
            let up = frac[places] >= 5;
            frac.truncate(places);
            if up {
                let mut carry = true;
                for d in frac.iter_mut().rev().chain(int.iter_mut().rev()) {
                    if !carry { break; }
                    if *d == 9 { *d = 0; } else { *d += 1; carry = false; }
                }
                if carry { int.insert(0, 1); }
            }
        }
        if decimals.is_none() { while frac.last() == Some(&0) { frac.pop(); } } else { frac.resize(places, 0); }
        let digits: String = int.iter().map(|d| (b'0' + d) as char).collect();
        let mut grouped = String::new();
        for (i, c) in digits.chars().enumerate() {
            if i > 0 && (digits.len() - i) % 3 == 0 { grouped.push(','); }
            grouped.push(c);
        }
        let mut text = grouped;
        if !frac.is_empty() { text.push('.'); text.extend(frac.iter().map(|d| (b'0' + d) as char)); }
        // Rounding can leave "-0" or "-0.00": no sign then.
        let zero = int.iter().chain(frac.iter()).all(|d| *d == 0);
        if value < 0.0 && !zero { text.insert(0, '-'); }
        text
    }

    pub fn grouped(n: usize) -> String { format(n as f64, Some(0), 10) }

    /// From here up, or below `SCIENTIFIC_BELOW`, a math answer is shown in scientific notation.
    pub const SCIENTIFIC_FROM: f64 = 1e15;
    pub const SCIENTIFIC_BELOW: f64 = 1e-5;

    /// A math answer: written out in full, or as `1.2346 × 10^20` when it's so big or so small that the full number
    /// would be a wall of zeros (or round to 0). Math can read either back.
    pub fn format_answer(value: f64) -> String {
        let magnitude = value.abs();
        if !(magnitude >= SCIENTIFIC_FROM || (magnitude > 0.0 && magnitude < SCIENTIFIC_BELOW)) { return format(value, None, 10); }
        let mut exponent = magnitude.log10().floor() as i32;
        let mut mantissa = value / 10f64.powf(exponent as f64);
        // Rounding the mantissa can carry it to 10.
        if ((mantissa * 10_000.0).round() / 10_000.0).abs() >= 10.0 {
            mantissa /= 10.0;
            exponent += 1;
        }
        format!("{} × 10^{}", format(mantissa, None, 4), exponent)
    }

    /// `value` as a fraction n/d in lowest terms, when it is one (to within rounding error) with a denominator from 2 to
    /// `max_denominator`. Whole numbers aren't fractions.
    pub fn fraction(value: f64, max_denominator: i64) -> Option<(i64, i64)> {
        if !value.is_finite() || value.abs() >= 1e12 || value == value.round() { return None; }
        // Continued fraction convergents of |value|.
        let x = value.abs();
        let (mut h0, mut h1, mut k0, mut k1) = (0i64, 1i64, 1i64, 0i64);
        let mut rest = x;
        for _ in 0..40 {
            let a = rest.floor() as i64;
            let (h2, k2) = (a * h1 + h0, a * k1 + k0);
            if k2 > max_denominator { break; }
            (h0, h1, k0, k1) = (h1, h2, k1, k2);
            if (h1 as f64 / k1 as f64 - x).abs() <= 1e-9 * x.max(1.0) {
                return if k1 > 1 { Some((if value < 0.0 { -h1 } else { h1 }, k1)) } else { None };
            }
            let frac = rest - a as f64;
            if frac <= 1e-12 { break; }
            rest = 1.0 / frac;
        }
        None
    }
}

// MARK: Math

/// An empty slot in a math line, left by a chosen operation for a number to be typed in.
pub const PLACEHOLDER: char = '\u{25A1}';

/// A line of a math area, read by its `:=`: `names := values` declares variables, and any other line ending in `=` asks
/// for its answer. Ranges are in the note's text, each without the spaces around it.
#[derive(Debug, Clone, Default)]
pub struct MathLine {
    /// Has a `:=`, so it sets the variables named before it.
    pub is_declaration: bool,
    /// The names before `:=`, split at its commas (an empty one is a zero-length range).
    pub names: Vec<Span>,
    /// The `:=`.
    pub assignment: Option<Span>,
    /// What's after `:=` (up to an `=` ending the line), split at commas; none while there's nothing there.
    pub values: Vec<Span>,
    /// On a line that isn't a declaration, what's before the `=` ending it.
    pub expression: Option<Span>,
    /// Ends in `=` (not the `=` of `:=`), asking for the line's answer.
    pub asks: bool,
}

fn is_space(c: u16) -> bool { c == 0x20 || c == 0x09 }

impl MathLine {
    pub fn new(s: &[u16], content: Span) -> MathLine {
        let mut line = MathLine::default();
        let start = content.location;
        let mut end = content.end();
        while end > start && is_space(s[end - 1]) { end -= 1; }
        if end > start && s[end - 1] == '=' as u16 && (end - 1 == start || s[end - 2] != ':' as u16) {
            line.asks = true;
            end -= 1;
        }
        let whole = Span::new(start, end - start);
        let assign = (start..end.saturating_sub(1)).find(|&i| s[i] == ':' as u16 && s[i + 1] == '=' as u16);
        let Some(at) = assign else {
            line.expression = Some(Self::trimmed(s, whole));
            return line;
        };
        line.is_declaration = true;
        line.assignment = Some(Span::new(at, 2));
        line.names = Self::split(s, Span::new(start, at - start), false);
        let right = Span::new(at + 2, end - (at + 2));
        if Self::trimmed(s, right).length > 0 {
            line.values = Self::split(s, right, true);
            // `1,2` for two names is two values, though a comma between digits groups them.
            if line.values.len() < line.names.len() {
                let every = Self::split(s, right, false);
                if every.len() == line.names.len() { line.values = every; }
            }
        }
        line
    }

    pub fn trimmed(s: &[u16], range: Span) -> Span {
        let (mut a, mut b) = (range.location, range.end());
        while a < b && is_space(s[a]) { a += 1; }
        while b > a && is_space(s[b - 1]) { b -= 1; }
        Span::new(a, b - a)
    }

    /// `range` cut at its commas outside parentheses, each piece trimmed. With `digit_grouping`, a comma between two
    /// digits (`1,200`) groups them instead.
    pub fn split(s: &[u16], range: Span, digit_grouping: bool) -> Vec<Span> {
        let is_digit = |i: usize| i >= range.location && i < range.end() && (0x30..=0x39).contains(&s[i]);
        let mut pieces = Vec::new();
        let mut piece_start = range.location;
        let mut depth = 0i32;
        for i in range.location..range.end() {
            match s[i] {
                0x28 => depth += 1,
                0x29 => depth -= 1,
                0x2C if depth <= 0 && !(digit_grouping && i > 0 && is_digit(i - 1) && is_digit(i + 1)) => {
                    pieces.push(Self::trimmed(s, Span::new(piece_start, i - piece_start)));
                    piece_start = i + 1;
                }
                _ => {}
            }
        }
        pieces.push(Self::trimmed(s, Span::new(piece_start, range.end() - piece_start)));
        pieces
    }
}

pub mod math_area {
    use super::*;

    #[derive(Debug, Default)]
    pub struct Result {
        pub answers: Vec<Answer>,
        pub variables: Vec<Variable>,
        pub terms: Vec<Term>,
    }

    /// Walks the lines a math widget can see, top to bottom. `name := expression` sets a variable (`a, b := 1, 2`
    /// several), and a line ending in `=` gets its answer drawn after it (`total := a + b =` does both). A line still
    /// holding an empty slot gets no answer yet. A declaration whose values don't match its names one for one gets `err`.
    pub fn evaluate(source: &dyn Lines, range: Span, options: &MathOptions) -> Result {
        let s = source.text();
        let mut result = Result::default();
        let mut variables: HashMap<String, f64> = HashMap::new();
        // Each variable's name as it was first typed, by its key.
        let mut spellings: HashMap<String, String> = HashMap::new();
        for para in paragraphs_in(s, range) {
            let prefix = source.line(para);
            let content = prefix.content;
            if content.length == 0 { continue; }
            if options.ignore_headings && prefix.heading > 0 { continue; }
            let placeholders = placeholder_ranges(s, content);
            result.terms.extend(placeholders.iter().map(|r| Term { range: *r, is_placeholder: true }));
            let line = MathLine::new(s, content);
            // A line that neither sets nor asks is text: nothing more to read in it.
            if !line.is_declaration && !line.asks { continue; }
            // What this line can use: the variables set before it.
            let known = variables.clone();
            let terms = |piece: Span| -> Vec<Term> {
                expression::term_ranges(&sub(s, piece), &known).into_iter()
                    .map(|r| Term { range: Span::new(piece.location + r.location, r.length), is_placeholder: false }).collect()
            };
            let answer_at = content.end() - 1;

            if line.is_declaration {
                let names: Vec<Option<String>> = line.names.iter().map(|n| expression::variable_name(&sub(s, *n))).collect();
                // The names being set, and the values' numbers and variables, are Tabbed to.
                for (i, name) in line.names.iter().enumerate() {
                    if names[i].is_some() { result.terms.push(Term { range: *name, is_placeholder: false }); }
                }
                for value in &line.values { result.terms.extend(terms(*value)); }
                let values: Vec<Option<f64>> = line.values.iter().map(|v| expression::evaluate(&sub(s, *v), &known)).collect();
                // Still being typed: a slot to fill, or a name or value not there yet.
                let typing = !placeholders.is_empty() || line.values.is_empty() || line.names.iter().chain(&line.values).any(|r| r.length == 0);
                if line.values.len() != line.names.len() {
                    if !typing { result.answers.push(Answer { location: answer_at, text: "err".into(), value: None, line: None }); }
                    continue;
                }
                for (i, name) in names.iter().enumerate() {
                    let (Some(name), Some(value)) = (name, values[i]) else { continue };
                    variables.insert(name.clone(), value);
                    let spelled = sub(s, line.names[i]).split_whitespace().collect::<Vec<_>>().join(" ");
                    let first = spellings.entry(name.clone()).or_insert(spelled).clone();
                    result.variables.push(Variable { name: first, value, line: para.location, area: range });
                }
                if line.asks && placeholders.is_empty() {
                    let worked: Vec<f64> = values.iter().flatten().copied().collect();
                    if worked.len() == values.len() && names.iter().all(Option::is_some) {
                        let text = worked.iter().map(|v| answer(*v, options)).collect::<Vec<_>>().join(", ");
                        let one = worked.len() == 1;
                        result.answers.push(Answer { location: answer_at, text, value: if one { Some(worked[0]) } else { None }, line: if one { Some(content) } else { None } });
                    } else {
                        result.answers.push(Answer { location: answer_at, text: "err".into(), value: None, line: None });
                    }
                }
                continue;
            }

            // Any other line is worked out when it ends in `=`.
            if !line.asks { continue; }
            let expression = line.expression.unwrap_or(Span::new(content.location, 0));
            result.terms.extend(terms(expression));
            if !placeholders.is_empty() { continue; }
            let value = expression::evaluate(&sub(s, expression), &known);
            result.answers.push(Answer {
                location: answer_at, text: value.map_or_else(|| "err".into(), |v| answer(v, options)), value, line: Some(content),
            });
        }
        result
    }

    /// Where the empty slots are in `range`.
    pub fn placeholder_ranges(s: &[u16], range: Span) -> Vec<Span> {
        (range.location..range.end()).filter(|i| s[*i] == PLACEHOLDER as u16).map(|i| Span::new(i, 1)).collect()
    }

    /// How an answer is shown: in full, in scientific notation when it's too big or too small for that to say anything,
    /// and with its fraction after it when asked for and there is one: `3.25 (3 + 1/4)` (`-2 - 1/3` below zero), or
    /// `3.25 (13/4)` as an improper fraction.
    pub fn answer(value: f64, options: &MathOptions) -> String {
        let decimal = numbers::format_answer(value);
        let Some((n, d)) = options.fractions.then(|| numbers::fraction(value, 10_000)).flatten() else { return decimal };
        if options.improper || n.abs() <= d { return format!("{decimal} ({n}/{d})"); }
        format!("{decimal} ({} {} {}/{d})", n / d, if n < 0 { "-" } else { "+" }, (n % d).abs())
    }
}

/// Arithmetic: + − × ÷ (or * and /), ^, %, ! (factorial), parentheses, variables, a few functions (sqrt, abs, round,
/// floor, ceil, ln, log, exp, sin, cos, tan) and pi.
pub mod expression {
    use super::*;

    #[derive(Debug, Clone, PartialEq)]
    pub enum Token { Number(f64), Word(String), Op(char), Open, Close }

    fn function(name: &str, x: f64) -> Option<f64> {
        Some(match name {
            "sqrt" => x.sqrt(), "abs" => x.abs(), "round" => x.round(), "floor" => x.floor(), "ceil" => x.ceil(),
            "ln" => x.ln(), "log" => x.log10(), "exp" => x.exp(), "sin" => x.sin(), "cos" => x.cos(), "tan" => x.tan(),
            _ => return None,
        })
    }

    fn is_function(name: &str) -> bool { function(name, 0.0).is_some() }

    fn constant(name: &str) -> Option<f64> { matches!(name, "pi" | "π").then_some(std::f64::consts::PI) }

    /// n! for a whole number from 0 up (past 170! it's too big to hold, so none).
    pub fn factorial(n: f64) -> Option<f64> {
        if n < 0.0 || n != n.round() || n > 170.0 { return None; }
        let mut product = 1.0;
        let mut i = 2.0;
        while i <= n { product *= i; i += 1.0; }
        Some(product)
    }

    /// A variable's name in its canonical form (lowercased, single spaces), if `text` is one: words of letters, digits
    /// and underscores, starting with a letter.
    pub fn variable_name(text: &str) -> Option<String> {
        let words: Vec<String> = text.split_whitespace().map(str::to_lowercase).collect();
        let first = words.first()?.chars().next()?;
        if !(first.is_alphabetic() || first == '_') { return None; }
        if !words.iter().all(|w| w.chars().all(|c| c.is_alphabetic() || c.is_numeric() || c == '_')) { return None; }
        let name = words.join(" ");
        if is_function(&name) { None } else { Some(name) }
    }

    pub fn tokenize(text: &str) -> Option<Vec<Token>> {
        let chars: Vec<char> = text.chars().collect();
        scan(&chars, false).map(|t| t.into_iter().map(|(token, _)| token).collect())
    }

    /// Where the numbers in `text` are, as math reads them (`1,200.5` is one number; the `2` in `x2` is part of a name).
    pub fn number_ranges(text: &str) -> Vec<Span> { term_ranges(text, &HashMap::new()) }

    /// Where the numbers in `text` are, and the names of `variables` it uses, read as math reads them: the longest run
    /// of words that names a variable is one name. In UTF-16, from the start of `text`.
    pub fn term_ranges(text: &str, variables: &HashMap<String, f64>) -> Vec<Span> {
        let chars: Vec<char> = text.chars().collect();
        let mut offsets = vec![0usize];
        for c in &chars { offsets.push(offsets.last().unwrap() + c.len_utf16()); }
        let range = |r: std::ops::Range<usize>| Span::new(offsets[r.start], offsets[r.end] - offsets[r.start]);
        let tokens = scan(&chars, true).unwrap_or_default();
        let mut found = Vec::new();
        let mut i = 0;
        while i < tokens.len() {
            match &tokens[i].0 {
                Token::Number(_) => {
                    // A number after a word is part of a name (`x 1`).
                    if i == 0 || !matches!(tokens[i - 1].0, Token::Word(_)) { found.push(range(tokens[i].1.clone())); }
                    i += 1;
                }
                Token::Word(_) => {
                    let mut words = Vec::new();
                    let mut j = i;
                    while j < tokens.len() { if let Token::Word(w) = &tokens[j].0 { words.push(w.clone()); j += 1; } else { break; } }
                    let count = (1..=words.len()).rev().find(|n| variables.contains_key(&words[..*n].join(" ")));
                    if let Some(n) = count { found.push(range(tokens[i].1.start..tokens[i + n - 1].1.end)); }
                    i += count.unwrap_or(1);
                }
                _ => i += 1,
            }
        }
        found
    }

    /// How tightly an expression holds together, loosest first: what an operator next to it needs it to be, at least,
    /// to be worked out as one piece.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
    enum Binding { Sum = 1, Product, Negated, Power, Postfix, Atom }

    /// Whether a `-` or `+` after `token` is a sign rather than a sum.
    fn is_operator_like(token: &Token) -> bool {
        match token { Token::Op(c) => *c != '%' && *c != '!', Token::Open => true, _ => false }
    }

    /// How tightly `text` holds together: by the loosest operator outside its parentheses. Empty slots count as numbers.
    fn binding(text: &str) -> Binding {
        let chars: Vec<char> = text.replace(PLACEHOLDER, "1").chars().collect();
        let tokens: Vec<Token> = scan(&chars, true).unwrap_or_default().into_iter().map(|(t, _)| t).collect();
        let mut loosest = Binding::Atom;
        let mut depth = 0;
        for (i, token) in tokens.iter().enumerate() {
            match token {
                Token::Open => depth += 1,
                Token::Close => depth -= 1,
                Token::Op(c) if depth == 0 => {
                    let unary = (*c == '-' || *c == '+') && (i == 0 || is_operator_like(&tokens[i - 1]));
                    let level = if unary { Binding::Negated } else {
                        match c { '+' | '-' => Binding::Sum, '*' | '/' => Binding::Product, '^' => Binding::Power, _ => Binding::Postfix }
                    };
                    loosest = loosest.min(level);
                }
                _ => {}
            }
        }
        loosest
    }

    /// Whether `inserted`, put between `before` and `after` (the rest of the expression on either side), needs
    /// parentheses to be worked out as one piece: `□ + □` before `^ 2` does, and so does anything looser than a product
    /// after `−` or `÷`.
    pub fn needs_parentheses(inserted: &str, before: &str, after: &str) -> bool {
        let tokens = |t: &str| -> Vec<Token> {
            let chars: Vec<char> = t.chars().collect();
            scan(&chars, true).unwrap_or_default().into_iter().map(|(t, _)| t).collect()
        };
        let (left, right) = (tokens(before), tokens(after));
        let mut needed = Binding::Sum;
        if let Some(Token::Op(c)) = left.last() {
            let unary = left.len() == 1 || is_operator_like(&left[left.len() - 2]);
            let wants = match c {
                '-' | '+' if unary => Binding::Negated,
                '+' => Binding::Sum,
                '-' | '*' => Binding::Product,
                '/' | '^' => Binding::Negated,
                _ => Binding::Sum,  // after `%` or `!` nothing reads anyway
            };
            needed = needed.max(wants);
        }
        if let Some(Token::Op(c)) = right.first() {
            let wants = match c { '^' => Binding::Postfix, '%' | '!' => Binding::Atom, '*' | '/' => Binding::Product, _ => Binding::Sum };
            needed = needed.max(wants);
        }
        binding(inserted) < needed
    }

    /// The tokens in `chars`, each with the characters it came from. A lenient scan skips what it can't read rather
    /// than giving up.
    fn scan(chars: &[char], lenient: bool) -> Option<Vec<(Token, std::ops::Range<usize>)>> {
        let mut tokens = Vec::new();
        let mut i = 0;
        while i < chars.len() {
            let c = chars[i];
            if c.is_whitespace() || "$€£¥".contains(c) { i += 1; continue; }
            if c.is_numeric() || (c == '.' && i + 1 < chars.len() && chars[i + 1].is_numeric()) {
                let mut j = i;
                let mut digits = String::new();
                while j < chars.len() {
                    let d = chars[j];
                    if d.is_numeric() || d == '.' {
                        digits.push(d);
                        j += 1;
                    } else if d == ',' && !digits.is_empty() && !digits.contains('.') && j + 3 < chars.len()
                        && chars[j + 1..=j + 3].iter().all(|c| c.is_numeric())
                        && (j + 4 >= chars.len() || !chars[j + 4].is_numeric()) {
                        j += 1;  // a thousands separator
                    } else {
                        break;
                    }
                }
                match digits.parse::<f64>() {
                    Ok(value) => tokens.push((Token::Number(value), i..j)),
                    Err(_) if !lenient => return None,
                    Err(_) => {}
                }
                i = j;
                continue;
            }
            if c.is_alphabetic() || c == '_' {
                let mut j = i;
                while j < chars.len() && (chars[j].is_alphabetic() || chars[j].is_numeric() || chars[j] == '_') { j += 1; }
                tokens.push((Token::Word(chars[i..j].iter().collect::<String>().to_lowercase()), i..j));
                i = j;
                continue;
            }
            let token = match c {
                '+' | '^' | '%' | '!' => Token::Op(c),
                '-' | '−' | '–' => Token::Op('-'),
                '*' | '×' | '·' => Token::Op('*'),
                '/' | '÷' => Token::Op('/'),
                '(' => Token::Open,
                ')' => Token::Close,
                _ => {
                    if !lenient { return None; }
                    i += 1;
                    continue;
                }
            };
            tokens.push((token, i..i + 1));
            i += 1;
        }
        Some(tokens)
    }

    pub fn evaluate(text: &str, variables: &HashMap<String, f64>) -> Option<f64> {
        let tokens = tokenize(text)?;
        if tokens.is_empty() { return None; }
        let mut parser = Parser { tokens: &tokens, variables, index: 0 };
        let value = parser.expression()?;
        (parser.index == tokens.len() && value.is_finite()).then_some(value)
    }

    struct Parser<'a> {
        tokens: &'a [Token],
        variables: &'a HashMap<String, f64>,
        index: usize,
    }

    impl Parser<'_> {
        fn next(&self) -> Option<&Token> { self.tokens.get(self.index) }

        fn expression(&mut self) -> Option<f64> {
            let mut value = self.term()?;
            while let Some(Token::Op(c @ ('+' | '-'))) = self.next().cloned() {
                self.index += 1;
                let rhs = self.term()?;
                value = if c == '+' { value + rhs } else { value - rhs };
            }
            Some(value)
        }

        fn term(&mut self) -> Option<f64> {
            let mut value = self.unary()?;
            while let Some(Token::Op(c @ ('*' | '/'))) = self.next().cloned() {
                self.index += 1;
                let rhs = self.unary()?;
                value = if c == '*' { value * rhs } else { value / rhs };
            }
            Some(value)
        }

        fn unary(&mut self) -> Option<f64> {
            if let Some(Token::Op(c @ ('-' | '+'))) = self.next().cloned() {
                self.index += 1;
                let value = self.unary()?;
                return Some(if c == '-' { -value } else { value });
            }
            self.power()
        }

        fn power(&mut self) -> Option<f64> {
            let base = self.postfix()?;
            if self.next() == Some(&Token::Op('^')) {
                self.index += 1;
                let exponent = self.unary()?;
                return Some(base.powf(exponent));
            }
            Some(base)
        }

        fn postfix(&mut self) -> Option<f64> {
            let mut value = self.primary()?;
            while let Some(Token::Op(c @ ('%' | '!'))) = self.next().cloned() {
                self.index += 1;
                value = if c == '%' { value / 100.0 } else { factorial(value)? };
            }
            Some(value)
        }

        fn primary(&mut self) -> Option<f64> {
            match self.next()?.clone() {
                Token::Number(value) => { self.index += 1; Some(value) }
                Token::Open => {
                    self.index += 1;
                    let value = self.expression()?;
                    if self.next() != Some(&Token::Close) { return None; }
                    self.index += 1;
                    Some(value)
                }
                Token::Word(_) => self.word_value(),
                _ => None,
            }
        }

        /// The longest run of words that names a variable, else a function call or a constant.
        fn word_value(&mut self) -> Option<f64> {
            let mut words = Vec::new();
            let mut j = self.index;
            while let Some(Token::Word(w)) = self.tokens.get(j) { words.push(w.clone()); j += 1; }
            for count in (1..=words.len()).rev() {
                if let Some(value) = self.variables.get(&words[..count].join(" ")) {
                    self.index += count;
                    return Some(*value);
                }
            }
            let word = words[0].clone();
            self.index += 1;
            if is_function(&word) && self.next() == Some(&Token::Open) {
                let argument = self.primary()?;
                return function(&word, argument);
            }
            constant(&word)
        }
    }
}

/// A widget's JSON with one of its options set (an action: core/README.md, "Where the engine ends"):
/// `key` is `direction`, or an option as `<group>.<name>` (`sum.endOfLine`, `count.mode`, `paste.overwrite`…), and
/// `value` its new value as JSON. The group's options are all written, as the apps' encoders write them, and keys this
/// version doesn't know are kept (format/NoteFormat.md, "Unknown data"). The JSON as it was when `key` or `value` can't
/// be read.
#[uniffi::export]
pub fn widget_with_option(widget: String, key: String, value: String) -> String {
    let (Ok(Json::Object(mut w)), Ok(value)) = (serde_json::from_str::<Json>(&widget), serde_json::from_str::<Json>(&value)) else { return widget };
    if key == "direction" {
        w.insert(key, value);
        return Json::Object(w).to_string();
    }
    let Some((group, name)) = key.split_once('.') else { return widget };
    let parsed = Widget::from_json(0, &Json::Object(w.clone()));
    let known = match group {
        "sum" => { let o = &parsed.sum; serde_json::json!({"endOfLine": o.end_of_line, "ignoreTables": o.ignore_tables, "ignoreCode": o.ignore_code,
            "ignoreQuotes": o.ignore_quotes, "ignoreHeadings": o.ignore_headings, "ignoreCollapsed": o.ignore_collapsed}) }
        "math" => { let o = &parsed.math; serde_json::json!({"fractions": o.fractions, "improper": o.improper, "ignoreHeadings": o.ignore_headings}) }
        "count" => {
            let o = &parsed.count;
            let mode = match o.mode { CountMode::Words => "words", CountMode::Characters => "characters", CountMode::Lines => "lines",
                CountMode::Sentences => "sentences", CountMode::Regex => "regex" };
            serde_json::json!({"mode": mode, "whitespace": o.whitespace, "punctuation": o.punctuation, "blankLines": o.blank_lines,
                "pattern": o.pattern, "ignoreCase": o.ignore_case, "ignoreHeadings": o.ignore_headings, "ignoreCode": o.ignore_code,
                "ignoreCollapsed": o.ignore_collapsed, "ignoreTables": o.ignore_tables})
        }
        "paste" => serde_json::json!({"overwrite": w.get("paste").and_then(|p| p.get("overwrite")).and_then(Json::as_bool).unwrap_or(false)}),
        _ => return widget,
    };
    let mut options = w.get(group).and_then(Json::as_object).cloned().unwrap_or_default();
    // Before modes a count had `characters`, and once `widgets`: options no longer written.
    if group == "count" { options.remove("characters"); options.remove("widgets"); }
    for (k, v) in known.as_object().unwrap() { options.insert(k.clone(), v.clone()); }
    options.insert(name.to_string(), value);
    if group == "paste" {
        // Going back and forth overwrites, at least once; how many times it's crossed goes when it stops.
        let back = options.get("backAndForth").and_then(Json::as_i64);
        match back {
            Some(n) => { options.insert("overwrite".into(), true.into()); options.insert("backAndForth".into(), n.max(1).into()); }
            None => { options.remove("backAndForth"); }
        }
        if back.is_none() || options.get("crossed").and_then(Json::as_i64).unwrap_or(0) == 0 { options.remove("crossed"); }
    }
    w.insert(group.to_string(), Json::Object(options));
    Json::Object(w).to_string()
}

/// A widget's JSON after a tap on its arrow (an action): in a note's text it turns the other way, up or down; in a table
/// cell (`in_cell`) it turns clockwise, down, left, up, right, except going back and forth, when it's right or left.
/// The JSON as it was when it can't be read, or the widget doesn't look any way.
#[uniffi::export]
pub fn widget_turned(widget: String, in_cell: bool) -> String {
    let Ok(json) = serde_json::from_str::<Json>(&widget) else { return widget };
    let w = Widget::from_json(0, &json);
    if !matches!(w.kind, Kind::Sum | Kind::Count | Kind::Math | Kind::Paste) { return widget; }
    let back_and_forth = json.get("paste").and_then(|p| p.get("backAndForth")).is_some_and(|v| !v.is_null());
    let next = match (in_cell, back_and_forth, w.direction) {
        (false, _, d) => if d.vertical() == Direction::Down { "up" } else { "down" },
        (true, true, Direction::Right) => "left",
        (true, true, _) => "right",
        (true, false, Direction::Down) => "left",
        (true, false, Direction::Left) => "up",
        (true, false, Direction::Up) => "right",
        (true, false, _) => "down",
    };
    widget_with_option(widget, "direction".into(), format!("\"{next}\""))
}

/// Whether `inserted`, put between `before` and `after` in a math line, needs parentheses to be worked out as one piece
/// (math's `@` operations: specs/features/math.md, "Editing math").
#[uniffi::export]
pub fn math_needs_parentheses(inserted: String, before: String, after: String) -> bool {
    expression::needs_parentheses(&inserted, &before, &after)
}

/// A number as math writes it: grouped with commas, with up to 10 decimals (a variable's value in the list of them).
#[uniffi::export]
pub fn format_number(value: f64) -> String { numbers::format(value, None, 10) }

#[cfg(test)]
mod tests {
    //! The Mac's widget engine checks (WidgetEngineTests, the engine parts of WidgetEditorTests and MathHelperTests, and
    //! Bugs7Tests.mathDeclaresWithColonEquals), as Android's `WidgetEngineTest` has them, with the same inputs and answers.
    use super::*;
    use super::expression as math;

    fn u(s: &str) -> Vec<u16> { s.encode_utf16().collect() }

    /// A widget line's kind and direction (`:sum ↑`), as pasted text spells it; `:paste` can't look both ways.
    fn widget_text(line: &str) -> Option<(Kind, Direction)> {
        let rest = line.strip_prefix(':')?;
        let (name, arrow) = rest.split_once(' ').unwrap_or((rest, ""));
        let kind = match name { "sum" => Kind::Sum, "count" | "wc" => Kind::Count, "math" => Kind::Math, "end" => Kind::End, "hr" => Kind::Hr, "paste" => Kind::Paste, _ => return None };
        let default = if matches!(kind, Kind::Sum | Kind::Count | Kind::Math) { Direction::Both } else { Direction::Down };
        let direction = match arrow { "" => default, "↓" => Direction::Down, "↑" => Direction::Up, "↕" if kind != Kind::Paste => Direction::Both, _ => return None };
        Some((kind, direction))
    }

    /// `text` with a widget in place of each line that spells one, as the Mac's `NoteDocument.makeWidgets` makes them.
    fn widgets(text: &str) -> (Vec<u16>, Vec<Widget>) {
        let s = u(text);
        let code = code_parser::fenced_blocks(&s);
        let mut out_text = Vec::new();
        let mut found = Vec::new();
        for para in crate::parse::paragraphs(&s) {
            let p = line_parser::parse(&s, para);
            let content = sub(&s, p.content());
            let w = if p.marker.is_none() && !code.iter().any(|b| b.contains(para.location)) { widget_text(&content) } else { None };
            match w {
                Some((kind, direction)) => {
                    found.push(Widget::new(out_text.len() + p.indent, kind, direction));
                    out_text.extend(&s[para.location..p.content_start()]);
                    out_text.push(0xFFFC);
                    out_text.extend(&s[p.content_end..para.end()]);
                }
                None => out_text.extend(&s[para.location..para.end()]),
            }
        }
        (out_text, found)
    }

    fn eval(s: &[u16], ws: &[Widget]) -> Results { evaluate(&Marked(s), ws, &BTreeMap::new(), &[]) }
    fn all(s: &[u16]) -> Span { Span::new(0, s.len()) }
    fn text_of(s: &[u16], r: Span) -> String { sub(s, r) }
    fn ev(t: &str) -> Option<f64> { math::evaluate(t, &HashMap::new()) }

    #[test]
    fn finds_standalone_numbers() {
        let s = u("rent 1,200.50 and 10-5, H2O v2 -3 .5 3kg");
        let values: Vec<f64> = numbers::find(&s, all(&s)).iter().map(|f| f.value).collect();
        assert_eq!(values, vec![1200.5, 10.0, 5.0, -3.0, 0.5, 3.0]);
    }

    #[test]
    fn numbers_are_found_as_the_pattern_finds_them() {
        let pattern = Regex::new(numbers::PATTERN).unwrap();
        let pieces = ["1", "23", "456", "7890", ",", ",123", ".", ".5", "-", "-3", " ", "a", "x2", "_", "½", "١", "H2O", "1,234,567", "12,34", ")", "kg", "−"];
        // Every string of up to four pieces drawn in order from a stream, the regex the reference.
        let mut seed: u64 = 7;
        for _ in 0..20_000 {
            let mut text = String::new();
            let count = 1 + (seed % 4) as usize;
            for _ in 0..count {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                text.push_str(pieces[(seed >> 33) as usize % pieces.len()]);
            }
            let s = u(&text);
            let offsets = utf16_offsets(&text);
            let expected: Vec<(Span, f64)> = pattern.find_iter(&text).map_while(Result::ok).filter_map(|m| {
                let value: f64 = m.as_str().replace(',', "").parse().ok()?;
                Some((Span::new(offsets[m.start()], offsets[m.end()] - offsets[m.start()]), value))
            }).collect();
            let found: Vec<(Span, f64)> = numbers::find(&s, all(&s)).into_iter().map(|f| (f.range, f.value)).collect();
            assert_eq!(found, expected, "{text:?}");
        }
    }

    #[test]
    fn sum_looks_down_to_end() {
        let (s, found) = widgets("above 100\n:sum ↓\n1\n2.5\n:end\n1000");
        let results = eval(&s, &found);
        assert_eq!(results.values[&found[0].location], "3.5");
        assert_eq!(results.highlights.len(), 2);
    }

    #[test]
    fn sum_looks_up() {
        let (s, found) = widgets("4\n:end\n1\n2\n:sum ↑\n100");
        assert_eq!(found[1].direction, Direction::Up);
        assert_eq!(eval(&s, &found).values[&found[1].location], "3");
    }

    #[test]
    fn numbers_know_which_sums_saw_them() {
        let (s, found) = widgets("5\n:sum ↑\n:sum ↓\n7\n:sum ↑");
        let results = eval(&s, &found);
        let sums: Vec<usize> = found.iter().map(|w| w.location).collect();
        assert_eq!(results.values[&found[2].location], "12");
        assert_eq!(results.highlights.iter().find(|h| text_of(&s, h.range) == "7").unwrap().sums, vec![sums[1], sums[2]]);
        assert_eq!(results.highlights.iter().find(|h| text_of(&s, h.range) == "5").unwrap().sums, vec![sums[0], sums[2]]);
    }

    #[test]
    fn sums_count_math_answers_as_numbers() {
        let evaluate_with = |text: &str, options: SumOptions| {
            let (s, found) = widgets(text);
            let with: Vec<Widget> = found.into_iter().map(|mut w| { if w.kind == Kind::Sum { w.sum = options.clone(); } w }).collect();
            let results = eval(&s, &with);
            (s, with, results)
        };
        let text = ":sum\n:math\n2 + 3 =\n10\n4 / 0 =\n1 + □ =\nx = 6\n7 * 2 =";
        let (s, found, results) = evaluate_with(text, SumOptions::default());
        assert_eq!(results.values[&found[0].location], "54");
        let numbers: Vec<String> = results.highlights.iter().map(|h| text_of(&s, h.range)).collect();
        assert!(numbers.contains(&"2".into()) && numbers.contains(&"3".into()) && numbers.contains(&"10".into()));
        let answer = results.answers.iter().find(|a| a.text == "5").unwrap();
        assert_eq!(results.answer_sums[&answer.location], vec![found[0].location]);
        let (_, end_found, end_results) = evaluate_with(text, SumOptions { end_of_line: true, ..Default::default() });
        assert_eq!(end_results.values[&end_found[0].location], "35");
        let (_, plain, plain_results) = evaluate_with("2.5 + 3 =\n:sum ↑\n:math ↑", SumOptions { end_of_line: true, ..Default::default() });
        assert_eq!(plain_results.values[&plain[0].location], "5.5");
        let (_, others, other_results) = evaluate_with("2 + 3 =\n:sum ↑", SumOptions::default());
        assert_eq!(other_results.values[&others[0].location], "5");
    }

    #[test]
    fn sum_options_choose_what_counts() {
        let total = |text: &str, options: SumOptions, tables: &BTreeMap<usize, Vec<Vec<String>>>| {
            let (s, found) = widgets(text);
            let with: Vec<Widget> = found.iter().map(|w| Widget { sum: options.clone(), ..w.clone() }).collect();
            evaluate(&Marked(&s), &with, tables, &[]).values.get(&found[0].location).cloned()
        };
        let none = BTreeMap::new();
        let text = ":sum\n3 apples 2\n7 pears\nrent 100.\n`5` and \"6\" and “8” 1";
        assert_eq!(total(text, SumOptions::default(), &none).unwrap(), "113");
        assert_eq!(total(text, SumOptions { end_of_line: true, ..Default::default() }, &none).unwrap(), "103");
        assert_eq!(total(text, SumOptions { ignore_code: false, ignore_quotes: false, ..Default::default() }, &none).unwrap(), "132");
        assert_eq!(total(":sum\nitem 4 `9`", SumOptions { end_of_line: true, ..Default::default() }, &none).unwrap(), "0");
        let table = ":sum\n1\n\u{FFFC}";
        let cells: BTreeMap<usize, Vec<Vec<String>>> = [(4, vec![vec!["10".into(), "x 20".into()], vec!["`30`".into(), "".into()]])].into();
        assert_eq!(total(table, SumOptions::default(), &cells).unwrap(), "1");
        assert_eq!(total(table, SumOptions { ignore_tables: false, ..Default::default() }, &cells).unwrap(), "31");
        assert_eq!(total(table, SumOptions { end_of_line: true, ignore_tables: false, ..Default::default() }, &cells).unwrap(), "31");
        let (s, _) = widgets(table);
        let sum = Widget { sum: SumOptions { ignore_tables: false, ..Default::default() }, ..Widget::new(0, Kind::Sum, Direction::Down) };
        let spots = evaluate(&Marked(&s), &[sum], &cells, &[]).table_highlights;
        assert_eq!(spots[&TableSpot { table: 4, row: 0, column: 0, range: Span::new(0, 2) }], vec![0]);
        assert_eq!(spots[&TableSpot { table: 4, row: 0, column: 1, range: Span::new(2, 2) }], vec![0]);
        assert_eq!(spots.len(), 2);
    }

    #[test]
    fn sums_leave_out_code_blocks() {
        let (s, found) = widgets(":sum\n1\n```\n20\n```\n300 `4`");
        assert_eq!(eval(&s, &found).values[&found[0].location], "301");
        let (t, maths) = widgets(":sum\n:math\n1 + 1 =\n```\n2 + 2 =\n```");
        assert_eq!(eval(&t, &maths).values[&maths[0].location], "4");
    }

    #[test]
    fn counts_words() {
        let (s, found) = widgets(":count\nThe quick brown fox.\n# jumps over\n:end\nnot these");
        assert_eq!(eval(&s, &found).values[&found[0].location], "6");
    }

    #[test]
    fn evaluates_expressions() {
        assert_eq!(ev("3+4"), Some(7.0));
        assert_eq!(ev("2 + 3 × 4"), Some(14.0));
        assert_eq!(ev("(2 + 3) * 4"), Some(20.0));
        assert_eq!(ev("-2^2"), Some(-4.0));
        assert_eq!(ev("2^3^2"), Some(512.0));
        assert_eq!(ev("200 * 15%"), Some(30.0));
        assert_eq!(ev("$1,200 / 4"), Some(300.0));
        assert_eq!(ev("sqrt(16) + abs(-2)"), Some(6.0));
        assert_eq!(ev("1/0"), None);
        assert_eq!(ev("3 +"), None);
        assert_eq!(math::evaluate("carrots", &[("carrots".to_string(), 4.0)].into()), Some(4.0));
        assert_eq!(math::evaluate("carrot price * 2", &[("carrot price".to_string(), 1.5)].into()), Some(3.0));
    }

    #[test]
    fn math_area_answers_and_assigns() {
        let (s, found) = widgets(":math\ncarrots := 4\nprice =\ncarrots =\nCarrots * 3 =\n3+4=\ntotal := carrots + 1 =\noops + 1 =\n5 / 0 =\nsqrt(-1) =\n3 + =\njust text\n:end\n1+1=");
        let results = eval(&s, &found);
        let texts: Vec<&str> = results.answers.iter().map(|a| a.text.as_str()).collect();
        assert_eq!(texts, vec!["err", "4", "12", "7", "5", "err", "err", "err", "err"]);
        assert_eq!(text_of(&s, Span::new(results.answers[1].location, 1)), "=");
    }

    #[test]
    fn formats_numbers() {
        assert_eq!(numbers::format(1234567.0, None, 10), "1,234,567");
        assert_eq!(numbers::format(0.1 + 0.2, None, 10), "0.3");
        assert_eq!(numbers::format(2.5, Some(2), 10), "2.50");
        assert_eq!(numbers::format(-0.0001, Some(2), 10), "0.00");
    }

    #[test]
    fn factorials() {
        assert_eq!(ev("5!"), Some(120.0));
        assert_eq!(ev("0!"), Some(1.0));
        assert_eq!(ev("3! + 1"), Some(7.0));
        assert_eq!(ev("(2+1)!"), Some(6.0));
        assert_eq!(ev("2 * 3!^2"), Some(72.0));
        assert_eq!(ev("-3!"), Some(-6.0));
        assert_eq!(ev("3!!"), Some(720.0));
        assert_eq!(ev("2.5!"), None);
        assert_eq!(ev("(-1)!"), None);
        assert_eq!(ev("171!"), None);
    }

    #[test]
    fn huge_and_tiny_answers_are_scientific() {
        assert_eq!(numbers::format_answer(123456789.0), "123,456,789");
        assert_eq!(numbers::format_answer(1e15), "1 × 10^15");
        assert_eq!(numbers::format_answer(-2.5e20), "-2.5 × 10^20");
        assert_eq!(numbers::format_answer(math::factorial(25.0).unwrap()), "1.5511 × 10^25");
        assert_eq!(numbers::format_answer(0.0001), "0.0001");
        assert_eq!(numbers::format_answer(0.000001234), "1.234 × 10^-6");
        assert_eq!(numbers::format_answer(9.99999e20), "1 × 10^21");
        assert_eq!(numbers::format_answer(0.0), "0");
        assert!((ev("1.5 × 10^25 / 10^24").unwrap() - 15.0).abs() < 1e-9);
    }

    #[test]
    fn fractions_when_they_are_exact() {
        assert_eq!(numbers::fraction(0.75, 10_000), Some((3, 4)));
        assert_eq!(numbers::fraction(-7.0 / 3.0, 10_000), Some((-7, 3)));
        assert_eq!(numbers::fraction(0.1 + 0.2, 10_000), Some((3, 10)));
        assert_eq!(numbers::fraction(2.0, 10_000), None);
        assert_eq!(numbers::fraction(std::f64::consts::PI, 10_000), None);
        assert_eq!(numbers::fraction(2f64.sqrt(), 10_000), None);
        let (s, found) = widgets(":math\n3 / 4 =\n1/3 + 1/6 =\n6 / 3 =\nsqrt(2) =\n3 + 1/4 =\n0 - 7/3 =");
        let texts = |ws: &[Widget]| eval(&s, ws).answers.iter().map(|a| a.text.clone()).collect::<Vec<_>>();
        assert_eq!(texts(&found)[..5], ["0.75", "0.5", "2", "1.4142135624", "3.25"]);
        let fractions = texts(&[Widget { math: MathOptions { fractions: true, ..Default::default() }, ..found[0].clone() }]);
        assert_eq!(fractions[..5], ["0.75 (3/4)", "0.5 (1/2)", "2", "1.4142135624", "3.25 (3 + 1/4)"]);
        assert!(fractions[5].ends_with(" (-2 - 1/3)"));
        let improper = texts(&[Widget { math: MathOptions { fractions: true, improper: true, ..Default::default() }, ..found[0].clone() }]);
        assert_eq!(improper[4], "3.25 (13/4)");
    }

    #[test]
    fn options_are_set_keeping_what_this_version_does_not_know() {
        let set = |w: &str, k: &str, v: &str| serde_json::from_str::<Json>(&widget_with_option(w.into(), k.into(), v.into())).unwrap();
        let w = set(r#"{"location": 3, "kind": "count", "direction": "both", "future": 1, "count": {"characters": true, "later": "x"}}"#, "count.mode", r#""lines""#);
        assert_eq!(w["count"]["mode"], "lines");
        assert_eq!((w["count"]["later"].clone(), w["future"].clone(), w["location"].clone()), (Json::from("x"), Json::from(1), Json::from(3)));
        assert!(w["count"].get("characters").is_none() && w["count"]["whitespace"] == true);
        assert_eq!(set(r#"{"kind": "sum"}"#, "direction", r#""up""#)["direction"], "up");
        assert_eq!(set(r#"{"kind": "sum"}"#, "sum.endOfLine", "true")["sum"], serde_json::json!({"endOfLine": true, "ignoreTables": true,
            "ignoreCode": true, "ignoreQuotes": true, "ignoreHeadings": false, "ignoreCollapsed": false}));
        // Back and forth overwrites; stopping it takes how often it's crossed with it.
        let p = set(r#"{"kind": "paste", "paste": {"overwrite": false}}"#, "paste.backAndForth", "0");
        assert_eq!(p["paste"], serde_json::json!({"overwrite": true, "backAndForth": 1}));
        let p = set(r#"{"kind": "paste", "paste": {"overwrite": true, "backAndForth": 3, "crossed": 2}}"#, "paste.backAndForth", "null");
        assert_eq!(p["paste"], serde_json::json!({"overwrite": true}));
        // Resetting its position (crossed none) leaves no `crossed` at all.
        let p = set(r#"{"kind": "paste", "paste": {"overwrite": true, "backAndForth": 3, "crossed": 2}}"#, "paste.crossed", "null");
        assert_eq!(p["paste"], serde_json::json!({"overwrite": true, "backAndForth": 3}));
        assert_eq!(widget_with_option("not json".into(), "direction".into(), "1".into()), "not json");
    }

    #[test]
    fn a_tap_on_the_arrow_turns_a_widget() {
        let turned = |w: &str, cell: bool| serde_json::from_str::<Json>(&widget_turned(w.into(), cell)).unwrap()["direction"].clone();
        assert_eq!(turned(r#"{"kind": "sum", "direction": "both"}"#, false), "up");
        assert_eq!(turned(r#"{"kind": "paste", "direction": "up"}"#, false), "down");
        let order: Vec<Json> = ["down", "left", "up", "right"].iter().map(|d| turned(&format!(r#"{{"kind": "paste", "direction": "{d}"}}"#), true)).collect();
        assert_eq!(order, ["left", "up", "right", "down"]);
        assert_eq!(turned(r#"{"kind": "paste", "direction": "right", "paste": {"overwrite": true, "backAndForth": 3}}"#, true), "left");
        assert_eq!(turned(r#"{"kind": "paste", "direction": "left", "paste": {"overwrite": true, "backAndForth": 3}}"#, true), "right");
        assert_eq!(widget_turned(r#"{"kind": "hr"}"#.into(), false), r#"{"kind": "hr"}"#);
    }

    #[test]
    fn widgets_read_from_json() {
        let w = Widget::from_json(3, &serde_json::json!({"kind": "wc", "direction": "up", "count": {"characters": true}}));
        assert_eq!((w.kind, w.direction, w.count.mode), (Kind::Count, Direction::Up, CountMode::Characters));
        let w = Widget::from_json(0, &serde_json::json!({"kind": "sum", "sum": {"endOfLine": true}}));
        assert_eq!((w.direction, w.sum.end_of_line, w.sum.ignore_tables), (Direction::Both, true, true));
        assert_eq!(Widget::from_json(0, &serde_json::json!({"kind": "graph"})).kind, Kind::Unknown);
    }

    #[test]
    fn counts_reach_into_tables_not_widgets() {
        let s = u("a\u{FFFC}b c\n\u{FFFC}\nHidden line\nlast");
        let tables: BTreeMap<usize, Vec<Vec<String>>> = [(6, vec![vec!["two words".into(), "x".into()], vec!["one\nmore line".into()]])].into();
        let folded = [Span::new(8, 12)];
        let c = |o: CountOptions| count(&Marked(&s), all(&s), &o, &tables, &[], &folded);
        assert_eq!(c(CountOptions { mode: CountMode::Characters, ignore_collapsed: true, ignore_tables: true, ..Default::default() }), Some(8));
        assert_eq!(c(CountOptions { mode: CountMode::Words, ignore_tables: true, ..Default::default() }), Some(6));
        assert_eq!(c(CountOptions { mode: CountMode::Words, ..Default::default() }), Some(12));
        assert_eq!(c(CountOptions { mode: CountMode::Words, ignore_collapsed: true, ..Default::default() }), Some(10));
        assert_eq!(c(CountOptions { mode: CountMode::Lines, blank_lines: true, ignore_tables: true, ..Default::default() }), Some(3));
        assert_eq!(c(CountOptions { mode: CountMode::Lines, ..Default::default() }), Some(7));
        assert_eq!(c(CountOptions { mode: CountMode::Regex, pattern: "line".into(), ..Default::default() }), Some(2));
    }

    #[test]
    fn count_modes() {
        let s = u("# Title\nOne. Two, `three`!\n\n```\ncode line\n```\nfour cats Cat");
        let c = |o: CountOptions| count(&Marked(&s), all(&s), &o, &BTreeMap::new(), &[], &[]);
        let regex = |p: &str, ignore_case: bool| CountOptions { mode: CountMode::Regex, pattern: p.into(), ignore_case, ..Default::default() };
        assert_eq!(c(CountOptions { mode: CountMode::Lines, ..Default::default() }), Some(6));
        assert_eq!(c(CountOptions { mode: CountMode::Lines, blank_lines: true, ..Default::default() }), Some(7));
        assert_eq!(c(CountOptions { mode: CountMode::Lines, ignore_headings: true, ignore_code: true, ..Default::default() }), Some(2));
        assert_eq!(c(CountOptions { mode: CountMode::Sentences, ..Default::default() }), Some(5));
        assert_eq!(c(CountOptions { mode: CountMode::Words, ignore_code: true, ..Default::default() }), Some(6));
        assert_eq!(c(CountOptions { mode: CountMode::Characters, whitespace: false, punctuation: false, ignore_headings: true, ignore_code: true, ..Default::default() }), Some(17));
        assert_eq!(c(regex("cat", false)), Some(1));
        assert_eq!(c(regex("cat", true)), Some(2));
        assert_eq!(c(regex(r"^\w+", false)), Some(4));
        assert_eq!(c(regex("x*", false)), Some(0));
        assert_eq!(c(regex("(", false)), None);
        assert_eq!(c(CountOptions { mode: CountMode::Regex, ..Default::default() }), None);
    }

    #[test]
    fn word_count_can_count_characters() {
        let (s, found) = widgets(":count\n# Big day\n• two words\n\t[ ] ok :sum");
        let value = |o: CountOptions| eval(&s, &[Widget { count: o, ..found[0].clone() }]).values[&0].clone();
        assert_eq!(value(CountOptions::default()), "6");
        assert_eq!(value(CountOptions { mode: CountMode::Characters, ..Default::default() }), "23");
        assert_eq!(value(CountOptions { mode: CountMode::Characters, whitespace: false, ..Default::default() }), "20");
    }

    #[test]
    fn sums_and_math_can_ignore_headings() {
        let (s, found) = widgets(":sum\n# 5 =\n3");
        assert_eq!(eval(&s, &found).values[&found[0].location], "8");
        let ignoring = Widget { sum: SumOptions { ignore_headings: true, ..Default::default() }, ..found[0].clone() };
        assert_eq!(eval(&s, &[ignoring]).values[&found[0].location], "3");
        let (m, maths) = widgets(":math\n# 1 + 1 =\n2 + 2 =");
        let texts = |ws: &[Widget]| eval(&m, ws).answers.iter().map(|a| a.text.clone()).collect::<Vec<_>>();
        assert_eq!(texts(&maths), ["4"]);
        assert_eq!(texts(&[Widget { math: MathOptions { ignore_headings: false, ..Default::default() }, ..maths[0].clone() }]), ["2", "4"]);
    }

    #[test]
    fn directions_set_what_a_sum_sees() {
        let (s, found) = widgets("1\n:end\n5\n:sum\n7");
        let sum = found[1].clone();
        assert_eq!(sum.direction, Direction::Both);
        assert_eq!(eval(&s, &found).values[&sum.location], "12");
        assert_eq!(eval(&s, &[found[0].clone(), Widget { direction: Direction::Up, ..sum.clone() }]).values[&sum.location], "5");
        assert_eq!(eval(&s, &[found[0].clone(), Widget { direction: Direction::Down, ..sum.clone() }]).values[&sum.location], "7");
    }

    #[test]
    fn finds_the_numbers_math_works_with() {
        let (s, found) = widgets(":math\nx := 2 + 1,200.5\nnote 5 here\nmeeting at 3 = fun\nx * 4 =\n□ + 7 =\n:end\n8 + 9 =");
        let results = eval(&s, &found);
        let terms: Vec<String> = results.terms.iter().map(|t| text_of(&s, t.range)).collect();
        assert_eq!(terms, ["x", "2", "1,200.5", "x", "4", "□", "7"]);
        assert_eq!(results.terms.iter().map(|t| t.is_placeholder).collect::<Vec<_>>(), [false, false, false, false, false, true, false]);
        assert_eq!(results.answers.iter().map(|a| a.text.as_str()).collect::<Vec<_>>(), ["4,810"]);
        assert_eq!(results.math_areas.len(), 1);
        assert_eq!(math::number_ranges("x2 + €3.5 ÷ (10)"), [Span::new(6, 3), Span::new(13, 2)]);
    }

    #[test]
    fn variables_are_terms_too() {
        let (s, found) = widgets(":math\nhourly rate := 20\nx := 3\nx := x + 1\nHourly Rate * x2 + sqrt(x) + pi + y =\n");
        let terms: Vec<String> = eval(&s, &found).terms.iter().map(|t| text_of(&s, t.range)).collect();
        assert_eq!(terms, ["hourly rate", "20", "x", "3", "x", "x", "1", "Hourly Rate", "x"]);
    }

    #[test]
    fn math_declares_with_colon_equals() {
        let (s, found) = widgets(":math\nfoo, bar, baz := 1, 2, 3\nfoo + bar * baz =\nw, h := 1,200, 2 * foo\nw / h =\nx, y := y, x =\na, b := 1, 2, 3\nq = 5\nq =\nc, d := 1,2 =\ne := □\nf, g := 4, \n");
        let results = eval(&s, &found);
        assert_eq!(results.answers.iter().map(|a| a.text.as_str()).collect::<Vec<_>>(), ["7", "600", "err", "err", "err", "1, 2"]);
        assert_eq!(results.variables.iter().map(|v| v.name.as_str()).collect::<Vec<_>>(), ["foo", "bar", "baz", "w", "h", "c", "d", "f"]);
        let text = String::from_utf16_lossy(&s);
        let line = text[..text.find("foo, bar, baz := 1, 2, 3").unwrap()].encode_utf16().count();
        for (offset, length) in [(0, 3), (5, 3), (10, 3), (17, 1), (20, 1), (23, 1)] {
            assert!(results.terms.iter().any(|t| t.range == Span::new(line + offset, length) && !t.is_placeholder));
        }
        let values = u("x, y := 1,200, max(1, 2)");
        let parsed = MathLine::new(&values, Span::new(0, values.len()));
        assert!(parsed.is_declaration && parsed.names.len() == 2 && !parsed.asks);
        assert_eq!(parsed.values.iter().map(|v| text_of(&values, *v)).collect::<Vec<_>>(), ["1,200", "max(1, 2)"]);
    }

    #[test]
    fn operations_know_when_they_need_parentheses() {
        assert!(math::needs_parentheses("□ + □", "", " ^ 2"));
        assert!(!math::needs_parentheses("sqrt(□)", "", " ^ 2"));
        assert!(math::needs_parentheses("□ + □", "10 − ", ""));
        assert!(!math::needs_parentheses("□ × □", "10 − ", ""));
        assert!(!math::needs_parentheses("□ + □", "10 + ", ""));
        assert!(math::needs_parentheses("□ × □", "8 ÷ ", ""));
        assert!(math::needs_parentheses("□ + □", "", "!"));
        assert!(!math::needs_parentheses("□!", "", " ^ 2"));
    }
}
