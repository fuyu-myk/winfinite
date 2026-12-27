# Measures how evenly the island moves, and how much processor time it takes.
param([double] $Scale = 1, [string] $Pictures = 'pictures')
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type 'using System.Runtime.InteropServices; public static class Dpi { [DllImport("user32.dll")] public static extern bool SetProcessDPIAware(); }'
[Dpi]::SetProcessDPIAware() | Out-Null
New-Item -ItemType Directory $Pictures -Force | Out-Null

function Save-Picture($Name) {
    $area = [Windows.Forms.Screen]::PrimaryScreen.Bounds
    $picture = New-Object Drawing.Bitmap $area.Width, $area.Height
    $canvas = [Drawing.Graphics]::FromImage($picture)
    $canvas.CopyFromScreen($area.Location, [Drawing.Point]::Empty, $area.Size)
    $picture.Save("$PWD\$Pictures\$Name.png")
    $canvas.Dispose()
    $picture.Dispose()
}

$program = 'target\release\examples\smoothness.exe'
$cores = [Environment]::ProcessorCount
Write-Host "screen: $([Windows.Forms.Screen]::PrimaryScreen.Bounds), $cores processors, scale $Scale"
$failed = $false
foreach ($mode in 'bars', 'panel', 'search') {
    $process = Start-Process $program -ArgumentList $mode, $Scale -PassThru -RedirectStandardOutput "$mode.txt"
    $null = $process.Handle
    if (-not $process.WaitForExit(60000)) { Stop-Process $process; Write-Host "FAIL  $mode didn't end"; $failed = $true; continue }
    $result = Get-Content "$mode.txt" -Raw
    if ($result -notmatch 'pictures=(\d+)') { Write-Host "FAIL  $mode printed nothing, exit code $($process.ExitCode)"; $failed = $true; continue }
    # Each turn takes 420 ms, which is 25 pictures on a screen with 60 per second.
    $count = [int]$Matches[1]
    if ($mode -ne 'bars' -and ($result -notmatch 'turns=24 ' -or $count -lt 24 * 8)) { Write-Host "FAIL  $mode ended early"; $failed = $true }
    $each = $process.TotalProcessorTime.TotalMilliseconds / $count
    Write-Host ('{0}: {1} processor_ms_per_picture={2:N1}' -f $mode, $result.Trim(), $each)
}

# Looking at the screen takes time, so this is a run of its own.
$process = Start-Process $program -ArgumentList 'panel', $Scale -PassThru
Start-Sleep 3
foreach ($number in 1..12) { Save-Picture "moving $number" }
Stop-Process $process
if ($failed) { throw 'The island was not measured' }
