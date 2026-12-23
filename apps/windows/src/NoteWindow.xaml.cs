using System.Text.Json;
using System.Windows;
using System.Windows.Media;
using Microsoft.Win32;
using uniffi.goby_core;

namespace Goby;

public partial class NoteWindow : Window {
    // Light and dark paper, the Mac's (NoteStyle.swift).
    static readonly Dictionary<string, (uint Light, uint Dark)> Papers = new() {
        ["yellow"] = (0xFFF29E, 0x4A4220), ["coral"] = (0xFAAFA8, 0x77172E), ["peach"] = (0xF8C5A4, 0x692B17), ["mint"] = (0xE2F6D3, 0x264D3B),
        ["sage"] = (0xB4DDD3, 0x0C625D), ["fog"] = (0xD4E4ED, 0x256377), ["storm"] = (0xAECCDC, 0x284255), ["dusk"] = (0xD3BFDB, 0x472E5B),
        ["blossom"] = (0xF6E2DD, 0x6C394F), ["clay"] = (0xE9E3D4, 0x4B443A), ["chalk"] = (0xEFEFF1, 0x2D2E30),
    };
    readonly string _color;
    internal NoteView View { get; }

    internal NoteWindow(NoteEditor core) {
        InitializeComponent();
        var note = JsonDocument.Parse(core.File()).RootElement;
        _color = note.TryGetProperty("color", out var c) ? c.GetString() ?? "" : "";
        View = new NoteView(core, note.TryGetProperty("fontSize", out var size) ? size.GetDouble() : 14);
        Holder.Children.Add(View);
        Loaded += (_, _) => { Paint(); View.Focus(); };
        SystemEvents.UserPreferenceChanged += PreferenceChanged;
        Closed += (_, _) => SystemEvents.UserPreferenceChanged -= PreferenceChanged;
    }

    void PreferenceChanged(object? sender, UserPreferenceChangedEventArgs e) => Dispatcher.BeginInvoke(Paint);
    void CloseNote(object sender, RoutedEventArgs e) => Close();

    void Paint() {
        // The theme's own text colour says which it is, whether it's Windows' choice or ours.
        var dark = TryFindResource("TextFillColorPrimaryBrush") is SolidColorBrush { Color: var text } && text.R > 128;
        var (light, night) = Papers.GetValueOrDefault(_color, Papers["yellow"]);
        Paper.Background = new SolidColorBrush(Look.Rgb(dark ? night : light));
        View.Paint(dark);
    }
}
