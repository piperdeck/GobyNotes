//! Others' cursors placed in the note as this device has it (format/SyncFormat.md, "`/api/live`").

use automerge::transaction::Transactable;
use automerge::{AutoCommit, ObjType, ROOT, ReadDoc};
use stickler_core::sync;

#[test]
fn cursors_move_between_versions() {
    let mut doc = AutoCommit::new();
    let text = doc.put_object(ROOT, "text", ObjType::Text).unwrap();
    doc.splice_text(&text, 0, 0, "hello world").unwrap();
    let v1 = doc.get_heads();
    // The other device typed "big " before "world", with its caret after it (offset 10), and this device has that.
    doc.splice_text(&text, 6, 0, "big ").unwrap();
    let v2 = doc.get_heads();
    let d = doc.document();
    assert_eq!(sync::place(d, &v2, &v2, &[10, 0, 15]), Some(vec![10, 0, 15]));
    // This device's copy is still at v1, without the characters the carets follow: none until it has them.
    assert_eq!(sync::place(d, &v2, &v1, &[10]), None);
    // Measured at v1, placed at v2: carets after the insertion move along.
    assert_eq!(sync::place(d, &v1, &v2, &[8, 6, 2]), Some(vec![12, 6, 2]));
    // The character a caret followed was deleted here: it goes after the one before.
    doc.splice_text(&text, 7, 2, "").unwrap(); // "hello b world"
    let v3 = doc.get_heads();
    assert_eq!(sync::place(doc.document(), &v2, &v3, &[9]), Some(vec![7]));
    let d = doc.document();
    // A version this device doesn't have yet: none.
    let mut other = AutoCommit::new();
    other.put(ROOT, "x", 1).unwrap();
    assert_eq!(sync::place(d, &other.get_heads(), &v2, &[1]), None);
}
