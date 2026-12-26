# Installs the index service, attacks it as an ordinary user, and removes it again.
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
if ($env:GITHUB_ACTIONS -ne 'true') {
    throw 'This script changes the machine. Run it only on disposable virtual machines.'
}

$Program = "$env:ProgramFiles\WinFinite"
$Data = "$env:ProgramData\WinFinite"
$Cli = "$Program\winfinite.exe"
$Shared = 'C:\wf-shared'
$Private = 'C:\wf-private'
$script:Failed = 0

function Check($Name, $Ok, $Detail = '') {
    if ($Ok) { Write-Host "ok    $Name" } else { Write-Host "FAIL  $Name  $Detail"; $script:Failed++ }
}

function New-TestUser($Name) {
    $password = ConvertTo-SecureString "Wf1!$([guid]::NewGuid())" -AsPlainText -Force
    New-LocalUser $Name -Password $password | Out-Null
    Add-LocalGroupMember -Group Users -Member $Name
    New-Object pscredential $Name, $password
}

# Runs a command line as another user and returns everything it prints.
function Invoke-As($User, $Command) {
    $output = "$Shared\out-$([guid]::NewGuid()).txt"
    $process = Start-Process cmd.exe -Credential $User -WorkingDirectory $Shared -WindowStyle Hidden `
        -PassThru -ArgumentList "/c `"$Command > `"$output`" 2>&1`""
    if (-not $process.WaitForExit(180000)) { $process.Kill(); return 'timed out' }
    $text = Get-Content $output -Raw
    Remove-Item $output
    "$text"
}

function Search($User, $Text, $Options = '') {
    Invoke-As $User "`"$Cli`" query --wait 120 $Options $Text"
}

function Read-Time($Text) { if ($Text -match '([\d.]+) ms') { "$($Matches[1]) ms" } else { 'not measured' } }

function Wait-Until($Seconds, $Condition) {
    $watch = [Diagnostics.Stopwatch]::StartNew()
    while ($watch.Elapsed.TotalSeconds -lt $Seconds) {
        if (& $Condition) { return $watch.Elapsed.TotalSeconds }
        Start-Sleep -Milliseconds 100
    }
    return $null
}

function Send-Bytes($Bytes, $Server = '.') {
    $pipe = New-Object IO.Pipes.NamedPipeClientStream $Server, 'WinFiniteSearch', 'InOut'
    try {
        $pipe.Connect(3000)
        $pipe.Write($Bytes, 0, $Bytes.Length)
        $pipe.Flush()
        'connected'
    } catch { "refused: $($_.Exception.InnerException.Message)" } finally { $pipe.Dispose() }
}

New-Item -ItemType Directory $Program, $Shared, $Private | Out-Null
Copy-Item target\release\winfinite.exe, target\release\winfinite-service.exe $Program
$owner = New-TestUser 'wfowner'
$other = New-TestUser 'wfother'
icacls $Shared /grant 'Users:(OI)(CI)M' | Out-Null

Write-Host '--- install'
$text = & target\release\winfinite.exe service install 2>&1 | Out-String
Check 'refuses a program outside Program Files' ($LASTEXITCODE -ne 0 -and $text -match 'Program Files') $text
Invoke-As $other "mkdir $Data" | Out-Null
$text = & $Cli service install 2>&1 | Out-String
Check 'refuses a data folder planted by a user' ($LASTEXITCODE -ne 0 -and $text -match 'owned by') $text
Remove-Item $Data -Recurse
$text = & $Cli service install 2>&1 | Out-String
Check 'installs' ($LASTEXITCODE -eq 0) $text
$text = & $Cli service install 2>&1 | Out-String
Check 'installs again over itself' ($LASTEXITCODE -eq 0) $text
Check 'is started on demand' ((Get-Service WinFiniteIndex).StartType -eq 'Manual')
Check 'does not run yet' ((Get-Service WinFiniteIndex).Status -eq 'Stopped')
sc.exe qprivs WinFiniteIndex
sc.exe qsidtype WinFiniteIndex
sc.exe sdshow WinFiniteIndex
icacls $Data

Write-Host '--- search and visibility'
'x' | Set-Content "$Shared\wfpublic report.txt"
New-Item -ItemType Directory "$Private\open to all" | Out-Null
'x' | Set-Content "$Private\wfsecret plan.txt"
'x' | Set-Content "$Private\open to all\wfnested plan.txt"
icacls $Private /inheritance:r /grant 'SYSTEM:(OI)(CI)F' 'wfowner:(OI)(CI)F' | Out-Null
icacls "$Private\open to all" /grant 'Everyone:(OI)(CI)F' | Out-Null
$text = Search $owner 'wfpublic' '--time'
Check 'an ordinary user starts the service and finds a file' ($text -match 'wfpublic report') $text
Write-Host "first search ever, includes the scan: $(Read-Time $text)"
Check 'the owner finds a private file' ((Search $owner 'wfsecret') -match 'wfsecret plan')
$text = Search $other 'wfsecret'
Check 'another user does not' ($text -notmatch 'wfsecret plan|more results') $text
$text = Search $other 'wfnested'
Check 'nor anything below a folder they cannot browse' ($text -notmatch 'wfnested plan') $text
$text = Search $other 'ext:txt in:C:\wf-private'
Check 'nor by listing the folder' ($text.Trim() -eq '') $text
Check 'another user finds shared files' ((Search $other 'wfpublic') -match 'wfpublic report')

$attack = Get-ChildItem target\release -Recurse -Filter live_redirect-*.exe | Sort-Object LastWriteTime | Select-Object -Last 1
Copy-Item $attack.FullName "$Shared\redirect.exe"
$text = Invoke-As $other "`"$Shared\redirect.exe`" --ignored --nocapture"
Check 'nor by pointing C: somewhere else' ($text -match 'nothing was revealed') $text

Write-Host '--- a drive without a change journal'
$fsutil = fsutil usn queryjournal D: 2>&1 | Out-String
Check 'D: has no journal' ($LASTEXITCODE -ne 0) $fsutil
New-Item -ItemType Directory 'D:\wf-shared\mine' | Out-Null
'x' | Set-Content 'D:\wf-shared\wfeveryone.txt'
'x' | Set-Content 'D:\wf-shared\mine\wfdiary.txt'
icacls 'D:\wf-shared' /grant 'Users:(OI)(CI)F' | Out-Null
# The other user may rename the folder, but not look inside.
icacls 'D:\wf-shared\mine' /inheritance:r /grant 'SYSTEM:(OI)(CI)F' 'wfowner:(OI)(CI)F' 'wfother:(DE,RA,S)' | Out-Null
net.exe stop WinFiniteIndex | Out-Null
# The old listing is shown until the new one is ready.
$listed = Wait-Until 60 { (Search $owner 'wfdiary') -match 'wfdiary' }
Check 'the owner finds a private file there' ($null -ne $listed)
Check 'another user finds a shared one' ((Search $other 'wfeveryone') -match 'wfeveryone')
$text = Search $other 'wfdiary'
Check 'but not the private one' ($text -notmatch 'wfdiary.txt') $text
$text = Invoke-As $other 'dir /b D:\wf-shared\mine'
Check 'which they cannot open either' ($text -notmatch 'wfdiary') $text
$swap = Invoke-As $other '(ren D:\wf-shared\mine old && mkdir D:\wf-shared\mine && dir D:\wf-shared\mine && echo swapped)'
$moved = Invoke-As $owner 'dir /b D:\wf-shared\old'
Check 'the private folder can be swapped' ($swap -match 'swapped' -and $moved -match 'wfdiary') "$swap $moved"
$text = Search $other 'wfdiary'
Check 'nor after putting another folder in its place' ($text -notmatch 'wfdiary.txt') $text

Write-Host '--- live changes'
'x' | Set-Content "$Shared\wflive.txt"
$seconds = Wait-Until 10 { (Search $owner 'wflive') -match 'wflive' }
Check 'a new file is found' ($null -ne $seconds)
Write-Host "a new file is searchable after $seconds s, including the time to start each search"
Remove-Item "$Shared\wflive.txt"
Check 'a deleted file disappears' ($null -ne (Wait-Until 10 { (Search $owner 'wflive') -notmatch 'wflive' }))

Write-Host '--- hostile clients'
$before = (Get-CimInstance Win32_Service -Filter "Name='WinFiniteIndex'").ProcessId
$random = New-Object Random 5
foreach ($round in 1..40) {
    $bytes = New-Object byte[] ($random.Next(1, 4000))
    $random.NextBytes($bytes)
    if ($round % 2) { [BitConverter]::GetBytes([int]($bytes.Length)).CopyTo($bytes, 0) }
    Send-Bytes $bytes | Out-Null
}
Send-Bytes ([byte[]](255, 255, 255, 255, 1, 0)) | Out-Null
Send-Bytes ([byte[]](0, 0, 0, 0)) | Out-Null
$after = (Get-CimInstance Win32_Service -Filter "Name='WinFiniteIndex'").ProcessId
Check 'garbage does not crash the service' ($before -eq $after -and $after -ne 0) "$before $after"
Check 'and it still answers' ((Search $owner 'wfpublic') -match 'wfpublic report')
$text = Send-Bytes ([byte[]](1, 2, 3)) '127.0.0.1'
Check 'network connections are refused' ($text -match 'refused') $text
$text = Invoke-As $other 'sc.exe stop WinFiniteIndex'
Check 'a user cannot stop the service' ($text -match 'FAILED 5') $text
$text = Invoke-As $other 'sc.exe config WinFiniteIndex binPath= C:\Windows\System32\cmd.exe'
Check 'a user cannot change the service' ($text -match 'FAILED 5') $text
$text = Invoke-As $other "dir $Data"
Check 'a user cannot read the index' ($text -notmatch 'C.index') $text
$text = Invoke-As $other "copy C:\Windows\System32\cmd.exe `"$Program\winfinite-service.exe`" /y"
Check 'a user cannot replace the program' ($text -match 'denied') $text

Write-Host '--- memory'
$null = Wait-Until 120 { (Get-Content "$Data\service.log" -Raw) -match 'scanned \d+ files' }
$process = Get-Process -Id $after
Write-Host ('private memory: {0:N0} MB' -f ($process.PrivateMemorySize64 / 1MB))

Write-Host '--- idle exit and resume'
& $Cli service configure --idle-minutes 1
Search $owner 'wfpublic' | Out-Null
$seconds = Wait-Until 100 { (Get-Service WinFiniteIndex).Status -eq 'Stopped' }
Check 'exits when idle' ($null -ne $seconds)
Write-Host "exited after $seconds s"
Check 'leaves no process behind' ($null -eq (Get-Process winfinite-service -ErrorAction Ignore))
'x' | Set-Content "$Shared\wfwhile stopped.txt"
Remove-Item "$Shared\wfpublic report.txt"
$text = Search $owner 'wfwhile' '--time'
Check 'finds a file made while it was stopped' ($text -match 'wfwhile stopped') $text
Write-Host "service stopped to first results: $(Read-Time $text), target 1000 ms"
Check 'forgets a file deleted while it was stopped' ((Search $owner 'wfpublic') -notmatch 'wfpublic report')
Check 'resumed instead of scanning' ((Get-Content "$Data\service.log" -Raw) -match 'loaded \d+ files')

Write-Host '--- interruptions'
foreach ($round in 1..5) {
    sc.exe stop WinFiniteIndex | Out-Null
    $text = Search $owner 'wfwhile'
    Check "a search right after a stop works ($round)" ($text -match 'wfwhile stopped') $text
}
$text = Search $owner 'wfwhile'
Stop-Process -Name winfinite-service -Force
$text = Search $owner 'wfwhile'
Check 'a search after a crash works' ($text -match 'wfwhile stopped') $text
Stop-Service WinFiniteIndex
$bytes = [IO.File]::ReadAllBytes("$Data\C.index")
$bytes[$bytes.Length / 2] = $bytes[$bytes.Length / 2] -bxor 255
[IO.File]::WriteAllBytes("$Data\C.index", $bytes)
$text = Search $owner 'wfwhile'
Check 'a damaged index is replaced' ($text -match 'wfwhile stopped') $text

Write-Host '--- log'
$log = Get-Content "$Data\service.log" -Raw
Write-Host $log
Check 'the log has no file names or searches' ($log -notmatch 'wf(public|secret|nested|live|while)')

Write-Host '--- uninstall'
$text = & $Cli service uninstall 2>&1 | Out-String
Check 'uninstalls' ($LASTEXITCODE -eq 0) $text
Check 'the service is gone' ($null -eq (Get-Service WinFiniteIndex -ErrorAction Ignore))
Check 'the data folder is gone' (-not (Test-Path $Data))
Check 'no process is left' ($null -eq (Get-Process winfinite-service -ErrorAction Ignore))
$text = Search $owner 'wfwhile'
Check 'searching says what is missing' ($text -match "isn't installed") $text

if ($script:Failed) { throw "$($script:Failed) checks failed" }
