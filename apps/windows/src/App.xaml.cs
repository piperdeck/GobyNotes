using System.IO;
using System.Windows;
using uniffi.goby_core;

namespace Goby;

/// The WPF trial: one window on one note (specs/long/2026-12-23-wpf-trial.md). Goby.exe [note id | note file] [light|dark]
public partial class App : Application {
    NoteLibrary? _library;

    protected override void OnStartup(StartupEventArgs e) {
        base.OnStartup(e);
        foreach (var arg in e.Args) if (arg is "light" or "dark") ThemeMode = arg == "dark" ? ThemeMode.Dark : ThemeMode.Light;
        // A trial never opens the real notes: a folder of its own, unless it's given one.
        var folder = Environment.GetEnvironmentVariable("GOBY_NOTES_DIR") is { Length: > 0 } given ? given
            : Path.Combine(Path.GetTempPath(), "goby-wpf-trial");
        Directory.CreateDirectory(folder);
        _library = new NoteLibrary(new FileHost(folder));
        _library.Load();
        var wanted = e.Args.FirstOrDefault(a => a is not ("light" or "dark"));
        if (wanted is not null && File.Exists(wanted)) {
            var file = File.ReadAllText(wanted);
            wanted = System.Text.Json.JsonDocument.Parse(file).RootElement.GetProperty("id").GetString()!;
            if (_library.Note(wanted) is null) _library.Save(file);
        }
        var id = wanted ?? _library.Ids().FirstOrDefault();
        if (id is null || _library.Note(id) is null) {
            id = Guid.NewGuid().ToString().ToUpperInvariant();
            _library.Save($$"""{"id":"{{id}}","formatVersion":2,"text":""}""");
        }
        new NoteWindow(_library.Open(id, NoteView.Settings)).Show();
    }

    protected override void OnExit(ExitEventArgs e) {
        // Reading waits for the library's writer thread, so what was typed last is on the disk.
        _library?.Ids();
        base.OnExit(e);
    }
}
