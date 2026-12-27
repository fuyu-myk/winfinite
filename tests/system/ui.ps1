# Uses the launcher like a person would: presses keys, looks at the screen and measures.
param([string] $Pictures = 'pictures')
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
if ($env:GITHUB_ACTIONS -ne 'true') {
    throw 'This script changes the machine. Run it only on disposable virtual machines.'
}
. "$PSScriptRoot\desk.ps1"

$Program = "$env:ProgramFiles\WinFinite"
$Folder = "$env:LOCALAPPDATA\WinFinite"
New-Item -ItemType Directory $Program, $Folder, $Pictures, C:\wf-files -Force | Out-Null

function Start-Launcher($Theme) {
    "theme = `"$Theme`"`nisland = false" | Set-Content "$Folder\settings.toml"
    $process = Start-Process "$Program\winfinite-ui.exe" -ArgumentList '--background' -PassThru
    $ready = Wait-Until 20 { [Desk]::Find($process.Id, 'WinFinite') -ne [IntPtr]::Zero }
    Check "$Theme starts" $ready
    Start-Sleep 2
    $process
}

function Show-Launcher($Window) { [Desk]::UntilVisible($Window, $true, @($Alt, $Space)) }
function Show-First($Window) {
    # Without a graphics card, the GPU renderer can take seconds to draw for the first time.
    $times = [Desk]::UntilUsable($Window, 60, @($Alt, $Space))
    Write-Host ('first opening after a start: keyboard after {0:N0} ms, painted after {1:N0} ms' -f $times[0], $times[1])
}

function Write-Times($Name, $Times, $Target) {
    $sorted = @($Times | Sort-Object)
    $median = $sorted[[int](($sorted.Count - 1) / 2)]
    $slow = $sorted[[int][Math]::Ceiling($sorted.Count * 0.95) - 1]
    Write-Host ('{0}: median {1:N0} ms, 95 % within {2:N0} ms, target {3} ms' -f $Name, $median, $slow, $Target)
    Check "$Name was always measured" ($sorted[0] -ge 0)
}

Copy-Item target\release\winfinite.exe, target\release\winfinite-service.exe, target\release\winfinite-ui.exe $Program
foreach ($number in 1..30) { "text $number" | Set-Content "C:\wf-files\wfreport $number.txt" }
'only one' | Set-Content 'C:\wf-files\wfsingle.txt'
& "$Program\winfinite.exe" service install
& "$Program\winfinite.exe" query --wait 120 wfsingle

$backdrop = Start-Process pwsh -PassThru -ArgumentList '-File', "$PSScriptRoot\backdrop.ps1"
Start-Sleep 4
Write-Host "session $((Get-Process -Id $PID).SessionId), explorer runs: $($null -ne (Get-Process explorer -ErrorAction Ignore))"
Write-Host "screen: $([Windows.Forms.Screen]::PrimaryScreen.Bounds)"
Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize' -ErrorAction Ignore |
    Select-Object EnableTransparency, AppsUseLightTheme | Format-List

Write-Host '--- behaviour'
$ui = Start-Launcher 'midnight'
$window = [Desk]::Find($ui.Id, 'WinFinite')
Check 'stays hidden in the background' (-not [Desk]::IsWindowVisible($window))
Show-First $window
Start-Sleep 1
Check 'has the keyboard' ([Desk]::GetForegroundWindow() -eq $window)
Save-Picture 'empty'
Check 'the hotkey hides it again' ([Desk]::UntilVisible($window, $false, @($Alt, $Space)) -ge 0)
Show-Launcher $window | Out-Null
Start-Sleep -Milliseconds 300
Check 'escape hides it' ([Desk]::UntilVisible($window, $false, @($Escape)) -ge 0)
$second = Start-Process "$Program\winfinite-ui.exe" -PassThru
Check 'a second copy exits' ($second.WaitForExit(5000))
if ([Desk]::IsWindowVisible($window)) { [Desk]::UntilVisible($window, $false, @($Escape)) | Out-Null }

Show-Launcher $window | Out-Null
Start-Sleep -Milliseconds 300
Send-Text 'wfsingle'
Start-Sleep 1
Save-Picture 'one result'
Set-Clipboard 'nothing'
Send-Text '^c'
Check 'copies the path' (Wait-Until 3 { (Get-Clipboard) -eq 'C:\wf-files\wfsingle.txt' }) (Get-Clipboard)
Show-Launcher $window | Out-Null
Start-Sleep -Milliseconds 300
Send-Text 'wfsingle'
Start-Sleep 1
Send-Text '{ENTER}'
$opened = Wait-Until 10 { (Get-Process | Where-Object MainWindowTitle -match 'wfsingle') }
Check 'opens the file' $opened
Save-Picture 'opened'
Check 'hides after opening' (-not [Desk]::IsWindowVisible($window))
Get-Process | Where-Object MainWindowTitle -match 'wfsingle' | Stop-Process
$history = Get-Content "$Folder\history.toml" -Raw -ErrorAction Ignore
Check 'remembers what was opened' ($history -match 'wfsingle') $history

Write-Host '--- speed'
$shows = foreach ($round in 1..30) {
    , [Desk]::UntilUsable($window, 5, @($Alt, $Space))
    Start-Sleep -Milliseconds 250
    [Desk]::UntilVisible($window, $false, @($Escape)) | Out-Null
    Start-Sleep -Milliseconds 100
}
Write-Times 'hotkey to keyboard' ($shows | ForEach-Object { $_[0] }) 100
Write-Times 'hotkey to painted' ($shows | ForEach-Object { $_[1] }) 100

# Only the index knows this name, so its result shows when an answer has made the whole way.
Set-Clipboard 'wfsingle'
Show-Launcher $window | Out-Null
Start-Sleep -Milliseconds 300
Send-Text '^v'
Start-Sleep 1
$tall = [Desk]::Height($window)
$paste = @($Control, [byte][char]'V')
$results = foreach ($round in 0..20) {
    [Desk]::Press(@($Escape))
    Start-Sleep -Milliseconds 100
    [Desk]::UntilVisible($window, $false, @($Escape)) | Out-Null
    Start-Sleep -Milliseconds 100
    Show-Launcher $window | Out-Null
    Start-Sleep -Milliseconds 250
    [Desk]::UntilPainted($window, $tall - 6, $paste)
}
# Without a graphics card, every look at the screen takes 15 to 30 ms, which is part of this.
Write-Times 'key to file results on the screen' $results 50
[Desk]::Press(@($Escape))
Start-Sleep -Milliseconds 100
[Desk]::UntilVisible($window, $false, @($Escape)) | Out-Null

Write-Host '--- hidden'
Start-Sleep 5
$ui.Refresh()
Write-Host ('private memory: {0:N0} MB, working set {1:N0} MB, target 60 MB' -f ($ui.PrivateMemorySize64 / 1MB), ($ui.WorkingSet64 / 1MB))
$before = $ui.TotalProcessorTime
Start-Sleep 15
$ui.Refresh()
$used = ($ui.TotalProcessorTime - $before).TotalMilliseconds
Write-Host ('processor time while hidden for 15 s: {0:N0} ms' -f $used)
Check 'does nothing while hidden' ($used -lt 150)
Check 'is still running' (-not $ui.HasExited)

Write-Host '--- settings'
Show-Launcher $window | Out-Null
Start-Sleep -Milliseconds 300
Send-Text '^,'
$settings = Wait-Until 5 { [Desk]::Find($ui.Id, 'WinFinite settings') -ne [IntPtr]::Zero }
Check 'opens the settings' $settings
Start-Sleep 2
Save-Picture 'settings'
Send-Text '%{F4}'
Check 'closing the settings keeps the launcher' (Wait-Until 5 { [Desk]::Find($ui.Id, 'WinFinite settings') -eq [IntPtr]::Zero })
Check 'and the hotkey still works' ((Show-Launcher $window) -ge 0)
Stop-Process $ui

Write-Host '--- a hotkey that is taken'
Check 'this script takes the hotkey' ([Desk]::TakeHotkey())
$ui = Start-Launcher 'midnight'
$window = [Desk]::Find($ui.Id, 'WinFinite')
Check 'the settings open' (Wait-Until 10 { [Desk]::Find($ui.Id, 'WinFinite settings') -ne [IntPtr]::Zero })
Save-Picture 'taken hotkey'
Check 'the hotkey is given up' ([Desk]::FreeHotkey())
# Puts another window in front.
[Desk]::Click(5, 5)
Start-Sleep 1
Check 'the launcher uses it now' ((Show-Launcher $window) -ge 0)
Stop-Process $ui
$ui.WaitForExit()

Write-Host '--- pictures'
foreach ($theme in 'midnight', 'daylight', 'slate', 'paper', 'terminal') {
    $ui = Start-Launcher $theme
    $window = [Desk]::Find($ui.Id, 'WinFinite')
    if ($theme -in 'slate', 'paper', 'terminal') { Write-Host 'waited 8 s more'; Start-Sleep 8 }
    Show-First $window
    Start-Sleep -Milliseconds 300
    Send-Text 'wfreport'
    Start-Sleep 2
    Save-Picture "theme $theme"
    Stop-Process $ui
    $ui.WaitForExit()
}

Stop-Process $backdrop
& "$Program\winfinite.exe" service uninstall
if ($script:Failed) { throw "$($script:Failed) checks failed" }
