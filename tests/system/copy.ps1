# Copies like other programs would, and checks what `follow` tells about it.
# Called by clipboard.ps1.

Add-Type @'
using System;
using System.Runtime.InteropServices;
using System.Threading;
public static class Board {
    [DllImport("user32.dll")] static extern bool OpenClipboard(IntPtr window);
    [DllImport("user32.dll")] static extern bool CloseClipboard();
    [DllImport("user32.dll")] static extern bool EmptyClipboard();
    [DllImport("user32.dll")] static extern IntPtr SetClipboardData(uint format, IntPtr memory);
    [DllImport("kernel32.dll")] static extern IntPtr GlobalAlloc(uint flags, UIntPtr size);
    [DllImport("kernel32.dll")] static extern IntPtr GlobalLock(IntPtr memory);
    [DllImport("kernel32.dll")] static extern bool GlobalUnlock(IntPtr memory);
    delegate IntPtr Procedure(IntPtr window, uint message, IntPtr w, IntPtr l);
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    struct Class { public uint Style; public Procedure Run; public int A, B; public IntPtr Instance, Icon, Cursor, Brush; public string Menu, Name; }
    [StructLayout(LayoutKind.Sequential)]
    struct Message { public IntPtr Window; public uint Number; public IntPtr W, L; public uint Time; public int X, Y; }
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern ushort RegisterClassW(ref Class type);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr CreateWindowExW(uint extended, string type, string title, uint style, int x, int y, int width, int height, IntPtr parent, IntPtr menu, IntPtr instance, IntPtr data);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr DefWindowProcW(IntPtr window, uint message, IntPtr w, IntPtr l);
    [DllImport("user32.dll")] static extern bool DestroyWindow(IntPtr window);
    [DllImport("user32.dll")] static extern bool PeekMessageW(out Message message, IntPtr window, uint from, uint to, uint remove);
    [DllImport("user32.dll")] static extern int GetMessageW(out Message message, IntPtr window, uint from, uint to);
    [DllImport("user32.dll")] static extern IntPtr DispatchMessageW(ref Message message);

    static IntPtr Memory(byte[] bytes) {
        IntPtr memory = GlobalAlloc(2, (UIntPtr)(uint)bytes.Length);
        Marshal.Copy(bytes, 0, GlobalLock(memory), bytes.Length);
        GlobalUnlock(memory);
        return memory;
    }
    static void Open(IntPtr window) {
        for (int round = 0; round < 50; round++) { if (OpenClipboard(window)) return; Thread.Sleep(20); }
        throw new Exception("the clipboard stays busy");
    }
    // Exactly these bytes, whether they make sense or not.
    public static void Put(uint format, byte[] bytes) {
        IntPtr memory = Memory(bytes);
        Open(IntPtr.Zero);
        EmptyClipboard();
        SetClipboardData(format, memory);
        CloseClipboard();
    }
    public static void Hold(int milliseconds) { Open(IntPtr.Zero); Thread.Sleep(milliseconds); CloseClipboard(); }

    static readonly System.Collections.Generic.List<Procedure> slow = new System.Collections.Generic.List<Procedure>();
    // Milliseconds that others had to wait for the clipboard at a time.
    public static long LongestHold(int milliseconds) {
        var all = System.Diagnostics.Stopwatch.StartNew();
        long free = 0, longest = 0;
        while (all.ElapsedMilliseconds < milliseconds) {
            if (OpenClipboard(IntPtr.Zero)) { CloseClipboard(); free = all.ElapsedMilliseconds; }
            longest = Math.Max(longest, all.ElapsedMilliseconds - free);
            Thread.Sleep(5);
        }
        return longest;
    }
    // Copies a text, promises another format and ends without keeping the promise.
    public static void PutAndEnd(string text, uint promised, int wait) {
        IntPtr window = CreateWindowExW(0, "STATIC", "", 0, 0, 0, 0, 0, IntPtr.Zero, IntPtr.Zero, IntPtr.Zero, IntPtr.Zero);
        Open(window);
        EmptyClipboard();
        SetClipboardData(13, Memory(System.Text.Encoding.Unicode.GetBytes(text + "\0")));
        if (promised != 0) SetClipboardData(promised, IntPtr.Zero);
        CloseClipboard();
        Message message;
        for (int left = wait; left > 0; left -= 10) { PeekMessageW(out message, IntPtr.Zero, 0, 0, 1); Thread.Sleep(10); }
        DestroyWindow(window);
    }
    // Only gives the text when somebody asks, and takes its time. Before that it is busy.
    public static void PutSlowly(int wait, int busy) {
        // Kept for as long as windows may call it.
        slow.Add((window, message, w, l) => {
            if (message != 0x305) return DefWindowProcW(window, message, w, l);
            Thread.Sleep(wait);
            SetClipboardData(13, Memory(System.Text.Encoding.Unicode.GetBytes("slow text " + wait + "\0")));
            return IntPtr.Zero;
        });
        string name = "Slow" + slow.Count;
        var thread = new Thread(() => {
            var type = new Class { Run = slow[slow.Count - 1], Name = name };
            RegisterClassW(ref type);
            IntPtr window = CreateWindowExW(0, name, "", 0, 0, 0, 0, 0, IntPtr.Zero, IntPtr.Zero, IntPtr.Zero, IntPtr.Zero);
            Open(window);
            EmptyClipboard();
            SetClipboardData(13, IntPtr.Zero);
            CloseClipboard();
            Thread.Sleep(busy);
            Message message;
            while (GetMessageW(out message, IntPtr.Zero, 0, 0) > 0) DispatchMessageW(ref message);
        });
        thread.IsBackground = true;
        thread.Start();
    }
}
'@

function Start-Following {
    $start = [Diagnostics.ProcessStartInfo]::new("$PWD\target\release\examples\follow.exe", "$PWD\follow.txt")
    $start.RedirectStandardInput = $true
    $start.UseShellExecute = $false
    $script:follow = [Diagnostics.Process]::Start($start)
    $script:seen = 0
}
function Get-Log { @(Get-Content "$PWD\follow.txt" -Encoding utf8 -ErrorAction Ignore) }
# What was reported since the last call. Gives reports the time to arrive.
function Get-New($Wait = 700) {
    Start-Sleep -Milliseconds $Wait
    $lines = Get-Log
    $new = @($lines | Select-Object -Skip $script:seen)
    $script:seen = $lines.Count
    $new
}
function Get-Reports($Wait = 700) { @(Get-New $Wait | Where-Object { $_ -notmatch '^did ' }) }
function Send-Command($Line) {
    $bytes = [Text.Encoding]::UTF8.GetBytes("$Line`n")
    $follow.StandardInput.BaseStream.Write($bytes, 0, $bytes.Length)
    $follow.StandardInput.BaseStream.Flush()
}
function Copy-Data($Parts) {
    $data = New-Object Windows.Forms.DataObject
    foreach ($name in $Parts.Keys) { $data.SetData($name, $Parts[$name]) }
    [Windows.Forms.Clipboard]::SetDataObject($data, $true)
}
function Copy-Text($Text) { [Windows.Forms.Clipboard]::SetText($Text) }
function New-Stream([byte[]] $Bytes) { , [IO.MemoryStream]::new($Bytes) }

$root = "$env:RUNNER_TEMP\copies"
New-Item -ItemType Directory "$root\a folder" -Force | Out-Null
Set-Content "$root\ünïcode.txt" 'content'

Copy-Text 'copied before the start'
Start-Following
Check 'the clipboard can be followed' (Wait-Until 10 { (Get-Log) -contains 'ready' })
$first = Get-New
Check 'what was copied before stays out' (@($first).Count -eq 1) "$first"

Copy-Text 'plain text'
$reports = Get-Reports
Check 'text arrives once' ("$reports" -eq 'text 10 "plain text"') "$reports"
# .NET copies in two steps, and gives up if something keeps it from the second one.
$canvases = foreach ($number in 1..20) {
    $canvas = New-Object Drawing.Bitmap (1500 + $number), 1000
    $brush = [Drawing.Graphics]::FromImage($canvas)
    $brush.Clear([Drawing.Color]::Teal)
    $brush.Dispose()
    $canvas
}
function Measure-Copies($Name, $Pause, $Copy, $Expected) {
    $failures, $missing, $slowest, $latest = 0, 0, 0, 0
    foreach ($number in 1..20) {
        $watch = [Diagnostics.Stopwatch]::StartNew()
        try { & $Copy $number } catch { $failures++; $problem = "$_" }
        $slowest = [Math]::Max($slowest, $watch.ElapsedMilliseconds)
        if ($Pause -or $number -eq 20) {
            $pattern = & $Expected $number
            if (-not (Wait-Until 5 { "$((Get-Log)[-1])" -like $pattern })) { $missing++ }
            $latest = [Math]::Max($latest, $watch.ElapsedMilliseconds)
        }
    }
    Write-Host "${Name}: the slowest copy took $slowest ms, the slowest report $latest ms"
    Check "$Name never fails" ($failures -eq 0) "$failures of 20: $problem"
    Check "$Name arrives" ($missing -eq 0) "$missing are missing"
    Get-New | Out-Null
}
$copyPicture = { param($number) [Windows.Forms.Clipboard]::SetImage($canvases[$number - 1]) }
$copyText = { param($number) [Windows.Forms.Clipboard]::SetDataObject("number $number", $true) }
Measure-Copies 'copying pictures' $true $copyPicture { param($number) "picture $(1500 + $number)x1000 *" }
Measure-Copies 'copying texts' $true $copyText { param($number) "text * `"number $number`"" }
Measure-Copies 'copying many pictures' $false $copyPicture { param($number) "picture $(1500 + $number)x1000 *" }
Measure-Copies 'copying many texts' $false $copyText { param($number) "text * `"number $number`"" }

Copy-Text 'https://github.com/a?b=ü'
$reports = Get-Reports
Check 'a link arrives as it is' ("$reports" -eq 'text 25 "https://github.com/a?b=ü"') "$reports"
Copy-Text ('x' * 1100000)
Check 'text that is too long is left out' (@(Get-Reports).Count -eq 0)

$list = New-Object Collections.Specialized.StringCollection
"$root\a folder", "$root\ünïcode.txt" | ForEach-Object { $list.Add($_) | Out-Null }
[Windows.Forms.Clipboard]::SetFileDropList($list)
$reports = Get-Reports
Check 'files arrive' ("$reports" -eq "files $root\a folder|$root\ünïcode.txt") "$reports"

$picture = New-Object Drawing.Bitmap 400, 200
$canvas = [Drawing.Graphics]::FromImage($picture)
$canvas.Clear([Drawing.Color]::FromArgb(255, 200, 30, 10))
$canvas.FillRectangle([Drawing.Brushes]::Blue, 200, 100, 200, 100)
$canvas.Dispose()
[Windows.Forms.Clipboard]::SetImage($picture)
$reports = Get-Reports
$expected = 'picture 400x200 preview 160x80 from [200, 30, 10, 255] to [0, 0, 255, 255]'
Check 'a picture arrives with its colours' ("$reports" -eq $expected) "$reports"
$stream = [IO.MemoryStream]::new()
$picture.Save($stream, [Drawing.Imaging.ImageFormat]::Png)
Copy-Data @{ PNG = $stream }
$reports = Get-Reports
Check 'a PNG arrives too' ("$reports" -eq $expected) "$reports"

# Private copies.
$zero = [byte[]](0, 0, 0, 0)
Copy-Data @{ UnicodeText = 'secret 1'; ExcludeClipboardContentFromMonitorProcessing = (New-Stream $zero) }
Check 'a copy that no monitor should see is left out' (@(Get-Reports).Count -eq 0)
Copy-Data @{ UnicodeText = 'secret 2'; 'Clipboard Viewer Ignore' = (New-Stream $zero) }
Check 'a copy that viewers should ignore is left out' (@(Get-Reports).Count -eq 0)
Copy-Data @{ UnicodeText = 'secret 3'; CanIncludeInClipboardHistory = (New-Stream $zero) }
Check 'a copy that no history should keep is left out' (@(Get-Reports).Count -eq 0)
Copy-Data @{ UnicodeText = 'allowed'; CanIncludeInClipboardHistory = (New-Stream ([byte[]](1, 0, 0, 0))) }
$reports = Get-Reports
Check 'a copy that a history may keep arrives' ("$reports" -eq 'text 7 "allowed"') "$reports"


# Windows takes back what a program only promised once the program ends, also a private mark.
function Get-Number($Format) { [Windows.Forms.DataFormats]::GetFormat($Format).Id }
$marks = 'ExcludeClipboardContentFromMonitorProcessing', 'Clipboard Viewer Ignore', 'CanIncludeInClipboardHistory'
foreach ($wait in 60, 600) {
    foreach ($mark in $marks * 2) { [Board]::PutAndEnd("secret $wait", (Get-Number $mark), $wait); Start-Sleep -Milliseconds 350 }
    $reports = Get-Reports
    Check "a private copy stays private when its program ends after $wait ms" (@($reports).Count -eq 0) "$reports"
    [Board]::PutAndEnd("last words $wait", (Get-Number 'Something else'), $wait)
    $reports = Get-Reports
    Check "other copies arrive once if it ends after $wait ms" ("$reports" -match "^text \d+ `"last words $wait`"$") "$reports"
}
[Board]::PutAndEnd('kept', 0, 600)
[Board]::Put(13, [Text.Encoding]::Unicode.GetBytes("new`0"))
$reports = Get-Reports
Check 'and what comes after it is new' ("$reports" -eq 'text 4 "kept" text 3 "new"') "$reports"

# Broken data.
$png = [Windows.Forms.DataFormats]::GetFormat('PNG').Id
$random = [Random]::new(7)
foreach ($format in 15, 8, 17, $png) {
    foreach ($size in 1, 4, 20, 41, 125, 3000) {
        $bytes = [byte[]]::new($size)
        $random.NextBytes($bytes)
        if ($size -ge 41) { [BitConverter]::GetBytes([int]40).CopyTo($bytes, 0) }
        [Board]::Put($format, $bytes)
        # Long enough to be looked at.
        Start-Sleep -Milliseconds 260
    }
}
$reports = Get-Reports 700
Check 'broken data is left out' (@($reports).Count -eq 0 -and -not $follow.HasExited) "$reports"

[Board]::Put(13, [Text.Encoding]::Unicode.GetBytes("held for a while`0"))
[Board]::Hold(350)
$reports = Get-Reports 900
Check 'a busy clipboard only delays it' ("$reports" -eq 'text 16 "held for a while"') "$reports"

[Board]::PutSlowly(1500, 0)
Start-Sleep -Milliseconds 500
Send-Command 'nothing'
$new = Get-New 300
Check 'a slow program does not freeze this one' ("$new" -eq 'did nothing') "$new"
$reports = Get-Reports 1800
Check 'and its text arrives in the end, once' ("$reports" -eq 'text 14 "slow text 1500"') "$reports"

[Board]::PutSlowly(0, 1500)
$hold = [Board]::LongestHold(1400)
Check 'a program that is busy is not waited for' ($hold -lt 100) "$hold ms"
$reports = Get-Reports 1200
Check 'and its text arrives in the end too' ("$reports" -eq 'text 11 "slow text 0"') "$reports"

# The way back.
Copy-Text 'something else'
Get-New | Out-Null
Send-Command 'text put back ü 🎉'
$reports = Get-Reports 700
Check 'what is put back is not reported' (@($reports).Count -eq 0) "$reports"
Check 'and is on the clipboard' ([Windows.Forms.Clipboard]::GetText() -eq 'put back ü 🎉') ([Windows.Forms.Clipboard]::GetText())
Send-Command "files $root\ünïcode.txt|$root\a folder"
$reports = Get-Reports 700
$back = @([Windows.Forms.Clipboard]::GetFileDropList())
Check 'files go back' ("$reports" -eq '' -and "$back" -eq "$root\ünïcode.txt $root\a folder") "$reports $back"
$effect = [Windows.Forms.Clipboard]::GetDataObject().GetData('Preferred DropEffect')
Check 'as copies' ($effect -and $effect.ReadByte() -eq 1)
New-Item -ItemType Directory "$root\target" -Force | Out-Null
(New-Object -ComObject Shell.Application).Namespace("$root\target").Self.InvokeVerb('paste')
Check 'Explorer can paste them' (Wait-Until 10 { (Test-Path "$root\target\ünïcode.txt") -and (Test-Path "$root\target\a folder") })
Check 'and leaves the originals' (Test-Path "$root\ünïcode.txt")

[Windows.Forms.Clipboard]::SetImage($picture)
Get-New | Out-Null
Send-Command 'last'
$reports = Get-Reports 900
$data = [Windows.Forms.Clipboard]::GetDataObject()
$formats = $data.GetFormats()
Check 'a picture goes back in both forms' ("$reports" -eq '' -and $formats -contains 'PNG' -and $formats -contains 'Format17') "$reports $formats"
$back = [Windows.Forms.Clipboard]::GetImage()
function Get-Colours($Of) { if ($Of) { (10, 10), (390, 190) | ForEach-Object { $Of.GetPixel($_[0], $_[1]).ToArgb() -band 0xFFFFFF } } }
Check 'and other programs can paste it' ($back.Width -eq 400 -and "$(Get-Colours $back)" -eq "$(Get-Colours $picture)") "$(Get-Colours $back)"
Copy-Text 'and on it goes'
$reports = Get-Reports
Check 'copies still arrive after that' ("$reports" -eq 'text 14 "and on it goes"') "$reports"

# Turned off and on again.
Send-Command 'off'
Start-Sleep -Milliseconds 300
Copy-Text 'while it is off'
Check 'nothing arrives while it is off' (@(Get-Reports).Count -eq 0)
[Board]::PutSlowly(1, 0)
Start-Sleep -Milliseconds 300
Send-Command 'on'
Start-Sleep -Milliseconds 500
Check 'nor afterwards' (@(Get-Reports).Count -eq 0)
$text = [Windows.Forms.Clipboard]::GetText()
$reports = Get-Reports
Check 'nor when somebody pastes it' ($text -eq 'slow text 1' -and @($reports).Count -eq 0) "$text $reports"
Copy-Text 'on again'
$reports = Get-Reports
Check 'it can be turned on again' ("$reports" -eq 'text 8 "on again"') "$reports"

Send-Command 'seal'
Wait-Until 20 { "$(Get-Log)" -match 'sealed 32 MB' } | Out-Null
$line = "$(Get-Reports)"
Write-Host $line
Check 'data can be sealed and opened again' ($line -match 'the same: true')
$follow.Refresh()
Write-Host ('memory after all that: {0:N0} MB, processor time {1:N1} s' -f ($follow.PrivateMemorySize64 / 1MB), $follow.TotalProcessorTime.TotalSeconds)
Check 'the watcher is still running' (-not $follow.HasExited)
$follow.StandardInput.Close()
Check 'and ends when it should' ($follow.WaitForExit(5000))
