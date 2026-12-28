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

Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes

$Folder = 'C:\notices'
$Seen = "$Folder\seen.txt"
$Reader = "$Folder\notices.exe"
$Apps = 'HKCU:\Software\Classes\AppUserModelId'
$PowerShell = '{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\WindowsPowerShell\v1.0\powershell.exe'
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
function Send-Toast($App, $Lines, $Count = 1, $Tag = '') {
    $texts = -join ($Lines | ForEach-Object { "<text>$([Security.SecurityElement]::Escape($_))</text>" })
    $xml = "<toast><visual><binding template=`"ToastGeneric`">$texts</binding></visual></toast>" -replace "'", "''"
    Use-Toasts "`$xml = New-Object Windows.Data.Xml.Dom.XmlDocument; `$xml.LoadXml('$xml'); `$to = [Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier('$App'); foreach (`$turn in 1..$Count) { `$toast = New-Object Windows.UI.Notifications.ToastNotification `$xml; if ('$Tag') { `$toast.Tag = '$Tag' }; `$to.Show(`$toast) }; Start-Sleep -Milliseconds 500"
}
# Its text can change later, like the progress of a download.
function Send-Bound($Text, [switch] $Again) {
    $start = "`$dict = New-Object 'System.Collections.Generic.Dictionary[String,String]'; `$dict.Add('status', '$Text'); `$data = [Windows.UI.Notifications.NotificationData]::new(`$dict); `$to = [Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier('Test.Gamma'); "
    $show = "`$xml = New-Object Windows.Data.Xml.Dom.XmlDocument; `$xml.LoadXml('<toast><visual><binding template=`"ToastGeneric`"><text>Copying</text><text>{status}</text></binding></visual></toast>'); `$toast = New-Object Windows.UI.Notifications.ToastNotification `$xml; `$toast.Tag = 'bound'; `$toast.Data = `$data; `$to.Show(`$toast); "
    if ($Again) { $show = "`$null = `$to.Update(`$data, 'bound'); " }
    Use-Toasts "$start $show Start-Sleep -Milliseconds 500"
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
function Close-Settings {
    Get-Process SystemSettings -ErrorAction Ignore | Stop-Process -Force
    $null = Wait-Until 10 { $null -eq (Get-Process SystemSettings -ErrorAction Ignore) }
}
# Uses the switch in Windows' settings, like a person would.
function Set-Access($Wanted, $Picture) {
    Close-Settings
    Start-Process ms-settings:privacy-notifications
    $all = [Windows.Automation.Condition]::TrueCondition
    $kind = [Windows.Automation.TogglePattern]::Pattern
    $script:switch = $null
    $null = Wait-Until 20 {
        $script:page = [Windows.Automation.AutomationElement]::RootElement.FindAll('Children', $all) | Where-Object { $_.Current.Name -eq 'Settings' } | Select-Object -First 1
        if ($script:page) {
            $script:switch = $script:page.FindAll('Descendants', $all) | Where-Object { $_.Current.Name -match '^Let apps' -and $_.GetSupportedPatterns() -contains $kind } | Select-Object -First 1
        }
        $null -ne $script:switch
    }
    if (-not $script:switch) { throw 'The switch in the settings is missing' }
    $toggle = $script:switch.GetCurrentPattern($kind)
    if ("$($toggle.Current.ToggleState)" -ne $Wanted) { $toggle.Toggle() }
    Start-Sleep 1
    Check "the switch in Windows' settings is $Wanted" ("$($toggle.Current.ToggleState)" -eq $Wanted)
    $named = @($script:page.FindAll('Descendants', $all) | Where-Object { $_.Current.Name -match 'WinFinite|notices' })
    Check 'the settings do not list this program' ($named.Count -eq 0) $named.Current.Name
    if ($Picture) { Save-Picture $Picture }
}

Write-Host '--- access'
$id = Start-Reader $Seen
$watcher = Get-Process -Id $id
$null = $watcher.Handle
Check 'the reader starts' (Wait-Until 10 { Test-Path $Seen })
Write-Host "At first it is $(Get-Access)"
Set-Access 'Off' 'off'
Check 'reading is denied when that is off' (Wait-Until 8 { (Get-Access) -eq 'Denied' }) (Get-Access)
Set-Access 'On' 'on'
Check 'and allowed when it is on' (Wait-Until 8 { (Get-Access) -eq 'Allowed' }) (Get-Access)
Close-Settings

Write-Host '--- reading'
foreach ($app in 'Alpha', 'Beta', 'Gamma', 'Delta') {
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
Send-Toast 'Test.Beta' "Bank$([char]0x202e)gpj.exe", ('long' * 400)
Check 'the newest comes first' (Wait-Until 6 { (Get-Seen)[0].AppId -eq 'Test.Beta' }) (Get-Content $Seen)
$second = Get-From 'Test.Beta'
Check 'a text cannot change its direction' ($second.Title -eq 'Bankgpj.exe') $second.Title
Check 'and is not longer than 500 letters' ($second.Text.Length -eq 500) $second.Text.Length
Send-Toast $PowerShell 'Done', 'Copied 3 files'
Check 'desktop programs are read too' (Wait-Until 6 { (Get-From $PowerShell).Count -eq 1 }) (Get-Content $Seen)
Use-Toasts "`$xml = [Windows.UI.Notifications.ToastNotificationManager]::GetTemplateContent('ToastText02'); `$lines = `$xml.GetElementsByTagName('text'); `$null = `$lines.Item(0).AppendChild(`$xml.CreateTextNode('Old')); `$null = `$lines.Item(1).AppendChild(`$xml.CreateTextNode('kind')); [Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier('Test.Gamma').Show((New-Object Windows.UI.Notifications.ToastNotification `$xml)); Start-Sleep -Milliseconds 500"
Check 'and the older kind' (Wait-Until 6 { (Get-From 'Test.Gamma').Count -eq 1 }) (Get-Content $Seen)
$old = Get-From 'Test.Gamma'
Check 'with its texts' ($old.Title -eq 'Old' -and $old.Text -eq 'kind') $old
Send-Toast 'Test.Delta' 'Copying', '10 files' -Tag 'copy'
Check 'one with a tag arrives' (Wait-Until 6 { (Get-From 'Test.Delta').Text -eq '10 files' }) (Get-Content $Seen)
Send-Toast 'Test.Delta' 'Copying', '20 files' -Tag 'copy'
Check 'and can be replaced' (Wait-Until 6 { (Get-From 'Test.Delta').Text -eq '20 files' }) (Get-Content $Seen)
Check 'so there is still one' ((Get-From 'Test.Delta').Count -eq 1) (Get-Content $Seen)
Send-Bound 'first'
Check 'one with a text that can change arrives' (Wait-Until 6 { (Get-From 'Test.Gamma').Text -contains 'first' }) (Get-Content $Seen)
Send-Bound 'second' -Again
Check 'and the text can change' (Wait-Until 6 { (Get-From 'Test.Gamma').Text -contains 'second' }) (Get-Content $Seen)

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
    $ours, $theirs = [Desk]::Work($watcher.Handle), [Desk]::Work($service.Handle)
    Start-Sleep $seconds
    $ours = [Desk]::Work($watcher.Handle) - $ours
    $theirs = [Desk]::Work($service.Handle) - $theirs
    $looks = $seconds / 2
    Write-Host ('{0}: {1:N1} ms for each look, and {2:N1} ms in Windows'' service. Together {3:N2} % of one processor' -f $Name, ($ours / $looks), ($theirs / $looks), (($ours + $theirs) / $seconds / 10))
    Check "$Name costs less than $Limit % of one processor" (($ours + $theirs) / $seconds / 10 -lt $Limit)
}
Measure-Look 'without notifications' 1
foreach ($app in 'Alpha', 'Beta', 'Gamma') { Send-Toast "Test.$app" 'Anna', 'Lunch today at one, or rather tomorrow?' 17 }
Check 'many arrive' (Wait-Until 8 { (Get-Seen).Count -ge 50 }) (Get-Seen).Count
# Windows shows them one after the other, which takes its own time.
Start-Sleep 20
Measure-Look 'with 50 notifications' 5
Start-Reader "$Folder\other.txt" clear | Out-Null
Check 'and all can be cleared' (Wait-Until 10 { (Get-Seen).Count -eq 0 }) (Get-Seen).Count
$watcher.Refresh()
Check 'the reader still runs' (-not $watcher.HasExited)
$now = (Get-CimInstance Win32_Service -Filter "Name LIKE 'WpnUserService[_]%'").ProcessId
Check "and so does Windows' service" ($now -eq $serviceId) "$serviceId, $now"
$watcher | Stop-Process -Force
$watcher.WaitForExit()

Write-Host '--- asking'
Set-Access 'Off'
Close-Settings
Remove-Item "$Folder\other.txt" -ErrorAction Ignore
Start-Reader "$Folder\other.txt" ask | Out-Null
Check 'asking opens the settings of Windows' (Wait-Until 15 { $null -ne (Get-Process SystemSettings -ErrorAction Ignore) })
$answer = Get-Content "$Folder\other.txt" -TotalCount 1 -ErrorAction Ignore
Check 'because access is denied' ($answer -eq 'Denied') $answer
Start-Sleep 3
Save-Picture 'settings'
if ($script:Failed) { throw "$($script:Failed) checks failed" }
