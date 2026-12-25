//! How long working out every widget takes in a long note (run with --release --ignored --nocapture).
use goby_core::open_note::{OpenNote, WidgetInput};
use std::time::Instant;

#[test]
#[ignore]
fn widgets_in_a_long_note() {
    let block = "Heading\nsome text with a sum of 12 and 30\nbullet item 4\nx := 3\nx * 2 =\nplain line of body text here\n";
    let text = format!("\u{FFFC}\n\u{FFFC}\n\u{FFFC}\n{}", block.repeat(440));
    let n = OpenNote::new(text.clone(), vec![]);
    let widgets = || vec![
        WidgetInput { location: 0, json: r#"{"kind":"sum","direction":"down"}"#.into(), done_folded: false },
        WidgetInput { location: 2, json: r#"{"kind":"count","direction":"down"}"#.into(), done_folded: false },
        WidgetInput { location: 4, json: r#"{"kind":"math","direction":"down"}"#.into(), done_folded: false },
    ];
    for (k, w) in widgets().into_iter().enumerate() {
        let start = Instant::now();
        for _ in 0..20 { let _ = n.widgets(vec![w.clone()], vec![], vec![], vec![]); }
        println!("widget {k} alone: {:.2} ms", start.elapsed().as_secs_f64() * 1000.0 / 20.0);
    }
    let rounds = 50;
    let start = Instant::now();
    for i in 0..rounds {
        n.edit(100, 0, "a".into());
        let _ = n.widgets(widgets(), vec![], vec![], vec![]);
        let _ = i;
    }
    println!("{} characters: {:.2} ms per edit", text.encode_utf16().count(), start.elapsed().as_secs_f64() * 1000.0 / rounds as f64);
}

#[test]
#[ignore]
fn widgets_in_a_long_note_of_prose() {
    let prose = "The meeting went well and we agreed on the plan for the next few weeks of work.\nSomeone will write it up.\n";
    let text = format!("\u{FFFC}\n\u{FFFC}\n\u{FFFC}\n{}rent 1,200\nfood 300\n", prose.repeat(420));
    let n = OpenNote::new(text.clone(), vec![]);
    let widgets = || vec![
        WidgetInput { location: 0, json: r#"{"kind":"sum","direction":"down"}"#.into(), done_folded: false },
        WidgetInput { location: 2, json: r#"{"kind":"count","direction":"down"}"#.into(), done_folded: false },
        WidgetInput { location: 4, json: r#"{"kind":"math","direction":"down"}"#.into(), done_folded: false },
    ];
    let rounds = 50;
    let start = Instant::now();
    for _ in 0..rounds {
        n.edit(100, 0, "a".into());
        let _ = n.widgets(widgets(), vec![], vec![], vec![]);
    }
    println!("prose, {} characters: {:.2} ms per edit", text.encode_utf16().count(), start.elapsed().as_secs_f64() * 1000.0 / rounds as f64);
}

#[test]
#[ignore]
fn a_table_of_contents_in_a_long_note() {
    use goby_core::open_note::{ObjectText, ParagraphStyle};
    let block = "Heading \u{FFFC}\nsome text with a sum of 12 and 30\nbullet item 4\nplain line of body text here\n";
    let text = format!("\u{FFFC}\n{}", block.repeat(500));
    let mut styles = Vec::new();
    let mut objects = Vec::new();
    let mut at = 2u32;
    for line in block.repeat(500).lines() {
        if line.starts_with("Heading") {
            styles.push(ParagraphStyle { location: at, style: "heading".into(), level: 2, done: false, numbering: None, ends_lists: false });
            objects.push(ObjectText { location: at + 8, text: "#tag".into() });
        }
        at += line.encode_utf16().count() as u32 + 1;
    }
    let n = OpenNote::new(text.clone(), styles);
    let toc = || vec![WidgetInput { location: 0, json: r#"{"kind":"toc"}"#.into(), done_folded: false }];
    let rounds = 50;
    let start = Instant::now();
    for _ in 0..rounds {
        n.edit(100, 0, "a".into());
        let r = n.widgets(toc(), vec![], vec![], objects.clone());
        assert_eq!(r.headings.len(), 500);
    }
    println!("toc, {} characters, 500 headings: {:.2} ms per edit", text.encode_utf16().count(), start.elapsed().as_secs_f64() * 1000.0 / rounds as f64);
}
