using System.Globalization;
using System.Windows;
using System.Windows.Documents;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Media.TextFormatting;
using ICSharpCode.AvalonEdit.Document;
using ICSharpCode.AvalonEdit.Editing;
using ICSharpCode.AvalonEdit.Rendering;
using uniffi.goby_core;

namespace Goby;

/// Something drawn in a line's text in place of characters: `draw` gets its box.
sealed class DrawnRun(double width, double height, double baseline, TextRunProperties properties, bool sticky, Action<DrawingContext, Rect> draw) : TextEmbeddedObject {
    // An indent keeps its line's text beside it.
    public override LineBreakCondition BreakBefore => sticky ? LineBreakCondition.BreakRestrained : LineBreakCondition.BreakPossible;
    public override LineBreakCondition BreakAfter => sticky ? LineBreakCondition.BreakRestrained : LineBreakCondition.BreakPossible;
    public override bool HasFixedSize => true;
    public override CharacterBufferReference CharacterBufferReference => default;
    public override int Length => 1;
    public override TextRunProperties Properties => properties;
    public override TextEmbeddedObjectMetrics Format(double remainingParagraphWidth) => new(width, height, baseline);
    public override Rect ComputeBoundingBox(bool rightToLeft, bool sideways) => new(0, -baseline, width, height);
    public override void Draw(DrawingContext dc, Point origin, bool rightToLeft, bool sideways) => draw(dc, new Rect(origin.X, origin.Y - baseline, width, height));
}

/// A line's tabs and marker as one piece before its text, with the caret only after it. Being "whitespace", it's what
/// wrapped lines are indented by (`InheritWordWrapIndentation`). On a heading it's no wider than nothing, and as tall as
/// the heading, so that an empty one keeps its size.
sealed class IndentElement(NoteView view, int tabs, int line) : VisualLineElement(1, tabs) {
    readonly int _tabs = tabs;
    public override bool IsWhitespace(int visualColumn) => true;
    public override bool HandlesLineBorders => true;
    public override int GetVisualColumn(int relativeTextOffset) => VisualColumn + VisualLength;
    public override int GetRelativeOffset(int visualColumn) => RelativeTextOffset + DocumentLength;
    public override int GetNextCaretPosition(int visualColumn, LogicalDirection direction, CaretPositioningMode mode) {
        var after = VisualColumn + VisualLength;
        return direction == LogicalDirection.Forward ? visualColumn < after ? after : -1 : visualColumn > after ? after : -1;
    }

    public override TextRun CreateTextRun(int startVisualColumn, ITextRunConstructionContext context) {
        var look = view.LineAt(line);
        var size = view.Look.Size(look.Level);
        var font = new FormattedText("x", CultureInfo.CurrentUICulture, FlowDirection.LeftToRight, view.Look.Face(look.Level, null), size, view.Look.Ink, 1);
        var width = _tabs * Look.Indent + (look.HasMarker ? Look.Marker : 0);
        var above = look.Level > 0 && !view.InCell && line > 0 ? 6 : 0;
        return new DrawnRun(width, font.Height + above, font.Baseline + above, TextRunProperties, true, (dc, box) => {
            if (!look.HasMarker) return;
            // Centred on the lower-case letters.
            var mid = new Point(box.Right - Look.Marker / 2 - 1, box.Top + above + font.Baseline - size * 0.27);
            switch (look.Style) {
                case "bullet": dc.DrawEllipse(view.Look.Ink, null, mid, 2.6, 2.6); break;
                case "checklist":
                    dc.DrawEllipse(look.Checked ? view.Look.Faint : null, new Pen(look.Checked ? view.Look.Faint : view.Look.Ink, 1.3), mid, 6.5, 6.5);
                    break;
                case "numbered":
                    var label = new FormattedText(view.Label(line) ?? "", CultureInfo.CurrentUICulture, FlowDirection.LeftToRight, view.Look.Face(0, null), size, view.Look.Ink, 1);
                    dc.DrawText(label, new Point(box.Right - 6 - label.Width, box.Top + above));
                    break;
            }
        });
    }
}

sealed class IndentGenerator(NoteView view) : VisualLineElementGenerator {
    static int Tabs(TextDocument d, DocumentLine line) {
        var n = 0;
        while (n < line.Length && d.GetCharAt(line.Offset + n) == '\t') n++;
        return n;
    }
    public override int GetFirstInterestedOffset(int startOffset) {
        var line = CurrentContext.VisualLine.FirstDocumentLine;
        if (startOffset > line.Offset) return -1;
        var look = view.LineAt(line.LineNumber - 1);
        return look.HasMarker || look.Level > 0 || Tabs(CurrentContext.Document, line) > 0 ? line.Offset : -1;
    }
    public override VisualLineElement ConstructElement(int offset) {
        var line = CurrentContext.VisualLine.FirstDocumentLine;
        return new IndentElement(view, Tabs(CurrentContext.Document, line), line.LineNumber - 1);
    }
}

/// A chip: one character, drawn from its object.
sealed class ChipElement(NoteView view, CharLook look, string label) : VisualLineElement(1, 1) {
    public override TextRun CreateTextRun(int startVisualColumn, ITextRunConstructionContext context) {
        var p = TextRunProperties;
        var text = new FormattedText(label, CultureInfo.CurrentUICulture, FlowDirection.LeftToRight, p.Typeface, p.FontRenderingEmSize, view.Look.Ink, 1) {
            MaxLineCount = 1, MaxTextWidth = Math.Max(20, view.RoomForText - 14), Trimming = TextTrimming.CharacterEllipsis,
        };
        var width = Math.Ceiling(text.WidthIncludingTrailingWhitespace) + 14;
        return new DrawnRun(width, text.Height, text.Baseline, p, false, (dc, box) => {
            box.Inflate(-1, -0.5);
            dc.DrawRoundedRectangle(view.Look.Chip(look.List!), null, box, box.Height / 2.6, box.Height / 2.6);
            dc.DrawText(text, new Point(box.X + 6, box.Y - 0.5));
        });
    }
}

sealed class ObjectGenerator(NoteView view) : VisualLineElementGenerator {
    public override int GetFirstInterestedOffset(int startOffset) {
        var end = CurrentContext.VisualLine.LastDocumentLine.EndOffset;
        for (var at = startOffset; at < end; at++) if (view.CharAt(at)?.List is not null) return at;
        return -1;
    }
    public override VisualLineElement? ConstructElement(int offset) {
        if (view.CharAt(offset) is not { List: not null } o) return null;
        return o.List == "tables" ? new InlineObjectElement(1, view.TableAt(offset)) : new ChipElement(view, o, Label(offset, o));
    }

    string Label(int offset, CharLook o) => o.List switch {
        "tags" => "#" + o.Get("name"),
        "stamps" => DateTimeOffset.TryParse(o.Get("date"), CultureInfo.InvariantCulture, out var d) ? d.LocalDateTime.ToString(o.Get("kind") == "today" ? "d" : "g") : o.Get("date"),
        "links" => o.Get("title") is { Length: > 0 } title ? title : o.Get("url"),
        "widgets" => view.Widget(offset) is { } w ? WidgetText(w) : o.Get("kind"),
        "images" => "Image: " + o.Get("file"),
        _ => o.List!,
    };

    static string WidgetText(WidgetDisplay w) {
        if (!w.Known) return $"Unknown Widget: {w.Kind}";
        var name = char.ToUpperInvariant(w.Kind[0]) + w.Kind[1..];
        return string.Join(" ", new[] { name, w.Detail, w.Value, w.Direction switch { "up" => "↑", "down" => "↓", _ => "" } }.Where(s => s.Length > 0));
    }
}

/// The ⋯ after a folded line, which is everything the fold hides: the caret goes from before it to after it.
sealed class FoldElement(NoteView view, int length) : VisualLineElement(1, length) {
    public override TextRun CreateTextRun(int startVisualColumn, ITextRunConstructionContext context) =>
        new DrawnRun(28, 12, 11, TextRunProperties, false, (dc, box) => {
            var pill = new Rect(box.X + 5, box.Y, 22, box.Height);
            dc.DrawRoundedRectangle(view.Look.Chip(""), null, pill, 6, 6);
            for (var i = 1; i <= 3; i++) dc.DrawEllipse(view.Look.Faint, null, new Point(pill.X + pill.Width * i / 4, pill.Y + pill.Height / 2), 1.4, 1.4);
        });
    public override int GetVisualColumn(int relativeTextOffset) => relativeTextOffset <= RelativeTextOffset ? VisualColumn : VisualColumn + 1;
    protected override void OnQueryCursor(QueryCursorEventArgs e) { e.Cursor = Cursors.Hand; e.Handled = true; }
    protected override void OnMouseDown(MouseButtonEventArgs e) {
        if (e.ChangedButton != MouseButton.Left) return;
        e.Handled = true;
        view.ToggleFold(ParentLine.FirstDocumentLine.LineNumber - 1, false);
    }
    VisualLine ParentLine => view.TextArea.TextView.GetVisualLineFromVisualTop(Mouse.GetPosition(view.TextArea.TextView).Y + view.TextArea.TextView.VerticalOffset);
}

sealed class FoldGenerator(NoteView view) : VisualLineElementGenerator {
    public override int GetFirstInterestedOffset(int startOffset) {
        foreach (var f in view.Folds) if (f.Start >= startOffset) return f.Start;
        return -1;
    }
    public override VisualLineElement? ConstructElement(int offset) {
        foreach (var f in view.Folds) if (f.Start == offset) return new FoldElement(view, f.End - f.Start);
        return null;
    }
}

/// U+2028 breaks a line without ending it.
sealed class LineBreakGenerator : VisualLineElementGenerator {
    sealed class Break() : VisualLineElement(1, 1) {
        public override TextRun CreateTextRun(int startVisualColumn, ITextRunConstructionContext context) => new TextEndOfLine(1, TextRunProperties);
    }
    public override int GetFirstInterestedOffset(int startOffset) =>
        CurrentContext.Document.IndexOf('\u2028', startOffset, CurrentContext.VisualLine.LastDocumentLine.EndOffset - startOffset);
    public override VisualLineElement ConstructElement(int offset) => new Break();
}

/// Fonts, sizes and highlights.
sealed class Styler(NoteView view) : DocumentColorizingTransformer {
    protected override void ColorizeLine(DocumentLine line) {
        // Lines a fold hides are inside its ⋯.
        if (line != CurrentContext.VisualLine.FirstDocumentLine || line.Length == 0) return;
        var look = view.LineAt(line.LineNumber - 1);
        for (int start = line.Offset, end; start < line.EndOffset; start = end) {
            var c = view.CharAt(start);
            for (end = start + 1; end < line.EndOffset && Same(view.CharAt(end), c);) end++;
            if (look.Level == 0 && !look.Checked && c is null) continue;
            ChangeLinePart(start, end, e => {
                var p = e.TextRunProperties;
                p.SetTypeface(view.Look.Face(look.Level, c));
                p.SetFontRenderingEmSize(view.Look.Size(look.Level));
                if (look.Checked) p.SetForegroundBrush(view.Look.Faint);
                if (c is null) return;
                if (view.Look.Highlight(c) is { } ink) p.SetBackgroundBrush(ink);
                if (c.Is("strikethrough")) p.SetTextDecorations(TextDecorations.Strikethrough);
            });
        }
    }
    static bool Same(CharLook? a, CharLook? b) => ReferenceEquals(a, b) || a is not null && b is not null && a.List is null && b.List is null && a.Kinds.SequenceEqual(b.Kinds);
}

/// A bar beside a quote, down all its wrapped lines.
sealed class QuoteBars(NoteView view) : IBackgroundRenderer {
    public KnownLayer Layer => KnownLayer.Background;
    public void Draw(TextView text, DrawingContext dc) {
        if (!text.VisualLinesValid) return;
        foreach (var line in text.VisualLines) {
            if (view.LineAt(line.FirstDocumentLine.LineNumber - 1).Style != "quote") continue;
            var x = line.GetVisualPosition(1, VisualYPosition.LineTop).X - Look.Marker / 2 - 1.5;
            dc.DrawRectangle(view.Look.Faint, null, new Rect(x, line.VisualTop - text.VerticalOffset, 3, line.Height));
        }
    }
}

/// The chevrons beside lines that can fold.
sealed class FoldMargin(NoteView view) : AbstractMargin {
    protected override Size MeasureOverride(Size available) => new(18, 0);
    protected override void OnTextViewChanged(TextView oldTextView, TextView newTextView) {
        if (oldTextView is not null) oldTextView.VisualLinesChanged -= Changed;
        base.OnTextViewChanged(oldTextView, newTextView);
        if (newTextView is not null) newTextView.VisualLinesChanged += Changed;
    }
    void Changed(object? sender, EventArgs e) => InvalidateVisual();

    protected override void OnRender(DrawingContext dc) {
        dc.DrawRectangle(Brushes.Transparent, null, new Rect(RenderSize));
        if (TextView is not { VisualLinesValid: true }) return;
        var pen = new Pen(view.Look.Faint, 1.4) { StartLineCap = PenLineCap.Round, EndLineCap = PenLineCap.Round };
        foreach (var line in TextView.VisualLines) {
            var k = line.FirstDocumentLine.LineNumber - 1;
            if (!view.CanFold(k)) continue;
            var y = TextView.TranslatePoint(new Point(0, line.GetTextLineVisualYPosition(line.TextLines[0], VisualYPosition.TextMiddle) - TextView.VerticalOffset), this).Y;
            var (a, b, c) = view.LineAt(k).Folded ? (new Point(7, y - 4), new Point(11, y), new Point(7, y + 4)) : (new Point(5, y - 2), new Point(9, y + 2), new Point(13, y - 2));
            dc.DrawLine(pen, a, b);
            dc.DrawLine(pen, b, c);
        }
    }
    protected override void OnMouseLeftButtonDown(MouseButtonEventArgs e) {
        var line = TextView.GetVisualLineFromVisualTop(e.GetPosition(TextView).Y + TextView.VerticalOffset);
        if (line is null || !view.CanFold(line.FirstDocumentLine.LineNumber - 1)) return;
        e.Handled = true;
        view.ToggleFold(line.FirstDocumentLine.LineNumber - 1, Keyboard.Modifiers == ModifierKeys.Shift);
    }
}
