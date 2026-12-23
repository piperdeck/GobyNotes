//! Notes to try All Notes with.
use serde_json::{Value as Json, json};

/// The trial's note, then `n` more: the first dozen written by hand, the rest made up from them.
pub fn notes(n: usize) -> Vec<String> {
    const HAND: [(&str, &str, &str, bool); 12] = [
        ("Groceries", "Oat milk\nLemons\nCoriander\nA kettle, if there's one that whistles", "yellow", true),
        ("", "Ring the dentist about Thursday, and ask whether the 9:40 is still free.", "coral", false),
        ("Garden", "Move the rosemary before the frost\nTomatoes: Sungold again, not Gardener's Delight\nOrder bulbs", "mint", true),
        ("Letter to Ama", "Thank you for the books. I read the short one on the train and missed my stop.", "blossom", false),
        ("", "“The best way out is always through.”", "chalk", false),
        ("Kitchen measurements", "Window: 118 by 94 cm\nWorktop: 240 by 62 cm\nGap beside the fridge: 31 cm", "fog", false),
        ("Trip to Kyoto", "京都 in April\nBook the ryokan by 12 January\nNishiki Market in the morning 🍡", "peach", true),
        ("Ideas", "A shelf that folds flat\nPostcards made from old maps", "dusk", false),
        ("Band practice", "Tuesday 7 pm\nBring the long lead and the other strings", "storm", false),
        ("", "Wi-Fi at the cabin is on the fridge.", "clay", false),
        ("Bread", "500 g flour\n350 g water\n10 g salt\n100 g starter\nFold four times, half an hour apart", "sage", false),
        ("Reading list", "The Summer Book\nPiranesi\nInvisible Cities", "yellow", false),
    ];
    const TAGS: [&str; 6] = ["home", "garden", "travel", "recipes", "work", "someday"];
    let made = (0..n).map(|k| {
        let (title, body, color, starred) = HAND[k % HAND.len()];
        let title = if k < HAND.len() || title.is_empty() { title.into() } else { format!("{title} {}", k / HAND.len() + 1) };
        let mut text = if title.is_empty() { String::new() } else { format!("{title}\n") };
        let mut tags = vec![];
        for tag in TAGS.iter().enumerate().filter(|(t, _)| (k * 7 + t * 3) % 5 == 0).map(|(_, tag)| tag) {
            tags.push(json!({ "location": text.encode_utf16().count(), "name": tag }));
            text.push_str("\u{FFFC} ");
        }
        if !tags.is_empty() { text.push('\n'); }
        let first = text.lines().count();
        text.push_str(body);
        let mut styles: Vec<Json> = if title.is_empty() { vec![] } else { vec![json!({ "line": 0, "style": "heading", "level": 1 })] };
        if body.contains('\n') { styles.extend((first..first + body.lines().count()).map(|line| json!({ "line": line, "style": (if k % 3 == 0 { "checklist" } else { "bullet" }) }))); }
        let day = format!("2026-{:02}-{:02}T{:02}:{:02}:00Z", 11 - k / 28 % 11, 28 - k % 28, k * 5 % 24, k * 7 % 60);
        let mut note = json!({ "id": format!("00000000-0000-4000-8000-{:012}", k + 1), "formatVersion": 2, "text": text, "color": color, "tags": tags, "styles": styles, "createdAt": day, "modifiedAt": day });
        if starred && k < HAND.len() { note["starred"] = true.into(); }
        if k % 9 == 8 { note["archivedAt"] = day.clone().into(); }
        if k % 10 == 9 { note["trashedAt"] = crate::draw::now().into(); }
        note.to_string()
    });
    [include_str!("../../windows/trial/note.json").to_string()].into_iter().chain(made).collect()
}
