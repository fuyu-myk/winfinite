# Looks at how Explorer treats a hidden taskbar and a bar of another program.
param([string] $Pictures = 'pictures')
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
if ($env:GITHUB_ACTIONS -ne 'true') {
    throw 'This script changes the machine. Run it only on disposable virtual machines.'
}
. "$PSScriptRoot\desk.ps1"
New-Item -ItemType Directory $Pictures -Force | Out-Null
Add-Type @'
using System;
using System.Runtime.InteropServices;
using System.Text;
public static class Tray {
    [StructLayout(LayoutKind.Sequential)] public struct Data { public int Size; public IntPtr Window; public uint Message, Edge; public int Left, Top, Right, Bottom; public IntPtr Value; }
    [DllImport("shell32.dll")] static extern IntPtr SHAppBarMessage(uint message, ref Data data);
    public struct Rect { public int Left, Top, Right, Bottom; }
    [DllImport("user32.dll")] static extern bool SystemParametersInfo(uint action, uint a, out Rect rect, uint b);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindow(string type, string title);
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr window, out Rect rect);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr window);
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr window, uint message, IntPtr first, IntPtr second);
    public static IntPtr Main { get { return FindWindow("Shell_TrayWnd", null); } }
    static Data Make(IntPtr window) { return new Data { Size = Marshal.SizeOf(typeof(Data)), Window = window }; }
    public static bool IsAutoHide() { var data = Make(Main); return ((int)SHAppBarMessage(4, ref data) & 1) != 0; }
    public static void SetAutoHide(bool on) { var data = Make(Main); data.Value = (IntPtr)(on ? 1 : 0); SHAppBarMessage(10, ref data); }
    public static void Remove(IntPtr window) { var data = Make(window); SHAppBarMessage(1, ref data); }
    public static string Work() { Rect r; SystemParametersInfo(48, 0, out r, 0); return r.Left + "," + r.Top + "," + r.Right + "," + r.Bottom; }
    public static string State() {
        Rect place; GetWindowRect(Main, out place);
        return "auto-hide " + IsAutoHide() + ", visible " + IsWindowVisible(Main) + ", at " + place.Left + "," + place.Top + "," + place.Right + "," + place.Bottom + ", work " + Work();
    }
}
'@
$child = @'
param([string] $Log, [int] $Height)
Add-Type -ReferencedAssemblies System.Windows.Forms, System.Drawing @"
using System;
using System.IO;
using System.Runtime.InteropServices;
using System.Windows.Forms;
public class Bar : Form {
    [StructLayout(LayoutKind.Sequential)] public struct Data { public int Size; public IntPtr Window; public uint Message, Edge; public int Left, Top, Right, Bottom; public IntPtr Value; }
    [DllImport("shell32.dll")] static extern IntPtr SHAppBarMessage(uint message, ref Data data);
    [DllImport("user32.dll")] static extern bool RegisterShellHookWindow(IntPtr window);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern uint RegisterWindowMessage(string name);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindow(string type, string title);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window, out uint process);
    [DllImport("user32.dll")] static extern bool SetProcessDPIAware();
    delegate void Hook(IntPtr hook, uint what, IntPtr window, int item, int child, uint thread, uint time);
    [DllImport("user32.dll")] static extern IntPtr SetWinEventHook(uint first, uint last, IntPtr module, Hook hook, uint process, uint thread, uint flags);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr window, System.Text.StringBuilder text, int size);
    StreamWriter log; uint shell; uint created; Hook kept;
    void Say(string text) { log.WriteLine(DateTime.Now.ToString("HH:mm:ss.fff") + " " + text); }
    string Name(IntPtr window) { var text = new System.Text.StringBuilder(80); GetClassName(window, text, 80); return text.ToString(); }
    public Bar(string file, int height) {
        SetProcessDPIAware();
        log = new StreamWriter(new FileStream(file, FileMode.Create, FileAccess.Write, FileShare.ReadWrite)); log.AutoFlush = true;
        FormBorderStyle = FormBorderStyle.None; ShowInTaskbar = false;
        var handle = Handle;
        shell = RegisterWindowMessage("SHELLHOOK"); created = RegisterWindowMessage("TaskbarCreated");
        Say("shell hook " + RegisterShellHookWindow(handle) + ", window " + handle);
        uint explorer; GetWindowThreadProcessId(FindWindow("Shell_TrayWnd", null), out explorer);
        kept = (hook, what, window, item, part, thread, time) => { if (item == 0) { var name = Name(window); if (name.Contains("Tray") || what != 0x8002) Say("event " + what.ToString("x") + " " + name); } };
        SetWinEventHook(0x8002, 0x8003, IntPtr.Zero, kept, explorer, 0, 0);
        SetWinEventHook(3, 3, IntPtr.Zero, kept, 0, 0, 0);
        if (height > 0) {
            var screen = Screen.PrimaryScreen.Bounds;
            var data = new Data { Size = Marshal.SizeOf(typeof(Data)), Window = handle, Message = 0x8001, Edge = 3, Left = 0, Right = screen.Width, Top = screen.Height - height, Bottom = screen.Height };
            Say("new " + SHAppBarMessage(0, ref data));
            SHAppBarMessage(2, ref data); Say("asked, got " + data.Top + " to " + data.Bottom);
            data.Top = data.Bottom - height;
            SHAppBarMessage(3, ref data); Say("set, got " + data.Top + " to " + data.Bottom);
        }
    }
    protected override void SetVisibleCore(bool value) { base.SetVisibleCore(false); }
    protected override void WndProc(ref Message m) {
        if (m.Msg == 0x8001) Say("bar message " + m.WParam + " " + m.LParam);
        if (m.Msg == 0x1a) Say("settings " + m.WParam);
        if ((uint)m.Msg == shell) Say("shell " + m.WParam + " " + Name(m.LParam));
        if ((uint)m.Msg == created) Say("taskbar created");
        base.WndProc(ref m);
    }
}
"@
[System.Windows.Forms.Application]::Run((New-Object Bar $Log, $Height))
'@
Set-Content child.ps1 $child
function Start-Bar($Log, $Height) {
    Start-Process powershell -ArgumentList '-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', "$PWD\child.ps1", '-Log', "$PWD\$Log", '-Height', $Height -PassThru -WindowStyle Hidden
}
function Show-Log($Log) { Get-Content $Log | ForEach-Object { Write-Host "    $_" } }
function Say($Name) { Write-Host "$Name`: $([Tray]::State()), $([Desk]::InFront())" }

foreach ($round in 1..10) {
    $titles = 'System Properties', 'Performance Options', 'Virtual Memory'
    $titles | ForEach-Object { [Desk]::FindWindow('#32770', $_) } | Where-Object { $_ -ne [IntPtr]::Zero } | ForEach-Object { [Desk]::Close($_) }
    Start-Sleep -Milliseconds 300
}
(New-Object -ComObject Shell.Application).MinimizeAll()
Start-Sleep 1
Write-Host "build $([Environment]::OSVersion.Version)"
Say 'before'
Save-Picture '01 before'
$bar = Start-Bar 'one.txt' 76
Start-Sleep 6
Say 'a bar beside the taskbar'
[Tray]::SetAutoHide($true)
Start-Sleep 1
Say 'auto-hide'
[Desk]::ShowWindow([Tray]::Main, 0) | Out-Null
Start-Sleep 2
Say 'hidden'
Save-Picture '02 hidden'
$notepad = Start-Process notepad -PassThru
Start-Sleep 3
Say 'notepad'
$notepad.Refresh()
[Desk]::ShowWindow($notepad.MainWindowHandle, 3) | Out-Null
Start-Sleep 1
$place = [Desk]::Place($notepad.MainWindowHandle)
Write-Host "maximised to $($place.Left),$($place.Top),$($place.Right),$($place.Bottom)"
Save-Picture '03 maximised'

Write-Host '--- Start'
[Desk]::Press(@(0x5B))
Start-Sleep 2
Say 'Start'
Save-Picture '04 start'
[Desk]::Press(@(0x5B))
Start-Sleep 1
Say 'Start again'
Write-Host '--- notifications'
[Desk]::Press(@(0x5B, 0x4E))
Start-Sleep 2
Say 'Win+N'
Save-Picture '05 notifications'
[Desk]::Press(@($Escape))
Start-Sleep 1
Say 'after Escape'
Write-Host '--- showing the taskbar for a moment'
[Desk]::ShowWindow([Tray]::Main, 8) | Out-Null
Start-Sleep -Milliseconds 300
Say 'shown'
Write-Host "to the front: $([Tray]::SetForegroundWindow([Tray]::Main))"
Start-Sleep 1
Say 'after 1 s'
Save-Picture '06 taskbar'
Start-Sleep 3
Say 'after 4 s'
Save-Picture '07 taskbar later'
[Desk]::Click(500, 300)
Start-Sleep 2
Say 'after a click elsewhere'
Save-Picture '08 clicked elsewhere'
[Desk]::ShowWindow([Tray]::Main, 0) | Out-Null
Write-Host '--- full screen'
$full = @'
Add-Type -AssemblyName System.Windows.Forms
Add-Type 'using System.Runtime.InteropServices; public static class Dpi { [DllImport("user32.dll")] public static extern bool SetProcessDPIAware(); }'
[Dpi]::SetProcessDPIAware() | Out-Null
$form = New-Object Windows.Forms.Form
$form.Text = 'Full'
$form.Size = New-Object Drawing.Size 500, 300
$timer = New-Object Windows.Forms.Timer
$timer.Interval = 3000
$timer.Add_Tick({ if ($form.FormBorderStyle -eq 'None') { $form.FormBorderStyle = 'Sizable'; $form.SetBounds(50, 50, 500, 300) } else { $form.FormBorderStyle = 'None'; $form.Bounds = [Windows.Forms.Screen]::PrimaryScreen.Bounds } })
$timer.Start()
[Windows.Forms.Application]::Run($form)
'@
Set-Content full.ps1 $full
$fullscreen = Start-Process powershell -ArgumentList '-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', "$PWD\full.ps1" -PassThru -WindowStyle Hidden
foreach ($step in 1..12) { Start-Sleep 1; Write-Host "$(Get-Date -Format 'HH:mm:ss.fff') $([Desk]::InFront())" }
Stop-Process $fullscreen
Start-Sleep 1
Show-Log 'one.txt'

Write-Host '--- the bar is killed'
Say 'before'
Stop-Process $bar
Start-Sleep 2
Say 'killed'
[Desk]::ShowWindow([Tray]::Main, 8) | Out-Null
[Tray]::SetAutoHide($false)
Start-Sleep 1
Say 'taskbar back'
Save-Picture '09 back'
$bar = Start-Bar 'two.txt' 76
Start-Sleep 5
Say 'another bar'
$window = [IntPtr][long]((Get-Content two.txt -First 1) -replace '.*window ', '')
Stop-Process $bar
Start-Sleep 1
Say 'killed'
[Tray]::Remove($window)
Start-Sleep 1
Say 'removed for it'
