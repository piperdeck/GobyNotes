// The trial's checks: that keys and typed text reach the core, and that the view shows exactly what the core holds.
//   Goby.Checks            the checks
//   Goby.Checks perf       a keystroke's time in long notes
//   Goby.Checks live LOG   real key presses, dead keys and snapping (needs a desktop: takes the keyboard for some seconds)
//   Goby.Checks shots DIR  pictures of trial/note.json, light and dark
using System.Diagnostics;
using System.IO;
using System.Reflection;
using System.Text;
using System.Text.Json;
using System.Windows;
using System.Windows.Documents;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using System.Windows.Threading;
using Goby;
using ICSharpCode.AvalonEdit.Editing;
using ICSharpCode.AvalonEdit.Rendering;
using uniffi.goby_core;

static partial class Checks {
    const string Id = "6F9619FF-8B86-D011-B42D-00C04FC964FF";
    internal static string Note(string text, string extra = "") => $$"""{"id":"{{Id}}","formatVersion":2,"text":"{{text}}"{{extra}}}""";
    static string TrialNote => File.ReadAllText(Path.Combine(AppContext.BaseDirectory, "note.json"));

    [STAThread]
    static int Main(string[] args) {
        Console.OutputEncoding = Encoding.UTF8;
        var app = new Application { ThemeMode = ThemeMode.Light, ShutdownMode = ShutdownMode.OnExplicitShutdown };
        if (args is ["perf", ..]) { Perf(); return 0; }
        if (args is ["live", var log]) return Live.Run(log);
        if (args is ["shots", var dir]) { Shots(app, dir); return 0; }
        var failed = 0;
        foreach (var check in typeof(Checks).GetMethods(BindingFlags.Static | BindingFlags.NonPublic).Where(m => m.GetCustomAttribute<CheckAttribute>() is not null)) {
            try { check.Invoke(null, null); Console.WriteLine($"ok    {check.Name}"); }
            catch (TargetInvocationException e) { failed++; Console.WriteLine($"FAIL  {check.Name}: {e.InnerException}"); }
            foreach (var w in app.Windows.Cast<Window>().ToList()) w.Close();
        }
        Console.WriteLine(failed == 0 ? "All passed." : $"{failed} failed.");
        return failed == 0 ? 0 : 1;
    }

    [AttributeUsage(AttributeTargets.Method)] sealed class CheckAttribute : Attribute;

    // MARK: Helpers

    static void Same<T>(T got, T wanted, string what = "") {
        if (!EqualityComparer<T>.Default.Equals(got, wanted)) throw new Exception($"{what}: got {JsonSerializer.Serialize(got)}, wanted {JsonSerializer.Serialize(wanted)}");
    }
    static void True(bool ok, string what) { if (!ok) throw new Exception(what); }
    internal static void Settle() => Dispatcher.CurrentDispatcher.Invoke(() => { }, DispatcherPriority.ContextIdle);

    internal static NoteView Open(string file, double width = 460) {
        var w = new NoteWindow(new NoteEditor(file, NoteView.Settings)) { Width = width, Left = 40, Top = 40 };
        w.Show();
        w.Activate();
        Settle();
        w.View.TextArea.Focus();
        return w.View;
    }
    static void Type(NoteView v, string text) {
        foreach (var rune in text.EnumerateRunes()) Commit(v.TextArea, rune.ToString());
    }
    /// Text as Windows hands it over: a key's, or everything an input method finished.
    static void Commit(TextArea area, string text) => TextCompositionManager.StartComposition(new TextComposition(InputManager.Current, area, text));
    static void Press(NoteView v, Key key, ModifierKeys mods = ModifierKeys.None) => True(v.HandleKey(key, mods), $"{mods}+{key} is the core's");
    static void Move(NoteView v, RoutedUICommand command) => command.Execute(null, v.TextArea);

    /// The view shows what the core holds: the text, and every character's and line's look.
    internal static void Agree(NoteView v) {
        var whole = v.Core.Whole();
        Same(v.Document.Text, whole.Text, "text");
        Same(v.Document.LineCount, whole.Lines.Length, "lines");
        for (var k = 0; k < whole.Lines.Length; k++) Same(v.LineAt(k), LineLook.Of(whole.Lines[k]), $"line {k}");
        var kinds = new SortedSet<string>?[whole.Text.Length];
        foreach (var m in whole.Marks) for (var k = m.Location; k < m.Location + m.Length; k++) (kinds[k] ??= new()).Add(m.Kind);
        var objects = whole.Objects.ToDictionary(o => (int)o.Location);
        for (var k = 0; k < kinds.Length; k++) {
            Same(string.Join(",", (v.CharAt(k)?.Kinds ?? []).Order(StringComparer.Ordinal)), string.Join(",", (kinds[k]?.ToArray() ?? []).Order(StringComparer.Ordinal)), $"kinds at {k}");
            Same(v.CharAt(k)?.List, objects.GetValueOrDefault(k)?.List, $"object at {k}");
            if (objects.TryGetValue(k, out var o)) Same(v.CharAt(k)!.Json.GetRawText(), o.Json, $"object at {k}");
        }
        Same(v.CharAt(kinds.Length), null, "nothing after the end");
    }

    // MARK: The checks

    [Check] static void ALibrarysNoteKeepsWhatsTyped() {
        var folder = Directory.CreateTempSubdirectory("goby-checks").FullName;
        try {
            File.WriteAllText(Path.Combine(folder, $"{Id}.json"), Note("one", ""","mystery":{"kept":[1,2.5]}"""));
            using (var library = new NoteLibrary(new FileHost(folder))) {
                library.Load();
                using var editor = library.Open(Id, NoteView.Settings);
                editor.Input(new EditInput.Type(" two", null), [new(3, 0)]);
                library.Ids();
            }
            True(File.Exists(Path.Combine(folder, "json-backup", $"{Id}.json")), "the old file is backed up");
            using var again = new NoteLibrary(new FileHost(folder));
            again.Load();
            var note = JsonDocument.Parse(again.Note(Id)!).RootElement;
            Same(note.GetProperty("text").GetString(), "one two", "text");
            Same(note.GetProperty("mystery").GetRawText().Replace(" ", "").Replace("\n", ""), """{"kept":[1,2.5]}""", "an unknown key");
        } finally { Directory.Delete(folder, true); }
    }

    [Check] static void TypingGoesThroughTheCore() {
        var v = Open(Note(""));
        Type(v, "- milk");
        Press(v, Key.Return);
        Type(v, "eggs");
        Same(v.Document.Text, "milk\neggs");
        Same(v.LineStyle(0) + v.LineStyle(1), "bulletbullet");
        Same(v.CaretOffset, 9, "caret");
        Agree(v);
        Press(v, Key.Tab);
        Press(v, Key.Return, ModifierKeys.Shift);
        Type(v, "x");
        Same(v.Document.Text, "milk\n\teggs\u2028x");
        Press(v, Key.Up, ModifierKeys.Alt);
        Same(v.Document.Text, "\teggs\u2028x\nmilk");
        Agree(v);
    }

    [Check] static void UndoAndRedoAreTheCores() {
        var v = Open(Note(""));
        Type(v, "# Title");
        Same(v.LineStyle(0), "heading");
        Press(v, Key.Z, ModifierKeys.Control);
        Same(v.Document.Text, "");
        Press(v, Key.Z, ModifierKeys.Control);
        Same((v.Document.Text, v.LineStyle(0), v.CaretOffset), ("# ", "body", 2));
        Agree(v);
        while (v.Core.CanUndo()) Press(v, Key.Z, ModifierKeys.Control);
        Same(v.Document.Text, "");
        while (v.Core.CanRedo()) Press(v, Key.Y, ModifierKeys.Control);
        Same((v.Document.Text, v.CaretOffset), ("Title", 5));
        Agree(v);
    }

    [Check] static void FormattingIsDrawn() {
        var v = Open(Note("Big\\nbold text", ""","bold":[[4,4]],"styles":[{"line":0,"style":"heading","level":1}]"""));
        v.TextArea.TextView.EnsureVisualLines();
        var lines = v.TextArea.TextView.VisualLines;
        True(lines[0].Height > lines[1].Height * 1.5, "a heading is taller");
        Same(lines[1].Elements[0].TextRunProperties.Typeface.Weight, FontWeights.Bold, "bold");
        Same(lines[1].Elements[1].TextRunProperties.Typeface.Weight, FontWeights.Normal, "plain");
        v.Select(4, 9);
        Press(v, Key.I, ModifierKeys.Control);
        True(v.CharAt(6)!.Is("bold") && v.CharAt(6)!.Is("italic") && !v.CharAt(9)!.Is("bold"), "italic beside bold");
        Same((v.SelectionStart, v.SelectionLength), (4, 9), "selection");
        Agree(v);
    }

    [Check] static void WrappedLinesHangUnderTheirText() {
        const string words = "words enough to wrap onto a second line and then a third in a window as narrow as this one is";
        var v = Open(Note($"{words}\\n{words}\\n\\t{words}\\n\\t\\t{words}\\n{words}",
            ""","styles":[{"line":1,"style":"bullet"},{"line":2,"style":"numbered"},{"line":3,"style":"checklist","checked":false},{"line":4,"style":"quote"}]"""), 320);
        v.TextArea.TextView.EnsureVisualLines();
        double[] wanted = [0, 26, 50, 74, 26];
        for (var k = 0; k < 5; k++) {
            var line = v.TextArea.TextView.VisualLines[k];
            True(line.TextLines.Count >= 2, $"line {k} wraps");
            var first = line.GetVisualPosition(line.GetVisualColumn(v.Document.Lines[k].Length - words.Length), VisualYPosition.LineTop).X;
            True(Math.Abs(first - wanted[k]) < 1, $"line {k} starts at {first}, not {wanted[k]}");
            for (int row = 1, column = line.TextLines[0].Length; row < line.TextLines.Count; column += line.TextLines[row++].Length) {
                var x = line.GetTextLineVisualXPosition(line.TextLines[row], column);
                True(Math.Abs(x - first) < 1, $"line {k} wraps to {x}, not {first}");
            }
        }
    }

    [Check] static void EmptyItemsHaveTheirMarkerAndSize() {
        var v = Open(Note("\\n\\n", ""","styles":[{"line":0,"style":"heading","level":1},{"line":1,"style":"bullet"}]"""));
        v.TextArea.TextView.EnsureVisualLines();
        var lines = v.TextArea.TextView.VisualLines;
        True(lines[0].Height > lines[2].Height * 1.5, "an empty heading keeps its height");
        v.CaretOffset = 1;
        True(Math.Abs(v.TextArea.Caret.CalculateCaretRectangle().X - 26) < 1, $"the caret's after the bullet, not at {v.TextArea.Caret.CalculateCaretRectangle().X}");
    }

    [Check] static void FoldingHidesAndTheCaretSkipsIt() {
        var v = Open(Note("A\\n\\ta1\\nB", ""","styles":[{"line":0,"style":"bullet"},{"line":1,"style":"bullet"},{"line":2,"style":"bullet"}]"""));
        v.ToggleFold(0, false);
        True(!v.IsHidden(0) && v.IsHidden(1) && !v.IsHidden(2), "the nested line's hidden");
        True(v.Core.File().Contains("\"collapsed\""), "and the note says so");
        v.CaretOffset = 1;
        foreach (var at in new[] { 5, 6 }) { Move(v, EditingCommands.MoveRightByCharacter); Same(v.CaretOffset, at, "→"); }
        foreach (var at in new[] { 5, 1 }) { Move(v, EditingCommands.MoveLeftByCharacter); Same(v.CaretOffset, at, "←"); }
        Move(v, EditingCommands.MoveDownByLine);
        Same(v.Document.GetLineByOffset(v.CaretOffset).LineNumber, 3, "↓ goes past what's hidden");
        Move(v, EditingCommands.MoveUpByLine);
        Same(v.Document.GetLineByOffset(v.CaretOffset).LineNumber, 1, "↑ too");
        v.CaretOffset = 1;
        Press(v, Key.Return);
        Same((v.Document.Text, v.CaretOffset), ("A\n\ta1\n\nB", 6));
        True(v.IsHidden(1), "still folded");
        Agree(v);
        v.CaretOffset = 5;
        Type(v, "!");
        Same(v.Document.Text, "A\n\ta1!\n\nB");
        True(!v.IsHidden(1), "typing past the ⋯ unfolds it");
        Agree(v);
        Settle();
    }

    [Check] static void ChipsAreOneCharacter() {
        var v = Open(Note("a \uFFFC b", ""","tags":[{"location":2,"name":"trial"}]"""));
        v.CaretOffset = 2;
        Move(v, EditingCommands.MoveRightByCharacter);
        Same(v.CaretOffset, 3, "→ over a chip");
        Move(v, EditingCommands.SelectLeftByCharacter);
        Same((v.SelectionStart, v.SelectionLength), (2, 1), "selected");
        v.TextArea.ClearSelection();
        v.CaretOffset = 3;
        Press(v, Key.Back);
        Same(v.Document.Text, "a  b");
        Press(v, Key.Z, ModifierKeys.Control);
        Same(v.CharAt(2)?.Get("name"), "trial", "undo puts it back");
        Agree(v);
    }

    [Check] static void ACellIsEditedInPlace() {
        var v = Open(Note("above\\n\uFFFC\\nbelow", ""","tables":[{"location":6,"cells":[["one","two"],["3",""]]}]"""));
        var table = v.TableAt(6);
        table.Edit(0, 1);
        Settle();
        var cell = table.Editor!;
        True(cell.TextArea.IsKeyboardFocused, "the cell has the keyboard");
        Type(cell, "s!");
        Same(cell.Document.Text, "twos!");
        Same(v.Core.Table(6)!.Cells[0][1].Whole.Text, "twos!", "in the note's table");
        Same(v.Document.Text, "above\n\uFFFC\nbelow", "and nothing typed into the note's text");
        True(cell == table.Editor && cell.TextArea.IsKeyboardFocused, "still editing");
        Press(cell, Key.Z, ModifierKeys.Control);
        Same(v.Core.Table(6)!.Cells[0][1].Whole.Text, "two", "undone");
        Same(table.Editor!.Document.Text, "two", "in the cell too");
        Press(table.Editor, Key.Tab);
        Settle();
        Type(table.Editor!, "4");
        Same(v.Core.Table(6)!.Cells[1][0].Whole.Text, "34", "Tab goes on to the next cell");
        Press(table.Editor!, Key.Escape);
        Settle();
        True(v.TextArea.IsKeyboardFocused, "Escape goes back to the note");
        v.CaretOffset = 0;
        Type(v, "x\n"[..1]);
        Same(v.TableAt(7), table, "the table keeps its view when it moves");
        Agree(v);
    }

    [Check] static void LongCellsWrap() {
        var words = string.Join(" ", Enumerable.Repeat("words", 30));
        var v = Open(Note("\uFFFC", $$""","tables":[{"location":0,"cells":[["{{words}}","b"]]}]"""));
        v.TextArea.TextView.EnsureVisualLines();
        var table = v.TableAt(0);
        True(table.ActualHeight > 80 && table.ActualWidth < 300, $"drawn {table.ActualWidth:0} by {table.ActualHeight:0}");
        table.Edit(0, 0);
        Settle();
        True(table.ActualHeight > 80 && table.ActualWidth < 300, $"edited {table.ActualWidth:0} by {table.ActualHeight:0}");
    }

    [Check] static void InputMethodsTypeOnce() {
        var v = Open(Note("ab"));
        v.CaretOffset = 1;
        True(InputMethod.GetIsInputMethodEnabled(v.TextArea), "input methods are on");
        Commit(v.TextArea, "日本語");
        Commit(v.TextArea, "é");
        Same((v.Document.Text, v.CaretOffset), ("a日本語éb", 5));
        Agree(v);
        Press(v, Key.Z, ModifierKeys.Control);
        Agree(v);
    }

    [Check] static void StrayChangesAreTakenBack() {
        var v = Open(Note("kept"));
        v.Document.Insert(0, "stray ");
        Settle();
        Same(v.Document.Text, "kept");
        Agree(v);
    }

    [Check] static void ChangesFromElsewhereArePutIn() {
        var v = Open(Note("one\\ntwo"));
        v.CaretOffset = 5;
        v.Apply(v.Core.Receive(Note("zero\\none\\ntwo!"), [v.Selected], null, []));
        Same((v.Document.Text, v.CaretOffset), ("zero\none\ntwo!", 10));
        Agree(v);
    }

    [Check] static void TheTrialNoteOpensWhole() {
        var v = Open(TrialNote);
        Agree(v);
        True(JsonDocument.Parse(v.Core.File()).RootElement.TryGetProperty("keptUnknown", out _), "an unknown key is kept");
    }

    /// Thousands of edits at random, the view compared with the core after each.
    [Check] static void AnythingDoneAgrees() {
        var v = Open(TrialNote);
        var random = new Random(20261223);
        Key[] keys = [Key.Return, Key.Tab, Key.Back, Key.Delete, Key.Return, Key.Back];
        (Key, ModifierKeys)[] chords = [(Key.Tab, ModifierKeys.Shift), (Key.Return, ModifierKeys.Shift), (Key.Return, ModifierKeys.Control), (Key.Up, ModifierKeys.Alt),
            (Key.Down, ModifierKeys.Alt), (Key.B, ModifierKeys.Control), (Key.I, ModifierKeys.Control), (Key.D2, ModifierKeys.Control), (Key.L, ModifierKeys.Control | ModifierKeys.Shift),
            (Key.O, ModifierKeys.Control | ModifierKeys.Shift), (Key.Q, ModifierKeys.Control | ModifierKeys.Shift), (Key.H, ModifierKeys.Control | ModifierKeys.Shift),
            (Key.Back, ModifierKeys.Control), (Key.K, ModifierKeys.Control | ModifierKeys.Shift), (Key.Z, ModifierKeys.Control), (Key.Z, ModifierKeys.Control), (Key.Y, ModifierKeys.Control)];
        string[] typed = ["a", " ", "- ", "# ", "> ", "1. ", "日本", "é", "👩‍👩‍👧", "(", "`", "\"", "12"];
        for (var n = 0; n < 3000; n++) {
            if (v.Document.TextLength < 200) { v.Apply(v.Core.Receive(TrialNote, [new(0, 0)], null, [])); }
            var at = random.Next(v.Document.TextLength + 1);
            // Where a person could put the caret: not in the middle of a character, or in what's hidden.
            while (at > 0 && at < v.Document.TextLength && !Boundary(v, at)) at--;
            if (random.Next(3) > 0) v.Select(at, 0);
            else { var end = Math.Min(at + random.Next(12), v.Document.TextLength); while (end > at && end < v.Document.TextLength && !Boundary(v, end)) end--; v.Select(at, end - at); }
            var what = "";
            try {
                switch (random.Next(10)) {
                    case < 5: what = typed[random.Next(typed.Length)]; Commit(v.TextArea, what); break;
                    case < 7: var key = keys[random.Next(keys.Length)]; what = key.ToString(); Press(v, key); break;
                    case < 9: var (k, m) = chords[random.Next(chords.Length)]; what = $"{m}+{k}"; Press(v, k, m); break;
                    default: var line = random.Next(v.Document.LineCount); what = $"fold {line}"; if (v.CanFold(line) && !v.IsHidden(line)) v.ToggleFold(line, random.Next(2) == 0); break;
                }
                Agree(v);
                if (n % 10 == 0) { v.ScrollToLine(random.Next(v.Document.LineCount) + 1); v.UpdateLayout(); Settle(); }
            } catch (Exception e) { throw new Exception($"edit {n} ({what}) at {at}", e); }
        }
    }
    static bool Boundary(NoteView v, int at) => !char.IsLowSurrogate(v.Document.GetCharAt(at)) && !v.Folds.Any(f => at > f.Start && at < f.End);

    // MARK: Speed

    static void Perf() {
        var random = new Random(1);
        string[] words = "note paper list window hello thing about where first second colour garden kettle morning letter".Split(' ');
        string Words(int n) => string.Join(" ", Enumerable.Range(0, n).Select(_ => words[random.Next(words.Length)]));
        foreach (var kind in new[] { "prose", "lists, headings, folds and a sum" }) {
            var (text, styles, collapsed, widget) = (new StringBuilder(), new List<string>(), new List<int>(), -1);
            for (var line = 0; text.Length < 44_000; line++) {
                if (line > 0) text.Append('\n');
                if (kind != "prose") {
                    if (line % 25 == 0) { styles.Add($$"""{"line":{{line}},"style":"heading","level":2}"""); if (line is 100 or 200) collapsed.Add(line); }
                    else if (line == 26) { widget = text.Length + 0; text.Append("\uFFFC "); }
                    else if (line % 3 > 0) { styles.Add($$"""{"line":{{line}},"style":"{{(line % 2 == 0 ? "bullet" : "numbered")}}"}"""); text.Append('\t', line % 3 - 1); }
                }
                text.Append(Words(kind == "prose" ? 60 : 9)).Append(line % 7 == 0 ? " 12" : "");
            }
            var extra = $",\"styles\":[{string.Join(",", styles)}],\"collapsed\":[{string.Join(",", collapsed)}]" + (widget >= 0 ? $",\"widgets\":[{{\"location\":{widget},\"kind\":\"sum\",\"direction\":\"both\"}}]" : "");
            var folder = Directory.CreateTempSubdirectory("goby-perf").FullName;
            using var library = new NoteLibrary(new FileHost(folder));
            library.Load();
            library.Save(Note(text.ToString().Replace("\n", "\\n").Replace("\t", "\\t"), extra));
            var opening = Stopwatch.StartNew();
            var w = new NoteWindow(library.Open(Id, NoteView.Settings)) { Left = 40, Top = 40 };
            w.Show(); w.Activate(); Settle();
            Console.WriteLine($"== {kind}: {text.Length} characters, {w.View.Document.LineCount} lines, opened in {opening.ElapsedMilliseconds} ms");
            w.View.TextArea.Focus();
            foreach (var (name, at) in new[] { ("top", 0), ("middle", text.Length / 2), ("end", text.Length) }) {
                w.View.CaretOffset = w.View.Document.GetLineByOffset(at).EndOffset;
                w.View.ScrollToLine(w.View.Document.GetLineByOffset(at).LineNumber);
                Settle();
                foreach (var (what, act) in new (string, Action)[] { ("letter", () => Commit(w.View.TextArea, "x")), ("Return, then Backspace", () => { }) }) {
                    var times = new List<double>(); var core = new List<double>();
                    for (var n = 0; n < 220; n++) {
                        var clock = Stopwatch.StartNew();
                        if (what == "letter") act(); else Press(w.View, n % 2 == 0 ? Key.Return : Key.Back);
                        // Laid out and drawn, as far as the render thread.
                        w.UpdateLayout();
                        w.Dispatcher.Invoke(() => { }, DispatcherPriority.Render);
                        times.Add(clock.Elapsed.TotalMilliseconds);
                        clock.Restart(); w.View.Core.Structure(); core.Add(clock.Elapsed.TotalMilliseconds);
                    }
                    times = [.. times.Skip(20).Order()]; core = [.. core.Skip(20).Order()];
                    Console.WriteLine($"{name,-7} {what,-23} median {times[100]:0.00} ms, 95% {times[190]:0.00}, worst {times[^1]:0.00}   (of it, structure {core[100]:0.00})");
                }
            }
            w.Close();
            library.Ids();
            Directory.Delete(folder, true);
        }
    }

    // MARK: Pictures

    static void Shots(Application app, string dir) {
        Directory.CreateDirectory(dir);
        foreach (var dark in new[] { false, true }) {
            app.ThemeMode = dark ? ThemeMode.Dark : ThemeMode.Light;
            var v = Open(TrialNote);
            var w = Window.GetWindow(v)!;
            w.Height = 1500;
            Settle();
            Save(w, Path.Combine(dir, dark ? "dark.png" : "light.png"));
            // The rest of it, with a cell being edited.
            var at = v.Document.Text.IndexOf('\uFFFC', v.Document.Text.IndexOf("Table", StringComparison.Ordinal));
            // (Lines not yet seen have guessed heights, so the first time comes up short.)
            for (var n = 0; n < 3; n++) { v.ScrollToEnd(); Settle(); }
            v.TableAt(at).Edit(1, 1);
            Settle();
            Save(w, Path.Combine(dir, dark ? "dark-end.png" : "light-end.png"));
            w.Close();
        }
    }
    static void Save(Window w, string path) {
        var content = (FrameworkElement)w.Content;
        var picture = new RenderTargetBitmap((int)(content.ActualWidth * 2), (int)(content.ActualHeight * 2), 192, 192, PixelFormats.Pbgra32);
        picture.Render(content);
        var png = new PngBitmapEncoder { Frames = { BitmapFrame.Create(picture) } };
        using var file = File.Create(path);
        png.Save(file);
        Console.WriteLine(path);
    }
}
