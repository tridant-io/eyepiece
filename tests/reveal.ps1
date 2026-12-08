# reveal, pressed for real: the one check the end-to-end test leaves out, because it puts an explorer window in front
# of whoever is at the pc. a player of its own is put in front, reveal is pressed in its tab's menu and then at the
# foot of the browser's metadata column, and each time explorer must come to the front on the clip's folder with the
# clip selected.
#   powershell -NoProfile -ExecutionPolicy Bypass -File tests\reveal.ps1 [-Exe path\to\eyepiece.exe] [-Clip some.mov]
# it takes the front for about five seconds a case and closes the explorer windows it opened. the pointer and the
# keyboard are not borrowed, but for one press of alt, which is what lets the player's window come forward. exits 0
# when every check holds, 2 when a case could not run. it does not make explorer slow: what the player says of a slow one is `cargo test`'s.
param([string]$Exe = (Join-Path (Split-Path $PSScriptRoot -Parent) 'target\release\eyepiece.exe'),
    [string]$Clip = (Join-Path $PSScriptRoot 'media\h264_320.mp4'))
$ErrorActionPreference = 'Stop'
Add-Type @'
using System; using System.Runtime.InteropServices; using System.Text;
public static class EyepieceReveal {
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
  [DllImport("user32.dll")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr c);
  [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int w, int ht, uint flags);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr extra);
}
'@
[void][EyepieceReveal]::SetThreadDpiAwarenessContext([IntPtr](-4))
# posted input and settings of its own, as the end-to-end test has them: the owner's player and settings are left
# alone, and nothing is heard. one folder for every run, so runs do not pile folders up
$env:EYEPIECE_POSTED_POINTER = '1'
$env:APPDATA = Join-Path $env:TEMP 'eyepiece-reveal'
New-Item -ItemType Directory -Force (Join-Path $env:APPDATA 'eyepiece') | Out-Null
Set-Content -LiteralPath (Join-Path $env:APPDATA 'eyepiece\settings.txt') -Value 'mute = on', 'play_on_open = off', "browser_folder = $env:APPDATA"
$env:EYEPIECE_CACHE = Join-Path $env:APPDATA 'os-cache'
$env:EYEPIECE_INSTANCE = "reveal-$PID"

$Clip = (Resolve-Path -LiteralPath $Clip).Path
$folder = Split-Path $Clip -Parent
$name = Split-Path $Clip -Leaf
$shell = New-Object -ComObject Shell.Application
$failed = 0; $skipped = 0
function Confirm-That([string]$what, [bool]$holds, [string]$detail = '') {
    if ($holds) { Write-Host "ok    $what" } else { Write-Host "FAIL  ${what}: $detail"; $script:failed++ }
}
# the pointer, in the design's pixels. a negative place counts from the right or the bottom edge of the picture area
function Get-Place([double]$x, [double]$y) {
    $c = New-Object EyepieceReveal+RECT; [void][EyepieceReveal]::GetClientRect($script:h, [ref]$c)
    $scale = [EyepieceReveal]::GetDpiForWindow($script:h) / 96.0
    $px = if ($x -lt 0) { $c.R + $x * $scale } else { $x * $scale }
    $py = if ($y -lt 0) { $c.B + $y * $scale } else { $y * $scale }
    [IntPtr][int64](([int]$py -shl 16) -bor ([int]$px -band 0xffff))
}
function Click-At([double]$x, [double]$y, [switch]$Right) {
    $at = Get-Place $x $y
    $down, $up, $held = if ($Right) { 0x204, 0x205, 0x8002 } else { 0x201, 0x202, 0x8001 }
    [void][EyepieceReveal]::PostMessage($script:h, 0x200, [IntPtr]0x8000, $at); Start-Sleep -Milliseconds 350
    [void][EyepieceReveal]::PostMessage($script:h, $down, [IntPtr]$held, $at); Start-Sleep -Milliseconds 60
    [void][EyepieceReveal]::PostMessage($script:h, $up, [IntPtr]0x8000, $at); Start-Sleep -Milliseconds 300
}
# explorer's windows on the clip's folder: which window, and what is selected in it
function Get-Shown {
    foreach ($w in $shell.Windows()) {
        try { if ($w.Document.Folder.Self.Path -eq $folder) { [pscustomobject]@{ Window = $w; Handle = [IntPtr]$w.HWND; Selected = @($w.Document.SelectedItems() | ForEach-Object { $_.Name }) } } } catch { }
    }
}
# a tab's menu has its rows 24 high from 13 under its corner: reload, show in browser, reveal, copy path
function Get-TabRow([int]$n) { 16 + 13 + 24 * ($n + 0.5) }

function Test-Reveal([string]$what, [scriptblock]$press) {
    $before = @(Get-Shown | ForEach-Object { $_.Handle })
    $script:p = Start-Process $Exe -ArgumentList "`"$Clip`"" -PassThru
    $script:h = [IntPtr]::Zero
    foreach ($i in 1..100) { Start-Sleep -Milliseconds 100; $script:p.Refresh(); if ($script:p.MainWindowHandle -ne [IntPtr]::Zero) { $script:h = $script:p.MainWindowHandle; break } }
    if ($script:h -eq [IntPtr]::Zero) { throw 'the player opened no window' }
    # the design's own size, whatever the clip's: a small clip's window has no room for the metadata column
    $scale = [EyepieceReveal]::GetDpiForWindow($script:h) / 96.0
    [void][EyepieceReveal]::SetWindowPos($script:h, [IntPtr]::Zero, 0, 0, [int](1180 * $scale), [int](720 * $scale), 0x0006)
    Start-Sleep -Milliseconds 1000
    try {
        # windows lets a window come forward for whoever had the last key: a press of alt is one
        [EyepieceReveal]::keybd_event(0x12, 0, 0, [UIntPtr]::Zero); [EyepieceReveal]::keybd_event(0x12, 0, 2, [UIntPtr]::Zero)
        [void][EyepieceReveal]::SetForegroundWindow($script:h); Start-Sleep -Milliseconds 400
        if ([EyepieceReveal]::GetForegroundWindow() -ne $script:h) { Write-Host "skip  ${what}: the player could not be put in front, so nothing is known of explorer's place"; $script:skipped++; return }
        & $press
        $clock = [Diagnostics.Stopwatch]::StartNew(); $shown = $null
        while ($clock.ElapsedMilliseconds -lt 5000 -and -not $shown) {
            $shown = Get-Shown | Where-Object { $_.Handle -eq [EyepieceReveal]::GetForegroundWindow() -and $_.Selected -contains $name } | Select-Object -First 1
            if (-not $shown) { Start-Sleep -Milliseconds 50 }
        }
        $took = $clock.ElapsedMilliseconds
        $there = @(Get-Shown | ForEach-Object { "$($_.Handle): $($_.Selected -join ', ')" }) -join ' | '
        Confirm-That "$what brings explorer to the front on the clip's folder, the clip selected (in $took ms)" ([bool]$shown) "after 5 s explorer's windows on the folder were [$there], none of them in front with $name selected"
    } finally {
        Get-Shown | Where-Object { $before -notcontains $_.Handle } | ForEach-Object { $_.Window.Quit() }
        [void]$script:p.CloseMainWindow(); if (-not $script:p.WaitForExit(3000)) { $script:p.Kill() }
    }
}

Test-Reveal 'reveal, in a tab''s menu,' { Click-At 60 16 -Right; Click-At 150 (Get-TabRow 2) }
# show in browser lays the browser over the clip in the clip's folder with its card picked; the card's actions are at
# the foot of the metadata column, 316 wide: open then reveal, from 15 in, 44.4 and 57.6 wide with 6 between
Test-Reveal 'reveal, at the foot of the browser''s metadata column,' { Click-At 60 16 -Right; Click-At 150 (Get-TabRow 1); Start-Sleep -Milliseconds 1500; Click-At (-316 + 15 + 44.4 + 6 + 28.8) -24.5 }

if ($failed) { Write-Host "$failed failed"; exit 1 }
# a case that could not run is not a pass: windows refused the front, most often to a hand on the keyboard. run it again
if ($skipped) { Write-Host "$skipped not run"; exit 2 }
Write-Host 'all ok'
