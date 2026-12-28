# Copies and pastes like other programs would.
param([string] $Pictures = 'pictures')
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
if ($env:GITHUB_ACTIONS -ne 'true') {
    throw 'This script changes the machine. Run it only on disposable virtual machines.'
}
. "$PSScriptRoot\desk.ps1"
New-Item -ItemType Directory $Pictures -Force | Out-Null

. "$PSScriptRoot\copy.ps1"
if ($script:Failed) { throw "$($script:Failed) checks failed" }
