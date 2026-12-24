import AppKit
import UniformTypeIdentifiers
import GobyCore
import GobyRust

/// The note editor. Plain text plus bold/italic, with Markdown-ish list shortcuts:
/// "* " or "- " starts a bullet, "-[" starts a checklist item, "1. " or "a) " a numbered list,
/// Tab/Shift-Tab indent and outdent.
/// Brackets, quotes and backticks close themselves, and wrap the selection when there is one.
public final class NoteTextView: NSTextView, NSTextStorageDelegate {
    /// The text system is built by hand (TextKit 1), so the storage must be owned here.
    let ownedStorage: NSTextStorage
    /// The note as the Rust core keeps it while it's open, every edit mirrored to it (`NoteTextView+Core`).
    let coreNote = OpenNote(text: "", styles: [])
    /// While the storage reports an edit, from its delegate to its layout manager (`NoteLayoutManager.processEditing`):
    /// the core has it already, though the storage still says it's pending.
    var isReportingEdit = false
    /// The last line's style after the last edit (`settleLineStyles`).
    var lastLine = NSTextStorage.LastLine()
    var isRestyling = false
    private var isReplacingContent = false
    /// Settings for an editor until `updateCoreSettings` gives it the app's.
    static let blankSettings = EditSettings(autoPairs: [], smartQuotes: nil, tabTypesTab: false, numberedFormats: [], widgetChar: "",
                                            widgetAliases: [], smartChecklists: false)
    /// The note's editor, which is the core's, and its undo history (`NoteTextView+Editor`). A note window's is the
    /// library's (`bind`), so each edit goes into the note's documents as it's made; others' (cells, checks) are their own.
    private(set) var core = try! NoteEditor(file: "{\"id\":\"00000000-0000-0000-0000-000000000000\",\"formatVersion\":2,\"text\":\"\"}",
                                            settings: NoteTextView.blankSettings)
    /// The editor is the library's note's.
    private(set) var isBound = false

    /// Edits go into the library's note through `editor` (`NoteLibrary.open`): call before `setContent`.
    func bind(to editor: NoteEditor) {
        core = editor
        isBound = true
    }
    private lazy var ownUndo = NoteUndoManager(self)
    var noteUndo: NoteUndoManager { host?.noteUndo ?? ownUndo }
    /// (None while AppKit is asked about an edit: it would register its own undo of it, whatever `allowsUndo` is.)
    public override var undoManager: UndoManager? { isAskingAppKit ? nil : host?.undoManager ?? ownUndo }
    /// The note this is a checklist widget's items in, when it is: undo is the note's, and so is what surrounds the text.
    weak var host: NoteTextView?
    /// The checklist widget this is the list of.
    weak var checklist: ChecklistView?
    /// The checklist widget this shows what's Done of.
    weak var doneOf: ChecklistView?
    /// Each checklist widget's view, by its block, and whether the text has any (`positionChecklists`).
    var checklistViews: [ObjectIdentifier: ChecklistView] = [:]
    /// What those views' lists were last told to go by (`ChecklistView.settings`).
    var checklistSettings: [AnyHashable] = []
    var hasChecklists = false
    var isAskingAppKit = false
    /// The settings the core was last given.
    var sentSettings: EditSettings?
    /// The core's changes are being made to the text, and then what follows from them is worked out.
    var isApplyingCore = false
    var isFromCore = false
    /// A change from elsewhere is going into the text (`receive`): nothing was edited here.
    var isReceiving = false
    var isLoadingCore = false
    /// An edit of the view's own that the core hasn't been given yet, and the cursors before it.
    var nativeEdit: NativeEdit?
    /// Lines whose data changed while one was on its way.
    var linesToRecord: [Int] = []
    var selectionBeforeEdit: [TextSpan]?
    /// While an input method composes: where its text will go, and what's there.
    var composing: (range: NSRange, text: NSAttributedString, length: Int)?
    var isEndingComposing = false
    /// How the next change to a table counts for undo (`recordTable`).
    var tableStep: (how: RecordedEdit, name: String)?
    /// Whether typing an opening bracket, quote or backtick also inserts its closer.
    public var autoPairsEnabled = true
    /// The straight characters whose pairs close themselves, while `autoPairsEnabled` is on
    /// (curly quotes go by the straight ones they're typed with).
    public var autoPairOpeners: Set<unichar> = Set(Settings.AutoPair.allCases.map(\.opener))
    /// Whether giving lines the checklist style, and pasting checklists, makes checklist widgets.
    public var autoChecklistWidgets = false
    /// The note still has an old Done section (only its owner and editors' devices make those widgets), which stays as it is.
    var hasOldDoneSections = false
    var checklistTidyScheduled = false
    /// The Done section under the pointer, whose chevron and menu button show.
    weak var hoveredDone: DoneBlock?
    /// Where the checked item under the pointer starts; its ✕ shows.
    var hoveredDoneItem: Int?
    /// Whether the text carries highlights or answers from widgets, which must be cleared
    /// when the last widget goes.
    var hasWidgetDecorations = false
    /// The date stamp under the pointer, drawn highlighted.
    weak var hoveredStamp: StampAttachment?
    /// The sum under the pointer, whose numbers are highlighted.
    weak var hoveredSum: WidgetBlock?
    /// Set while the caret is just past a collapsed line's ellipsis: its place in the text is
    /// the end of the line, but it's drawn after the ellipsis, standing for the end of what's
    /// hidden. Any other change of selection clears it.
    var caretPastEllipsis = false
    var isPlacingEllipsisCaret = false
    /// The list of widgets on offer while `:name` is being typed.
    var widgetCompletion: WidgetCompletion?
    /// The list as it was when Escape put it away; it stays away until the line changes.
    var dismissedWidgetCompletion: WidgetCompletion?
    /// The variables on offer while a name is being typed in a math area.
    var variableCompletion: VariableCompletion?
    /// Put away with Escape; it stays away until a different name is typed.
    var dismissedVariableCompletion: VariableCompletion?
    /// The math operations on offer after `@` (or ⌘.) in a math area.
    var operationCompletion: OperationCompletion?
    /// Put away with Escape; it stays away until another `@` is typed.
    var dismissedOperationCompletion: OperationCompletion?
    /// The tags on offer while a `#tag` is being typed. Escape or a click puts them away until more is typed.
    var tagCompletion: TagCompletion?
    /// The tags used in other notes, one list per note, offered while a tag is typed.
    public var otherNotesTags: () -> [[String]] = { [] }
    /// `foldedRanges`, `foldSections` and `noteAttachments`, asked for many times on each keystroke, until the text
    /// storage's next edit.
    var foldedRangesCache: [NSRange]?
    var foldSectionsCache: [(paragraph: NSRange, hidden: NSRange)]?
    var noteAttachmentsCache: [(location: Int, attachment: NSTextAttachment)]?
    /// What the widgets worked out after the last edit.
    var widgetResults = WidgetEngine.Results()
    /// Every numbered list item's number and look, by its location, after the last edit.
    var numlistItems: [Int: NumberedLists.Item] = [:]
    /// The math answer selected by clicking it: the location of the character it's drawn after.
    var selectedAnswer: Int? {
        didSet {
            guard selectedAnswer != oldValue else { return }
            noteLayoutManager.selectedAnswer = selectedAnswer
            needsDisplay = true
            updateInsertionPointStateAndRestartTimer(true)
        }
    }
    var isSelectingAnswer = false
    /// The collapsible paragraph under the pointer, whose chevron shows.
    var hoveredFold: NSRange?
    /// Called when a section is collapsed or expanded, which isn't an edit but is saved.
    var onFoldChange: (() -> Void)?
    /// Set after an edit: once the selection has settled, any collapsed section it ended up
    /// inside is expanded.
    var pendingFoldReveal = false
    /// While a plain click (or drag) in the text is being tracked.
    var isTrackingClick = false
    let chevronView = FoldChevronView()
    /// The headings stuck to the top of the note as it scrolls.
    let stickyHeadingView = StickyHeadingView()
    /// The headings in the left margin, with Reader Layout on.
    let readerContents = ReaderContentsView()
    /// Whether headings stick to the top as the note scrolls (Settings).
    var stickyHeadingsEnabled = true {
        didSet { if stickyHeadingsEnabled != oldValue { stickyHeadingView.refresh() } }
    }
    /// Draws the bold or italic caret, which would be clipped to the text's margins if the
    /// text view drew it itself.
    let caretOverlay = CaretOverlayView()
    /// The views laid over the note's tables, by table.
    var tableViews: [ObjectIdentifier: TableView] = [:]
    var hasTables = false
    /// Watches the clipboard while the note holds a `:paste`.
    let clipboardWatch = ClipboardWatch()
    let imageAnimator = ImageAnimator()
    var isPositioningTables = false
    var tablePositioningScheduled = false
    /// The image being cropped, while one is.
    var cropSession: ImageCropSession?
    /// The note this text belongs to, which links to its own headings name.
    public var noteID: UUID?
    /// The headings, worked out once after each edit.
    var headingCache: [NoteHeading]?
    /// Called when a heading is given an anchor, which isn't an edit but is saved.
    var onAnchorChange: (() -> Void)?
    /// Called when the cursor goes into a table's cell, or leaves the table.
    var onPlaceChange: (() -> Void)?
    /// Called when what's typed next changes (⌘B with nothing selected, say), so the title
    /// bar's formatting buttons can follow.
    var onTypingAttributesChange: (() -> Void)?
    /// Where links to other notes are looked up and followed. The notes controller.
    nonisolated(unsafe) static weak var noteLinks: NoteLinkProvider?

    /// The cursors added with ⌘-click, besides the text view's own selection.
    var extraCursors: [TextCursor] = []
    /// Where the primary cursor's selection started, once there are several cursors.
    var primaryAnchor: Int?
    /// Set while the selection is moved through the cursors one by one, or set from them,
    /// so the extra cursors aren't dropped as they would be for a click.
    var isDrivingCursors = false
    /// Set while text is changed at every cursor, which places the cursors itself.
    var isEditingAtCursors = false
    /// Set from a change made elsewhere until the text view has placed its selection after it.
    var isFollowingEdit = false
    var hasExtraHighlights = false
    var extraHighlightsEmphasized = false
    var extraCursorRefreshScheduled = false
    /// The width of the caret the text view last drew, which the extra carets match.
    var lastCaretWidth: CGFloat = 1
    let extraCaretsView = ExtraCaretsView()

    /// Images and dragging (see NoteTextView+Images.swift).
    /// What's being dragged out of this note, while it is.
    var dragSource: (range: NSRange, text: NSAttributedString)?
    var widthPopover: NSPopover?
    /// Set when the drop has already dealt with the original: a move within this note.
    var dragHandled = false
    /// Where a drag over the note would drop, shown by a line or a caret.
    var dropIndicator: DropTarget? {
        didSet { if dropIndicator != oldValue { needsDisplay = true } }
    }

    var noteLayoutManager: NoteLayoutManager { layoutManager as! NoteLayoutManager }

    /// The note's paper color, which a few drawn details (like the check mark) depend on.
    public var palette = NotePalette.of(.yellow) {
        didSet {
            noteLayoutManager.palette = palette
            needsDisplay = true
        }
    }

    public var style: NoteStyle {
        didSet {
            noteLayoutManager.style = style
            guard !isReplacingContent else { return }
            restyleAll()
            refreshTypingAttributes()
        }
    }

    public init(frame: NSRect, fontSize: CGFloat = Note.defaultFontSize) {
        style = NoteStyle(fontSize: fontSize)
        ownedStorage = NSTextStorage()
        ownedStorage.trailingLineStyle = nil
        let layout = NoteLayoutManager()
        layout.style = style
        ownedStorage.addLayoutManager(layout)
        let container = ReaderTextContainer(size: NSSize(width: frame.width, height: .greatestFiniteMagnitude))
        container.widthTracksTextView = true
        container.lineFragmentPadding = 0
        layout.addTextContainer(container)
        super.init(frame: frame, textContainer: container)
        ownedStorage.delegate = self
        for name in [Notification.Name.NSUndoManagerDidUndoChange, .NSUndoManagerDidRedoChange] {
            NotificationCenter.default.addObserver(self, selector: #selector(undoneOrRedone(_:)), name: name, object: nil)
        }
        // A menu command (⌘V, Cut…) doesn't come through the window as a key press does.
        NotificationCenter.default.addObserver(self, selector: #selector(menuSentAction(_:)), name: NSMenu.didSendActionNotification, object: nil)
        // Chips showing another note's title or heading follow it as it changes.
        for name in [Notification.Name.noteHeadingsDidChange, .noteStoreDidChange] {
            NotificationCenter.default.addObserver(self, selector: #selector(refreshNoteLinkChips(_:)), name: name, object: nil)
        }
        // An image someone else added shows once sync brings its file.
        NotificationCenter.default.addObserver(self, selector: #selector(imageArrived(_:)), name: .noteImageDidArrive, object: nil)
        configure()
        updateDragTypeRegistration()
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    private func configure() {
        isRichText = true
        importsGraphics = false
        allowsImageEditing = false
        allowsUndo = false
        usesFontPanel = false
        usesRuler = false
        usesInspectorBar = false
        allowsDocumentBackgroundColorChange = false
        isAutomaticQuoteSubstitutionEnabled = false
        isAutomaticDashSubstitutionEnabled = false
        isAutomaticLinkDetectionEnabled = false
        isAutomaticDataDetectionEnabled = false
        smartInsertDeleteEnabled = false
        isContinuousSpellCheckingEnabled = true
        usesFindBar = true
        isIncrementalSearchingEnabled = true
        drawsBackground = false
        isVerticallyResizable = true
        isHorizontallyResizable = false
        autoresizingMask = [.width]
        minSize = NSSize(width: 0, height: 0)
        maxSize = NSSize(width: CGFloat.greatestFiniteMagnitude, height: CGFloat.greatestFiniteMagnitude)
        textContainerInset = NSSize(width: 14, height: 6)
        chevronView.textView = self
        readerContents.textView = self
        chevronView.frame = bounds
        chevronView.autoresizingMask = [.width, .height]
        addSubview(chevronView)
        caretOverlay.frame = bounds
        caretOverlay.autoresizingMask = [.width, .height]
        addSubview(caretOverlay)
        extraCaretsView.host = self
        extraCaretsView.frame = bounds
        extraCaretsView.autoresizingMask = [.width, .height]
        addSubview(extraCaretsView)
        stickyHeadingView.textView = self
        stickyHeadingView.frame = bounds
        stickyHeadingView.autoresizingMask = [.width, .height]
        addSubview(stickyHeadingView)
        noteLayoutManager.onLayoutComplete = { [weak self] in
            guard let self else { return }
            self.setNeedsTablePositioning()
            // Composing in a list can make it taller, before the note has any edit to make room for.
            if self.composing != nil {
                self.checklist?.setNeedsLayingOut()
                self.host?.setNeedsTablePositioning()
            }
            self.stickyHeadingView.refreshSoon()
            // Extra carets move with the text when it's laid out again (when the note is resized, say).
            if self.hasExtraCursors, !self.extraCursorRefreshScheduled {
                self.extraCursorRefreshScheduled = true
                DispatchQueue.main.async { [weak self] in
                    self?.extraCursorRefreshScheduled = false
                    self?.refreshExtraCursorDisplay()
                }
            }
        }
        refreshTypingAttributes()
    }

    // Whatever is redrawn here may have a chevron beside it, out in the margin where the text's
    // own redrawing doesn't reach, so the chevrons redraw across the whole width.
    public override func setNeedsDisplay(_ invalidRect: NSRect) {
        super.setNeedsDisplay(invalidRect)
        chevronView.setNeedsDisplay(NSRect(x: bounds.minX, y: invalidRect.minY, width: bounds.width, height: invalidRect.height))
        stickyHeadingView.redraw()
    }

    public override func setNeedsDisplay(_ rect: NSRect, avoidAdditionalLayout flag: Bool) {
        super.setNeedsDisplay(rect, avoidAdditionalLayout: flag)
        chevronView.setNeedsDisplay(NSRect(x: bounds.minX, y: rect.minY, width: bounds.width, height: rect.height))
        stickyHeadingView.redraw()
    }

    public override var needsDisplay: Bool {
        didSet { if needsDisplay { chevronView.needsDisplay = true } }
    }

    // MARK: Content

    /// Replaces the whole document (used when loading a note), optionally switching style at
    /// the same time. Not undoable. The old text is never laid out in the new style, and the
    /// whole view is repainted, so no part of the previous note can linger on screen.
    func setContent(_ content: NSAttributedString, style newStyle: NoteStyle? = nil) {
        if let newStyle {
            isReplacingContent = true
            style = newStyle
            isReplacingContent = false
        }
        isRestyling = true
        isLoadingCore = true
        let content = NoteDocument.styled(content)
        // What the last line's style is, for the empty last line to keep (`settleLineStyles`).
        lastLine = NSTextStorage.LastLine(style: content.lineStyle(atParagraph: content.lastParagraphStart),
                                          isEmpty: content.lastParagraphStart == content.length, start: content.lastParagraphStart)
        ownedStorage.beginEditing()
        ownedStorage.setAttributedString(content)
        ownedStorage.trailingLineStyle = content.trailingLineStyle
        NoteStyler.restyleAll(ownedStorage, style: style)
        ownedStorage.endEditing()
        isRestyling = false
        hoveredFold = nil
        hoveredDone = nil
        hoveredDoneItem = nil
        clearExtraCursors()
        headingCache = nil
        refreshFolds()
        refreshChecklistDisplay()
        refreshNumlists()
        refreshWidgets()
        readerContents.update()
        positionTables()
        refreshNoteLinkChips()
        isLoadingCore = false
        loadCore()
        setSelectedRange(NSRange(location: ownedStorage.length, length: 0))
        refreshTypingAttributes()
        if let container = textContainer { layoutManager?.ensureLayout(for: container) }
        needsDisplay = true
        updateImageAnimation()
    }

    /// The text and everything in it as it's saved.
    var savedContent: Note {
        var note = NoteDocument.content(of: ownedStorage)
        note.collapsed = collapsedParagraphs
        return note
    }

    /// Called when a chip changes outside of an edit, e.g. when its page's title arrives.
    var onChipChange: (() -> Void)?

    var ns: NSString { ownedStorage.string as NSString }

    private func restyleAll() {
        isRestyling = true
        ownedStorage.beginEditing()
        NoteStyler.restyleAll(ownedStorage, style: style)
        ownedStorage.endEditing()
        isRestyling = false
        refreshFolds()
        refreshNumlists()
        refreshWidgets()
        positionTables()
    }

    // MARK: NSTextStorageDelegate

    /// Styling is applied as a separate attribute-only pass right after each edit. Doing it
    /// inside the edit itself would widen the edited range, and NSTextView would then move
    /// the caret to the end of the paragraph.
    private var pendingRestyle: NSRange?
    /// Whether the edits waiting to be restyled changed any characters (see `settleLineStyles`).
    private var pendingCharacterEdit = false
    /// Whether one of them put a line break at the very end.
    private var pendingNewlineAtEnd = false
    /// Anchors of lines whose text an edit replaces whole, to put back once it settles (`keepAnchors`).
    var anchorsToKeep: [(location: Int, id: String, style: LineStyleValue?)] = []
    /// The edit `shouldChangeText` let through, while it may be a text edit (see `NoteTextView+TextEdits`).
    var proposedTextEdit: ProposedTextEdit?
    /// While the edits waiting to be restyled are one text edit: where, and its line's shape before it.
    private var pendingTextEdit: PendingTextEdit?
    /// Whether the edit last restyled was a text edit, which can't leave checklists out of order.
    private(set) var lastEditWasText = false
    /// The Done sections, until an edit that can change them (see `doneSections`).
    var doneSectionsCache: [SmartChecklists.DoneSection]?

    public func textStorage(_ textStorage: NSTextStorage, didProcessEditing editedMask: NSTextStorageEditActions,
                            range editedRange: NSRange, changeInLength delta: Int) {
        (foldedRangesCache, foldSectionsCache, noteAttachmentsCache) = (nil, nil, nil)
        mirrorEdit(editedMask, range: editedRange, delta: delta)
        if editedMask.contains(.editedCharacters) { textDidChangeUnderCursors(editedRange: editedRange, delta: delta) }
        guard !isRestyling else {
            // Restyling changes how text looks, not what's in a Done section; text it changes may.
            if editedMask.contains(.editedCharacters) { doneSectionsCache = nil }
            return
        }
        if !isApplyingCore, composing == nil { noteNativeEdit(editedRange, delta: delta) }
        let textEdit = editedMask.contains(.editedCharacters) ? confirmTextEdit(editedRange: editedRange, delta: delta) : nil
        // A text edit only moves what's after it; anything else may change Done sections.
        if textEdit != nil, pendingRestyle == nil {
            shiftForTextEdit(at: editedRange.location, by: delta)
        } else {
            doneSectionsCache = nil
        }
        if editedMask.contains(.editedCharacters) {
            pendingCharacterEdit = true
            lastLine = lastLine.moved(by: editedRange, delta: delta)
            let end = textStorage.length
            if delta > 0, NSMaxRange(editedRange) == end, end > 0, LineParser.isNewline((textStorage.string as NSString).character(at: end - 1)) {
                pendingNewlineAtEnd = true
            }
        }
        if let pending = pendingRestyle {
            pendingTextEdit = nil
            pendingRestyle = delta == 0 ? NSUnionRange(pending, editedRange)
                                        : NSRange(location: 0, length: textStorage.length)
        } else {
            pendingTextEdit = textEdit
            pendingRestyle = editedRange
            // Safety net for edits that don't end in didChangeText().
            DispatchQueue.main.async { [weak self] in self?.flushRestyle() }
        }
    }

    func flushRestyle() {
        guard pendingRestyle != nil else { return }
        signpost("After an edit") { flushPendingRestyle() }
        recordNativeEdit()
    }

    private func flushPendingRestyle() {
        guard let pending = pendingRestyle else { return }
        pendingRestyle = nil
        // Each line's style settled first, outside the edit (inside it, NSTextView would move the caret).
        let trailingBefore = ownedStorage.trailingLineStyle
        isRestyling = true
        if !isFromCore {
            ownedStorage.beginEditing()
            ownedStorage.settleLineStyles(editedRange: pending, charactersEdited: pendingCharacterEdit, newlineAtEnd: pendingNewlineAtEnd,
                                          last: &lastLine)
            restoreKeptAnchors()
            ownedStorage.endEditing()
        }
        pendingNewlineAtEnd = false
        anchorsToKeep = []
        isRestyling = false
        pendingCharacterEdit = false
        // An empty last line's look comes from the typing attributes, so they follow a style it was just given.
        if ownedStorage.trailingLineStyle != trailingBefore { typingAttributes = typingAttributes }
        // A text edit restyles its own line, and leaves what follows from the start of each line
        // (code blocks, folds, numbering, Done sections) alone.
        let textEdit = settledTextEdit(pendingTextEdit)
        pendingTextEdit = nil
        if textEdit == nil { doneSectionsCache = nil }
        lastEditWasText = textEdit != nil
        let start = min(pending.location, ownedStorage.length)
        // One extra character so a paragraph split off by a new newline is restyled too.
        var range = textEdit ?? NSRange(location: start, length: min(pending.length + 1, ownedStorage.length - start))
        // Adding or removing a ``` line changes how every line after it is shown. (A text edit's
        // line is in no code block.)
        let blocks = textEdit != nil ? [] : fencedBlocks
        if textEdit == nil, let changed = NoteStyler.codeBlockChanges(ownedStorage, blocks: blocks) {
            range = NSUnionRange(range, changed)
        }
        // Laying out the edit before restyling it lets TextKit keep its layout of the rest of the
        // note; restyled first, every line after it was laid out again on each keystroke.
        layoutManager?.ensureLayout(forCharacterRange: range)
        isRestyling = true
        signpost(textEdit != nil ? "Restyle (text edit)" : "Restyle") {
            ownedStorage.beginEditing()
            NoteStyler.restyle(ownedStorage, range: range, style: style, blocks: blocks)
            ownedStorage.endEditing()
        }
        isRestyling = false
        // Whether a paragraph has thread lines depends on the one before it, and its lines join
        // the next one's, so the paragraphs either side are redrawn too.
        let around = ns.paragraphRange(for: range)
        let before = around.location > 0 ? ns.paragraphRange(for: NSRange(location: around.location - 1, length: 0)).location : 0
        let after = NSMaxRange(around) < ns.length ? NSMaxRange(ns.paragraphRange(for: NSRange(location: NSMaxRange(around), length: 0))) : ns.length
        var redraw = NSRange(location: before, length: after - before)
        // So do whole quotes beside it: a line can change which bars every line of its quote gets.
        for run in quoteRuns(touching: redraw) {
            if let first = run.lines.first, let last = run.lines.last {
                redraw = NSUnionRange(redraw, NSUnionRange(first.paragraphRange, last.paragraphRange))
            }
        }
        // Restyling a structural edit can move the lines after it (a new empty item's height), which are only
        // redrawn where they are if laid out first. A text edit leaves its line's shape alone.
        if textEdit == nil { layoutManager?.ensureLayout(forCharacterRange: redraw) }
        layoutManager?.invalidateDisplay(forCharacterRange: redraw)
        hoveredFold = nil
        if !pendingFoldReveal {
            pendingFoldReveal = true
            // The selection may not have settled yet (it's set after the edit), so this
            // usually happens when it is; this catches edits that never set it.
            DispatchQueue.main.async { [weak self] in
                guard let self, self.pendingFoldReveal else { return }
                self.pendingFoldReveal = false
                self.revealFoldsAroundSelection()
            }
        }
        if let paragraph = textEdit {
            // Its text may be a heading's, or hold an anchor.
            if lineShape(ofParagraphAt: paragraph.location).heading > 0 || self.paragraph(paragraph, has: .stAnchor) {
                signpost("Anchors") { refreshAnchors() }
            }
            signpost("Widgets") { refreshWidgets() }
            if hasTables || hasChecklists { signpost("Tables") { positionTables() } }
            // An item's copies show its text.
            if self.paragraph(paragraph, has: .stChecklistID) { signpost("Checklist display") { refreshChecklistDisplay() } }
            return
        }
        // What's collapsible, and what collapsing hides, depends on the lines around the edit.
        signpost("Folds") { refreshFolds() }
        // An item's number depends on the lines above it.
        signpost("Numbered lists") { refreshNumlists() }
        // Anchors stay one to a paragraph, and chips showing a heading's text follow it.
        signpost("Anchors") { refreshAnchors() }
        // What widgets show depends on text anywhere in the note (tables of contents, on the headings).
        signpost("Widgets") { refreshWidgets() }
        // Tables move with the text around them.
        signpost("Tables") { positionTables() }
        // Copies in Done sections show their items as they are now.
        signpost("Checklist display") { refreshChecklistDisplay() }
    }

    // MARK: Scrolling past the end

    /// How far past its last line a note can always scroll (Sublime's "scroll past end",
    /// VS Code's "scroll beyond last line"). Going past the bottom edge at the end of a note,
    /// typing or with the arrow keys, leaves the caret this far above it.
    public static let scrollPastEnd: CGFloat = 100

    /// `scrollPastEnd`, or, in a window shorter than that, half the window's height, so the
    /// caret is left at the middle. None outside a scroll view.
    var scrollPastEndSpace: CGFloat {
        guard host == nil, let visible = enclosingScrollView?.contentView.bounds.height, visible > 0 else { return 0 }
        return visible < Self.scrollPastEnd ? (visible / 2).rounded() : Self.scrollPastEnd
    }

    /// Set from an edit until the end of the event, so the scroll that brings the caret into
    /// view after typing is eased like an arrow key's.
    private var isScrollingAfterEdit = false

    /// The text view reaches `scrollPastEndSpace` below its last line (taking in the inset
    /// below it), whatever height it's given.
    public override func setFrameSize(_ newSize: NSSize) {
        var size = newSize
        let space = scrollPastEndSpace
        if isVerticallyResizable, space > 0, let container = textContainer {
            let lastLine = noteLayoutManager.usedRect(for: container).height + textContainerInset.height
            size.height = max(size.height, (lastLine + max(space, textContainerInset.height)).rounded(.up))
        }
        let widthChanged = size.width != frame.width
        super.setFrameSize(size)
        if widthChanged { readerContents.update() }
    }

    /// After an edit, the caret is brought into view as arrow keys bring it: AppKit picks the
    /// same spot for both (the caret at the middle of the window, or as far down as the room
    /// past the end allows), but scrolls there at once after an edit, so it's eased there
    /// here, as arrow keys ease it.
    public override func scrollRangeToVisible(_ range: NSRange) {
        guard isScrollingAfterEdit, let clip = enclosingScrollView?.contentView else { return super.scrollRangeToVisible(range) }
        let start = clip.bounds.origin
        super.scrollRangeToVisible(range)
        let target = clip.bounds.origin
        guard target != start else { return }
        clip.setBoundsOrigin(start)
        NSAnimationContext.runAnimationGroup { context in
            context.duration = Self.caretScrollDuration
            context.timingFunction = CAMediaTimingFunction(name: .easeInEaseOut)
            clip.animator().setBoundsOrigin(target)
        }
    }

    /// How long arrow keys take to scroll the caret back into view.
    static let caretScrollDuration: TimeInterval = 0.18

    public override func didChangeText() {
        flushRestyle()
        if !isScrollingAfterEdit {
            isScrollingAfterEdit = true
            DispatchQueue.main.async { [weak self] in self?.isScrollingAfterEdit = false }
        }
        super.didChangeText()
        isFollowingEdit = false
        updateWidgetCompletion()
        updateImageAnimation()
    }

    // MARK: Typing attributes

    /// Display-only attributes are derived from the text, so typed characters never inherit them.
    /// The font is re-derived too: NSTextView copies it from the text beside the caret, and a
    /// monospaced face left over from inline code would otherwise set the height of the caret
    /// and of an empty line, even after the code itself is deleted. So is the paragraph style:
    /// it's copied from the newline before the caret, and after a heading that would give the
    /// empty line below it the heading's space above until something is typed there.
    public override var typingAttributes: [NSAttributedString.Key: Any] {
        get { super.typingAttributes }
        set {
            var attrs = Self.withoutDerivedKeys(newValue)
            // What's typed never becomes part of a link's target by being typed beside it.
            attrs[.stAnchor] = nil
            // What's typed joins the line it's typed into (`settleLineStyles`).
            attrs[.stLineStyle] = nil
            attrs[.paragraphStyle] = style.paragraphStyle(indent: 0, hasMarker: false)
            if newValue[.stCodeBlock] != nil || newValue[.stInlineCode] != nil {
                // Code is never bold, italic or highlighted.
                attrs[.stBold] = nil
                attrs[.stItalic] = nil
                attrs[.stHighlight] = nil
                attrs[.stStrikethrough] = nil
            }
            let isBold = attrs[.stBold] != nil, isItalic = attrs[.stItalic] != nil
            // An empty last line has no character to take its look from, so a heading there is sized from its style,
            // and a list item's text starts past its marker.
            let onEmptyLastLine = selectedRange().location == ownedStorage.length && ownedStorage.lastParagraphStart == ownedStorage.length
            let trailing = onEmptyLastLine ? ownedStorage.trailingLineStyle?.stored : nil
            let trailingHeading = trailing?.heading ?? 0
            if let marker = trailing?.marker {
                // A numbered item's text starts past its label, which may be wider than a marker.
                let item = marker == .numbered ? numlistItems[ownedStorage.length] : nil
                attrs[.paragraphStyle] = item.map { numlistParagraphStyle($0) } ?? style.paragraphStyle(indent: 0, hasMarker: true, markerRoom: true)
                if marker == .checked { attrs[.foregroundColor] = Theme.checkedText }
            }
            if newValue[.stCodeBlock] != nil {
                attrs[.font] = style.monoFont(bold: false, italic: false)
            } else if trailingHeading > 0 {
                attrs[.font] = style.headingFont(level: trailingHeading, italic: isItalic)
                attrs[.paragraphStyle] = style.paragraphStyle(indent: 0, hasMarker: false, heading: trailingHeading)
            } else {
                attrs[.font] = style.font(bold: isBold, italic: isItalic)
                if newValue[.stInlineCode] != nil { attrs[.foregroundColor] = Theme.text }
            }
            attrs[.strikethroughStyle] = attrs[.stStrikethrough] != nil ? NSUnderlineStyle.single.rawValue : nil
            let oldShape = caretShape
            let old = super.typingAttributes
            super.typingAttributes = attrs
            // The empty last line is laid out from these, and TextKit doesn't lay it out again when they change: a
            // marker or heading given to it after the edit (`-[`, Return in a list) would show only once typed into.
            if onEmptyLastLine, ownedStorage.length > 0,
               old[.paragraphStyle] as? NSParagraphStyle != attrs[.paragraphStyle] as? NSParagraphStyle
                || old[.font] as? NSFont != attrs[.font] as? NSFont {
                layoutManager?.invalidateLayout(forCharacterRange: NSRange(location: ownedStorage.length - 1, length: 1),
                                                actualCharacterRange: nil)
                needsDisplay = true
            }
            onTypingAttributesChange?()
            // Turning bold, italic or highlighting on or off reshapes the caret straight away.
            if window != nil, caretShape != oldShape { updateInsertionPointStateAndRestartTimer(true) }
        }
    }

    static func withoutDerivedKeys(_ attrs: [NSAttributedString.Key: Any]) -> [NSAttributedString.Key: Any] {
        var attrs = attrs
        for key in [NSAttributedString.Key.stLineMarker, .stCodeBlock, .stInlineCode, .stAutoCloser, .attachment,
                    .stNumberHighlight, .stMathAnswer, .stMathAnswerRoom, .stEllipsisRoom, .stMathTerm, .stCollapsed, .stFolded, .kern, .stChecklistID, .stSelectionMark, .stIndentShift] { attrs[key] = nil }
        return attrs
    }

    /// Turns bold, italic, strikethrough and highlighting off for whatever is typed next.
    func clearInlineTypingFormatting() {
        var attrs = typingAttributes
        guard attrs[.stBold] != nil || attrs[.stItalic] != nil || attrs[.stStrikethrough] != nil
            || attrs[.stHighlight] != nil else { return }
        attrs[.stBold] = nil
        attrs[.stItalic] = nil
        attrs[.stStrikethrough] = nil
        attrs[.stHighlight] = nil
        typingAttributes = attrs
    }

    private func refreshTypingAttributes() {
        let sel = selectedRange()
        var bold = false
        var italic = false
        var struck = false
        var highlight: Any?
        if ownedStorage.length > 0 {
            let probe = sel.location > 0 ? sel.location - 1 : 0
            let attrs = ownedStorage.attributes(at: min(probe, ownedStorage.length - 1), effectiveRange: nil)
            bold = attrs[.stBold] != nil
            italic = attrs[.stItalic] != nil
            struck = attrs[.stStrikethrough] != nil
            highlight = attrs[.stHighlight]
        }
        var attrs = style.defaultAttributes
        if bold { attrs[.stBold] = true }
        if italic { attrs[.stItalic] = true }
        if struck { attrs[.stStrikethrough] = true }
        attrs[.stHighlight] = highlight
        attrs[.font] = style.font(bold: bold, italic: italic)
        typingAttributes = attrs
    }

    // MARK: Undoable edits

    /// Applies non-overlapping replacements (original coordinates) as one undoable change,
    /// then maps the selection through them.
    @discardableResult
    func applyEdits(_ edits: [(NSRange, String)], selection: NSRange? = nil, actionName: String? = nil) -> Bool {
        guard !edits.isEmpty else { return false }
        let sorted = edits.sorted { $0.0.location < $1.0.location }
        let ranges = sorted.map { NSValue(range: $0.0) }
        guard shouldChangeText(inRanges: ranges, replacementStrings: sorted.map(\.1)) else { return false }
        let oldSelection = selectedRange()
        ownedStorage.beginEditing()
        for (range, string) in sorted.reversed() {
            let attrs = attributesForInsertion(at: range)
            ownedStorage.replaceCharacters(in: range, with: NSAttributedString(string: string, attributes: attrs))
        }
        ownedStorage.endEditing()
        didChangeText()
        if let actionName { undoManager?.setActionName(actionName) }
        let target = selection ?? NSRange(location: Self.map(oldSelection.location, through: sorted),
                                          length: 0)
        if selection == nil && oldSelection.length > 0 {
            let start = Self.map(oldSelection.location, through: sorted)
            let end = Self.map(NSMaxRange(oldSelection), through: sorted)
            setSelectedRange(NSRange(location: start, length: max(0, end - start)))
        } else {
            setSelectedRange(target)
        }
        var shift = 0
        let inserted = sorted.map { range, string in
            defer { shift += (string as NSString).length - range.length }
            return NSRange(location: range.location + shift, length: (string as NSString).length)
        }
        liftMarkers(in: inserted)
        if let actionName { undoManager?.setActionName(actionName) }
        return true
    }

    /// Markers that code wrote into the text (`Marker.text`, at the start of a line's text, in `inserted`) become the
    /// lines' styles, kept beside the text: their characters go, as a step of the same undo group. The selection
    /// moves with the text.
    func liftMarkers(in inserted: [NSRange]) {
        var styles: [(start: Int, style: LineStyleValue)] = []
        var cuts: [NSRange] = []
        for range in inserted where range.length > 0 && NSMaxRange(range) <= ns.length {
            for para in ns.paragraphs(in: ns.paragraphRange(for: range)) {
                var at = para.location
                while at < NSMaxRange(para), ns.character(at: at) == 0x09 { at += 1 }
                guard at >= range.location, at < NSMaxRange(range), cuts.last.map(NSMaxRange).map({ $0 <= at }) ?? true,
                      let marker = LineParser.markerAt(ns, at, NSMaxRange(para)),
                      at + marker.length <= NSMaxRange(range),
                      ownedStorage.attribute(.stCodeBlock, at: para.location, effectiveRange: nil) == nil else { continue }
                styles.append((para.location, marker == .numbered
                    ? .numbered(from: ownedStorage.attribute(.attachment, at: at, effectiveRange: nil)) : .marker(marker)))
                cuts.append(NSRange(location: at, length: marker.length))
            }
        }
        guard !cuts.isEmpty else { return }
        setLineStyles(styles)
        let edits = cuts.map { ($0, "") }
        guard shouldChangeText(inRanges: cuts.map { NSValue(range: $0) }, replacementStrings: cuts.map { _ in "" }) else { return }
        let selection = selectedRanges.map(\.rangeValue)
        // One at a time, so extra cursors follow each (`textDidChangeUnderCursors`).
        for cut in cuts.reversed() { ownedStorage.deleteCharacters(in: cut) }
        didChangeText()
        isDrivingCursors = hasExtraCursors
        defer { isDrivingCursors = false }
        selectedRanges = selection.map { r in
            let start = Self.map(r.location, through: edits), end = Self.map(NSMaxRange(r), through: edits)
            return NSValue(range: NSRange(location: start, length: max(0, end - start)))
        }
    }

    func attributesForInsertion(at range: NSRange) -> [NSAttributedString.Key: Any] {
        guard ownedStorage.length > 0 else { return typingAttributes }
        let index = range.length > 0 ? range.location : max(0, range.location - 1)
        var attrs = Self.withoutDerivedKeys(ownedStorage.attributes(at: min(index, ownedStorage.length - 1), effectiveRange: nil))
        // What's inserted joins the line it goes into (`settleLineStyles`).
        attrs[.stLineStyle] = nil
        return attrs
    }

    /// Gives each paragraph starting at one of `changes`' locations its style, as one undoable change (with
    /// whatever else is in the undo group).
    func setLineStyles(_ changes: [(start: Int, style: LineStyleValue)], actionName: String? = nil) {
        var ranges: [(NSRange, LineStyleValue)] = []
        for (start, style) in changes {
            if start >= ownedStorage.length {
                setTrailingLineStyle(style)
            } else if ownedStorage.lineStyle(atParagraph: start) != style {
                ranges.append((ns.paragraphRange(for: NSRange(location: start, length: 0)), style))
            }
        }
        guard !ranges.isEmpty, shouldChangeText(inRanges: ranges.map { NSValue(range: $0.0) }, replacementStrings: nil) else { return }
        let selection = selectedRanges
        ownedStorage.beginEditing()
        for (range, style) in ranges { ownedStorage.addAttribute(.stLineStyle, value: style, range: range) }
        ownedStorage.endEditing()
        didChangeText()
        // Extra cursors stay, as they do through any edit.
        isDrivingCursors = hasExtraCursors
        selectedRanges = selection
        isDrivingCursors = false
        if let actionName { undoManager?.setActionName(actionName) }
    }

    /// The style of an empty last line, which has no character to hold it.
    func setTrailingLineStyle(_ style: LineStyleValue) {
        let old = ownedStorage.trailingLineStyle ?? .body
        guard old != style else { return }
        flushRestyle()
        ownedStorage.trailingLineStyle = style
        nativeEdit = NativeEdit(range: NSRange(location: ownedStorage.length, length: 0), oldLength: 0, before: coreSelection)
        recordNativeEdit()
        lastLine = NSTextStorage.LastLine(style: style, isEmpty: true, start: ownedStorage.length)
        refreshTypingAttributes()
        refreshNumlists()
        needsDisplay = true
    }

    static func map(_ position: Int, through edits: [(NSRange, String)]) -> Int {
        var result = position
        for (range, string) in edits {
            let n = (string as NSString).length
            if range.length == 0 {
                if position >= range.location { result += n }
            } else if position >= NSMaxRange(range) {
                result += n - range.length
            } else if position > range.location {
                result += range.location + n - position
            }
        }
        return result
    }

    /// Runs `body` as its own undo step, separate from surrounding typing — so ⌘Z after
    /// an automatic conversion restores what was typed, like autocorrect.
    func asSeparateUndoStep(_ body: () -> Void) {
        settleNativeEdits()
        noteUndo.part()
        body()
        settleNativeEdits()
        noteUndo.part()
    }

    // MARK: Typing shortcuts

    public override func insertText(_ string: Any, replacementRange: NSRange) {
        let typed = (string as? String) ?? (string as? NSAttributedString)?.string ?? ""
        // (AppKit types what was marked as it unmarks it; `endComposing` has it.)
        guard !isEndingComposing else { return }
        let composed = endComposing()
        let at = composed == nil && replacementRange.location != NSNotFound ? replacementRange : nil
        if at != nil { clearExtraCursors() }
        if at == nil, typed == "\n" || typed == "\r", sectionPastEllipsis != nil { return insertNewline(nil) }
        if at == nil, composed == nil, filterOperations(typing: typed) { return }
        let hadCompletion = widgetCompletion != nil
        perform(.type(text: typed, kinds: typingKinds), at: at.map { [$0] })
        // A table just made is gone into.
        if hadCompletion, typed == " ", let index = tableJustAbove(selectedRange().location) { tableView(at: index)?.activate(TableView.Cell(row: 0, column: 0)) }
    }

    /// The table on the line above the one starting at `location`, an empty one: what typing its name leaves.
    func tableJustAbove(_ location: Int) -> Int? {
        guard location >= 2, let table = tableView(at: location - 2), table.content.rowCount == 1, table.content.columnCount == 1,
              table.content.cells[0][0].isEmpty else { return nil }
        return location - 2
    }

    func isInCodeBlock(_ prefix: LinePrefix) -> Bool {
        prefix.paragraphRange.length > 0 && ownedStorage.attribute(.stCodeBlock, at: prefix.start, effectiveRange: nil) != nil
    }

    /// The line's prefix as the editor treats it: in code, "> " is text, not a quote.
    func linePrefix(containing location: Int) -> LinePrefix {
        let prefix = LineParser.parse(ownedStorage, paragraphContaining: location)
        return prefix.isQuote && isInCodeBlock(prefix) ? prefix.droppingQuote : prefix
    }

    // MARK: Brackets and quotes

    /// The curly quotes a straight quote pairs as, while macOS's Smart Quotes is on (for the
    /// language set in System Settings, as macOS's own substitution uses).
    func smartQuotes(for c: unichar) -> (open: unichar, close: unichar)? {
        guard isAutomaticQuoteSubstitutionEnabled, c == 0x22 || c == 0x27 else { return nil }
        let locale = Locale.current
        let (open, close) = c == 0x22
            ? (locale.quotationBeginDelimiter ?? "“", locale.quotationEndDelimiter ?? "”")
            : (locale.alternateQuotationBeginDelimiter ?? "‘", locale.alternateQuotationEndDelimiter ?? "’")
        guard let o = open.utf16.first, let e = close.utf16.first, open.utf16.count == 1, close.utf16.count == 1 else { return nil }
        return (o, e)
    }

    /// While the list of widgets is showing, it gets the arrow keys, Return, Tab and Escape.
    public override func doCommand(by selector: Selector) {
        if handleWidgetMenuCommand(selector) { return }
        if hasExtraCursors, handleMultiCursorCommand(selector) { return }
        // Escape in a checklist widget selects it all, as one thing.
        if let checklist, !hasMarkedText(), selector == #selector(cancelOperation(_:)) || selector == #selector(complete(_:)) {
            return checklist.note.selectChecklist(checklist)
        }
        super.doCommand(by: selector)
    }

    public override func cut(_ sender: Any?) { cutAtCursors(to: .general) }

    /// While a dead key is held, the accent shows at the primary cursor; the finished
    /// character is typed at all of them.
    public override func setMarkedText(_ string: Any, selectedRange: NSRange, replacementRange: NSRange) {
        guard !isEndingComposing else { return super.setMarkedText(string, selectedRange: selectedRange, replacementRange: replacementRange) }
        if composing == nil {
            settleNativeEdits()
            let at = replacementRange.location != NSNotFound && !hasMarkedText() ? replacementRange : self.selectedRange()
            composing = (at, ownedStorage.attributedSubstring(from: at), ns.length)
        }
        isDrivingCursors = hasExtraCursors
        super.setMarkedText(string, selectedRange: selectedRange, replacementRange: replacementRange)
        isDrivingCursors = false
        refreshExtraCursorDisplay()
        // Composing given up: what was selected goes, as if typed over.
        if !hasMarkedText(), let was = endComposing(), was.length > 0 { perform(.deleteSelection, name: "Delete") }
    }

    public override func unmarkText() {
        guard !isEndingComposing, composing != nil, hasMarkedText() else { return super.unmarkText() }
        // What was being composed stays, as typed.
        let text = ns.substring(with: markedRange())
        _ = endComposing()
        perform(.type(text: text, kinds: typingKinds))
    }

    public override func becomeFirstResponder() -> Bool {
        let became = super.becomeFirstResponder()
        if became, hasExtraCursors { refreshExtraCursorDisplay() }
        // Going into a widget that was selected as one thing leaves it selected no more.
        if became, let checklist, checklist.isSelectedAsObject {
            checklist.note.setSelectedRange(NSRange(location: checklist.at, length: 0))
        }
        return became
    }

    public override func resignFirstResponder() -> Bool {
        let resigned = super.resignFirstResponder()
        if resigned, hasExtraCursors { DispatchQueue.main.async { [weak self] in self?.refreshExtraCursorDisplay() } }
        if resigned {
            caretOverlay.caret = nil
            hideCompletionMenu()
            if selectedAnswer != nil { needsDisplay = true }
        }
        return resigned
    }

    // MARK: Return, Tab, Delete

    public override func insertNewline(_ sender: Any?) {
        guard !hasMarkedText() else { return super.insertNewline(sender) }
        // Return on a selected table goes into it.
        if !hasExtraCursors, let (index, _) = selectedTable, let table = tableView(at: index) {
            table.activate(TableView.Cell(row: 0, column: 0))
            return
        }
        if !hasExtraCursors, selectedRange().length == 1, let list = checklistView(at: selectedRange().location) { return list.enter(fromAbove: true) }
        perform(.return)
        // Bold, italic, strikethrough and highlighting stay on the line they were used on: the new line starts plain.
        clearInlineTypingFormatting()
        scrollRangeToVisible(selectedRange())
    }

    public override func insertTab(_ sender: Any?) {
        guard !hasMarkedText() else { return super.insertTab(sender) }
        perform(.tab, name: "Indent")
        scrollRangeToVisible(selectedRange())
    }

    public override func insertBacktab(_ sender: Any?) {
        guard !hasMarkedText() else { return super.insertBacktab(sender) }
        perform(.backtab, name: "Outdent")
        scrollRangeToVisible(selectedRange())
    }

    public override func insertLineBreak(_ sender: Any?) {
        guard !hasMarkedText() else { return super.insertLineBreak(sender) }
        perform(.lineBreak)
        scrollRangeToVisible(selectedRange())
    }

    @objc public func indentLines(_ sender: Any?) { shiftIndent(by: 1) }
    @objc public func outdentLines(_ sender: Any?) { shiftIndent(by: -1) }

    func shiftIndent(by delta: Int) {
        perform(delta > 0 ? .indent : .outdent, name: delta > 0 ? "Indent" : "Outdent")
    }

    // MARK: Moving lines

    @objc public func moveLinesUp(_ sender: Any?) { moveLines(up: true) }
    @objc public func moveLinesDown(_ sender: Any?) { moveLines(up: false) }

    /// Swaps the selected lines with the line above or below them, keeping the selection on
    /// the moved text.
    func moveLines(up: Bool) {
        guard !hasMarkedText() else { return }
        perform(up ? .moveLinesUp : .moveLinesDown, name: up ? "Move Line Up" : "Move Line Down")
        scrollRangeToVisible(selectedRange())
    }

    public override func deleteBackward(_ sender: Any?) {
        // An answer isn't text, so there's nothing to delete; Delete just lets go of it.
        if selectedAnswer != nil { selectedAnswer = nil; return }
        guard !hasMarkedText() else { return super.deleteBackward(sender) }
        if filterOperations(typing: "") { return }
        perform(.backspace)
        scrollRangeToVisible(selectedRange())
    }

    public override func deleteForward(_ sender: Any?) {
        if selectedAnswer != nil { selectedAnswer = nil; return }
        guard !hasMarkedText() else { return super.deleteForward(sender) }
        perform(.delete)
        scrollRangeToVisible(selectedRange())
    }

    public override func deleteWordBackward(_ sender: Any?) {
        guard !hasMarkedText() else { return super.deleteWordBackward(sender) }
        perform(.deleteWordBackward, name: "Delete")
    }

    public override func deleteWordForward(_ sender: Any?) {
        guard !hasMarkedText() else { return super.deleteWordForward(sender) }
        perform(.deleteWordForward, name: "Delete")
    }

    // MARK: Keeping the caret out of markers

    public override func setSelectedRanges(_ ranges: [NSValue], affinity: NSSelectionAffinity, stillSelecting: Bool) {
        if !isPlacingEllipsisCaret, caretPastEllipsis {
            caretPastEllipsis = false
            needsDisplay = true
        }
        if !isDrivingCursors, !isEditingAtCursors, !isFollowingEdit {
            // A click (without ⌘), or anything else that sets the selection, leaves one cursor.
            clearExtraCursors()
            primaryAnchor = nil
        }
        var adjusted = ranges
        if pendingFoldReveal {
            // After an edit: whatever the selection lands on is shown, not skipped over.
            // (Not after undo, which selects what it put back: what was collapsed stays so.)
            pendingFoldReveal = false
            if !isChangingHistory { revealFolds(containing: adjusted.map(\.rangeValue)) }
        }
        adjusted = adjustingForFolds(adjusted, from: selectedRange())
        // From one item of a checklist widget to another, whole items are selected.
        if checklist != nil, nativeEdit == nil, composing == nil, !isApplyingCore {
            adjusted = adjusted.map { r in
                r.rangeValue.length == 0 || NSMaxRange(r.rangeValue) > ns.length ? r : NSValue(range: NSRange(core.listSelection(selection: r.rangeValue.span)))
            }
        }
        if adjusted.count == 1, let r = adjusted.first?.rangeValue, r.length == 0, r.location <= ns.length {
            let prefix = linePrefix(containing: r.location)
            if prefix.length > 0, r.location >= prefix.start, r.location < prefix.contentStart {
                adjusted = [NSValue(range: NSRange(location: prefix.contentStart, length: 0))]
            }
        }
        // Which ellipses the selection takes in (only a selection, never a caret, takes one in).
        let ellipsesBefore = selectedEllipses
        if !isSelectingAnswer { selectedAnswer = nil }
        // A moved caret is drawn afresh where it lands.
        caretOverlay.caret = nil
        super.setSelectedRanges(adjusted, affinity: affinity, stillSelecting: stillSelecting)
        if !stillSelecting { updateWidgetCompletion(typing: false) }
        updateSystemMathCompletion()
        refreshTableSelection()
        // An ellipsis shows whether it's selected: those that changed are redrawn. (Finding where
        // an ellipsis is lays the note out up to it, so not every one, on every caret move.)
        let ellipsesAfter = selectedEllipses
        if ellipsesAfter != ellipsesBefore {
            for section in ellipsisSections where ellipsesBefore.contains(section.paragraph.location) != ellipsesAfter.contains(section.paragraph.location) {
                if let rect = ellipsisRect(forParagraph: section.paragraph) { setNeedsDisplay(rect.insetBy(dx: -3, dy: -3)) }
            }
        }
    }

    /// If the caret sits at the start of an item's text, moving left jumps to the previous line.
    private func moveBackOverPrefix() -> Bool {
        let sel = selectedRange()
        guard sel.length == 0, selectedRanges.count == 1 else { return false }
        let prefix = linePrefix(containing: sel.location)
        guard prefix.length > 0 && sel.location == prefix.contentStart else { return false }
        if prefix.start > 0 {
            setSelectedRange(NSRange(location: prefix.start - 1, length: 0))
        }
        return true
    }

    public override func moveDown(_ sender: Any?) {
        caretPastEllipsis = false
        if leaveChecklist(below: true) { return }
        let before = selectedRange(), x = hasChecklists ? caretRect(at: before.location).minX : nil
        super.moveDown(sender)
        enterTableIfCaretLanded(from: before, down: true, x: x)
    }

    public override func moveUp(_ sender: Any?) {
        caretPastEllipsis = false
        if leaveChecklist(below: false) { return }
        let before = selectedRange(), x = hasChecklists ? caretRect(at: before.location).minX : nil
        super.moveUp(sender)
        enterTableIfCaretLanded(from: before, down: false, x: x)
    }

    public override func moveLeft(_ sender: Any?) {
        if stepLeftOverEllipsis() { return }
        if leaveChecklist(below: false, sideways: true) || enterTableSideways(right: false) { return }
        if !moveBackOverPrefix() { super.moveLeft(sender) }
    }

    public override func moveBackward(_ sender: Any?) {
        if stepLeftOverEllipsis() { return }
        if leaveChecklist(below: false, sideways: true) || enterTableSideways(right: false) { return }
        if !moveBackOverPrefix() { super.moveBackward(sender) }
    }

    public override func moveRight(_ sender: Any?) {
        if stepRightOverEllipsis() { return }
        if leaveChecklist(below: true, sideways: true) { return }
        if !enterTableSideways(right: true) { super.moveRight(sender) }
    }

    public override func moveForward(_ sender: Any?) {
        if stepRightOverEllipsis() { return }
        if leaveChecklist(below: true, sideways: true) { return }
        if !enterTableSideways(right: true) { super.moveForward(sender) }
    }

    /// → at the end of a collapsed line stops just past its ellipsis before going on to the
    /// next line.
    private func stepRightOverEllipsis() -> Bool {
        guard !hasExtraCursors, selectedRanges.count == 1, selectedRange().length == 0, !caretPastEllipsis,
              let section = collapsedSection(endingAt: selectedRange().location) else {
            caretPastEllipsis = false
            return false
        }
        placeCaretPastEllipsis(section)
        return true
    }

    /// ← just past an ellipsis goes before it; ← at the start of the line after a collapsed
    /// section stops just past its ellipsis.
    private func stepLeftOverEllipsis() -> Bool {
        guard !hasExtraCursors, selectedRanges.count == 1, selectedRange().length == 0 else { return false }
        if sectionPastEllipsis != nil {
            placeCaretBeforeEllipsis()
            return true
        }
        let caret = selectedRange().location
        let line = linePrefix(containing: caret)
        guard caret == line.contentStart,
              let section = ellipsisSections.first(where: { NSMaxRange($0.hidden) == line.start }) else { return false }
        placeCaretPastEllipsis(section)
        return true
    }

    public override func moveWordLeft(_ sender: Any?) {
        _ = moveBackOverPrefix()
        super.moveWordLeft(sender)
    }

    public override func moveWordBackward(_ sender: Any?) {
        _ = moveBackOverPrefix()
        super.moveWordBackward(sender)
    }

    // MARK: Checkboxes

    func checkboxParagraph(at point: NSPoint) -> LinePrefix? {
        guard ownedStorage.length > 0, let container = textContainer else { return nil }
        let p = NSPoint(x: point.x - textContainerOrigin.x, y: point.y - textContainerOrigin.y)
        let index = noteLayoutManager.characterIndex(for: p, in: container, fractionOfDistanceBetweenInsertionPoints: nil)
        let prefix = LineParser.parse(ownedStorage, paragraphContaining: index)
        guard let marker = prefix.marker, marker.isCheckbox,
              let box = noteLayoutManager.markerRect(for: prefix) else { return nil }
        return box.insetBy(dx: -4, dy: -4).contains(p) ? prefix : nil
    }

    @objc private func menuSentAction(_ notification: Notification) { settleNativeEdits() }

    @objc private func undoneOrRedone(_ notification: Notification) {
        guard let manager = notification.object as? UndoManager, manager === undoManager else { return }
        // What was left alone while the undo was under way, now it's done; and what it put
        // back stays collapsed if it was.
        pendingFoldReveal = false
        refreshFolds()
    }

    public override func keyDown(with event: NSEvent) {
        defer { settleNativeEdits() }
        // ⌥⌘⌫ deletes the lines with the caret, and everything nested under them.
        if event.keyCode == 51, event.modifierFlags.intersection(.deviceIndependentFlagsMask) == [.command, .option], isEditable {
            deleteLinesWithChildren(nil)
            return
        }
        // ⇧⏎ is Return to AppKit; here it breaks the line within its paragraph (U+2028), as in a table's cell.
        if event.keyCode == 36 || event.keyCode == 76, event.modifierFlags.intersection(.deviceIndependentFlagsMask) == .shift,
           !hasMarkedText(), isEditable {
            doCommand(by: #selector(insertLineBreak(_:)))
            return
        }
        super.keyDown(with: event)
    }

    /// Deletes every line the selection touches, with the lines nested under each, leaving
    /// the caret at the start of the line after them (or at the end of the line before, at
    /// the end of the note).
    @objc public func deleteLinesWithChildren(_ sender: Any?) {
        guard ns.length > 0 else { return }
        perform(.deleteLines, name: "Delete Lines")
    }

    public override func mouseDown(with event: NSEvent) {
        // A click puts away the tags on offer; typing more of the tag brings them back.
        if tagCompletion != nil { hideCompletionMenu() }
        let point = convert(event.locationInWindow, from: nil)
        if let sticky = stickyHeading(at: point) {
            // A stuck heading covers the text under it: only its chevron does anything.
            if event.modifierFlags.intersection([.shift, .command, .control]).isEmpty, stickyChevron(at: point) != nil {
                toggleStickyFold(sticky, recursive: event.modifierFlags.contains(.option))
            }
            return
        }
        if !event.modifierFlags.contains(.control), handleImageMouseDown(event, at: point) { return }
        if event.modifierFlags.intersection([.shift, .command, .control]).isEmpty, doneOf?.click(at: point) == true { return }
        if event.modifierFlags.intersection([.shift, .command, .control]).isEmpty, let header = doneHeader(at: point) {
            toggleFold(atParagraph: header.paragraph.location)
            return
        }
        if event.modifierFlags.intersection([.shift, .command, .control]).isEmpty, let section = ellipsis(at: point) {
            // Clicking the ellipsis opens what it stands for.
            toggleFold(atParagraph: section.paragraph.location, recursive: event.modifierFlags.contains(.option))
            return
        }
        if event.modifierFlags.intersection([.shift, .command, .option, .control]).isEmpty, event.clickCount == 1,
           let section = pastEllipsis(at: point) {
            window?.makeFirstResponder(self)
            placeCaretPastEllipsis(section)
            return
        }
        if event.modifierFlags.intersection([.shift, .command, .control]).isEmpty, let para = chevronParagraph(at: point) {
            toggleFold(atParagraph: para.location, recursive: event.modifierFlags.contains(.option))
            return
        }
        if isEditable, event.modifierFlags.intersection([.shift, .command, .option, .control]).isEmpty,
           let index = widgetArrow(at: point) {
            toggleWidgetDirection(at: index)
            return
        }
        if isEditable, event.modifierFlags.intersection([.shift, .command, .option, .control]).isEmpty,
           let label = numlistLabel(at: point) {
            showNumlistOptions(at: label.index, rect: label.rect)
            return
        }
        if event.modifierFlags.intersection([.shift, .command, .option, .control]).isEmpty, event.clickCount == 1,
           followTOC(at: point) {
            return
        }
        if event.modifierFlags.intersection([.shift, .command, .option, .control]).isEmpty,
           let chip = optionsChip(at: point) {
            showWidgetOptions(at: chip.index, rect: chip.rect)
            return
        }
        if !event.modifierFlags.contains(.control), !event.modifierFlags.contains(.shift), let location = mathAnswer(at: point) {
            selectAnswer(at: location)
            return
        }
        if isEditable, event.modifierFlags.intersection([.shift, .command, .control]).isEmpty,
           let prefix = checkboxParagraph(at: point) {
            toggleCheckboxes(at: [prefix], withChildren: event.modifierFlags.contains(.option))
            return
        }
        if isEditable, event.modifierFlags.intersection([.shift, .command, .option, .control]).isEmpty,
           let hit = stamp(at: point) {
            showStampEditor(at: hit.index)
            return
        }
        if !event.modifierFlags.contains(.control), event.clickCount == 1,
           let (_, attachment) = chip(at: point) {
            open(attachment.chip)
            return
        }
        // Clicking a tag picks its color.
        if event.modifierFlags.intersection([.shift, .command, .option, .control]).isEmpty, event.clickCount == 1,
           let (index, tag) = tag(at: point) {
            let rect = rect(forCharacterAt: index)
            TagColors.menu(for: tag.name).popUp(positioning: nil, at: NSPoint(x: rect.minX, y: rect.maxY + 4), in: self)
            return
        }
        // A plain click on a number math works with selects it, ready to be typed over.
        if isEditable, event.clickCount == 1, event.modifierFlags.intersection([.shift, .command, .option, .control]).isEmpty,
           let term = mathTerm(at: point) {
            let before = selectedRange()
            super.mouseDown(with: event)
            selectClickedTerm(term, selectionBefore: before)
            return
        }
        if isEditable, event.modifierFlags.intersection([.shift, .command, .option, .control]) == .command {
            addCursor(with: event)
            return
        }
        // AppKit's own click-and-drag tracking runs inside this call, until the button comes up.
        isTrackingClick = true
        super.mouseDown(with: event)
        isTrackingClick = false
        if event.modifierFlags.intersection([.shift, .command, .option, .control]).isEmpty { selectVariableEverywhere() }
    }

    private var showingHandCursor = false
    private var checkboxHoverArea: NSTrackingArea?

    /// Mouse-moved events come only from this view's own tracking area, so they stop at the
    /// edge of the visible text. (Window-wide mouse-moved events made NSTextView keep setting
    /// the I-beam even after the pointer left the note.)
    public override func updateTrackingAreas() {
        super.updateTrackingAreas()
        if let area = checkboxHoverArea { removeTrackingArea(area) }
        let area = NSTrackingArea(rect: .zero, options: [.mouseMoved, .mouseEnteredAndExited, .activeInKeyWindow, .inVisibleRect],
                                  owner: self, userInfo: nil)
        addTrackingArea(area)
        checkboxHoverArea = area
    }

    /// How far below the top of the visible text headings and frozen table rows stick: under a
    /// title bar that never hides. A bar showing for a moment covers them instead.
    var stickyInset: CGFloat = 0 {
        didSet {
            guard stickyInset != oldValue else { return }
            stickyHeadingView.refresh()
            for table in tableViews.values { table.updateStickiness() }
        }
    }

    /// Height of the strip along the top of the visible text that something else (the hover
    /// title bar) is covering. The pointer there is an arrow, not an I-beam.
    var coveredTopHeight: CGFloat = 0 {
        didSet {
            guard coveredTopHeight != oldValue, let window else { return }
            window.invalidateCursorRects(for: self)
            // Cursor rects only act when the pointer crosses into one, so a pointer already
            // inside the changed area (e.g. just below the bar as it hides) keeps the old
            // cursor until it leaves the window. Set the right one now.
            guard window.isKeyWindow else { return }
            let point = convert(window.mouseLocationOutsideOfEventStream, from: nil)
            guard visibleRect.contains(point) else { return }
            if !uncoveredRect.contains(point) {
                NSCursor.arrow.set()
            } else if !showingHandCursor {
                NSCursor.iBeam.set()
            }
        }
    }

    /// The visible part of the text not covered from above. (The view is flipped.)
    private var uncoveredRect: NSRect {
        var rect = visibleRect
        let cut = min(max(coveredTopHeight, 0), rect.height)
        rect.origin.y += cut
        rect.size.height -= cut
        return rect
    }

    public override func resetCursorRects() {
        guard coveredTopHeight > 0 else { return super.resetCursorRects() }
        addCursorRect(uncoveredRect, cursor: .iBeam)
    }

    public override func cursorUpdate(with event: NSEvent) {
        let point = convert(event.locationInWindow, from: nil)
        if coveredTopHeight > 0, !uncoveredRect.contains(point) {
            NSCursor.arrow.set()
        } else if readerContents.isOverRow(point) {
            NSCursor.pointingHand.set()
        } else {
            super.cursorUpdate(with: event)
        }
    }

    /// ⌘ over an edge of a table's image shows the cursor for cropping it straight away.
    public override func flagsChanged(with event: NSEvent) {
        super.flagsChanged(with: event)
        guard let window else { return }
        let point = convert(window.mouseLocationOutsideOfEventStream, from: nil)
        if let table = tableView(atPoint: point) { return table.refreshCursor(modifiers: event.modifierFlags) }
        // ⌥ turns the I-beam into the crosshair for selecting a block of text, but over a
        // checkbox, chevron or anything else that's clicked, the pointer stays a hand.
        if cropSession == nil, uncoveredRect.contains(point), isOverClickable(point) { NSCursor.pointingHand.set() }
    }

    /// Whether `point` is over something a click acts on (a checkbox, chevron, chip and so on),
    /// where the pointer is a hand.
    func isOverClickable(_ point: NSPoint) -> Bool {
        (isEditable && (checkboxParagraph(at: point) != nil || widgetArrow(at: point) != nil || optionsChip(at: point) != nil
                        || stamp(at: point) != nil || numlistLabel(at: point) != nil))
            || chip(at: point) != nil || chevronParagraph(at: point) != nil || stickyChevron(at: point) != nil
            || doneHeader(at: point) != nil
            || doneOf?.note.isEditable == true && (doneItemDelete(at: point) != nil || checkboxParagraph(at: point) != nil) || ellipsis(at: point) != nil || tocHeading(at: point) != nil
    }

    /// The collapsed section whose ellipsis is under `point`.
    func ellipsis(at point: NSPoint) -> (paragraph: NSRange, hidden: NSRange)? {
        ellipsisSections.first { ellipsisRect(forParagraph: $0.paragraph)?.insetBy(dx: -2, dy: -2).contains(point) == true }
    }

    /// The collapsed section whose line `point` is on, out past its ellipsis.
    func pastEllipsis(at point: NSPoint) -> (paragraph: NSRange, hidden: NSRange)? {
        ellipsisSections.first { section in
            guard let rect = ellipsisRect(forParagraph: section.paragraph) else { return false }
            let line = self.rect(forCharacterAt: LineParser.parse(ownedStorage, paragraphRange: section.paragraph).contentEnd)
            return point.x > rect.maxX + 2 && point.y >= line.minY && point.y < line.maxY
        }
    }

    public override func mouseMoved(with event: NSEvent) {
        // While cropping, the crop overlay sets the cursor.
        guard cropSession == nil else { return }
        let point = convert(event.locationInWindow, from: nil)
        // A table sets its own cursors.
        if uncoveredRect.contains(point), tableView(atPoint: point) != nil || checklistViews.values.contains(where: { !$0.isHidden && $0.frame.contains(point) }) {
            setHoveredChip(nil)
            showingHandCursor = false
            return
        }
        // The headings in the margin: a hand over each.
        if readerContents.isOverRow(point) {
            setHoveredChip(nil)
            NSCursor.pointingHand.set()
            showingHandCursor = true
            return
        }
        guard uncoveredRect.contains(point) else {
            setHoveredChip(nil)
            setHoveredSum(nil)
            setHoveredFold(nil)
            setHoveredDone(nil)
            setHoveredDoneItem(nil)
            if showingHandCursor { NSCursor.arrow.set() }
            showingHandCursor = false
            return
        }
        let hoveredChip = chip(at: point)
        setHoveredChip(hoveredChip?.0)
        let hoveredStamp = isEditable ? stamp(at: point) : nil
        setHoveredStamp(hoveredStamp?.attachment)
        setHoveredSum(widgetChip(at: point).flatMap { $0.block.kind == .sum ? $0 : nil })
        setHoveredFold(stickyHeading(at: point)?.paragraph ?? foldableParagraph(at: point))
        setHoveredDone(hoveredDoneSection(at: point))
        setHoveredDoneItem(doneItem(at: point)?.start)
        let overCheckbox = isOverClickable(point)
        var cursor: NSCursor? = overCheckbox ? .pointingHand : nil
        if let hit = image(at: point) {
            cursor = isEditable ? hit.edge?.cursor ?? .arrow : .arrow
        }
        if let cursor {
            cursor.set()
        } else if showingHandCursor {
            // Back over text: with ⌥ held, the crosshair for selecting a block of it.
            (event.modifierFlags.contains(.option) ? NSCursor.crosshair : NSCursor.iBeam).set()
        }
        showingHandCursor = cursor != nil
    }

    public override func mouseExited(with event: NSEvent) {
        super.mouseExited(with: event)
        setHoveredChip(nil)
        setHoveredStamp(nil)
        setHoveredSum(nil)
        setHoveredFold(nil)
        setHoveredDone(nil)
        setHoveredDoneItem(nil)
        if showingHandCursor { NSCursor.arrow.set() }
        showingHandCursor = false
    }

    /// Toggles `prefixes`' checkboxes. With `withChildren`, every checkbox nested under them
    /// (the following lines indented deeper) is set to the same new state.
    private func toggleCheckboxes(at prefixes: [LinePrefix], withChildren: Bool = false) {
        guard let first = prefixes.first(where: { $0.marker?.isCheckbox == true }) else { return }
        let checking = prefixes.contains { $0.marker == .unchecked }
        perform(.toggleChecked(nested: withChildren, at: prefixes.count == 1 ? UInt32(first.start) : nil), name: checking ? "Check" : "Uncheck")
    }

    // MARK: Format menu actions

    /// The lines every selection (⌘-clicked ones too) touches, each once, in order.
    private var selectedPrefixes: [LinePrefix] {
        let starts = Set(allSelectedRanges.flatMap { LineParser.paragraphStarts(ns, covering: $0) })
        return starts.sorted().map { LineParser.parse(ownedStorage, paragraphContaining: $0) }
    }

    @objc public func toggleChecked(_ sender: Any?) {
        if let table = editingTable { return table.setStyle(.toggleChecked(nested: false, at: nil), name: table.currentStyle.marker == .checked ? "Uncheck" : "Check") }
        let boxes = selectedPrefixes.filter { $0.marker?.isCheckbox == true }
        if boxes.isEmpty { NSSound.beep(); return }
        toggleCheckboxes(at: boxes)
    }

    /// Like `toggleChecked`, but also sets every checkbox nested under the toggled ones.
    @objc public func toggleCheckedWithChildren(_ sender: Any?) {
        let boxes = selectedPrefixes.filter { $0.marker?.isCheckbox == true }
        if boxes.isEmpty { NSSound.beep(); return }
        toggleCheckboxes(at: boxes, withChildren: true)
    }

    @objc public func toggleBulletList(_ sender: Any?) { toggleList(.bullet) }
    @objc public func toggleChecklist(_ sender: Any?) { toggleList(.unchecked) }

    /// Makes the selected lines quote lines, or plain lines again if they all are already.
    @objc public func toggleQuote(_ sender: Any?) { toggleList(.quote) }

    func toggleList(_ kind: Marker) {
        let input = kind.isCheckbox ? "checklist" : kind == .bullet ? "bullet" : kind == .quote ? "quote" : "numbered"
        let name = kind == .bullet ? "Bulleted List" : kind == .quote ? "Quote" : kind == .numbered ? "Numbered List" : "Checklist"
        if let table = editingTable {
            // A cell has no bullets or numbers.
            guard kind == .quote || kind.isCheckbox else { return NSSound.beep() }
            return table.setStyle(.toggleList(kind: input), name: name)
        }
        perform(.toggleList(kind: input), name: name)
    }

    @objc public func toggleBold(_ sender: Any?) { toggle(.stBold, actionName: "Bold") }
    @objc public func toggleItalic(_ sender: Any?) { toggle(.stItalic, actionName: "Italic") }
    @objc public func toggleStrikethrough(_ sender: Any?) { toggle(.stStrikethrough, actionName: "Strikethrough") }

    /// The formatting Clear Formatting takes off: everything set on the text itself rather than
    /// written into it, as code, headings, lists and quotes are.
    static let clearableKeys: [NSAttributedString.Key] = [.stBold, .stItalic, .stStrikethrough, .stHighlight]

    /// ⌘\: takes bold, italic, strikethrough and highlighting off the selection, or, with nothing
    /// selected, off whatever is typed next. Code, headings, lists, quotes and links stay.
    @objc public func clearFormatting(_ sender: Any?) {
        guard isEditable else { return }
        if let table = editingTable { return table.clearFormatting() }
        perform(.clearFormatting, name: "Clear Formatting")
        clearInlineTypingFormatting()
    }

    /// Whether Clear Formatting has anything to do: in the selection, or for what's typed next.
    var canClearFormatting: Bool {
        if let table = editingTable { return table.hasClearableFormatting }
        let ranges = allSelectedRanges.filter { $0.length > 0 }
        if ranges.isEmpty { return Self.clearableKeys.contains { typingAttributes[$0] != nil } }
        return hasClearableFormatting(in: ranges)
    }

    private func hasClearableFormatting(in ranges: [NSRange]) -> Bool {
        ranges.contains { range in
            Self.clearableKeys.contains { key in
                var found = false
                ownedStorage.enumerateAttribute(key, in: range, options: []) { value, _, stop in
                    if value != nil { found = true; stop.pointee = true }
                }
                return found
            }
        }
    }

    private func toggle(_ key: NSAttributedString.Key, actionName: String) {
        guard isEditable else { return }
        // In a table, it's the cell being edited, or the selected cells, that change.
        if let table = editingTable { return table.toggleFormat(key, actionName: actionName) }
        format(key == .stBold ? "bold" : key == .stItalic ? "italic" : "strikethrough", name: actionName)
    }

    /// Turns a kind of formatting on or off for the selection, or with a caret, for what's typed next.
    func format(_ kind: String, name: String) {
        // The core keeps what's typed next only for a caret where it was last told of one.
        let caret = !hasSelection
        if caret, isCaretInCodeBlock { return NSSound.beep() }
        perform(.toggleFormat(kind: kind), name: name)
        if caret { takeTypingKinds() }
    }

    private var isCaretInCodeBlock: Bool { isInCodeBlock(LineParser.parse(ownedStorage, paragraphContaining: selectedRange().location)) }

    /// Whether every character of text (ignoring markers, indentation and newlines) has `key`.
    func isApplied(_ key: NSAttributedString.Key, in ranges: [NSRange]) -> Bool {
        var sawText = false
        for range in ranges {
            for start in LineParser.paragraphStarts(ns, covering: range) {
                let content = LineParser.parse(ownedStorage, paragraphContaining: start).contentRange
                let overlap = NSIntersectionRange(content, range)
                guard overlap.length > 0 else { continue }
                sawText = true
                var all = true
                ownedStorage.enumerateAttribute(key, in: overlap, options: []) { value, _, stop in
                    if value == nil { all = false; stop.pointee = true }
                }
                if !all { return false }
            }
        }
        if sawText { return true }
        return ranges.allSatisfy { range in
            var all = true
            ownedStorage.enumerateAttribute(key, in: range, options: []) { value, _, stop in
                if value == nil { all = false; stop.pointee = true }
            }
            return all
        }
    }

    func isActive(_ key: NSAttributedString.Key) -> Bool {
        if let table = editingTable { return table.isFormatActive(key) }
        let selected = allSelectedRanges.filter { $0.length > 0 }
        if selected.isEmpty { return !isCaretInCode && typingAttributes[key] != nil }
        let ranges = selected.flatMap(textOutsideCode)
        return !ranges.isEmpty && isApplied(key, in: ranges)
    }

    /// Whether bold, italic and strikethrough can apply to the selection: some of it is outside
    /// code blocks. (Inline code they turn back into text.)
    var canStyleSelection: Bool {
        if let table = editingTable { return table.canFormatSelection }
        let selected = allSelectedRanges.filter { $0.length > 0 }
        if selected.isEmpty { return !isInCodeBlock(LineParser.parse(ownedStorage, paragraphContaining: selectedRange().location)) }
        let blocks = fencedBlocks
        return selected.contains { range in
            LineParser.paragraphStarts(ns, covering: range).contains { start in !blocks.contains { NSLocationInRange(start, $0) } }
        }
    }

    // MARK: Code

    /// Inline code spans and fenced blocks that overlap `range`.
    func codeRanges(overlapping range: NSRange) -> [NSRange] {
        var result = fencedBlocks.filter { NSIntersectionRange($0, range).length > 0 }
        for start in LineParser.paragraphStarts(ns, covering: range) {
            let prefix = LineParser.parse(ownedStorage, paragraphContaining: start)
            guard !isInCodeBlock(prefix) else { continue }
            result += CodeParser.inlineSpans(ns, in: prefix.contentRange).filter { NSIntersectionRange($0, range).length > 0 }
        }
        return result.sorted { $0.location < $1.location }
    }

    /// The parts of `range` that aren't code.
    func textOutsideCode(_ range: NSRange) -> [NSRange] {
        CodeParser.outside(codeRanges(overlapping: range), in: range)
    }

    var hasSelection: Bool { allSelectedRanges.contains { $0.length > 0 } }

    /// Whether toggling `key` now would turn it on: for a caret, always worth making room for;
    /// for a selection, unless all of its text outside code already has it.
    func isTurningOn(_ key: NSAttributedString.Key) -> Bool {
        let outside = allSelectedRanges.filter { $0.length > 0 }.flatMap(textOutsideCode)
        return !hasSelection || outside.isEmpty || !isApplied(key, in: outside)
    }

    /// Makes room for formatting where code is: inline code the selection touches loses its
    /// backticks, keeping the same text selected; a caret inside inline code steps out of it,
    /// before the opening backticks from its start, and past the closing ones from anywhere
    /// else. Fenced blocks stay.
    func leaveInlineCode() {
        guard selectedRanges.count == 1, !hasExtraCursors else { return }
        let sel = selectedRange()
        func ticks(at location: Int) -> Int {
            var n = 0
            while location + n < ns.length, ns.character(at: location + n) == 0x60 { n += 1 }
            return n
        }
        if sel.length == 0 {
            let prefix = LineParser.parse(ownedStorage, paragraphContaining: sel.location)
            guard !isInCodeBlock(prefix), let span = CodeParser.inlineSpans(ns, in: prefix.contentRange).first(where: {
                sel.location > $0.location && sel.location < NSMaxRange($0)
            }) else { return }
            // (Closing and reopening it at the caret can't work: the two sets of backticks
            // would meet and read as one longer run, keeping it all code.)
            let n = ticks(at: span.location)
            let target = sel.location <= span.location + n ? span.location : NSMaxRange(span)
            setSelectedRange(NSRange(location: target, length: 0))
            return
        }
        var spans: [NSRange] = []
        for start in LineParser.paragraphStarts(ns, covering: sel) {
            let prefix = LineParser.parse(ownedStorage, paragraphContaining: start)
            guard !isInCodeBlock(prefix) else { continue }
            spans += CodeParser.inlineSpans(ns, in: prefix.contentRange).filter { NSIntersectionRange($0, sel).length > 0 }
        }
        guard !spans.isEmpty else { return }
        var removed: [NSRange] = []
        for span in spans {
            let n = ticks(at: span.location)
            removed.append(NSRange(location: span.location, length: n))
            removed.append(NSRange(location: NSMaxRange(span) - n, length: n))
        }
        // Where a place in the text ends up once the backticks are gone.
        func mapped(_ p: Int) -> Int {
            p - removed.reduce(0) { $0 + max(0, min(p, NSMaxRange($1)) - $1.location) }
        }
        let start = mapped(sel.location), end = mapped(NSMaxRange(sel))
        applyEdits(removed.map { ($0, "") }, selection: NSRange(location: start, length: end - start), actionName: "Code")
    }

    /// Whether the caret is inside code, between its backticks or within a fenced block.
    var isCaretInCode: Bool {
        let caret = selectedRange().location
        return codeContaining(caret) != nil
    }

    /// The inline span or fenced block that a caret at `location` would type into.
    private func codeContaining(_ location: Int) -> NSRange? {
        let prefix = LineParser.parse(ownedStorage, paragraphContaining: location)
        if isInCodeBlock(prefix) {
            return fencedBlocks.first { NSLocationInRange(prefix.start, $0) }
        }
        return CodeParser.inlineSpans(ns, in: prefix.contentRange).first {
            location > $0.location && location < NSMaxRange($0)
        }
    }

    /// Whether the selection is inline code, inside one span. A code block is a text style, not code formatting.
    var isSelectionCode: Bool {
        if let table = editingTable { return table.isSelectionCode }
        let sel = selectedRange()
        guard !isInCodeBlock(LineParser.parse(ownedStorage, paragraphContaining: sel.location)),
              let code = codeContaining(sel.location) ?? codeContaining(sel.location + 1) else { return false }
        return sel.location >= code.location && NSMaxRange(sel) <= NSMaxRange(code)
    }

    /// Turns the selection into inline code, or back into text. Bold, italic and strikethrough are removed
    /// from text that becomes code. A selection across lines becomes a fenced block. In a code block there's
    /// no formatting: the text style picker takes the block away.
    @objc public func toggleCode(_ sender: Any?) {
        if isEditable, let table = editingTable { return table.toggleCode() }
        guard isEditable, canStyleSelection else { NSSound.beep(); return }
        perform(.toggleCode, name: "Code")
    }

    // MARK: Headings

    /// The heading level of the paragraph holding the caret (or the selection's first line).
    var currentHeadingLevel: Int {
        let prefix = LineParser.parse(ownedStorage, paragraphContaining: selectedRange().location)
        return isInCodeBlock(prefix) ? 0 : HeadingParser.level(ns, prefix)
    }

    /// What the title bar's text style picker offers, and shows for the caret's line.
    enum TextStyle: String, CaseIterable {
        case body = "Body", h1 = "H1", h2 = "H2", h3 = "H3", h4 = "H4", h5 = "H5", h6 = "H6", bullet = "Bullet", numlist = "Numbered List",
             checklist = "Checklist", codeBlock = "Code Block", quote = "Quote"

        /// What the title bar's button says while it's the line's style; the menu has the long names.
        var shortName: String {
            switch self {
            case .numlist: "Numlist"
            case .codeBlock: "Code"
            default: rawValue
            }
        }

        /// The heading level this style sets, or nil for anything but a heading.
        var headingLevel: Int? { rawValue.first == "H" ? Int(rawValue.dropFirst()) : nil }

        /// Whether a table's cell can have it.
        var fitsCell: Bool { ![.bullet, .numlist, .codeBlock].contains(self) }

        /// Whether a line of a checklist widget can have it.
        var fitsChecklist: Bool { [.body, .bullet, .checklist].contains(self) }
    }

    /// The text style of the caret's line (or the selection's first line).
    var currentTextStyle: TextStyle {
        if let style = editingTable?.currentStyle {
            return style.marker == .quote ? .quote : style.marker != nil ? .checklist : [.body, .h1, .h2, .h3, .h4, .h5, .h6][style.heading]
        }
        let prefix = linePrefix(containing: selectedRange().location)
        if isInCodeBlock(prefix) { return .codeBlock }
        switch prefix.marker {
        case .bullet: return .bullet
        case .numbered: return .numlist
        case .unchecked, .checked: return .checklist
        case .quote: return .quote
        case nil: return [.body, .h1, .h2, .h3, .h4, .h5, .h6][HeadingParser.level(ns, prefix)]
        }
    }

    /// Gives the selected lines `style`, by way of body text, so a heading doesn't become a bullet starting "# ".
    func applyTextStyle(_ style: TextStyle) {
        guard isEditable, style != currentTextStyle else { return }
        let names: [TextStyle: String] = [.body: "body", .bullet: "bullet", .numlist: "numbered", .checklist: "checklist", .codeBlock: "codeBlock", .quote: "quote"]
        let input = EditInput.setTextStyle(style: names[style] ?? "heading\(style.headingLevel!)")
        if let table = editingTable { return style.fitsCell ? table.setStyle(input, name: style.rawValue) : NSSound.beep() }
        perform(input, name: style.rawValue)
    }

    /// Puts the selected lines in a fenced code block, or takes the fences off the block the caret is in.
    @objc public func toggleCodeBlock(_ sender: Any?) {
        guard isEditable, editingTable == nil else { NSSound.beep(); return }
        perform(.toggleCodeBlock, name: "Code Block")
    }

    /// Menu and toolbar action: the sender's tag is the level, 0 for body text.
    @objc public func setHeading(_ sender: Any?) {
        let level = (sender as? NSMenuItem)?.tag ?? (sender as? NSControl)?.tag ?? 0
        applyHeading(level: level)
    }

    /// Makes every selected line a heading of `level` (0 for body text). Applying the level
    /// the lines already have turns them back into body text. List markers are replaced.
    public func applyHeading(level: Int) {
        guard (0...HeadingParser.maxLevel).contains(level) else { return }
        if let table = editingTable {
            return table.setStyle(.setHeading(level: UInt8(level)), name: level == 0 || table.currentStyle.heading == level ? "Body Text" : "Heading")
        }
        let prefixes = selectedPrefixes.filter { !isInCodeBlock($0) && !CodeParser.isFence(ns, $0) }
        guard !prefixes.isEmpty else { NSSound.beep(); return }
        let off = level == 0 || prefixes.allSatisfy { $0.heading == level }
        perform(.setHeading(level: UInt8(level)), name: off ? "Body Text" : "Heading")
    }

    public override func validateUserInterfaceItem(_ item: NSValidatedUserInterfaceItem) -> Bool {
        if item.action == #selector(copy(_:)), selectedAnswer != nil { return true }
        if hasExtraCursors, item.action == #selector(copy(_:)) || item.action == #selector(cut(_:)) {
            return !copyRanges.isEmpty && (item.action == #selector(copy(_:)) || isEditable)
        }
        return validateFormatItem(item) ?? super.validateUserInterfaceItem(item)
    }

    public override func validateMenuItem(_ item: NSMenuItem) -> Bool {
        if item.action == #selector(breakOutToNewNote(_:)) { return isEditable && !copyRanges.isEmpty }
        if item.action == #selector(copy(_:)), selectedAnswer != nil { return true }
        if hasExtraCursors, item.action == #selector(copy(_:)) || item.action == #selector(cut(_:)) {
            return !copyRanges.isEmpty && (item.action == #selector(copy(_:)) || isEditable)
        }
        return validateFormatItem(item) ?? super.validateMenuItem(item)
    }

    /// Where ⌘C puts a selected math answer. Checks swap in a private pasteboard.
    nonisolated(unsafe) static var answerPasteboard: NSPasteboard = .general

    /// With a math answer selected, copies the answer.
    public override func copy(_ sender: Any?) {
        if hasExtraCursors, selectedAnswer == nil {
            if !copyAtCursors(to: .general) { NSSound.beep() }
            return
        }
        guard let answer = selectedAnswerText else { return super.copy(sender) }
        let pboard = Self.answerPasteboard
        pboard.clearContents()
        pboard.setString(answer, forType: .string)
    }

    public override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        updateClipboardWatch()
        updateImageAnimation()
        readerContents.update()
    }

    /// The caret stays out of sight while an answer is selected. While bold is on it's thicker,
    /// while italic is on it leans like italic text does, while strikethrough is on a small ~
    /// crosses its middle, and while highlighting is on a dot of the highlight's color hangs from its foot.
    public override func drawInsertionPoint(in rect: NSRect, color: NSColor, turnedOn flag: Bool) {
        let on = flag && selectedAnswer == nil
        lastCaretWidth = rect.width
        // At the end of a collapsed line, the caret is drawn before its ellipsis, or after it
        // when it's just past it.
        if selectedRanges.count == 1, !hasExtraCursors, selectedRange().length == 0, !foldedRanges.isEmpty,
           let section = collapsedSection(endingAt: selectedRange().location),
           let ellipsis = ellipsisRect(forParagraph: section.paragraph) {
            let gap = Self.ellipsisGap(style.regular)
            var moved = rect
            moved.origin.x = caretPastEllipsis ? ellipsis.maxX + gap : ellipsis.minX - gap - rect.width / 2
            let shape = caretShape
            super.drawInsertionPoint(in: rect, color: color, turnedOn: false)
            caretOverlay.caret = on ? CaretOverlayView.Caret(rect: moved, color: color, bold: shape.bold, italic: shape.italic,
                                                             highlight: shape.highlight, strikethrough: shape.strikethrough) : nil
            return
        }
        extraCaretsView.textViewDrewCaret(in: rect, on: on)
        let shape = caretShape
        guard on, shape.isShaped else {
            caretOverlay.caret = nil
            return super.drawInsertionPoint(in: rect, color: color, turnedOn: on)
        }
        super.drawInsertionPoint(in: rect, color: color, turnedOn: false)
        caretOverlay.caret = CaretOverlayView.Caret(rect: rect, color: color, bold: shape.bold, italic: shape.italic,
                                                    highlight: shape.highlight, strikethrough: shape.strikethrough)
    }

    /// Whatever is typed next: bold, italic, highlighted, struck through, or any mix.
    struct CaretShape: Equatable {
        var bold = false
        var italic = false
        var highlight: HighlightColor?
        var strikethrough = false

        /// Whether the caret looks any different from a regular one.
        var isShaped: Bool { bold || italic || highlight != nil || strikethrough }
    }

    var caretShape: CaretShape {
        guard selectedRange().length == 0, selectedRanges.count == 1 else { return CaretShape() }
        let attrs = typingAttributes
        return CaretShape(bold: attrs[.stBold] != nil, italic: attrs[.stItalic] != nil,
                          highlight: (attrs[.stHighlight] as? String).flatMap(HighlightColor.init(rawValue:)),
                          strikethrough: attrs[.stStrikethrough] != nil)
    }

    /// How far an italic caret leans: about the slant of the system font's italic.
    static let caretSlant: CGFloat = 0.2

    /// The caret drawn in `rect` (a regular caret's rectangle, in this flipped view), made
    /// `boldening` points thicker when it's bold.
    /// How much thicker than a regular caret a bold one is.
    static let caretBoldening: CGFloat = 1.5

    static func caretPath(in rect: NSRect, bold: Bool, italic: Bool, boldening: CGFloat = caretBoldening) -> NSBezierPath {
        let regular = max(rect.width, 1)
        let width = bold ? regular + boldening : regular
        // The lean pivots on the caret's middle, so it stays centred on the gap between letters.
        let lean = italic ? rect.height * caretSlant / 2 : 0
        let x = rect.midX - width / 2
        let path = NSBezierPath()
        path.move(to: NSPoint(x: x + lean, y: rect.minY))
        path.line(to: NSPoint(x: x + lean + width, y: rect.minY))
        path.line(to: NSPoint(x: x - lean + width, y: rect.maxY))
        path.line(to: NSPoint(x: x - lean, y: rect.maxY))
        path.close()
        return path
    }

    /// The ~ across a struck-through caret in `rect`: one wave, centred on the caret's middle
    /// (which an italic caret's lean pivots on), and level however the caret leans. It's stroked
    /// at the caret's width, so it's thicker when the caret is bold.
    static func caretSquigglePath(in rect: NSRect, bold: Bool, boldening: CGFloat = caretBoldening) -> NSBezierPath {
        let width = rect.height * 0.5
        let rise = rect.height * 0.09
        let path = NSBezierPath()
        let steps = 24
        for step in 0...steps {
            let t = CGFloat(step) / CGFloat(steps)
            // Up then down, like a ~ (y grows downwards in this flipped view).
            let point = NSPoint(x: rect.midX - width / 2 + width * t, y: rect.midY - rise * sin(2 * .pi * t))
            step == 0 ? path.move(to: point) : path.line(to: point)
        }
        path.lineWidth = max(rect.width, 1) + (bold ? boldening : 0)
        path.lineCapStyle = .round
        path.lineJoinStyle = .round
        return path
    }

    /// How wide the dot under a highlighting caret is, border included.
    static let caretDotDiameter: CGFloat = 7

    /// The dot under a highlighting caret in `rect`: centred under the caret's foot (which an
    /// italic caret's lean moves left), its top border running into the caret so they read as one.
    static func caretDotRect(in rect: NSRect, italic: Bool) -> NSRect {
        let lean = italic ? rect.height * caretSlant / 2 : 0
        let border = max(rect.width, 1)
        let d = caretDotDiameter
        return NSRect(x: rect.midX - lean - d / 2, y: rect.maxY - border, width: d, height: d)
    }

    private func validateFormatItem(_ item: NSValidatedUserInterfaceItem) -> Bool? {
        // Bold, italic and code apply to the cell being edited, or the selected cells.
        if let table = editingTable, let valid = table.validateFormatItem(item) { return valid }
        guard let valid = validateNoteFormatItem(item) else { return nil }
        // A checklist widget has checklist lines, bullets and body text only.
        if checklist != nil, [#selector(setHeading(_:)), #selector(toggleNumberedList(_:)), #selector(toggleQuote(_:))].contains(item.action) { return false }
        // While a table's cell is being edited, the note's other formatting doesn't apply.
        return editingTable == nil && valid
    }

    private func validateNoteFormatItem(_ item: NSValidatedUserInterfaceItem) -> Bool? {
        if let valid = validateHighlightItem(item) { return valid }
        switch item.action {
        case #selector(toggleBold(_:)):
            (item as? NSMenuItem)?.state = isActive(.stBold) ? .on : .off
            return isEditable && canStyleSelection
        case #selector(toggleItalic(_:)):
            (item as? NSMenuItem)?.state = isActive(.stItalic) ? .on : .off
            return isEditable && canStyleSelection
        case #selector(clearFormatting(_:)):
            return isEditable && canClearFormatting
        case #selector(toggleStrikethrough(_:)):
            (item as? NSMenuItem)?.state = isActive(.stStrikethrough) ? .on : .off
            return isEditable && canStyleSelection
        case #selector(toggleCode(_:)):
            (item as? NSMenuItem)?.state = isSelectionCode ? .on : .off
            return isEditable && canStyleSelection
        case #selector(setHeading(_:)):
            if let menuItem = item as? NSMenuItem { menuItem.state = currentHeadingLevel == menuItem.tag ? .on : .off }
            return isEditable
        case #selector(toggleChecked(_:)), #selector(toggleCheckedWithChildren(_:)):
            return isEditable && selectedPrefixes.contains { $0.marker?.isCheckbox == true }
        case #selector(toggleChecklistWidget(_:)):
            (item as? NSMenuItem)?.title = checklist == nil ? "Make Checklist Widget" : "Dissolve Checklist Widget"
            return isEditable && (checklist != nil || selectedPrefixes.contains { $0.marker?.isCheckbox == true })
        case #selector(insertLink(_:)):
            return isEditable && !isSelectionInCode
        case #selector(showMathOperations(_:)):
            return mathOperationTarget != nil
        case #selector(paste(_:)) where isEditable && ImagePasteboard.hasImages(Self.imagePasteboard):
            return true
        case #selector(toggleQuote(_:)):
            (item as? NSMenuItem)?.state = isEditable && !selectedPrefixes.isEmpty
                && selectedPrefixes.allSatisfy { $0.isQuote && !isInCodeBlock($0) } ? .on : .off
            return isEditable
        // (Each pattern its own `where`: one after both applies to the second only.)
        case #selector(indentLines(_:)) where (item as? NSMenuItem)?.tag == MainMenu.arrowIndentTag,
             #selector(outdentLines(_:)) where (item as? NSMenuItem)?.tag == MainMenu.arrowIndentTag:
            return isEditable && Settings.shared.tabKey == .typesTab
        case #selector(toggleBulletList(_:)), #selector(toggleChecklist(_:)), #selector(toggleNumberedList(_:)),
             #selector(indentLines(_:)), #selector(outdentLines(_:)),
             #selector(moveLinesUp(_:)), #selector(moveLinesDown(_:)):
            return isEditable
        default:
            return nil
        }
    }

    // MARK: Link chips

    typealias ChipEditorPresenter = (NoteTextView, LinkChip, Bool, NSRect, @escaping (LinkChipEditor.Result?) -> Void) -> Void

    /// Shows the chip editor. Checks swap it out so no popover appears.
    nonisolated(unsafe) static var presentChipEditor: ChipEditorPresenter = { view, chip, isNew, rect, finish in
        view.chipPopover = LinkChipEditor.show(for: chip, isNew: isNew, relativeTo: rect, of: view,
                                               suggestions: { [weak view] in view?.linkSuggestions() ?? [] },
                                               openAddress: { [weak view] address in view?.open(LinkChip(url: address)) },
                                               onFinish: finish)
    }

    /// Where ⌘K looks for an address to start the new chip with.
    nonisolated(unsafe) static var linkPasteboard: NSPasteboard = .general

    private var chipPopover: NSPopover?
    private weak var hoveredChip: LinkChipAttachment?

    /// Whether the caret, or any part of the selection, is code.
    var isSelectionInCode: Bool {
        let sel = selectedRange()
        return sel.length == 0 ? isCaretInCode : !codeRanges(overlapping: sel).isEmpty
    }

    /// The attachment of type `A` whose character is under `point` (view coordinates): its
    /// character and glyph index, and the rect of its glyph, in view coordinates. It may be
    /// smaller than that rect: callers check what's really been hit.
    func attachment<A: NSTextAttachment>(_: A.Type, at point: NSPoint) -> (index: Int, glyph: Int, attachment: A, rect: NSRect)? {
        guard ownedStorage.length > 0, let container = textContainer else { return nil }
        let p = NSPoint(x: point.x - textContainerOrigin.x, y: point.y - textContainerOrigin.y)
        let glyph = noteLayoutManager.glyphIndex(for: p, in: container, fractionOfDistanceThroughGlyph: nil)
        guard glyph < noteLayoutManager.numberOfGlyphs else { return nil }
        let index = noteLayoutManager.characterIndexForGlyph(at: glyph)
        guard index < ownedStorage.length,
              let attachment = ownedStorage.attribute(.attachment, at: index, effectiveRange: nil) as? A else { return nil }
        let rect = noteLayoutManager.boundingRect(forGlyphRange: NSRange(location: glyph, length: 1), in: container)
            .offsetBy(dx: textContainerOrigin.x, dy: textContainerOrigin.y)
        return (index, glyph, attachment, rect)
    }

    /// The chip drawn under `point` (in view coordinates), with its character index.
    func chip(at point: NSPoint) -> (Int, LinkChipAttachment)? {
        guard let hit = attachment(LinkChipAttachment.self, at: point), hit.rect.contains(point) else { return nil }
        return (hit.index, hit.attachment)
    }

    /// Where the character at `index` is drawn, in view coordinates.
    func rect(forCharacterAt index: Int) -> NSRect {
        guard let container = textContainer else { return .zero }
        let glyphs = noteLayoutManager.glyphRange(forCharacterRange: NSRange(location: index, length: 1), actualCharacterRange: nil)
        return noteLayoutManager.boundingRect(forGlyphRange: glyphs, in: container)
            .offsetBy(dx: textContainerOrigin.x, dy: textContainerOrigin.y)
    }

    /// The character index of `chip`, if it's still in the text.
    func location(of chip: LinkChip) -> Int? { ownedStorage.location(of: LinkChipAttachment.self) { $0.chip === chip } }

    private func redraw(_ chip: LinkChip, relayout: Bool) {
        guard let index = location(of: chip) else { return }
        let range = NSRange(location: index, length: 1)
        if relayout { noteLayoutManager.invalidateLayout(forCharacterRange: range, actualCharacterRange: nil) }
        noteLayoutManager.invalidateDisplay(forCharacterRange: range)
    }

    private func setHoveredChip(_ index: Int?) {
        let attachment = index.flatMap { ownedStorage.attribute(.attachment, at: $0, effectiveRange: nil) as? LinkChipAttachment }
        guard attachment !== hoveredChip else { return }
        for (candidate, on) in [(hoveredChip, false), (attachment, true)] {
            guard let candidate, let cell = candidate.attachmentCell as? LinkChipCell else { continue }
            cell.isHovered = on
            redraw(candidate.chip, relayout: false)
        }
        hoveredChip = attachment
        toolTip = attachment?.chip.url
    }

    func open(_ chip: LinkChip) {
        if let target = NoteLinkTarget(chip.url) { return follow(target) }
        guard !chip.url.isEmpty, let url = URL(string: chip.url) else { NSSound.beep(); return }
        NSWorkspace.shared.open(url)
    }

    /// ⌘K: makes a new chip at the caret and opens its editor, starting from the address on the
    /// clipboard if there is one. Selected text becomes the title (or the address, if it is one).
    /// With just a chip selected, edits that chip.
    @objc public func insertLink(_ sender: Any?) {
        guard isEditable, selectedRanges.count == 1, !isSelectionInCode else { NSSound.beep(); return }
        let sel = selectedRange()
        if sel.length == 1,
           let attachment = ownedStorage.attribute(.attachment, at: sel.location, effectiveRange: nil) as? LinkChipAttachment {
            editChip(attachment, at: sel.location, isNew: false)
            return
        }
        var url = Self.linkPasteboard.string(forType: .string).flatMap(LinkChip.webURL(in:))?.absoluteString ?? ""
        var title = ""
        if sel.length > 0 {
            let selected = ns.substring(with: sel).replacingOccurrences(of: "\u{FFFC}", with: "")
            if let typed = LinkChip.webURL(in: selected) {
                url = typed.absoluteString
            } else if !selected.contains(where: \.isNewline) {
                title = selected.trimmingCharacters(in: .whitespaces)
            }
        }
        let chip = LinkChip(url: url, title: title)
        let replacement = LinkChipAttachment.string(for: chip, attributes: attributesForInsertion(at: sel))
        var inserted = false
        asSeparateUndoStep {
            guard shouldChangeText(in: sel, replacementString: replacement.string) else { return }
            ownedStorage.replaceCharacters(in: sel, with: replacement)
            didChangeText()
            undoManager?.setActionName(Self.insertLinkActionName)
            setSelectedRange(NSRange(location: sel.location + 1, length: 0))
            inserted = true
        }
        guard inserted, let attachment = ownedStorage.attribute(.attachment, at: sel.location, effectiveRange: nil)
                as? LinkChipAttachment else { return }
        editChip(attachment, at: sel.location, isNew: true)
    }

    static let insertLinkActionName = "Insert Link"

    func editChip(_ attachment: LinkChipAttachment, at index: Int, isNew: Bool) {
        guard isEditable else { return }
        // Right-clicking a chip in another note doesn't focus that note, so bring it forward
        // first; otherwise the popover can open behind the note that was in front.
        if let window, !window.isKeyWindow || window.firstResponder !== self {
            if !NSApp.isActive { NSApp.activate() }
            window.makeKeyAndOrderFront(nil)
            window.makeFirstResponder(self)
        }
        scrollRangeToVisible(NSRange(location: index, length: 1))
        Self.presentChipEditor(self, attachment.chip, isNew, rect(forCharacterAt: index)) { [weak self] result in
            self?.chipPopover = nil
            self?.finishEditing(attachment, isNew: isNew, result: result)
        }
    }

    /// Applies what was done in the chip editor. A new chip is filled in place, so a single
    /// undo removes it; changes to an existing chip are their own undoable step.
    func finishEditing(_ attachment: LinkChipAttachment, isNew: Bool, result: LinkChipEditor.Result?) {
        let old = attachment.chip
        guard let index = location(of: old) else { return }
        guard let result, !result.url.isEmpty else {
            // Escape on a new chip, or an emptied address: the chip goes.
            if isNew || result != nil { removeChip(at: index, undoingInsert: isNew) }
            return
        }
        let urlChanged = result.url != old.url
        var title = result.title
        // A title that came from the old page is looked up again for the new one.
        if urlChanged && !isNew && title == old.title { title = "" }
        var icon = result.iconEdited ? result.icon.flatMap(LinkChip.thumbnail) : old.icon
        if urlChanged && !result.iconEdited { icon = nil }
        let lookUpTitle = title.isEmpty
        let lookUpIcon = icon == nil && (urlChanged || result.iconEdited || isNew)

        let target: LinkChip
        if isNew {
            old.url = result.url
            old.title = title
            old.icon = icon
            target = old
            redraw(old, relayout: true)
            onChipChange?()
        } else {
            guard urlChanged || title != old.title || result.iconEdited else { return }
            target = LinkChip(url: result.url, title: title, icon: icon)
            let range = NSRange(location: index, length: 1)
            let attrs = Self.withoutDerivedKeys(ownedStorage.attributes(at: index, effectiveRange: nil))
            let replacement = LinkChipAttachment.string(for: target, attributes: attrs)
            asSeparateUndoStep {
                guard shouldChangeText(in: range, replacementString: replacement.string) else { return }
                ownedStorage.replaceCharacters(in: range, with: replacement)
                didChangeText()
                undoManager?.setActionName("Edit Link")
            }
        }
        if lookUpTitle || lookUpIcon { lookUp(target, title: lookUpTitle, icon: lookUpIcon) }
    }

    private func removeChip(at index: Int, undoingInsert: Bool) {
        if undoingInsert, let undo = undoManager, undo.canUndo, undo.undoActionName == Self.insertLinkActionName {
            undo.undo()
            return
        }
        applyEdits([(NSRange(location: index, length: 1), "")], selection: NSRange(location: index, length: 0),
                   actionName: "Remove Link")
    }

    /// Fills in a chip's missing title and icon from its page, when they arrive.
    func lookUp(_ chip: LinkChip, title: Bool, icon: Bool) {
        let requested = chip.url
        guard let url = URL(string: requested), ["http", "https"].contains(url.scheme?.lowercased() ?? "") else { return }
        LinkMetadata.fetch(url) { [weak self] result in
            guard chip.url == requested else { return }
            var changed = false
            if title, chip.title.isEmpty,
               let found = result.title?.trimmingCharacters(in: .whitespacesAndNewlines), !found.isEmpty {
                chip.title = found
                changed = true
            }
            if icon, chip.icon == nil, let found = result.icon.flatMap(LinkChip.thumbnail) {
                chip.icon = found
                changed = true
            }
            guard changed, let self, self.location(of: chip) != nil else { return }
            self.redraw(chip, relayout: true)
            self.onChipChange?()
        }
    }

    // MARK: Pasteboard

    public override var writablePasteboardTypes: [NSPasteboard.PasteboardType] {
        [NoteDocument.noteFragmentType, .rtf, .string]
    }

    /// Everything selected, at every cursor, each selected range on a line of its own.
    var selectedFragment: NSAttributedString {
        let joined = NSMutableAttributedString()
        for (i, range) in copyRanges.enumerated() {
            if i > 0 { joined.append(NSAttributedString(string: "\n")) }
            joined.append(styledFragment(range))
        }
        return joined
    }

    /// What's in `range`, each line with its style. A line copied only in part is body text, unless the copy takes
    /// its text from the start to the end of it (or beyond), when it's still a heading, say, when pasted.
    func styledFragment(_ range: NSRange) -> NSAttributedString {
        let out = NSMutableAttributedString(attributedString: ownedStorage.attributedSubstring(from: range))
        let fragment = out.string as NSString
        for para in fragment.paragraphs() {
            let source = para.location + range.location
            let start = ns.paragraphRange(for: NSRange(location: source, length: 0)).location
            let prefix = linePrefix(containing: source)
            let whole = source <= prefix.contentStart && NSMaxRange(range) >= prefix.contentEnd
            out.addAttribute(.stLineStyle, value: whole ? ownedStorage.lineStyle(atParagraph: start) ?? .body : LineStyleValue.body, range: para)
            // A numbered item copied out of a list keeps its number, for other apps (`markdownExport`).
            if whole, let number = numlistItems[start]?.number, para.length > 0 {
                out.addAttribute(.stNumlistNumber, value: number, range: NSRange(location: para.location, length: 1))
            }
        }
        return out
    }

    public override func writeSelection(to pboard: NSPasteboard, type: NSPasteboard.PasteboardType) -> Bool {
        let joined = selectedFragment
        guard joined.length > 0 else { return false }
        // Tags go to other apps as their text; Goby's own format keeps them tags.
        let selection = NoteDocument.expandingTags(joined)
        switch type {
        case NoteDocument.noteFragmentType:
            guard let data = NoteDocument.fragmentData(for: joined) else { return false }
            return pboard.setData(data, forType: type)
        case .string:
            let exported = NoteDocument.markdownExport(NoteDocument.flatteningChips(
                NoteDocument.forOtherApps(NoteDocument.markingHighlights(selection))))
            return pboard.setString(exported.string, forType: .string)
        case .rtf:
            let exported = NoteDocument.markdownExport(NoteDocument.linkingChips(NoteDocument.forOtherApps(selection)))
            guard let data = NoteDocument.rtfData(for: exported, fontSize: style.fontSize) else { return false }
            return pboard.setData(data, forType: .rtf)
        default:
            return false
        }
    }

    /// A lone image copied as part of the text is also put on the pasteboard as itself.
    public override func writeSelection(to pboard: NSPasteboard, types: [NSPasteboard.PasteboardType]) -> Bool {
        guard super.writeSelection(to: pboard, types: types) else { return false }
        if let (_, attachment) = selectedImage {
            writeImage(attachment.block, to: pboard, clearing: false)
        } else if case let fragment = selectedFragment,
                  Self.imageBlocks(in: fragment).count > 1, Self.isOnlyImages(fragment) {
            // Several images: each is an item of its own, as when they're dragged, so other
            // apps get every one.
            let items = Self.dragItems(for: fragment, fontSize: style.fontSize)
            pboard.clearContents()
            pboard.writeObjects(items)
        }
        return true
    }

    public override func paste(_ sender: Any?) {
        if hasExtraCursors {
            if pasteAtCursors(from: .general) { return }
            clearExtraCursors()
        }
        if !pasteImages(from: Self.imagePasteboard) { super.paste(sender) }
    }

    /// Plain Copy, ⇧⌘C: the selection as plain text, without Markdown or rich text: tags, chips, widgets
    /// and stamps spelled out, and line breaks within a line as new lines.
    @objc public func plainCopy(_ sender: Any?) { plainCopy(to: .general) }

    func plainCopy(to pboard: NSPasteboard) {
        let selection = selectedFragment
        guard selection.length > 0 else { return NSSound.beep() }
        let text = NoteDocument.flatteningChips(NoteDocument.forOtherApps(NoteDocument.expandingTags(selection))).string
        pboard.clearContents()
        pboard.setString(text.replacingOccurrences(of: "\u{2028}", with: "\n"), forType: .string)
    }

    /// Plain Paste, ⇧⌘V: the clipboard's plain text, exactly as it is: no bold or highlighting from it or from
    /// the caret, and no chips, stamps, widgets, tables or tags made from it.
    @objc public func pasteAsIs(_ sender: Any?) { pasteAsIs(from: .general) }

    func pasteAsIs(from pboard: NSPasteboard) {
        guard isEditable, let string = pboard.string(forType: .string) else { return }
        let incoming = NoteDocument.sanitized(NSAttributedString(string: string))
        perform(.paste(text: incoming.string, plain: true), name: "Paste")
    }

    /// Image types come last, so text is preferred when both are there. (They're readable so
    /// images can be dropped in.)
    public override var readablePasteboardTypes: [NSPasteboard.PasteboardType] {
        NoteDocument.readableTypes + ImagePasteboard.dragTypes
    }

    public override func readSelection(from pboard: NSPasteboard, type: NSPasteboard.PasteboardType) -> Bool {
        guard isEditable else { return false }
        // A drop puts the caret where the images go. (A paste of images never gets here.)
        if type != NoteDocument.noteFragmentType, dropImages(from: pboard, at: rangeForUserTextChange.location) { return true }
        guard let incoming = NoteDocument.read(from: pboard, type: type) else { return false }
        // Nothing but images: each goes on a line of its own, as a pasted image does.
        let blocks = Self.imageBlocks(in: incoming)
        if !blocks.isEmpty, Self.isOnlyImages(incoming) {
            insertImages(blocks, actionName: blocks.count == 1 ? "Paste Image" : "Paste Images")
            return true
        }
        if type == .string {
            // Plain text picks up the current bold/italic/strikethrough/highlight, like typing would.
            let range = NSRange(location: 0, length: incoming.length)
            for key in [NSAttributedString.Key.stBold, .stItalic, .stStrikethrough] where typingAttributes[key] != nil {
                incoming.addAttribute(key, value: true, range: range)
            }
            if let highlight = typingAttributes[.stHighlight], !isSelectionInCode {
                incoming.addAttribute(.stHighlight, value: highlight, range: range)
            }
        }
        insertPasted(incoming, isNote: type == NoteDocument.noteFragmentType)
        return true
    }

    /// Pastes at every cursor: Goby's own text as it is (`isNote`), or another app's, whose Markdown the core reads.
    /// Text of several lines is shared out among several cursors.
    func insertPasted(_ incoming: NSMutableAttributedString, isNote: Bool = false) {
        if !isNote, !isSelectionInCode {
            // Web addresses become chips. (These know the titles of other notes, and the format stamps are shown in.)
            NoteDocument.makeChips(in: incoming)
            NoteDocument.makeStamps(in: incoming)
        }
        let json = Self.noteJSON(incoming)
        lookingUpNewChips(!isNote) { perform(isNote ? .pasteNote(note: json) : .pasteRich(note: json), name: "Paste") }
        scrollRangeToVisible(selectedRange())
    }

    /// Looks up the pages of the chips `paste` makes.
    func lookingUpNewChips(_ wanted: Bool = true, _ paste: () -> Void) {
        let chips = { self.ownedStorage.attachments(LinkChipAttachment.self).map(\.attachment.chip) }
        let before = wanted ? Set(chips().map(ObjectIdentifier.init) + tableAttachments.map { ObjectIdentifier($0.1.block) }) : []
        paste()
        guard wanted else { return }
        for chip in chips() where !before.contains(ObjectIdentifier(chip)) { lookUp(chip, title: chip.title.isEmpty, icon: true) }
        for (_, attachment) in tableAttachments where !before.contains(ObjectIdentifier(attachment.block)) {
            positionTables()
            tableView(for: attachment.block)?.lookUpMissing(in: attachment.block.content.allLinks)
        }
    }

    /// `s`, text from another app, as it's pasted: its Markdown made structure.
    func imported(_ s: NSAttributedString, firstLine: FirstLine) -> NSMutableAttributedString {
        guard let note = try? NoteStore.decoder.decode(Note.self, from: Data(core.imported(note: Self.noteJSON(s), firstLine: firstLine).utf8))
        else { return NSMutableAttributedString(attributedString: s) }
        return NoteDocument.attributedString(note)
    }

    // MARK: Context menu

    public override func menu(for event: NSEvent) -> NSMenu? {
        // The image menu is shown here rather than returned, so AppKit doesn't add the text
        // view's AutoFill and Services items to it.
        if let menu = imageMenu(for: event) {
            menu.popUp(positioning: nil, at: convert(event.locationInWindow, from: nil), in: self)
            return nil
        }
        if let menu = stampMenu(for: event) {
            menu.popUp(positioning: nil, at: convert(event.locationInWindow, from: nil), in: self)
            return nil
        }
        // Right-clicking a chip edits it instead.
        if isEditable, let (index, attachment) = chip(at: convert(event.locationInWindow, from: nil)) {
            DispatchQueue.main.async { [weak self] in self?.editChip(attachment, at: index, isNew: false) }
            return nil
        }
        guard let menu = super.menu(for: event) else { return nil }
        addHeadingLinkItem(to: menu, for: event)
        if isEditable, !copyRanges.isEmpty {
            let item = NSMenuItem(title: "Break Out to New Note", action: #selector(breakOutToNewNote(_:)), keyEquivalent: "")
            item.target = self
            menu.insertItem(item, at: 0)
        }
        let format = isEditable ? MainMenu.contextFormatMenu(target: self, highlightColors: contextHighlightColorMenu(for: event)) : nil
        let clear = MainMenu.clearFormattingItem()
        clear.target = self
        Self.putFormatMenu(format, atTopOf: menu, followedBy: [clear])
        return menu
    }

    /// Puts `format` at the top of a text view's right-click menu, in place of AppKit's Font
    /// submenu (which goes even when there's no `format`, as when the text can't be edited).
    /// `extras` go just after it, before the separator.
    static func putFormatMenu(_ format: NSMenu?, atTopOf menu: NSMenu, followedBy extras: [NSMenuItem] = []) {
        let unwanted: Set<Selector> = [
            #selector(NSFontManager.orderFrontFontPanel(_:)),
            #selector(NSTextView.changeLayoutOrientation(_:)),
        ]
        for item in menu.items.reversed() {
            if let submenu = item.submenu, submenu.items.contains(where: { $0.action.map(unwanted.contains) ?? false }) {
                menu.removeItem(item)
            }
        }
        // No doubled separators where the Font submenu was.
        var previous: NSMenuItem?
        for item in menu.items {
            if item.isSeparatorItem, previous == nil || previous!.isSeparatorItem { menu.removeItem(item) } else { previous = item }
        }
        if let last = menu.items.last, last.isSeparatorItem { menu.removeItem(last) }
        guard let format else { return }
        let item = NSMenuItem(title: "Format", action: nil, keyEquivalent: "")
        item.submenu = format
        menu.insertItem(item, at: 0)
        for (i, extra) in extras.enumerated() { menu.insertItem(extra, at: i + 1) }
        if menu.items.count > extras.count + 1 { menu.insertItem(.separator(), at: extras.count + 1) }
    }
}

/// Draws the caret while bold, italic, strikethrough or highlighting is on, over the text and its margins. The text view
/// says where and when (as the caret blinks); this view just shows it.
final class CaretOverlayView: NSView {
    struct Caret: Equatable {
        var rect: NSRect
        var color: NSColor
        var bold: Bool
        var italic: Bool
        var highlight: HighlightColor?
        var strikethrough = false
        /// How much thicker it is when bold.
        var boldening: CGFloat = NoteTextView.caretBoldening
    }

    var caret: Caret? {
        didSet {
            guard caret != oldValue else { return }
            if let old = oldValue { setNeedsDisplay(area(of: old)) }
            if let caret { setNeedsDisplay(area(of: caret)) }
        }
    }

    override var isFlipped: Bool { true }
    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    private func area(of caret: Caret) -> NSRect {
        var area = NoteTextView.caretPath(in: caret.rect, bold: caret.bold, italic: caret.italic, boldening: caret.boldening).bounds
        if caret.highlight != nil { area = area.union(NoteTextView.caretDotRect(in: caret.rect, italic: caret.italic)) }
        if caret.strikethrough {
            let squiggle = NoteTextView.caretSquigglePath(in: caret.rect, bold: caret.bold, boldening: caret.boldening)
            area = area.union(squiggle.bounds.insetBy(dx: -squiggle.lineWidth, dy: -squiggle.lineWidth))
        }
        return area.insetBy(dx: -2, dy: -2)
    }

    override func draw(_ dirtyRect: NSRect) {
        // Only while the note's text has the keyboard, in case the caret stopped without saying so.
        guard let caret, let window, window.isKeyWindow, window.firstResponder === superview else { return }
        let note = superview as? NoteTextView ?? (superview as? TableCellEditor)?.table?.textView
        Self.draw(caret, paper: note?.palette.paper ?? Theme.paper, dark: Theme.isDark(effectiveAppearance))
    }

    /// Draws `caret` into the current context, on a note of color `paper`.
    static func draw(_ caret: Caret, paper: NSColor, dark: Bool) {
        caret.color.setFill()
        NoteTextView.caretPath(in: caret.rect, bold: caret.bold, italic: caret.italic, boldening: caret.boldening).fill()
        if caret.strikethrough {
            caret.color.setStroke()
            NoteTextView.caretSquigglePath(in: caret.rect, bold: caret.bold, boldening: caret.boldening).stroke()
        }
        guard let highlight = caret.highlight, let context = NSGraphicsContext.current else { return }
        // Bordered at a regular caret's width, even when the caret itself is bold.
        let border = max(caret.rect.width, 1)
        let dot = NSBezierPath(ovalIn: NoteTextView.caretDotRect(in: caret.rect, italic: caret.italic)
            .insetBy(dx: border / 2, dy: border / 2))
        // Inked onto paper as highlights are, rather than over whatever's under the dot.
        paper.setFill()
        dot.fill()
        context.saveGraphicsState()
        if !dark { context.compositingOperation = .multiply }
        highlight.fill.setFill()
        dot.fill()
        context.restoreGraphicsState()
        dot.lineWidth = border
        caret.color.setStroke()
        dot.stroke()
    }
}
