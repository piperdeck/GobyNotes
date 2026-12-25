//! Editing math (specs/features/math.md, "Editing math"): empty boxes for `:=`, commas keeping names and values in step,
//! Tab between the numbers, the list of operations, variables' names offered, and renaming a variable everywhere. The
//! Mac's `MathOperations.swift`, `NoteTextView+MathDeclarations.swift` and the math parts of `NoteTextView+Widgets.swift`.
//! What math works out is `widgets.rs`'s.

use super::content::{Content, LineData};
use super::{Editor, Run};
use crate::parse::Span;
use crate::widgets::{self, Kind, MathLine, PLACEHOLDER, Results, Variable, Widget, expression, numbers};
use serde_json::Value as Json;
use std::collections::HashMap;

const SLOT: u16 = PLACEHOLDER as u16;
const COMMA: u16 = ',' as u16;

/// What math can do, offered in its list: what's put in, with `□` for each number, its name, and what it's found by.
const OPERATIONS: [(&str, &str, &[&str]); 21] = [
    ("□ + □", "Add", &["add", "plus", "sum"]),
    ("□ − □", "Subtract", &["subtract", "minus", "difference", "less"]),
    ("□ × □", "Multiply", &["multiply", "times", "product"]),
    ("□ ÷ □", "Divide", &["divide", "over", "quotient"]),
    ("□^□", "Power", &["power", "exponent", "raise"]),
    ("□^2", "Square", &["square", "squared"]),
    ("sqrt(□)", "Square root", &["sqrt", "square root", "root"]),
    ("□% × □", "Percent of", &["percent", "percentage"]),
    ("□!", "Factorial", &["factorial"]),
    ("(□)", "Parentheses", &["parentheses", "brackets", "group"]),
    ("abs(□)", "Absolute value", &["abs", "absolute value"]),
    ("round(□)", "Round", &["round"]),
    ("floor(□)", "Round down", &["floor", "round down"]),
    ("ceil(□)", "Round up", &["ceil", "ceiling", "round up"]),
    ("ln(□)", "Natural log", &["ln", "natural log", "logarithm"]),
    ("log(□)", "Log base 10", &["log", "logarithm"]),
    ("exp(□)", "e to the power", &["exp", "exponential", "e"]),
    ("sin(□)", "Sine (radians)", &["sin", "sine"]),
    ("cos(□)", "Cosine (radians)", &["cos", "cosine"]),
    ("tan(□)", "Tangent (radians)", &["tan", "tangent"]),
    ("pi", "Pi", &["pi"]),
];

/// The operations any word of whose name or keywords starts with `query`: what each puts in, and its name.
pub fn operations(query: &str) -> Vec<(&'static str, &'static str)> {
    let query = query.to_lowercase();
    let found = |phrase: &str| phrase.starts_with(&query) || phrase.split(' ').any(|w| w.starts_with(&query));
    OPERATIONS.iter().filter(|(_, name, keys)| found(&name.to_lowercase()) || keys.iter().any(|k| found(k)))
        .map(|(template, name, _)| (*template, *name)).collect()
}

/// The note as the widgets read it: each line's text without its tabs, and its heading level.
struct Source<'a> { c: &'a Content, text: Vec<u16> }

impl widgets::Lines for Source<'_> {
    fn text(&self) -> &[u16] { &self.text }
    fn line(&self, paragraph: Span) -> widgets::Line {
        let k = self.c.line_of(paragraph.location);
        let start = self.c.content_start(k);
        widgets::Line { paragraph, content: Span::new(start, self.c.end(k) - start), heading: self.c.lines[k].heading() }
    }
    fn fenced_blocks(&self) -> Vec<Span> {
        self.c.fenced_blocks().into_iter().map(|(a, b)| Span::new(self.c.start(a), self.c.next(b) - self.c.start(a))).collect()
    }
}

fn string(text: &[u16]) -> String { String::from_utf16_lossy(text) }

fn is_word(c: char) -> bool { c.is_alphanumeric() || c == '_' }

impl Editor {
    /// What the note's math works out: answers, variables, terms (numbers, names and empty boxes) and areas. Nothing
    /// when it has no math.
    /// shortcut: worked out for the whole note after each change; only what a change touched, when that shows in typing.
    pub fn math(&self) -> Results { self.worked_out.borrow_mut().get_or_insert_with(|| self.work_out()).clone() }

    fn work_out(&self) -> Results {
        let c = &self.content;
        // (Asked for with each keystroke, so without reading what other widgets hold.)
        let found: Vec<Widget> = c.objects.iter().filter(|(_, o)| o.list == "widgets" && matches!(o.json.get("kind").and_then(Json::as_str), Some("math" | "end")))
            .map(|(at, o)| Widget::from_json(*at, &Json::Object(o.json.clone())))
            .collect();
        if !found.iter().any(|w| w.kind == Kind::Math) { return Results::default(); }
        // Line breaks inside a line are spaces to math, as to every widget.
        let text = c.text.iter().map(|ch| if *ch == super::content::LINE_BREAK { ' ' as u16 } else { *ch }).collect();
        widgets::evaluate(&Source { c, text }, &found, &Default::default(), &[])
    }

    /// The math area the line holding `at` is in.
    fn math_area(&self, math: &Results, at: usize) -> Option<Span> {
        let c = &self.content;
        let start = c.start(c.line_of(at));
        if self.is_line_object_at(start) { return None; }
        math.math_areas.iter().copied().find(|a| a.contains(start) || (start == a.end() && start == c.text.len()))
    }

    /// The line `sel` is in, all of it in the line's text, when that's in a math area and not in code.
    fn math_line(&self, sel: Span) -> Option<(usize, MathLine)> {
        let c = &self.content;
        let line = c.line_of(sel.location);
        let start = c.content_start(line);
        if sel.location < start || sel.end() > c.end(line) || c.is_in_code(line) { return None; }
        self.math_area(&self.math(), sel.location)?;
        Some((line, MathLine::new(&c.text, Span::new(start, c.end(line) - start))))
    }

    /// Whether an operation can go in place of `sel`.
    pub fn takes_operation(&self, sel: Span) -> bool { self.math_line(sel).is_some() }

    /// Replaces each range (in the text's order, none overlapping) with its text.
    fn replace_all(&mut self, edits: Vec<(Span, String)>) {
        for (range, text) in edits.into_iter().rev() {
            let text: Vec<u16> = text.encode_utf16().collect();
            if range.length > 0 || !text.is_empty() { self.insert(range, &text, None, LineData::default()); }
        }
    }

    // MARK: Setting variables

    /// Typing in `names := values`, when it does more than put the character in.
    pub(super) fn type_in_math(&mut self, typed: u16, sel: Span) -> Option<(Span, Run)> {
        if self.several { return None; }
        let is = |c: char| typed == c as u16;
        if is('=') { self.complete_assignment(sel) }
        else if is(',') { self.type_comma(sel) }
        // A space typed with an empty box selected (`, □`) is the one before it, which is there already.
        else if is(' ') && sel.length == 1 && self.content.text[sel.location] == SLOT && sel.location > 0
            && [' ' as u16, '\t' as u16].contains(&self.content.text[sel.location - 1]) && self.math_line(sel).is_some() { Some((sel, Run::Typing)) }
        else { None }
    }

    /// `=` typed after `:` at the end of a line: an empty box for each name's value, the first selected.
    fn complete_assignment(&mut self, sel: Span) -> Option<(Span, Run)> {
        let at = sel.location;
        if sel.length > 0 || at == 0 || self.content.text[at - 1] != ':' as u16 { return None; }
        let (line, _) = self.math_line(sel)?;
        let c = &self.content;
        let (start, rest) = (c.content_start(line), Span::new(at, c.end(line) - at));
        if at == start || MathLine::trimmed(&c.text, rest).length > 0 { return None; }
        let names = MathLine::split(&c.text, Span::new(start, at - 1 - start), false);
        if names.iter().all(|n| n.length == 0) { return None; }
        let slots = vec![PLACEHOLDER.to_string(); names.len()].join(", ");
        self.replace_all(vec![(rest, format!("= {slots}"))]);
        Some((Span::new(at + 2, 1), Run::Typing))
    }

    /// Which of a line's names `at` is in: one more for each comma before it.
    fn name_index(&self, line: usize, at: usize) -> usize {
        self.content.text[self.content.content_start(line)..at].iter().filter(|c| **c == COMMA).count()
    }

    /// A comma among the names adds a name (an empty box, selected, unless it splits one) and a box for its value after
    /// the matching one. Among the values, one typed just before the comma that's there goes on to the next value.
    fn type_comma(&mut self, sel: Span) -> Option<(Span, Run)> {
        if sel.length > 0 { return None; }
        let (k, line) = self.math_line(sel)?;
        let assignment = line.assignment?;
        let at = sel.location;
        if at <= assignment.location {
            let index = self.name_index(k, at);
            let rest_of_name = at >= line.names[index].end();
            let mut edits = vec![(sel, if rest_of_name { format!(", {PLACEHOLDER}") } else { ", ".into() })];
            if let Some(value) = line.values.get(index).or(line.values.last()) { edits.push((Span::new(value.end(), 0), format!(", {PLACEHOLDER}"))); }
            self.replace_all(edits);
            return Some((Span::new(at + 2, rest_of_name as usize), Run::Typing));
        }
        let next = line.values.iter().position(|v| v.location > at).filter(|n| *n > 0 && line.values[n - 1].end() <= at && at >= assignment.end())?;
        let text = &self.content.text;
        let value = line.values[next];
        if string(&text[at..value.location]).trim() != "," { return None; }
        let is_slot = value.length == 1 && text[value.location] == SLOT;
        Some((Span::new(value.location, is_slot as usize), Run::Typing))
    }

    /// Deleting a comma among the names (or an empty box there, with the comma before it) joins the names either side,
    /// and takes away an empty box among their values. When those are all filled in they stay, and the line shows
    /// `err` until one goes.
    pub(super) fn delete_in_math(&mut self, sel: Span, forward: bool) -> Option<(Span, Run)> {
        if self.several { return None; }
        let mut range = if sel.length > 0 { sel } else if forward { Span::new(sel.location, 1) } else { Span::new(sel.location.checked_sub(1)?, 1) };
        let text = &self.content.text;
        if range.end() > text.len() || !text[range.location..range.end()].iter().any(|c| *c == COMMA || *c == SLOT) { return None; }
        let (k, line) = self.math_line(range)?;
        if range.end() > line.assignment?.location { return None; }
        let is_empty = |v: &Span| v.length == 0 || (v.length == 1 && text[v.location] == SLOT);
        // An empty box goes with the comma before it.
        if let Some(slot) = line.names.iter().position(|n| *n == range) && slot > 0 && is_empty(&range) {
            let before = line.names[slot - 1].end();
            range = Span::new(before, range.end() - before);
        }
        let commas = text[range.location..range.end()].iter().filter(|c| **c == COMMA).count();
        if commas == 0 { return None; }
        // Of the values of the names joined (there may be fewer than names), as many empty ones go as commas did.
        let first = self.name_index(k, range.location);
        let joined: Vec<usize> = (first..=first + commas).filter(|i| *i < line.values.len()).collect();
        let mut dropped = Vec::new();
        for &i in joined.iter().rev() {
            if dropped.len() < commas && joined.len() - dropped.len() > 1 && is_empty(&line.values[i]) { dropped.push(i); }
        }
        let mut edits = vec![(range, String::new())];
        if let (false, Some(a), Some(b)) = (dropped.is_empty(), line.values.first(), line.values.last()) {
            let kept: Vec<String> = line.values.iter().enumerate().filter(|(i, _)| !dropped.contains(i))
                .map(|(_, v)| string(&text[v.location..v.end()])).collect();
            edits.push((Span::new(a.location, b.end() - a.location), kept.join(", ")));
        }
        self.replace_all(edits);
        Some((Span::new(range.location, 0), Run::Deleting))
    }

    // MARK: Tab

    /// Where Tab goes from `sel` in a math area: the next (or previous) number or name, when the selection is on one or
    /// its line has an empty box. While the area has boxes, they're all it visits. None: Tab indents.
    pub(super) fn next_math_term(&self, sel: Span, forward: bool) -> Option<Span> {
        let math = self.math();
        let area = self.math_area(&math, sel.location)?;
        let terms: Vec<_> = math.terms.iter().filter(|t| area.contains(t.range.location)).collect();
        let c = &self.content;
        let line = c.line_of(sel.location);
        let on_term = terms.iter().any(|t| t.range == sel || (sel.length == 0 && sel.location >= t.range.location && sel.location <= t.range.end()));
        if !on_term && !terms.iter().any(|t| t.is_placeholder && c.line_of(t.range.location) == line) { return None; }
        let slots = terms.iter().any(|t| t.is_placeholder);
        let candidates: Vec<Span> = terms.iter().filter(|t| t.is_placeholder || !slots).map(|t| t.range).collect();
        if forward { candidates.iter().find(|r| r.location >= sel.end() && **r != sel).or(candidates.first()).copied() }
        else { candidates.iter().rev().find(|r| r.end() <= sel.location && **r != sel).or(candidates.last()).copied() }
    }

    // MARK: Operations

    /// The `@` (and letters) typed before a caret at `at`, when it may open the list of operations: not right after a
    /// letter or digit (an email address).
    pub(super) fn typed_operation(&self, at: usize) -> Option<(Span, String)> {
        let c = &self.content;
        let start = c.content_start(c.line_of(at));
        let mut mark = at;
        while mark > start && char::from_u32(c.text[mark - 1] as u32).is_some_and(char::is_alphabetic) { mark -= 1; }
        if mark == start || c.text[mark - 1] != '@' as u16 || at - mark > 16 { return None; }
        let mark = mark - 1;
        if mark > start && char::from_u32(c.text[mark - 1] as u32).is_none_or(|p| is_word(p) || p == '.' || p == '@') { return None; }
        let query = string(&c.text[mark + 1..at]);
        if operations(&query).is_empty() || self.math_line(Span::new(at, 0)).is_none() { return None; }
        Some((Span::new(mark, at - mark), query))
    }

    /// Puts the operation in place of `range`, its first box selected. `wrapping`: what's there goes in that box.
    /// Otherwise a number or name just before takes it. It gets parentheses where it needs them to be worked out as one
    /// piece, and ` =` at the end of a line with none.
    pub(super) fn insert_operation(&mut self, name: &str, range: Span, wrapping: bool) -> Option<(Span, Run)> {
        let template = OPERATIONS.iter().find(|(_, n, _)| *n == name).map(|(t, _, _)| *t);
        let (Some(template), Some((line, _))) = (template, self.math_line(range)) else { self.beep(); return Some((range, Run::Alone)) };
        let c = &self.content;
        let before = string(&c.text[c.content_start(line)..range.location]);
        let after = string(&c.text[range.end()..c.end(line)]);
        let mut range = range;
        let mut text = template.to_string();
        let trimmed = before.trim_end();
        let spaced = trimmed.len() < before.len();
        if wrapping && range.length > 0 {
            let inside = string(&c.text[range.location..range.end()]);
            text = if text.contains(PLACEHOLDER) { text.replacen(PLACEHOLDER, &inside, 1) } else { format!("{inside} × {text}") };
        } else if trimmed.chars().next_back().is_some_and(|l| l.is_alphanumeric() || ")!%_π□".contains(l)) {
            match text.strip_prefix(PLACEHOLDER).map(String::from) {
                Some(rest) if rest.starts_with(' ') => text = if spaced { rest[1..].into() } else { rest },
                Some(rest) => {
                    // `12 @` and Factorial is `12!`.
                    let spaces = before.encode_utf16().count() - trimmed.encode_utf16().count();
                    range = Span::new(range.location - spaces, range.length + spaces);
                    text = rest;
                }
                None => text = format!("{}× {text}", if spaced { "" } else { " " }),
            }
        }
        // (Not what carries on from a number before it, as in `12 + □`.)
        if text.trim_start().chars().next().is_some_and(|f| !"+−×÷^!%".contains(f)) {
            let left = before.rsplit('=').next().unwrap_or("");
            let right = after.split('=').next().unwrap_or("");
            if expression::needs_parentheses(&text, left, right) { text = format!("({text})"); }
        }
        let length = |s: &str| s.encode_utf16().count();
        let body = length(&text);
        if after.trim().is_empty() && !before.contains('=') && !after.contains('=') { text.push_str(" ="); }
        let selection = match text.find(PLACEHOLDER) {
            Some(i) => Span::new(range.location + length(&text[..i]), 1),
            None => Span::new(range.location + body, 0),
        };
        self.replace_all(vec![(range, text)]);
        Some((selection, Run::Alone))
    }

    // MARK: Variables

    /// The variables set above a caret at `at` in its math area that match the name being typed there, with their
    /// latest values, and what's typed. A name can be several words, so the longest typed run that matches wins.
    pub(super) fn typed_variable(&self, at: usize) -> Option<(Span, String, Vec<Variable>)> {
        let c = &self.content;
        let line = c.line_of(at);
        let start = c.content_start(line);
        if at <= start || at > c.end(line) { return None; }
        let typed: Vec<char> = string(&c.text[start..at]).chars().collect();
        if !is_word(*typed.last()?) || string(&c.text[at..c.end(line)]).chars().next().is_some_and(is_word) { return None; }
        let mut known: Vec<Variable> = Vec::new();
        for v in self.math().variables {
            if v.line >= c.start(line) || c.start(line) < v.area.location || c.start(line) > v.area.end() { continue; }
            match known.iter_mut().find(|k| k.key() == v.key()) { Some(k) => k.value = v.value, None => known.push(v) }
        }
        if known.is_empty() { return None; }
        let run = typed.iter().rposition(|ch| !is_word(*ch) && *ch != ' ').map_or(0, |i| i + 1);
        for first in run..typed.len() {
            if !(typed[first].is_alphabetic() || typed[first] == '_') || (first > 0 && is_word(typed[first - 1])) { continue; }
            let query: String = typed[first..].iter().collect();
            let key = query.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
            let matches: Vec<Variable> = known.iter().filter(|v| v.key().starts_with(&key) && v.key() != key).cloned().collect();
            if matches.is_empty() { continue; }
            let n = query.encode_utf16().count();
            return Some((Span::new(at - n, n), query, matches));
        }
        None
    }

    /// The variables offered at a caret at `at`: each name, and its value as it's written.
    pub fn variables(&self, at: usize) -> Vec<(String, String)> {
        self.typed_variable(at).map(|(_, _, v)| v.into_iter().map(|v| (v.name, numbers::format(v.value, None, 10))).collect()).unwrap_or_default()
    }

    /// Where the variable whose name `sel` selects, on a line that sets it, is in its math area: `sel`, then everywhere
    /// else it's set or used. Empty unless exactly such a name is selected and it's used elsewhere.
    pub fn variable_uses(&self, sel: Span) -> Vec<Span> { self.find_uses(sel).unwrap_or_default() }

    fn find_uses(&self, sel: Span) -> Option<Vec<Span>> {
        let c = &self.content;
        if sel.length == 0 || sel.end() > c.text.len() { return None; }
        let read = |k: usize| MathLine::new(&c.text, Span::new(c.content_start(k), c.end(k) - c.content_start(k)));
        let key_of = |r: Span| expression::variable_name(&string(&c.text[r.location..r.end()]));
        let line = c.line_of(sel.location);
        let set = read(line);
        if !set.is_declaration || !set.names.contains(&sel) { return None; }
        let key = key_of(sel)?;
        let math = self.math();
        let area = math.variables.iter().find(|v| v.line == c.start(line) && v.key() == key)?.area;
        // Every variable in the area, so a longer name (`unit price`) isn't taken for a shorter one.
        let known: HashMap<String, f64> = math.variables.iter().filter(|v| v.area == area).map(|v| (v.key(), v.value)).collect();
        let uses = |piece: Span| -> Vec<Span> {
            expression::term_ranges(&string(&c.text[piece.location..piece.end()]), &known).into_iter()
                .map(|t| Span::new(piece.location + t.location, t.length)).filter(|r| key_of(*r).as_ref() == Some(&key)).collect()
        };
        let mut found = vec![sel];
        for k in c.line_of(area.location)..c.line_count() {
            if c.start(k) >= area.end() { break; }
            let line = read(k);
            if line.is_declaration {
                found.extend(line.names.iter().copied().filter(|n| key_of(*n).as_ref() == Some(&key)));
                found.extend(line.values.iter().flat_map(|v| uses(*v)));
            } else {
                found.extend(uses(Span::new(c.content_start(k), c.end(k) - c.content_start(k))));
            }
        }
        let found = super::merged(&found);
        (found.len() > 1).then_some(found)
    }
}
