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
    if (-not (Test-Path $Store)) { New-Item $Store -Force | Out-Null }
    Set-ItemProperty $Store -Name Value -Value $Value
    Start-Sleep 1
    Write-Host "=== general $Value"
}
Add-Type @'
using System;
using System.ComponentModel;
using System.Runtime.InteropServices;
// Starts programs as if someone without administrator rights did. GitHub's account always has them.
public static class Ordinary {
    [DllImport("kernel32.dll")] static extern IntPtr GetCurrentProcess();
    [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr handle);
    [DllImport("advapi32.dll", SetLastError = true)] static extern bool OpenProcessToken(IntPtr process, uint access, out IntPtr token);
    [DllImport("advapi32.dll", SetLastError = true)] static extern bool CreateRestrictedToken(IntPtr token, uint flags, uint a, IntPtr b, uint c, IntPtr d, uint e, IntPtr f, out IntPtr made);
    [DllImport("advapi32.dll", SetLastError = true, CharSet = CharSet.Unicode)] static extern bool ConvertStringSidToSid(string text, out IntPtr sid);
    [DllImport("advapi32.dll", SetLastError = true)] static extern bool SetTokenInformation(IntPtr token, int kind, ref Label label, int size);
    [DllImport("advapi32.dll", SetLastError = true)] static extern bool SetTokenInformation(IntPtr token, int kind, ref IntPtr value, int size);
    [DllImport("advapi32.dll", SetLastError = true, CharSet = CharSet.Unicode)] static extern bool ConvertStringSecurityDescriptorToSecurityDescriptor(string text, uint revision, out IntPtr descriptor, IntPtr size);
    [DllImport("advapi32.dll", SetLastError = true)] static extern bool GetSecurityDescriptorDacl(IntPtr descriptor, out bool present, out IntPtr list, out bool defaulted);
    [DllImport("kernel32.dll")] static extern uint WaitForSingleObject(IntPtr handle, uint wait);
    [DllImport("kernel32.dll")] static extern bool GetExitCodeProcess(IntPtr process, out uint code);
    [DllImport("advapi32.dll", SetLastError = true, CharSet = CharSet.Unicode)] static extern bool CreateProcessAsUser(IntPtr token, string program, string command, IntPtr a, IntPtr b, bool inherit, uint flags, IntPtr environment, string folder, ref Startup startup, out Started started);
    [StructLayout(LayoutKind.Sequential)] struct Label { public IntPtr Sid; public uint Attributes; }
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)] struct Startup { public int Size; public string A, Desktop, Title; public int X, Y, W, H, CW, CH, Fill, Flags; public short Show, B; public IntPtr C, In, Out, Error; }
    [StructLayout(LayoutKind.Sequential)] struct Started { public IntPtr Process, Thread; public int Id, ThreadId; }
    static void Must(bool ok) { if (!ok) throw new Win32Exception(Marshal.GetLastWin32Error()); }
    public static string Start(string command) {
        IntPtr mine, token, sid, descriptor, list;
        bool present, defaulted;
        Must(OpenProcessToken(GetCurrentProcess(), 0xF01FF, out mine));
        Must(CreateRestrictedToken(mine, 4, 0, IntPtr.Zero, 0, IntPtr.Zero, 0, IntPtr.Zero, out token));
        Must(ConvertStringSidToSid("S-1-16-8192", out sid));
        var label = new Label { Sid = sid, Attributes = 0x20 };
        Must(SetTokenInformation(token, 25, ref label, Marshal.SizeOf(label) + 12));
        var me = System.Security.Principal.WindowsIdentity.GetCurrent().User.Value;
        Must(ConvertStringSidToSid(me, out sid));
        Must(SetTokenInformation(token, 4, ref sid, IntPtr.Size));
        Must(ConvertStringSecurityDescriptorToSecurityDescriptor("D:(A;;GA;;;" + me + ")(A;;GA;;;SY)", 1, out descriptor, IntPtr.Zero));
        Must(GetSecurityDescriptorDacl(descriptor, out present, out list, out defaulted));
        Must(SetTokenInformation(token, 6, ref list, IntPtr.Size));
        var startup = new Startup { Size = Marshal.SizeOf(typeof(Startup)) };
        Started started;
        Must(CreateProcessAsUser(token, null, command, IntPtr.Zero, IntPtr.Zero, false, 0x10, IntPtr.Zero, null, ref startup, out started));
        WaitForSingleObject(started.Process, 1000);
        uint code;
        GetExitCodeProcess(started.Process, out code);
        CloseHandle(started.Process);
        CloseHandle(started.Thread);
        return "process " + started.Id + " code " + code.ToString("x");
    }
}
'@
function Run-Limited($Arguments, $Picture = '') {
    Write-Host "--- limited $Arguments"
    $log = "C:\limited\limited.txt"
    Remove-Item $log -ErrorAction Ignore
    "@`"$Program\winfinite-ui.exe`" $Arguments > $log 2>&1`r`n@echo done>> $log" | Set-Content "C:\limited\limited.cmd" -Encoding ascii
    [Ordinary]::Start("cmd.exe /c C:\limited\limited.cmd") | Write-Host
    if ($Picture) { Start-Sleep 4; Save-Picture $Picture }
    Wait-Until 25 { (Get-Content $log -ErrorAction Ignore) -contains 'done' } | Out-Null
    Get-Content $log | Write-Host
}
New-Item -ItemType Directory C:\limited -Force | Out-Null
icacls C:\limited /grant "${env:USERNAME}:(OI)(CI)F" | Out-Null
Write-Host "UAC $((Get-ItemProperty HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System).EnableLUA)"
Show-Consent
Write-Host '##### no package'
Run-Limited 'mta read'
foreach ($value in 'Deny', 'Prompt', 'Allow') {
    Set-Consent $value
    Run-Limited 'mta read'
}
Show-Consent
Write-Host '##### package'
& "$PSScriptRoot\..\..\installer\package.ps1" -Version 0.0.1 -Out target\old | Out-Null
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
Trust target\old\WinFinite.cer
Add target\old
$family = powershell -NoProfile -Command "(Get-AppxPackage WinFinite).PackageFamilyName"
Write-Host "family $family"
Run-Limited 'mta read'
Show-Consent
Run-Limited 'mta ask read' 'asking without a window'
Show-Consent
foreach ($value in 'Deny', 'Prompt', 'Allow') {
    New-Item "$Store\$family" -Force | Out-Null
    Set-ItemProperty "$Store\$family" -Name Value -Value $value
    Write-Host "=== this program $value"
    Run-Limited 'mta read'
    if ($value -eq 'Prompt') {
        Run-Limited 'mta ask' 'mta asks'
        Show-Consent
        Set-ItemProperty "$Store\$family" -Name Value -Value $value
        Run-Limited 'window ask' 'window asks'
        Show-Consent
    }
}
Set-Consent 'Deny'
Run-Limited 'mta read'
Set-Consent 'Allow'
Get-Service WpnUserService* | Out-String | Write-Host
Write-Host '--- events'
"@`"$Program\winfinite-ui.exe`" mta events read > C:\limited\events.txt 2>&1" | Set-Content "C:\limited\limited.cmd" -Encoding ascii
[Ordinary]::Start("cmd.exe /c C:\limited\limited.cmd") | Out-Null
Start-Sleep 3
Toast 'Ben' 'Running late' 'two'
Start-Sleep 8
Get-Content "C:\limited\events.txt" | Write-Host
Get-Service WpnUserService* | Out-String | Write-Host
Get-WinEvent -FilterHashtable @{ LogName = 'Application'; ProviderName = 'Application Error'; StartTime = (Get-Date).AddMinutes(-10) } -ErrorAction Ignore | Select-Object -First 4 | ForEach-Object { Write-Host $_.Message }
