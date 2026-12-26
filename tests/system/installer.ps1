# Installs, upgrades and removes WinFinite, and compares the machine before and after.
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
if ($env:GITHUB_ACTIONS -ne 'true') {
    throw 'This script changes the machine. Run it only on disposable virtual machines.'
}
$Setup = (Get-Item installer\*-setup.exe).FullName
$Program = "$env:ProgramFiles\WinFinite"
$Data = "$env:ProgramData\WinFinite"
$Settings = "$env:LOCALAPPDATA\WinFinite"
$Shortcut = "$env:ProgramData\Microsoft\Windows\Start Menu\Programs\WinFinite.lnk"
$Run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$script:Failed = 0

function Check($Name, $Ok, $Detail = '') {
    if ($Ok) { Write-Host "ok    $Name" } else { Write-Host "FAIL  $Name  $Detail"; $script:Failed++ }
}

function Start-And-Wait($File, $Arguments) {
    $process = Start-Process $File -ArgumentList $Arguments -PassThru
    if (-not $process.WaitForExit(180000)) { $process.Kill(); return 'timed out' }
    # The uninstaller continues in a copy of itself.
    while (Get-Process _iu*, *.tmp -ErrorAction Ignore) { Start-Sleep -Milliseconds 200 }
    $process.ExitCode
}

function Install {
    $code = Start-And-Wait $Setup '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', "/LOG=$env:RUNNER_TEMP\setup.log"
    if ($code -ne 0) { Get-Content "$env:RUNNER_TEMP\setup.log" -Tail 40 | Write-Host }
    $code
}

function Search($Text) { & "$Program\winfinite.exe" query --wait 120 $Text 2>&1 | Out-String }

Write-Host '--- install'
Check 'installs' ((Install) -eq 0)
foreach ($file in 'winfinite-ui.exe', 'winfinite-service.exe', 'winfinite.exe', 'LICENSE.txt', 'THIRD-PARTY.html') {
    Check "has $file" (Test-Path "$Program\$file")
}
Check 'has a Start menu entry' (Test-Path $Shortcut)
Check 'has a service that starts on demand' ((Get-Service WinFiniteIndex).StartType -eq 'Manual')
$version = (Get-Item "$Program\winfinite-ui.exe").VersionInfo
Check 'names itself' ($version.ProductName -eq 'WinFinite') $version.ProductName
Check 'is not started without being asked' ($null -eq (Get-Process winfinite-ui -ErrorAction Ignore))
'x' | Set-Content C:\wfinstalled.txt
Check 'finds files' ((Search 'wfinstalled') -match 'wfinstalled')

Write-Host '--- upgrade while everything runs'
$ui = Start-Process "$Program\winfinite-ui.exe" -ArgumentList '--background' -PassThru
Start-Sleep 5
Check 'the launcher runs' (-not $ui.HasExited)
Search 'wfinstalled' | Out-Null
Check 'the service runs' ((Get-Service WinFiniteIndex).Status -eq 'Running')
$wanted = (Get-FileHash "$Program\winfinite.exe").Hash
Copy-Item C:\Windows\System32\where.exe "$Program\winfinite-old.exe"
Move-Item "$Program\winfinite-old.exe" "$Program\LICENSE.txt" -Force
& "$Program\winfinite.exe" service configure --idle-minutes 7 | Out-Null
Search 'wfinstalled' | Out-Null
Check 'upgrades' ((Install) -eq 0)
Check 'closed the launcher first' $ui.HasExited
Check 'replaced the files' ((Get-Content "$Program\LICENSE.txt" -Raw) -match 'Apache License')
Check 'kept the programs intact' ((Get-FileHash "$Program\winfinite.exe").Hash -eq $wanted)
Check 'kept the service settings' ((& "$Program\winfinite.exe" service settings | Out-String) -match '7 minutes')
Check 'still finds files' ((Search 'wfinstalled') -match 'wfinstalled')

Write-Host '--- personal data'
$ui = Start-Process "$Program\winfinite-ui.exe" -ArgumentList '--background' -PassThru
Start-Sleep 5
Check 'has settings' (Test-Path "$Settings\settings.toml")
$quit = Start-Process "$Program\winfinite-ui.exe" -ArgumentList '--quit' -PassThru -Wait
Check 'quits when asked' ($quit.ExitCode -eq 0 -and $ui.HasExited)
if (-not (Test-Path $Run)) { New-Item $Run | Out-Null }
New-ItemProperty $Run -Name WinFinite -Value "`"$Program\winfinite-ui.exe`" --background" -Force | Out-Null

Write-Host '--- uninstall'
$ui = Start-Process "$Program\winfinite-ui.exe" -ArgumentList '--background' -PassThru
Start-Sleep 5
$copy = "$env:RUNNER_TEMP\winfinite-ui.exe"
Copy-Item "$Program\winfinite-ui.exe" $copy
Check 'uninstalls' ((Start-And-Wait "$Program\unins000.exe" '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART') -eq 0)
Check 'closed the launcher' $ui.HasExited
Check 'removed the programs' (-not (Test-Path $Program)) (Get-ChildItem $Program -ErrorAction Ignore)
Check 'removed the service' ($null -eq (Get-Service WinFiniteIndex -ErrorAction Ignore))
Check 'removed the index' (-not (Test-Path $Data))
Check 'removed the Start menu entry' (-not (Test-Path $Shortcut))
Check 'removed the startup entry' ($null -eq (Get-ItemProperty $Run -Name WinFinite -ErrorAction Ignore))
Check 'left no process' ($null -eq (Get-Process winfinite* -ErrorAction Ignore))
Check 'kept personal settings, because nobody agreed to remove them' (Test-Path "$Settings\settings.toml")
$clean = Start-Process $copy -ArgumentList '--clean-up' -PassThru -Wait
Check 'removes them when asked' ($clean.ExitCode -eq 0 -and -not (Test-Path $Settings))

if ($script:Failed) { throw "$($script:Failed) checks failed" }
