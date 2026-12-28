# Uses the dock like a person would, ends it in every way, and compares the taskbar with before.
param([string] $Pictures = 'pictures')
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
if ($env:GITHUB_ACTIONS -ne 'true') {
    throw 'This script changes the machine. Run it only on disposable virtual machines.'
}
. "$PSScriptRoot\desk.ps1"
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class Tray {
    [StructLayout(LayoutKind.Sequential)] public struct Data { public int Size; public IntPtr Window; public uint Message, Edge; public int Left, Top, Right, Bottom; public IntPtr Value; }
    public struct Rect { public int Left, Top, Right, Bottom; }
    [DllImport("shell32.dll")] static extern IntPtr SHAppBarMessage(uint message, ref Data data);
    [DllImport("user32.dll")] static extern bool SystemParametersInfo(uint action, uint a, out Rect rect, uint b);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindow(string type, string title);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr window);
    [DllImport("user32.dll")] static extern bool PostMessage(IntPtr window, uint message, IntPtr first, IntPtr second);
    [DllImport("user32.dll")] static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] static extern void mouse_event(uint flags, int x, int y, uint data, UIntPtr extra);
    public static IntPtr Main { get { return FindWindow("Shell_TrayWnd", null); } }
    static Data Make() { return new Data { Size = Marshal.SizeOf(typeof(Data)), Window = Main }; }
    public static bool IsAutoHide() { var data = Make(); return ((int)SHAppBarMessage(4, ref data) & 1) != 0; }
    public static void SetAutoHide(bool on) { var data = Make(); data.Value = (IntPtr)(on ? 1 : 2); SHAppBarMessage(10, ref data); }
    public static string Work() { Rect r; SystemParametersInfo(48, 0, out r, 0); return r.Left + "," + r.Top + "," + r.Right + "," + r.Bottom; }
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr window, out Rect rect);
    public static int Top() { Rect r; GetWindowRect(Main, out r); return r.Top; }
    delegate bool Visit(IntPtr window, IntPtr data);
    [DllImport("user32.dll")] static extern bool EnumWindows(Visit visit, IntPtr data);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window, out int process);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr window, System.Text.StringBuilder name, int size);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr window, System.Text.StringBuilder name, int size);
    [DllImport("user32.dll", EntryPoint = "GetWindowLongPtrW")] static extern IntPtr GetStyle(IntPtr window, int part);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr GetProp(IntPtr window, string name);
    // The visible windows of a process.
    public static string Windows(int process) {
        var all = "";
        EnumWindows((window, data) => {
            int owner; Rect r;
            GetWindowThreadProcessId(window, out owner);
            if (owner != process || !IsWindowVisible(window)) return true;
            var type = new System.Text.StringBuilder(99); var title = new System.Text.StringBuilder(99);
            GetClassName(window, type, 99); GetWindowText(window, title, 99); GetWindowRect(window, out r);
            all += string.Format("    '{0}' '{1}' styles {2:X} {3:X}, withdrawn {4}, at {5},{6} to {7},{8}\n", type, title, (long)GetStyle(window, -16), (long)GetStyle(window, -20), GetProp(window, "ITaskList_Deleted") != IntPtr.Zero, r.Left, r.Top, r.Right, r.Bottom);
            return true;
        }, IntPtr.Zero);
        return all;
    }
    static string Shown(string type) { var window = FindWindow(type, null); return window == IntPtr.Zero ? "none" : IsWindowVisible(window) ? "visible" : "hidden"; }
    public static string State() { return "auto-hide " + IsAutoHide() + ", main " + Shown("Shell_TrayWnd") + ", second " + Shown("Shell_SecondaryTrayWnd") + ", work " + Work(); }
    [DllImport("user32.dll", EntryPoint = "SystemParametersInfoW")] static extern bool Tell(uint action, uint a, IntPtr value, uint b);
    // The switch for animations in the settings of Windows. Servers have it off.
    public static void SetAnimated(bool on) { Tell(0x1043, 0, (IntPtr)(on ? 1 : 0), 3); }
    // The same as "Exit Explorer" in its own menu.
    public static void LeaveExplorer() { PostMessage(Main, 0x5B4, IntPtr.Zero, IntPtr.Zero); }
    [DllImport("user32.dll")] static extern IntPtr SendMessage(IntPtr window, uint message, IntPtr first, IntPtr second);
    // What Windows tells the dock when somebody signs out.
    public static void SignOut() { SendMessage(FindWindow("WinFiniteBar", null), 0x16, (IntPtr)1, IntPtr.Zero); }
    public static void MiddleClick(int x, int y) {
        SetCursorPos(x, y);
        System.Threading.Thread.Sleep(80);
        mouse_event(0x20, 0, 0, 0, UIntPtr.Zero);
        System.Threading.Thread.Sleep(40);
        mouse_event(0x40, 0, 0, 0, UIntPtr.Zero);
    }
}
'@

$Folder = "$env:LOCALAPPDATA\WinFinite"
$Program = "$PWD\target\release\winfinite-ui.exe"
$Run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$Approved = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run'
$Notepad = "$env:SystemRoot\System32\notepad.exe"
$Characters = "$env:SystemRoot\System32\charmap.exe"
New-Item -ItemType Directory $Folder, $Pictures -Force | Out-Null
$screen = [Windows.Forms.Screen]::PrimaryScreen.Bounds
$is11 = [Environment]::OSVersion.Version.Build -ge 22000
# The dock with its gaps at the usual size.
$Reserved = 88

function Write-Settings($Options, [switch] $NoPins) {
    New-Item -ItemType Directory $Folder -Force | Out-Null
    $lines = @('island = false', '[dock]') + $Options
    if (-not $NoPins) {
        foreach ($pin in @(@('File Explorer', "$env:SystemRoot\explorer.exe", 'Microsoft.Windows.Explorer'), @('Notepad', $Notepad, ''))) {
            $lines += '[[dock.pins]]', "name = '$($pin[0])'", "path = '$($pin[1])'"
            if ($pin[2]) { $lines += "id = '$($pin[2])'" }
        }
    }
    $lines | Set-Content "$Folder\settings.toml"
    # These settings don't know that it was the dock that switched this on.
    Remove-ItemProperty $Run -Name WinFinite -ErrorAction Ignore
}
function Get-Settings { Get-Content "$Folder\settings.toml" -Raw }
function Get-Pins { @([regex]::Matches((Get-Settings), "(?s)\[\[dock\.pins\]\].*?name = [`"'](.*?)[`"']") | ForEach-Object { $_.Groups[1].Value }) }
function Start-WinFinite {
    $script:starts++
    $script:ui = Start-Process $Program -ArgumentList '--background' -PassThru -RedirectStandardError "errors $starts.txt"
}
# Asks Explorer to end, and waits until its taskbar is gone. Its process can stay for a while.
function Stop-Explorer {
    $old = [Tray]::Main
    [Tray]::LeaveExplorer()
    Wait-Until 30 { [Tray]::Main -ne $old }
}
function Start-Explorer {
    if (-not (Wait-Until 3 { [Tray]::Main -ne [IntPtr]::Zero })) { Start-Process explorer }
    Wait-Until 30 { [Tray]::Main -ne [IntPtr]::Zero }
}
# Until the same taskbar is there for a while.
function Wait-Explorer {
    foreach ($round in 1..5) {
        Start-Explorer | Out-Null
        $main = [Tray]::Main
        Start-Sleep 4
        if ($main -ne [IntPtr]::Zero -and [Tray]::Main -eq $main) { return $true }
    }
    $false
}
# Writes down what the taskbar does, whenever that changes.
function Watch-Taskbar($Seconds) {
    $watch, $last = [Diagnostics.Stopwatch]::StartNew(), ''
    while ($watch.Elapsed.TotalSeconds -lt $Seconds) {
        $now = "$([Tray]::State()), top $([Tray]::Top()), dock $(Test-Shown), $([Desk]::InFront()), taskbar $([Tray]::Main), Explorer $((Get-Process explorer -ErrorAction Ignore).Id -join ' and ')"
        if ($now -ne $last) { Write-Host ('    {0:N1} s: {1}' -f $watch.Elapsed.TotalSeconds, $now); $last = $now }
        Start-Sleep -Milliseconds 40
    }
}
function Get-Dock { [Desk]::Find($ui.Id, 'WinFinite Dock') }
function Test-Shown { $dock = Get-Dock; $dock -ne [IntPtr]::Zero -and [Desk]::IsWindowVisible($dock) }
function Get-Guard {
    @(Get-CimInstance Win32_Process -Filter "Name = 'winfinite-ui.exe'" | Where-Object { $_.CommandLine -match '--guard-taskbar' })
}
function Test-Up { [Tray]::State() -match 'main visible' -and [Tray]::Top() -lt $screen.Height - 30 }
function Test-Hidden { [Tray]::State() -match 'main hidden' -and [Tray]::IsAutoHide() }
function Wait-Dock($Name) {
    Check "$Name, the dock shows" (Wait-Until 20 { Test-Shown }) ([Tray]::State())
    Check "$Name, the taskbar is hidden" (Wait-Until 5 { Test-Hidden }) ([Tray]::State())
    Start-Sleep 1
}
function Check-Back($Name, $Seconds = 10) {
    $isBack = Wait-Until $Seconds { [Tray]::State() -eq $before }
    Check "$Name, the taskbar is as before" $isBack "$([Tray]::State()) instead of $before"
    Check "$Name, nothing is left to restore" (Wait-Until 3 { -not (Test-Path "$Folder\taskbar.toml") })
    Check "$Name, no process is left" (Wait-Until 10 { $null -eq (Get-Process winfinite-ui -ErrorAction Ignore) })
}
function Quit-WinFinite { (Start-Process $Program -ArgumentList '--quit' -PassThru -Wait).ExitCode }
# The dock while the mouse is elsewhere.
function Get-Bar {
    [Desk]::SetCursorPos(500, 200) | Out-Null
    Wait-Until 3 { $c = [Desk]::Covered((Get-Dock)); $c.Bottom -gt $c.Top -and $c.Bottom - $c.Top -lt 80 } | Out-Null
    [Desk]::Covered((Get-Dock))
}
# The middle of a button. The first two are Start and the search.
function Get-Button($Number) {
    $bar = Get-Bar
    @(($bar.Left + 36 + 54 * $Number), ($bar.Bottom - 36))
}
function Click-Button($Number) { $at = Get-Button $Number; [Desk]::Click($at[0], $at[1]); Start-Sleep -Milliseconds 500 }
# How many programs there are, while the dock shows nothing after them. The console window of GitHub's
# own agent is one of them, and nothing here may touch it.
function Get-Count { [int](((Get-Width) - 18) / 54) - 2 }
function Get-Width { $bar = Get-Bar; $bar.Right - $bar.Left }
function Get-Notepads { @(Get-Process notepad -ErrorAction Ignore | Where-Object { $_.MainWindowHandle -ne [IntPtr]::Zero }) }
function Test-Menu { [Desk]::FindWindow('#32768', $null) -ne [IntPtr]::Zero }

# Windows Server greets with dialogs about its paging file, which are programs in front.
foreach ($round in 1..10) {
    $titles = 'System Properties', 'Performance Options', 'Virtual Memory'
    $titles | ForEach-Object { [Desk]::FindWindow('#32770', $_) } | Where-Object { $_ -ne [IntPtr]::Zero } | ForEach-Object { [Desk]::Close($_) }
    Start-Sleep -Milliseconds 300
}
(New-Object -ComObject Shell.Application).MinimizeAll()
Start-Sleep 1
$before = [Tray]::State()
Write-Host "build $([Environment]::OSVersion.Version), before: $before"

Write-Host '--- the first start'
Write-Settings 'is_on = true' -NoPins
Start-WinFinite
Wait-Dock 'first start'
Save-Picture 'first start'
Write-Host "$([Tray]::State()), $([Desk]::InFront())"
Check 'how it was is saved' (Test-Path "$Folder\taskbar.toml")
Check 'one second process waits' ((Get-Guard).Count -eq 1) (Get-Guard).Count
Check 'windows make room' ([Tray]::Work() -eq "0,0,$($screen.Width),$($screen.Height - $Reserved)") ([Tray]::Work())
Check 'the dock leaves the keyboard alone' ([Desk]::GetForegroundWindow() -ne (Get-Dock)) ([Desk]::InFront())
Check 'and is not listed among the open windows' ([Desk]::IsToolWindow((Get-Dock)))
Check 'WinFinite starts with Windows' ($null -ne (Get-ItemProperty $Run -Name WinFinite -ErrorAction Ignore))
Check 'the pins of the taskbar are taken over' (Wait-Until 5 { (Get-Pins).Count -gt 0 })
Write-Host "pins: $((Get-Pins) -join ', ')"
Start-Sleep 2
Measure-Work 'the dock at rest' 1
$guard = Get-Process -Id (Get-Guard)[0].ProcessId
Write-Host ('the second process: private memory {0:N1} MB' -f ($guard.PrivateMemorySize64 / 1MB))
[Desk]::ShowWindow([Tray]::Main, 8) | Out-Null
Check 'the taskbar is hidden again when Explorer shows it' (Wait-Until 3 { Test-Hidden }) ([Tray]::State())
Check 'quits when asked' ((Quit-WinFinite) -eq 0)
Check-Back 'quit'

Write-Host '--- programs'
Write-Settings 'is_on = true', "hidden = ['arrow', 'battery', 'clock']"
Start-WinFinite
Wait-Dock 'programs'
$width = Get-Width
$count = Get-Count
Write-Host "$count programs, $width wide"
Click-Button 3
Check 'a click starts a program' (Wait-Until 10 { (Get-Notepads).Count -eq 1 })
Start-Sleep 1
$first = (Get-Notepads)[0].MainWindowHandle
Check 'which comes to the front' ([Desk]::GetForegroundWindow() -eq $first) ([Desk]::InFront())
Save-Picture 'running'
Click-Button 3
Check 'the next click minimises it' (Wait-Until 3 { [Tray]::IsIconic($first) })
Click-Button 3
Check 'and one more brings it back' (Wait-Until 3 { -not [Tray]::IsIconic($first) -and [Desk]::GetForegroundWindow() -eq $first }) ([Desk]::InFront())
$at = Get-Button 3
[Tray]::MiddleClick($at[0], $at[1])
Check 'a middle click opens another window' (Wait-Until 10 { (Get-Notepads).Count -eq 2 })
Start-Sleep 1
Check 'both share a button' ((Get-Width) -eq $width) "$(Get-Width) instead of $width"
$second = (Get-Notepads | Where-Object { $_.MainWindowHandle -ne $first })[0].MainWindowHandle
Click-Button 3
Check 'a click asks which one' (Wait-Until 3 { Test-Menu })
Save-Picture 'windows of a program'
Send-Text '{DOWN}{ENTER}'
Check 'and brings the first to the front' (Wait-Until 3 { [Desk]::GetForegroundWindow() -eq $first }) ([Desk]::InFront())
Click-Button 3
Send-Text '{DOWN}{DOWN}{ENTER}'
Check 'or the second' (Wait-Until 3 { [Desk]::GetForegroundWindow() -eq $second }) ([Desk]::InFront())

$other = Start-Process $Characters -PassThru
Check 'another program gets its own button' (Wait-Until 10 { (Get-Count) -eq $count + 1 }) "$(Get-Count) instead of $($count + 1)"
$at = Get-Button (2 + $count)
[Desk]::RightClick($at[0], $at[1])
Check 'a right click opens a menu' (Wait-Until 3 { Test-Menu })
Save-Picture 'menu'
Send-Text '{DOWN}{DOWN}{ENTER}'
Check 'which pins it' (Wait-Until 3 { (Get-Pins).Count -eq 3 }) ((Get-Pins) -join ', ')
if ((Get-Settings) -notmatch 'charmap') { throw 'This is the button of another program, which must stay open.' }
# Pinned ones come first.
$at = Get-Button 4
[Desk]::RightClick($at[0], $at[1])
Wait-Until 3 { Test-Menu } | Out-Null
Send-Text '{DOWN}{DOWN}{DOWN}{ENTER}'
Check 'and closes it' (Wait-Until 5 { $other.HasExited })
Start-Sleep -Milliseconds 500
Check 'its button stays' ((Get-Count) -eq $count + 1) (Get-Count)
$from, $to = (Get-Button 4), (Get-Button 2)
[Desk]::Drag($from[0], $from[1], $to[0], $to[1])
Start-Sleep -Milliseconds 500
$pins = Get-Pins
Check 'dragging changes the order' ($pins.Count -eq 3 -and $pins[1] -eq 'File Explorer' -and $pins[2] -eq 'Notepad') ($pins -join ', ')
Check 'and starts nothing' (-not (Get-Process charmap -ErrorAction Ignore))
Save-Picture 'sorted'

Write-Host '--- windows'
[Desk]::ShowWindow($second, 3) | Out-Null
Start-Sleep 1
$place = [Desk]::Place($second)
$bar = Get-Bar
Check 'a maximised window ends above the dock' ($place.Bottom -le $bar.Top -and $place.Bottom -gt $bar.Top - 20) "$($place.Bottom), the dock starts at $($bar.Top)"
Save-Picture 'maximised'
function Test-Seen { $bar = Get-Bar; [Desk]::At(($bar.Left + 60), ($bar.Bottom - 8)) -eq (Get-Dock) }
[Desk]::Press(@(0x5B, 0x44))
Start-Sleep 1
Check 'Win+D leaves the dock' (Test-Seen) ([Desk]::InFront())
Save-Picture 'desktop shown'
[Desk]::Press(@(0x5B, 0x44))
Start-Sleep 1
Check 'so does the next one' (Test-Seen) ([Desk]::InFront())
@'
Add-Type -AssemblyName System.Windows.Forms
Add-Type 'using System.Runtime.InteropServices; public static class Dpi { [DllImport("user32.dll")] public static extern bool SetProcessDPIAware(); }'
[Dpi]::SetProcessDPIAware() | Out-Null
$form = New-Object Windows.Forms.Form
$form.Text = 'Full'
$form.StartPosition = 'Manual'
$form.FormBorderStyle = 'None'
$form.BackColor = 'Black'
$form.Bounds = [Windows.Forms.Screen]::PrimaryScreen.Bounds
$form.Add_Click({ $form.FormBorderStyle = 'Sizable'; $form.SetBounds(50, 50, 500, 300) })
$form.Add_Shown({ $form.Activate() })
[Windows.Forms.Application]::Run($form)
'@ | Set-Content full.ps1
$full = Start-Process pwsh -ArgumentList '-NoProfile', '-File', "$PWD\full.ps1" -PassThru -NoNewWindow
Check 'a program in full screen starts' (Wait-Until 20 { [Desk]::Find($full.Id, 'Full') -ne [IntPtr]::Zero })
Check 'the dock goes away for full screen' (Wait-Until 5 { -not (Test-Shown) }) ([Desk]::InFront())
Start-Sleep 1
Save-Picture 'full screen'
[Desk]::Click(500, 300)
Check 'and comes back after it' (Wait-Until 5 { Test-Shown }) ([Desk]::InFront())
Stop-Process $full
Start-Sleep 1
Check 'the taskbar stayed hidden' (Test-Hidden) ([Tray]::State())

Write-Host '--- the parts of Windows'
Get-Process notepad -ErrorAction Ignore | Stop-Process
Quit-WinFinite | Out-Null
Check-Back 'programs'
Write-Settings 'is_on = true'
Start-WinFinite
Wait-Dock 'parts'
$normal = Get-Width
Click-Button 0
Start-Sleep 1
Write-Host "Start: $([Desk]::InFront())"
Check 'Start opens' ([Desk]::InFront() -match 'Windows.UI.Core.CoreWindow') ([Desk]::InFront())
Save-Picture 'start'
Click-Button 0
Check 'and closes with the same button' (Wait-Until 3 { [Desk]::InFront() -notmatch 'Windows.UI.Core.CoreWindow' }) ([Desk]::InFront())
Click-Button 1
Check 'the search opens' (Wait-Until 5 { [Desk]::GetForegroundWindow() -eq [Desk]::Find($ui.Id, 'WinFinite') }) ([Desk]::InFront())
Save-Picture 'search'
[Desk]::Press(@($Escape))
Start-Sleep 1
function Click-Arrow { $bar = Get-Bar; [Desk]::Click(($bar.Left + 15 + (2 + $count) * 54 + 28), ($bar.Bottom - 36)) }
Click-Arrow
Check 'the arrow shows the taskbar' (Wait-Until 3 { [Tray]::State() -match 'main visible' }) ([Tray]::State())
Check 'in place of the dock' (Wait-Until 2 { -not (Test-Shown) })
Watch-Taskbar 2
Check 'where everyone can see it' (Test-Up) ([Tray]::Top())
Save-Picture 'taskbar'
[Desk]::Click(500, 200)
Check 'which goes away after a click elsewhere' (Wait-Until 4 { (Test-Hidden) -and (Test-Shown) }) ([Tray]::State())
# With a program in front, and with the animations of Windows.
Start-Process $Notepad
Wait-Until 10 { (Get-Notepads).Count -eq 1 } | Out-Null
foreach ($round in 1..6) {
    [Tray]::SetAnimated($round -gt 3)
    Click-Arrow
    $watch = [Diagnostics.Stopwatch]::StartNew()
    Check "time $round, the taskbar comes up" (Wait-Until 3 { Test-Up }) ([Tray]::Top())
    Write-Host ('after {0:N2} s' -f $watch.Elapsed.TotalSeconds)
    Start-Sleep -Milliseconds (300 * $round)
    Check 'and stays while it has the keyboard' (Test-Up) ([Tray]::Top())
    [Desk]::Click(500, 200)
    Check 'then the dock is back' (Wait-Until 4 { (Test-Hidden) -and (Test-Shown) }) ([Tray]::State())
}
[Tray]::SetAnimated($false)
$inFront = (Get-Notepads)[0].MainWindowHandle
$at = [Desk]::Place($inFront)
[Desk]::Click(($at.Left + 200), ($at.Top + 15))
Start-Sleep 1
Click-Button 1
Check 'the search opens above a program' (Wait-Until 5 { [Desk]::GetForegroundWindow() -eq [Desk]::Find($ui.Id, 'WinFinite') }) ([Desk]::InFront())
$at = Get-Button 0
[Desk]::RightClick($at[0], $at[1])
Check 'a menu closes the search' (Wait-Until 3 { Test-Menu }) ([Desk]::InFront())
[Desk]::Press(@($Escape))
Check 'and gives the keyboard to the program' (Wait-Until 3 { [Desk]::GetForegroundWindow() -eq $inFront }) ([Desk]::InFront())
Get-Notepads | Stop-Process
Start-Sleep 1
Click-Arrow
Wait-Until 3 { [Tray]::State() -match 'main visible' } | Out-Null
[Desk]::SetCursorPos(500, 200) | Out-Null
Check 'and by itself' (Wait-Until 9 { (Test-Hidden) -and (Test-Shown) }) ([Tray]::State())
if ($is11) {
    $bar = Get-Bar
    [Desk]::Click(($bar.Right - 50), ($bar.Bottom - 36))
    Start-Sleep 2
    Write-Host "the clock: $([Desk]::InFront())"
    Check 'the clock opens the notifications' ([Desk]::InFront() -match 'CoreWindow|ControlCenter|Xaml') ([Desk]::InFront())
    Save-Picture 'notifications'
    [Desk]::Press(@($Escape))
    Start-Sleep 1
}
Check 'is still running' (-not $ui.HasExited)

Write-Host '--- the settings'
$bar = Get-Bar
[Desk]::RightClick(($bar.Left + 6), ($bar.Bottom - 36))
Check 'the menu beside the buttons opens' (Wait-Until 3 { Test-Menu })
Send-Text '{DOWN}{ENTER}'
Check 'and leads to the settings' (Wait-Until 5 { [Desk]::Find($ui.Id, 'WinFinite settings') -ne [IntPtr]::Zero })
Start-Sleep 1
$settings = [Desk]::Find($ui.Id, 'WinFinite settings')
$place = [Desk]::Place($settings)
Open-Settings-Tab $place 'Dock'
Start-Sleep 1
Save-Picture 'settings'
Write-Host "settings at $($place.Left),$($place.Top) to $($place.Right),$($place.Bottom)"

Write-Host '--- switched off'
$row = 100, 108, 116, 124, 132, 140, 148 | Where-Object {
    if (Test-Shown) {
        [Desk]::Click($place.Left + 48, $place.Top + 31 + $_)
        Wait-Until 2 { -not (Test-Shown) }
    }
} | Select-Object -First 1
Check 'the switch turns it off' ($row -and (Get-Settings) -match '(?s)\[dock\]\s*is_on = false') (Get-Settings)
Check 'the taskbar comes back at once' (Wait-Until 10 { [Tray]::State() -eq $before }) "$([Tray]::State()) instead of $before"
Check 'nothing is left to restore' (-not (Test-Path "$Folder\taskbar.toml"))
Check 'WinFinite no longer starts with Windows' ($null -eq (Get-ItemProperty $Run -Name WinFinite -ErrorAction Ignore))
Save-Picture 'switched off'
if ($row) { [Desk]::Click($place.Left + 48, $place.Top + 31 + $row) }
Wait-Dock 'switched on again'
Save-Picture 'switched on'
# Somewhere in the middle of the slider for the size of the icons.
[Desk]::Click($place.Left + 330, $place.Top + 226)
Check 'a larger size shows at once' (Wait-Until 3 { $c = [Desk]::Covered((Get-Dock)); $c.Bottom - $c.Top -gt 90 })
$bar = Get-Bar
Start-Sleep 1
$height = $bar.Bottom - $bar.Top
Write-Host "$height high now, icons of $([regex]::Match((Get-Settings), 'icon = (\d+)').Groups[1].Value)"
Check 'it is saved' ((Get-Settings) -match 'icon = (4|5)\d') (Get-Settings)
Check 'and windows make more room' ([Tray]::Work() -eq "0,0,$($screen.Width),$($screen.Height - $height - 16)") ([Tray]::Work())
Save-Picture 'larger'
Remove-Item "$Folder\taskbar.toml"
if ($row) { [Desk]::Click($place.Left + 48, $place.Top + 31 + $row) }
Check 'without the file, the switch brings the taskbar back too' (Wait-Until 10 { [Tray]::State() -eq $before }) "$([Tray]::State()) instead of $before"
Check 'and the dock is gone' (Wait-Until 3 { -not (Test-Shown) })
if ($row) { [Desk]::Click($place.Left + 48, $place.Top + 31 + $row) }
Wait-Dock 'after the file was gone'

Write-Host '--- killed'
Stop-Process $ui
Check-Back 'killed' 20
Write-Settings 'is_on = true'
Start-WinFinite
Wait-Dock 'after that'
& taskkill /F /T /PID $ui.Id | Out-Null
Check-Back 'killed with its children' 20
Start-WinFinite
Wait-Dock 'without the file'
Remove-Item "$Folder\taskbar.toml"
Stop-Process $ui
Check-Back 'killed without the file' 20
Start-WinFinite
Wait-Dock 'without the folder'
Remove-Item $Folder -Recurse
[Desk]::ShowWindow([Tray]::Main, 8) | Out-Null
Check 'without the folder, the taskbar is hidden again when Explorer shows it' (Wait-Until 3 { Test-Hidden }) ([Tray]::State())
$saved = Get-Content "$Folder\taskbar.toml" -Raw -ErrorAction Ignore
Check 'and how it was before is saved again' ($saved -match 'hides_itself = false') $saved
Stop-Process $ui
Check-Back 'killed without the folder' 20

Write-Host '--- the second process ends'
Write-Settings 'is_on = true'
Start-WinFinite
Wait-Dock 'second process'
$old = (Get-Guard)[0].ProcessId
Stop-Process -Id $old
$isNew = { $guard = Get-Guard; $guard.Count -eq 1 -and $guard[0].ProcessId -ne $old }
Check 'another one takes its place' (Wait-Until 10 $isNew) "$((Get-Guard).ProcessId) instead of $old"
Check 'the taskbar stays hidden meanwhile' (Test-Hidden) ([Tray]::State())
Stop-Process $ui
Check-Back 'killed after that' 20
foreach ($round in 1..3) {
    Start-WinFinite
    Wait-Dock "round $round"
    $old = (Get-Guard)[0].ProcessId
    Stop-Process -Id $old
    $end = (Get-Date).AddSeconds(10)
    do {
        $new = Get-Process winfinite-ui -ErrorAction Ignore | Where-Object { $_.Id -notin $ui.Id, $old }
    } until ($new -or (Get-Date) -gt $end)
    Stop-Process $ui
    Check "round $round, another one starts" ($null -ne $new)
    Check-Back "round $round, killed before the other one is ready" 20
}
Start-WinFinite
Wait-Dock 'second process again'
foreach ($round in 1..4) {
    $old = @(Get-Guard).ProcessId
    if ($old) { Stop-Process -Id $old }
    Wait-Until 5 $isNew | Out-Null
}
Check 'the dock gives up when it keeps ending' (Wait-Until 10 { [Tray]::State() -eq $before }) "$([Tray]::State()) instead of $before"
Check 'and says so in the settings' ([Desk]::Find($ui.Id, 'WinFinite settings') -ne [IntPtr]::Zero)
Start-Sleep 1
Save-Picture 'given up'
Quit-WinFinite | Out-Null
Check-Back 'given up'

Write-Host '--- switched off in the startup list of Windows'
Write-Settings 'is_on = true'
Start-WinFinite
Wait-Dock 'starts with Windows'
[Tray]::SignOut()
Start-Sleep 1
Check 'signing out leaves the taskbar hidden' (Test-Hidden) ([Tray]::State())
Quit-WinFinite | Out-Null
Check-Back 'starts with Windows'
New-Item $Approved -Force | Out-Null
$choice = [byte[]](3, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8)
Set-ItemProperty $Approved -Name WinFinite -Value $choice -Type Binary
Start-WinFinite
Wait-Dock 'without a start'
$bar = Get-Bar
[Desk]::RightClick(($bar.Left + 6), ($bar.Bottom - 36))
Wait-Until 3 { Test-Menu } | Out-Null
Send-Text '{DOWN}{ENTER}'
Wait-Until 5 { [Desk]::Find($ui.Id, 'WinFinite settings') -ne [IntPtr]::Zero } | Out-Null
Start-Sleep 1
Open-Settings-Tab ([Desk]::Place([Desk]::Find($ui.Id, 'WinFinite settings'))) 'Dock'
Save-Picture 'without a start'
[Tray]::SignOut()
Check 'then signing out brings the taskbar back' (Wait-Until 5 { [Tray]::State() -eq $before }) "$([Tray]::State()) instead of $before"
Start-Sleep 2
Check 'and it stays' ([Tray]::State() -eq $before) ([Tray]::State())
Quit-WinFinite | Out-Null
Check-Back 'without a start'
$now = (Get-ItemProperty $Approved -Name WinFinite -ErrorAction Ignore).WinFinite
Check 'the choice in Windows stays' (($now -join ' ') -eq ($choice -join ' ')) "$now"
Remove-ItemProperty $Approved -Name WinFinite -ErrorAction Ignore

Write-Host '--- both processes killed at once'
Start-WinFinite
Wait-Dock 'once more'
Stop-Process -Id (@((Get-Guard)[0].ProcessId) + $ui.Id) -Force
Start-Sleep 2
Write-Host "nobody is left: $([Tray]::State())"
Check 'how it was is still known' (Test-Path "$Folder\taskbar.toml")
Write-Settings 'is_on = false'
Start-WinFinite
Check 'the next start without a dock brings it back' (Wait-Until 15 { [Tray]::State() -eq $before }) "$([Tray]::State()) instead of $before"
Quit-WinFinite | Out-Null
Check-Back 'start without a dock'

Write-Host '--- the taskbar hid itself before'
[Tray]::SetAutoHide($true)
Start-Sleep 1
$usual, $before = $before, [Tray]::State()
Write-Host $before
Write-Settings 'is_on = true'
Start-WinFinite
Wait-Dock 'hidden before'
Check 'quits' ((Quit-WinFinite) -eq 0)
Check-Back 'hidden before'
[Tray]::SetAutoHide($false)
$before = $usual
Check 'the test puts it back' (Wait-Until 5 { [Tray]::State() -eq $before }) ([Tray]::State())

Write-Host '--- Explorer comes later'
function Check-Follows($Name) {
    Check "$Name, Explorer has a taskbar" (Start-Explorer)
    Watch-Taskbar 6
    Check "$Name, it is hidden" (Wait-Until 10 { Test-Hidden }) ([Tray]::State())
    Start-Sleep 3
    Check "$Name, it stays hidden" (Test-Hidden) ([Tray]::State())
    Check "$Name, windows make room" (Wait-Until 5 { [Tray]::Work() -eq "0,0,$($screen.Width),$($screen.Height - $Reserved)" }) ([Tray]::Work())
    Check "$Name, the dock shows" (Test-Shown)
    Write-Host "windows of WinFinite:`n$([Tray]::Windows($ui.Id))"
    # The time can be a little wider now, but a program takes 54.
    Check "$Name, it has the same programs" ([Math]::Abs((Get-Width) - $normal) -lt 27) "$(Get-Width) instead of $normal"
}
if ($is11) {
    Check 'Explorer ends with its taskbar' (Stop-Explorer)
    Write-Host "its taskbar is $([Tray]::Main)"
    Start-WinFinite
    Check 'the dock shows without Explorer' (Wait-Until 20 { Test-Shown })
    Check-Follows 'later'
    Save-Picture 'after Explorer'

    Write-Host '--- Explorer restarts'
    Check 'Explorer ends again' (Stop-Explorer)
    Check 'the dock stays' (Test-Shown)
    Check-Follows 'again'
    Click-Arrow
    Check 'the arrow shows the new taskbar' (Wait-Until 3 { Test-Up }) ([Tray]::Top())
    [Desk]::Click(500, 200)
    Check 'and it goes again' (Wait-Until 4 { (Test-Hidden) -and (Test-Shown) }) ([Tray]::State())
    Check 'Explorer ends once more' (Stop-Explorer)
    Stop-Process $ui
    Start-Sleep 3
    Write-Host "killed while Explorer was away, its taskbar is $([Tray]::Main)"
    Check 'Explorer is here to stay' (Wait-Explorer)
    Check-Back 'Explorer came later' 60
    Save-Picture 'taskbar after Explorer'
} else {
    # It would take minutes, even without WinFinite.
    Write-Host 'not tested, because Explorer of this system does not end when it is asked to'
}

Write-Host '--- other styles'
foreach ($style in @(
        @('left', @("edge = 'left'")),
        @('right and attached', @("edge = 'right'", 'is_floating = false', "mark = 'line'")),
        @('large', @('icon = 72', "color = '#f2f2f2'", 'opacity = 70')))) {
    Write-Settings (@('is_on = true') + $style[1])
    Start-WinFinite
    Wait-Dock $style[0]
    Write-Host "work $([Tray]::Work())"
    Save-Picture $style[0]
    Quit-WinFinite | Out-Null
    Check-Back $style[0]
}
foreach ($isAnimated in $false, $true) {
    [Tray]::SetAnimated($isAnimated)
    $name = if ($isAnimated) { 'hides itself with animation' } else { 'hides itself' }
    Write-Settings 'is_on = true', 'hides_itself = true'
    Start-WinFinite
    Wait-Dock $name
    [Desk]::SetCursorPos(500, 200) | Out-Null
    Check "$name, it leaves the whole screen" ([Tray]::Work() -eq "0,0,$($screen.Width),$($screen.Height)") ([Tray]::Work())
    Check "$name, it slides away" (Wait-Until 4 { $c = [Desk]::Covered((Get-Dock)); $c.Bottom - $c.Top -le 3 })
    Save-Picture "$name, slid away"
    [Desk]::SetCursorPos([int]($screen.Width / 2), ($screen.Height - 1)) | Out-Null
    Check "$name, the edge calls it" (Wait-Until 3 { $c = [Desk]::Covered((Get-Dock)); $c.Bottom - $c.Top -gt 60 })
    Start-Sleep 1
    Save-Picture "$name, called"
    [Desk]::SetCursorPos(500, 200) | Out-Null
    Check "$name, it goes again" (Wait-Until 4 { $c = [Desk]::Covered((Get-Dock)); $c.Bottom - $c.Top -le 3 })
    Measure-Work "$name, out of sight" 1
    Quit-WinFinite | Out-Null
    Check-Back $name
}

Write-Host '--- growing icons'
Write-Settings 'is_on = true', "growth = 'lot'", 'icon = 48'
Start-WinFinite
Wait-Dock 'growing'
$bar = [Desk]::Covered((Get-Dock))
$start = [Desk]::Work($ui.Handle)
$watch = [Diagnostics.Stopwatch]::StartNew()
while ($watch.Elapsed.TotalSeconds -lt 5) {
    $share = [Math]::Abs(($watch.Elapsed.TotalSeconds % 2) - 1)
    [Desk]::SetCursorPos([int]($bar.Left + 20 + $share * ($bar.Right - $bar.Left - 40)), ($bar.Bottom - 40)) | Out-Null
    Start-Sleep -Milliseconds 8
}
$each = ([Desk]::Work($ui.Handle) - $start) / ($watch.Elapsed.TotalSeconds * 60)
Save-Picture 'growing'
Write-Host ('growing: {0:N1} ms of processor time for each picture' -f $each)
Check 'growing keeps up with the screen' ($each -gt 0 -and $each -lt 12) $each
[Desk]::SetCursorPos([int](($bar.Left + $bar.Right) / 2), ($bar.Bottom - 40)) | Out-Null
Start-Sleep 1
Measure-Work 'the mouse rests on grown icons' 1
[Desk]::SetCursorPos(($bar.Left + 40), ($bar.Bottom - 40)) | Out-Null
Start-Sleep 1
Save-Picture 'growing after a rest'
[Desk]::SetCursorPos(500, 200) | Out-Null
Start-Sleep 1
Measure-Work 'grown icons at rest' 1

Write-Host '--- removed'
Check 'the installer closes it first' ((Quit-WinFinite) -eq 0)
Check-Back 'uninstalled'
Start-WinFinite
Wait-Dock 'before removing'
Stop-Process -Id (@((Get-Guard)[0].ProcessId) + $ui.Id) -Force
Start-Sleep 1
$clean = Start-Process $Program -ArgumentList '--clean-up' -PassThru -Wait
Check 'removes everything' ($clean.ExitCode -eq 0 -and -not (Test-Path $Folder)) $clean.ExitCode
Check-Back 'removed'
Check 'nothing starts with Windows' ($null -eq (Get-ItemProperty $Run -Name WinFinite -ErrorAction Ignore))
Write-Settings 'is_on = true'
Start-WinFinite
Wait-Dock 'before removing it all'
$clean = Start-Process $Program -ArgumentList '--clean-up' -PassThru -Wait
Check 'removes everything while the dock is on' ($clean.ExitCode -eq 0 -and -not (Test-Path $Folder)) $clean.ExitCode
Check-Back 'removed while the dock is on'
Check 'and nothing starts with Windows' ($null -eq (Get-ItemProperty $Run -Name WinFinite -ErrorAction Ignore))
Get-ChildItem 'errors *.txt' | Where-Object Length | ForEach-Object { Write-Host "--- $($_.Name)"; Get-Content $_ | Write-Host }
Check 'nothing went wrong unseen' (-not (Get-ChildItem 'errors *.txt' | Where-Object Length))
if ($script:Failed) { throw "$($script:Failed) checks failed" }
