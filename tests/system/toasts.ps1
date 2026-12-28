# Sends notifications, and allows reading them in Windows' settings.
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes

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
# How many Windows itself still holds.
function Get-Held($App) { [int](Use-Toasts "@([Windows.UI.Notifications.ToastNotificationManager]::History.GetHistory('$App')).Count") }
function Add-Sender($Id, $Name) {
    $key = "HKCU:\Software\Classes\AppUserModelId\$Id"
    New-Item $key -Force | Out-Null
    Set-ItemProperty $key -Name DisplayName -Value $Name
}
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
