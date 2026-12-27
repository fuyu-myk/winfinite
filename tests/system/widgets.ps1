# Uses the widgets like a person would: covers them, shows the desktop, moves and removes them.
param([string] $Pictures = 'pictures')
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
if ($env:GITHUB_ACTIONS -ne 'true') {
    throw 'This script changes the machine. Run it only on disposable virtual machines.'
}
. "$PSScriptRoot\desk.ps1"

$Folder = "$env:LOCALAPPDATA\WinFinite"
$Kinds = 'Clock', 'Calendar', 'Music', 'Timer', 'Battery'
New-Item -ItemType Directory $Folder, $Pictures -Force | Out-Null
$screen = [Windows.Forms.Screen]::PrimaryScreen.WorkingArea
$middle = $screen.Left + [int]($screen.Width / 2)

function Start-WinFinite {
    $script:ui = Start-Process target\release\winfinite-ui.exe -ArgumentList '--background' -PassThru
}
function Get-Widget($Kind) { [Desk]::Find($ui.Id, "WinFinite $Kind") }
function Get-Shown { @($Kinds | Where-Object { $w = Get-Widget $_; $w -ne [IntPtr]::Zero -and [Desk]::IsWindowVisible($w) }) }
# The widgets that someone sees, judged by the middle of their upper edge.
function Get-Seen {
    @($Kinds | Where-Object {
        $widget = Get-Widget $_
        $place = [Desk]::Place($widget)
        [Desk]::At([int](($place.Left + $place.Right) / 2), $place.Top + 6) -eq $widget
    })
}
function Wait-Seen($Count) { Wait-Until 3 { (Get-Seen).Count -eq $Count } }
function Click-Widget($Kind, $X, $Y) {
    $place = [Desk]::Place((Get-Widget $Kind))
    [Desk]::Click($place.Left + $X, $place.Top + $Y)
    Start-Sleep -Milliseconds 300
}
function Show-Desktop { [Desk]::Press(@(0x5B, 0x44)); Start-Sleep -Milliseconds 900 }
function Get-Settings { Get-Content "$Folder\settings.toml" -Raw }
function Measure-Work($Name, $Limit) {
    $ui.Refresh()
    $before = $ui.TotalProcessorTime
    Start-Sleep 6
    $ui.Refresh()
    $share = ($ui.TotalProcessorTime - $before).TotalMilliseconds / 60
    Write-Host ('{0}: {1:N1} % of one processor, private memory {2:N0} MB' -f $Name, $share, ($ui.PrivateMemorySize64 / 1MB))
    Check "$Name costs less than $Limit %" ($share -lt $Limit) $share
}

# Windows Server greets with dialogs about its paging file, which are programs in front.
foreach ($round in 1..10) {
    $titles = 'System Properties', 'Performance Options', 'Virtual Memory'
    $titles | ForEach-Object { [Desk]::FindWindow('#32770', $_) } | Where-Object { $_ -ne [IntPtr]::Zero } | ForEach-Object { [Desk]::Close($_) }
    Start-Sleep -Milliseconds 300
}
(New-Object -ComObject Shell.Application).MinimizeAll()
Start-Sleep 1
[Desk]::Click($middle, $screen.Bottom - 60)
@('island = false') + ($Kinds | ForEach-Object { "[widgets.$($_.ToLower())]"; 'is_on = true' }) | Set-Content "$Folder\settings.toml"
Start-WinFinite

Write-Host '--- on the desktop'
Check 'all widgets show' (Wait-Until 20 { (Get-Shown).Count -eq 5 }) (Get-Shown)
Start-Sleep 1
Save-Picture 'widgets'
$places = $Kinds | ForEach-Object { [Desk]::Place((Get-Widget $_)) }
foreach ($place in $places) { Write-Host "$($place.Left),$($place.Top) to $($place.Right),$($place.Bottom)" }
Check 'on the screen' (-not ($places | Where-Object { $_.Left -lt $screen.Left -or $_.Top -lt $screen.Top -or $_.Right -gt $screen.Right -or $_.Bottom -gt $screen.Bottom }))
Check 'without covering each other' ((Get-Seen).Count -eq 5) (Get-Seen)
Check 'and leave the keyboard alone' (-not ($Kinds | Where-Object { (Get-Widget $_) -eq [Desk]::GetForegroundWindow() }))
Check 'none is listed among the open windows' (-not ($Kinds | Where-Object { -not [Desk]::IsToolWindow((Get-Widget $_)) }))
Measure-Work 'five widgets at rest' 1

Write-Host '--- behind programs'
$notepad = Start-Process notepad -PassThru
Check 'notepad opens' (Wait-Until 15 { $notepad.Refresh(); $notepad.MainWindowHandle -ne [IntPtr]::Zero })
[Desk]::ShowWindow($notepad.MainWindowHandle, 3) | Out-Null
[Desk]::Click($middle, $screen.Bottom - 80)
Check 'a program covers them' (Wait-Seen 0) (Get-Seen)
Show-Desktop
Check 'Win+D shows them' (Wait-Seen 5) "$(Get-Seen), $([Desk]::InFront())"
Save-Picture 'desktop shown'
Show-Desktop
Check 'Win+D covers them again' (Wait-Seen 0) "$(Get-Seen), $([Desk]::InFront())"
[Desk]::ShowWindow($notepad.MainWindowHandle, 9) | Out-Null
$place = [Desk]::Place($notepad.MainWindowHandle)
$free = 40, ($screen.Right - 40) | Where-Object { $_ -lt $place.Left -or $_ -gt $place.Right } | Select-Object -First 1
[Desk]::Click($(if ($free) { $free } else { $middle }), $screen.Bottom - 20)
Start-Sleep -Milliseconds 500
Write-Host "beside notepad, $([Desk]::InFront())"
Check 'they stay behind it when the desktop is clicked' (-not ($Kinds | Where-Object { -not [Desk]::IsBehind((Get-Widget $_), $notepad.MainWindowHandle) }))
Show-Desktop
Check 'Win+D from the desktop shows them' (Wait-Seen 5) "$(Get-Seen), $([Desk]::InFront())"
Stop-Process $notepad
Start-Sleep -Milliseconds 500
Show-Desktop
Check 'they show after Win+D without programs' (Wait-Seen 5) "$(Get-Seen), $([Desk]::InFront())"
Show-Desktop
Check 'and after another one' (Wait-Seen 5) "$(Get-Seen), $([Desk]::InFront())"

Write-Host '--- buttons'
Get-Service 'NPSMSvc*' -ErrorAction Ignore | ForEach-Object { Write-Host "$($_.Name) $($_.Status) $($_.StartType)" }
$front = [Desk]::GetForegroundWindow()
$player = Start-Process target\release\examples\player.exe -PassThru -RedirectStandardOutput player.txt -WindowStyle Hidden
Check 'the player starts' (Wait-Until 10 { (Get-Content player.txt -Raw -ErrorAction Ignore) -match 'ready' })
Start-Sleep 1
Click-Widget 'Timer' 60 142
Click-Widget 'Timer' 323 49
Start-Sleep 2
Save-Picture 'music and timer'
Measure-Work 'music and a timer' 6
Click-Widget 'Music' 180 139
Check 'pausing reaches the player' (Wait-Until 3 { (Get-Content player.txt -Raw) -match 'pause' }) (Get-Content player.txt -Raw)
Click-Widget 'Music' 234 139
Check 'so does the next piece' (Wait-Until 3 { (Get-Content player.txt -Raw) -match 'next' }) (Get-Content player.txt -Raw)
Check 'without taking the keyboard' ([Desk]::GetForegroundWindow() -eq $front) ([Desk]::InFront())
Stop-Process $player
Start-Sleep 1
Save-Picture 'nothing playing'

Write-Host '--- moving'
$clock = Get-Widget 'Clock'
$from = [Desk]::Place($clock)
[Desk]::Drag($from.Left + 86, $from.Top + 12, $screen.Left + 86 + 22, $screen.Bottom - 172 - 21 + 12)
Start-Sleep -Milliseconds 500
$to = [Desk]::Place($clock)
Write-Host "from $($from.Left),$($from.Top) to $($to.Left),$($to.Top)"
Save-Picture 'moved'
Check 'the clock lines up with the corner' ($to.Left -eq $screen.Left + 16 -and $to.Bottom -eq $screen.Bottom - 16)
Check 'its place is kept' ((Get-Settings) -match "place = \[\s*$($to.Left),\s*$($to.Top),?\s*\]") (Get-Settings)
[Desk]::Drag($to.Left + 86, $to.Top + 12, $screen.Left - 200, $screen.Bottom + 300)
Start-Sleep -Milliseconds 500
$edge = [Desk]::Place($clock)
Check 'it stays on the screen' ($edge.Left -eq $screen.Left -and $edge.Bottom -eq $screen.Bottom) "$($edge.Left),$($edge.Bottom)"

Write-Host '--- removing'
$place = [Desk]::Place((Get-Widget 'Battery'))
[Desk]::RightClick($place.Left + 86, $place.Top + 60)
Check 'a right click opens a menu' (Wait-Until 3 { [Desk]::FindWindow('#32768', $null) -ne [IntPtr]::Zero })
Save-Picture 'menu'
Send-Text '{DOWN}{ENTER}'
Check 'which removes the widget' (Wait-Until 3 { (Get-Widget 'Battery') -eq [IntPtr]::Zero })
Check 'for good' ((Get-Settings) -match '(?s)battery\]\s*is_on = false') (Get-Settings)
Check 'the others stay' ((Get-Shown).Count -eq 4) (Get-Shown)
Check 'and the keyboard goes back' (Wait-Until 2 { [Desk]::GetForegroundWindow() -eq $front }) ([Desk]::InFront())

Write-Host '--- the settings'
$place = [Desk]::Place((Get-Widget 'Calendar'))
[Desk]::RightClick($place.Left + 60, $place.Top + 60)
Start-Sleep -Milliseconds 400
Send-Text '{DOWN}{DOWN}{ENTER}'
Check 'the menu opens the settings' (Wait-Until 5 { [Desk]::Find($ui.Id, 'WinFinite settings') -ne [IntPtr]::Zero })
Start-Sleep 1
$settings = [Desk]::Find($ui.Id, 'WinFinite settings')
Check 'which have the keyboard' ([Desk]::GetForegroundWindow() -eq $settings) ([Desk]::InFront())
$place = [Desk]::Place($settings)
[Desk]::Click($place.Left + 208, $place.Top + 69)
Start-Sleep -Milliseconds 400
Save-Picture 'settings'
$row = 316, 324, 332, 340, 348 | Where-Object {
    if ((Get-Widget 'Battery') -eq [IntPtr]::Zero) {
        [Desk]::Click($place.Left + 48, $place.Top + 31 + $_)
        Wait-Until 1 { (Get-Widget 'Battery') -ne [IntPtr]::Zero }
    }
} | Select-Object -First 1
Check 'the battery comes back' ($row -and (Get-Settings) -match '(?s)battery\]\s*is_on = true') (Get-Settings)
Check 'behind the settings' ([Desk]::IsBehind((Get-Widget 'Battery'), $settings))
[Desk]::Click($place.Left + 48, $place.Top + 31 + $row - 226)
Check 'the island joins them' (Wait-Until 3 { (Get-Settings) -match 'island = true' }) (Get-Settings)
[Desk]::Click($place.Right - 60, $place.Top + 200)
Send-Text '%{F4}'
Start-Sleep 1
$island = [Desk]::Find($ui.Id, 'WinFinite')
Check 'and shows on the desktop' (Wait-Until 3 { [Desk]::IsWindowVisible($island) }) ([Desk]::InFront())
Check 'with all widgets' (Wait-Seen 5) (Get-Seen)
Save-Picture 'island and widgets'
Measure-Work 'the island with five widgets' 2
Measure-Turns $ui $middle ($screen.Top + 26)

Write-Host '--- after a restart'
$before = $Kinds | ForEach-Object { $p = [Desk]::Place((Get-Widget $_)); "$($p.Left),$($p.Top)" }
Stop-Process $ui
$ui.WaitForExit()
Start-WinFinite
Check 'all are back' (Wait-Until 20 { (Get-Shown).Count -eq 5 }) (Get-Shown)
Start-Sleep 1
$after = $Kinds | ForEach-Object { $p = [Desk]::Place((Get-Widget $_)); "$($p.Left),$($p.Top)" }
Check 'where they were' ("$before" -eq "$after") "$before / $after"
Check 'is still running' (-not $ui.HasExited)
Stop-Process $ui
if ($script:Failed) { throw "$($script:Failed) checks failed" }
