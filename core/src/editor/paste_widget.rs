//! What a `:paste` does with each thing that's copied (specs/features/paste-widget.md): written into the note's text, or
//! into a table's cells, the widget moving on past it.

use super::content::{Change, Content, LineData, NEWLINE, Placed, TAB};
use super::markdown::FirstLine;
use super::tables::{Cell, Table};
use super::{Edit, Editor, Run};
use crate::note::Note;
use crate::parse::Span;
use crate::table_paste::{CellPasteStep, TableShape, cell_paste_step};
use crate::widgets::{Direction, Kind, Widget};
use serde_json::{Value as Json, json};

/// Something that was copied.
#[derive(Debug, Clone, PartialEq)]
pub enum CopiedItem {
    /// Goby's own format: it goes in as it is.
    Note(Note),
    /// Another app's text with its formatting (as for `Input::PasteRich`), or without any.
    Rich(Note),
    Text(String),
}

/// One `:paste`'s write, an undo step of its own. `table`: it wrote in the one at this place, so.
#[derive(Debug, Clone, PartialEq)]
pub struct Written { pub edit: Edit, pub table: Option<(usize, CellPasteStep)> }

fn is_paste(o: &Placed) -> bool { o.list == "widgets" && o.json.get("kind").and_then(Json::as_str) == Some("paste") }
fn overwrites(widget: &Note) -> bool { widget.get("paste").and_then(|p| p.get("overwrite")) == Some(&Json::Bool(true)) }

/// A line of what's written in place of some of the note's.
enum Line { Kept(usize), New(Content, Vec<LineData>) }

impl CopiedItem {
    /// Without the line breaks around it, which would only leave empty lines. None: there's nothing in it.
    fn trimmed(self) -> Option<CopiedItem> {
        let whole = |note: Note| {
            let c = Content::from_note(note);
            let is_break = |u: &u16| *u == NEWLINE;
            let start = c.text.iter().position(|u| !is_break(u))?;
            let end = c.text.iter().rposition(|u| !is_break(u))? + 1;
            (!String::from_utf16_lossy(&c.text).trim().is_empty()).then(|| c.part(Span::new(start, end - start)).to_note())
        };
        Some(match self {
            CopiedItem::Note(n) => CopiedItem::Note(whole(n)?),
            CopiedItem::Rich(n) => CopiedItem::Rich(whole(n)?),
            CopiedItem::Text(t) => { let t = t.trim_matches(['\n', '\r']); if t.trim().is_empty() { return None; } CopiedItem::Text(t.into()) }
        })
    }
}

impl Editor {
    /// Whether the note has a `:paste`, in its text or a table, and how many.
    pub fn paste_widgets(&self) -> usize {
        self.content.objects.iter().map(|(at, o)| if is_paste(o) { 1 } else { self.pastes_in(*at).len() }).sum()
    }
    /// Where the first is, or the table it's in.
    pub fn first_paste_widget(&self) -> Option<usize> { self.content.objects.iter().find(|(at, o)| is_paste(o) || !self.pastes_in(**at).is_empty()).map(|(at, _)| *at) }
    fn pastes_in(&self, table: usize) -> Vec<(usize, usize)> {
        let Some(all) = self.content.objects.get(&table).filter(|o| o.list == "tables").and_then(|o| o.json.get("widgets")?.as_array()) else { return vec![] };
        let place = |w: &Json, key: &str| w.get(key).and_then(Json::as_u64).unwrap_or(0) as usize;
        all.iter().filter(|w| w.get("kind").and_then(Json::as_str) == Some("paste")).map(|w| (place(w, "row"), place(w, "column"))).collect()
    }

    /// Writes something copied into every `:paste` there is, `selection` staying in the text it's in.
    pub fn write_copied(&mut self, item: CopiedItem, selection: &[Span]) -> Vec<Written> {
        let Some(item) = item.trimmed() else { return vec![] };
        let mut out = vec![];
        let mut selection = selection.to_vec();
        // (Not the ones that what's copied may itself hold.)
        let mut places: Vec<usize> = self.content.objects.iter().filter(|(at, o)| is_paste(o) || !self.pastes_in(**at).is_empty()).map(|(at, _)| *at).collect();
        // Those in the text first, as tables stay where they are when their cells change.
        places.sort_by_key(|at| self.content.objects[at].list == "tables");
        for n in 0..places.len() {
            let at = places[n];
            let Some(o) = self.content.objects.get(&at) else { continue };
            if !is_paste(o) {
                let mut cells = self.pastes_in(at);
                for k in 0..cells.len() {
                    self.step_before = selection.clone();
                    let Some(step) = self.write_in_table(&item, at, cells[k]) else { continue };
                    for c in &mut cells { *c = step.map(*c); }
                    out.push(Written { edit: self.written(selection.clone()), table: Some((at, step)) });
                }
                continue;
            }
            self.step_before = selection.clone();
            let Some(map) = self.write_in_text(&item, at) else { continue };
            for p in &mut places { *p = map(*p); }
            for s in &mut selection { let (a, b) = (map(s.location), map(s.end())); *s = Span::new(a.min(b), a.abs_diff(b)); }
            out.push(Written { edit: self.written(selection.clone()), table: None });
        }
        out
    }
    /// Takes every `:paste` out, with the lines of those in the text, in one step.
    pub fn delete_paste_widgets(&mut self, selection: &[Span]) -> Edit {
        self.step_before = selection.to_vec();
        let mut after = selection.to_vec();
        let places: Vec<usize> = self.content.objects.keys().rev().copied().collect();
        for at in places {
            if is_paste(&self.content.objects[&at]) {
                let c = &self.content;
                let k = c.line_of(at);
                // The note's last line takes the line break before it instead.
                let (start, end) = if k + 1 < c.line_count() { (c.start(k), c.start(k + 1)) } else { (c.start(k).saturating_sub(1), c.end(k)) };
                let lines = vec![if end > c.end(k) { c.lines[k + 1].clone() } else if k > 0 { c.lines[k - 1].clone() } else { LineData::default() }];
                let change = Change { at: start, removed: end - start, text: vec![], marks: vec![], objects: vec![], lines };
                for s in &mut after { let (a, b) = (change.map(s.location), change.map(s.end())); *s = Span::new(a, b - a); }
                self.change(change);
                continue;
            }
            let cells = self.pastes_in(at);
            let Some(mut t) = self.table(at).filter(|_| !cells.is_empty()) else { continue };
            for (r, c) in cells { t.cells[r][c] = Cell::default(); }
            if let Some(c) = self.replace_table(at, &t) { self.change(c); }
        }
        self.written(after)
    }
    fn written(&mut self, selection: Vec<Span>) -> Edit {
        self.commit(Run::Alone, selection.clone());
        self.drop_stale_folds();
        Edit { changes: std::mem::take(&mut self.output), selection, ..Default::default() }
    }

    /// What's copied, as lines of the note.
    fn as_lines(&self, item: &CopiedItem, first: FirstLine) -> Content {
        match item {
            CopiedItem::Note(n) => Content::from_note(super::converted(n).map_or_else(|| n.clone(), |c| c.note)),
            CopiedItem::Rich(n) => self.imported_rich(n.clone(), first),
            CopiedItem::Text(t) => self.import(t, first, false, vec![]),
        }
    }

    /// Writes where the `:paste` at `at` points, and says where what was in the note went.
    fn write_in_text(&mut self, item: &CopiedItem, at: usize) -> Option<Box<dyn Fn(usize) -> usize>> {
        let c = &self.content;
        let widget = c.objects.get(&at)?.json.clone();
        let up = Widget::from_json(at, &Json::Object(widget.clone())).direction.vertical() == Direction::Up;
        let own = c.line_of(at);
        // The kind of the one thing on a line, if it's an image, a table or a widget.
        let only = |k: usize| c.objects.get(&c.content_start(k)).filter(|o| c.end(k) == c.content_start(k) + 1 && matches!(o.list.as_str(), "images" | "tables" | "widgets"));
        // The line that's overwritten after line `k`; or whether an `:end` is there. None: there are no more lines.
        let next = |mut k: usize| -> Option<Result<usize, ()>> {
            loop {
                k = if up { k.checked_sub(1)? } else if c.next(k) >= c.text.len() { return None } else { k + 1 };
                let Some(o) = only(k) else { return Some(Ok(k)) };
                if Widget::from_json(0, &Json::Object(o.json.clone())).kind == Kind::End && o.list == "widgets" { return Some(Err(())); }
            }
        };
        let found = if overwrites(&widget) { next(own) } else { None };
        // Overwriting, and up against an `:end`: it inserts from here on.
        let then_insert = match found { Some(Ok(k)) => next(k) == Some(Err(())), Some(Err(())) => true, None => false };
        let mut new = self.as_lines(item, if let Some(Ok(k)) = found && c.lines[k].has_marker() { FirstLine::Strip } else { FirstLine::Convert });
        // (Headings already in the note keep their own IDs.)
        let known: Vec<&Json> = c.lines.iter().filter_map(|l| l.anchor.as_ref()?.get("id")).collect();
        for l in &mut new.lines { if l.anchor.as_ref().and_then(|a| a.get("id")).is_some_and(|id| known.contains(&id)) { l.anchor = None; } }
        // How far in it goes, but for an image or a table over a whole line.
        let whole = matches!(found, Some(Ok(_))) && new.has_line_objects();
        let base = if whole { 0 } else { c.indent(if let Some(Ok(k)) = found { k } else { own }) };
        for k in (0..new.line_count()).rev() {
            if base == 0 || k > 0 && new.start(k) == new.end(k) { continue; }
            let data = new.lines[k].clone();
            new.apply(&Change { at: new.start(k), removed: 0, text: vec![TAB; base], marks: vec![], objects: vec![], lines: vec![data] });
        }
        let mut data = new.lines.clone();
        let (range, lines) = match found {
            Some(Ok(k)) => {
                // The line keeps what it is: an item, a heading.
                if !whole && let Some(style) = &c.lines[k].style { for d in &mut data { d.style = Some(style.clone()); } data[0].anchor = c.lines[k].anchor.clone(); }
                let new = Line::New(new, data);
                if up { ((k, own), std::iter::once(Line::Kept(own)).chain([new]).chain((k + 1..own).map(Line::Kept)).collect::<Vec<_>>()) }
                else { ((own, k), (own + 1..k).map(Line::Kept).chain([new, Line::Kept(own)]).collect()) }
            }
            // Only added to: the widget's own line stays as it is, for whoever else is in the note.
            _ => {
                let mut f = new.fragment(Span::new(0, new.text.len()));
                let (place, added) = if up {
                    f.text.insert(0, NEWLINE);
                    for m in &mut f.marks { m.1.location += 1; }
                    for o in &mut f.objects { o.0 += 1; }
                    data.insert(0, c.lines[own].clone());
                    (c.end(own), f.text.len())
                } else {
                    f.text.push(NEWLINE);
                    data.push(c.lines[own].clone());
                    (c.start(own), f.text.len())
                };
                self.change(Change { at: place, removed: 0, text: f.text, marks: f.marks, objects: f.objects, lines: data });
                if then_insert { self.insert_from_now(if up { at } else { at + added }); }
                // (What's at the end of the widget's line stays there, going up.)
                return Some(Box::new(move |p: usize| if p > place || !up && p == place { p + added } else { p }));
            }
        };
        let (start, end) = (c.start(range.0), c.end(range.1));
        let mut all = super::content::Fragment::default();
        let (mut styles, mut moved, mut landed) = (vec![], vec![], 0);
        for (n, line) in lines.into_iter().enumerate() {
            if n > 0 { all.text.push(NEWLINE); }
            let to = start + all.text.len();
            match line {
                Line::Kept(k) => { moved.push((c.start(k), c.end(k), to)); all.append(c.fragment(Span::new(c.start(k), c.end(k) - c.start(k)))); styles.push(c.lines[k].clone()); }
                Line::New(f, data) => { landed = to; all.append(f.fragment(Span::new(0, f.text.len()))); styles.extend(data); }
            }
        }
        let grown = all.text.len();
        self.change(Change { at: start, removed: end - start, text: all.text, marks: all.marks, objects: all.objects, lines: styles });
        let map = move |p: usize| {
            if p < start { return p; }
            if p > end { return p - (end - start) + grown; }
            moved.iter().find(|(a, b, _)| p >= *a && p <= *b).map_or(landed, |(a, _, to)| to + p - a)
        };
        if then_insert { self.insert_from_now(map(at)); }
        Some(Box::new(map))
    }
    fn insert_from_now(&mut self, at: usize) {
        let Some(mut json) = self.content.objects.get(&at).filter(|o| is_paste(o)).map(|o| o.json.clone()) else { return };
        json.insert("paste".into(), json!({ "overwrite": false }));
        self.set_object(at, json);
    }

    /// What's copied, a cell for each line, or for each image.
    fn as_cells(&self, item: &CopiedItem) -> Vec<Cell> {
        if let CopiedItem::Text(t) = item {
            return self.trim_cells(t.lines().map(|l| self.importing(|o| Cell::read(l.trim(), o))).collect());
        }
        let c = self.as_lines(item, FirstLine::Convert);
        let images: Vec<Cell> = c.objects.values().filter(|o| o.list == "images").map(|o| Cell { image: Some(o.json.clone()), ..Default::default() }).collect();
        if !images.is_empty() { return images; }
        let mut out = vec![];
        for k in 0..c.line_count() {
            // A table's rows are lines too.
            if let Some(t) = c.objects.get(&c.content_start(k)).filter(|o| o.list == "tables") {
                out.extend(Table::from_json(&t.json).cells.into_iter().map(|row| if row.len() == 1 { row.into_iter().next().unwrap_or_default() } else {
                    let words: Vec<String> = row.iter().map(|c| String::from_utf16_lossy(&c.text.text).replace('\u{FFFC}', "")).collect();
                    Cell::of(&Content::plain(words.join(" ").trim()))
                }));
                continue;
            }
            let mut line = c.part(Span::new(c.content_start(k), c.end(k) - c.content_start(k)));
            let others: Vec<usize> = line.objects.iter().filter(|(_, o)| !matches!(o.list.as_str(), "links" | "stamps")).map(|(at, _)| *at).collect();
            for at in others.into_iter().rev() { let data = line.lines[0].clone(); line.apply(&Change { at, removed: 1, text: vec![], marks: vec![], objects: vec![], lines: vec![data] }); }
            line.lines[0] = LineData::default();
            out.push(Cell::of(&line));
        }
        self.trim_cells(out)
    }
    /// Without the empty ones at either end.
    fn trim_cells(&self, mut all: Vec<Cell>) -> Vec<Cell> {
        while all.last().is_some_and(Cell::is_empty) { all.pop(); }
        let from = all.iter().position(|c| !c.is_empty()).unwrap_or(all.len());
        all.split_off(from)
    }
    fn write_in_table(&mut self, item: &CopiedItem, at: usize, (row, column): (usize, usize)) -> Option<CellPasteStep> {
        let mut t = self.table(at)?;
        let widget = t.cells.get(row)?.get(column)?.text.objects.iter().find(|o| is_paste(&o.1))?.1.json.clone();
        let pieces = self.as_cells(item);
        if pieces.is_empty() { return None; }
        let shape = TableShape { rows: t.rows() as u32, columns: t.columns() as u32, frozen_rows: t.frozen_rows as u32, frozen_columns: t.frozen_columns as u32 };
        let step = cell_paste_step(Json::Object(widget).to_string(), shape, row as u32, column as u32)?;
        if let Some(r) = step.inserted_row { t.insert_row(r as usize); }
        if let Some(c) = step.inserted_column { t.insert_column(c as usize); }
        if let Some(r) = step.frozen_rows { t.frozen_rows = r as usize; }
        if let Some(c) = step.frozen_columns { t.frozen_columns = c as usize; }
        let (r, c) = (step.pieces_at.row as usize, step.pieces_at.column as usize);
        let taken = step.moves_to.map(|to| (to, t.cells[r][c].clone()));
        let line = if step.across_row { vec![pieces] } else { pieces.into_iter().map(|p| vec![p]).collect() };
        t.paste(r, c, Table::of_cells(line));
        if let Some((to, cell)) = taken { t.cells[to.row as usize][to.column as usize] = cell; }
        if let Some(n) = step.crossed
            && let Some(o) = t.cells[step.widget.row as usize][step.widget.column as usize].text.objects.iter_mut().find(|o| is_paste(&o.1))
            && let Some(options) = o.1.json.get_mut("paste").and_then(Json::as_object_mut) {
            if n == 0 { options.remove("crossed"); } else { options.insert("crossed".into(), n.into()); }
        }
        let change = self.replace_table(at, &t)?;
        self.change(change);
        Some(step)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::Settings;

    fn editor(note: Json) -> Editor { Editor::new(Content::from_note(note.as_object().unwrap().clone()), Settings::default()) }
    fn text(e: &Editor) -> String { String::from_utf16_lossy(&e.content.text).replace('\u{FFFC}', "*") }
    fn copy(e: &mut Editor, t: &str) -> Vec<Written> { e.write_copied(CopiedItem::Text(t.into()), &[Span::new(0, 0)]) }
    fn paste(at: usize, more: Json) -> Json { let mut w = json!({"location": at, "kind": "paste"}); w.as_object_mut().unwrap().extend(more.as_object().unwrap().clone()); w }

    #[test]
    fn inserting_puts_the_newest_nearest() {
        let mut e = editor(json!({"text": "a\n\t\u{FFFC}\nb", "widgets": [paste(3, json!({"direction": "down"}))]}));
        assert!(copy(&mut e, " \n").is_empty());
        copy(&mut e, "one\n");
        copy(&mut e, "two\nthree");
        assert_eq!(text(&e), "a\n\tone\n\ttwo\n\tthree\n\t*\nb");
        e.undo();
        assert_eq!(text(&e), "a\n\tone\n\t*\nb", "each write is its own step");
        let mut e = editor(json!({"text": "\u{FFFC}", "widgets": [paste(0, json!({"direction": "up"}))]}));
        copy(&mut e, "one");
        copy(&mut e, "==two==");
        assert_eq!(text(&e), "*\ntwo\none");
        assert_eq!(e.content.to_note()["highlights"], json!([[2, 3, "yellow"]]));
    }

    #[test]
    fn overwriting_keeps_what_a_line_is_and_stops_at_an_end() {
        let widgets = json!([paste(0, json!({"direction": "down", "paste": {"overwrite": true}})), {"location": 6, "kind": "sum"}, {"location": 12, "kind": "end"}]);
        let mut e = editor(json!({"text": "\u{FFFC}\none\n\u{FFFC}\ntwo\n\u{FFFC}\nthree", "widgets": widgets, "styles": [{"line": 1, "style": "bullet"}]}));
        let w = copy(&mut e, "- 1");
        assert_eq!((text(&e).as_str(), w.len()), ("1\n*\n*\ntwo\n*\nthree", 1));
        assert_eq!(e.content.lines[0].name(), "bullet");
        copy(&mut e, "2");
        assert_eq!(text(&e), "1\n*\n2\n*\n*\nthree", "over the sum");
        assert_eq!(e.content.objects[&6].json["paste"]["overwrite"], json!(false), "up against the end, it inserts");
        copy(&mut e, "3");
        assert_eq!(text(&e), "1\n*\n2\n3\n*\n*\nthree");
    }

    #[test]
    fn the_selection_stays_in_its_text() {
        let mut e = editor(json!({"text": "one\n\u{FFFC}\nend", "widgets": [paste(4, json!({"direction": "up", "paste": {"overwrite": true}}))]}));
        let w = e.write_copied(CopiedItem::Text("longer".into()), &[Span::new(6, 3)]);
        assert_eq!((text(&e).as_str(), w[0].edit.selection[0]), ("*\nlonger\nend", Span::new(9, 3)));
    }

    #[test]
    fn cells_take_a_line_each() {
        let cell = |t: &str| json!(t);
        let table = json!({"location": 0, "cells": [[cell("a"), cell("b")], ["\u{FFFC}", "c"]], "widgets": [{"row": 1, "column": 0, "location": 0, "kind": "paste", "direction": "down"}]});
        let mut e = editor(json!({"text": "\u{FFFC}", "tables": [table]}));
        assert_eq!(e.paste_widgets(), 1);
        let w = copy(&mut e, "x\ny");
        let t = e.table(0).unwrap();
        let shown: Vec<Vec<String>> = t.cells.iter().map(|r| r.iter().map(|c| String::from_utf16_lossy(&c.text.text).replace('\u{FFFC}', "*")).collect()).collect();
        assert_eq!(shown, [["a", "b"], ["x", "y"], ["*", "c"]]);
        assert_eq!(w[0].table.as_ref().unwrap().1.inserted_row, Some(1));
        e.delete_paste_widgets(&[Span::new(0, 0)]);
        assert_eq!(e.paste_widgets(), 0);
        e.undo();
        assert_eq!(e.paste_widgets(), 1);
    }
}
