param([string] $Pictures = 'pictures')
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
if ($env:GITHUB_ACTIONS -ne 'true') {
    throw 'This script changes the machine. Run it only on disposable virtual machines.'
}
. "$PSScriptRoot\desk.ps1"
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
Add-Type @'
using System;
using System.Runtime.InteropServices;
using System.Threading;
public static class Hand {
    [DllImport("user32.dll")] static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] static extern bool GetCursorPos(out System.Drawing.Point point);
    [DllImport("user32.dll")] static extern void mouse_event(uint flags, uint x, uint y, uint data, UIntPtr extra);
    public static void Press(int x, int y) {
        SetCursorPos(x + 2, y); Thread.Sleep(60); SetCursorPos(x, y); Thread.Sleep(60);
        mouse_event(2, 0, 0, 0, UIntPtr.Zero); Thread.Sleep(60);
    }
    public static void Glide(int x, int y) {
        System.Drawing.Point from; GetCursorPos(out from);
        for (int step = 1; step <= 30; step++) { SetCursorPos(from.X + (x - from.X) * step / 30, from.Y + (y - from.Y) * step / 30); Thread.Sleep(15); }
    }
    public static void Release() { mouse_event(4, 0, 0, 0, UIntPtr.Zero); }
}
'@ -ReferencedAssemblies System.Drawing.Primitives
New-Item -ItemType Directory $Pictures -Force | Out-Null

$root = "$env:RUNNER_TEMP\drags"
'from', 'to', 'other' | ForEach-Object { New-Item -ItemType Directory "$root\$_" -Force | Out-Null }

foreach ($round in 1..10) {
    'System Properties', 'Performance Options', 'Virtual Memory' | ForEach-Object { [Desk]::FindWindow('#32770', $_) } | Where-Object { $_ -ne [IntPtr]::Zero } | ForEach-Object { [Desk]::Close($_) }
    Start-Sleep -Milliseconds 300
}
$shell = New-Object -ComObject Shell.Application
$shell.MinimizeAll()

function Open-Folder($Path, $X, $Y) {
    Start-Process explorer.exe $Path
    $script:found = $null
    Wait-Until 20 { $script:found = @($shell.Windows() | Where-Object { $_.Document.Folder.Self.Path -eq $Path })[0]; $found } | Out-Null
    $window = [IntPtr]$found.HWND
    Start-Sleep 1
    [Desk]::MoveWindow($window, $X, $Y, 500, 340, $true) | Out-Null
    $window
}
function Get-Spot($Window, $Name) {
    $script:spot = $null
    Wait-Until 10 {
        $tree = [Windows.Automation.AutomationElement]::FromHandle($Window)
        $condition = New-Object Windows.Automation.PropertyCondition ([Windows.Automation.AutomationElement]::ControlTypeProperty), ([Windows.Automation.ControlType]::ListItem)
        $script:spot = $tree.FindAll('Descendants', $condition) | Where-Object { $_.Current.Name -like "$Name*" } | Select-Object -First 1
        $script:spot
    } | Out-Null
    if (-not $spot) { throw "$Name isn't shown" }
    $place = $spot.Current.BoundingRectangle
    # The name, which is there in every view.
    [int]($place.X + [Math]::Min(40, $place.Width / 2)), [int]($place.Y + $place.Height / 2)
}
$script:read = @{}
function Show-New($File, $Label) {
    Start-Sleep -Milliseconds 400
    $lines = @(Get-Content $File -ErrorAction Ignore)
    $lines | Select-Object -Skip ([int]$script:read[$File]) | ForEach-Object { Write-Host "    $Label $_" }
    $script:read[$File] = $lines.Count
}

$a = Open-Folder "$root\from" 0 40
$b = Open-Folder "$root\to" 510 40
$probe = Start-Process target\release\examples\probe.exe -PassThru -RedirectStandardOutput probe.txt -WindowStyle Hidden
Start-Sleep 1
Show-New probe.txt probe

function Start-Shelf($Effect, $Files) {
    $script:shelf = Start-Process target\release\examples\shelf.exe -ArgumentList (@($Effect, 400, 480) + $Files) -PassThru -RedirectStandardOutput shelf.txt -RedirectStandardError shelf-errors.txt -WindowStyle Hidden
    $script:read['shelf.txt'] = 0
    if (-not (Wait-Until 15 { (Get-Content shelf.txt -Raw -ErrorAction Ignore) -match 'ready' })) { Write-Host 'no shelf' }
    Start-Sleep -Milliseconds 700
}
function Stop-Shelf { Show-New shelf.txt shelf; Get-Content shelf-errors.txt; Stop-Process $shelf; $shelf.WaitForExit(); Show-New probe.txt probe }
function New-File($Path) { Set-Content $Path 'content'; Start-Sleep -Milliseconds 700; $Path }
$empty = 720, 330

Write-Host '--- explorer: a file inside its folder, held, then escape'
$file = New-File "$root\from\one.txt"
$at = Get-Spot $a 'one'
Write-Host "one at $at"
Save-Picture 'folders'
[Hand]::Press($at[0], $at[1])
[Hand]::Glide($at[0] + 60, $at[1] + 100)
Start-Sleep -Milliseconds 600
Save-Picture 'explorer drag'
[Desk]::Press(@($Escape))
Start-Sleep -Milliseconds 400
[Hand]::Release()
Show-New probe.txt probe

Write-Host '--- explorer: a window'
[Hand]::Press(200, 55)
[Hand]::Glide(230, 75)
Start-Sleep -Milliseconds 400
[Hand]::Release()
Show-New probe.txt probe
[Desk]::MoveWindow($a, 0, 40, 500, 340, $true) | Out-Null

Write-Host '--- explorer: a rubber band'
[Hand]::Press(450, 340)
[Hand]::Glide(300, 280)
Start-Sleep -Milliseconds 400
[Hand]::Release()
Show-New probe.txt probe

Write-Host '--- explorer to the shelf'
Start-Shelf copy "$root\from\one.txt"
$at = Get-Spot $a 'one'
[Hand]::Press($at[0], $at[1])
[Hand]::Glide(500, 560)
Start-Sleep -Milliseconds 400
Save-Picture 'over the shelf'
[Hand]::Release()
Start-Sleep 1
Write-Host "still there: $(Test-Path $file)"
Stop-Shelf

foreach ($case in 'copy', 'move', 'move async', 'copy async', 'move two', 'move locked') {
    Write-Host "--- shelf: $case"
    $env:PROBE_ASYNC = if ($case -match 'async') { '1' } else { $null }
    $name = $case -replace ' '
    $files = @(New-File "$root\from\$name.txt")
    if ($case -match 'two') { $files += New-File "$root\other\$name-2.txt" }
    Start-Shelf ($case -split ' ')[0] $files
    [Hand]::Press(500, 560)
    [Hand]::Glide($empty[0], $empty[1])
    $work = [Desk]::Work($shelf.Handle)
    Start-Sleep 2
    Write-Host ('    work during the drag: {0:N1} %' -f (([Desk]::Work($shelf.Handle) - $work) / 20))
    Save-Picture "shelf $case"
    [Hand]::Release()
    Start-Sleep 2
    Write-Host "    from: $($files | ForEach-Object { Test-Path $_ }) to: $((Get-ChildItem "$root\to").Name)"
    Stop-Shelf
}
$env:PROBE_ASYNC = $null

Write-Host '--- shelf: escape'
Start-Shelf move $file
[Hand]::Press(500, 560)
[Hand]::Glide($empty[0], $empty[1])
[Desk]::Press(@($Escape))
Start-Sleep -Milliseconds 700
[Hand]::Release()
Start-Sleep 1
Write-Host "    there: $(Test-Path $file)"
Stop-Shelf

Write-Host '--- shelf: on itself'
Start-Shelf move $file
[Hand]::Press(500, 560)
[Hand]::Glide(540, 600)
Start-Sleep -Milliseconds 400
[Hand]::Release()
Start-Sleep 1
Write-Host "    there: $(Test-Path $file)"
Stop-Shelf

Write-Host '--- the desktop'
$shell.MinimizeAll()
Start-Sleep 1
$onDesk = New-File "$([Environment]::GetFolderPath('Desktop'))\zebra.txt"
Start-Sleep 2
Save-Picture 'desktop'
$desk = [Desk]::FindWindow('Progman', $null)
$at = Get-Spot $desk 'zebra'
Write-Host "zebra at $at"
[Hand]::Press($at[0], $at[1])
[Hand]::Glide($at[0] + 200, $at[1] + 60)
Start-Sleep -Milliseconds 600
Save-Picture 'desktop drag'
[Hand]::Release()
Show-New probe.txt probe
Write-Host '--- the desktop: a rubber band'
[Hand]::Press(700, 500)
[Hand]::Glide(600, 400)
Start-Sleep -Milliseconds 400
[Hand]::Release()
Show-New probe.txt probe

Write-Host '--- notepad: text'
$notepad = Start-Process notepad "$root\from\one.txt" -PassThru
Wait-Until 15 { $notepad.Refresh(); $notepad.MainWindowHandle -ne [IntPtr]::Zero } | Out-Null
[Desk]::MoveWindow($notepad.MainWindowHandle, 100, 100, 600, 400, $true) | Out-Null
Start-Sleep 1
[Hand]::Press(120, 160)
[Hand]::Glide(300, 220)
Start-Sleep -Milliseconds 300
[Hand]::Release()
Show-New probe.txt probe
Save-Picture 'notepad'
Stop-Process $notepad
Stop-Process $probe
