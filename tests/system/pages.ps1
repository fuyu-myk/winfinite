# Uses the pages of the island like a person would: arranges, types, copies and drags files.
param([string] $Pictures = 'pictures')
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
if ($env:GITHUB_ACTIONS -ne 'true') {
    throw 'This script changes the machine. Run it only on disposable virtual machines.'
}
. "$PSScriptRoot\desk.ps1"
. "$PSScriptRoot\panel.ps1"
. "$PSScriptRoot\toasts.ps1"

$Folder = "$env:LOCALAPPDATA\WinFinite"
$Files = "$env:RUNNER_TEMP\files"
New-Item -ItemType Directory $Folder, $Pictures, "$Files\from", "$Files\to" -Force | Out-Null
$shell = New-Object -ComObject Shell.Application

function Start-Ui {
    $script:ui = Start-Process target\release\winfinite-ui.exe -ArgumentList '--background' -PassThru
    Check 'starts' (Wait-Until 20 { [Desk]::Find($ui.Id, 'WinFinite') -ne [IntPtr]::Zero })
    $script:window = [Desk]::Find($ui.Id, 'WinFinite')
    Check 'shows on the desktop' (Wait-Until 5 { Test-Shown }) ([Desk]::InFront())
    Start-Sleep -Milliseconds 800
}
function Open-Page($Name) {
    [Desk]::Click($middle, $pill)
    Check "opens for $Name" (Wait-Open)
    Start-Sleep -Milliseconds 700
    Open-Tab $Name
}
function Close-Page {
    [Desk]::Press(@($Escape))
    Check 'closes' (Wait-Closed)
    Start-Sleep -Milliseconds 700
}
# Programs give up if someone else holds the clipboard for too long.
function Copy-It($Name, $Action) {
    $problem = ''
    try { & $Action } catch { $problem = "$_" }
    Check "$Name can be copied" (-not $problem) $problem
    Start-Sleep -Milliseconds 600
}
function Test-Saved($File, $Text) { (Get-Content "$Folder\$File" -Raw -ErrorAction Ignore) -match $Text }

Set-Access 'On'
Close-Settings
Add-Sender 'Test.Mail' 'Mail'
Check 'the desktop is empty' (Close-Greetings) ([Desk]::InFront())
$shell.MinimizeAll()
Start-Sleep 1
Click-Desktop
'island = true' | Set-Content "$Folder\settings.toml"
Start-Ui

Write-Host '--- overview'
Open-Page 'Overview'
Save-Picture 'overview'
Click-Page 521 26
Start-Sleep -Milliseconds 400
Save-Picture 'arranging'
Click-Page 56 139
Check 'the choice of tiles is saved' (Wait-Until 3 { Test-Saved 'island.toml' 'timer' }) (Get-Content "$Folder\island.toml" -Raw -ErrorAction Ignore)
Click-Page 511 65
Start-Sleep -Milliseconds 400
Save-Picture 'overview with a timer'

Write-Host '--- reminders'
Open-Tab 'Reminders'
Save-Picture 'reminders'
Click-Page 128 267
Send-Text 'tea in 3 min'
Start-Sleep -Milliseconds 300
Save-Picture 'typing a reminder'
Send-Text '{ENTER}'
$typed = Get-Date
Check 'the reminder is saved' (Wait-Until 3 { Test-Saved 'reminders.toml' 'tea' })
Click-Page 525 64
Save-Picture 'next month'
Click-Page 316 64
Save-Picture 'months'
Close-Page

Write-Host '--- notifications, and music without anything'
Open-Page 'Notifications'
Save-Picture 'notifications off'
Click-Page 280 162
Check 'notifications can be switched on' (Wait-Until 3 { Test-Saved 'settings.toml' 'shows_notifications = true' })
Send-Toast 'Test.Mail' 'Anna', 'Lunch at one?'
Send-Toast 'Test.Mail' 'Ben', 'The tickets are here'
Start-Sleep 5
Save-Picture 'notifications'
Click-Page 514 132
Check 'one can be removed in Windows too' (Wait-Until 8 { (Get-Held 'Test.Mail') -eq 1 }) (Get-Held 'Test.Mail')
Start-Sleep 3
Save-Picture 'one notification'
Click-Page 505 65
Check 'and all of them' (Wait-Until 8 { (Get-Held 'Test.Mail') -eq 0 }) (Get-Held 'Test.Mail')
Open-Tab 'Music'
Save-Picture 'no music'
Close-Page
$narrow = Get-Width
Send-Toast 'Test.Mail' 'Clara', 'See you soon'
Check 'a new one shows on the pill' (Wait-Until 6 { (Get-Width) -gt $narrow + 20 }) "$narrow, $(Get-Width)"
Save-Picture 'notification on the pill'
Start-Sleep 7

Write-Host '--- clipboard'
Set-Clipboard 'copied before'
Open-Page 'Clipboard'
Save-Picture 'clipboard off'
Click-Page 280 174
Check 'the history can be switched on' (Wait-Until 3 { Test-Saved 'settings.toml' 'keeps_clipboard = true' })
Close-Page
Copy-It 'a text' { Set-Clipboard 'Bread, olive oil and tomatoes' }
Copy-It 'a link' { Set-Clipboard 'https://github.com/iced-rs/iced' }
$drawing = New-Object Drawing.Bitmap 320, 200
$canvas = [Drawing.Graphics]::FromImage($drawing)
$canvas.Clear([Drawing.Color]::SteelBlue)
$canvas.FillEllipse([Drawing.Brushes]::Orange, 90, 40, 120, 120)
Copy-It 'a picture' { [Windows.Forms.Clipboard]::SetImage($drawing) }
'content' | Set-Content "$Files\from\one.txt"
$list = New-Object Collections.Specialized.StringCollection
$list.Add("$Files\from\one.txt") | Out-Null
Copy-It 'a file' { [Windows.Forms.Clipboard]::SetFileDropList($list) }
Open-Page 'Clipboard'
Save-Picture 'clipboard'
Click-Page 146 65
Save-Picture 'links'
Click-Page 114 250
Check 'pins are saved' (Wait-Until 3 { Test-Path "$Folder\clipboard.pins" })
$saved = [Text.Encoding]::Latin1.GetString([IO.File]::ReadAllBytes("$Folder\clipboard.pins"))
Check 'but not in a readable form' ($saved -and $saved -notmatch 'iced|github|h.t.t.p')
Click-Page 90 150
Check 'a click copies it again' (Wait-Until 3 { (Get-Clipboard) -eq 'https://github.com/iced-rs/iced' }) (Get-Clipboard)
Check 'and closes the island' (Wait-Closed)
Start-Sleep -Milliseconds 700
Open-Page 'Clipboard'
Click-Page 400 65
Send-Text 'olive'
Start-Sleep -Milliseconds 400
Save-Picture 'searching the clipboard'
[Desk]::Press(@($Escape))
if (-not (Wait-Closed)) { [Desk]::Press(@($Escape)) }
Check 'escape closes it' (Wait-Closed)

Write-Host '--- the reminder'
$notepad = Start-Process notepad -PassThru
Check 'notepad opens' (Wait-Until 15 { $notepad.Refresh(); $notepad.MainWindowHandle -ne [IntPtr]::Zero })
Show-Notepad
$left = 184 - ((Get-Date) - $typed).TotalSeconds
Check 'the reminder is still to come' ($left -gt 5) ('{0:N0} s' -f $left)
Check 'the island is gone' (Wait-Until 3 { -not (Test-Shown) })
Check 'the reminder shows above a program' (Wait-Until $left { Test-Shown })
Start-Sleep 1
Save-Picture 'reminder above a program'
Check 'without taking the keyboard' ([Desk]::GetForegroundWindow() -eq $notepad.MainWindowHandle)
Stop-Process $notepad

Write-Host '--- a new start'
Stop-Process $ui
$ui.WaitForExit()
(Get-Content "$Folder\settings.toml") -replace 'opens_on_hover = false', 'opens_on_hover = true' | Set-Content "$Folder\settings.toml"
$shell.MinimizeAll()
Click-Desktop
Start-Ui
[Desk]::SetCursorPos($middle + 2, $pill) | Out-Null
Start-Sleep -Milliseconds 60
[Desk]::SetCursorPos($middle, $pill) | Out-Null
Check 'the mouse alone opens the island' (Wait-Open)
Start-Sleep -Milliseconds 600
Save-Picture 'opened without a click'
[Desk]::SetCursorPos($middle, $screen.Bottom - 100) | Out-Null
Check 'and closes it' (Wait-Closed)
Start-Sleep -Milliseconds 700
Open-Page 'Clipboard'
Save-Picture 'only pins are left'
Click-Page 90 150
Check 'the pin can still be copied' (Wait-Closed)

Write-Host '--- the shelf'
function Open-Folder($Path, $X) {
    Start-Process explorer.exe $Path
    $script:found = $null
    Wait-Until 20 { $script:found = @($shell.Windows() | Where-Object { $_.Document.Folder.Self.Path -eq $Path })[0]; $found } | Out-Null
    Start-Sleep 1
    [Desk]::MoveWindow([IntPtr]$found.HWND, $X, 330, 500, 380, $true) | Out-Null
    [IntPtr]$found.HWND
}
function Get-Spot($Window, $Name) {
    $type = [Windows.Automation.AutomationElement]::ControlTypeProperty
    $entries = New-Object Windows.Automation.PropertyCondition $type, ([Windows.Automation.ControlType]::ListItem)
    $script:spot = $null
    Wait-Until 10 {
        $tree = [Windows.Automation.AutomationElement]::FromHandle($Window)
        $script:spot = $tree.FindAll('Descendants', $entries) | Where-Object { $_.Current.Name -like "$Name*" } | Select-Object -First 1
        $script:spot
    } | Out-Null
    if (-not $spot) { throw "$Name isn't shown" }
    $place = $spot.Current.BoundingRectangle
    [int]($place.X + [Math]::Min(40, $place.Width / 2)), [int]($place.Y + $place.Height / 2)
}
'content' | Set-Content "$Files\from\two.txt"
$from = Open-Folder "$Files\from" 0
$to = Open-Folder "$Files\to" 510
Check 'the island is gone while Explorer is in front' (Wait-Until 3 { -not (Test-Shown) }) ([Desk]::InFront())
foreach ($name in 'one', 'two') {
    $at = Get-Spot $from $name
    [Desk]::Hold($at[0], $at[1])
    [Desk]::Glide($at[0] + 60, $at[1] - 40)
    Check "dragging $name brings the shelf" (Wait-Until 3 { (Test-Shown) -and (Get-Height) -gt 120 })
    Start-Sleep -Milliseconds 500
    [Desk]::Glide($middle, $top + 160)
    Start-Sleep -Milliseconds 300
    Save-Picture "dragging $name"
    [Desk]::Release()
    Check "$name is on the shelf" (Wait-Until 3 { Test-Saved 'shelf.toml' "$name\.txt" })
    Check 'and still in its folder' (Test-Path "$Files\from\$name.txt")
    Start-Sleep 1
    Save-Picture "dropped $name"
    Check 'the shelf leaves' (Wait-Until 8 { -not (Test-Shown) }) ([Desk]::InFront())
}
function Open-Shelf {
    [Desk]::ShowWindow($from, 6) | Out-Null
    [Desk]::ShowWindow($to, 6) | Out-Null
    Wait-Until 3 { Test-Shown } | Out-Null
    Start-Sleep -Milliseconds 700
    [Desk]::ShowWindow($to, 4) | Out-Null
    Start-Sleep -Milliseconds 500
    Click-Desktop
    Wait-Until 3 { Test-Shown } | Out-Null
    Start-Sleep -Milliseconds 700
    Open-Page 'Shelf'
}
function Drag-To-Folder($X, $Y) {
    $place = [Desk]::Place($to)
    [Desk]::Hold($middle - 280 + $X, $top + 8 + $Y)
    [Desk]::Glide([int](($place.Left + $place.Right) / 2) + 60, $place.Bottom - 80)
    Start-Sleep -Milliseconds 700
    [Desk]::Release()
}
Open-Shelf
Save-Picture 'shelf'
Drag-To-Folder 70 130
Check 'a file can be dragged from the shelf' (Wait-Until 5 { Test-Path "$Files\to\one.txt" })
Check 'as a copy' (Test-Path "$Files\from\one.txt")
Start-Sleep 1
Save-Picture 'after dragging one'
Remove-Item "$Files\to\one.txt"
if ((Get-Height) -lt 120) { Open-Shelf }
Click-Page 358 65
Save-Picture 'shelf set to move'
Drag-To-Folder 440 65
Check 'all can be moved together' (Wait-Until 5 { (Test-Path "$Files\to\one.txt") -and (Test-Path "$Files\to\two.txt") })
Check 'and are gone from their folder' (Wait-Until 3 { -not (Get-ChildItem "$Files\from") })
Start-Sleep 1
Save-Picture 'after moving all'
if ((Get-Height) -lt 120) { Open-Shelf }
Click-Page 511 65
Check 'the shelf can be cleared' (Wait-Until 3 { -not (Test-Saved 'shelf.toml' '\.txt') }) (Get-Content "$Folder\shelf.toml" -Raw)
Check 'without deleting anything' ((Get-ChildItem "$Files\to").Count -eq 2)
Save-Picture 'empty shelf'

Write-Host '--- settings'
Open-Tab 'Settings'
Check 'the settings open' (Wait-Until 5 { [Desk]::Find($ui.Id, 'WinFinite settings') -ne [IntPtr]::Zero })
Start-Sleep 1
$place = [Desk]::Place([Desk]::Find($ui.Id, 'WinFinite settings'))
Open-Settings-Tab $place 'Island'
Save-Picture 'settings'
$ui.Refresh()
Write-Host ('private memory {0:N0} MB' -f ($ui.PrivateMemorySize64 / 1MB))
Check 'is still running' (-not $ui.HasExited)
Stop-Process $ui
if ($script:Failed) { throw "$($script:Failed) checks failed" }
