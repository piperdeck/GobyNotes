import Automerge
import Foundation
import SticklerRust

/// The Rust core (`core/`, specs/initiatives/rust-core.md), linked beside automerge-swift's own Rust library.
let coreChecks: [(String, () throws -> Void)] = [
    ("CoreTests.documentsCrossBetweenTheCoreAndAutomergeSwift", {
        let made = noteDocument(text: "a😀b", author: "piper")
        let doc = try Document(made)
        guard case .Object(let id, .Text) = try require(try doc.get(obj: .ROOT, key: "text")) else { return fail("no text") }
        let back = try doc.text(obj: id)
        expect(back == "a😀b")

        let swiftDoc = Document()
        let text = try swiftDoc.putObject(obj: .ROOT, key: "text", ty: .Text)
        try swiftDoc.spliceText(obj: text, start: 0, delete: 0, value: "x😀")
        let summary = try noteDocumentSummary(bytes: swiftDoc.save())
        expect(summary.text == "x😀" && summary.utf16Length == 3)
        let author = try noteDocumentSummary(bytes: made).lastMessage
        expect(author == "piper")
    }),
]
