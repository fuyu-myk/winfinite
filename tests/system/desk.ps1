# What the tests of the user interface need to press keys and to look at the screen.
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type @'
using System;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Text;
public static class Desk {
    delegate bool Visit(IntPtr window, IntPtr data);
    [DllImport("user32.dll")] static extern bool EnumWindows(Visit visit, IntPtr data);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window, out uint process);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr window, StringBuilder text, int size);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr window, StringBuilder text, int size);
    [DllImport("user32.dll")] static extern bool PostMessage(IntPtr window, uint message, IntPtr first, IntPtr second);
    public static void Close(IntPtr window) { PostMessage(window, 0x10, IntPtr.Zero, IntPtr.Zero); }
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr window, out Rect rect);
    [DllImport("user32.dll")] static extern void keybd_event(byte key, byte scan, uint flags, UIntPtr extra);
    [DllImport("user32.dll")] static extern bool SetProcessDPIAware();
    [DllImport("user32.dll")] static extern bool RegisterHotKey(IntPtr window, int id, uint modifiers, uint key);
    [DllImport("user32.dll")] static extern bool UnregisterHotKey(IntPtr window, int id);
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr window, int x, int y, int width, int height, bool redraw);
    [DllImport("user32.dll")] static extern int GetWindowRgnBox(IntPtr window, out Rect rect);
    [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr window, int how);
    [DllImport("user32.dll")] static extern IntPtr GetWindowLongPtr(IntPtr window, int index);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindow(string type, string title);
    [DllImport("user32.dll")] static extern void mouse_event(uint flags, int x, int y, uint data, UIntPtr extra);
    public struct Rect { public int Left, Top, Right, Bottom; }

    static Desk() { SetProcessDPIAware(); }

    public static IntPtr Find(int process, string title) {
        IntPtr found = IntPtr.Zero;
        EnumWindows((window, data) => {
            uint owner;
            GetWindowThreadProcessId(window, out owner);
            var text = new StringBuilder(256);
            GetWindowText(window, text, 256);
            if (owner == process && text.ToString() == title) { found = window; return false; }
            return true;
        }, IntPtr.Zero);
        return found;
    }
    public static Rect Place(IntPtr window) { Rect rect; GetWindowRect(window, out rect); return rect; }
    [DllImport("user32.dll")] static extern IntPtr GetDC(IntPtr window);
    [DllImport("gdi32.dll")] static extern uint GetPixel(IntPtr canvas, int x, int y);
    static readonly IntPtr Screen = GetDC(IntPtr.Zero);

    [DllImport("gdi32.dll")] static extern IntPtr CreateCompatibleDC(IntPtr canvas);
    [DllImport("gdi32.dll")] static extern IntPtr CreateCompatibleBitmap(IntPtr canvas, int width, int height);
    [DllImport("gdi32.dll")] static extern IntPtr SelectObject(IntPtr canvas, IntPtr item);
    [DllImport("gdi32.dll")] static extern bool DeleteDC(IntPtr canvas);
    [DllImport("gdi32.dll")] static extern bool DeleteObject(IntPtr item);
    [DllImport("gdi32.dll")] static extern bool BitBlt(IntPtr to, int x, int y, int width, int height, IntPtr from, int fromX, int fromY, uint mode);
    [DllImport("user32.dll")] static extern int GetSystemMetrics(int index);

    // Milliseconds until the window has the keyboard and until it is painted, or -1. The window may
    // move when it opens, so all of the screen is remembered.
    public static double[] UntilUsable(IntPtr window, int seconds, params byte[] keys) {
        int width = GetSystemMetrics(0), height = GetSystemMetrics(1);
        IntPtr before = CreateCompatibleDC(Screen), picture = CreateCompatibleBitmap(Screen, width, height);
        IntPtr previous = SelectObject(before, picture);
        BitBlt(before, 0, 0, width, height, Screen, 0, 0, 0x00CC0020);
        double focused = -1, painted = -1;
        var watch = Stopwatch.StartNew();
        Press(keys);
        while (watch.Elapsed.TotalSeconds < seconds && (focused < 0 || painted < 0)) {
            if (focused < 0 && GetForegroundWindow() == window) focused = watch.Elapsed.TotalMilliseconds;
            if (painted < 0 && IsWindowVisible(window)) {
                var place = Place(window);
                int x = place.Left + 6, y = place.Top + 6;
                if (GetPixel(Screen, x, y) != GetPixel(before, x, y)) painted = watch.Elapsed.TotalMilliseconds;
            }
        }
        SelectObject(before, previous);
        DeleteObject(picture);
        DeleteDC(before);
        return new[] { focused, painted };
    }
    // Milliseconds until something is painted this far below the top of the window, or -1.
    public static double UntilPainted(IntPtr window, int below, params byte[] keys) {
        var place = Place(window);
        uint before = GetPixel(Screen, place.Left + 6, place.Top + below);
        var watch = Stopwatch.StartNew();
        Press(keys);
        while (watch.ElapsedMilliseconds < 5000)
            if (GetPixel(Screen, place.Left + 6, place.Top + below) != before) return watch.Elapsed.TotalMilliseconds;
        return -1;
    }
    public static bool TakeHotkey() { return RegisterHotKey(IntPtr.Zero, 1, 1, 0x20); }
    public static bool FreeHotkey() { return UnregisterHotKey(IntPtr.Zero, 1); }
    // Nobody can press a button in the same moment as the pointer arrives.
    static void Tap(int x, int y, uint down, uint up) {
        SetCursorPos(x + 2, y);
        System.Threading.Thread.Sleep(30);
        SetCursorPos(x, y);
        System.Threading.Thread.Sleep(30);
        mouse_event(down, 0, 0, 0, UIntPtr.Zero);
        System.Threading.Thread.Sleep(30);
        mouse_event(up, 0, 0, 0, UIntPtr.Zero);
    }
    public static void Click(int x, int y) { Tap(x, y, 2, 4); }
    // Wherever the mouse is.
    public static void RightClickHere() { mouse_event(8, 0, 0, 0, UIntPtr.Zero); System.Threading.Thread.Sleep(60); mouse_event(16, 0, 0, 0, UIntPtr.Zero); }
    public static void RightClick(int x, int y) { Tap(x, y, 8, 16); }
    public static string InFront() {
        var title = new StringBuilder(80);
        var type = new StringBuilder(80);
        IntPtr window = GetForegroundWindow();
        GetWindowText(window, title, title.Capacity);
        GetClassName(window, type, type.Capacity);
        return "in front: " + type + " '" + title + "'";
    }
    [DllImport("user32.dll")] static extern IntPtr GetWindow(IntPtr window, uint which);
    [DllImport("user32.dll")] static extern IntPtr WindowFromPoint(Point point);
    [DllImport("user32.dll")] static extern IntPtr GetAncestor(IntPtr window, uint which);
    [StructLayout(LayoutKind.Sequential)] public struct Point { public int X, Y; }
    // The window that someone sees there.
    public static IntPtr At(int x, int y) { return GetAncestor(WindowFromPoint(new Point { X = x, Y = y }), 2); }
    [DllImport("kernel32.dll")] static extern bool QueryProcessCycleTime(IntPtr process, out ulong cycles);
    [DllImport("kernel32.dll")] static extern bool QueryThreadCycleTime(IntPtr thread, out ulong cycles);
    [DllImport("kernel32.dll")] static extern IntPtr GetCurrentThread();
    static readonly double CyclesPerMs = Calibrate();
    static double Calibrate() {
        double most = 0;
        for (int round = 0; round < 10; round++) {
            ulong before, after;
            QueryThreadCycleTime(GetCurrentThread(), out before);
            var watch = Stopwatch.StartNew();
            while (watch.Elapsed.TotalMilliseconds < 20) { }
            QueryThreadCycleTime(GetCurrentThread(), out after);
            most = Math.Max(most, (after - before) / watch.Elapsed.TotalMilliseconds);
        }
        return most;
    }
    // Milliseconds of processor time. The usual counter misses work that is shorter than 16 ms.
    public static double Work(IntPtr process) {
        ulong cycles;
        QueryProcessCycleTime(process, out cycles);
        return cycles / CyclesPerMs;
    }
    [DllImport("user32.dll")] static extern IntPtr SendMessageTimeout(IntPtr window, uint message, IntPtr w, IntPtr l, uint flags, uint wait, out IntPtr result);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindowEx(IntPtr parent, IntPtr after, string type, string title);
    // Where Explorer keeps the icons and the picture.
    public static string Layout() {
        var text = "";
        EnumWindows((window, data) => {
            var type = new StringBuilder(64);
            GetClassName(window, type, 64);
            if ((type.ToString() == "WorkerW" || type.ToString() == "Progman") && IsWindowVisible(window)) {
                bool icons = FindWindowEx(window, IntPtr.Zero, "SHELLDLL_DefView", null) != IntPtr.Zero;
                bool picture = FindWindowEx(window, IntPtr.Zero, "WorkerW", null) != IntPtr.Zero;
                text += type + (icons ? " with icons" : "") + (picture ? " with a picture" : "") + "; ";
            }
            return true;
        }, IntPtr.Zero);
        return text;
    }
    // Programs for moving wallpapers ask Explorer like this to put the icons into a window of their own.
    public static void SplitDesktop() {
        IntPtr result;
        SendMessageTimeout(FindWindow("Progman", null), 0x052C, (IntPtr)13, (IntPtr)1, 0, 1000, out result);
    }
    // Pressed and let go before anyone can react.
    public static void Tap(int x, int y) {
        SetCursorPos(x, y);
        System.Threading.Thread.Sleep(100);
        mouse_event(2, 0, 0, 0, UIntPtr.Zero);
        mouse_event(4, 0, 0, 0, UIntPtr.Zero);
    }
    public static bool IsBehind(IntPtr window, IntPtr other) {
        for (var next = GetWindow(other, 2); next != IntPtr.Zero; next = GetWindow(next, 2)) if (next == window) return true;
        return false;
    }
    public static void Hold(int x, int y) {
        SetCursorPos(x + 2, y);
        System.Threading.Thread.Sleep(60);
        SetCursorPos(x, y);
        System.Threading.Thread.Sleep(80);
        mouse_event(2, 0, 0, 0, UIntPtr.Zero);
        System.Threading.Thread.Sleep(80);
    }
    public static void Glide(int x, int y) {
        Point from;
        GetCursorPos(out from);
        for (int step = 1; step <= 30; step++) {
            System.Threading.Thread.Sleep(15);
            SetCursorPos(from.X + (x - from.X) * step / 30, from.Y + (y - from.Y) * step / 30);
        }
    }
    public static void Release() { mouse_event(4, 0, 0, 0, UIntPtr.Zero); }
    [DllImport("user32.dll")] static extern bool GetCursorPos(out Point place);
    public static void Drag(int x, int y, int toX, int toY) {
        SetCursorPos(x, y);
        System.Threading.Thread.Sleep(80);
        mouse_event(2, 0, 0, 0, UIntPtr.Zero);
        for (int step = 1; step <= 30; step++) {
            System.Threading.Thread.Sleep(15);
            SetCursorPos(x + (toX - x) * step / 30, y + (toY - y) * step / 30);
        }
        System.Threading.Thread.Sleep(80);
        mouse_event(4, 0, 0, 0, UIntPtr.Zero);
    }
    // Like a drag, but faster than programs can follow, and let go on the way.
    public static void Flick(int x, int y, int toX, int toY) {
        SetCursorPos(x, y);
        System.Threading.Thread.Sleep(100);
        mouse_event(2, 0, 0, 0, UIntPtr.Zero);
        for (int step = 1; step <= 10; step++) {
            System.Threading.Thread.Sleep(5);
            SetCursorPos(x + (toX - x) * step / 10, y + (toY - y) * step / 10);
        }
        mouse_event(4, 0, 0, 0, UIntPtr.Zero);
    }
    public static void DragDown(int x, int y, int distance) {
        SetCursorPos(x, y);
        System.Threading.Thread.Sleep(50);
        mouse_event(2, 0, 0, 0, UIntPtr.Zero);
        for (int step = 0; step <= distance; step += 6) {
            System.Threading.Thread.Sleep(15);
            SetCursorPos(x, y + step);
        }
        mouse_event(4, 0, 0, 0, UIntPtr.Zero);
    }
    // The part of the screen that a window with a region covers.
    public static Rect Covered(IntPtr window) {
        Rect part, place = Place(window);
        if (!IsWindowVisible(window) || GetWindowRgnBox(window, out part) == 0) return new Rect();
        return new Rect { Left = place.Left + part.Left, Top = place.Top + part.Top, Right = place.Left + part.Right, Bottom = place.Top + part.Bottom };
    }
    public static bool IsToolWindow(IntPtr window) { return ((long)GetWindowLongPtr(window, -20) & 0x80) != 0; }
    public static int Height(IntPtr window) { var rect = Place(window); return rect.Bottom - rect.Top; }
    public static void Press(params byte[] keys) {
        foreach (var key in keys) keybd_event(key, 0, 0, UIntPtr.Zero);
        Array.Reverse(keys);
        foreach (var key in keys) keybd_event(key, 0, 2, UIntPtr.Zero);
    }
    // Milliseconds until the window is shown or hidden, or -1.
    public static double UntilVisible(IntPtr window, bool wanted, params byte[] keys) {
        var watch = Stopwatch.StartNew();
        Press(keys);
        while (watch.ElapsedMilliseconds < 5000)
            if (IsWindowVisible(window) == wanted) return watch.Elapsed.TotalMilliseconds;
        return -1;
    }
}
'@

$Alt, $Space, $Escape, $Enter, $Control = 0x12, 0x20, 0x1B, 0x0D, 0x11
$script:Failed = 0

function Check($Name, $Ok, $Detail = '') {
    if ($Ok) { Write-Host "ok    $Name" } else { Write-Host "FAIL  $Name  $Detail"; $script:Failed++ }
}

function Wait-Until($Seconds, $Condition) {
    $watch = [Diagnostics.Stopwatch]::StartNew()
    while ($watch.Elapsed.TotalSeconds -lt $Seconds) {
        if (& $Condition) { return $true }
        Start-Sleep -Milliseconds 50
    }
    return $false
}

function Save-Picture($Name) {
    $area = [Windows.Forms.Screen]::PrimaryScreen.Bounds
    $picture = New-Object Drawing.Bitmap $area.Width, $area.Height
    $canvas = [Drawing.Graphics]::FromImage($picture)
    $canvas.CopyFromScreen($area.Location, [Drawing.Point]::Empty, $area.Size)
    $picture.Save("$PWD\$Pictures\$Name.png")
    $canvas.Dispose()
    $picture.Dispose()
}

function Measure-Work($Name, $Limit) {
    $before = [Desk]::Work($ui.Handle)
    Start-Sleep 6
    $share = ([Desk]::Work($ui.Handle) - $before) / 60
    $ui.Refresh()
    Write-Host ('{0}: {1:N2} % of one processor, private memory {2:N0} MB' -f $Name, $share, ($ui.PrivateMemorySize64 / 1MB))
    Check "$Name costs less than $Limit %" ($share -lt $Limit) $share
}

# Opens and closes the island at this place five times. Each turn takes 420 ms, which is 25 pictures
# on a screen with 60 per second.
function Measure-Turns($X, $Y) {
    $before = [Desk]::Work($ui.Handle)
    $opened = 0
    foreach ($round in 1..5) {
        [Desk]::Click($X, $Y)
        if (Wait-Until 1 { [Desk]::GetForegroundWindow() -eq [Desk]::Find($ui.Id, 'WinFinite') }) { $opened++ }
        Start-Sleep -Milliseconds 700
        [Desk]::Press(@($Escape))
        Start-Sleep -Milliseconds 700
    }
    $each = ([Desk]::Work($ui.Handle) - $before) / 250
    Write-Host ('opening and closing: {0:N1} ms of processor time for each picture' -f $each)
    Check 'the island opens every time' ($opened -eq 5) $opened
    Check 'and keeps up with the screen' ($each -gt 0 -and $each -lt 10) $each
}

function Send-Text($Text) { [Windows.Forms.SendKeys]::SendWait($Text) }

# From the left edge of the settings window.
$SettingsTabs = @{ General = 58; Look = 126; Island = 189; Widgets = 263; Dock = 334; Files = 394; Windows = 465 }
function Open-Settings-Tab($Place, $Name) {
    [Desk]::Click($Place.Left + $SettingsTabs[$Name], $Place.Top + 69)
    Start-Sleep -Milliseconds 500
}
