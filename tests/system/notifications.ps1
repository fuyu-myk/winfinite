# Sends notifications like other programs do, and checks what a program without any special rights
# can read, remove and clear.
param([string] $Pictures = 'pictures')
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
if ($env:GITHUB_ACTIONS -ne 'true') {
    throw 'This script changes the machine. Run it only on disposable virtual machines.'
}
. "$PSScriptRoot\desk.ps1"
Add-Type @'
using System;
using System.ComponentModel;
using System.Runtime.InteropServices;
// Starts programs without administrator rights, which GitHub's account always has.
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
    [DllImport("advapi32.dll", SetLastError = true, CharSet = CharSet.Unicode)] static extern bool CreateProcessAsUser(IntPtr token, string program, string command, IntPtr a, IntPtr b, bool inherit, uint flags, IntPtr environment, string folder, ref Startup startup, out Started started);
    [StructLayout(LayoutKind.Sequential)] struct Label { public IntPtr Sid; public uint Attributes; }
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)] struct Startup { public int Size; public string A, Desktop, Title; public int X, Y, W, H, CW, CH, Fill, Flags; public short Show, B; public IntPtr C, In, Out, Error; }
    [StructLayout(LayoutKind.Sequential)] struct Started { public IntPtr Process, Thread; public int Id, ThreadId; }
    static void Must(bool ok) { if (!ok) throw new Win32Exception(Marshal.GetLastWin32Error()); }
    public static int Start(string command) {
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
        Must(CreateProcessAsUser(token, null, command, IntPtr.Zero, IntPtr.Zero, false, 0x08000000, IntPtr.Zero, null, ref startup, out started));
        CloseHandle(started.Process);
        CloseHandle(started.Thread);
        return started.Id;
    }
}
'@

$Folder = 'C:\notices'
$Seen = "$Folder\seen.txt"
$Reader = "$Folder\notices.exe"
$Consent = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\userNotificationListener'
$Apps = 'HKCU:\Software\Classes\AppUserModelId'
$PowerShell = '{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\WindowsPowerShell\v1.0\powershell.exe'
$isServer = (Get-CimInstance Win32_OperatingSystem).ProductType -ne 1
New-Item -ItemType Directory $Folder, $Pictures -Force | Out-Null
icacls $Folder /grant "${env:USERNAME}:(OI)(CI)F" | Out-Null
Copy-Item target\release\examples\notices.exe $Reader
# GitHub's machines are set up for developers, and other PCs aren't.
Remove-ItemProperty HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\AppModelUnlock AllowDevelopmentWithoutDevLicense -ErrorAction Ignore

# Only Windows' own PowerShell can use these parts of Windows.
function Use-Toasts($Script) {
    $start = '[Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime] | Out-Null; [Windows.Data.Xml.Dom.XmlDocument, Windows.Data.Xml.Dom.XmlDocument, ContentType = WindowsRuntime] | Out-Null; '
    $code = [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes("`$ProgressPreference = 'SilentlyContinue'; $start $Script"))
    powershell -NoProfile -NonInteractive -OutputFormat Text -EncodedCommand $code
}
function Send-Toast($App, $Lines, $Count = 1) {
    $texts = -join ($Lines | ForEach-Object { "<text>$([Security.SecurityElement]::Escape($_))</text>" })
    $xml = "<toast><visual><binding template=`"ToastGeneric`">$texts</binding></visual></toast>" -replace "'", "''"
    Use-Toasts "`$xml = New-Object Windows.Data.Xml.Dom.XmlDocument; `$xml.LoadXml('$xml'); `$to = [Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier('$App'); foreach (`$turn in 1..$Count) { `$to.Show((New-Object Windows.UI.Notifications.ToastNotification `$xml)) }; Start-Sleep -Milliseconds 500"
}
# How many Windows itself still holds.
function Get-Held($App) { [int](Use-Toasts "@([Windows.UI.Notifications.ToastNotificationManager]::History.GetHistory('$App')).Count") }
function Start-Reader { [Ordinary]::Start((@("`"$Reader`"") + $args) -join ' ') }
function Get-Access { (Get-Content $Seen -TotalCount 1 -ErrorAction Ignore) }
function Get-Seen {
    @(Get-Content $Seen -Encoding utf8 -ErrorAction Ignore | Select-Object -Skip 1 | ForEach-Object {
        $id, $app, $appId, $title, $text, $age = $_ -split "`t"
        [pscustomobject] @{ Id = $id; App = $app; AppId = $appId; Title = $title; Text = $text; Age = [int] $age }
    })
}
function Get-From($App) { @(Get-Seen | Where-Object AppId -eq $App) }
function Set-Consent($Value) {
    if (-not (Test-Path $Consent)) { New-Item $Consent -Force | Out-Null }
    Set-ItemProperty $Consent -Name Value -Value $Value
}

Write-Host '--- access'
if ($isServer) { Set-Consent 'Deny' }
$id = Start-Reader $Seen
$reader = Get-Process -Id $id
$null = $reader.Handle
Check 'the reader starts' (Wait-Until 10 { Test-Path $Seen })
if ($isServer) {
    Check 'reading is denied when Windows is told so' ((Get-Access) -eq 'Denied') (Get-Access)
    Set-Consent 'Allow'
}
Check 'and allowed when Windows is told so' (Wait-Until 6 { (Get-Access) -eq 'Allowed' }) (Get-Access)

Write-Host '--- reading'
foreach ($app in 'Alpha', 'Beta', 'Gamma') {
    New-Item "$Apps\Test.$app" -Force | Out-Null
    Set-ItemProperty "$Apps\Test.$app" -Name DisplayName -Value "$app Mail"
}
Send-Toast 'Test.Alpha' 'Anna', 'Lunch?', 'At 1'
Check 'a notification arrives' (Wait-Until 6 { (Get-From 'Test.Alpha').Count -eq 1 }) (Get-Content $Seen)
$first = Get-From 'Test.Alpha'
Check 'with its title' ($first.Title -eq 'Anna') $first
Check 'and its text' ($first.Text -eq 'Lunch? At 1') $first
Check 'the name of the program' ($first.App -eq 'Alpha Mail') $first
Check 'and the time' ($first.Age -ge 0 -and $first.Age -le 6) $first
Send-Toast 'Test.Beta' "Bank$([char]0x202e)gpj.exe", ('long ' * 400)
Check 'the newest comes first' (Wait-Until 6 { (Get-Seen)[0].AppId -eq 'Test.Beta' }) (Get-Content $Seen)
$second = Get-From 'Test.Beta'
Check 'a text cannot change its direction' ($second.Title -eq 'Bankgpj.exe') $second.Title
Check 'and is not longer than 500 letters' ($second.Text.Length -eq 500) $second.Text.Length
Send-Toast $PowerShell 'Done', 'Copied 3 files'
Check 'desktop programs are read too' (Wait-Until 6 { (Get-From $PowerShell).Count -eq 1 }) (Get-Content $Seen)

Write-Host '--- removing'
Start-Reader "$Folder\other.txt" remove $first.Id | Out-Null
Check 'one can be removed' (Wait-Until 8 { (Get-From 'Test.Alpha').Count -eq 0 }) (Get-Content $Seen)
Check 'in Windows too' ((Get-Held 'Test.Alpha') -eq 0)
Check 'and the others stay' ((Get-Held 'Test.Beta') -eq 1 -and (Get-From 'Test.Beta').Count -eq 1)
Start-Reader "$Folder\other.txt" clear | Out-Null
Check 'all can be cleared' (Wait-Until 8 { (Get-Seen).Count -eq 0 }) (Get-Content $Seen)
Check 'in Windows too' ((Get-Held 'Test.Beta') -eq 0 -and (Get-Held $PowerShell) -eq 0)

Write-Host '--- opening'
$before = @(Get-Process powershell -ErrorAction Ignore).Id
Start-Reader "$Folder\other.txt" open "`"$PowerShell`"" | Out-Null
Check 'the program behind a notification opens' (Wait-Until 10 { @(Get-Process powershell -ErrorAction Ignore | Where-Object Id -notin $before).Count -gt 0 })
Get-Process powershell -ErrorAction Ignore | Where-Object Id -notin $before | Stop-Process -Force

Write-Host '--- processor time'
$service = Get-Process -Id (Get-CimInstance Win32_Service -Filter "Name LIKE 'WpnUserService[_]%'").ProcessId
$serviceId = $service.Id
function Measure-Look($Name, $Limit) {
    $seconds = 20
    $ours, $theirs = [Desk]::Work($reader.Handle), [Desk]::Work($service.Handle)
    Start-Sleep $seconds
    $ours = [Desk]::Work($reader.Handle) - $ours
    $theirs = [Desk]::Work($service.Handle) - $theirs
    $looks = $seconds / 2
    Write-Host ('{0}: {1:N1} ms for each look, and {2:N1} ms in Windows'' service. Together {3:N2} % of one processor' -f $Name, ($ours / $looks), ($theirs / $looks), (($ours + $theirs) / $seconds / 10))
    Check "$Name costs less than $Limit % of one processor" (($ours + $theirs) / $seconds / 10 -lt $Limit)
}
Measure-Look 'without notifications' 1
foreach ($app in 'Alpha', 'Beta', 'Gamma') { Send-Toast "Test.$app" 'Anna', 'Lunch today at one, or rather tomorrow?' 17 }
Check 'many arrive' (Wait-Until 8 { (Get-Seen).Count -ge 50 }) (Get-Seen).Count
Measure-Look 'with 50 notifications' 3
Start-Reader "$Folder\other.txt" clear | Out-Null
Check 'and all can be cleared' (Wait-Until 10 { (Get-Seen).Count -eq 0 }) (Get-Seen).Count
$reader.Refresh()
Check 'the reader still runs' (-not $reader.HasExited)
$now = (Get-CimInstance Win32_Service -Filter "Name LIKE 'WpnUserService[_]%'").ProcessId
Check "and so does Windows' service" ($now -eq $serviceId) "$serviceId, $now"
$reader | Stop-Process -Force
$reader.WaitForExit()

if ($isServer) {
    Write-Host '--- asking'
    Set-Consent 'Deny'
    Start-Reader "$Folder\other.txt" ask | Out-Null
    Check 'asking opens the settings of Windows' (Wait-Until 15 { $null -ne (Get-Process SystemSettings -ErrorAction Ignore) })
    Start-Sleep 3
    Save-Picture 'settings'
}
if ($script:Failed) { throw "$($script:Failed) checks failed" }
