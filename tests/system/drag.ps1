# Drags files with a real mouse: out of a window like the island, into it, and between folders.
# Called by clipboard.ps1.

Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
Add-Type @'
using System;
using System.Runtime.InteropServices;
using System.Threading;
public static class Hand {
    struct Spot { public int X, Y; }
    [DllImport("user32.dll")] static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] static extern bool GetCursorPos(out Spot point);
    [DllImport("user32.dll")] static extern void mouse_event(uint flags, uint x, uint y, uint data, UIntPtr extra);
    public static void Press(int x, int y) {
        SetCursorPos(x + 2, y); Thread.Sleep(60); SetCursorPos(x, y); Thread.Sleep(60);
        mouse_event(2, 0, 0, 0, UIntPtr.Zero); Thread.Sleep(60);
    }
    public static void Glide(int x, int y) {
        Spot from; GetCursorPos(out from);
        for (int step = 1; step <= 30; step++) { SetCursorPos(from.X + (x - from.X) * step / 30, from.Y + (y - from.Y) * step / 30); Thread.Sleep(15); }
    }
    public static void Release() { mouse_event(4, 0, 0, 0, UIntPtr.Zero); }
}
'@

$root = "$env:RUNNER_TEMP\drags"
'from', 'to', 'other' | ForEach-Object { New-Item -ItemType Directory "$root\$_" -Force | Out-Null }
$shell = New-Object -ComObject Shell.Application

function Open-Folder($Path, $X, $Y) {
    Start-Process explorer.exe $Path
    $script:found = $null
    Wait-Until 20 { $script:found = @($shell.Windows() | Where-Object { $_.Document.Folder.Self.Path -eq $Path })[0]; $found } | Out-Null
    if (-not $found) { throw "$Path doesn't open" }
    $window = [IntPtr]$found.HWND
    Start-Sleep 1
    [Desk]::MoveWindow($window, $X, $Y, 500, 340, $true) | Out-Null
    $window
}
$Automation = [Windows.Automation.AutomationElement]
function Get-Spot($Window, $Name) {
    $script:spot = $null
    $isItem = New-Object Windows.Automation.PropertyCondition $Automation::ControlTypeProperty, ([Windows.Automation.ControlType]::ListItem)
    Wait-Until 10 {
        $script:spot = $Automation::FromHandle($Window).FindAll('Descendants', $isItem) | Where-Object { $_.Current.Name -like "$Name*" } | Select-Object -First 1
        $script:spot
    } | Out-Null
    if (-not $spot) { throw "$Name isn't shown" }
    $place = $spot.Current.BoundingRectangle
    # The name, which is there in every view.
    [int]($place.X + [Math]::Min(40, $place.Width / 2)), [int]($place.Y + $place.Height / 2)
}
function Get-Picture {
    $picture = New-Object Drawing.Bitmap 400, 680
    $canvas = [Drawing.Graphics]::FromImage($picture)
    $canvas.CopyFromScreen(0, 0, 0, 0, $picture.Size)
    $canvas.Dispose()
    $picture
}
# The middle of what is new in the first two columns of icons.
function Get-Change($Before, $After) {
    $points = foreach ($x in 0..38) { foreach ($y in 0..169) { if ($Before.GetPixel($x * 4, $y * 4) -ne $After.GetPixel($x * 4, $y * 4)) { [pscustomobject]@{ X = $x * 4; Y = $y * 4 } } } }
    if (-not $points) { throw 'nothing is new on the desktop' }
    $x, $y = 'X', 'Y' | ForEach-Object { $range = $points | Measure-Object $_ -Minimum -Maximum; [int](($range.Minimum + $range.Maximum) / 2) }
    $x, $y
}
function New-File($Path) { Set-Content $Path 'content'; Start-Sleep -Milliseconds 700; $Path }

function Start-Shelf($Effect, $Files) {
    $script:shelf = Start-Process target\release\examples\shelf.exe -ArgumentList (@($Effect, 400, 480) + $Files) -PassThru -RedirectStandardOutput shelf.txt -RedirectStandardError shelf-errors.txt -WindowStyle Hidden
    if (-not (Wait-Until 15 { "$(Get-Content shelf.txt -ErrorAction Ignore)" -match 'ready' })) { throw "the shelf doesn't open" }
    Start-Sleep -Milliseconds 700
}
function Get-Shelf { "$(Get-Content shelf.txt | ForEach-Object { $_ -replace '^\d+ ' })" }
function Stop-Shelf {
    if ($script:Failed) { Get-Content shelf.txt, shelf-errors.txt | ForEach-Object { Write-Host "    $_" } }
    Stop-Process $shelf
    $shelf.WaitForExit()
}
# Drags from the shelf to this place and holds it there for a moment.
function Move-FromShelf($X, $Y, $Hold = 400) {
    [Hand]::Press(500, 560)
    [Hand]::Glide($X, $Y)
    Start-Sleep -Milliseconds $Hold
}
function Wait-Result { Wait-Until 20 { (Get-Shelf) -match 'result' } | Out-Null; Start-Sleep -Milliseconds 400; Get-Shelf }

$shell.MinimizeAll()
$from = Open-Folder "$root\from" 0 40
$to = Open-Folder "$root\to" 510 40
$empty = 720, 330
Start-Following
Check 'drags can be followed' (Wait-Until 10 { (Get-Log) -contains 'ready' })
Get-New | Out-Null
$both = 'drag true drag false'

$file = New-File "$root\from\one.txt"
# The keyboard belongs to the folder, so that Escape reaches it.
[Desk]::Click(300, 55)
Start-Sleep -Milliseconds 600
$at = Get-Spot $from 'one'
[Hand]::Press($at[0], $at[1])
[Hand]::Glide($at[0] + 60, $at[1] + 100)
$reports = Get-Reports 300
Check 'a drag in Explorer is noticed' ("$reports" -eq 'drag true') "$reports"
[Desk]::Press(@($Escape))
$reports = Get-Reports 300
Check 'and its end after Escape' ("$reports" -eq 'drag false') "$reports"
[Hand]::Release()

[Hand]::Press(200, 55)
[Hand]::Glide(230, 75)
[Hand]::Release()
Start-Sleep -Milliseconds 300
[Desk]::MoveWindow($from, 0, 40, 500, 340, $true) | Out-Null
[Hand]::Press(420, 310)
[Hand]::Glide(300, 240)
[Hand]::Release()
$reports = Get-Reports
Check 'moving a window or selecting files is no drag' (@($reports).Count -eq 0) "$reports"

Start-Shelf copy $file
$at = Get-Spot $from 'one'
[Hand]::Press($at[0], $at[1])
[Hand]::Glide(500, 560)
Start-Sleep -Milliseconds 400
Save-Picture 'over the shelf'
[Hand]::Release()
Start-Sleep 1
$said = Get-Shelf
Check 'files can be dropped on a window like the island' ($said -match "hovered .*one\.txt .*dropped .*one\.txt") $said
Check 'and stay where they are' (Test-Path $file)
$reports = Get-Reports
Check 'which was noticed too' ("$reports" -eq $both) "$reports"

# The same window still works after a drag out of it.
Move-FromShelf $empty[0] $empty[1]
Save-Picture 'out of the shelf'
[Hand]::Release()
$said = Wait-Result
Check 'files can be copied to a folder' ($said -match 'result Ok\(Some\(Copy\)\)' -and (Test-Path "$root\to\one.txt") -and (Test-Path $file)) $said
Check 'the button is let go afterwards' ($said -match 'pressed drag .*released' -and $said -notmatch 'clicked') $said
[Desk]::Click(500, 560)
Check 'and works again' (Wait-Until 3 { (Get-Shelf) -match 'clicked' })
Stop-Shelf
$reports = Get-Reports
Check 'drags of other programs do not count' (@($reports).Count -eq 0) "$reports"

$files = (New-File "$root\from\two.txt"), (New-File "$root\other\three.txt")
Start-Shelf move $files
Move-FromShelf $empty[0] $empty[1]
[Hand]::Release()
$said = Wait-Result
$left = @($files | Where-Object { Test-Path $_ }).Count
Check 'files of several folders can be moved' ($said -match 'result Ok\(Some\(Move\)\)' -and $left -eq 0 -and (Test-Path "$root\to\two.txt") -and (Test-Path "$root\to\three.txt")) "$left $said"
Stop-Shelf

Start-Shelf move $file
Move-FromShelf $empty[0] $empty[1]
[Desk]::Press(@($Escape))
$said = Wait-Result
Check 'Escape ends a drag' ($said -match 'result Ok\(None\)' -and (Test-Path $file)) $said
[Hand]::Release()
Stop-Shelf

Start-Shelf move $file
Move-FromShelf 540 600
[Hand]::Release()
$said = Wait-Result
Check 'files that come back to the window did not go anywhere' ($said -match 'result Ok\(None\)' -and (Test-Path $file)) $said
Check 'and that is no click' ($said -match 'released' -and $said -notmatch 'clicked') $said
[Desk]::Click(500, 560)
Check 'but the next one is' (Wait-Until 3 { (Get-Shelf) -match 'clicked' })
Stop-Shelf

Start-Shelf move "$root\from\gone.txt"
Move-FromShelf $empty[0] $empty[1] 0
[Hand]::Release()
$said = Wait-Result
Check 'a missing file is an error' ($said -match 'result Err') $said
Stop-Shelf

# The end of a drag must never get lost, however long the mouse rests before it.
$wrong = @()
foreach ($round in 1..40) {
    $env:PROBE_WAKE = if ($round % 2) { '1' } else { $null }
    $many = New-File "$root\from\many$round.txt"
    $how, $expected = @(('copy', 'Some\(Copy\)'), ('move', 'Some\(Move\)'), ('move', 'None'))[$round % 3]
    Start-Shelf $how $many
    Move-FromShelf $empty[0] $empty[1]
    Start-Sleep -Milliseconds (($round % 5) * 150)
    if ($expected -eq 'None') { [Desk]::Press(@($Escape)) } else { [Hand]::Release() }
    $said = Wait-Result
    [Hand]::Release()
    if ($said -match 'probe') { Write-Host "$round $how here $(Test-Path $many) there $(Test-Path "$root\to\many$round.txt") $said" }
    if ($said -notmatch "result Ok\($expected\)") { $wrong += "$round $how $said" }
    Stop-Shelf
}
Check 'all of 20 drags end as they should' ($wrong.Count -eq 0) ($wrong -join "`n")
Get-Reports | Out-Null

# Another drive, where Explorer copies unless it is told otherwise.
$other = 'C:\drags'
if ((Split-Path $root -Qualifier) -ne 'C:') {
    New-Item -ItemType Directory $other -Force | Out-Null
    $there = Open-Folder $other 510 40
    $far = New-File "$root\from\far.txt"
    Start-Shelf move $far
    Move-FromShelf $empty[0] $empty[1]
    [Hand]::Release()
    $said = Wait-Result
    Check 'files can be moved to another drive' ($said -match 'result Ok\(Some\(Move\)\)' -and -not (Test-Path $far) -and (Test-Path "$other\far.txt")) $said
    Stop-Shelf
    [Desk]::Close($there)
} else { Write-Host 'there is no other drive to move files to' }

# Explorer asks what to do, and answers the drag only after that.
Set-Content "$root\to\asked.txt" 'old'
$asked = New-File "$root\from\asked.txt"
Start-Shelf copy $asked
Move-FromShelf $empty[0] $empty[1]
[Hand]::Release()
$dialog = [IntPtr]::Zero
Wait-Until 10 { $script:dialog = [Desk]::FindWindow('OperationStatusWindow', [NullString]::Value); $dialog -ne [IntPtr]::Zero } | Out-Null
Start-Sleep -Milliseconds 500
$said = Get-Shelf
Check 'Explorer asks before it replaces a file' ($dialog -ne [IntPtr]::Zero -and $said -notmatch 'result') $said
[Desk]::Click(500, 560)
Check 'and the window works in the meantime' (Wait-Until 2 { (Get-Shelf) -match 'clicked' }) (Get-Shelf)
[Desk]::Close($dialog)
Check 'the drag is over once that is answered' ((Wait-Result) -match 'result Ok') (Get-Shelf)
Check 'and the file is as it was' ((Get-Content "$root\to\asked.txt") -eq 'old')
Stop-Shelf
Get-Reports | Out-Null

$notepad = Start-Process notepad $file -PassThru
Wait-Until 15 { $notepad.Refresh(); $notepad.MainWindowHandle -ne [IntPtr]::Zero } | Out-Null
[Desk]::MoveWindow($notepad.MainWindowHandle, 100, 100, 600, 400, $true) | Out-Null
Start-Sleep 1
[Hand]::Press(120, 160)
[Hand]::Glide(300, 220)
[Hand]::Release()
$reports = Get-Reports
Check 'selecting text is no drag' (@($reports).Count -eq 0) "$reports"
Stop-Process $notepad

$shell.MinimizeAll()
# Windows fade away, and so does what was selected.
Start-Sleep 3
$before = Get-Picture
New-File "$([Environment]::GetFolderPath('Desktop'))\zebra.txt" | Out-Null
Start-Sleep 1
$at = Get-Change $before (Get-Picture)
Write-Host "the new icon is at $at"
[Hand]::Press($at[0], $at[1])
[Hand]::Glide($at[0] + 200, $at[1] + 60)
Start-Sleep -Milliseconds 300
Save-Picture 'on the desktop'
[Hand]::Release()
$reports = Get-Reports
Check 'a drag on the desktop is noticed' ("$reports" -eq $both) "$reports"
[Hand]::Press(700, 500)
[Hand]::Glide(600, 400)
[Hand]::Release()
$reports = Get-Reports
Check 'selecting icons is no drag' (@($reports).Count -eq 0) "$reports"

$follow.Refresh()
Write-Host ('processor time of the watchers: {0:N0} ms' -f $follow.TotalProcessorTime.TotalMilliseconds)
$follow.StandardInput.Close()
Check 'and nobody has to wait for the watchers' ($follow.WaitForExit(5000))
