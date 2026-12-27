param([string] $Pictures = 'pictures')
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true') { throw 'Run this only on disposable virtual machines.' }
. "$PSScriptRoot\desk.ps1"
Add-Type @"
using System;
using System.Text;
using System.Collections.Generic;
using System.Runtime.InteropServices;
public static class Order {
    [DllImport("user32.dll")] static extern IntPtr GetTopWindow(IntPtr parent);
    [DllImport("user32.dll")] static extern IntPtr GetWindow(IntPtr window, uint which);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll")] static extern bool IsIconic(IntPtr window);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr window, StringBuilder text, int size);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr window, StringBuilder text, int size);
    [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr window, IntPtr after, int x, int y, int w, int h, uint flags);
    [DllImport("user32.dll")] static extern IntPtr GetWindowLongPtr(IntPtr window, int index);
    [DllImport("dwmapi.dll")] static extern int DwmGetWindowAttribute(IntPtr window, int what, out int value, int size);
    public static string Show() {
        var lines = new List<string>();
        for (var w = GetTopWindow(IntPtr.Zero); w != IntPtr.Zero; w = GetWindow(w, 2)) {
            if (!IsWindowVisible(w)) continue;
            var type = new StringBuilder(80); var title = new StringBuilder(80); int cloaked;
            GetClassName(w, type, 80); GetWindowText(w, title, 80);
            DwmGetWindowAttribute(w, 14, out cloaked, 4);
            if (cloaked != 0) continue;
            lines.Add("   " + type + " '" + title + "'" + (IsIconic(w) ? " minimised" : "") + (((long)GetWindowLongPtr(w, -20) & 8) != 0 ? " topmost" : ""));
        }
        return string.Join("\n", lines);
    }
}
"@
function Look($What) {
    Start-Sleep -Milliseconds 1200
    Write-Host "## $What; $([Desk]::InFront())"
    Write-Host ([Order]::Show())
    Save-Picture $What
}
function Press-WinD { [Desk]::Press(@(0x5B, 0x44)) }
function Move-To($Window, $After) { Write-Host "   moved: $([Order]::SetWindowPos($Window, [IntPtr]$After, 0, 0, 0, 0, 0x13))" }
New-Item -ItemType Directory $Pictures -Force | Out-Null
foreach ($round in 1..8) {
    'System Properties', 'Performance Options', 'Virtual Memory' | ForEach-Object {
        $open = [Desk]::FindWindow('#32770', $_)
        if ($open -ne [IntPtr]::Zero) { [Desk]::Close($open) }
    }
    Start-Sleep -Milliseconds 300
}
Start-Process pwsh -ArgumentList '-File', "$PSScriptRoot\plain-window.ps1", 'Free', 80, 'Crimson' -WindowStyle Hidden
Start-Process pwsh -ArgumentList '-File', "$PSScriptRoot\plain-window.ps1", 'Kept', 280, 'Gold', '-Keep' -WindowStyle Hidden
function Find-Plain($Title) { [Desk]::FindWindow([NullString]::Value, $Title) }
$ok = Wait-Until 25 { (Find-Plain 'Free') -ne [IntPtr]::Zero -and (Find-Plain 'Kept') -ne [IntPtr]::Zero }
Check 'both windows open' $ok
$free = Find-Plain 'Free'; $kept = Find-Plain 'Kept'
Move-To $free 1; Move-To $kept 1
Look '1 behind everything'
$notepad = Start-Process notepad -PassThru
Wait-Until 15 { $notepad.Refresh(); $notepad.MainWindowHandle -ne [IntPtr]::Zero } | Out-Null
$place = [Desk]::Place($notepad.MainWindowHandle)
[Desk]::Click([int](($place.Left + $place.Right) / 2), $place.Bottom - 60)
Look '2 notepad in front'
Press-WinD
Look '3 desktop shown'
Move-To $free 0
Look '4 free moved to the top'
Move-To $free 1
Look '5 free at the bottom'
Move-To $free -1; Move-To $free -2
Look '6 free topmost and back'
Move-To $free 1; Move-To $free -1
Look '7 free topmost'
Press-WinD
Look '8 windows are back'
Move-To $free -2; Move-To $free 1
Look '9 free at the bottom again'
$shell = New-Object -ComObject Shell.Application
$shell.MinimizeAll()
Look '10 all minimised'
$shell.UndoMinimizeAll()
Look '11 undone'
$shell.ToggleDesktop()
Look '12 desktop shown by the shell'
Move-To $free 0
Look '13 free moved to the top again'
[Desk]::Click(700, 300)
Look '14 desktop clicked'
$second = Start-Process notepad -PassThru
Look '15 a program opened from the desktop'
Get-Process notepad | Stop-Process
Look '16 programs closed'
