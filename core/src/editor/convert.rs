//! Converting notes from before checklist widgets (specs/old/smart-checklists-done-sections.md). A checklist's Done
//! section was lines of the note: a header (a U+FFFC holding a `done` mark), then the checked items, with `copy` marks
//! standing for the unchecked items they were nested in. Each becomes a checklist widget.

use super::Editor;
use super::content::{Change, Content, Fragment, LineData, NEWLINE, OBJECT, Placed, TAB};
use super::indentation::MAX_INDENT;
use crate::note::Note;
use crate::parse::Span;
use serde_json::{Value as Json, json};

/// A run of checklist lines, `first`…`last`, the first at `base`, and the line of its Done header.
#[derive(Debug, Clone, Copy)]
struct Group {
    first: usize,
    last: usize,
    base: usize,
    header: Option<usize>,
}

fn item_id(data: &LineData) -> Option<&str> {
    if !data.is_checkbox() { return None; }
    data.style.as_ref()?.get("id")?.as_str()
}

fn copy_id(o: &Placed) -> Option<&str> {
    (o.list == "checklist" && o.json.get("kind").and_then(Json::as_str) == Some("copy")).then(|| o.json.get("id")?.as_str())?
}

impl Editor {
    /// A copy, standing for an unchecked item: its id.
    fn copy_at(&self, line: usize) -> Option<&str> {
        if !self.content.lines[line].is_checkbox() { return None; }
        copy_id(self.content.objects.get(&self.content.content_start(line))?)
    }

    /// The checklist groups: each starts at a checklist line or a Done header, and takes in the checklist lines and
    /// headers after it indented at least as deep, and the lines nested deeper under them. A blank line, or any other
    /// line as shallow, ends it.
    fn groups(&self) -> Vec<Group> {
        let c = &self.content;
        let code = self.code_lines();
        let mut groups = Vec::new();
        let mut i = 0;
        while i < c.line_count() {
            if code[i] || !(c.lines[i].is_checkbox() || self.is_done_header(i)) { i += 1; continue; }
            let base = c.indent(i);
            let mut header = self.is_done_header(i).then_some(i);
            let mut j = i + 1;
            while j < c.line_count() && !code[j] {
                let is_header = self.is_done_header(j);
                if c.lines[j].is_checkbox() || is_header {
                    if c.indent(j) < base { break; }
                } else if c.indent(j) <= base || self.is_blank(j) { break; }
                if is_header && header.is_none() { header = Some(j); }
                j += 1;
            }
            groups.push(Group { first: i, last: j - 1, base, header });
            i = j;
        }
        groups
    }

    /// A Done header: a line that's one U+FFFC holding a `done` mark.
    fn is_done_header(&self, line: usize) -> bool {
        let c = &self.content;
        let start = c.content_start(line);
        c.end(line) == start + 1 && c.text[start] == OBJECT && !c.lines[line].has_marker()
            && c.objects.get(&start).is_some_and(|o| o.list == "checklist" && o.json.get("kind").and_then(|k| k.as_str()) == Some("done"))
    }
}

/// One line of a group (its text with its tabs and line break), the line of the note it was, and the lines nested
/// under it.
#[derive(Clone)]
struct Row {
    text: Fragment,
    data: LineData,
    origin: Option<usize>,
    kids: Vec<usize>,
}

fn newline() -> Fragment { Fragment { text: vec![NEWLINE], ..Default::default() } }

impl Row {
    fn new(indent: usize, content: Fragment, data: LineData, origin: Option<usize>) -> Row {
        let mut text = Fragment { text: vec![TAB; indent], ..Default::default() };
        text.append(content);
        text.append(newline());
        Row { text, data, origin, kids: Vec::new() }
    }

    fn indent(&self) -> usize { self.text.text.iter().take_while(|c| **c == TAB).count() }

    fn set_indent(&mut self, indent: usize) {
        let old = self.indent();
        if old == indent { return; }
        let mut text = Fragment { text: vec![TAB; indent], ..Default::default() };
        // What's after the tabs, with its formatting cut to it.
        let rest = std::mem::take(&mut self.text);
        text.append(Fragment {
            text: rest.text[old..].to_vec(),
            marks: rest.marks.into_iter().filter(|(_, s)| s.end() > old)
                .map(|(k, s)| { let a = s.location.max(old); (k, Span::new(a - old, s.end() - a)) }).collect(),
            objects: rest.objects.into_iter().map(|(at, o)| (at - old, o)).collect(),
        });
        self.text = text;
    }

    fn is_checkbox(&self) -> bool { self.data.is_checkbox() }
    fn id(&self) -> Option<String> { if self.is_copy() { None } else { item_id(&self.data).map(String::from) } }
    fn forget_id(&mut self) { if let Some(s) = self.data.style.as_mut() { s.remove("id"); } }

    fn mark(&self) -> Option<&Placed> {
        let at = self.indent();
        self.text.objects.iter().find(|(k, _)| *k == at).map(|(_, o)| o)
    }
    fn copy_id(&self) -> Option<String> { if self.is_checkbox() { copy_id(self.mark()?).map(String::from) } else { None } }
    fn is_copy(&self) -> bool { self.copy_id().is_some() }
}

/// One group being taken apart: its lines before its Done header, those after it, and what's under each.
struct Work {
    rows: Vec<Row>,
    active: Vec<usize>,
    done: Vec<usize>,
    base: usize,
}

impl Work {
    fn new(rows: Vec<Row>, g: Group) -> Work {
        let is_header = |r: &Row| !r.data.has_marker() && r.text.text.len() == r.indent() + 2
            && r.mark().is_some_and(|o| o.list == "checklist" && o.json.get("kind").and_then(Json::as_str) == Some("done"));
        let header = rows.iter().position(is_header);
        let split = header.unwrap_or(rows.len());
        let active: Vec<usize> = (0..split).collect();
        // Two Done sections in one group (two groups that have met) become one.
        let done: Vec<usize> = (split..rows.len()).filter(|&k| !is_header(&rows[k])).collect();
        let base = active.first().copied().or(header).map_or(g.base, |k| rows[k].indent());
        let mut w = Work { rows, active: Vec::new(), done: Vec::new(), base };
        w.active = w.forest(active);
        w.done = w.forest(done);
        w
    }

    /// Nests `lines` by their indents, giving the outermost.
    fn forest(&mut self, lines: Vec<usize>) -> Vec<usize> {
        let mut roots = Vec::new();
        let mut stack: Vec<usize> = Vec::new();
        for n in lines {
            while stack.last().is_some_and(|&t| self.rows[t].indent() >= self.rows[n].indent()) { stack.pop(); }
            match stack.last() { Some(&p) => self.rows[p].kids.push(n), None => roots.push(n) }
            stack.push(n);
        }
        roots
    }

    /// `nodes` and everything under them, in order.
    fn all(&self, nodes: &[usize]) -> Vec<usize> {
        let mut out = Vec::new();
        for &n in nodes { out.push(n); out.extend(self.all(&self.rows[n].kids)); }
        out
    }

    fn active_item(&self, id: &str) -> Option<usize> {
        self.all(&self.active).into_iter().find(|&n| self.rows[n].id().as_deref() == Some(id))
    }

    /// Moves a line and everything under it so the line is `indent` deep.
    fn reindent(&mut self, n: usize, indent: usize) {
        let delta = indent as isize - self.rows[n].indent() as isize;
        if delta == 0 { return; }
        for k in self.all(&[n]) {
            let to = (self.rows[k].indent() as isize + delta).clamp(0, MAX_INDENT as isize) as usize;
            self.rows[k].set_indent(to);
        }
    }

    /// Puts a line at the end of what's under `parent`, or of the group.
    fn append(&mut self, n: usize, parent: Option<usize>) {
        let indent = parent.map_or(self.base, |p| self.rows[p].indent() + 1);
        self.reindent(n, indent);
        match parent { Some(p) => self.rows[p].kids.push(n), None => self.active.push(n) }
    }

    /// A copy made into an item of its own again, with the text it last showed.
    fn uncopy(&mut self, n: usize, checked: bool) {
        let r = &self.rows[n];
        let shown: Vec<u16> = r.mark().and_then(|o| o.json.get("text")).and_then(Json::as_str).unwrap_or("")
            .replace('\n', "\u{2028}").encode_utf16().collect();
        let content = Fragment { text: shown, ..Default::default() };
        let item = Row::new(r.indent(), content, LineData::styled(json!({"style": "checklist", "checked": checked})), r.origin);
        self.rows[n] = Row { kids: std::mem::take(&mut self.rows[n].kids), ..item };
    }

    /// Checked items go back under the items their copies stood for, or to the end of the group.
    fn dissolve(&mut self) {
        for n in std::mem::take(&mut self.done) { self.merge_back(n, None); }
        // A copy anywhere but a Done section is just an item.
        for n in self.all(&self.active) { if self.rows[n].is_copy() { self.uncopy(n, false); } }
        for n in self.all(&self.active) { self.rows[n].forget_id(); }
    }

    fn merge_back(&mut self, n: usize, parent: Option<usize>) {
        let kids = std::mem::take(&mut self.rows[n].kids);
        let into = match self.rows[n].copy_id().and_then(|id| self.active_item(&id)) {
            Some(item) => item,
            None => {
                if self.rows[n].is_copy() { self.uncopy(n, true); }
                self.append(n, parent);
                n
            }
        };
        for kid in kids { self.merge_back(kid, Some(into)); }
    }

    /// The group's lines, in order.
    fn lines(mut self) -> Vec<Row> {
        self.dissolve();
        self.all(&self.active).into_iter().map(|n| self.rows[n].clone()).collect()
    }
}

/// A note whose Done sections have been made checklist widgets, and how: the changes to its text, in order, and where
/// the Done headers that are now widgets were in it.
pub(crate) struct Converted {
    pub note: Note,
    pub changes: Vec<Change>,
    pub headers: Vec<usize>,
}

/// `note` with each checklist that has a Done section made a checklist widget, in the header's own U+FFFC, so that
/// devices converting a note each on their own make the same changes. A checklist holding something a widget can't
/// becomes ordinary lines. None when there's nothing to convert.
pub(crate) fn converted(note: &Note) -> Option<Converted> {
    if note.get("checklist").and_then(Json::as_array).is_none_or(Vec::is_empty) { return None; }
    let mut ed = Editor::new(Content::from_note(note.clone()), Default::default());
    let (mut changes, mut headers) = (Vec::new(), Vec::new());
    for g in ed.groups().into_iter().rev() {
        if g.header.is_none() && (g.first..=g.last).all(|k| ed.copy_at(k).is_none()) { continue; }
        let c = &mut ed.content;
        let mut old: Vec<Row> = (g.first..=g.last).map(|k| Row {
            text: c.fragment(Span::new(c.start(k), c.next(k) - c.start(k))), data: c.lines[k].clone(), origin: Some(k), kids: Vec::new(),
        }).collect();
        if g.last + 1 == c.line_count() { old.last_mut().unwrap().text.append(newline()); }
        let rows = Work::new(old, g).lines();
        let mut list = Fragment::default();
        for r in &rows { list.append(r.text.clone()); }
        list.truncate(list.text.len().saturating_sub(1));
        let data: Vec<LineData> = rows.into_iter().map(|r| r.data).collect();
        let widget = g.header.filter(|_| !data.is_empty()).and_then(|header| Some((header, super::checklist_widget::holding(&list, &data)?)));
        let mut apply = |c: &mut Content, change: Change| { c.apply(&change); changes.push(change); };
        let cut = |at: usize, end: usize, line: LineData| Change { at, removed: end - at, text: Vec::new(), marks: Vec::new(), objects: Vec::new(), lines: vec![line] };
        if let Some((header, mut json)) = widget {
            // Keys a newer Goby gave the header stay.
            for (k, v) in &c.objects[&c.content_start(header)].json { json.entry(k).or_insert_with(|| v.clone()); }
            headers.push(c.content_start(header));
            let kept = c.lines[header].clone();
            if g.last > header { apply(c, cut(c.end(header), c.end(g.last), kept.clone())); }
            if g.first < header { apply(c, cut(c.start(g.first), c.start(header), kept)); }
            let at = c.content_start(g.first);
            c.objects.insert(at, Placed { list: "widgets".into(), json });
        } else if data.is_empty() {
            // A header alone.
            let line = c.lines.get(g.last + 1).cloned().unwrap_or_default();
            apply(c, cut(c.start(g.first), c.next(g.last), line));
        } else {
            let at = c.start(g.first);
            apply(c, Change { at, removed: c.end(g.last) - at, text: list.text, marks: list.marks, objects: list.objects, lines: data });
        }
    }
    if changes.is_empty() && headers.is_empty() { return None; }
    ed.content.forget_smart_checklists();
    let mut out = note.clone();
    let made = ed.content.to_note();
    for k in super::content::owned_keys() { match made.get(k) { Some(v) => { out.insert(k.into(), v.clone()); } None => { out.remove(k); } } }
    Some(Converted { note: crate::note::canonical(out), changes, headers })
}
