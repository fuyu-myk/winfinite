# Compares searches through Everything with searches through the built-in index.
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
if ($env:GITHUB_ACTIONS -ne 'true') {
    throw 'This script changes the machine. Run it only on disposable virtual machines.'
}
$Version = '1.4.1.1032'
$Hash = '698df475ec44e638f66f1b6a32d28fea613cec78d3b6310e6abe53431eeb940c'
$Cli = "$env:ProgramFiles\WinFinite\winfinite.exe"
$Files = 'C:\wf-compare'
$script:Failed = 0

function Check($Name, $Ok, $Detail = '') {
    if ($Ok) { Write-Host "ok    $Name" } else { Write-Host "FAIL  $Name  $Detail"; $script:Failed++ }
}

function Search([string[]] $Arguments) {
    @(& $Cli query --wait 120 --limit 200 @Arguments 2>&1 | ForEach-Object { "$_" }) -join "`n"
}

New-Item -ItemType Directory (Split-Path $Cli), "$Files\sub folder" -Force | Out-Null
Copy-Item target\release\winfinite.exe, target\release\winfinite-service.exe (Split-Path $Cli)
foreach ($name in 'wfx annual report.pdf', 'wfx annual report.docx', 'wfx Budget 2026.xlsx', 'wfx photo.JPG',
    "wfx caf$([char]0xE9) menu.txt", 'wfx 100%.txt', 'wfx a!b.txt', 'wfx (draft).txt', 'wfx [1].txt',
    "wfx $([char]0x5831)$([char]0x544A)$([char]0x66F8).txt", 'sub folder\wfx nested report.txt') {
    [IO.File]::WriteAllBytes("$Files\$name", (New-Object byte[] 3000))
}
[IO.File]::WriteAllBytes("$Files\wfx large.bin", (New-Object byte[] 5000000))
(Get-Item "$Files\wfx photo.JPG").LastWriteTime = '2020-05-05'

$text = & $Cli query --everything --wait 1 wfx 2>&1 | Out-String
Check 'says that Everything is missing' ($text -match "isn't running|not running|isn't available") $text

$zip = "$env:RUNNER_TEMP\everything.zip"
Invoke-WebRequest "https://www.voidtools.com/Everything-$Version.x64.zip" -OutFile $zip
if ((Get-FileHash $zip -Algorithm SHA256).Hash -ne $Hash) { throw 'The download is not the expected file.' }
Expand-Archive $zip "$env:RUNNER_TEMP\everything"
$everything = Start-Process "$env:RUNNER_TEMP\everything\Everything.exe" -ArgumentList '-startup' -PassThru
& $Cli service install
Search 'wfx' | Out-Null
$watch = [Diagnostics.Stopwatch]::StartNew()
do { Start-Sleep 1; $text = Search '--everything', 'wfx', 'large' }
while ($text -notmatch 'wfx large' -and $watch.Elapsed.TotalSeconds -lt 120)
Check 'finds files through Everything' ($text -match 'wfx large') $text
& $Cli doctor

$queries = @(
    , @('wfx')
    , @('wfx', 'report')
    , @('wfx', '"annual report"')
    , @('wfx', 'ext:pdf,docx')
    , @('wfx', 'kind:image')
    , @('wfx', 'kind:document')
    , @('wfx', '-report')
    , @('wfx', 'size:>1mb')
    , @('wfx', 'size:1kb..10kb')
    , @('wfx', 'modified:today')
    , @('wfx', 'modified:2020-05-01..2020-05-31')
    , @('in:C:\wf-compare', 'report')
    , @('wfx', 'in:"C:\wf-compare\sub folder"')
    , @('WFX', 'BUDGET')
    , @('wfx', '100%')
    , @('wfx', 'a!b')
    , @('wfx', '(draft)')
    , @('wfx', '[1]')
    , @("wfx", "$([char]0x5831)$([char]0x544A)")
)
foreach ($query in $queries) {
    # With few results the index also offers similar names, which Everything doesn't know.
    $ours, $theirs = @('--'), @('--everything', '--') | ForEach-Object {
        , @((Search ($_ + $query)) -split "`n" | Where-Object { $_ -match [regex]::Escape($Files) } | Sort-Object)
    }
    $count = @($ours | Where-Object { $_ -match 'wfx' }).Count
    Check "$($query -join ' ') ($count files)" ("$ours" -eq "$theirs" -and $count -gt 0) "`nindex:      $ours`nEverything: $theirs"
}

Stop-Process $everything
& $Cli service uninstall
if ($script:Failed) { throw "$($script:Failed) checks failed" }
