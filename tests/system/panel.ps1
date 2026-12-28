# What the tests of the island share.
$screen = [Windows.Forms.Screen]::PrimaryScreen.WorkingArea
$middle = $screen.Left + [int]($screen.Width / 2)
$top = $screen.Top
$pill = $top + 26

function Get-Island { [Desk]::Covered($window) }
function Get-Width { $area = Get-Island; $area.Right - $area.Left }
function Get-Height { $area = Get-Island; $area.Bottom - $area.Top }
function Test-Shown { [Desk]::IsWindowVisible($window) }
# The pages are 560 wide. Places in them are measured from the top left corner.
function Click-Page($X, $Y) { [Desk]::Click($middle - 280 + $X, $top + 8 + $Y); Start-Sleep -Milliseconds 300 }
$Tabs = 'Overview', 'Music', 'Clipboard', 'Shelf', 'Notifications', 'Reminders', 'Timer', 'Search', 'Settings'
function Open-Tab($Name) { Click-Page (128 + 38 * $Tabs.IndexOf($Name)) 26; Start-Sleep -Milliseconds 500 }
function Click-Desktop { [Desk]::Click($middle, $screen.Bottom - 60) }
function Wait-Open { Wait-Until 3 { (Get-Height) -gt 120 } }
function Wait-Closed { Wait-Until 3 { (Get-Height) -lt 60 } }
function Show-Notepad {
    [Desk]::ShowWindow($notepad.MainWindowHandle, 9) | Out-Null
    Start-Sleep -Milliseconds 400
    $place = [Desk]::Place($notepad.MainWindowHandle)
    [Desk]::Click([int](($place.Left + $place.Right) / 2), $place.Bottom - 60)
}

# Windows Server greets with dialogs about its paging file, which are programs in front.
function Close-Greetings {
    foreach ($round in 1..10) {
        $titles = 'System Properties', 'Performance Options', 'Virtual Memory'
        $open = @($titles | ForEach-Object { [Desk]::FindWindow('#32770', $_) } | Where-Object { $_ -ne [IntPtr]::Zero })
        $open | ForEach-Object { [Desk]::Close($_) }
        Start-Sleep -Milliseconds 300
    }
    -not $open
}
