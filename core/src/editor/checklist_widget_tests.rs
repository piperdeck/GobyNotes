//! Checklist widgets' tests (specs/features/checklist-widget.md), in the notation of `tests.rs`: a list is written as its
//! lines are, all of them, Done or not, and in a note each of a widget's lines starts with `│`.

use super::checklist_widget::list_lines;
use super::content::Content;
use super::tests::{note, replays, show, ty};
use super::*;
use crate::parse::Span;
use serde_json::{Value as Json, json};

/// A note, with the widget's editor when the cursor's in one.
struct Note_ { ed: Editor, list: Option<ChecklistEditor>, sel: Span }

fn auto() -> Settings { Settings { auto_checklist_widgets: true, ..Settings::default() } }

impl Note_ {
    /// `top`, a widget with `list` in it (with the cursor), and `end`.
    fn with(list: &str) -> Note_ {
        let (c, sel) = note(list);
        let mut n = json!({"text": "top\n\u{FFFC}\nend", "collapsed": [1]});
        n["widgets"] = json!([{"location": 1 + 3, "kind": "checklist", "direction": "down", "content": Json::Object(c.to_widget_content())}]);
        let ed = Editor::new(Content::from_note(crate::note::normalize(n.as_object().unwrap().clone())), auto());
        let list = ed.checklist_editor(4).unwrap();
        // The cursor, among the lines that show.
        let place = |p: usize| {
            let k = c.line_of(p);
            let text = &c.text[c.start(k)..c.end(k)];
            let shown = list.content();
            let line = (0..shown.line_count()).find(|&j| &shown.text[shown.start(j)..shown.end(j)] == text).expect("the cursor's line shows");
            shown.start(line) + p - c.start(k)
        };
        let (a, b) = (place(sel.location), place(sel.end()));
        Note_ { ed, list: Some(list), sel: Span::new(a, b - a) }
    }

    fn plain(s: &str) -> Note_ { let (c, sel) = note(s); Note_ { ed: Editor::new(c, auto()), list: None, sel } }

    fn enter(&mut self, edit: &Edit) {
        self.sel = edit.selection[0];
        self.list = None;
        if let Some(c) = edit.cells.first() {
            self.list = self.ed.checklist_editor(self.sel.location);
            assert!(self.list.is_some(), "a cursor in no widget");
            self.sel = c.span;
        }
    }

    #[track_caller]
    fn input(&mut self, input: Input) -> &mut Self {
        let before = self.ed.content.clone();
        let steps = self.ed.undo.len();
        let was = (self.list.as_ref().map_or(self.sel, |w| w.selection(self.sel)), self.list.is_some());
        if let Some(list) = self.list.as_mut() {
            let shown = list.content().clone();
            let e = self.ed.input_at_checklist(list, input, &[self.sel]);
            replays(&before, &e.edit, &self.ed.content);
            if e.inside {
                if e.at == 4 && before.objects.len() == self.ed.content.objects.len() { replays(&shown, &e.list, list.content()); }
                self.sel = e.list.selection[0];
                let fresh = self.ed.checklist_editor(e.at).unwrap();
                assert_eq!(list.content(), fresh.content(), "the list's editor");
                assert!(list.same_hidden(&fresh), "what's hidden");
            } else { self.list = None; self.sel = e.edit.selection[0]; }
        } else {
            let e = self.ed.input(input, &[self.sel]);
            replays(&before, &e, &self.ed.content);
            self.enter(&e);
        }
        // Undone and redone.
        let (after, end) = (self.ed.content.clone(), (self.sel, self.list.is_some()));
        if self.ed.undo.len() > steps {
            let mut edit = Edit::default();
            while self.ed.undo.len() > steps { edit = self.ed.undo(); }
            assert_eq!(self.ed.content, before, "undo");
            assert_eq!((edit.cells.first().map_or(edit.selection[0], |c| c.span), !edit.cells.is_empty()), was, "the cursor after undo");
            while self.ed.can_redo() { edit = self.ed.redo(); }
            assert_eq!(self.ed.content, after, "redo");
            assert_eq!((edit.cells.first().map_or(edit.selection[0], |c| c.span), !edit.cells.is_empty()), end, "the cursor after redo");
        }
        self
    }

    #[track_caller]
    fn types(&mut self, keys: &str) -> &mut Self {
        for k in keys.chars() {
            self.input(match k { '⏎' => Input::Return, '⌫' => Input::Backspace, '⌦' => Input::Delete, '⇥' => Input::Tab, '⇤' => Input::Backtab, c => ty(&c.to_string()) });
        }
        self
    }

    /// The note, each widget's whole list in its place.
    fn shown(&self) -> String {
        let c = &self.ed.content;
        let whole = show(c, if self.list.is_some() { Span::new(usize::MAX / 2, 0) } else { self.sel });
        let mut out = Vec::new();
        for (k, line) in whole.split('\n').enumerate() {
            let at = c.content_start(k);
            let Some(list) = self.ed.checklist(at) else { out.push(line.to_string()); continue };
            // The cursor, in the whole list.
            let mut sel = Span::new(usize::MAX / 2, 0);
            if let Some(w) = self.list.as_ref().filter(|w| w.at() == at) {
                let shown = w.content();
                let mut from = 0;
                let mut lines = Vec::new();
                for j in 0..shown.line_count() {
                    let is = |k: usize| list.lines[k] == shown.lines[j] && list.text[list.start(k)..list.end(k)] == shown.text[shown.start(j)..shown.end(j)];
                    let Some(k) = (from..list.line_count()).find(|&k| is(k)) else { break };
                    lines.push(k);
                    from = k + 1;
                }
                let place = |p: usize| { let j = shown.line_of(p); lines.get(j).map_or(list.text.len(), |&k| list.start(k) + p - shown.start(j)) };
                sel = Span::new(place(self.sel.location), place(self.sel.end()) - place(self.sel.location));
            }
            let lead = "\t".repeat(c.indent(k));
            for l in show(&list, sel).split('\n') { out.push(format!("{lead}│{l}")); }
        }
        out.join("\n")
    }

    #[track_caller]
    fn is(&mut self, s: &str) -> &mut Self { assert_eq!(self.shown(), s); self }

    /// `is`, for the widget with nothing but it between `top` and `end`.
    #[track_caller]
    fn list(&mut self, s: &str) -> &mut Self {
        let all = s.split('\n').map(|l| format!("│{l}")).collect::<Vec<_>>().join("\n");
        self.is(&format!("top\n{all}\nend"))
    }

    fn done(&self) -> Vec<String> {
        let d = self.ed.done_rows(4).unwrap();
        let c = Content::from_note(d.note);
        d.lines.iter().enumerate().map(|(k, (_, only))| format!("{}{}", if *only { "~" } else { "" }, String::from_utf16_lossy(&c.text[c.start(k)..c.end(k)]))).collect()
    }

    /// Clicks the box on a line of the list, counted among those that show.
    #[track_caller]
    fn check(&mut self, line: usize) -> &mut Self {
        let at = self.list.as_ref().unwrap().content().start(line);
        self.input(Input::ToggleChecked { nested: false, at: Some(at) })
    }

    /// Does `op`, with the cursor staying in the list.
    #[track_caller]
    fn op(&mut self, op: ChecklistOp) -> &mut Self {
        self.ed.input(Input::Checklist { at: 4, op }, &[Span::new(4, 0)]);
        self.sel = self.list.as_mut().unwrap().refresh(&self.ed, 4, &[self.sel]).unwrap().selection[0];
        self
    }
}

#[track_caller]
fn check(before: &str, keys: &str, after: &str) { Note_::with(before).types(keys).list(after); }

#[test]
fn typing_in_a_list() {
    check("{c}egg|", "s", "{c}eggs|");
    check("{c}eggs|", "⏎milk", "{c}eggs\n{c}milk|");
    check("{c}eggs|\n{c}milk", "⌦", "{c}eggs|milk");
    // A run of typing is one step.
    let mut e = Note_::with("{c}|");
    let mut at = Span::new(0, 0);
    for k in ["m", "i", "l", "k", "\n", "a", "b"] {
        at = e.ed.input_at_checklist(e.list.as_mut().unwrap(), if k == "\n" { Input::Return } else { ty(k) }, &[at]).list.selection[0];
    }
    assert_eq!(e.ed.undo.len(), 3);
    e.ed.undo();
    e.ed.undo();
    assert_eq!(e.ed.checklist(4).unwrap().text, "milk".encode_utf16().collect::<Vec<_>>());
    // Brackets pair, a stamp and a tag can be made, and a heading, a quote or a widget can't.
    check("{c}|", "(a)", "{c}(a)|");
    check("{c}a\n\t|", "# b", "{c}a\n\t# b|");
    check("{c}a\n\t|", "> b", "{c}a\n\t> b|");
    check("{c}a\n\t|", "1. b", "{c}a\n\t1. b|");
    check("{c}a\n\t|", ";sum ", "{c}a\n\t;sum |");
    check("{c}a\n\t|", "```⏎", "{c}a\n\t```\n\t|");
    check("{c}a\n\t|", "- b", "{c}a\n\t{b}b|".replace("\t{b}", "{b}\t").as_str());
    check("{c}a\n\t|", "-[b", "{c}a\n{c}\tb|");
    let mut e = Note_::with("{c}|");
    e.types(";today ");
    assert_eq!(e.ed.checklist(4).unwrap().objects[&0].list, "stamps");
}

#[test]
fn done_is_worked_out_from_the_checks() {
    let mut e = Note_::with("{c}a|\n{x}b\n{c}p\n{x}\tc\n\t\tnote\n{c}\td\n\t{x}e".replace("\t{x}", "{x}\t").as_str());
    assert_eq!(e.done(), ["b", "~p", "\tc", "\t\tnote", "\te"]);
    // The last thing under an item checked: it's still not done itself.
    e.check(2).list("{c}a|\n{x}b\n{c}p\n{x}\tc\n\t\tnote\n{x}\td\n{x}\te");
    assert_eq!(e.done(), ["b", "~p", "\tc", "\t\tnote", "\td", "\te"]);
    // Unchecking brings it back where it was, and an item it's nested in with it.
    e.check(1).list("{c}a|\n{x}b\n{x}p\n{x}\tc\n\t\tnote\n{x}\td\n{x}\te");
    assert_eq!(e.done(), ["b", "p", "\tc", "\t\tnote", "\td", "\te"]);
    e.op(ChecklistOp::Toggle { line: 5 }).list("{c}a|\n{x}b\n{c}p\n{x}\tc\n\t\tnote\n{c}\td\n{x}\te");
    e.op(ChecklistOp::Delete { line: 3 }).list("{c}a|\n{x}b\n{c}p\n{c}\td\n{x}\te");
    e.op(ChecklistOp::DeleteDone).list("{c}a|\n{c}p\n{c}\td");
    e.check(1).op(ChecklistOp::UncheckDone).list("{c}a|\n{c}p\n{c}\td");
}

#[test]
fn a_widget_can_have_no_done_section() {
    let shown = |e: &Note_| String::from_utf16_lossy(&e.ed.checklist_editor(4).unwrap().content().text);
    let mut e = Note_::with("{c}a|\n{x}b\n{c}c");
    e.op(ChecklistOp::SetDone { on: false }).list("{c}a|\n{x}b\n{c}c");
    assert!(e.done().is_empty());
    assert_eq!(shown(&e), "a\nb\nc");
    // The list's editor takes it in as it does any change from outside it, and checked items stay where they are.
    e.list = e.ed.checklist_editor(4);
    e.check(0).list("{x}a|\n{x}b\n{c}c");
    e.types("!").list("{x}a!|\n{x}b\n{c}c");
    assert_eq!(shown(&e), "a!\nb\nc");
    let json = &e.ed.content.objects[&4].json;
    assert!(json["doneSection"] == json!(false) && json["content"].get("doneSection").is_none(), "{json:?}");
    e.op(ChecklistOp::SetDone { on: true });
    assert!(e.ed.content.objects[&4].json.get("doneSection").is_none());
    assert_eq!((shown(&e).as_str(), e.done().len()), ("c", 2));
}

#[test]
fn widgets_left_next_to_each_other_become_one() {
    let two = |one: &str, between: &str, two: &str| {
        let widget = |at: usize, s: &str| json!({"location": at, "kind": "checklist", "direction": "down", "content": Json::Object(note(s).0.to_widget_content())});
        let n = json!({"text": format!("\u{FFFC}\n{between}\u{FFFC}\nend"), "collapsed": [0], "widgets": [widget(0, one), widget(2 + between.len(), two)]});
        Note_ { ed: Editor::new(Content::from_note(crate::note::normalize(n.as_object().unwrap().clone())), auto()), list: None, sel: Span::new(2, 0) }
    };
    let count = |e: &Note_| e.ed.content.objects.len();
    let text = |e: &Note_| list_lines(&e.ed.content.objects[&0].json).into_iter().map(|(t, done)| String::from_utf16_lossy(&t) + if done { " ✓" } else { "" }).collect::<Vec<_>>();
    // The line between them goes, and the caret is where they join.
    let mut e = two("{c}a|\n{x}b", "\n", "{x}c\n{c}d|");
    let before = e.ed.content.clone();
    e.input(Input::Backspace);
    assert_eq!((count(&e), text(&e)), (1, vec!["a".into(), "b ✓".into(), "c ✓".into(), "d".to_string()]));
    e.types("!");
    assert_eq!(text(&e)[0], "a!");
    // In one step, that undoes both.
    e.ed.undo();
    e.ed.undo();
    assert_eq!(e.ed.content, before);
    // An item made right under one, or right above one, goes in it, with the caret.
    let mut e = two("{c}a|", "x\n", "{c}b|");
    e.sel = Span::new(2, 1);
    e.input(Input::ToggleList("checklist".into()));
    assert_eq!((count(&e), text(&e)), (1, vec!["a".into(), "x".into(), "b".to_string()]));
    assert_eq!((e.sel, e.list.is_some()), (Span::new(2, 1), true));
    // An empty one adds no item, and those not equally indented stay apart.
    let mut e = two("{c}|", "\n", "{c}b|");
    e.input(Input::Backspace);
    assert_eq!(text(&e), ["b"]);
    let mut e = two("{c}a|", "\n\t", "{c}b|");
    e.sel = Span::new(2, 0);
    e.input(Input::Backspace);
    assert_eq!(count(&e), 2);
    // One that's there already, from two people's edits, waits until it's edited: typing elsewhere leaves it.
    let mut e = two("{c}a|", "", "{c}b|");
    e.sel = Span::new(6, 0);
    e.types("!");
    assert_eq!(count(&e), 2);
}

#[test]
fn an_option_changed_while_someone_types_is_kept() {
    let e = Note_::with("{c}a|\n{c}b");
    let was = e.ed.content.objects[&4].clone();
    let mut mine = was.clone();
    mine.json.insert("doneSection".into(), json!(false));
    let mut other = Note_::with("{c}a|\n{c}b");
    other.types("!");
    let theirs = other.ed.content.objects[&4].clone();
    let (a, b) = super::checklist_widget::settle_lists((&was, &mine), (&was, &theirs)).unwrap();
    assert_eq!(a, b);
    assert!(a.json["doneSection"] == json!(false) && a.json["content"]["text"] == json!("a!\nb"), "{a:?}");
}

#[test]
fn a_checked_items_caret_stays_where_it_was() {
    Note_::with("{c}a\n{c}b|\n{c}c").check(1).list("{c}a|\n{x}b\n{c}c");
    Note_::with("{c}a|\n{c}b").check(0).list("{x}a\n{c}|b");
    // With everything done, there's an empty item to type in, which isn't the widget's until something is.
    let mut e = Note_::with("{c}a|");
    e.check(0).list("{x}a|");
    assert_eq!(e.list.as_ref().unwrap().content().text, Vec::<u16>::new());
    e.types("b").list("{x}a\n{c}b|");
}

#[test]
fn hidden_lines_stay_where_they_belong() {
    // A new line goes after what's done under its line; with the line's text, what's under it goes too.
    check("{c}a|\n{x}\tb\n{c}c", "⏎", "{c}a\n{x}\tb\n{c}|\n{c}c");
    check("{c}|a\n{x}\tb", "⏎", "{c}\n{c}|a\n{x}\tb");
    // Deleted, its done lines go to the one before.
    Note_::with("{c}z\n{c}a|\n{x}b\n{c}c").input(Input::DeleteLines).list("{c}z\n{x}b\n{c}|c");
    Note_::with("{c}a|\n{x}\tb\n{c}c").input(Input::DeleteLines).list("{x}b\n{c}|c");
    check("{c}a|\n{x}b\n{c}c", "⌦", "{c}a|c\n{x}b");
    // Moved, they go with it.
    Note_::with("{c}a|\n{x}\tb\n{x}x\n{c}c").input(Input::MoveLinesDown).list("{x}x\n{c}c\n{c}a|\n{x}\tb");
    Note_::with("{c}c\n{c}a|\n{x}\tb\n{x}x").input(Input::MoveLinesUp).list("{c}a|\n{x}\tb\n{c}c\n{x}x");
    Note_::with("{c}c\n{c}\ta|").input(Input::MoveLinesUp).list("{c}c\n{c}\ta|");
}

#[test]
fn indenting_follows_the_notes_rule_with_hidden_lines_too() {
    // A child one level under goes along, checked or not; a deeper one stays.
    check("{c}z\n{c}a|\n{x}\tb\n{c}\tc", "⇥", "{c}z\n{c}\ta|\n{x}\t\tb\n{c}\t\tc");
    check("{c}z\n{c}a|\n{x}\t\tb\n{c}\t\tc", "⇥", "{c}z\n{c}\ta|\n{x}\t\tb\n{c}\t\tc");
    // Out, everything does.
    check("{c}z\n{c}\ta|\n{x}\t\t\tb\n{c}\t\t\tc", "⇤", "{c}z\n{c}a|\n{x}\t\tb\n{c}\t\tc");
    // Not under a done item it doesn't show under, and the first can't be.
    check("{c}z\n{x}y\n{c}a|", "⇥", "{c}z\n{c}\ta|\n{x}y");
    check("{c}a|", "⇥", "{c}a|");
    check("{x}y\n{c}a|", "⇥", "{x}y\n{c}a|");
}

#[test]
fn a_line_that_isnt_an_item_splits_the_widget() {
    let split = |before: &str, input: Input, after: &str| { Note_::with(before).input(input).is(&format!("top\n{after}\nend")); };
    split("{c}a\n{c}|b\n{x}\tc\n{x}d\n{c}e", Input::ToggleList("checklist".into()), "│{c}a\n|b\n{x}\tc\n│{x}d\n│{c}e");
    split("{c}|a\n{c}b", Input::Backspace, "|a\n│{c}b");
    split("{c}a\n{c}|b", Input::ToggleList("checklist".into()), "│{c}a\n|b");
    split("{c}a\n{c}|b", Input::ToggleList("bullet".into()), "│{c}a\n{b}|b");
    split("{c}a\n{c}|\n{c}b", Input::Return, "│{c}a\n|\n│{c}b");
    split("{c}a\n{c}|", Input::Return, "│{c}a\n|");
    split("{c}|", Input::Backspace, "|");
    split("{c}a\n\tno|te\n{c}b", Input::Outdent, "│{c}a\nno|te\n│{c}b");
    split("{c}a\n{b}\tb|\n{c}\tc", Input::Outdent, "│{c}a\n{b}b|\n{c}\tc");
    // Each part's Done is folded as the widget's was.
    let mut e = Note_::with("{c}a\n{c}|b\n{c}c");
    e.input(Input::ToggleList("checklist".into()));
    assert_eq!(e.ed.content.lines.iter().map(|l| l.folded).collect::<Vec<_>>(), [false, true, false, true, false]);
}

#[test]
fn backspace_outdents_then_goes_to_the_line_above() {
    let delete = |before: &str, after: &str| { Note_::with(before).input(Input::Backspace).list(after); };
    delete("{c}a\n{c}|", "{c}a|");
    delete("{c}a\n{c}|b\n{c}c", "{c}a|b\n{c}c");
    delete("{c}a\n{c}\tb\n{c}|\n{c}\tc", "{c}a\n{c}\tb|\n{c}\tc");
    // What's Done between them stays, unseen.
    delete("{c}a\n{x}b\n{c}|\n{c}d", "{c}a|\n{x}b\n{c}d");
    // What's nested comes along, Done or not, and a line that gets to the top level is an item.
    delete("{c}a\n{c}\t\t|b\n{x}\t\t\tc", "{c}a\n{c}\t|b\n{x}\t\tc");
    delete("{c}a\n{c}\t|b\n{x}\t\tc", "{c}a\n{c}|b\n{x}\tc");
    delete("{c}a\n\t|note\n{c}b", "{c}a\n{c}|note\n{c}b");
    delete("{c}a\n{b}\t|note", "{c}a\n{c}|note");
    // A step at a time, and undone so.
    let mut e = Note_::with("{c}a\n{c}\tb|");
    let before = e.ed.content.clone();
    e.types("⌫").list("{c}a\n{c}\t|").types("⌫").list("{c}a\n{c}|").types("⌫").list("{c}a|");
    for _ in 0..3 { e.ed.undo(); }
    assert_eq!(e.ed.content, before);
}

#[test]
fn a_selection_across_items_takes_them_whole() {
    let list = "{c}one\n{c}t«wo\n{x}done\n{c}thr»ee\n{c}four";
    let e = Note_::with(list);
    let w = e.list.as_ref().unwrap();
    let copied = w.copy(&[e.sel], "", &|_| String::new(), &|_| None);
    assert_eq!(copied.markdown, "- [ ] two\n- [ ] three\n");
    Note_::with(list).types("⌫").list("{c}one\n{x}done\n{c}|four");
    Note_::with(list).types("X").list("{c}one\n{c}X|\n{x}done\n{c}four");
    Note_::with("{c}one\n{c}t«wo\n{c}thr»ee").types("⌫").list("{c}one|");
    Note_::with("{c}o«ne\n{c}tw»o").types("⌫").list("{c}|");
    // In one line, it's text.
    Note_::with("{c}o«n»e").types("X").list("{c}oX|e");
    let mut e = Note_::with("{c}one\n{c}t«wo\n{c}thr»ee");
    e.input(Input::ToggleFormat("bold".into()));
    assert_eq!(e.ed.checklist(4).unwrap().marks["bold"].iter().map(|s| s.length).sum::<usize>(), 9);
}

#[test]
fn checklist_lines_make_a_widget_when_thats_on() {
    Note_::plain("a\n|").types("-[").is("a\n▸￼\n".replace("▸￼", "│{c}|").as_str());
    Note_::plain("|eggs\nb").types("-[").is("│{c}|eggs\nb");
    Note_::plain("|").types("- [milk").is("│{c}milk|\n");
    Note_::plain("|").types(";checklist x").is("│{c}x|\n");
    Note_::plain("x\n\t«a\n\t\tb»\nd").input(Input::ToggleList("checklist".into())).is("x\n\t│{c}«a\n\t│{c}\tb»\nd");
    Note_::plain("{c}a|").input(Input::Return).is("{c}a\n{c}|");
    Note_::plain("|").input(Input::Paste { text: "Shop\n- [ ] eggs\n  - two\n- [x] milk\n\nend".into(), plain: false })
        .is("Shop\n│{c}eggs\n│{b}\ttwo\n│{x}milk\n\nend|");
    Note_::plain("|").input(Input::Paste { text: "- [ ] a\n- [ ] b".into(), plain: false }).is("│{c}a\n│{c}b|\n");
    Note_::plain("|").input(Input::Paste { text: "- [ ] a\n".into(), plain: true }).is("- [ ] a\n|");
    let (c, _) = note("|");
    let mut ed = Editor::new(c, Settings::default());
    ed.input(Input::Paste { text: "- [ ] a".into(), plain: false }, &[Span::new(0, 0)]);
    assert_eq!(show(&ed.content, Span::new(1, 0)), "{c}a|");
}

#[test]
fn pasting_in_a_list() {
    let paste = |before: &str, text: &str, after: &str| { Note_::with(before).input(Input::Paste { text: text.into(), plain: false }).list(after); };
    paste("{c}a|", "b\nc", "{c}ab\n{c}c|");
    paste("{c}|", "- [x] a\n- [ ] b\n\t- c\n", "{x}a\n{c}b\n{b}\tc|");
    paste("{c}|a", "- [ ] b\n- [ ] c\n", "{c}b\n{c}c\n{c}|a");
    paste("{c}|", "- [ ] a\n# Head\n> q\n```\ncode\n```\n- [ ] b", "{c}a\n\tHead\n\tq\n\tcode\n{c}b|");
    paste("{c}|", "- [ ] a\n:sum\n\n| x | y |\n| --- | --- |\n| 1 | 2 |\n- [ ] b", "{c}a\n\tx | y\n\t1 | 2\n{c}b|");
    paste("{c}a\n{c}\tb|", "c\n- [ ] d", "{c}a\n{c}\tbc\n{c}\td|");
    // A widget pasted in one is its items; elsewhere, itself.
    let from = Note_::with("{c}x\n{x}y|".replace("|", "").replacen("x\n", "x|\n", 1).as_str());
    let whole = from.ed.copy(&[Span::new(4, 1)], "", &|_| String::new(), &|_| None);
    assert_eq!(whole.markdown, "- [ ] x\n- [x] y");
    Note_::with("{c}|").input(Input::PasteNote { note: whole.note.clone() }).list("{c}x|\n{x}y");
    let (c, _) = note("|");
    let mut ed = Editor::new(c, Settings::default());
    ed.input(Input::PasteNote { note: whole.note }, &[Span::new(0, 0)]);
    assert_eq!(ed.checklists(), [0]);
}

#[test]
fn making_and_dissolving() {
    let mut e = Note_::plain("top\n\t{c}a|".replace("\t{c}", "{c}\t").as_str());
    e.input(Input::MakeChecklist).is("top\n\t│{c}a|\n");
    let list = "{c}a\n{x}\tb\n\t\tnote\n{x}c|".replace("|", "").replacen("{c}a", "{c}a|", 1);
    let mut e = Note_::with(&list);
    let was = e.ed.content.clone();
    e.list = None;
    e.input(Input::DissolveChecklist { at: 4 }).is("top\n{c}|a\n{x}\tb\n\t\tnote\n{x}c\nend");
    e.input(Input::MakeChecklist);
    assert_eq!(e.ed.content, was);
    // The whole list from one line of it, and only the lines selected otherwise.
    Note_::plain("{c}a\n\tn\n{c}|b\n\n{c}c").input(Input::MakeChecklist).is("│{c}a\n│\tn\n│{c}|b\n\n{c}c");
    Note_::plain("{c}a\n{c}«b\n{c}c»\n{c}d").input(Input::MakeChecklist).is("{c}a\n│{c}«b\n│{c}c»\n{c}d");
}

#[test]
fn a_widgets_fold_is_its_dones() {
    let mut e = Note_::with("{c}a|");
    e.ed.input(ty("x"), &[Span::new(0, 0)]);
    assert!(e.ed.content.lines[1].folded);
    e.ed.input(Input::ToggleFold { recursive: false }, &[Span::new(5, 0)]);
    assert!(!e.ed.content.lines[1].folded);
    assert!(e.ed.fold_sections().is_empty() && e.ed.foldable_lines().is_empty());
}

#[test]
fn someone_elses_change_to_the_list_goes_in_beside_ones_own() {
    let mut e = Note_::with("{c}one|\n{c}two\n{c}three");
    e.types("X");
    // They checked `two` and added to `three`.
    let mut other = Note_::with("{c}oneX|\n{x}two\n{c}three!");
    let cells = [CellCursor { row: 0, column: 0, span: e.sel }];
    let got = e.ed.receive(other.ed.content.to_note(), &[Span::new(4, 0)], Some((4, &cells)));
    assert_eq!(got.cells, cells);
    let w = e.list.as_mut().unwrap();
    assert_eq!(w.refresh(&e.ed, 4, &[e.sel]).unwrap().selection, [e.sel]);
    e.list("{c}oneX|\n{x}two\n{c}three!");
    let undone = e.ed.undo();
    e.enter(&undone);
    e.list("{c}one|\n{x}two\n{c}three!");
    e.ed.redo();
    assert_eq!(e.ed.content.to_note()["widgets"], other.input(Input::Reveal).ed.content.to_note()["widgets"]);
}

#[test]
fn a_stray_line_stays_until_its_edited() {
    let mut e = Note_::with("{c}a|\nstray\n{c}b");
    e.types("x").list("{c}ax|\nstray\n{c}b");
    e.sel = Span::new(4, 0);
    e.types("y").is("top\n│{c}ax\nsy|tray\n│{c}b\nend");
}

#[test]
fn sums_and_counts_look_in_a_list() {
    use crate::open_note::{OpenNote, WidgetInput};
    let list = Note_::with("{c}2 eggs|\n{x}3 milks\n{x}\t4 more").ed.content.objects[&4].json.clone();
    let shows = |kind: &str, options: Json, folded: bool| {
        let mut w = json!({"kind": kind, "direction": "both"});
        w[kind] = options;
        let inputs = vec![WidgetInput { location: 4, json: Json::Object(list.clone()).to_string(), done_folded: folded },
            WidgetInput { location: 6, json: w.to_string(), done_folded: false }];
        let styles = vec![crate::open_note::ParagraphStyle { location: 8, style: "checklist".into(), level: 0, numbering: None, ends_lists: false }];
        OpenNote::new("top\n\u{FFFC}\n\u{FFFC}\n10 more".into(), styles).widgets(inputs, vec![], vec![], vec![])
    };
    let value = |kind: &str, options: Json, folded: bool| shows(kind, options, folded).values[0].text.clone();
    assert_eq!(value("sum", json!({}), true), "19");
    assert_eq!(value("sum", json!({"ignoreChecklistWidgets": true}), false), "10");
    assert_eq!(value("sum", json!({"ignoreCollapsed": true}), true), "12");
    assert_eq!(value("sum", json!({"ignoreCollapsed": true}), false), "19");
    assert_eq!(value("count", json!({"mode": "lines"}), true), "5");
    assert_eq!(value("count", json!({"mode": "words", "ignoreChecklistWidgets": true}), true), "3");
    let seen: Vec<(u32, u32, u32)> = shows("sum", json!({}), true).table_highlights.iter().map(|h| (h.table, h.row, h.range.location)).collect();
    assert_eq!(seen, [(4, 0, 0), (4, 1, 0), (4, 2, 1)]);
}

#[test]
fn a_notes_text_has_its_lists_in_it() {
    let cx = crate::display::Context { stamp: Box::new(|d, _| d.to_string()), link_target: Box::new(|_| None) };
    let mut e = Note_::with("{c}Éggs|\n{x}milk");
    e.input(Input::InsertObject { list: "links".into(), json: json!({"url": "goby://note/00000000-0000-4000-8000-000000000003", "title": "Shop"}).as_object().unwrap().clone() });
    e.types(" #dairy");
    e.input(Input::Complete { name: "dairy".into() });
    let n = e.ed.content.to_note();
    let s = crate::display::summary(&n, &cx);
    assert_eq!(s.lines, ["top", "ÉggsShop #dairy", "milk", "end"]);
    assert_eq!(s.tags, ["dairy"]);
    assert!(crate::display::search_text(&n, &cx).contains("eggsshop"));
    assert_eq!(crate::links::targets("x", &n).len(), 1);
    // A note with nothing but an empty list isn't blank.
    let empty = Note_::plain("|").types(";checklist ").ed.content.to_note();
    assert!(!crate::display::summary(&empty, &cx).is_blank);
}

/// A note as an older Goby saved it: its lines written as `note`'s, a Done header `{done}`, and a copy of the item with
/// id `p` `{copy}`, that item's own line ending `{id}`.
fn old_note(lines: &str) -> crate::note::Note {
    let mut marks = Vec::new();
    let (mut text, mut ids) = (Vec::new(), Vec::new());
    let mut at = 0;
    for (k, l) in lines.split('\n').enumerate() {
        let line = l.replace("{id}", "").replace("{done}", "\u{FFFC}").replace("{copy}", "\u{FFFC}");
        let shown = ["{c}", "{x}", "{q}"].iter().fold(line.clone(), |s, m| s.replace(m, ""));
        let first = at + shown.chars().take_while(|c| *c == '\t').count();
        if l.contains("{done}") { marks.push(json!({"location": first, "kind": "done"})); }
        if l.contains("{copy}") { marks.push(json!({"location": first, "kind": "copy", "id": "1e4c5f8b", "text": "p"})); }
        if l.contains("{id}") { ids.push(k); }
        at += shown.encode_utf16().count() + 1;
        text.push(line);
    }
    let mut n = note(&format!("{}|", text.join("\n"))).0.to_note();
    n.insert("checklist".into(), json!(marks));
    n.insert("smartChecklists".into(), json!(true));
    for s in n["styles"].as_array_mut().unwrap() {
        if ids.contains(&(s["line"].as_u64().unwrap() as usize)) { s["id"] = json!("1e4c5f8b"); }
    }
    n
}

#[test]
fn old_done_sections_become_widgets() {
    let shows = |lines: &str| {
        let old = old_note(lines);
        let to = converted(&old).expect("it's converted");
        // The changes to the text are the ones that make it.
        let mut text: Vec<u16> = old["text"].as_str().unwrap().encode_utf16().collect();
        for c in &to.changes { text.splice(c.at..c.at + c.removed, c.text.iter().copied()); }
        assert_eq!(String::from_utf16(&text).unwrap(), to.note["text"].as_str().unwrap());
        assert!(converted(&to.note).is_none() && !to.note.contains_key("checklist"));
        let s = Note_ { ed: Editor::new(Content::from_note(to.note), Settings::default()), list: None, sel: Span::new(usize::MAX / 2, 0) };
        s.shown()
    };
    assert_eq!(shows("top\n{c}a\n{c}c\n{done}\n{x}b\nend"), "top\n│{c}a\n│{c}c\n│{x}b\nend");
    // What's checked under an unchecked item goes back under it, and copies go.
    assert_eq!(shows("{c}p{id}\n{c}\tr\n\t\tnote\n{done}\n{c}{copy}\n{x}\tq\n{x}s\n\nend"), "│{c}p\n│{c}\tr\n│\t\tnote\n│{x}\tq\n│{x}s\n\nend");
    // An indented one's widget is as deep; two in a note, everything checked, and one that ends it.
    assert_eq!(shows("x\n{c}\ta\n\t{done}\n{x}\tb\ny\n{done}\n{x}c\n"), "x\n\t│{c}a\n\t│{x}b\ny\n│{x}c\n");
    // One with something a widget can't hold is ordinary lines.
    assert_eq!(shows("{c}a\n{q}\tquote\n{done}\n{x}b\nend"), "{c}a\n{q}\tquote\n{x}b\nend");
    // Without a Done section, a checklist stays as it is.
    assert!(converted(&note("{c}a\n{c}b|").0.to_note()).is_none());
    // Copied by an older Goby, one pastes as a widget.
    let mut ed = Editor::new(Content::plain(""), Settings::default());
    ed.input(Input::PasteNote { note: old_note("{c}a\n{done}\n{x}b") }, &[Span::new(0, 0)]);
    let s = Note_ { ed, list: None, sel: Span::new(usize::MAX / 2, 0) };
    assert_eq!(s.shown(), "│{c}a\n│{x}b");
    assert!(!s.ed.content.to_note().contains_key("checklist"));
}

#[test]
fn images_can_be_items() {
    let image = |file: &str| json!({"file": file, "alignment": "left"}).as_object().unwrap().clone();
    let files = |e: &Note_| -> Vec<(usize, String)> {
        let json = &e.ed.content.objects.values().find(|o| o.json.get("kind") == Some(&json!("checklist"))).unwrap().json;
        json["content"].get("images").and_then(Json::as_array).into_iter().flatten().map(|i| (i["location"].as_u64().unwrap() as usize, i["file"].as_str().unwrap().into())).collect()
    };
    let text = |e: &Note_| e.ed.content.objects.values().find(|o| o.json.get("kind") == Some(&json!("checklist"))).unwrap().json["content"].clone();
    // Styled as items with the lines around it, an image is one of the widget's.
    let n = json!({"text": "a\n\u{FFFC}\nb\nend", "images": [{"location": 2, "file": "x.png", "alignment": "left"}]});
    let mut e = Note_ { ed: Editor::new(Content::from_note(crate::note::normalize(n.as_object().unwrap().clone())), auto()), list: None, sel: Span::new(0, 5) };
    e.input(Input::ToggleList("checklist".into()));
    assert_eq!(e.ed.content.objects.len(), 1);
    assert_eq!((text(&e)["text"].clone(), files(&e)), (json!("a\n\u{FFFC}\nb"), vec![(2, "x.png".into())]));
    assert_eq!(text(&e)["styles"].as_array().unwrap().len(), 3);
    // On its own too, and dissolving puts it back.
    let mut e = Note_ { ed: Editor::new(Content::from_note(crate::note::normalize(n.as_object().unwrap().clone())), auto()), list: None, sel: Span::new(2, 1) };
    e.input(Input::ToggleList("checklist".into()));
    assert_eq!((text(&e)["text"].clone(), files(&e)), (json!("\u{FFFC}"), vec![(0, "x.png".into())]));
    e.ed.input(Input::DissolveChecklist { at: 2 }, &[Span::new(2, 0)]);
    assert!(e.ed.content.objects[&2].list == "images" && e.ed.content.lines[1].is_checkbox());
    // Put in a list, it's on a line of its own, wherever the cursor is.
    let put = |list: &str| { let mut e = Note_::with(list); e.input(Input::InsertObject { list: "images".into(), json: image("y.png") }); (text(&e)["text"].as_str().unwrap().to_string(), text(&e)["styles"].as_array().unwrap().len(), e) };
    for (list, now) in [("{c}|", "\u{FFFC}"), ("{c}ab|", "ab\n\u{FFFC}"), ("{c}|ab", "\u{FFFC}\nab"), ("{c}a|b", "a\n\u{FFFC}\nb"), ("{c}a\n{c}\tb|c", "a\n\tb\n\t\u{FFFC}\n\tc")] {
        let list = if list.contains("{c}\t") { list.replace("{c}\t", "\t") } else { list.to_string() };
        let (is, _, e) = put(&list);
        assert_eq!(is, now, "{list}");
        assert_eq!(e.ed.content.objects.len(), 1, "{list}: it split");
    }
    // Typing beside it starts an item.
    let (_, _, mut e) = put("{c}|");
    e.types("z");
    assert_eq!((text(&e)["text"].clone(), text(&e)["styles"].as_array().unwrap().len()), (json!("\u{FFFC}\nz"), 2));
    assert_eq!(e.ed.content.objects.len(), 1);
    // Checked, it's in Done.
    e.op(ChecklistOp::Toggle { line: 0 });
    assert_eq!(e.done(), ["\u{FFFC}"]);
}

#[test]
fn deleting_the_line_above_goes_into_the_list() {
    for (input, sel) in [(Input::Delete, Span::new(4, 0)), (Input::Delete, Span::new(0, 5)), (Input::Backspace, Span::new(4, 1)), (Input::DeleteWordForward, Span::new(4, 0))] {
        let mut e = Note_::with("{x}a\n{c}b|");
        e.ed.input(Input::Return, &[Span::new(3, 0)]);
        let before = e.ed.content.clone();
        (e.list, e.sel) = (None, sel);
        e.input(input.clone());
        assert!(e.list.is_some() && e.sel == Span::new(0, 0), "{input:?} {sel:?}: {:?}", e.sel);
        e.ed.undo();
        assert_eq!(e.ed.content, before);
    }
}

#[test]
fn deleting_the_line_below_goes_into_the_list() {
    // (The checked last item isn't in the list that shows.)
    let mut e = Note_::with("{c}a\n{c}bc|\n{x}d");
    e.ed.input(Input::Return, &[Span::new(6, 0)]);
    let before = e.ed.content.clone();
    (e.list, e.sel) = (None, Span::new(6, 0));
    e.input(Input::Backspace);
    assert!(e.list.is_some() && e.sel == Span::new(4, 0), "{:?}", e.sel);
    assert_eq!(String::from_utf16_lossy(&e.ed.content.text), "top\n\u{FFFC}\nend");
    e.types("!").list("{c}a\n{c}bc!|\n{x}d");
    e.ed.undo();
    e.ed.undo();
    assert_eq!(e.ed.content, before);
}

#[test]
fn undoing_a_paste_in_a_list_gives_its_plain_text_first() {
    let mut e = Note_::with("{c}a|\n{x}b");
    let was = e.ed.content.to_note();
    e.input(Input::Paste { text: " **b**\n- [ ] c".into(), plain: false }).list("{c}a b\n{x}b\n{c}c|");
    assert_eq!(e.ed.undo_count(), 2);
    e.ed.undo();
    let list = e.ed.checklist(4).unwrap();
    assert_eq!(String::from_utf16_lossy(&list.text), "a **b**\nb\n- [ ] c");
    assert!(list.marks.is_empty());
    e.ed.undo();
    assert_eq!(e.ed.content.to_note()["widgets"], was["widgets"]);
}
