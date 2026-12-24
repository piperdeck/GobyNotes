//! Checklist widgets (specs/features/checklist-widget.md): a checklist that's one object on a line of the note, with a
//! list to edit and, under it, the items that are Done.
//!
//! A widget stores one list (`content`, a text like a note's). What's in Done is worked out from the checks
//! (`done_lines`), and never stored. The list is edited by an `Editor` of its own (`ChecklistEditor`) that holds only
//! the lines that show, those not in Done; after each input, its changes are followed line by line, the lines in Done
//! are woven back in where they belong (`Hidden`), and the widget is replaced in the note as one change, so undo and
//! everything else is the note's. A line at the top level that isn't an item goes out into the note, splitting the
//! widget (`replace_checklist`).

use super::content::{DONE_SECTION, Change, Content, Fragment, LineData, NEWLINE, OBJECT, Placed, TAB};
use super::editing::tabs;
use super::indentation::MAX_INDENT;
use super::markdown::FirstLine;
use super::objects::is_line_object;
use super::{CellCursor, Edit, Editor, Effect, Input, Made, Recorded, Run, Table};
use crate::note::Note;
use crate::parse::Span;
use serde_json::{Value as Json, json};
use std::collections::BTreeSet;

/// The objects a widget's lines can hold, by their lists.
const HELD: [&str; 4] = ["links", "tags", "stamps", "images"];

/// A change to a checklist widget. Lines are counted in the widget's whole list (`Editor::done_rows` gives them).
#[derive(Debug, Clone, PartialEq)]
pub enum ChecklistOp {
    /// Checks the item on `line` and everything under it, or unchecks it.
    Toggle { line: usize },
    /// Deletes the item on `line`, with everything under it.
    Delete { line: usize },
    /// Unchecks everything in Done.
    UncheckDone,
    /// Deletes everything in Done.
    DeleteDone,
    /// Whether it has a Done section: without one, checked items stay in the list.
    SetDone { on: bool },
}

/// What a widget's Done shows: a note of its lines, and for each, its line in the widget's list and whether it's only
/// there to show what those under it are nested in (it isn't done itself).
#[derive(Debug, Clone, PartialEq)]
pub struct DoneRows {
    pub note: Note,
    pub lines: Vec<(usize, bool)>,
}

/// What an input in a widget did: to the note, and to its list. `inside`: the cursors are in the widget at `at`, where
/// `list` says; otherwise the caret has gone out into the note, where `edit` says.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ChecklistEdit {
    pub edit: Edit,
    pub list: Edit,
    pub at: usize,
    pub inside: bool,
}

/// A line of a list: its text, tabs first and line break last, and its data.
#[derive(Debug, Clone, PartialEq)]
struct Row {
    text: Fragment,
    data: LineData,
}

fn item(checked: bool) -> LineData { LineData::styled(json!({"style": "checklist", "checked": checked})) }

fn is_checked(data: &LineData) -> bool {
    data.is_checkbox() && data.style.as_ref().and_then(|s| s.get("checked")).and_then(Json::as_bool).unwrap_or(false)
}

/// A new widget's JSON: one empty item.
pub(super) fn empty() -> Json { json!({"kind": "checklist", "direction": "down", "content": {"text": "", "styles": [{"line": 0, "style": "checklist", "checked": false}]}}) }

pub(super) fn is_checklist(o: &Placed) -> bool { o.list == "widgets" && o.json.get("kind").and_then(Json::as_str) == Some("checklist") }

impl Row {
    fn empty_item() -> Row { Row { text: Fragment { text: vec![NEWLINE], ..Default::default() }, data: item(false) } }
    fn indent(&self) -> usize { self.text.text.iter().take_while(|c| **c == TAB).count() }
    /// How long its text is, without its line break.
    fn len(&self) -> usize { self.text.text.len() - 1 }

    fn set_indent(&mut self, indent: usize) {
        let old = self.indent();
        if old == indent { return; }
        let rest = std::mem::take(&mut self.text);
        self.text.text = tabs(indent);
        self.text.append(Fragment {
            text: rest.text[old..].to_vec(),
            marks: rest.marks.into_iter().filter(|(_, s)| s.end() > old)
                .map(|(k, s)| { let a = s.location.max(old); (k, Span::new(a - old, s.end() - a)) }).collect(),
            objects: rest.objects.into_iter().map(|(at, o)| (at - old, o)).collect(),
        });
    }

    fn set_checked(&mut self, checked: bool) {
        if self.data.is_checkbox() && let Some(s) = self.data.style.as_mut() { s.insert("checked".into(), checked.into()); }
    }

    /// Whether it can't be in a widget: a line at the top level that isn't an item.
    fn is_out(&self) -> bool { self.indent() == 0 && !self.data.is_checkbox() }

    /// Whether it's an image's.
    fn is_image(&self) -> bool { self.text.objects.iter().any(|(_, o)| o.list == "images") }

    /// Made a line a widget can hold: an item, a bullet or body text, and no object but those in `HELD`.
    fn fitted(mut self) -> Row {
        if !matches!(self.data.name(), "checklist" | "bullet") { self.data.style = None; }
        self.data = self.data.style_only();
        while let Some(k) = self.text.objects.iter().position(|(_, o)| !HELD.contains(&o.list.as_str())) {
            let at = self.text.objects[k].0;
            let mut rest = Content::plain("");
            rest.apply(&Change { at: 0, removed: 0, text: std::mem::take(&mut self.text.text), marks: std::mem::take(&mut self.text.marks),
                objects: std::mem::take(&mut self.text.objects), lines: vec![LineData::default(); 2] });
            rest.apply(&Change { at, removed: 1, text: Vec::new(), marks: Vec::new(), objects: Vec::new(), lines: vec![LineData::default()] });
            self.text = rest.fragment(Span::new(0, rest.text.len()));
        }
        self
    }
}

/// Lines `first`…`last` of `c`.
fn rows_in(c: &Content, first: usize, last: usize) -> Vec<Row> {
    (first..=last).map(|k| {
        let mut text = c.fragment(Span::new(c.start(k), c.next(k) - c.start(k)));
        if k + 1 == c.line_count() { text.append(Fragment { text: vec![NEWLINE], ..Default::default() }); }
        Row { text, data: c.lines[k].clone() }
    }).collect()
}

fn rows(c: &Content) -> Vec<Row> { rows_in(c, 0, c.line_count() - 1) }

/// `base` with `rows` for its lines (one empty item, if there are none): what it holds besides its text stays.
fn content_of(base: &Content, rows: &[Row]) -> Content {
    let one = [Row::empty_item()];
    let rows = if rows.is_empty() { &one } else { rows };
    let mut text = Fragment::default();
    for r in rows { text.append(r.text.clone()); }
    text.truncate(text.text.len() - 1);
    let mut c = base.clone();
    c.apply(&Change { at: 0, removed: c.text.len(), text: text.text, marks: text.marks, objects: text.objects, lines: rows.iter().map(|r| r.data.clone()).collect() });
    c
}

/// The last line nested under line `k`, or `k`.
fn subtree_end(rows: &[Row], k: usize) -> usize {
    let level = rows[k].indent();
    k + rows[k + 1..].iter().take_while(|r| r.indent() > level).count()
}

/// Which lines are in Done: those that are, or are nested under, an item with every checkbox in it checked.
fn done_lines(rows: &[Row]) -> Vec<bool> {
    let mut done = vec![false; rows.len()];
    for k in 0..rows.len() {
        if done[k] || !is_checked(&rows[k].data) { continue; }
        let end = subtree_end(rows, k);
        if rows[k..=end].iter().all(|r| !r.data.is_checkbox() || is_checked(&r.data)) { done[k..=end].fill(true); }
    }
    done
}

/// `done_lines` for the lines of a widget's list, which may have no Done section.
fn done_in(c: &Content, rows: &[Row]) -> Vec<bool> { if c.has_done() { done_lines(rows) } else { vec![false; rows.len()] } }

/// Checks the items on `lines` with everything under them, if any of them is unchecked; otherwise unchecks them, with
/// the checked items they're nested in, and with `nested`, what's under them.
fn toggle(rows: &mut [Row], lines: &[usize], nested: bool) {
    let check = lines.iter().any(|&k| !is_checked(&rows[k].data));
    for &k in lines {
        rows[k].set_checked(check);
        if check || nested { let end = subtree_end(rows, k); for r in &mut rows[k + 1..=end] { r.set_checked(check); } }
        if check { continue; }
        let mut level = rows[k].indent();
        for j in (0..k).rev() {
            if rows[j].indent() < level { level = rows[j].indent(); rows[j].set_checked(false); }
        }
    }
}

/// The lines in Done, by where they are among those that show: before the first, and after each.
#[derive(Debug, Clone, Default, PartialEq)]
struct Hidden {
    head: Vec<Row>,
    after: Vec<Vec<Row>>,
    /// Nothing shows, so the list has an empty item to type in that isn't the widget's (until something's typed).
    stand_in: bool,
}

/// The lines of `rows` that show, and those in Done.
fn parted(rows: Vec<Row>, done: &[bool]) -> (Vec<Row>, Hidden) {
    let mut hidden = Hidden::default();
    let mut shown = Vec::new();
    for (row, done) in rows.into_iter().zip(done) {
        if !done { shown.push(row); hidden.after.push(Vec::new()); }
        else { hidden.after.last_mut().unwrap_or(&mut hidden.head).push(row); }
    }
    if shown.is_empty() { shown.push(Row::empty_item()); hidden.after.push(Vec::new()); hidden.stand_in = true; }
    (shown, hidden)
}

/// Each line of `rows` that's as shallow as those before it, with what's nested under it.
fn subtrees(rows: &[Row]) -> Vec<Vec<Row>> {
    let mut out = Vec::new();
    let mut k = 0;
    while k < rows.len() {
        let end = subtree_end(rows, k);
        out.push(rows[k..=end].to_vec());
        k = end + 1;
    }
    out
}

impl Hidden {
    /// Keeps the hidden lines where they belong through `c`, a change to the lines that show (`v`, before it): each
    /// block stays after its line, or if that's deleted, goes to the one before.
    fn follow(&mut self, v: &Content, c: &Change) {
        self.stand_in = false;
        let (first, last) = (v.line_of(c.at), v.line_of(c.at + c.removed));
        let (old, new) = (last - first, c.lines.len() - 1);
        if old == new { return; }
        let mut blocks: Vec<Vec<Row>> = self.after.splice(first..=last, vec![Vec::new(); new + 1]).collect();
        let tail = blocks.pop().unwrap();
        if old == 0 {
            // Lines put in above a line's text push it down with what's under it.
            let start = v.content_start(first);
            let k = if c.at <= start && start < v.end(first) { new } else { 0 };
            self.after[first + k] = tail;
            return;
        }
        let rest = blocks.concat();
        let whole = c.text.is_empty() && c.at == v.start(first) && c.at + c.removed == v.start(last);
        let to = if !whole { &mut self.after[first] } else if first > 0 { &mut self.after[first - 1] } else { &mut self.head };
        to.extend(rest);
        self.after[first + new].extend(tail);
    }

    /// `follow` for `c` that moves lines, the first of them `line` before and `to` after: what's nested under them
    /// goes with them.
    fn follow_move(&mut self, v: &Content, c: &Change, line: usize, to: usize) {
        let first = v.line_of(c.at);
        let end = c.at + c.removed;
        let last = v.line_of(end);
        let last = if last > first && v.start(last) == end { last - 1 } else { last };
        let (up, m) = (to < line, to.abs_diff(line));
        let (a, b) = if up { (first + m, last) } else { (first, last - m) };
        let level = (a..=b).map(|k| v.indent(k)).min().unwrap_or(0);
        let stays = self.after[b].iter().take_while(|r| r.indent() > level).count();
        let stays = self.after[b].split_off(stays);
        if a > 0 { &mut self.after[a - 1] } else { &mut self.head }.extend(stays);
        if up { self.after[first..=last].rotate_left(m) } else { self.after[first..=last].rotate_right(m) }
    }

    /// The whole list, and where each line that shows is in it. A hidden line waits until no line that shows would be
    /// nested under it.
    fn woven(&self, shown: Vec<Row>) -> (Vec<Row>, Vec<usize>) {
        let (mut out, mut at): (Vec<Row>, Vec<usize>) = (Vec::new(), Vec::new());
        let mut waiting = subtrees(&self.head);
        let count = if self.stand_in { 0 } else { shown.len() };
        for k in 0..=count {
            let next = shown.get(k).filter(|_| k < count).map(Row::indent);
            for tree in std::mem::take(&mut waiting) {
                if next.is_none_or(|i| tree[0].indent() >= i) { out.extend(tree); } else { waiting.push(tree); }
            }
            if k == count { break; }
            at.push(out.len());
            out.push(shown[k].clone());
            waiting.extend(subtrees(&self.after[k]));
        }
        if self.stand_in { at.push(out.len()); }
        (out, at)
    }
}

/// The first line of a list is at the top level: when the line it was nested under is deleted, it comes out.
fn bring_out(rows: &mut [Row]) {
    let d = rows.first().map_or(0, Row::indent);
    for r in rows {
        let indent = r.indent();
        if d == 0 || indent == 0 { break; }
        r.set_indent(indent.saturating_sub(d));
    }
}

/// The editor for a widget's list: the lines that show, those not in Done. Kept while the cursor's in the widget, and
/// brought up to date (`refresh`) when the note changes some other way.
pub struct ChecklistEditor {
    at: usize,
    editor: Editor,
    /// The lines that show, as `hidden` is worked out from.
    shown: Content,
    hidden: Hidden,
}

/// Where a cursor's end is: a line that shows, and how far into it.
type Spot = (usize, usize);

impl ChecklistEditor {
    pub fn at(&self) -> usize { self.at }
    pub fn content(&self) -> &Content { &self.editor.content }
    /// For what only reads: completions, what typing gets, copying.
    pub fn editor(&self) -> &Editor { &self.editor }
    /// Its editor changed places with `ed`, which a front end or a bridge keeps where the rest of it finds it.
    pub fn swap(&mut self, ed: &mut Editor) { std::mem::swap(&mut self.editor, ed); }

    /// A selection as it is in a list: in one line, any of its text; from one line to another, both and every line
    /// between, whole.
    pub fn selection(&self, sel: Span) -> Span {
        whole_items(&self.editor.content, sel)
    }

    /// What copying the selections gives.
    pub fn copy(&self, selection: &[Span], note_id: &str, stamp_text: &dyn Fn(&Note) -> String, note_title: &dyn Fn(&str) -> Option<String>) -> super::Copied {
        let all: Vec<Span> = selection.iter().map(|s| self.selection(*s)).collect();
        self.editor.copy(&all, note_id, stamp_text, note_title)
    }

    fn spot(&self, p: usize) -> Spot {
        let c = &self.editor.content;
        let p = p.min(c.text.len());
        let line = c.line_of(p);
        (line, p - c.start(line))
    }

    /// Makes the list `new`, giving the changes that do.
    fn set(&mut self, new: Content, hidden: Hidden) -> Vec<Change> {
        self.editor.output.clear();
        self.editor.receiving = true;
        self.editor.take(new, None, Vec::new(), &mut None);
        self.editor.receiving = false;
        #[cfg(test)]
        { self.editor.documents = None; }
        self.shown = self.editor.content.clone();
        self.hidden = hidden;
        std::mem::take(&mut self.editor.output)
    }

    /// Takes in what's changed in the widget, now at `at`, some other way (undo, another device, Done's buttons), giving
    /// the changes to the list. The cursors go where `selection` is moved to. None: there's no widget there.
    pub fn refresh(&mut self, note: &Editor, at: usize, selection: &[Span]) -> Option<Edit> {
        let (shown, hidden) = parted_content(&note.checklist(at)?);
        self.at = at;
        if shown == self.editor.content && hidden == self.hidden {
            return Some(Edit { selection: selection.to_vec(), ..Default::default() });
        }
        self.editor.output.clear();
        self.editor.receiving = true;
        let len = self.editor.content.text.len();
        let selection = selection.iter().map(|s| { let a = s.location.min(len); Span::new(a, s.length.min(len - a)) }).collect();
        let selection = self.editor.take(shown, None, selection, &mut None);
        self.editor.receiving = false;
        #[cfg(test)]
        { self.editor.documents = None; }
        self.shown = self.editor.content.clone();
        self.hidden = hidden;
        self.editor.run_broken = true;
        Some(Edit { changes: std::mem::take(&mut self.editor.output), selection, ..Default::default() })
    }
}

/// The first and last lines `sel` takes whole, when it goes past the end of one.
fn whole_lines(c: &Content, sel: Span) -> Option<(usize, usize)> {
    let (first, last) = (c.line_of(sel.location), c.line_of(sel.end()));
    if first == last { return None; }
    Some((first, if c.start(last) == sel.end() { last - 1 } else { last }))
}

/// A selection as it is in a list, whose text is `c` (`ChecklistEditor::selection`).
pub fn whole_items(c: &Content, sel: Span) -> Span {
    whole_lines(c, sel).map_or(sel, |(first, last)| Span::new(c.start(first), c.next(last) - c.start(first)))
}

fn parted_content(full: &Content) -> (Content, Hidden) {
    let all = rows(full);
    let done = done_in(full, &all);
    let (shown, hidden) = parted(all, &done);
    let mut c = content_of(&Content::plain(""), &shown);
    c.cells = true;
    for l in &mut c.lines { l.folded = false; }
    (c, hidden)
}

/// What an input is in a checklist; none when it's nothing there.
fn checklist_input(input: Input) -> Option<Input> {
    Some(match input {
        // (Lines typed at once, by dictation say, are items, as pasted ones are.)
        Input::Type { text, .. } if text.contains(['\n', '\r']) => Input::Paste { text, plain: true },
        Input::ToggleList(s) if !matches!(s.as_str(), "checklist" | "bullet") => return None,
        Input::SetTextStyle(s) if !matches!(s.as_str(), "body" | "checklist" | "bullet") => return None,
        Input::SetHeading(0) => Input::SetTextStyle("body".into()),
        Input::InsertObject { list, json } if matches!(list.as_str(), "links" | "stamps" | "tags") => Input::InsertObject { list, json },
        Input::InsertObject { list, mut json } if list == "images" => {
            json.insert("location".into(), 0.into());
            Input::PasteNote { note: json!({"text": "\u{FFFC}", "images": [json]}).as_object().cloned().unwrap() }
        }
        Input::SetHeading(_) | Input::ToggleCodeBlock | Input::DeleteDoneItem { .. } | Input::UncheckDone { .. } | Input::DeleteDone { .. }
            | Input::ToggleFold { .. } | Input::Reveal | Input::InsertOperation { .. } | Input::InsertObject { .. } | Input::Table { .. }
            | Input::MakeChecklist | Input::DissolveChecklist { .. } | Input::Checklist { .. } => return None,
        input => input,
    })
}

/// A cursor in a widget's list, as an `Edit` gives it.
fn carets(spans: &[Span]) -> Vec<CellCursor> { spans.iter().map(|s| CellCursor { row: 0, column: 0, span: *s }).collect() }

/// Where a line of a list went: the character that's its widget and its line in that, or out in the note, where the
/// line starts.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Place { In(usize, usize), Out(usize) }

// MARK: In the widget's own editor

impl Editor {
    /// Deletes a selection of whole lines, leaving one empty item if that's all of them.
    pub(super) fn delete_items(&mut self, sel: Span) -> Option<(Span, Run)> {
        let c = &self.content;
        let (first, last) = whole_lines(c, sel)?;
        let (at, end, kept) = if last + 1 < c.line_count() { (c.start(first), c.start(last + 1), c.lines[last + 1].clone()) }
            else if first > 0 { (c.end(first - 1), c.text.len(), c.lines[first - 1].clone()) }
            else { (0, c.text.len(), item(false)) };
        self.change(Change { at, removed: end - at, text: Vec::new(), marks: Vec::new(), objects: Vec::new(), lines: vec![kept] });
        Some((Span::new(at, 0), Run::Alone))
    }

    /// What's pasted, `p`, as lines of a checklist, and where it goes: lines at the top level are items, and what a
    /// checklist can't hold is plain lines nested under them.
    pub(super) fn as_items(&self, p: Content, sel: Span, mode: FirstLine) -> (Content, Span, FirstLine) {
        let ends_line = p.text.last() == Some(&NEWLINE);
        // Whether each line is something a checklist can't hold.
        let mut lines: Vec<(Row, bool)> = Vec::new();
        for (k, row) in rows(&p).into_iter().enumerate() {
            let indent = row.indent();
            let object = p.objects.get(&p.content_start(k)).filter(|o| is_line_object(o));
            let nested = |mut r: Row| { r.set_indent((r.indent() + indent).min(MAX_INDENT)); r };
            match object {
                Some(o) if is_checklist(o) => lines.extend(rows(&content_in(o)).into_iter().map(|r| (nested(r), false))),
                Some(o) if o.list == "tables" => for cells in &Table::from_json(&o.json).cells {
                    let mut text = Fragment::default();
                    for (n, cell) in cells.iter().enumerate() {
                        if n > 0 { text.append(Fragment { text: " | ".encode_utf16().collect(), ..Default::default() }); }
                        text.append(cell.text.clone());
                    }
                    text.append(Fragment { text: vec![NEWLINE], ..Default::default() });
                    lines.push((nested(Row { text, data: LineData::default() }.fitted()), true));
                },
                Some(o) if o.list == "images" => lines.push((row.fitted(), false)),
                Some(_) => {}
                None if p.is_fence(k) && p.is_in_code(k) => {}
                None => {
                    let other = p.is_in_code(k) || !matches!(row.data.name(), "body" | "checklist" | "bullet");
                    lines.push((row.fitted(), other));
                }
            }
        }
        // Blank lines part nothing in a list.
        if lines.len() > 1 { lines.retain(|(r, _)| r.len() > 0 || r.data.has_marker()); }
        if lines.is_empty() { return (Content::plain(""), sel, mode); }

        let c = &self.content;
        let line = c.line_of(sel.location);
        let (start, base) = (c.start(line), c.indent(line));
        let at_start = sel.length == 0 && sel.location <= c.content_start(line);
        let line_empty = c.is_content_empty(line);
        let least = lines.iter().map(|(r, _)| r.indent()).min().unwrap_or(0);
        let above = at_start && !line_empty && (ends_line || lines.last().is_some_and(|(r, _)| r.is_image()));
        for (k, (row, other)) in lines.iter_mut().enumerate() {
            if row.indent() > least || (base > 0 && !*other) { continue; }
            if *other { if k > 0 { row.set_indent(least + 1); } }
            else if !row.data.is_checkbox() { row.data = item(false); }
        }
        let mut all: Vec<Row> = lines.into_iter().map(|(r, _)| r).collect();
        // An image keeps to a line of its own: what's before it on the line stays there, and what's after goes on the next.
        let (before, after) = (sel.location > c.content_start(line), sel.end() < c.end(c.line_of(sel.end())));
        let own_line = |text: Vec<u16>| Row { text: Fragment { text, ..Default::default() }, data: super::lists::continued(&c.lines[line]) };
        if !above && after && all.last().is_some_and(Row::is_image) {
            // (Deeper by one together, since an empty line with no tabs isn't taken to the line's level.)
            for r in &mut all { r.set_indent(r.indent() + 1); }
            let mut next = own_line(vec![NEWLINE]);
            next.set_indent(least + 1);
            all.push(next);
        }
        if !above && before && all[0].is_image() { all.insert(0, own_line(vec![NEWLINE])); }
        if !above { return (content_of(&Content::plain(""), &all), sel, if line_empty { FirstLine::Convert } else { mode }); }
        // Whole lines go in above the line they're pasted at the start of.
        let mut own = Row::empty_item();
        own.data = c.lines[line].clone();
        all.push(own);
        (content_of(&Content::plain(""), &all), Span::new(start, 0), FirstLine::Convert)
    }
}

/// The list a widget holds.
fn content_in(o: &Placed) -> Content {
    let mut c = Content::from_note(o.json.get("content").and_then(Json::as_object).cloned().unwrap_or_default());
    if c.text.is_empty() && c.lines[0].style.is_none() { c.lines[0] = item(false); }
    c.set_has_done(o.json.get(DONE_SECTION) != Some(&Json::Bool(false)));
    c
}

/// `c` with every checklist widget's items, Done and not, as lines of its own: for what reads a note's text. None when
/// it has none.
pub(crate) fn opened(c: &Content) -> Option<Content> {
    let at: Vec<usize> = c.objects.iter().filter(|(_, o)| is_checklist(o)).map(|(at, _)| *at).collect();
    if at.is_empty() { return None; }
    let mut c = c.clone();
    for at in at.into_iter().rev() {
        let (change, _) = out_change(&c, at, rows(&content_in(&c.objects[&at])));
        c.apply(&change);
    }
    Some(c)
}

/// `opened` for a note's JSON.
pub(crate) fn opened_note(note: &Note) -> Option<Note> {
    let has = note.get("widgets").and_then(Json::as_array).is_some_and(|w| w.iter().any(|w| w.get("kind").and_then(Json::as_str) == Some("checklist")));
    if !has { return None; }
    opened(&Content::from_note(note.clone())).map(|c| c.to_note())
}

/// A widget holding these lines, as deep as the first of them. None: there's something a widget can't hold.
pub(super) fn holding(text: &Fragment, lines: &[LineData]) -> Option<Note> {
    let mut c = Content::plain("");
    c.apply(&Change { at: 0, removed: 0, text: text.text.clone(), marks: text.marks.clone(), objects: text.objects.clone(), lines: lines.to_vec() });
    let mut list = rows(&c);
    let base = list[0].indent();
    for r in &mut list {
        let fits = r.data.style.is_none() || matches!(r.data.name(), "checklist" | "bullet");
        if !fits || r.indent() < base || r.text.objects.iter().any(|(_, o)| !HELD.contains(&o.list.as_str())) { return None; }
        r.data = r.data.style_only();
        r.set_indent(r.indent() - base);
        if r.is_out() { return None; }
    }
    let mut json = empty().as_object().cloned().unwrap();
    json.insert("content".into(), Json::Object(content_of(&Content::plain(""), &list).to_widget_content()));
    Some(json)
}

/// Each line of a widget's list, from its JSON, and whether it's in Done: for sums and counts.
pub(crate) fn list_lines(widget: &Note) -> Vec<(Vec<u16>, bool)> {
    let c = content_in(&Placed { list: "widgets".into(), json: widget.clone() });
    let all = rows(&c);
    let done = done_in(&c, &all);
    all.into_iter().zip(done).map(|(mut r, done)| { r.text.text.pop(); (r.text.text, done) }).collect()
}

/// The change that puts `rows` in place of the widget at `at`, and where each starts.
fn out_change(c: &Content, at: usize, rows: Vec<Row>) -> (Change, Vec<Place>) { pieces_change(c, at, vec![Piece::Lines(rows)]) }

enum Piece { Widget(Note, usize), Lines(Vec<Row>) }

fn pieces_change(c: &Content, at: usize, pieces: Vec<Piece>) -> (Change, Vec<Place>) {
    let line = c.line_of(at);
    let was = &c.lines[line];
    let lead = tabs(at - c.start(line));
    let mut text = Fragment::default();
    let (mut lines, mut places) = (Vec::new(), Vec::new());
    let next = |text: &mut Fragment, lines: &mut Vec<LineData>, data: LineData| {
        if !lines.is_empty() { text.text.push(NEWLINE); text.text.extend(&lead); }
        lines.push(data);
        at + text.text.len()
    };
    for piece in pieces {
        match piece {
            Piece::Widget(json, count) => {
                let p = next(&mut text, &mut lines, was.clone());
                text.append(Fragment { text: vec![OBJECT], marks: Vec::new(), objects: vec![(0, Placed { list: "widgets".into(), json })] });
                places.extend((0..count).map(|k| Place::In(p, k)));
            }
            Piece::Lines(rows) => for mut r in rows {
                let p = next(&mut text, &mut lines, LineData { folded: false, ..r.data.clone() });
                let indent = r.indent();
                if indent + lead.len() > MAX_INDENT { r.set_indent(MAX_INDENT.saturating_sub(lead.len())); }
                let len = r.len();
                r.text.truncate(len);
                text.append(r.text);
                places.push(Place::Out(p));
            },
        }
    }
    (Change { at, removed: 1, text: text.text, marks: text.marks, objects: text.objects, lines }, places)
}

// MARK: In the note

impl Editor {
    /// The list of the checklist widget at `at`: all of it, in order, Done or not.
    pub fn checklist(&self, at: usize) -> Option<Content> {
        let object = self.content.objects.get(&at).filter(|o| is_checklist(o))?;
        Some(self.lists.borrow_mut().entry(at).or_insert_with(|| content_in(object)).clone())
    }

    /// Where the note's checklist widgets are.
    pub fn checklists(&self) -> Vec<usize> { self.content.objects.iter().filter(|(_, o)| is_checklist(o)).map(|(at, _)| *at).collect() }

    /// Whether line `line` is a checklist widget's.
    pub(super) fn is_checklist_line(&self, line: usize) -> bool {
        self.content.objects.get(&self.content.content_start(line)).is_some_and(is_checklist)
    }

    /// An editor for the list of the widget at `at`.
    pub fn checklist_editor(&self, at: usize) -> Option<ChecklistEditor> {
        let (shown, hidden) = parted_content(&self.checklist(at)?);
        let mut editor = Editor::new(shown.clone(), super::Settings { tab_types_tab: false, ..self.settings.clone() });
        editor.is_checklist = true;
        Some(ChecklistEditor { at, editor, shown, hidden })
    }

    /// What Done shows of the widget at `at`: nothing, when nothing's checked.
    pub fn done_rows(&self, at: usize) -> Option<DoneRows> {
        let c = self.checklist(at)?;
        // (Asked for on every keystroke in the list.)
        if !c.lines.iter().any(is_checked) { return Some(DoneRows { note: Content::plain("").to_note(), lines: Vec::new() }); }
        let all = rows(&c);
        let done = done_in(&c, &all);
        let mut lines: Vec<(usize, bool)> = Vec::new();
        for k in 0..all.len() {
            if !done[k] { continue; }
            // What it's nested in, unless that's there already.
            let mut above = Vec::new();
            let mut level = all[k].indent();
            for j in (0..k).rev() {
                if level == 0 { break; }
                if all[j].indent() < level { level = all[j].indent(); above.push(j); }
            }
            lines.extend(above.into_iter().rev().filter(|j| !lines.iter().any(|l| l.0 == *j)).map(|j| (j, true)).collect::<Vec<_>>());
            lines.push((k, false));
        }
        let shown: Vec<Row> = lines.iter().map(|l| all[l.0].clone()).collect();
        let note = if shown.is_empty() { Content::plain("") } else { content_of(&Content::plain(""), &shown) };
        Some(DoneRows { note: note.to_note(), lines })
    }

    /// Puts `new` in place of the list of the widget at `at` (`base`, before), giving where each line went. A line at the
    /// top level that isn't an item goes out into the note with what's nested under it, and the widget is split around
    /// it; one that was so already (two people's edits can leave one) stays until it's edited.
    fn replace_checklist(&mut self, at: usize, base: &Content, new: Vec<Row>, splits: bool) -> Vec<Place> {
        let was = self.content.objects[&at].json.clone();
        let stay: Vec<Row> = if new.iter().any(Row::is_out) { rows(base).into_iter().filter(Row::is_out).collect() } else { Vec::new() };
        let widget = |rows: &[Row]| {
            let mut json = was.clone();
            json.insert("content".into(), Json::Object(content_of(base, rows).to_widget_content()));
            Piece::Widget(json, rows.len())
        };
        let mut pieces = Vec::new();
        let mut inside: Vec<Row> = Vec::new();
        let mut k = 0;
        while k < new.len() {
            let end = subtree_end(&new, k);
            if splits && new[k].is_out() && !stay.contains(&new[k]) {
                if !inside.is_empty() { pieces.push(widget(&inside)); inside.clear(); }
                pieces.push(Piece::Lines(new[k..=end].to_vec()));
            } else { inside.extend_from_slice(&new[k..=end]); }
            k = end + 1;
        }
        if !inside.is_empty() || pieces.is_empty() { pieces.push(widget(&inside)); }
        let same = matches!(&pieces[..], [Piece::Widget(json, _)] if *json == was);
        let (change, places) = pieces_change(&self.content, at, pieces);
        if !same { self.change(change); }
        places
    }

    /// Changes the widget at `at` as `op` says, with the cursors elsewhere.
    pub(super) fn change_checklist(&mut self, at: usize, op: ChecklistOp) -> Option<Run> {
        let base = self.checklist(at)?;
        if let ChecklistOp::SetDone { on } = op {
            if on == base.has_done() { return None; }
            let mut json = self.content.objects[&at].json.clone();
            if on { json.remove(DONE_SECTION); } else { json.insert(DONE_SECTION.into(), false.into()); }
            let (change, _) = pieces_change(&self.content, at, vec![Piece::Widget(json, base.line_count())]);
            self.change(change);
            return Some(Run::Alone);
        }
        let mut all = rows(&base);
        let done = done_in(&base, &all);
        match op {
            ChecklistOp::SetDone { .. } => {}
            ChecklistOp::Toggle { line } => {
                if !all.get(line)?.data.is_checkbox() { return None; }
                toggle(&mut all, &[line], false);
            }
            ChecklistOp::Delete { line } => {
                if line >= all.len() { return None; }
                all.drain(line..=subtree_end(&all, line));
            }
            ChecklistOp::UncheckDone => for (r, done) in all.iter_mut().zip(done) { if done { r.set_checked(false); } },
            ChecklistOp::DeleteDone => { let mut done = done.into_iter(); all.retain(|_| !done.next().unwrap()); }
        }
        self.replace_checklist(at, &base, all, false);
        Some(Run::Alone)
    }

    /// Does `input` at `cursors` (the main one first) in a widget's list. Its undo steps are the note's.
    pub fn input_at_checklist(&mut self, w: &mut ChecklistEditor, input: Input, cursors: &[Span]) -> ChecklistEdit {
        let nothing = |w: &ChecklistEditor, effects| ChecklistEdit {
            edit: Edit { selection: vec![Span::new(w.at, 0)], effects, ..Default::default() },
            list: Edit { selection: cursors.to_vec(), ..Default::default() }, at: w.at, inside: true,
        };
        let Some(input) = checklist_input(input) else { return nothing(w, Vec::new()) };
        let Some(base) = self.checklist(w.at) else { return nothing(w, Vec::new()) };
        let c = &w.editor.content;
        // From one item to another, both are taken whole; what replaces them is one item.
        let replaces = matches!(input, Input::Type { .. } | Input::Return | Input::LineBreak | Input::Paste { .. } | Input::PasteNote { .. }
            | Input::PasteRich { .. } | Input::InsertObject { .. });
        let mut sels: Vec<Span> = cursors.iter().map(|s| match whole_lines(c, *s) {
            Some((first, last)) if replaces => { let a = c.content_start(first); Span::new(a, c.end(last).saturating_sub(a)) }
            _ => w.selection(*s),
        }).collect();
        let widened: Vec<Span> = cursors.iter().map(|s| w.selection(*s)).collect();
        let cursors = &widened[..];
        if matches!(input, Input::ToggleCode) { sels.retain(|s| whole_lines(c, *s).is_none()); if sels.is_empty() { return nothing(w, Vec::new()); } }

        if let Input::ToggleChecked { nested, at } = input {
            let picked = match at { Some(at) => w.editor.all_selected_lines(&[Span::new(at.min(c.text.len()), 0)]), None => w.editor.all_selected_lines(&sels) };
            let (mut all, places) = w.hidden.woven(rows(c));
            let lines: Vec<usize> = picked.into_iter().map(|k| places[k]).filter(|&k| all.get(k).is_some_and(|r| r.data.is_checkbox())).collect();
            if lines.is_empty() { return nothing(w, vec![Effect::Beep]); }
            toggle(&mut all, &lines, nested);
            let spots = cursors.iter().map(|s| (w.spot(s.location), w.spot(s.end()))).collect();
            return self.finish(w, &base, all, places, spots, cursors, Vec::new(), None);
        }
        let delta = match input { Input::Tab | Input::Indent => 1, Input::Backtab | Input::Outdent => -1, _ => 0 };
        if delta != 0 {
            // On the whole list, so what's in Done goes with what it's nested under, by the note's own rule.
            let (all, places) = w.hidden.woven(rows(c));
            if w.hidden.stand_in { return nothing(w, vec![Effect::Beep]); }
            let mut whole = content_of(&Content::plain(""), &all);
            whole.cells = true;
            let spans: Vec<Span> = sels.iter().map(|s| {
                let (first, last) = w.editor.selected_lines(*s);
                let (a, b) = (whole.start(places[first]), whole.start(places[last]));
                Span::new(a, if a == b { 0 } else { b + 1 - a })
            }).collect();
            let mut ed = Editor::new(whole, self.settings.clone());
            ed.shift_indent(&spans, delta);
            if ed.pending.is_empty() { return nothing(w, vec![Effect::Beep]); }
            let mut shifted = Vec::new();
            let (mut hidden, mut show) = (Hidden::default(), places.iter().peekable());
            for (k, row) in rows(&ed.content).into_iter().enumerate() {
                if show.next_if(|p| **p == k).is_some() { shifted.push(row); hidden.after.push(Vec::new()); }
                else { hidden.after.last_mut().unwrap_or(&mut hidden.head).push(row); }
            }
            if shifted[0].indent() > 0 { return nothing(w, vec![Effect::Beep]); }
            let spot = |p: usize| {
                let (line, column) = w.spot(p);
                let (was, now) = (c.indent(line), shifted[line].indent());
                (line, if column < was { column.min(now) } else { column - was + now })
            };
            let spots = cursors.iter().map(|s| (spot(s.location), spot(s.end()))).collect();
            let (all, places) = hidden.woven(shifted.clone());
            return self.finish(w, &base, all, places, spots, cursors, Vec::new(), None);
        }

        let moving = matches!(input, Input::MoveLinesUp | Input::MoveLinesDown).then(|| c.line_of(sels[0].location));
        let known = w.known();
        // ⌫ that would take an empty line out of the list deletes it, for the end of the one above.
        let above = |s: &Span| {
            let k = c.line_of(s.location);
            let leaves = c.indent(k) == 0 || (c.indent(k) == 1 && !c.lines[k].has_marker());
            (s.length == 0 && k > 0 && leaves && c.is_content_empty(k)).then(|| Span::new(c.end(k - 1), 0))
        };
        let empty: Option<Vec<Span>> = if input == Input::Backspace { sels.iter().map(above).collect() } else { None };
        let done = match empty { Some(lines) => w.editor.input(Input::Delete, &lines), None => w.editor.input(input, &sels) };
        let moved = moving.map(|from| (from, w.editor.content.line_of(done.selection[0].location)));
        self.absorb(w, base, done, cursors, known, moved)
    }

    /// Takes in an edit the list's view made itself (`Editor::record`).
    pub fn record_at_checklist(&mut self, w: &mut ChecklistEditor, change: Change, before: &[Span], after: &[Span], how: Recorded) -> ChecklistEdit {
        let Some(base) = self.checklist(w.at) else { return ChecklistEdit::default() };
        let known = w.known();
        // (An edit of no step is one here: it has to get to the note.)
        w.editor.record(change, before, after, if how == Recorded::Unrecorded { Recorded::Step } else { how }, None);
        let done = Edit { selection: after.to_vec(), ..Default::default() };
        self.absorb(w, base, done, before, known, None)
    }

    /// Makes in the note what the list's editor has just done, step by step.
    fn absorb(&mut self, w: &mut ChecklistEditor, base: Content, done: Edit, before: &[Span], known: usize, moved: Option<(usize, usize)>) -> ChecklistEdit {
        let mut steps: Vec<(bool, Vec<Made>, Vec<Span>, Vec<Span>)> = Vec::new();
        for (k, s) in w.editor.undo.iter().enumerate() {
            let joined = k == 0 && known > 0;
            let changes = if joined { s.changes[known..].to_vec() } else { s.changes.clone() };
            if !changes.is_empty() { steps.push((joined, changes, if steps.is_empty() { before.to_vec() } else { s.before.clone() }, s.after.clone())); }
        }
        let keep = w.editor.undo.len().saturating_sub(1);
        w.editor.undo.drain(..keep);
        let effects = done.effects.clone();
        let spots: Vec<(Spot, Spot)> = done.selection.iter().map(|s| (w.spot(s.location), w.spot(s.end()))).collect();
        let count = steps.len();
        let mut out = None;
        for (n, (joined, changes, before, after)) in steps.into_iter().enumerate() {
            for made in &changes {
                match moved { Some((from, to)) if from != to => w.hidden.follow_move(&w.shown, &made.change, from, to), _ => w.hidden.follow(&w.shown, &made.change) }
                w.shown.apply(&made.change);
            }
            let (all, places) = w.hidden.woven(rows(&w.shown));
            if n + 1 < count {
                self.replace_checklist(w.at, &base, all, false);
                self.commit_checklist(joined, &before, vec![Span::new(w.at, 0)], after);
                continue;
            }
            let base = if n > 0 { self.checklist(w.at).unwrap_or_else(|| base.clone()) } else { base.clone() };
            if moved.is_some() && all[0].indent() > 0 {
                // Nothing for it to be nested under there.
                w.editor.undo.clear();
                let (shown, hidden) = parted_content(&base);
                let mut changes = done.changes.clone();
                changes.extend(w.set(shown, hidden));
                return ChecklistEdit { edit: Edit { selection: vec![Span::new(w.at, 0)], effects: vec![Effect::Beep], ..Default::default() },
                    list: Edit { changes, selection: before, ..Default::default() }, at: w.at, inside: true };
            }
            out = Some(self.finish(w, &base, all, places, spots.clone(), &before, done.changes.clone(), Some(joined)));
        }
        let mut out = out.unwrap_or_else(|| ChecklistEdit {
            edit: Edit { selection: vec![Span::new(w.at, 0)], ..Default::default() }, list: done, at: w.at, inside: true,
        });
        out.edit.effects = effects;
        out.list.effects.clear();
        out
    }

    fn commit_checklist(&mut self, joined: bool, before: &[Span], after: Vec<Span>, cursors: Vec<Span>) {
        if !joined { self.run_broken = true; }
        self.cell_cursors = Some((carets(before), carets(&cursors)));
        // (One end of the step is at the widget, wherever the other is.)
        self.commit(Run::Cell, after);
    }

    /// Makes the widget's list `all`, as a step: `places` is where each line that shows is in it, `spots` where the
    /// cursors are among those, and `changes` what's been done to the list's own editor already.
    #[allow(clippy::too_many_arguments)]
    fn finish(&mut self, w: &mut ChecklistEditor, base: &Content, mut all: Vec<Row>, places: Vec<usize>, spots: Vec<(Spot, Spot)>, before: &[Span], mut changes: Vec<Change>, joined: Option<bool>) -> ChecklistEdit {
        let was: Vec<usize> = all.iter().map(Row::indent).collect();
        bring_out(&mut all);
        self.step_before = vec![Span::new(w.at, 0)];
        let went = self.replace_checklist(w.at, base, all.clone(), true);
        let old_at = w.at;
        // Where a cursor's end is in the note, or in a widget there (its line in the list, and how far in).
        let place = |(line, column): Spot| {
            let row = places[line].min(all.len().saturating_sub(1));
            let column = column.saturating_sub(was.get(row).map_or(0, |i| i - all[row].indent()));
            (went.get(row).copied().unwrap_or(Place::In(old_at, 0)), column)
        };
        let main = place(spots[0].0);
        let (place_main, column) = main;
        let split = went.iter().any(|p| !matches!(p, Place::In(at, _) if *at == w.at));
        let result = match place_main {
            Place::Out(p) => {
                let selection = vec![Span::new(p + column, 0)];
                self.commit_checklist(false, before, selection.clone(), Vec::new());
                ChecklistEdit { edit: Edit { selection, ..Default::default() }, ..Default::default() }
            }
            Place::In(at, _) => {
                let list = self.checklist(at).expect("the widget's there");
                let (shown, hidden) = parted_content(&list);
                let done = done_in(&list, &rows(&list));
                if split { w.editor.undo.clear(); }
                w.at = at;
                changes.extend(w.set(shown, hidden));
                let c = &w.editor.content;
                // A cursor on a line that's gone into Done stays where it was: at the end of the line before.
                let position = |spot: Spot| match place(spot) {
                    (Place::In(p, row), column) if p == at => {
                        let line = done[..row.min(done.len())].iter().filter(|d| !**d).count();
                        if done.get(row) == Some(&false) || w.hidden.stand_in { (c.start(line.min(c.line_count() - 1)) + column).min(c.end(line.min(c.line_count() - 1))) }
                        else if line > 0 { c.end(line - 1) } else { c.content_start(0) }
                    }
                    _ => c.text.len(),
                };
                let selection: Vec<Span> = spots.iter().map(|(a, b)| { let (a, b) = (position(*a), position(*b)); Span::new(a.min(b), b.saturating_sub(a)) }).collect();
                let selection = super::merged(&selection);
                self.commit_checklist(joined == Some(true) && !split, before, vec![Span::new(at, 0)], selection.clone());
                ChecklistEdit { edit: Edit { selection: vec![Span::new(at, 0)], ..Default::default() }, list: Edit { changes, selection, ..Default::default() }, at, inside: true }
            }
        };
        ChecklistEdit { edit: Edit { changes: std::mem::take(&mut self.output), ..result.edit }, ..result }
    }

    // MARK: Making and dissolving

    /// Makes widgets of the lines the input being done gave the checklist style, moving the selection.
    pub(super) fn widgets_of_new_items(&mut self, sels: Vec<Span>) -> Vec<Span> {
        let mut new: BTreeSet<usize> = BTreeSet::new();
        for Made { change, inverse, line } in &self.pending {
            let (old, now) = (inverse.lines.len(), change.lines.len());
            new = new.into_iter().filter_map(|k| if k < *line { Some(k) } else if k >= line + old { Some(k + now - old) } else if old == now { Some(k) } else { None }).collect();
            for (k, data) in change.lines.iter().enumerate() {
                let was = if k == 0 { inverse.lines.first() } else if k + 1 == now { inverse.lines.last() } else { None };
                if !data.is_checkbox() { new.remove(&(line + k)); }
                else if was.is_none_or(|w| !w.is_checkbox()) { new.insert(line + k); }
            }
        }
        self.make_widgets(new, sels)
    }

    /// Makes each run of `items` (lines), with what's nested under them, a widget.
    fn make_widgets(&mut self, items: BTreeSet<usize>, mut sels: Vec<Span>) -> Vec<Span> {
        let c = &self.content;
        let code = self.code_lines();
        let mut runs: Vec<(usize, usize)> = Vec::new();
        for &k in &items {
            if runs.last().is_some_and(|r| k <= r.1) || code[k] || c.has_unheld_object(k) { continue; }
            let base = c.indent(k);
            let mut end = k;
            while end + 1 < c.line_count() {
                let j = end + 1;
                if code[j] || c.has_unheld_object(j) || !(c.indent(j) > base || (c.indent(j) == base && items.contains(&j))) { break; }
                end = j;
            }
            runs.push((k, end));
        }
        for (first, last) in runs.into_iter().rev() {
            let c = &self.content;
            let base = c.indent(first);
            let list: Vec<Row> = rows_in(c, first, last).into_iter().map(|r| { let mut r = r.fitted(); r.set_indent(r.indent() - base); r }).collect();
            let mut json = empty().as_object().cloned().unwrap();
            json.insert("content".into(), Json::Object(content_of(&Content::plain(""), &list).to_widget_content()));
            let (at, end) = (c.content_start(first), c.end(last));
            let inside = |p: usize| (at - base..=end).contains(&p);
            // Where the cursors in it are among the lines that show.
            let done = done_lines(&list);
            let (shown, _) = parted_content(&content_of(&Content::plain(""), &list));
            let position = |p: usize| {
                let row = c.line_of(p) - first;
                let line = done[..row].iter().filter(|d| !**d).count();
                if done[row] { return if line > 0 { shown.end(line - 1) } else { shown.content_start(0) }; }
                (shown.start(line) + (p - c.start(first + row)).saturating_sub(base)).min(shown.end(line))
            };
            let within: Vec<Span> = if sels.first().is_some_and(|s| inside(s.location) && inside(s.end())) {
                sels.iter().filter(|s| inside(s.location) && inside(s.end())).map(|s| { let a = position(s.location); Span::new(a, position(s.end()).saturating_sub(a)) }).collect()
            } else { Vec::new() };
            let mut text = vec![OBJECT];
            // Done starts folded.
            let mut lines = vec![LineData { folded: true, ..Default::default() }];
            // There's always a line after a widget to type on.
            if last + 1 == c.line_count() { text.push(NEWLINE); lines.push(LineData::default()); }
            let change = Change { at, removed: end - at, text, marks: Vec::new(), objects: vec![(0, Placed { list: "widgets".into(), json })], lines };
            if within.is_empty() {
                sels = sels.into_iter().map(|s| { let (a, b) = (change.map(s.location), change.map(s.end())); Span::new(a, b.saturating_sub(a)) }).collect();
            } else { sels = vec![Span::new(at, 0)]; self.entering = carets(&within); }
            self.change(change);
        }
        sels
    }

    /// Makes one checklist widget of any two the edit has left next to each other, equally indented: the first, with the
    /// second's items after its own. (Never for a change from elsewhere: every device would, and each item would be
    /// there twice.)
    pub(super) fn merge_checklists(&mut self, mut sels: Vec<Span>) -> Vec<Span> {
        let mut touched: BTreeSet<usize> = BTreeSet::new();
        for Made { change, inverse, line } in &self.pending {
            let (old, now) = (inverse.lines.len(), change.lines.len());
            touched = touched.into_iter().filter(|k| *k < *line || *k >= line + old).map(|k| if k < *line { k } else { k + now - old }).collect();
            touched.extend(*line..line + now);
        }
        // From the last, so that more than two in a row all go into the first.
        for k in (0..self.content.line_count().saturating_sub(1)).rev() {
            let c = &self.content;
            if !(touched.contains(&k) || touched.contains(&(k + 1))) || !self.is_checklist_line(k) || !self.is_checklist_line(k + 1) || c.indent(k) != c.indent(k + 1) { continue; }
            let (a, b) = (c.content_start(k), c.content_start(k + 1));
            let (Some(one), Some(two)) = (self.checklist(a), self.checklist(b)) else { continue };
            let entered = |at: usize| !self.entering.is_empty() && sels.first().is_some_and(|s| s.location == at);
            let (mut all, mut more) = (rows(&one), rows(&two));
            let is_empty = |rows: &[Row]| matches!(rows, [r] if r.len() == 0 && !is_checked(&r.data));
            // An empty one adds nothing, unless it's what's being typed in.
            if is_empty(&more) && !entered(b) { more.clear(); } else if is_empty(&all) && !entered(a) { all.clear(); }
            let joint = all.len();
            all.append(&mut more);
            let list = content_of(&one, &all);
            // Where a place in one of the two lists is in this one's.
            let (done, shown) = (done_in(&list, &all), parted_content(&list).0);
            let place = |row: usize, column: usize| {
                let line = done[..row.min(done.len())].iter().filter(|d| !**d).count();
                if done.get(row) == Some(&false) { (shown.start(line) + column).min(shown.end(line)) }
                else if line > 0 { shown.end(line - 1) } else { shown.content_start(0) }
            };
            let moved = |from: &Content, first: usize, p: usize| {
                let old = rows(from);
                let part = parted_content(from).0;
                let line = part.line_of(p.min(part.text.len()));
                let row = done_in(from, &old).iter().enumerate().filter(|(_, d)| !**d).nth(line).map_or(old.len(), |(row, _)| row);
                place(first + row, p.min(part.text.len()) - part.start(line))
            };
            let cursors = |from: &Content, first: usize| -> Vec<Span> {
                self.entering.iter().map(|s| { let p = moved(from, first, s.span.location); Span::new(p, moved(from, first, s.span.end()).saturating_sub(p)) }).collect()
            };
            let within = if entered(a) { cursors(&one, 0) } else if entered(b) { cursors(&two, joint) }
                else if self.entering.is_empty() && matches!(sels[..], [s] if s.length == 0 && (a..=b + 1).contains(&s.location)) {
                    // The caret was between them: it's between their items.
                    vec![Span::new(if joint > 0 { place(joint - 1, usize::MAX / 2) } else { place(0, 0) }, 0)]
                } else { Vec::new() };
            let mut placed = c.objects[&a].clone();
            placed.json.insert("content".into(), Json::Object(list.to_widget_content()));
            let change = Change { at: a, removed: b + 1 - a, text: vec![OBJECT], marks: Vec::new(), objects: vec![(0, placed)], lines: vec![c.lines[k].clone()] };
            if within.is_empty() {
                sels = sels.into_iter().map(|s| { let (a, b) = (change.map(s.location), change.map(s.end())); Span::new(a, b.saturating_sub(a)) }).collect();
            } else { sels = vec![Span::new(a, 0)]; self.entering = carets(&within); }
            self.change(change);
        }
        sels
    }

    pub(super) fn make_checklist(&mut self, sels: &[Span]) -> Option<(Vec<Span>, Run)> {
        let c = &self.content;
        let mut lines = self.all_selected_lines(sels);
        if let [Span { location, length: 0 }] = sels {
            // The list the caret's in: from its line, up and down through items and what's nested under them.
            let line = c.line_of(*location);
            let part = |k: usize| !c.has_unheld_object(k) && !self.is_blank(k) && (c.lines[k].is_checkbox() || c.indent(k) > 0);
            let (mut a, mut b) = (line, line);
            while a > 0 && part(a) && part(a - 1) { a -= 1; }
            while b + 1 < c.line_count() && part(b) && part(b + 1) { b += 1; }
            lines = (a..=b).collect();
        }
        lines.retain(|&k| c.lines[k].is_checkbox());
        if lines.is_empty() { self.beep(); return Some((sels.to_vec(), Run::Alone)); }
        Some((self.make_widgets(lines, sels.to_vec()), Run::Alone))
    }

    pub(super) fn dissolve_checklist(&mut self, at: usize) -> Option<(Vec<Span>, Run)> {
        let c = self.checklist(at)?;
        let (mut change, _) = out_change(&self.content, at, rows(&c));
        // (The widget's line was folded for its Done.)
        for l in &mut change.lines { l.folded = false; }
        self.change(change);
        Some((vec![Span::new(at, 0)], Run::Alone))
    }

    /// A widget just made at `at` starts folded, with the caret in it.
    pub(super) fn enter_new_checklist(&mut self, at: usize) -> Option<(Span, Run)> {
        self.checklist(at)?;
        let line = self.content.line_of(at);
        self.set_line(line, LineData { folded: true, ..self.content.lines[line].clone() });
        self.entering = carets(&[Span::new(0, 0)]);
        Some((Span::new(at, 0), Run::Alone))
    }

    /// Deleting the line above or below a widget leaves the caret on the widget's line, where it can't type: it goes to
    /// the start of the first item instead, or the end of the last.
    pub(super) fn enter_after_deleting(&mut self, sels: &mut [Span]) {
        let &mut [Span { location: at, length: 0 }] = sels else { return };
        let line = self.content.line_of(at);
        let widget = self.content.content_start(line);
        let below = at == widget + 1 && at == self.content.end(line);
        if !self.entering.is_empty() || !(at == widget || below) { return; }
        let Some(list) = self.checklist(widget) else { return };
        let shown = parted_content(&list).0;
        self.entering = carets(&[Span::new(if below { shown.text.len() } else { shown.content_start(0) }, 0)]);
        if below { sels[0] = Span::new(widget, 0); }
    }

    /// `cursors` in the list `old`, where they are now the widget at `at` holds something else.
    pub(super) fn moved_in_checklist(&self, old: &Content, at: usize, cursors: &[CellCursor]) -> Option<Vec<CellCursor>> {
        let mut ed = Editor::new(parted_content(old).0, Default::default());
        ed.receiving = true;
        let (new, _) = parted_content(&self.checklist(at)?);
        Some(carets(&ed.take(new, None, cursors.iter().map(|c| c.span).collect(), &mut None)))
    }
}

impl ChecklistEditor {
    /// How many changes the last step here has, which the note has already.
    fn known(&self) -> usize { self.editor.undo.last().map_or(0, |s| s.changes.len()) }
}

impl Content {
    /// Whether line `line` holds an object a checklist widget can't: a table or another widget.
    fn has_unheld_object(&self, line: usize) -> bool {
        self.objects.range(self.start(line)..self.end(line)).any(|(_, o)| is_line_object(o) && !HELD.contains(&o.list.as_str()))
    }
}

// MARK: Changes from elsewhere

/// The lists `mine` and `theirs`, each changed from the same one, with the other's changes made too: both come out the
/// same. None when they changed the same thing.
pub(super) fn settle_lists(mine: (&Placed, &Placed), theirs: (&Placed, &Placed)) -> Option<(Placed, Placed)> {
    let steps = |from: &Placed, to: &Placed| -> Vec<Made> {
        let mut ed = Editor::new(content_in(from), Default::default());
        ed.receiving = true;
        ed.take(content_in(to), None, Vec::new(), &mut None);
        let changes = std::mem::take(&mut ed.output);
        let mut ed = Editor::new(content_in(from), Default::default());
        ed.receiving = true;
        changes.into_iter().map(|c| ed.make(c)).collect()
    };
    let (mut m, mut t) = (steps(mine.0, mine.1), steps(theirs.0, theirs.1));
    for theirs in &mut t { for mine in &mut m { if !super::received::pass(mine, theirs) { return None; } } }
    // Its options are taken from whoever changed them.
    let mut options = theirs.1.json.clone();
    for key in mine.0.json.keys().chain(mine.1.json.keys()).filter(|k| *k != "content") {
        let (was, now) = (mine.0.json.get(key), mine.1.json.get(key));
        if was == now { continue; }
        if theirs.1.json.get(key) != theirs.0.json.get(key) && theirs.1.json.get(key) != now { return None; }
        match now { Some(v) => { options.insert(key.clone(), v.clone()); } None => { options.remove(key); } }
    }
    let made = |on: &Placed, steps: &[Made]| {
        let mut c = content_in(on);
        for s in steps { c.apply(&s.change); }
        let mut out = Placed { list: on.list.clone(), json: options.clone() };
        out.json.insert("content".into(), Json::Object(c.to_widget_content()));
        out
    };
    Some((made(theirs.1, &m), made(mine.1, &t)))
}

#[cfg(test)]
impl ChecklistEditor {
    pub(super) fn same_hidden(&self, other: &ChecklistEditor) -> bool { self.hidden == other.hidden }
}
