// What only a desktop shows: keys pressed through Windows (SendInput), a layout with dead keys, and snapping.
// Run in the signed-in session (scripts/live.cmd). It only types while its own window is in front.
using System.IO;
using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Interop;
using System.Windows.Threading;
using Goby;

static class Live {
    [StructLayout(LayoutKind.Explicit, Size = 40)] struct Input { [FieldOffset(0)] public uint Type; [FieldOffset(8)] public ushort Vk; [FieldOffset(12)] public uint Flags; }
    [StructLayout(LayoutKind.Sequential)] struct Box { public int Left, Top, Right, Bottom; }
    [DllImport("user32")] static extern uint SendInput(uint n, Input[] inputs, int size);
    [DllImport("user32")] static extern nint GetForegroundWindow();
    [DllImport("user32")] static extern bool SetForegroundWindow(nint w);
    [DllImport("user32", CharSet = CharSet.Unicode)] static extern nint LoadKeyboardLayout(string id, uint flags);
    [DllImport("user32")] static extern nint ActivateKeyboardLayout(nint layout, uint flags);
    [DllImport("user32")] static extern bool UnloadKeyboardLayout(nint layout);
    [DllImport("user32")] static extern nint GetKeyboardLayout(uint thread);
    [DllImport("user32")] static extern int GetKeyboardLayoutList(int n, nint[]? list);
    [DllImport("user32")] static extern bool GetWindowRect(nint w, out Box box);
    [DllImport("user32")] static extern bool IsZoomed(nint w);

    static nint _window;
    static readonly List<string> Out = [];
    static int _failed;

    static void Wait(int ms) {
        var end = DateTime.UtcNow.AddMilliseconds(ms);
        while (DateTime.UtcNow < end) { Checks.Settle(); Thread.Sleep(5); }
    }
    static void Press(params ushort[] keys) {
        if (GetForegroundWindow() != _window) throw new Exception("another window is in front; nothing typed");
        Input Key(ushort vk, uint flags) => new() { Type = 1, Vk = vk, Flags = flags | (vk is >= 0x21 and <= 0x2E or 0x5B ? 1u : 0) };
        Input[] all = [.. keys.Select(k => Key(k, 0)), .. keys.Reverse().Select(k => Key(k, 2))];
        if (SendInput((uint)all.Length, all, Marshal.SizeOf<Input>()) != all.Length) throw new Exception("Windows took no keys");
        Wait(40);
    }
    static void Check(string what, object got, object wanted) {
        if (!got.Equals(wanted)) _failed++;
        Out.Add($"{(got.Equals(wanted) ? "ok   " : "FAIL ")} {what}: {got}{(got.Equals(wanted) ? "" : $", wanted {wanted}")}");
    }

    internal static int Run(string log) {
        try { Steps(); } catch (Exception e) { _failed++; Out.Add("FAIL  " + e); }
        Out.Add(_failed == 0 ? "All passed." : $"{_failed} failed.");
        File.WriteAllLines(log + ".tmp", Out);
        File.Move(log + ".tmp", log, true);
        return _failed;
    }

    static void Steps() {
        var v = Checks.Open(Checks.Note(""));
        var w = Window.GetWindow(v)!;
        w.Topmost = true;
        _window = new WindowInteropHelper(w).Handle;
        SetForegroundWindow(_window);
        Wait(400);
        v.TextArea.Focus();
        var layout = GetKeyboardLayout(0);
        try {
            const ushort ctrl = 0x11, shift = 0x10, alt = 0x12, win = 0x5B, left = 0x25, up = 0x26, right = 0x27, down = 0x28, enter = 0x0D, back = 0x08;
            Press(0xBD); Press(0x20); Press(shift, 'M'); Press('I'); Press(enter); Press(0x09); Press('A');
            Check("typing, Return and Tab", v.Document.Text, "Mi\n\ta");
            Check("its list", v.LineStyle(0) + v.LineStyle(1), "bulletbullet");
            Press(alt, up);
            Check("Alt+Up moves the line", v.Document.Text, "\ta\nMi");
            Press(ctrl, 'Z'); Press(ctrl, 'Z');
            Check("Ctrl+Z", v.Document.Text, "Mi\n\t");
            Press(ctrl, 'Y');
            Check("Ctrl+Y", v.Document.Text, "Mi\n\ta");
            Press(shift, left); Press(ctrl, 'B');
            Check("Shift+Left and Ctrl+B", v.CharAt(4)?.Is("bold") == true, true);
            Press(ctrl, 'X'); Press(ctrl, 'V');
            Check("Ctrl+X and Ctrl+V", v.Document.Text, "Mi\n\ta");
            Checks.Agree(v);

            // US-International, whose ' " ` ~ ^ are dead keys. Only for this window, and unloaded again.
            var had = new nint[GetKeyboardLayoutList(0, null)];
            GetKeyboardLayoutList(had.Length, had);
            var dead = LoadKeyboardLayout("00020409", 1);
            ActivateKeyboardLayout(dead, 0);
            Wait(200);
            Press(ctrl, 'A'); Press(back);
            foreach (var key in new ushort[] { 0xDE, 'E', 0xC0, 'A', 0xDE, 0x20 }) Press(key);
            // (After a letter a quote is an apostrophe, with no pair.)
            Check("dead keys", v.Document.Text, "éà'");
            Checks.Agree(v);
            ActivateKeyboardLayout(layout, 0);
            if (!had.Contains(dead)) UnloadKeyboardLayout(dead);

            w.Topmost = false;
            var area = SystemParameters.WorkArea;
            var scale = PresentationSource.FromVisual(w)!.CompositionTarget.TransformToDevice.M11;
            Press(win, left); Wait(900);
            GetWindowRect(_window, out var box);
            // (A window's box has some pixels of invisible border.)
            var width = (box.Right - box.Left) / scale; var height = (box.Bottom - box.Top) / scale;
            Check("Win+Left snaps it to half the screen", Math.Abs(width - area.Width / 2) < 20 && Math.Abs(height - area.Height) < 20, true);
            Out.Add($"      {width:0} by {height:0}, of {area.Width:0} by {area.Height:0}");
            if (GetForegroundWindow() == _window) { Press(win, up); Wait(700); }
        } finally {
            ActivateKeyboardLayout(layout, 0);
            w.Close();
        }
    }
}
