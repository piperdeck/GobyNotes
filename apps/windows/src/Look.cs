using System.Text.Json;
using System.Windows;
using System.Windows.Media;
using uniffi.goby_core;

namespace Goby;

/// A character's formatting kinds, or the object on it.
sealed record CharLook(string[] Kinds, string? List = null, JsonElement Json = default) {
    public bool Is(string kind) => Array.IndexOf(Kinds, kind) >= 0;
    public string Get(string key) => List is not null && Json.TryGetProperty(key, out var v) && v.ValueKind == JsonValueKind.String ? v.GetString()! : "";
}

/// A line's data as the core gave it.
sealed record LineLook(string Style, int Level, bool Checked, bool Folded) {
    public static readonly LineLook Body = new("body", 0, false, false);
    public bool HasMarker => Style is "bullet" or "checklist" or "quote" or "numbered";

    public static LineLook Of(LineInfo line) {
        if (line.Style is null) return line.Folded ? Body with { Folded = true } : Body;
        var o = JsonDocument.Parse(line.Style).RootElement;
        var name = o.TryGetProperty("style", out var s) ? s.GetString() ?? "body" : "body";
        var level = name == "heading" ? Math.Clamp(o.TryGetProperty("level", out var l) ? l.GetInt32() : 1, 1, 6) : 0;
        return new(name, level, name == "checklist" && o.TryGetProperty("checked", out var c) && c.GetBoolean(), line.Folded);
    }
}

/// Fonts and colours: what a note and its tables' cells share.
sealed class Look(double size) {
    public const double Indent = 24, Marker = 26;
    static readonly double[] Scale = [1.8, 1.5, 1.3, 1.15, 1.05, 1.0];
    static readonly FontFamily Family = new("Segoe UI Variable Text, Segoe UI, Yu Gothic UI");
    public static readonly Typeface Regular = new(Family, FontStyles.Normal, FontWeights.Normal, FontStretches.Normal);

    public Brush Ink = Brushes.Black, Faint = Brushes.Gray;
    bool _dark;

    public static Color Rgb(uint v, byte a = 255) => Color.FromArgb(a, (byte)(v >> 16), (byte)(v >> 8), (byte)v);
    public static Brush Solid(Color c) { var b = new SolidColorBrush(c); b.Freeze(); return b; }

    public void Paint(bool dark) {
        _dark = dark;
        Ink = Solid(dark ? Color.FromArgb(235, 255, 255, 255) : Color.FromArgb(225, 0, 0, 0));
        Faint = Solid(dark ? Color.FromArgb(120, 255, 255, 255) : Color.FromArgb(115, 0, 0, 0));
    }

    public double Size(int level) => level > 0 ? size * Scale[level - 1] : size;
    public Typeface Face(int level, CharLook? c) => new(Family, c?.Is("italic") == true ? FontStyles.Italic : FontStyles.Normal,
        level > 0 || c?.Is("bold") == true ? FontWeights.Bold : FontWeights.Normal, FontStretches.Normal);

    public Brush? Highlight(CharLook c) => c.Kinds.FirstOrDefault(k => k.StartsWith("highlight-"))?[10..] switch {
        null => null,
        "green" => Ink2(0x8FDC82), "blue" => Ink2(0x8FC1FF), "pink" => Ink2(0xFF9CC6), "purple" => Ink2(0xC9A6FF), _ => Ink2(0xFFD21F),
    };
    Brush Ink2(uint v) => Solid(Rgb(v, (byte)(_dark ? 90 : 170)));

    public Brush Chip(string list) => Solid(Rgb(list switch { "tags" => 0x3D7DD8u, "links" => 0x2F9E8F, "widgets" => 0xC98A16, _ => 0x7A8699 }, (byte)(_dark ? 90 : 45)));
}
