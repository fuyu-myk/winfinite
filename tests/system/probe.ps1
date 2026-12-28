$script:Failed++
foreach ($case in 'plain', 'async', 'thread', 'thread async') {
    Write-Host "--- $case"
    $env:PROBE_ASYNC = if ($case -match 'async') { '1' } else { $null }
    $env:PROBE_THREAD = if ($case -match 'thread') { '1' } else { $null }
    $env:ANIMATE = '1'
    $name = $case -replace ' '
    Set-Content "$root\to\$name.txt" 'old'
    $asked = New-File "$root\from\$name.txt"
    Start-Shelf copy $asked
    Move-FromShelf $empty[0] $empty[1]
    $work = [Desk]::Work($shelf.Handle)
    Start-Sleep 1
    Write-Host ('    work while dragging {0:N1} %' -f (([Desk]::Work($shelf.Handle) - $work) / 10))
    [Hand]::Release()
    $early = Wait-Until 3 { (Get-Shelf) -match 'result' }
    Write-Host "    result while Explorer asks: $early"
    Save-Picture "asks $case"
    $work = [Desk]::Work($shelf.Handle)
    Start-Sleep 1
    Write-Host ('    work while Explorer asks {0:N1} %, in front {1}' -f (([Desk]::Work($shelf.Handle) - $work) / 10), [Desk]::InFront())
    [Desk]::Click(500, 560)
    Start-Sleep -Milliseconds 500
    Write-Host "    clicked: $((Get-Shelf) -match 'clicked')"
    $dialog = [Desk]::FindWindow('OperationStatusWindow', [NullString]::Value)
    Write-Host "    dialog $dialog"
    [Desk]::Close($dialog)
    Start-Sleep 2
    Write-Host "    content now $(Get-Content "$root\to\$name.txt")"
    Stop-Shelf
}
$env:PROBE_ASYNC = $env:PROBE_THREAD = $env:ANIMATE = $null
$script:Failed--
