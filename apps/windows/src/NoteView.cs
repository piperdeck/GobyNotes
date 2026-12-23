using System.Text.Json;
using System.Windows;
using System.Windows.Documents;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Threading;
using ICSharpCode.AvalonEdit;
using ICSharpCode.AvalonEdit.Document;
using ICSharpCode.AvalonEdit.Editing;
using ICSharpCode.AvalonEdit.Rendering;
using uniffi.goby_core;

namespace Goby;

/// A note's text, edited through the core (specs/old/edit-api.md). The core owns the note: this view sends it what the
/// person typed or pressed, with the selection, and applies the changes it gives back. Nothing else changes the document;
/// if something does, the view is shown again from the core.
sealed class NoteView : TextEditor {
    // shortcut: the defaults, until there are settings.
    internal static readonly EditSettings Settings = new(["(", "[", "{", "<", "\"", "'", "`"], null, false, [], "", [], false);

    internal NoteEditor Core { get; private set; }
    internal Look Look { get; }
    /// A table's cell: its edits go into the note through the table.
    readonly TableView? _table;
    readonly bool _ownsLook;

    // Beside the text, and as long as it: each character's look (none: plain), and each line's.
    // shortcut: plain lists, so typing at the top of a note moves everything after it; a few microseconds at 44,000 characters.
    readonly List<CharLook?> _chars = [];
    readonly List<LineLook> _lines = [];
    /// By line, from 0.
    readonly Dictionary<int, string> _labels = [];
    readonly HashSet<int> _foldable = [];
    readonly Dictionary<int, WidgetDisplay> _widgets = [];
    readonly List<(int Start, int End, CollapsedLineSection? Lines)> _folds = [];
    readonly Dictionary<int, TableView> _tables = [];
    NoteStructure? _structure;
    bool _applying;

    internal NoteView(NoteEditor core, double size) : this(core, new Look(size), null) { }

    internal NoteView(NoteEditor core, Look look, TableView? table) {
        (Core, Look, _table, _ownsLook) = (core, look, table, table is null);
        FontFamily = Look.Regular.FontFamily;
        FontSize = look.Size(0);
        WordWrap = true;
        Background = Brushes.Transparent;
        BorderThickness = new Thickness(0);
        HorizontalScrollBarVisibility = System.Windows.Controls.ScrollBarVisibility.Disabled;
        VerticalScrollBarVisibility = table is null ? System.Windows.Controls.ScrollBarVisibility.Auto : System.Windows.Controls.ScrollBarVisibility.Disabled;
        Options.EnableHyperlinks = Options.EnableEmailHyperlinks = Options.EnableTextDragDrop = Options.EnableRectangularSelection = false;
        Options.CutCopyWholeLine = Options.AllowScrollBelowDocument = false;
        Options.InheritWordWrapIndentation = true;
        Options.IndentationSize = 6;
        // Undo is the core's.
        Document.UndoStack.SizeLimit = 0;
        var text = TextArea.TextView;
        text.ElementGenerators.Clear();
        text.ElementGenerators.Add(new IndentGenerator(this));
        text.ElementGenerators.Add(new ObjectGenerator(this));
        text.ElementGenerators.Add(new FoldGenerator(this));
        text.ElementGenerators.Add(new LineBreakGenerator());
        text.LineTransformers.Add(new Styler(this));
        text.BackgroundRenderers.Add(new QuoteBars(this));
        if (table is null) {
            text.Margin = new Thickness(0, 4, 14, 16);
            TextArea.LeftMargins.Add(new FoldMargin(this));
        }
        TextArea.PreviewKeyDown += KeyPressed;
        TextArea.PreviewTextInput += TextTyped;
        CommandManager.AddPreviewExecutedHandler(TextArea, CommandRun);
        Document.Changed += (_, _) => { if (!_applying) Dispatcher.BeginInvoke(Reload); };
        Paint(false);
        Reload();
    }

    internal void Paint(bool dark) {
        if (_ownsLook) Look.Paint(dark);
        Foreground = Look.Ink;
        TextArea.Caret.CaretBrush = Look.Ink;
        TextArea.SelectionBrush = Look.Solid(Color.FromArgb(90, 0x3D, 0x7D, 0xD8));
        TextArea.SelectionForeground = null;
        TextArea.SelectionBorder = null;
        TextArea.SelectionCornerRadius = 2;
        foreach (var table in _tables.Values) table.Refresh();
        TextArea.TextView.Redraw();
        foreach (var margin in TextArea.LeftMargins) margin.InvalidateVisual();
    }

    // MARK: What the drawing asks

    internal CharLook? CharAt(int offset) => offset < _chars.Count ? _chars[offset] : null;
    internal LineLook LineAt(int line) => line < _lines.Count ? _lines[line] : LineLook.Body;
    internal string? Label(int line) => _labels.GetValueOrDefault(line);
    internal bool CanFold(int line) => _foldable.Contains(line);
    internal IReadOnlyList<(int Start, int End, CollapsedLineSection? Lines)> Folds => _folds;
    internal WidgetDisplay? Widget(int offset) => _widgets.GetValueOrDefault(offset);
    internal bool InCell => _table is not null;

    internal TableView TableAt(int offset) {
        if (!_tables.TryGetValue(offset, out var table)) _tables[offset] = table = new TableView(this, offset);
        return table;
    }

    internal double RoomForText => Math.Max(80, TextArea.TextView.ActualWidth - 8);

    // MARK: Sending input

    internal TextSpan Selected {
        get {
            var s = TextArea.Selection;
            if (s.IsEmpty) return new((uint)CaretOffset, 0);
            return new((uint)s.SurroundingSegment.Offset, (uint)s.SurroundingSegment.Length);
        }
    }

    internal void Send(EditInput input, TextSpan? at = null) => Apply(Core.Input(input, [at ?? Selected]));
    internal new void Undo() { if (_table is not null) _table.Note.Undo(); else Apply(Core.Undo()); }
    internal new void Redo() { if (_table is not null) _table.Note.Redo(); else Apply(Core.Redo()); }

    void TextTyped(object sender, TextCompositionEventArgs e) {
        // A cell's typing passes through the note's own text area on its way down.
        if (!TextArea.IsKeyboardFocused) return;
        e.Handled = true;
        if (e.Text.Length > 0 && !char.IsControl(e.Text[0])) Send(new EditInput.Type(e.Text, null));
    }

    void KeyPressed(object sender, KeyEventArgs e) {
        if (TextArea.IsKeyboardFocused) e.Handled = HandleKey(e.Key == Key.System ? e.SystemKey : e.Key, Keyboard.Modifiers);
    }

    /// True when the key was the core's to act on; the rest (moving, selecting) is the view's.
    internal bool HandleKey(Key key, ModifierKeys mods) {
        if (_table?.HandleKey(key, mods) == true) return true;
        const ModifierKeys ctrl = ModifierKeys.Control, shift = ModifierKeys.Shift, alt = ModifierKeys.Alt;
        switch (key, mods) {
            case (Key.Z, ctrl): Undo(); return true;
            case (Key.Y, ctrl) or (Key.Z, ctrl | shift): Redo(); return true;
        }
        EditInput? input = (key, mods) switch {
            (Key.Return, ModifierKeys.None) => new EditInput.Return(),
            (Key.Return, shift) => new EditInput.LineBreak(),
            (Key.Return, ctrl) => new EditInput.ToggleChecked(false, null),
            (Key.Return, ctrl | shift) => new EditInput.ToggleChecked(true, null),
            (Key.Tab, ModifierKeys.None) => new EditInput.Tab(),
            (Key.Tab, shift) => new EditInput.Backtab(),
            (Key.Back, ModifierKeys.None or shift) => new EditInput.Backspace(),
            (Key.Back, ctrl) => new EditInput.DeleteWordBackward(),
            (Key.Delete, ModifierKeys.None) => new EditInput.Delete(),
            (Key.Delete, ctrl) => new EditInput.DeleteWordForward(),
            (Key.Up, alt) => new EditInput.MoveLinesUp(),
            (Key.Down, alt) => new EditInput.MoveLinesDown(),
            (Key.K, ctrl | shift) => new EditInput.DeleteLines(),
            (Key.OemCloseBrackets, ctrl) => new EditInput.Indent(),
            (Key.OemOpenBrackets, ctrl) => new EditInput.Outdent(),
            (Key.B, ctrl) => new EditInput.ToggleFormat("bold"),
            (Key.I, ctrl) => new EditInput.ToggleFormat("italic"),
            (Key.X, ctrl | shift) => new EditInput.ToggleFormat("strikethrough"),
            (Key.H, ctrl | shift) => new EditInput.ToggleFormat("highlight-yellow"),
            (Key.E, ctrl | shift) => new EditInput.ToggleCode(),
            (Key.OemPipe, ctrl) => new EditInput.ClearFormatting(),
            ( >= Key.D1 and <= Key.D6, ctrl) => new EditInput.SetHeading((byte)(key - Key.D0)),
            (Key.N, ctrl | shift) => new EditInput.SetTextStyle("body"),
            (Key.L, ctrl | shift) => new EditInput.ToggleList("bullet"),
            (Key.O, ctrl | shift) => new EditInput.ToggleList("numbered"),
            (Key.Q, ctrl | shift) => new EditInput.ToggleList("quote"),
            _ => null,
        };
        if (input is null) return false;
        Send(input);
        return true;
    }

    /// AvalonEdit's own editing, from a key or a menu: the core's instead.
    void CommandRun(object sender, ExecutedRoutedEventArgs e) {
        if (!TextArea.IsKeyboardFocused) return;
        if (e.Command == ApplicationCommands.Undo) Undo();
        else if (e.Command == ApplicationCommands.Redo) Redo();
        // shortcut: plain text only; Goby's own format and Markdown come with the real editor.
        else if (e.Command == ApplicationCommands.Paste) { if (Clipboard.ContainsText()) Send(new EditInput.Paste(Clipboard.GetText(), false)); }
        else if (e.Command == ApplicationCommands.Cut) { if (SelectionLength > 0) { Copy(); Send(new EditInput.DeleteSelection()); } }
        else if (e.Command == ApplicationCommands.Delete || e.Command == EditingCommands.Delete) Send(new EditInput.Delete());
        else if (e.Command == EditingCommands.Backspace) Send(new EditInput.Backspace());
        else if (e.Command == EditingCommands.EnterParagraphBreak || e.Command == EditingCommands.EnterLineBreak || e.Command == EditingCommands.TabForward
            || e.Command == EditingCommands.TabBackward || e.Command == EditingCommands.DeleteNextWord || e.Command == EditingCommands.DeletePreviousWord
            || e.Command == AvalonEditCommands.DeleteLine) { }
        else return;
        e.Handled = true;
    }

    internal void ToggleFold(int line, bool recursive) {
        var at = Document.GetLineByNumber(line + 1);
        var was = Selected;
        Send(new EditInput.ToggleFold(recursive), new((uint)at.Offset, 0));
        // The caret stays where it was, unless that's hidden now.
        var hidden = _folds.Any(f => was.Location + was.Length > f.Start && was.Location < f.End);
        Select(hidden ? new((uint)at.EndOffset, 0) : was);
    }

    // MARK: Applying changes

    internal void Apply(EditResult result) {
        _applying = true;
        Document.BeginUpdate();
        foreach (var change in result.Changes) ApplyChange(change);
        Document.EndUpdate();
        _applying = false;
        if (result.Changes.Length > 0) RefreshStructure();
        if (result.Selection.Length > 0) { Select(result.Selection[0]); TextArea.Caret.BringCaretToView(); }
        if (result.Effects.Length > 0) System.Media.SystemSounds.Beep.Play();
        if (result.Changes.Length > 0) _table?.Edited();
    }

    void Select(TextSpan s) {
        var (start, end) = (Math.Min((int)s.Location, Document.TextLength), Math.Min((int)(s.Location + s.Length), Document.TextLength));
        TextArea.Caret.Offset = end;
        if (s.Length == 0) TextArea.ClearSelection(); else TextArea.Selection = Selection.Create(TextArea, start, end);
    }

    void ApplyChange(TextChange change) {
        var (at, length) = ((int)change.Location, (int)change.Length);
        var first = Document.GetLineByOffset(at).LineNumber - 1;
        var gone = Document.GetLineByOffset(at + length).LineNumber - 1 - first;
        Document.Replace(at, length, change.Text);

        var looks = new CharLook?[change.Text.Length];
        foreach (var mark in change.Marks)
            for (var k = (int)mark.Location; k < mark.Location + mark.Length && k < looks.Length; k++)
                looks[k] = new([.. looks[k]?.Kinds ?? [], mark.Kind]);
        foreach (var o in change.Objects) looks[(int)o.Location] = new(looks[(int)o.Location]?.Kinds ?? [], o.List, JsonDocument.Parse(o.Json).RootElement);
        _chars.RemoveRange(at, length);
        _chars.InsertRange(at, looks);
        _lines.RemoveRange(first, Math.Min(gone + 1, _lines.Count - first));
        _lines.InsertRange(first, change.Lines.Select(LineLook.Of));
        // A line's look can change with none of its text.
        var last = Document.GetLineByNumber(Math.Min(first + Math.Max(change.Lines.Length, 1), Document.LineCount));
        var start = Document.GetLineByNumber(first + 1).Offset;
        TextArea.TextView.Redraw(start, last.EndOffset - start);
    }

    void Reload() {
        var was = Selected;
        foreach (var fold in _folds) fold.Lines?.Uncollapse();
        _folds.Clear();
        _applying = true;
        Document.Text = "";
        _chars.Clear();
        _lines.Clear();
        _lines.Add(LineLook.Body);
        ApplyChange(Core.Whole());
        _applying = false;
        RefreshStructure();
        Select(was);
    }

    /// Shows another editor's text: a cell's, after something else changed its table.
    internal void Show(NoteEditor core) { Core = core; Reload(); }

    void RefreshStructure() {
        var was = _structure;
        var now = _structure = Core.Structure();
        int Line(uint offset) => Document.GetLineByOffset((int)offset).LineNumber - 1;
        var labels = now.Numbers.Select(n => (Line(n.Location), n.Label)).ToList();
        var foldable = now.Foldable.Select(Line).ToHashSet();
        var redraw = labels.Count != _labels.Count || labels.Any(l => _labels.GetValueOrDefault(l.Item1) != l.Label);
        if (redraw) { _labels.Clear(); foreach (var (line, label) in labels) _labels[line] = label; }
        if (!foldable.SetEquals(_foldable)) {
            _foldable.Clear();
            _foldable.UnionWith(foldable);
            foreach (var margin in TextArea.LeftMargins) margin.InvalidateVisual();
        }
        if (_widgets.Count > 0 || now.Widgets.Length > 0) {
            redraw |= !_widgets.Values.Select(w => (w.Detail, w.Value, w.Direction)).SequenceEqual(now.Widgets.Select(w => (w.Detail, w.Value, w.Direction)));
            _widgets.Clear();
            foreach (var w in now.Widgets) _widgets[(int)w.Location] = w;
        }
        // A fold hides from the end of its line to the end of the last line under it, as one element of the text.
        if (_folds.Count > 0 || now.Folded.Length > 0) {
            redraw |= was is null || was.Folded.Length != now.Folded.Length;
            foreach (var fold in _folds) fold.Lines?.Uncollapse();
            _folds.Clear();
            foreach (var f in now.Folded.OrderBy(f => f.Location)) {
                // One inside another's hidden lines is part of it.
                if (_folds.Count > 0 && (int)f.Location < _folds[^1].End) continue;
                var owner = Document.GetLineByOffset((int)f.Location);
                var last = Document.GetLineByOffset(Math.Max(owner.EndOffset + 1, (int)(f.Hidden.Location + f.Hidden.Length) - 1));
                if (last.LineNumber > owner.LineNumber) _folds.Add((owner.EndOffset, last.EndOffset, TextArea.TextView.CollapseLines(owner.NextLine, last)));
            }
        }
        if (_table is null) RefreshTables();
        if (redraw) TextArea.TextView.Redraw();
    }

    void RefreshTables() {
        var places = Core.Tables();
        if (places.Length == 0 && _tables.Count == 0) return;
        // Each table keeps its view, by its place among them while there are as many.
        // shortcut: with one added or removed they're all made again, which ends editing a cell; match them by what they hold.
        var views = _tables.OrderBy(t => t.Key).Select(t => t.Value).ToList();
        _tables.Clear();
        if (views.Count == places.Length)
            for (var k = 0; k < places.Length; k++) { _tables[(int)places[k]] = views[k]; views[k].Refresh((int)places[k]); }
    }

    internal string LineStyle(int line) => LineAt(line).Style;
    /// Whether the line (from 0) is hidden by a fold.
    internal bool IsHidden(int line) => _folds.Any(f => Document.GetLineByNumber(line + 1).Offset > f.Start && Document.GetLineByNumber(line + 1).EndOffset <= f.End);
}
