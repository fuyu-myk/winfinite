# Temporary: finds out what Windows allows.
param([string] $Pictures = 'pictures')
$ErrorActionPreference = 'Continue'
$PSNativeCommandUseErrorActionPreference = $false
if ($env:GITHUB_ACTIONS -ne 'true') {
    throw 'This script changes the machine. Run it only on disposable virtual machines.'
}
. "$PSScriptRoot\desk.ps1"
New-Item -ItemType Directory $Pictures -Force | Out-Null
$Program = "$env:ProgramFiles\WinFinite"
$Store = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\userNotificationListener'
function Run($Name, $Arguments, $Wait = 40) {
    Write-Host "--- $Name $Arguments"
    $log = "$env:RUNNER_TEMP\out.txt"
    $process = Start-Process "$Program\$Name" -ArgumentList $Arguments -PassThru -RedirectStandardOutput $log -RedirectStandardError "$log.err" -WindowStyle Normal
    Start-Sleep 5
    Save-Picture "$($script:Turn++) $Name"
    if (-not $process.WaitForExit($Wait * 1000)) { Write-Host 'TIMED OUT'; $process.Kill() }
    Get-Content $log, "$log.err" | Write-Host
}
$script:Turn = 0
function Show-Consent {
    Write-Host '--- consent'
    foreach ($root in $Store, ($Store -replace 'HKCU', 'HKLM')) {
        Get-Item $root -ErrorAction Ignore | Out-String | Write-Host
        Get-ChildItem $root -Recurse -ErrorAction Ignore | Out-String | Write-Host
    }
}
Write-Host (Get-CimInstance Win32_OperatingSystem | Format-List Caption, BuildNumber | Out-String)
$unlock = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\AppModelUnlock'
Get-Item $unlock | Out-String | Write-Host
Get-Item HKLM:\SOFTWARE\Policies\Microsoft\Windows\Appx -ErrorAction Ignore | Out-String | Write-Host
Remove-ItemProperty $unlock AllowDevelopmentWithoutDevLicense
Get-Item $unlock | Out-String | Write-Host
Get-ItemProperty HKCU:\Software\Microsoft\Windows\CurrentVersion\PushNotifications -ErrorAction Ignore | Out-String | Write-Host

$kit = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin" -Directory | Where-Object { Test-Path "$_\x64\mt.exe" } | Select-Object -Last 1
Write-Host "kit $kit"
New-Item -ItemType Directory $Program -Force | Out-Null
Copy-Item target\release\examples\notices.exe "$Program\winfinite-ui.exe"
& "$kit\x64\mt.exe" -nologo -manifest crates\winfinite-ui\winfinite-ui.manifest "-outputresource:$Program\winfinite-ui.exe;1"
Copy-Item "$Program\winfinite-ui.exe" "$Program\other.exe"
Copy-Item "$Program\winfinite-ui.exe" "$env:RUNNER_TEMP\outside.exe"
function Toast($Title, $Text, $Tag) {
    $script = @"
[Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime] | Out-Null
[Windows.Data.Xml.Dom.XmlDocument, Windows.Data.Xml.Dom.XmlDocument, ContentType = WindowsRuntime] | Out-Null
`$xml = New-Object Windows.Data.Xml.Dom.XmlDocument
`$xml.LoadXml('<toast><visual><binding template="ToastGeneric"><text>$Title</text><text>$Text</text></binding></visual></toast>')
`$toast = New-Object Windows.UI.Notifications.ToastNotification `$xml
`$toast.Tag = '$Tag'
`$notifier = [Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier('{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\WindowsPowerShell\v1.0\powershell.exe')
"setting `$(`$notifier.Setting)"
`$notifier.Show(`$toast)
Start-Sleep 1
[Windows.UI.Notifications.ToastNotificationManager]::History.GetHistory('{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\WindowsPowerShell\v1.0\powershell.exe') | ForEach-Object { "held `$(`$_.Tag)" }
"@
    powershell -NoProfile -EncodedCommand ([Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($script))) 2>&1 | Out-String | Write-Host
}
Toast 'Anna' 'Lunch?' 'one'
Save-Picture 'toast'


function Set-Consent($Value) {
    Set-ItemProperty $Store -Name Value -Value $Value
    Start-Sleep 1
    Write-Host "=== general $Value"
}
# As an ordinary program, without administrator rights.
function Run-Limited($Arguments) {
    Write-Host "--- limited $Arguments"
    $log = "$env:PUBLIC\limited.txt"
    Remove-Item $log -ErrorAction Ignore
    "@`"$Program\winfinite-ui.exe`" $Arguments > $log 2>&1`r`n@echo done >> $log" | Set-Content "$env:PUBLIC\limited.cmd" -Encoding ascii
    runas /trustlevel:0x20000 "cmd /c $env:PUBLIC\limited.cmd" | Write-Host
    Wait-Until 40 { (Get-Content $log -ErrorAction Ignore) -contains 'done ' } | Out-Null
    Get-Content $log | Write-Host
}
Write-Host "UAC $((Get-ItemProperty HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System).EnableLUA)"
Show-Consent
Write-Host '##### no package'
Run-Limited 'mta read'
Show-Consent
foreach ($value in 'Deny', 'Prompt', 'Allow') {
    Set-Consent $value
    Run-Limited 'mta read'
}
Run-Limited 'mta ask'
New-Item "$Store\NonPackaged" -Force | Out-Null
foreach ($value in 'Deny', 'Allow') {
    Set-ItemProperty "$Store\NonPackaged" -Name Value -Value $value
    Write-Host "=== desktop programs $value"
    Run-Limited 'mta read'
}
Remove-Item "$Store\NonPackaged"
Set-Consent 'Allow'
Write-Host '##### package'

& "$PSScriptRoot\..\..\installer\package.ps1" -Version 0.0.1 -Out target\old
& "$PSScriptRoot\..\..\installer\package.ps1" -Version 0.0.2 -Out target\new
& "$PSScriptRoot\..\..\installer\package.ps1" -Version 0.0.2 -Out target\again
& "$PSScriptRoot\..\..\installer\package.ps1" -Version 0.0.3 -Out target\short -Until (Get-Date).AddMinutes(4)
$ends = (Get-Date).AddMinutes(4)
certutil -dump target\new\WinFinite.cer | Write-Host

function Trust($File) {
    $people = [Security.Cryptography.X509Certificates.X509Store]::new('TrustedPeople', 'LocalMachine')
    $people.Open('ReadWrite,OpenExistingOnly')
    $people.Add([Security.Cryptography.X509Certificates.X509Certificate2]::new((Resolve-Path $File).Path))
    $people.Close()
}
function Add($Folder, $More = '') {
    Write-Host "--- add $Folder $More"
    $path = (Resolve-Path "$Folder\WinFinite.msix").Path
    $watch = [Diagnostics.Stopwatch]::StartNew()
    powershell -NoProfile -NonInteractive -ExecutionPolicy Bypass -Command "`$ErrorActionPreference = 'Stop'; `$env:PSModulePath = 'C:\Windows\System32\WindowsPowerShell\v1.0\Modules'; `$ProgressPreference = 'SilentlyContinue'; Add-AppxPackage '$path' -ExternalLocation '$Program' $More" 2>&1 | Out-String | Write-Host
    Write-Host "code $LASTEXITCODE after $($watch.Elapsed.TotalSeconds)"
    powershell -NoProfile -Command "Get-AppxPackage WinFinite | Format-List *" | Out-String | Write-Host
}
Add target\old
Trust target\old\WinFinite.cer
Add target\old
Show-Consent
foreach ($name in 'winfinite-ui.exe', 'other.exe') { Run $name 'nothing' }
Copy-Item "$env:RUNNER_TEMP\outside.exe" "$Program\..\outside.exe"
Run '..\outside.exe' 'nothing'

Write-Host '--- folders and children'
$ui = Start-Process "$Program\winfinite-ui.exe" -ArgumentList 'write' -PassThru -RedirectStandardOutput "$env:RUNNER_TEMP\write.txt"
Start-Sleep 5
Add-Type @'
using System; using System.Text; using System.Runtime.InteropServices;
public static class Who {
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode)] static extern int GetPackageFullName(IntPtr process, ref int size, StringBuilder name);
    public static string Of(IntPtr process) { int size = 300; var name = new StringBuilder(size); int code = GetPackageFullName(process, ref size, name); return code == 0 ? name.ToString() : "none (" + code + ")"; }
}
'@
Get-Process charmap, cmd, winfinite-ui, conhost, OpenConsole -ErrorAction Ignore | ForEach-Object { Write-Host "$($_.Name): $([Who]::Of($_.Handle))" }
Save-Picture 'children'
$ui.WaitForExit(20000) | Out-Null
Get-Content "$env:RUNNER_TEMP\write.txt" | Write-Host
Write-Host "in the usual folder: $(Test-Path $env:LOCALAPPDATA\WinFinite\probe.txt)"
Get-ItemProperty HKCU:\Software\Microsoft\Windows\CurrentVersion\Run | Out-String | Write-Host
Get-ChildItem "$env:LOCALAPPDATA\Packages" -Filter 'WinFinite*' | Get-ChildItem -Recurse | Out-String | Write-Host

Run 'winfinite-ui.exe' 'mta ask read'
Show-Consent
Run 'winfinite-ui.exe' 'sta ask read'
Run 'winfinite-ui.exe' 'window ask read'
Show-Consent
$family = powershell -NoProfile -Command "(Get-AppxPackage WinFinite).PackageFamilyName"
foreach ($value in 'Deny', 'Prompt', 'Allow') {
    New-Item "$Store\$family" -Force | Out-Null
    Set-ItemProperty "$Store\$family" -Name Value -Value $value
    Write-Host "=== $value"
    Run 'winfinite-ui.exe' 'mta read'
    if ($value -eq 'Prompt') { Run 'winfinite-ui.exe' 'window ask read' }
}
Add target\new
Trust target\new\WinFinite.cer
Add target\new
Show-Consent
Trust target\again\WinFinite.cer
Add target\again
Add target\again '-ForceUpdateFromAnyVersion'
Show-Consent
Trust target\short\WinFinite.cer
Add target\short
Write-Host "expires in $(($ends - (Get-Date)).TotalSeconds)"
powershell -NoProfile -Command "Get-AppxPackage WinFinite | Remove-AppxPackage"
Show-Consent
while ((Get-Date) -lt $ends.AddSeconds(20)) { Start-Sleep 5 }
Add target\short
