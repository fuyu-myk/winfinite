# Temporary: what Windows' own settings show and do.
param([string] $Pictures = 'pictures')
$ErrorActionPreference = 'Continue'
$PSNativeCommandUseErrorActionPreference = $false
if ($env:GITHUB_ACTIONS -ne 'true') { throw 'Only on disposable virtual machines.' }
. "$PSScriptRoot\desk.ps1"
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
New-Item -ItemType Directory $Pictures -Force | Out-Null
$Program = "$env:ProgramFiles\WinFinite"
$Store = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\userNotificationListener'
$A = [Windows.Automation.AutomationElement]
function Get-Page {
    Get-Process SystemSettings -ErrorAction Ignore | Stop-Process -Force
    Start-Sleep 1
    Start-Process ms-settings:privacy-notifications
    Start-Sleep 8
    $window = $A::RootElement.FindAll('Children', [Windows.Automation.Condition]::TrueCondition) | Where-Object { $_.Current.Name -match 'Settings' } | Select-Object -First 1
    if (-not $window) { Write-Host 'no window'; return @() }
    $window.FindAll('Descendants', [Windows.Automation.Condition]::TrueCondition)
}
function Get-Toggle($Element) {
    $pattern = $null
    if ($Element.TryGetCurrentPattern([Windows.Automation.TogglePattern]::Pattern, [ref] $pattern)) { $pattern }
}
function Show-Page($Name) {
    Write-Host "--- page: $Name"
    foreach ($element in Get-Page) {
        $toggle = Get-Toggle $element
        $kind = $element.Current.ControlType.ProgrammaticName -replace 'ControlType.'
        if ($toggle -or $kind -in 'Text', 'Group', 'Hyperlink') {
            $text = "$kind '$($element.Current.Name)' $(if ($toggle) { $toggle.Current.ToggleState; if (-not $element.Current.IsEnabled) { 'disabled' } })"
            if ($text -ne $last) { Write-Host "  $text" }
            $last = $text
        }
    }
    Save-Picture $Name
}
function Switch-Page($Pattern) {
    foreach ($element in Get-Page) {
        $toggle = Get-Toggle $element
        if ($toggle -and $element.Current.Name -match $Pattern) {
            $toggle.Toggle()
            Start-Sleep 2
            Write-Host "=== switched '$($element.Current.Name)' to $($toggle.Current.ToggleState)"
            return
        }
    }
    Write-Host "=== nothing to switch for $Pattern"
}
function Read-Once($File = "$Program\winfinite-ui.exe") {
    Remove-Item C:\notices\once.txt -ErrorAction Ignore
    $process = Start-Process $File -ArgumentList 'C:\notices\once.txt' -PassThru
    Start-Sleep 3
    $process | Stop-Process -Force -ErrorAction Ignore
    Write-Host "reader: $((Get-Content C:\notices\once.txt -ErrorAction Ignore) -join ' | ')"
}
function Show-Store {
    foreach ($key in @(Get-Item $Store -ErrorAction Ignore) + @(Get-ChildItem $Store -Recurse -ErrorAction Ignore)) {
        Write-Host "  store $($key.PSChildName) = $($key.GetValue('Value'))"
    }
}
New-Item -ItemType Directory $Program, C:\notices -Force | Out-Null
$kit = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin" -Directory | Where-Object { Test-Path "$_\x64\mt.exe" } | Select-Object -Last 1
Copy-Item target\release\examples\notices.exe "$Program\winfinite-ui.exe" -Force
& "$kit\x64\mt.exe" -nologo -manifest crates\winfinite-ui\winfinite-ui.manifest "-outputresource:$Program\winfinite-ui.exe;1"
if ((Get-CimInstance Win32_OperatingSystem).ProductType -ne 1) { New-Item $Store -Force | Out-Null; Set-ItemProperty $Store -Name Value -Value 'Allow' }

Write-Host '##### without the package'
Read-Once
Show-Page 'without'
Show-Store
Switch-Page '^Notification access|on this device|for this device'
Read-Once
Show-Page 'device off'
Show-Store
Switch-Page '^Notification access|on this device|for this device'
Switch-Page '^Let apps'
Read-Once
Show-Page 'apps off'
Show-Store
Switch-Page '^Let apps'
Read-Once
Show-Store

Write-Host '##### with the package'
& "$PSScriptRoot\..\..\installer\package.ps1" -Version 0.0.1 -Out target\old | Out-Null
$people = [Security.Cryptography.X509Certificates.X509Store]::new('TrustedPeople', 'LocalMachine')
$people.Open('ReadWrite,OpenExistingOnly')
$people.Add([Security.Cryptography.X509Certificates.X509Certificate2]::new((Resolve-Path target\old\WinFinite.cer).Path))
$people.Close()
powershell -NoProfile -Command "Add-AppxPackage '$((Resolve-Path target\old\WinFinite.msix).Path)' -ExternalLocation '$Program'"
Read-Once
Show-Page 'with'
Show-Store
Switch-Page 'WinFinite'
Read-Once
Show-Store
Switch-Page '^Let apps'
Read-Once
Show-Page 'with, apps off'
Show-Store
