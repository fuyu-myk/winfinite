# Uses the island like a person would: clicks, drags, plays music and opens programs in front.
param([string] $Pictures = 'pictures')
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
if ($env:GITHUB_ACTIONS -ne 'true') {
    throw 'This script changes the machine. Run it only on disposable virtual machines.'
}
. "$PSScriptRoot\desk.ps1"

$Folder = "$env:LOCALAPPDATA\WinFinite"
New-Item -ItemType Directory $Folder, $Pictures -Force | Out-Null
$screen = [Windows.Forms.Screen]::PrimaryScreen.WorkingArea
$middle = $screen.Left + [int]($screen.Width / 2)
$top = $screen.Top
$pill = $top + 26

function Get-Island { [Desk]::Covered($window) }
function Get-Width { $area = Get-Island; $area.Right - $area.Left }
function Get-Height { $area = Get-Island; $area.Bottom - $area.Top }
function Test-Shown { [Desk]::IsWindowVisible($window) }
# The panel is 420 wide. Places in it are measured from its top left corner.
function Click-Panel($X, $Y) { [Desk]::Click($middle - 210 + $X, $top + 8 + $Y); Start-Sleep -Milliseconds 300 }
function Click-Desktop { [Desk]::Click($middle, $screen.Bottom - 60) }
function Wait-Open { Wait-Until 3 { (Get-Height) -gt 200 } }
function Wait-Closed { Wait-Until 3 { (Get-Height) -lt 60 } }
function Measure-Work($Name, $Limit) {
    $ui.Refresh()
    $before = $ui.TotalProcessorTime
    Start-Sleep 6
    $ui.Refresh()
    $share = ($ui.TotalProcessorTime - $before).TotalMilliseconds / 60
    Write-Host ('{0}: {1:N1} % of one processor, private memory {2:N0} MB' -f $Name, $share, ($ui.PrivateMemorySize64 / 1MB))
    Check "$Name costs less than $Limit %" ($share -lt $Limit) $share
}
function Show-Notepad {
    [Desk]::ShowWindow($notepad.MainWindowHandle, 9) | Out-Null
    Start-Sleep -Milliseconds 400
    $place = [Desk]::Place($notepad.MainWindowHandle)
    [Desk]::Click([int](($place.Left + $place.Right) / 2), $place.Bottom - 60)
}

# Windows Server greets with dialogs about its paging file, which are programs in front.
foreach ($round in 1..10) {
    $titles = 'System Properties', 'Performance Options', 'Virtual Memory'
    $open = @($titles | ForEach-Object { [Desk]::FindWindow('#32770', $_) } | Where-Object { $_ -ne [IntPtr]::Zero })
    $open | ForEach-Object { [Desk]::Close($_) }
    Start-Sleep -Milliseconds 300
}
Check 'the desktop is empty' (-not $open) ([Desk]::InFront())
(New-Object -ComObject Shell.Application).MinimizeAll()
Start-Sleep 1
Click-Desktop
'island = true' | Set-Content "$Folder\settings.toml"
$ui = Start-Process target\release\winfinite-ui.exe -ArgumentList '--background' -PassThru
Check 'starts' (Wait-Until 20 { [Desk]::Find($ui.Id, 'WinFinite') -ne [IntPtr]::Zero })
$window = [Desk]::Find($ui.Id, 'WinFinite')

Write-Host '--- the pill'
Check 'shows on the desktop' (Wait-Until 5 { Test-Shown })
Start-Sleep 1
Check 'leaves the keyboard alone' ([Desk]::GetForegroundWindow() -ne $window)
Check 'is not listed among the open windows' ([Desk]::IsToolWindow($window))
$area = Get-Island
Write-Host "covers $($area.Left),$($area.Top) to $($area.Right),$($area.Bottom)"
Check 'is small and in the middle' ((Get-Width) -lt 200 -and (Get-Height) -lt 60 -and [Math]::Abs(($area.Left + $area.Right) / 2 - $middle) -le 2)
Save-Picture 'clock'
Measure-Work 'the clock' 1
Measure-Turns $ui $middle $pill

Write-Host '--- programs in front'
$notepad = Start-Process notepad -PassThru
Check 'notepad opens' (Wait-Until 15 { $notepad.Refresh(); $notepad.MainWindowHandle -ne [IntPtr]::Zero })
Show-Notepad
Check 'leaves when a program is in front' (Wait-Until 3 { -not (Test-Shown) })
Save-Picture 'notepad in front'
[Desk]::ShowWindow($notepad.MainWindowHandle, 6) | Out-Null
Check 'returns when the program is minimised' (Wait-Until 3 { Test-Shown }) ([Desk]::InFront())
Show-Notepad
Check 'leaves again' (Wait-Until 3 { -not (Test-Shown) })

Write-Host '--- search'
$times = [Desk]::UntilUsable($window, 5, @($Alt, $Space))
Write-Host ('hotkey to keyboard {0:N0} ms' -f $times[0])
Check 'opens above a program' ($times[0] -ge 0)
Start-Sleep -Milliseconds 600
Send-Text 'wf'
Start-Sleep 1
Save-Picture 'search'
Check 'is as wide as the launcher' ((Get-Width) -gt 700)
[Desk]::Press(@($Escape))
Start-Sleep -Milliseconds 200
[Desk]::Press(@($Escape))
Check 'escape closes it' (Wait-Until 3 { -not (Test-Shown) })
Check 'and gives the keyboard back' ([Desk]::GetForegroundWindow() -eq $notepad.MainWindowHandle) ([Desk]::InFront())
[Desk]::ShowWindow($notepad.MainWindowHandle, 6) | Out-Null
Wait-Until 3 { Test-Shown } | Out-Null
Start-Sleep -Milliseconds 600
[Desk]::DragDown($middle, $pill, 60)
Check 'pulling the pill down opens the search' (Wait-Until 3 { (Get-Width) -gt 700 })
Start-Sleep -Milliseconds 600
[Desk]::Press(@($Escape))
Check 'it becomes the pill again' (Wait-Closed)

Write-Host '--- timer'
Start-Sleep -Milliseconds 600
[Desk]::Click($middle, $pill)
Check 'a click opens the panel' (Wait-Open)
Check 'which has the keyboard' ([Desk]::GetForegroundWindow() -eq $window)
Start-Sleep -Milliseconds 600
Save-Picture 'timer'
Click-Panel 64 183
Click-Panel 381 81
$started = Get-Date
Save-Picture 'timer running'
Click-Desktop
Check 'a click elsewhere closes it' (Wait-Closed)
Start-Sleep -Milliseconds 600
Save-Picture 'pill with timer'
$narrow = Get-Width

Write-Host '--- music'
$player = Start-Process target\release\examples\player.exe -PassThru -RedirectStandardOutput player.txt -WindowStyle Hidden
$desktop = [Desk]::GetForegroundWindow()
Check 'the player starts' (Wait-Until 10 { (Get-Content player.txt -Raw -ErrorAction Ignore) -match 'ready' })
Check 'music joins the timer in a circle' (Wait-Until 5 { (Get-Width) -gt $narrow + 30 }) (Get-Width)
Start-Sleep 1
Save-Picture 'timer with music beside it'
[Desk]::Click((Get-Island).Right - 18, $pill)
Check 'a click on the circle opens the music' (Wait-Open)
Start-Sleep -Milliseconds 600
Save-Picture 'music'
Click-Panel 210 178
Check 'pausing reaches the player' (Wait-Until 3 { (Get-Content player.txt -Raw) -match 'pause' })
Start-Sleep 1
Save-Picture 'paused'
Click-Panel 264 178
Check 'so does the next piece' (Wait-Until 3 { (Get-Content player.txt -Raw) -match 'next' }) (Get-Content player.txt -Raw)
Start-Sleep 1
Save-Picture 'next piece'
[Desk]::Press(@($Escape))
Check 'escape closes the panel' (Wait-Closed)
Start-Sleep -Milliseconds 600
Check 'the music has the first place now' ((Get-Width) -gt $narrow + 60) (Get-Width)
Save-Picture 'music with the timer beside it'
Measure-Work 'music on the pill' 6

[Desk]::RightClick($middle, $pill)
Check 'a right click opens a menu' (Wait-Until 3 { [Desk]::FindWindow('#32768', $null) -ne [IntPtr]::Zero })
Save-Picture 'menu'
Send-Text '{DOWN}{ENTER}'
Check 'which hides the music' (Wait-Until 3 { [Math]::Abs((Get-Width) - $narrow) -lt 12 }) (Get-Width)
Check 'and gives the keyboard back' (Wait-Until 2 { [Desk]::GetForegroundWindow() -eq $desktop }) ([Desk]::InFront())
Stop-Process $player

Write-Host '--- the end of a timer'
Start-Sleep -Milliseconds 600
[Desk]::Click($middle, $pill)
Check 'the timer opens' (Wait-Open)
Start-Sleep -Milliseconds 600
foreach ($minute in 1..4) { Click-Panel 243 81 }
Save-Picture 'last minute'
Show-Notepad
Check 'leaves while the timer runs' (Wait-Until 3 { -not (Test-Shown) })
Measure-Work 'an island that is out of sight' 0.5
$left = 75 - ((Get-Date) - $started).TotalSeconds
Check 'the timer shows above a program when it ends' (Wait-Until ([Math]::Max($left, 5)) { Test-Shown })
Start-Sleep 1
Save-Picture 'time is up'
Check 'without taking the keyboard' ([Desk]::GetForegroundWindow() -eq $notepad.MainWindowHandle)
Check 'and leaves again' (Wait-Until 15 { -not (Test-Shown) })
Stop-Process $notepad
Check 'closing the program brings it back' (Wait-Until 3 { Test-Shown }) ([Desk]::InFront())

Write-Host '--- the switch in the settings'
Start-Sleep -Milliseconds 600
[Desk]::Click($middle, $pill)
Wait-Open | Out-Null
Start-Sleep -Milliseconds 600
Click-Panel 151 28
Check 'the settings open' (Wait-Until 5 { [Desk]::Find($ui.Id, 'WinFinite settings') -ne [IntPtr]::Zero })
Start-Sleep 1
Check 'the island leaves for them' (Wait-Until 3 { -not (Test-Shown) })
$settings = [Desk]::Find($ui.Id, 'WinFinite settings')
[Desk]::UntilVisible($window, $true, @($Alt, $Space)) | Out-Null
Start-Sleep -Milliseconds 600
[Desk]::Press(@($Escape))
Check 'the search opens above them and goes back to them' (Wait-Until 3 { [Desk]::GetForegroundWindow() -eq $settings }) ([Desk]::InFront())
function Test-Switch($Wanted) { (Get-Content "$Folder\settings.toml" -Raw) -match "island = $Wanted" }
$place = [Desk]::Place($settings)
[Desk]::Click($place.Left + 208, $place.Top + 69)
Start-Sleep -Milliseconds 400
$row = 90, 98, 106, 114, 122 | Where-Object {
    if (Test-Switch 'true') {
        [Desk]::Click($place.Left + 48, $place.Top + 31 + $_)
        Start-Sleep -Milliseconds 400
        Test-Switch 'false'
    }
} | Select-Object -First 1
Save-Picture 'settings'
Check 'the switch turns it off' (Test-Switch 'false')
[Desk]::Click($place.Left + 48, $place.Top + 31 + $row)
Check 'and on again' (Wait-Until 3 { Test-Switch 'true' })
Start-Sleep 1
$window = [Desk]::Find($ui.Id, 'WinFinite')
Check 'but not above the settings' (-not (Test-Shown))
Save-Picture 'on again'
[Desk]::ShowWindow($settings, 6) | Out-Null
Check 'minimising them shows it' (Wait-Until 3 { Test-Shown }) ([Desk]::InFront())
[Desk]::ShowWindow($settings, 9) | Out-Null
Start-Sleep 1
$front = [Desk]::InFront()
# Windows may restore them behind the desktop. A click changes nothing if they are in front already.
[Desk]::Click($place.Right - 60, $place.Top + 200)
Check 'and going back to them hides it' (Wait-Until 3 { -not (Test-Shown) }) "after restoring, $front"
Write-Host "after restoring, $front"
[Desk]::Click($place.Left + 48, $place.Top + 31 + $row)
Check 'it can be turned off for good' (Wait-Until 3 { Test-Switch 'false' })
Send-Text '%{F4}'
Start-Sleep 1
$window = [Desk]::Find($ui.Id, 'WinFinite')
Check 'nothing stays on the desktop' (-not (Test-Shown))
Check 'the launcher opens on its own' ([Desk]::UntilVisible($window, $true, @($Alt, $Space)) -ge 0)
Start-Sleep -Milliseconds 500
Save-Picture 'launcher without the island'
Check 'is still running' (-not $ui.HasExited)
Stop-Process $ui
if ($script:Failed) { throw "$($script:Failed) checks failed" }
