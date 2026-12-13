import AppKit
@testable import SticklerCore
@testable import SticklerKit

/// `#tags`: what counts as one, how they're shown, offered, searched and copied.
@MainActor
struct TagTests {
    /// The names of the tag objects in an editor, in order.
    private func tagNames(_ e: Editor) -> [String] {
        NoteDocument.tagAttachments(in: e.view.textStorage!).map(\.1.name)
    }

    func findsTagsButNotHeadingsOrCode() {
        expect(TagParser.tags(in: MarkedText("#work and #home-life, (#x1) #work")) == ["work", "home-life", "x1"])
        // A heading has a space after its marks; an address or a word with # inside isn't a tag.
        expect(TagParser.tags(in: MarkedText("# Heading\n## Sub\nC#sharp a.com/#top")) == [])
        // Numbers alone aren't tags; a dash can go anywhere in one, the end included.
        expect(TagParser.tags(in: MarkedText("issue #42 and #2024plan #todo- #-x")) == ["2024plan", "todo-", "-x"])
        // Nothing in code is a tag.
        expect(TagParser.tags(in: MarkedText("`#notag` #yes\n```\n#code\n```\n• #listed")) == ["yes", "listed"])
        // A heading can hold tags.
        expect(TagParser.tags(in: MarkedText("# Plans #trip")) == ["trip"])
        expect(Note(taggedVersion1: Note(text: "a #Trip\nb")).tags == ["Trip"])
    }

    /// Only choosing from the list makes a tag: a `#word` finished with a space, punctuation or Return-less typing
    /// stays text.
    func typedTagsStayTextUnlessChosen() {
        let e = Editor()
        e.view.otherNotesTags = { [["work"]] }
        e.type("a #tag ")
        expect(e.text == "a #tag " && tagNames(e).isEmpty)
        e.type("#x. ")
        expect(tagNames(e).isEmpty)
        // Return takes the focused row: here, making a new tag.
        e.type("#ga")
        expect(e.view.tagCompletion?.offersCreate == true && e.view.tagCompletion?.selected == 0)
        e.returnKey()
        expect(tagNames(e) == ["ga"])
        expect(e.view.plainText == "a #tag #x. #ga")
        // Not in code, and not a heading or a number.
        e.type(" `#code` #42")
        expect(e.view.tagCompletion == nil)
    }

    /// A dash typed in a tag doesn't end it: the name goes on past it, and a dash at the end is part of the tag.
    func dashesDontEndATypedTag() {
        let e = Editor()
        e.type("#to-")
        expect(e.view.tagCompletion?.query == "to-")
        e.type("-do-list")
        e.returnKey()
        expect(tagNames(e) == ["to--do-list"])
        e.type(" #later-")
        e.returnKey()
        expect(tagNames(e) == ["to--do-list", "later-"])
        expect(e.view.plainText == "#to--do-list #later-")
    }

    /// A tag never makes its line taller, in body text or a heading.
    func tagsKeepTheirLineHeight() {
        let e = Editor()
        e.view.setContent(NoteDocument.attributedString(Note(taggedVersion1: Note(text: "plain\nwith #tag here\n# Head\n# Head #tag\nend"))))
        let lm = e.view.layoutManager!
        lm.ensureLayout(for: e.view.textContainer!)
        let ns = e.text as NSString
        func height(_ needle: String) -> CGFloat {
            lm.lineFragmentRect(forGlyphAt: lm.glyphIndexForCharacter(at: ns.range(of: needle).location), effectiveRange: nil).height
        }
        expect(tagNames(e) == ["tag", "tag"])
        expect(height("with") == height("plain"))
        expect(height("# Head \u{FFFC}") == height("# Head\n"))
    }

    /// Undo after choosing a tag goes back to typing it, as text.
    func undoingATagLeavesItsText() {
        let e = Editor()
        e.type("a #tag")
        e.returnKey()
        expect(tagNames(e) == ["tag"])
        e.undo.undo()
        expect(e.text == "a #tag" && tagNames(e).isEmpty)
        RunLoop.main.run(until: Date().addingTimeInterval(0.05))
        expect(tagNames(e).isEmpty)
    }

    /// Moving the caret away from a `#word` being typed leaves it as text.
    func movingAwayLeavesText() {
        let e = Editor()
        e.type("one\ntwo #tag")
        e.select(1)
        RunLoop.main.run(until: Date().addingTimeInterval(0.05))
        expect(tagNames(e).isEmpty && e.view.plainText == "one\ntwo #tag")
        expect(e.caret == 1)
    }

    /// A `#` typed in front of a word is text: no list of tags, and no tag later. Typed at a line's start, `#`s and a
    /// space make the line a heading, and undo puts them back as text.
    func hashBeforeAWordIsTextOrHeadingMarks() {
        let e = Editor()
        e.view.otherNotesTags = { [["work"]] }
        e.view.setContent(NoteDocument.attributedString(Note(text: "Hello world")))
        e.select(6)
        e.type("#")
        expect(e.view.tagCompletion == nil)
        e.select(0)
        e.type("##")
        expect(e.view.tagCompletion == nil)
        e.type(" ")
        var saved = e.view.savedContent
        expect(saved.text == "Hello #world" && saved.styles.map(\.style) == ["heading"] && saved.styles.first?.level == 2)
        expect(tagNames(e).isEmpty)
        e.undo.undo()
        saved = e.view.savedContent
        expect(saved.text == "## Hello #world" && saved.styles.isEmpty)
        RunLoop.main.run(until: Date().addingTimeInterval(0.05))
        expect(tagNames(e).isEmpty)
    }

    /// A tag is one character: it's deleted whole, and can't be bold or italic.
    func tagsAreWhole() {
        let e = Editor()
        e.type("x #tag")
        e.returnKey()
        e.backspace()
        expect(e.text == "x " && tagNames(e).isEmpty)
        e.type("#tag")
        e.returnKey()
        e.type(" more")
        e.select(0, (e.text as NSString).length)
        e.event { e.view.toggleBold(nil) }
        expect(e.view.plainText == "x #tag more")
        expect(e.view.boldSpans == [Span(0, 2), Span(3, 5)])
    }

    /// A note saved before tags were objects has its `#tags` read as tags (not in code), every location moving to
    /// match. Saved, they're tag objects, and `#word` text stays text.
    func tagsLoadAndSaveAsObjects() throws {
        let mark = "\u{FFFC}"
        let text = "#trip ideas \(mark)\n```\n#code\n```\nmore #x"
        let note = Note(taggedVersion1: Note(text: text, bold: [Span(0, 5), Span(6, 5)],
                        links: [NoteLink(location: 12, url: "https://example.com", title: "Example")]))
        let e = Editor()
        e.view.setContent(NoteDocument.attributedString(note))
        expect(tagNames(e) == ["trip", "x"])
        expect(e.view.plainText == text)
        // The tag drops the bold it had as text.
        expect(e.view.boldSpans == [Span(2, 5)])
        expect(e.view.links.map(\.location) == [8])
        let saved = e.view.savedContent
        expect(saved.tagObjects.map(\.name) == ["trip", "x"])
        expect(saved.tagObjects.allSatisfy { (saved.text as NSString).character(at: $0.location) == 0xFFFC })

        // Through a file: `#word` text stays text once tags are objects; without `tags`, it's read as tags.
        var plain = Note(text: "see #notatag")
        plain.tagObjects = []
        let data = try NoteStore.encoder.encode(plain)
        expect(String(decoding: data, as: UTF8.self).contains("\"tags\" : ["))
        let reread = try NoteStore.decoder.decode(Note.self, from: data)
        expect(reread.tags.isEmpty && reread.text == "see #notatag")
        var json = try JSONSerialization.jsonObject(with: data) as! [String: Any]
        json["tags"] = nil
        let old = try NoteStore.decoder.decode(Note.self, from: JSONSerialization.data(withJSONObject: json))
        expect(old.tags == ["notatag"] && old.text == "see \u{FFFC}")
    }

    /// Pasted `#words` stay text; tags copied from a note and pasted into one stay tags.
    func pastedHashWordsStayText() {
        let e = Editor()
        let pb = NSPasteboard(name: NSPasteboard.Name("stickler-test-\(UUID().uuidString)"))
        defer { pb.releaseGlobally() }
        pb.declareTypes([.string], owner: nil)
        pb.setString("see #home and `#code`", forType: .string)
        var pasted = false
        e.event { pasted = e.view.readSelection(from: pb, type: .string) }
        expect(pasted)
        expect(tagNames(e).isEmpty)
        expect(e.view.plainText == "see #home and `#code`")

        let f = Editor()
        f.view.setContent(NoteDocument.attributedString(Note(taggedVersion1: Note(text: "a #home b"))))
        f.select(0, (f.text as NSString).length)
        pb.declareTypes([NoteDocument.noteFragmentType], owner: nil)
        expect(f.view.writeSelection(to: pb, type: NoteDocument.noteFragmentType))
        let g = Editor()
        g.event { pasted = g.view.readSelection(from: pb, type: NoteDocument.noteFragmentType) }
        expect(pasted && tagNames(g) == ["home"])
    }

    func countsTagsAcrossNotes() {
        let counts = TagCount.counting([["Work", "home"], ["work"], ["zoo", "home"], ["alpha"]])
        expect(counts == [TagCount(name: "home", count: 2), TagCount(name: "Work", count: 2),
                          TagCount(name: "alpha", count: 1), TagCount(name: "zoo", count: 1)])
    }

    func typingATagOffersKnownTags() {
        let e = Editor()
        e.view.otherNotesTags = { [["work", "weekend"], ["work"], ["home"]] }
        e.type("Plan #w")
        expect(e.view.tagCompletion?.matches.map(\.name) == ["work", "weekend"])
        // Making a new tag comes first; the first tag there is has the focus.
        let rows = e.view.completionMenuContent?.rows ?? []
        expect(rows.first?.title == "Create \u{201C}w\u{201D}" && rows.dropFirst().first == CompletionMenu.Row(title: "#work", detail: "2 notes"))
        expect(e.view.completionMenuContent?.selected == 1)
        e.type("e")
        expect(e.view.tagCompletion?.matches.map(\.name) == ["weekend"])
        e.returnKey()
        expect(e.view.plainText == "Plan #weekend" && tagNames(e) == ["weekend"])
        expect(e.view.tagCompletion == nil)
        // A tag typed out in full is offered as it is, with nothing to make.
        e.type(" #home")
        expect(e.view.tagCompletion?.matches.map(\.name) == ["home"] && e.view.tagCompletion?.offersCreate == false)
    }

    /// Up from the first tag focuses making a new one; with nothing matching, that has the focus anyway.
    func makingANewTagFromTheList() {
        let e = Editor()
        e.view.otherNotesTags = { [["work"]] }
        e.type("#w")
        e.press(#selector(NSResponder.moveUp(_:)))
        expect(e.view.tagCompletion?.selected == 0)
        e.type("o")
        // It keeps the focus while typing goes on.
        expect(e.view.tagCompletion?.selected == 0)
        e.returnKey()
        expect(tagNames(e) == ["wo"])
        e.type(" #zz")
        expect(e.view.tagCompletion?.matches.isEmpty == true && e.view.tagCompletion?.selected == 0)
        e.press(#selector(NSResponder.insertTab(_:)))
        expect(tagNames(e) == ["wo", "zz"])
    }

    /// A `#` typed straight after a tag offers tags too, and the one chosen sits right next to it.
    func hashAfterATagOffersTags() {
        let e = Editor()
        e.view.otherNotesTags = { [["work", "weekend"], ["work"]] }
        e.type("a #home")
        e.returnKey()
        expect(tagNames(e) == ["home"])
        e.type("#w")
        expect(e.view.tagCompletion?.matches.map(\.name) == ["work", "weekend"])
        e.returnKey()
        expect(tagNames(e) == ["home", "work"])
        expect(e.view.plainText == "a #home#work")
    }

    /// Tags sit right next to each other: a run of them, read from an old note, is each one.
    func tagsBackToBack() {
        expect(TagParser.tags(in: MarkedText("#one#two#three")) == ["one", "two", "three"])
        expect(TagParser.tags(in: MarkedText("a#b #1#two")) == [])
        let f = Editor()
        f.view.setContent(NoteDocument.attributedString(Note(taggedVersion1: Note(text: "#a#b end"))))
        expect(tagNames(f) == ["a", "b"])
    }

    /// Adding a tag puts it after the tags on the first line, or on a new first line.
    func addingATagGoesOnTheFirstLine() {
        let e = Editor()
        e.view.setContent(NoteDocument.attributedString(Note(taggedVersion1: Note(text: "Title #a#b\nbody"))))
        expect(e.view.addTag("new"))
        expect(e.view.plainText == "Title #a#b#new\nbody")
        expect(!e.view.addTag("NEW"))  // it has it already
        let f = Editor()
        f.view.setContent(NoteDocument.attributedString(Note(taggedVersion1: Note(text: "# Heading\n**body** #later", bold: [Span(12, 4)]))))
        expect(f.view.addTag("new"))
        expect(f.view.plainText == "#new\n# Heading\n**body** #later")
        // Formatting further on moves along with the text.
        expect(f.view.boldSpans == [Span(14, 4)])
    }

    /// Renaming or deleting a tag changes it everywhere it's used, tidying up after itself.
    func renamingAndDeletingTags() {
        let e = Editor()
        e.view.setContent(NoteDocument.attributedString(Note(taggedVersion1: Note(text: "#old\nsome #old text #Old\nend #keep #old"))))
        expect(e.view.renameTag("old", to: "fresh"))
        expect(e.view.plainText == "#fresh\nsome #fresh text #fresh\nend #keep #fresh")
        expect(e.view.removeTag("fresh"))
        expect(e.view.plainText == "some text\nend #keep")
        expect(!e.view.removeTag("nothere"))
        // Renaming to a tag the note has already just drops the old one.
        let f = Editor()
        f.view.setContent(NoteDocument.attributedString(Note(taggedVersion1: Note(text: "#a#b"))))
        expect(f.view.renameTag("a", to: "b"))
        expect(f.view.plainText == "#b")
    }

    /// From All Notes: a tag is added to closed notes, renamed or deleted in every note, and
    /// notes change color, open or not.
    func allNotesTagAndColorActions() {
        let app = AppTests()
        defer { app.cleanUp() }
        let notes = app.makeNotes()
        notes.store.load()
        let closed = Note(taggedVersion1: Note(text: "Shopping\n• eggs #food", isOpen: false))
        let archived = Note(taggedVersion1: Note(text: "#food#old\nsoup", archivedAt: Date()))
        notes.store.save(closed)
        notes.store.save(archived)
        let open = notes.newNote()
        app.type("Open one", into: open.textView)
        expect(notes.addTag("todo", to: [closed.id, open.note.id]) == [closed.id, open.note.id])
        expect(app.savedNote(closed.id)?.version1.textWithTags == "#todo\nShopping\n• eggs #food")
        expect(app.savedNote(open.note.id)?.version1.textWithTags == "#todo\nOpen one")
        // The title skips a line of nothing but tags.
        expect(app.savedNote(closed.id)?.title == "Shopping")
        notes.renameTag("food", to: "groceries")
        expect(app.savedNote(closed.id)?.version1.textWithTags == "#todo\nShopping\n• eggs #groceries")
        expect(app.savedNote(archived.id)?.version1.textWithTags == "#groceries#old\nsoup")
        notes.deleteTag("todo")
        expect(app.savedNote(closed.id)?.version1.textWithTags == "Shopping\n• eggs #groceries")
        expect(app.savedNote(open.note.id)?.version1.textWithTags == "Open one")
        notes.setColor([closed.id, open.note.id], .mint)
        expect(app.savedNote(closed.id)?.color == .mint && app.savedNote(open.note.id)?.color == .mint)
        expect(AllNotesWindowController.tagName("#Good-one") == "Good-one")
        expect(AllNotesWindowController.tagName("two words") == nil && AllNotesWindowController.tagName("#42") == nil)
    }

    /// A tag's color is kept by name, ignoring case, and follows the tag when it's renamed.
    func tagColorsFollowTheirTag() {
        let keep = TagColors.all
        defer { for (k, _) in TagColors.all { TagColors.set(nil, for: k) }; for (k, v) in keep { TagColors.set(v, for: k) } }
        TagColors.set(.green, for: "Garden")
        expect(TagColors.color(for: "garden") == .green)
        TagColors.rename("garden", to: "yard")
        expect(TagColors.color(for: "garden") == nil && TagColors.color(for: "YARD") == .green)
        let menu = TagColors.menu(for: "yard")
        func raw(_ item: NSMenuItem) -> String? { (item.representedObject as? [String])?.last }
        expect(menu.items.first { $0.state == .on }.flatMap(raw) == "green")
        TagColorPicker.shared.pick(menu.items.first { raw($0) == "" }!)
        expect(TagColors.color(for: "yard") == nil)
    }

    func tagsInThisNoteAreOfferedToo() {
        let e = Editor()
        e.type("#garden")
        e.returnKey()
        e.returnKey()
        e.type("next #g")
        expect(e.view.tagCompletion?.matches.map(\.name) == ["garden"])
        expect(e.view.tagCompletion?.matches.first?.count == 1)
    }

    func noTagListInCodeHeadingsOrMidWord() {
        let e = Editor()
        e.view.otherNotesTags = { [["work"]] }
        e.type("`#w")
        expect(e.view.tagCompletion == nil)
        let f = Editor()
        f.view.otherNotesTags = { [["work"]] }
        f.type("C#w")
        expect(f.view.tagCompletion == nil)
        f.type("\n# ")
        expect(f.view.tagCompletion == nil)
        expect(f.view.completionMenuContent == nil)
    }

    func escapePutsTheTagListAway() {
        let e = Editor()
        e.view.otherNotesTags = { [["work", "weekend"]] }
        e.type("#w")
        expect(e.view.tagCompletion != nil)
        e.press(#selector(NSResponder.cancelOperation(_:)))
        expect(e.view.tagCompletion == nil)
        // Typing more of the tag brings it back; a space leaves what's typed as text.
        e.type("o")
        expect(e.view.tagCompletion != nil)
        e.type(" ")
        expect(e.view.tagCompletion == nil && tagNames(e).isEmpty && e.view.plainText == "#wo ")
        e.type("#w")
        expect(e.view.tagCompletion != nil)
        // Moving the caret back into a tag doesn't open the list.
        e.press(#selector(NSResponder.cancelOperation(_:)))
        e.select(2)
        expect(e.view.tagCompletion == nil)
    }

    func archiveSearchFiltersByTag() {
        let note = Note(taggedVersion1: Note(text: "Trip #travel-plans\n`#code`"))
        expect(note.matches(["#travel"]))
        expect(note.matches(["#TRAVEL-plans", "trip"]))
        expect(!note.matches(["#plans"]))
        expect(!note.matches(["#code"]))
        // `#word` text isn't a tag.
        expect(!Note(text: "#plain").matches(["#plain"]) && Note(text: "#plain").matches(["plain"]))
        // A bare # is just text.
        expect(note.matches(["#"]))
    }

    func tagsCopyAndExportAsPlainText() {
        let text = "#trip ideas\n• pack #gear"
        let note = Note(taggedVersion1: Note(text: text))
        expect(NoteDocument.markdown(for: note) == "#trip ideas\n- pack #gear\n")
        let e = Editor()
        e.view.setContent(NoteDocument.attributedString(note))
        e.select(0, e.text.utf16.count)
        let pb = NSPasteboard(name: NSPasteboard.Name("stickler-test-\(UUID().uuidString)"))
        defer { pb.releaseGlobally() }
        pb.declareTypes([.string], owner: nil)
        expect(e.view.writeSelection(to: pb, type: .string))
        expect(pb.string(forType: .string) == "#trip ideas\n- pack #gear")
    }

    func bareHashOffersEveryTag() {
        let e = Editor()
        e.view.otherNotesTags = { [["work", "weekend"], ["work"], ["home"]] }
        e.type("Plan #")
        expect(e.view.tagCompletion?.matches.map(\.name) == ["work", "home", "weekend"])
        e.type("h")
        expect(e.view.tagCompletion?.matches.map(\.name) == ["home"])
        // A heading's `# `, a second `#`, or a `#` mid-word close it or never open it.
        let f = Editor()
        f.view.otherNotesTags = { [["work"]] }
        f.type("#")
        expect(f.view.tagCompletion != nil)
        f.type("#")
        expect(f.view.tagCompletion == nil)
        f.type(" ")
        expect(f.view.tagCompletion == nil)
        f.type("\nC#")
        expect(f.view.tagCompletion == nil)
    }

    func storeListsTagsOfOtherNotes() {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("stickler-tags-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: dir) }
        let store = NoteStore(directory: dir)
        let a = Note(taggedVersion1: Note(text: "#one #two")), b = Note(taggedVersion1: Note(text: "#two"))
        var c = Note(taggedVersion1: Note(text: "#three"))
        c.archivedAt = Date()
        store.save(a)
        store.save(b)
        store.save(c)
        expect(Set(store.tagLists(excluding: a.id).flatMap { $0 }) == ["two", "three"])
        expect(store.tagLists(archivedOnly: true) == [["three"]])
    }
}

@MainActor
let tagChecks: [(String, () throws -> Void)] = [
    ("TagTests.findsTagsButNotHeadingsOrCode", { TagTests().findsTagsButNotHeadingsOrCode() }),
    ("TagTests.typedTagsStayTextUnlessChosen", { TagTests().typedTagsStayTextUnlessChosen() }),
    ("TagTests.dashesDontEndATypedTag", { TagTests().dashesDontEndATypedTag() }),
    ("TagTests.tagsKeepTheirLineHeight", { TagTests().tagsKeepTheirLineHeight() }),
    ("TagTests.undoingATagLeavesItsText", { TagTests().undoingATagLeavesItsText() }),
    ("TagTests.movingAwayLeavesText", { TagTests().movingAwayLeavesText() }),
    ("TagTests.hashBeforeAWordIsTextOrHeadingMarks", { TagTests().hashBeforeAWordIsTextOrHeadingMarks() }),
    ("TagTests.tagsAreWhole", { TagTests().tagsAreWhole() }),
    ("TagTests.tagsLoadAndSaveAsObjects", { try TagTests().tagsLoadAndSaveAsObjects() }),
    ("TagTests.pastedHashWordsStayText", { TagTests().pastedHashWordsStayText() }),
    ("TagTests.countsTagsAcrossNotes", { TagTests().countsTagsAcrossNotes() }),
    ("TagTests.typingATagOffersKnownTags", { TagTests().typingATagOffersKnownTags() }),
    ("TagTests.makingANewTagFromTheList", { TagTests().makingANewTagFromTheList() }),
    ("TagTests.tagsInThisNoteAreOfferedToo", { TagTests().tagsInThisNoteAreOfferedToo() }),
    ("TagTests.hashAfterATagOffersTags", { TagTests().hashAfterATagOffersTags() }),
    ("TagTests.noTagListInCodeHeadingsOrMidWord", { TagTests().noTagListInCodeHeadingsOrMidWord() }),
    ("TagTests.escapePutsTheTagListAway", { TagTests().escapePutsTheTagListAway() }),
    ("TagTests.archiveSearchFiltersByTag", { TagTests().archiveSearchFiltersByTag() }),
    ("TagTests.tagsCopyAndExportAsPlainText", { TagTests().tagsCopyAndExportAsPlainText() }),
    ("TagTests.storeListsTagsOfOtherNotes", { TagTests().storeListsTagsOfOtherNotes() }),
    ("TagTests.bareHashOffersEveryTag", { TagTests().bareHashOffersEveryTag() }),
    ("TagTests.tagsBackToBack", { TagTests().tagsBackToBack() }),
    ("TagTests.addingATagGoesOnTheFirstLine", { TagTests().addingATagGoesOnTheFirstLine() }),
    ("TagTests.renamingAndDeletingTags", { TagTests().renamingAndDeletingTags() }),
    ("TagTests.allNotesTagAndColorActions", { TagTests().allNotesTagAndColorActions() }),
    ("TagTests.tagColorsFollowTheirTag", { TagTests().tagColorsFollowTheirTag() }),
]
