import AppKit
import GobyRust
import GobyCore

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
                                            widgetAliases: [])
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
    /// The view has made an edit that's still to be settled (`settleNativeEdits`).
    var settlingScheduled = false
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
        hoveredDoneItem = nil
        clearExtraCursors()
        headingCache = nil
        refreshFolds()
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
    /// Whether the edit last restyled was a text edit.
    private(set) var lastEditWasText = false

    public func textStorage(_ textStorage: NSTextStorage, didProcessEditing editedMask: NSTextStorageEditActions,
                            range editedRange: NSRange, changeInLength delta: Int) {
        (foldedRangesCache, foldSectionsCache, noteAttachmentsCache) = (nil, nil, nil)
        mirrorEdit(editedMask, range: editedRange, delta: delta)
        if editedMask.contains(.editedCharacters) { textDidChangeUnderCursors(editedRange: editedRange, delta: delta) }
        guard !isRestyling else { return }
        if !isApplyingCore, composing == nil { noteNativeEdit(editedRange, delta: delta) }
        let textEdit = editedMask.contains(.editedCharacters) ? confirmTextEdit(editedRange: editedRange, delta: delta) : nil
        // A text edit only moves what's after it.
        if textEdit != nil, pendingRestyle == nil { shiftForTextEdit(at: editedRange.location, by: delta) }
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
        // (code blocks, folds, numbering) alone.
        let textEdit = settledTextEdit(pendingTextEdit)
        pendingTextEdit = nil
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
                    .stNumberHighlight, .stMathAnswer, .stMathAnswerRoom, .stEllipsisRoom, .stMathTerm, .stCollapsed, .stFolded, .kern, .stIndentShift] { attrs[key] = nil }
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
    var selectedPrefixes: [LinePrefix] {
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

    // MARK: Link chips

    var chipPopover: NSPopover?
    weak var hoveredChip: LinkChipAttachment?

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
