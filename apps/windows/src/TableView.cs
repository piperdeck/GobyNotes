using System.Windows;
using System.Windows.Controls;
using System.Windows.Documents;
using System.Windows.Input;
using System.Windows.Threading;
using uniffi.goby_core;
using TextChange = uniffi.goby_core.TextChange;

namespace Goby;

/// A table, sitting in the text on its one character. Its cells are drawn; the one being edited is a `NoteView` on the
/// core's editor for that cell, put back into the table after each edit.
/// shortcut: click, Tab and Escape only; no handles, selecting cells, sizes by dragging or frozen rows.
sealed class TableView : Border {
    internal NoteView Note { get; }
    int _at;
    TableInfo? _shown;
    (int Row, int Column)? _editing;
    internal NoteView? Editor { get; private set; }
    bool _putting;

    internal TableView(NoteView note, int at) {
        (Note, _at) = (note, at);
        Margin = new Thickness(0, 4, 0, 4);
        Focusable = false;
        Refresh();
    }

    internal void Refresh(int at) {
        _at = at;
        var now = Note.Core.Table((uint)at);
        if (_shown is not null && now is not null && Same(_shown, now)) return;
        Refresh();
    }

    static bool Same(TableInfo a, TableInfo b) =>
        a.Cells.Length == b.Cells.Length && a.Cells.Zip(b.Cells).All(r => r.First.Length == r.Second.Length && r.First.Zip(r.Second).All(c => SameText(c.First.Whole, c.Second.Whole)));
    static bool SameText(TextChange a, TextChange b) =>
        a.Text == b.Text && a.Marks.SequenceEqual(b.Marks) && a.Objects.SequenceEqual(b.Objects) && a.Lines.SequenceEqual(b.Lines);

    internal void Refresh() {
        _shown = Note.Core.Table((uint)_at);
        if (_shown is null) { Child = null; return; }
        var (rows, columns) = (_shown.Cells.Length, _shown.Cells[0].Length);
        // While typing in a cell its editor stays; only what's around it is drawn again.
        if (_editing is { } e && (e.Row >= rows || e.Column >= columns)) Leave();
        if (Editor is not null && !_putting) Editor.Show(Note.Core.CellEditor((uint)_at, (uint)_editing!.Value.Row, (uint)_editing.Value.Column)!);
        if (Child is not Grid grid || grid.RowDefinitions.Count != rows || grid.ColumnDefinitions.Count != columns) {
            Child = grid = new Grid();
            for (var r = 0; r < rows; r++) grid.RowDefinitions.Add(new() { Height = GridLength.Auto });
            for (var c = 0; c < columns; c++) grid.ColumnDefinitions.Add(new() { Width = GridLength.Auto });
            for (var r = 0; r < rows; r++) for (var c = 0; c < columns; c++) {
                var cell = new Border { Padding = new Thickness(7, 4, 7, 4), MinWidth = 40, MaxWidth = _shown.Widths.ElementAtOrDefault(c) ?? 200, BorderThickness = new Thickness(c == 0 ? 1 : 0, r == 0 ? 1 : 0, 1, 1), Background = System.Windows.Media.Brushes.Transparent, Cursor = Cursors.IBeam };
                var (row, column) = (r, c);
                cell.MouseLeftButtonDown += (_, args) => { if (_editing != (row, column)) { Edit(row, column); args.Handled = true; } };
                Grid.SetRow(cell, r);
                Grid.SetColumn(cell, c);
                grid.Children.Add(cell);
            }
        }
        for (var r = 0; r < rows; r++) for (var c = 0; c < columns; c++) {
            var cell = (Border)grid.Children[r * columns + c];
            cell.BorderBrush = Note.Look.Faint;
            if (_editing == (r, c)) { if (cell.Child != Editor) cell.Child = Editor; } else cell.Child = Drawn(_shown.Cells[r][c]);
        }
    }

    TextBlock Drawn(CellInfo cell) {
        var block = new TextBlock { TextWrapping = TextWrapping.Wrap, FontFamily = Look.Regular.FontFamily, FontSize = Note.Look.Size(0), Foreground = Note.Look.Ink };
        var text = cell.Whole.Text;
        for (int start = 0, end; start < text.Length; start = end) {
            string[] Kinds(int at) => [.. cell.Whole.Marks.Where(m => at >= m.Location && at < m.Location + m.Length).Select(m => m.Kind)];
            var kinds = Kinds(start);
            for (end = start + 1; end < text.Length && Kinds(end).SequenceEqual(kinds);) end++;
            var look = new CharLook(kinds);
            var run = new Run(text[start..end]) { FontWeight = Note.Look.Face(0, look).Weight, FontStyle = Note.Look.Face(0, look).Style };
            if (Note.Look.Highlight(look) is { } ink) run.Background = ink;
            block.Inlines.Add(run);
        }
        return block;
    }

    internal void Edit(int row, int column) {
        if (Note.Core.CellEditor((uint)_at, (uint)row, (uint)column) is not { } core) return;
        Leave();
        _editing = (row, column);
        Editor = new NoteView(core, Note.Look, this) { MinWidth = 60 };
        Refresh();
        var editor = Editor;
        Dispatcher.BeginInvoke(DispatcherPriority.Input, () => { editor.Focus(); editor.TextArea.Focus(); editor.CaretOffset = editor.Document.TextLength; });
    }

    void Leave() { _editing = null; Editor = null; }

    /// The cell's editor changed its text: into the note with it.
    internal void Edited() {
        if (_editing is not { } e || Editor is null) return;
        _putting = true;
        try { Note.Apply(Note.Core.SetCell((uint)_at, (uint)e.Row, (uint)e.Column, Editor.Core, [new((uint)_at, 0)])); } finally { _putting = false; }
    }

    internal bool HandleKey(Key key, ModifierKeys mods) {
        if (_editing is not { } e || _shown is null) return false;
        var (rows, columns) = (_shown.Cells.Length, _shown.Cells[0].Length);
        if (key == Key.Escape) { Leave(); Refresh(); Note.TextArea.Focus(); return true; }
        if (key != Key.Tab || mods is not (ModifierKeys.None or ModifierKeys.Shift)) return false;
        var next = e.Row * columns + e.Column + (mods == ModifierKeys.Shift ? -1 : 1);
        if (next >= 0 && next < rows * columns) Edit(next / columns, next % columns);
        return true;
    }
}
