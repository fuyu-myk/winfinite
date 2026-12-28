# Copies, pastes and drags like a person with other programs would.
param([string] $Pictures = 'pictures')
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
if ($env:GITHUB_ACTIONS -ne 'true') {
    throw 'This script changes the machine. Run it only on disposable virtual machines.'
}
. "$PSScriptRoot\desk.ps1"
New-Item -ItemType Directory $Pictures -Force | Out-Null

# Windows Server greets with dialogs about its paging file, which would be in the way.
foreach ($round in 1..10) {
    'System Properties', 'Performance Options', 'Virtual Memory' | ForEach-Object { [Desk]::FindWindow('#32770', $_) } | Where-Object { $_ -ne [IntPtr]::Zero } | ForEach-Object { [Desk]::Close($_) }
    Start-Sleep -Milliseconds 300
}
. "$PSScriptRoot\copy.ps1"
$env:PROBE = '1'
. "$PSScriptRoot\drag.ps1"
if ($script:Failed) { throw "$($script:Failed) checks failed" }
