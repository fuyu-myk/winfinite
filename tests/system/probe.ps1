$other = 'C:\drags'
New-Item -ItemType Directory $other -Force | Out-Null
Get-PSDrive -PSProvider FileSystem | ForEach-Object { Write-Host "drive $($_.Name) free $($_.Free / 1GB)" }
Write-Host "root $root"
$there = Open-Folder $other 510 40
$free = 720, 330
$script:Failed++
foreach ($case in 'copy big', 'copy big async', 'move small', 'move big', 'move big async') {
    Write-Host "--- $case"
    $env:PROBE_ASYNC = if ($case -match 'async') { '1' } else { $null }
    $big = "$root\from\$($case -replace ' ').bin"
    $size = if ($case -match 'big') { 2GB } else { 1MB }
    fsutil file createnew $big $size | Out-Null
    Start-Shelf ($case -split ' ')[0] $big
    Move-FromShelf $free[0] $free[1]
    $watch = [Diagnostics.Stopwatch]::StartNew()
    [Hand]::Release()
    Wait-Until 60 { (Get-Shelf) -match 'result' } | Out-Null
    Write-Host "    result after $($watch.ElapsedMilliseconds) ms, original there $(Test-Path $big)"
    Start-Sleep -Milliseconds 300
    Save-Picture $case
    Start-Sleep 8
    Write-Host "    later: original there $(Test-Path $big), copy there $(Test-Path "$other\$(Split-Path $big -Leaf)")"
    Stop-Shelf
    Remove-Item $big, "$other\$(Split-Path $big -Leaf)" -ErrorAction Ignore
}
$env:PROBE_ASYNC = $null
$script:Failed--
[Desk]::Close($there)
