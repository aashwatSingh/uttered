// The Windows half of the end-to-end driver. It owns the target windows, presses
// keys through SendInput and reports what it sees. One JSON request per line on
// stdin, one JSON reply per line on stdout. The test logic is in ../run.mjs.
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Drawing.Imaging;
using System.IO;
using System.Runtime.InteropServices;
using System.Speech.AudioFormat;
using System.Speech.Synthesis;
using System.Text;
using System.Text.Json;
using System.Threading;
using System.Windows.Forms;

internal static class Program
{
    private static Form form;
    private static readonly Dictionary<string, TextBox> fields = new Dictionary<string, TextBox>();
    private static readonly Dictionary<string, List<long>> changes = new Dictionary<string, List<long>>();
    private static IntPtr notepad = IntPtr.Zero;
    private static Process notepadProcess;
    private static volatile bool watching;
    private static readonly List<object> seen = new List<object>();
    private static Thread watcher;

    private static Form backdrop;

    [STAThread]
    private static void Main()
    {
        SetProcessDPIAware();
        Console.OutputEncoding = new UTF8Encoding(false);
        Console.InputEncoding = new UTF8Encoding(false);
        BuildForm();
        var reader = new Thread(ReadLoop) { IsBackground = true };
        form.Shown += (s, e) => reader.Start();
        Application.Run(form);
    }

    private static long Now() => DateTimeOffset.UtcNow.ToUnixTimeMilliseconds();

    private static void BuildForm()
    {
        form = new Form { Text = "Uttered test fields", Width = 640, Height = 520, StartPosition = FormStartPosition.Manual, Location = new Point(40, 40) };
        int top = 10;
        foreach (var name in new[] { "plain", "password", "readonly", "multiline" })
        {
            form.Controls.Add(new Label { Text = name, Left = 10, Top = top, Width = 200 });
            var box = new TextBox { Name = name, AccessibleName = name, Left = 10, Top = top + 24, Width = 600 };
            if (name == "password") box.UseSystemPasswordChar = true;
            if (name == "readonly") { box.ReadOnly = true; box.Text = "This cannot be edited."; }
            if (name == "multiline") { box.Multiline = true; box.Height = 180; box.AcceptsReturn = true; box.ScrollBars = ScrollBars.Vertical; }
            var key = name;
            changes[key] = new List<long>();
            box.TextChanged += (s, e) => { lock (changes) changes[key].Add(Now()); };
            fields[name] = box;
            form.Controls.Add(box);
            top += name == "multiline" ? 220 : 70;
        }
    }

    private static void ReadLoop()
    {
        string line;
        while ((line = Console.ReadLine()) != null)
        {
            var reply = new Dictionary<string, object>();
            try
            {
                using var doc = JsonDocument.Parse(line);
                var request = doc.RootElement;
                reply["id"] = request.GetProperty("id").GetInt32();
                reply["value"] = Handle(request.GetProperty("cmd").GetString(), request);
                reply["ok"] = true;
            }
            catch (Exception error)
            {
                reply["ok"] = false;
                reply["error"] = error.Message;
            }
            Console.WriteLine(JsonSerializer.Serialize(reply));
        }
        try { notepadProcess?.Kill(); } catch (InvalidOperationException) { }
        Environment.Exit(0);
    }

    private static string Str(JsonElement r, string name) => r.GetProperty(name).GetString();

    private static T Ui<T>(Func<T> action) => (T)form.Invoke(action);

    private static object Handle(string cmd, JsonElement r)
    {
        switch (cmd)
        {
            case "focus": return Focus(Str(r, "target"));
            case "get":
                {
                    var target = Str(r, "target");
                    return target == "notepad" ? WindowText(NotepadEdit()) : Ui(() => fields[target].Text);
                }
            case "set":
                {
                    var target = Str(r, "target");
                    var text = Str(r, "text");
                    if (target == "notepad") SendMessage(NotepadEdit(), 0x000C, IntPtr.Zero, text);
                    else Ui(() => { fields[target].Text = text; fields[target].SelectionStart = text.Length; return true; });
                    lock (changes) if (changes.ContainsKey(target)) changes[target].Clear();
                    return true;
                }
            case "changes": lock (changes) return changes[Str(r, "target")].ToArray();
            case "openNotepad": return OpenNotepad();
            case "setClipboard": { var text = Str(r, "text"); return Ui(() => { Clipboard.SetText(text); return true; }); }
            case "getClipboard": return Ui(() => Clipboard.ContainsText() ? Clipboard.GetText() : "");
            case "down": foreach (var key in r.GetProperty("keys").EnumerateArray()) { Key(key.GetString(), false); Thread.Sleep(15); } return true;
            case "up": foreach (var key in r.GetProperty("keys").EnumerateArray()) { Key(key.GetString(), true); Thread.Sleep(15); } return true;
            case "type": foreach (var c in Str(r, "text")) { Unicode(c, false); Unicode(c, true); Thread.Sleep(5); } return true;
            case "foreground": return Describe(GetForegroundWindow());
            case "watchStart": StartWatch(); return true;
            case "watchStop": watching = false; watcher?.Join(); lock (seen) return seen.ToArray();
            case "screenshot": Screenshot(Str(r, "path")); return true;
            case "windows": return Windows(r.GetProperty("pid").GetInt32());
            case "focusClass": return FocusClass(Str(r, "className"));
            case "focusTitle": return FocusWindow(h => Title(h).Contains(Str(r, "prefix")), Str(r, "prefix"));
            case "focusExact": return FocusWindow(h => Title(h) == Str(r, "title"), Str(r, "title"));
            case "title": { var window = Find(h => Title(h).Contains(Str(r, "prefix"))); return window == IntPtr.Zero ? "" : Title(window); }
            case "launch": return Process.Start(new ProcessStartInfo(Str(r, "file"), Str(r, "arguments")) { UseShellExecute = true }).Id;
            case "close": PostMessage((IntPtr)r.GetProperty("hwnd").GetInt64(), 0x0010, IntPtr.Zero, IntPtr.Zero); return true;
            case "backdrop": { var on = r.GetProperty("on").GetBoolean(); return Ui(() => Backdrop(on)); }
            case "paint": return Paint(Int(r, "x"), Int(r, "y"), Int(r, "w"), Int(r, "h"), Str(r, "path"));
            case "click": Click(Int(r, "x"), Int(r, "y")); return true;
            case "setImage": return Ui(() => { using var image = TestImage(); Clipboard.SetImage(image); return true; });
            case "checkImage": return Ui(CheckImage);
            case "speak": return Speak(Str(r, "path"), Str(r, "text"));
            default: throw new InvalidOperationException("unknown command " + cmd);
        }
    }

    private static int Int(JsonElement r, string name) => (int)Math.Round(r.GetProperty(name).GetDouble());

    // Every top-level window of one process, with what a person would see of it.
    private static object Windows(int pid)
    {
        var list = new List<object>();
        EnumWindows((h, p) =>
        {
            if (GetPid(h) != pid) return true;
            var title = new StringBuilder(256);
            GetWindowText(h, title, 256);
            GetWindowRect(h, out var r);
            DwmGetWindowAttribute(h, 14, out var cloaked, 4);
            var work = Screen.FromHandle(h).WorkingArea;
            var screen = Screen.FromHandle(h).Bounds;
            list.Add(new Dictionary<string, object>
            {
                ["hwnd"] = h.ToInt64(),
                ["title"] = title.ToString(),
                ["visible"] = IsWindowVisible(h) && cloaked == 0 && !IsIconic(h),
                ["focused"] = GetForegroundWindow() == h,
                ["x"] = r.Left, ["y"] = r.Top, ["w"] = r.Right - r.Left, ["h"] = r.Bottom - r.Top,
                ["workBottom"] = work.Bottom, ["screenWidth"] = screen.Width, ["screenHeight"] = screen.Height,
                ["noActivate"] = (GetWindowLong(h, -20) & 0x08000000) != 0,
            });
            return true;
        }, IntPtr.Zero);
        return list;
    }

    private static string Title(IntPtr window)
    {
        var title = new StringBuilder(256);
        GetWindowText(window, title, 256);
        return title.ToString();
    }

    private static IntPtr Find(Func<IntPtr, bool> wanted)
    {
        var found = IntPtr.Zero;
        EnumWindows((h, p) => { if (IsWindowVisible(h) && wanted(h)) found = h; return true; }, IntPtr.Zero);
        return found;
    }

    private static object FocusClass(string className) => FocusWindow(h => ClassName(h) == className, className);

    private static object FocusWindow(Func<IntPtr, bool> wanted, string what)
    {
        for (int i = 0; i < 150; i++)
        {
            var found = Find(wanted);
            if (found != IntPtr.Zero)
            {
                Force(found);
                Thread.Sleep(50);
                if (GetForegroundWindow() == found) return found.ToInt64();
            }
            Thread.Sleep(200);
        }
        throw new InvalidOperationException("no focusable window: " + what);
    }

    // A white sheet behind everything, so that a dark pill cannot be mistaken for a dark desktop.
    private static bool Backdrop(bool on)
    {
        if (!on) { backdrop?.Close(); backdrop = null; return true; }
        backdrop = new Form { Text = "Uttered test backdrop", FormBorderStyle = FormBorderStyle.None, BackColor = Color.White, ShowInTaskbar = false, StartPosition = FormStartPosition.Manual, Bounds = Screen.PrimaryScreen.WorkingArea };
        backdrop.Show();
        form.BringToFront();
        return true;
    }

    // Counts the pixels of a rectangle that have the colour of the bar's pill.
    private static object Paint(int x, int y, int w, int h, string path)
    {
        using var image = new Bitmap(Math.Max(1, w), Math.Max(1, h));
        using (var g = Graphics.FromImage(image)) g.CopyFromScreen(x, y, 0, 0, image.Size);
        image.Save(path, ImageFormat.Png);
        int dark = 0;
        for (int i = 0; i < image.Width; i++)
            for (int j = 0; j < image.Height; j++)
            {
                var c = image.GetPixel(i, j);
                if (Math.Abs(c.R - 18) <= 8 && Math.Abs(c.G - 17) <= 8 && Math.Abs(c.B - 16) <= 8) dark++;
            }
        return dark;
    }

    private static void Click(int x, int y)
    {
        SetCursorPos(x, y);
        Thread.Sleep(250);
        foreach (var flags in new uint[] { 0x0002, 0x0004 })
        {
            var input = new[] { new INPUT { type = 0, u = new InputUnion { mi = new MOUSEINPUT { dwFlags = flags } } } };
            SendInput(1, input, Marshal.SizeOf<INPUT>());
            Thread.Sleep(60);
        }
        Thread.Sleep(100);
        SetCursorPos(Screen.PrimaryScreen.Bounds.Width - 20, 20);
    }

    private static Bitmap TestImage()
    {
        var image = new Bitmap(37, 23);
        using var g = Graphics.FromImage(image);
        g.Clear(Color.FromArgb(255, 12, 200, 90));
        return image;
    }

    private static bool CheckImage()
    {
        if (!Clipboard.ContainsImage()) return false;
        using var image = new Bitmap(Clipboard.GetImage());
        var c = image.GetPixel(5, 5);
        return image.Width == 37 && image.Height == 23 && c.R == 12 && c.G == 200 && c.B == 90;
    }

    // Writes 16 kHz mono speech made by the Windows voice, so the expected words are known.
    private static double Speak(string path, string text)
    {
        using (var voice = new SpeechSynthesizer())
        {
            voice.SetOutputToWaveFile(path, new SpeechAudioFormatInfo(16000, AudioBitsPerSample.Sixteen, AudioChannel.Mono));
            voice.Rate = -1;
            voice.Speak(text);
        }
        return (new FileInfo(path).Length - 44) / 32000.0;
    }

    private static object Focus(string target)
    {
        var window = target == "notepad" ? notepad : Ui(() => form.Handle);
        for (int attempt = 0; attempt < 10; attempt++)
        {
            Force(window);
            if (target != "notepad") Ui(() => { fields[target].Focus(); return true; });
            Thread.Sleep(150);
            if (GetForegroundWindow() == window) return true;
        }
        throw new InvalidOperationException("could not focus " + target + "; foreground is " + JsonSerializer.Serialize(Describe(GetForegroundWindow())));
    }

    private static void Force(IntPtr window)
    {
        var current = GetCurrentThreadId();
        var other = GetWindowThreadProcessId(GetForegroundWindow(), out _);
        if (other != current) AttachThreadInput(current, other, true);
        ShowWindow(window, 9);
        BringWindowToTop(window);
        SetForegroundWindow(window);
        if (other != current) AttachThreadInput(current, other, false);
    }

    private static object OpenNotepad()
    {
        var file = Path.Combine(Path.GetTempPath(), "uttered-e2e.txt");
        File.WriteAllText(file, "");
        notepadProcess = Process.Start(new ProcessStartInfo("notepad.exe", "\"" + file + "\"") { UseShellExecute = true });
        for (int i = 0; i < 100; i++)
        {
            Thread.Sleep(200);
            EnumWindows((h, p) =>
            {
                var title = new StringBuilder(256);
                GetWindowText(h, title, 256);
                if (IsWindowVisible(h) && title.ToString().StartsWith("uttered-e2e")) notepad = h;
                return true;
            }, IntPtr.Zero);
            if (notepad != IntPtr.Zero) return NotepadEdit() != IntPtr.Zero;
        }
        throw new InvalidOperationException("Notepad window did not appear");
    }

    private static IntPtr NotepadEdit()
    {
        var found = IntPtr.Zero;
        EnumChildWindows(notepad, (h, p) =>
        {
            var name = ClassName(h);
            if (name == "Edit" || name == "RichEditD2DPT") { found = h; return false; }
            return true;
        }, IntPtr.Zero);
        if (found == IntPtr.Zero) throw new InvalidOperationException("Notepad has no edit control");
        return found;
    }

    private static string WindowText(IntPtr window)
    {
        var length = (int)SendMessage(window, 0x000E, IntPtr.Zero, IntPtr.Zero);
        var text = new StringBuilder(length + 1);
        SendMessage(window, 0x000D, (IntPtr)(length + 1), text);
        return text.ToString();
    }

    private static string ClassName(IntPtr window)
    {
        var name = new StringBuilder(256);
        GetClassName(window, name, 256);
        return name.ToString();
    }

    private static Dictionary<string, object> Describe(IntPtr window)
    {
        GetWindowThreadProcessId(window, out var pid);
        var process = "";
        try { process = Process.GetProcessById((int)GetPid(window)).ProcessName; } catch (ArgumentException) { }
        var title = new StringBuilder(256);
        GetWindowText(window, title, 256);
        return new Dictionary<string, object> { ["process"] = process, ["title"] = title.ToString(), ["className"] = ClassName(window) };
    }

    private static uint GetPid(IntPtr window)
    {
        GetWindowThreadProcessId(window, out var pid);
        return pid;
    }

    private static void StartWatch()
    {
        lock (seen) seen.Clear();
        watching = true;
        watcher = new Thread(() =>
        {
            var last = IntPtr.Zero;
            while (watching)
            {
                var now = GetForegroundWindow();
                if (now != last && now != IntPtr.Zero) { var d = Describe(now); lock (seen) seen.Add(d); last = now; }
                Thread.Sleep(10);
            }
        }) { IsBackground = true };
        watcher.Start();
    }

    private static void Screenshot(string path)
    {
        var area = Screen.PrimaryScreen.Bounds;
        using var image = new Bitmap(area.Width, area.Height);
        using (var g = Graphics.FromImage(image)) g.CopyFromScreen(area.Location, Point.Empty, area.Size);
        image.Save(path, ImageFormat.Png);
    }

    private static void Key(string name, bool up)
    {
        ushort vk;
        bool extended = false;
        switch (name)
        {
            case "Ctrl": vk = 0xA2; break;
            case "Alt": vk = 0xA4; break;
            case "Shift": vk = 0xA0; break;
            case "Meta": vk = 0x5B; extended = true; break;
            case "Space": vk = 0x20; break;
            case "Escape": vk = 0x1B; break;
            case "Enter": vk = 0x0D; break;
            default:
                if (name.Length != 1) throw new InvalidOperationException("unknown key " + name);
                vk = char.ToUpperInvariant(name[0]);
                break;
        }
        uint flags = (up ? 2u : 0u) | (extended ? 1u : 0u);
        Send(new KEYBDINPUT { wVk = vk, wScan = (ushort)MapVirtualKey(vk, 0), dwFlags = flags });
    }

    private static void Unicode(char c, bool up) => Send(new KEYBDINPUT { wScan = c, dwFlags = 4u | (up ? 2u : 0u) });

    private static void Send(KEYBDINPUT key)
    {
        var input = new[] { new INPUT { type = 1, u = new InputUnion { ki = key } } };
        if (SendInput(1, input, Marshal.SizeOf<INPUT>()) != 1)
            throw new InvalidOperationException("SendInput failed: " + Marshal.GetLastWin32Error());
    }

    [StructLayout(LayoutKind.Sequential)] private struct KEYBDINPUT { public ushort wVk; public ushort wScan; public uint dwFlags; public uint time; public IntPtr dwExtraInfo; }
    [StructLayout(LayoutKind.Sequential)] private struct MOUSEINPUT { public int dx; public int dy; public uint mouseData; public uint dwFlags; public uint time; public IntPtr dwExtraInfo; }
    [StructLayout(LayoutKind.Explicit)] private struct InputUnion { [FieldOffset(0)] public MOUSEINPUT mi; [FieldOffset(0)] public KEYBDINPUT ki; }
    [StructLayout(LayoutKind.Sequential)] private struct INPUT { public uint type; public InputUnion u; }

    [StructLayout(LayoutKind.Sequential)] private struct RECT { public int Left; public int Top; public int Right; public int Bottom; }
    [DllImport("user32.dll")] private static extern bool GetWindowRect(IntPtr window, out RECT rect);
    [DllImport("user32.dll")] private static extern bool IsIconic(IntPtr window);
    [DllImport("user32.dll")] private static extern int GetWindowLong(IntPtr window, int index);
    [DllImport("user32.dll")] private static extern bool PostMessage(IntPtr window, uint message, IntPtr wParam, IntPtr lParam);
    [DllImport("user32.dll")] private static extern bool SetCursorPos(int x, int y);
    [DllImport("dwmapi.dll")] private static extern int DwmGetWindowAttribute(IntPtr window, int attribute, out int value, int size);
    private delegate bool EnumProc(IntPtr window, IntPtr param);
    [DllImport("user32.dll", SetLastError = true)] private static extern uint SendInput(uint count, INPUT[] inputs, int size);
    [DllImport("user32.dll")] private static extern uint MapVirtualKey(uint code, uint type);
    [DllImport("user32.dll")] private static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] private static extern bool SetForegroundWindow(IntPtr window);
    [DllImport("user32.dll")] private static extern bool BringWindowToTop(IntPtr window);
    [DllImport("user32.dll")] private static extern bool ShowWindow(IntPtr window, int command);
    [DllImport("user32.dll")] private static extern bool AttachThreadInput(uint from, uint to, bool attach);
    [DllImport("user32.dll")] private static extern uint GetWindowThreadProcessId(IntPtr window, out uint processId);
    [DllImport("kernel32.dll")] private static extern uint GetCurrentThreadId();
    [DllImport("user32.dll")] private static extern bool EnumWindows(EnumProc proc, IntPtr param);
    [DllImport("user32.dll")] private static extern bool EnumChildWindows(IntPtr parent, EnumProc proc, IntPtr param);
    [DllImport("user32.dll")] private static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern int GetWindowText(IntPtr window, StringBuilder text, int max);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern int GetClassName(IntPtr window, StringBuilder text, int max);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern IntPtr SendMessage(IntPtr window, uint message, IntPtr wParam, IntPtr lParam);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern IntPtr SendMessage(IntPtr window, uint message, IntPtr wParam, StringBuilder lParam);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern IntPtr SendMessage(IntPtr window, uint message, IntPtr wParam, string lParam);
    [DllImport("user32.dll")] private static extern bool SetProcessDPIAware();
}
