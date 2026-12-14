# end to end: starts the real program on tiny clips, drives it with real window messages and checks what it says.
#   powershell -NoProfile -ExecutionPolicy Bypass -File tests\e2e.ps1 [-Exe path\to\eyepiece.exe]
# windows open for a few seconds each. exits 0 when every check holds. needs a desktop session and a gpu with a
# video decoder (the h.264 and hevc checks require hardware decoding).
# not covered here: dropping a file on the window.
param([string]$Exe = (Join-Path (Split-Path $PSScriptRoot -Parent) 'target\release\eyepiece.exe'))
$ErrorActionPreference = 'Stop'
Add-Type @'
using System; using System.Runtime.InteropServices; using System.Text;
public static class EyepieceE2e {
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int w, int ht, uint flags);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int how);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
  [DllImport("user32.dll")] public static extern IntPtr GetClassLongPtrW(IntPtr h, int index);
  [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr h, ref POINT p);
  [DllImport("dwmapi.dll")] public static extern int DwmGetWindowAttribute(IntPtr h, int attr, out RECT r, int size);
  [StructLayout(LayoutKind.Sequential)] public struct POINT { public int X, Y; }
  [DllImport("user32.dll")] public static extern bool IsZoomed(IntPtr h);
  [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h);
  [DllImport("user32.dll")] public static extern int GetWindowLong(IntPtr h, int index);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowEx(IntPtr parent, IntPtr after, string cls, string title);
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
}
'@
# what the window shows, asked of the window itself (PrintWindow: its own picture, not the screen's)
Add-Type -ReferencedAssemblies System.Drawing @'
using System; using System.Drawing; using System.Runtime.InteropServices;
public static class EyepiecePicture {
  [DllImport("user32.dll")] static extern bool PrintWindow(IntPtr h, IntPtr dc, uint flags);
  [DllImport("user32.dll")] static extern bool GetClientRect(IntPtr h, out Rect r);
  [StructLayout(LayoutKind.Sequential)] struct Rect { public int L, T, R, B; }
  // pixels of bright text (every channel over 200) in a part of the window's picture area; with `any`, pixels that are
  // not near black (a channel over 60)
  public static int Bright(IntPtr h, int x0, int y0, int x1, int y1, bool any) {
    Rect c; GetClientRect(h, out c);
    using (var bmp = new Bitmap(c.R, c.B)) {
      using (var g = Graphics.FromImage(bmp)) { var dc = g.GetHdc(); PrintWindow(h, dc, 3); g.ReleaseHdc(dc); }
      int n = 0;
      for (int y = Math.Max(0, y0); y < Math.Min(c.B, y1); y++)
        for (int x = Math.Max(0, x0); x < Math.Min(c.R, x1); x++) { var p = bmp.GetPixel(x, y); if (any ? Math.Max(p.R, Math.Max(p.G, p.B)) > 60 : Math.Min(p.R, Math.Min(p.G, p.B)) > 200) n++; }
      return n;
    }
  }
  // the colors of a part of the window's picture area, row by row, so a later look can tell what changed there
  public static int[] Pixels(IntPtr h, int x0, int y0, int x1, int y1) {
    Rect c; GetClientRect(h, out c);
    using (var bmp = new Bitmap(c.R, c.B)) {
      using (var g = Graphics.FromImage(bmp)) { var dc = g.GetHdc(); PrintWindow(h, dc, 3); g.ReleaseHdc(dc); }
      var all = new System.Collections.Generic.List<int>();
      for (int y = Math.Max(0, y0); y < Math.Min(c.B, y1); y++)
        for (int x = Math.Max(0, x0); x < Math.Min(c.R, x1); x++) all.Add(bmp.GetPixel(x, y).ToArgb());
      return all.ToArray();
    }
  }
  // the longest run of bright pixels (every channel over 200) along row y: a white outline's width there
  public static int LongestBright(IntPtr h, int y) {
    Rect c; GetClientRect(h, out c);
    using (var bmp = new Bitmap(c.R, c.B)) {
      using (var g = Graphics.FromImage(bmp)) { var dc = g.GetHdc(); PrintWindow(h, dc, 3); g.ReleaseHdc(dc); }
      int best = 0, n = 0;
      if (y < 0 || y >= c.B) return 0;
      for (int x = 0; x < c.R; x++) { var p = bmp.GetPixel(x, y); if (Math.Min(p.R, Math.Min(p.G, p.B)) > 200) { if (++n > best) best = n; } else n = 0; }
      return best;
    }
  }
  // going left from x along row y, the right end of the first run of at least `run` near-white pixels, or -1
  public static int RunLeft(IntPtr h, int x, int y, int run) {
    Rect c; GetClientRect(h, out c);
    using (var bmp = new Bitmap(c.R, c.B)) {
      using (var g = Graphics.FromImage(bmp)) { var dc = g.GetHdc(); PrintWindow(h, dc, 3); g.ReleaseHdc(dc); }
      int n = 0;
      for (int i = Math.Min(x, c.R - 1); i >= 0; i--) { var p = bmp.GetPixel(i, y); if (Math.Min(p.R, Math.Min(p.G, p.B)) > 215) { if (++n >= run) return i + run - 1; } else n = 0; }
      return -1;
    }
  }
  // the first row from the top with a pixel of bright text between x0 and x1, or -1
  public static int FirstBright(IntPtr h, int x0, int y0, int x1, int y1) {
    Rect c; GetClientRect(h, out c);
    using (var bmp = new Bitmap(c.R, c.B)) {
      using (var g = Graphics.FromImage(bmp)) { var dc = g.GetHdc(); PrintWindow(h, dc, 3); g.ReleaseHdc(dc); }
      for (int y = Math.Max(0, y0); y < Math.Min(c.B, y1); y++)
        for (int x = Math.Max(0, x0); x < Math.Min(c.R, x1); x++) { var p = bmp.GetPixel(x, y); if (Math.Min(p.R, Math.Min(p.G, p.B)) > 200) return y; }
      return -1;
    }
  }
}
'@
# the window is measured and pointed at in its own pixels, whatever the display's scale: a shell that knows nothing of
# the scale (windows powershell is one) is told the window's size in pixels of 96 to the inch, and windows multiplies
# the places it posts by the scale. on a display at 150% a place counted from the left then landed half as far again,
# and one counted from the right or the bottom nowhere near (seen 2026-11-27). -4 is per monitor, version 2
[void][EyepieceE2e]::SetThreadDpiAwarenessContext([IntPtr](-4))
# the controls are driven by posted input, not the real pointer and keyboard: the player is told, so it listens only
# to pointer messages that carry the tests' mark (0x8000) and to keys with no scan code, and takes what is held with
# a key (1 shift, 2 alt, 4 control) from the message. a person using the machine meanwhile does not disturb it
$env:EYEPIECE_POSTED_POINTER = '1'
# the player keeps its settings under APPDATA. the tests give it a folder of their own, so every run starts from the
# defaults and the owner's own settings are left alone
$env:APPDATA = Join-Path $env:TEMP "eyepiece-e2e-$PID"
# and muted, so nothing the tests play is heard. the browser starts in that folder too: a new tab then shows nothing
# of the owner's, and makes no pictures of it. files open paused, so each check finds the frame it expects; one check
# below runs on the default, which plays a file as it opens
New-Item -ItemType Directory -Force (Join-Path $env:APPDATA 'eyepiece') | Out-Null
Set-Content -LiteralPath (Join-Path $env:APPDATA 'eyepiece\settings.txt') -Value 'mute = on', 'play_on_open = off', "browser_folder = $env:APPDATA"
# the browser's pictures are kept in the os cache folder. the tests name a folder of their own to stand for it, so
# nothing they make lands in the owner's cache
$env:EYEPIECE_CACHE = Join-Path $env:APPDATA 'os-cache'
$previews = Join-Path $env:EYEPIECE_CACHE 'eyepiece\cache\previews'
# one player per user: a launch hands its file to a player already running. players started with the same
# EYEPIECE_INSTANCE find each other and no other, so these never hand a file to one of the owner's
$env:EYEPIECE_INSTANCE = "e2e-$PID"
# an export's nvidia encoder has the driver make a compute cache under APPDATA, which is the tests' folder: without
# this it left an empty NVIDIA\ComputeCache there, with it none (2026-11-27)
$env:CUDA_CACHE_DISABLE = '1'
$script:failed = 0
# the display's pixels for one of the design's: 1 at 100%, 1.5 at 150%
function Get-Scale { [EyepieceE2e]::GetDpiForWindow($script:h) / 96.0 }
# the picture area in the display's own pixels, which the player's zoom and its saved view are counted in
function Get-Client { $c = New-Object EyepieceE2e+RECT; [void][EyepieceE2e]::GetClientRect($script:h, [ref]$c); $c }
# a count of the design's pixels, as many of the display's: an area grows with the square of the scale
function Get-Area([double]$n) { $n * [math]::Pow((Get-Scale), 2) }
# the window's size, as SetWindowPos took it at 100%: in the design's pixels, scaled, so the picture area has the room
# it has at 100% whatever the display's scale
function Set-Size([int]$w, [int]$ht) { [void][EyepieceE2e]::SetWindowPos($script:h, [IntPtr]::Zero, 0, 0, [int]($w * (Get-Scale)), [int]($ht * (Get-Scale)), 0x0006) }
# the zooms = and shift + wheel step through (LADDER in src\view.rs), with the fit among them. a zoom counts the
# display's pixels for one of the picture's, so a fit, and the stops after it, follow the scale: a 64 x 64 clip in a
# 640 x 360 window fits at 562.5% at 100% and at 843.75% at 150%. a picture's fit in the picture area as it is now
function Get-Fit([int]$w, [int]$ht) { $c = Get-Client; [math]::Min([double]$c.R / $w, [double]$c.B / $ht) }
# the zoom so many stops in from another
function Get-Stop([double]$from, [int]$stops, [double]$fit) {
    $ladder = @(0.125, 0.25, 0.5, 1, 2, 3, 4, 6, 8, 12, 16, 24, 32, 64) + $fit | Sort-Object
    for ($i = 0; $i -lt $stops; $i++) { $from = @($ladder | Where-Object { $_ -gt $from * 1.001 })[0] }
    $from
}
# a zoom from 100% up as the title says it: whole percents, a half rounded up as the player rounds it
function Format-Zoom([double]$zoom) { [math]::Round($zoom * 100, [MidpointRounding]::AwayFromZero) }
# the pointer, in the design's pixels. a negative place counts from the right or the bottom edge of the picture area
function Get-Place([double]$x, [double]$y) {
    $c = Get-Client
    $scale = Get-Scale
    $px = if ($x -lt 0) { $c.R + $x * $scale } else { $x * $scale }
    $py = if ($y -lt 0) { $c.B + $y * $scale } else { $y * $scale }
    [IntPtr][int64](([int]$py -shl 16) -bor ([int]$px -band 0xffff))
}
function Move-Pointer([double]$x, [double]$y) { [void][EyepieceE2e]::PostMessage($script:h, 0x200, [IntPtr]0x8000, (Get-Place $x $y)); Start-Sleep -Milliseconds 350 }
# a click: the pointer goes there, the controls come up, the button goes down and up. -Again clicks where the pointer
# already is, with no wait. -Ctrl holds control with it, which the button's messages carry as the system's do (8)
function Click-At([double]$x, [double]$y, [switch]$Again, [switch]$Ctrl) {
    $at = Get-Place $x $y; $held = if ($Ctrl) { 8 } else { 0 }
    if (-not $Again) { [void][EyepieceE2e]::PostMessage($script:h, 0x200, [IntPtr]0x8000, $at); Start-Sleep -Milliseconds 350 }
    [void][EyepieceE2e]::PostMessage($script:h, 0x201, [IntPtr](0x8001 -bor $held), $at); Start-Sleep -Milliseconds 60
    [void][EyepieceE2e]::PostMessage($script:h, 0x202, [IntPtr](0x8000 -bor $held), $at)
    if (-not $Again) { Start-Sleep -Milliseconds 200 }
}
# two quick clicks in one place
function DoubleClick-At([double]$x, [double]$y) {
    $at = Get-Place $x $y
    [void][EyepieceE2e]::PostMessage($script:h, 0x200, [IntPtr]0x8000, $at); Start-Sleep -Milliseconds 350
    foreach ($i in 1, 2) { [void][EyepieceE2e]::PostMessage($script:h, 0x201, [IntPtr]0x8001, $at); Start-Sleep -Milliseconds 40; [void][EyepieceE2e]::PostMessage($script:h, 0x202, [IntPtr]0x8000, $at); Start-Sleep -Milliseconds 40 }
    Start-Sleep -Milliseconds 200
}
# a right click: the pointer goes there, the right button goes down and up
function RightClick-At([double]$x, [double]$y) {
    $at = Get-Place $x $y
    [void][EyepieceE2e]::PostMessage($script:h, 0x200, [IntPtr]0x8000, $at); Start-Sleep -Milliseconds 350
    [void][EyepieceE2e]::PostMessage($script:h, 0x204, [IntPtr]0x8002, $at); Start-Sleep -Milliseconds 60
    [void][EyepieceE2e]::PostMessage($script:h, 0x205, [IntPtr]0x8000, $at); Start-Sleep -Milliseconds 200
}
# a drag: the button goes down at one place, the pointer moves there with it held, and it comes up at the other.
# -Shift presses shift halfway, as a key of its own with no scan code (1 is shift held), and lets it go after the
# release; the messages after it carry it, as the system's do (4 is shift)
function Drag-On([double]$x0, [double]$y0, [double]$x1, [double]$y1, [switch]$Shift) {
    $held = 0
    Move-Pointer $x0 $y0
    [void][EyepieceE2e]::PostMessage($script:h, 0x201, [IntPtr]0x8001, (Get-Place $x0 $y0)); Start-Sleep -Milliseconds 100
    foreach ($t in 0.25, 0.5, 0.75, 1) {
        [void][EyepieceE2e]::PostMessage($script:h, 0x200, [IntPtr](0x8001 -bor $held), (Get-Place ($x0 + ($x1 - $x0) * $t) ($y0 + ($y1 - $y0) * $t))); Start-Sleep -Milliseconds 100
        if ($Shift -and $t -eq 0.5) { [void][EyepieceE2e]::PostMessage($script:h, 0x100, [IntPtr]0x10, [IntPtr]1); $held = 4; Start-Sleep -Milliseconds 100 }
    }
    [void][EyepieceE2e]::PostMessage($script:h, 0x202, [IntPtr](0x8000 -bor $held), (Get-Place $x1 $y1)); Start-Sleep -Milliseconds 300
    if ($Shift) { [void][EyepieceE2e]::PostMessage($script:h, 0x101, [IntPtr]0x10, [IntPtr]0); Start-Sleep -Milliseconds 100 }
}
# bright text between two corners of the window, in the design's pixels as Get-Place takes them; with -Any, what is not
# near black
function Get-Bright([double]$x0, [double]$y0, [double]$x1, [double]$y1, [switch]$Any) {
    $a = (Get-Place $x0 $y0).ToInt64(); $b = (Get-Place $x1 $y1).ToInt64()
    [EyepiecePicture]::Bright($script:h, [int]($a -band 0xffff), [int]($a -shr 16), [int]($b -band 0xffff), [int]($b -shr 16), $Any.IsPresent)
}
# the colors between two corners of the window, in the design's pixels, and how many of them differ between two looks
function Get-Pixels([double]$x0, [double]$y0, [double]$x1, [double]$y1) {
    $a = (Get-Place $x0 $y0).ToInt64(); $b = (Get-Place $x1 $y1).ToInt64()
    , [EyepiecePicture]::Pixels($script:h, [int]($a -band 0xffff), [int]($a -shr 16), [int]($b -band 0xffff), [int]($b -shr 16))
}
function Get-Changed([int[]]$before, [int[]]$after) { @(0..($before.Count - 1) | Where-Object { $before[$_] -ne $after[$_] }).Count }
# the first line of bright text from the top between two corners, in the design's pixels, or -1
function Get-FirstBright([double]$x0, [double]$y0, [double]$x1, [double]$y1) {
    $a = (Get-Place $x0 $y0).ToInt64(); $b = (Get-Place $x1 $y1).ToInt64()
    $y = [EyepiecePicture]::FirstBright($script:h, [int]($a -band 0xffff), [int]($a -shr 16), [int]($b -band 0xffff), [int]($b -shr 16))
    if ($y -lt 0) { -1 } else { $y / (Get-Scale) }
}
function Get-Height { (Get-Client).B / (Get-Scale) }
function Get-Width { (Get-Client).R / (Get-Scale) }
function Get-Title { $s = New-Object Text.StringBuilder 512; [void][EyepieceE2e]::GetWindowText($script:h, $s, 512); $s.ToString() }
function Send-Key([int]$vk, [int]$times = 1, [int]$with = 0) { foreach ($i in 1..$times) { [void][EyepieceE2e]::PostMessage($script:h, 0x100, [IntPtr]$vk, [IntPtr]$with); Start-Sleep -Milliseconds 200 } }
function Send-Char([string]$text) { foreach ($c in $text.ToCharArray()) { [void][EyepieceE2e]::PostMessage($script:h, 0x102, [IntPtr][int]$c, [IntPtr]0); Start-Sleep -Milliseconds 80 } }
function Confirm-That([string]$what, [bool]$holds, [string]$detail = '') {
    if ($holds) { Write-Host "ok    $what" } else { Write-Host "FAIL  ${what}: $detail"; $script:failed++ }
}
# the title is set by another thread: it must come to satisfy the test within five seconds (a busy machine is slow)
function Wait-Title([string]$what, [scriptblock]$test, [string]$wanted) {
    foreach ($i in 1..50) { if (& $test (Get-Title)) { Write-Host "ok    $what"; return }; Start-Sleep -Milliseconds 100 }
    Confirm-That $what $false "the title is '$(Get-Title)', wanted $wanted"
}
function Assert-Title([string]$what, [string]$pattern) { Wait-Title $what { param($t) $t -match $pattern }.GetNewClosure() "/$pattern/" }
# the clip is open on exactly this frame, nothing about it could not be shown, and (when asked) it is decoded this way
function Assert-Frame([string]$what, [int]$frame, [int]$count, [string]$decoded = '') {
    $start = [regex]::Escape($script:name) + " . $frame / $count . "
    Wait-Title $what { param($t) $t -match "^$start" -and $t -match 'fps( . \d+ late)?$' -and ($decoded -eq '' -or $t -match ", $decoded . ") }.GetNewClosure() "frame $frame of $count, no fault$(if ($decoded) { ", $decoded" })"
}
function Start-Player([string]$clip) {
    # with no clip the player starts on the browser
    $more = @{}; $script:name = 'eyepiece'
    if ($clip) { $script:name = Split-Path $clip -Leaf; $more.ArgumentList = "`"$clip`"" }
    $script:p = Start-Process $Exe @more -PassThru
    $script:h = [IntPtr]::Zero
    foreach ($i in 1..100) { Start-Sleep -Milliseconds 100; $script:p.Refresh(); if ($script:p.MainWindowHandle -ne [IntPtr]::Zero) { $script:h = $script:p.MainWindowHandle; break } }
    if ($script:h -eq [IntPtr]::Zero) { throw 'the player opened no window' }
}
function Stop-Player {
    [void]$script:p.CloseMainWindow()
    if ($script:p.WaitForExit(3000)) { Confirm-That "$($script:name) closes cleanly" ($script:p.ExitCode -eq 0) "exit code $($script:p.ExitCode)" }
    else { Confirm-That "$($script:name) closes cleanly" $false 'still running after 3 s'; $script:p.Kill() }
}
function Get-Cpu { $script:p.Refresh(); $script:p.TotalProcessorTime.TotalSeconds }
# where the browser's main area begins while its path is deeper than fits: it keeps its 360 (beside the metadata
# column's 316 with -Meta), and the columns have the rest, which is never less than the path's last two, 168 each
function Get-MainLeft([switch]$Meta) { [math]::Max(150 + 2 * 168, (Get-Width) - 360 - $(if ($Meta) { 316 } else { 0 })) }
# true while the window has its frame: false in fullscreen
function Test-Framed { ([EyepieceE2e]::GetWindowLong($script:h, -16) -band 0x40000) -ne 0 }
# the middle of the picture area
function Get-Middle { ((Get-Width) / 2), ((Get-Height) / 2) }

$media = Join-Path $PSScriptRoot 'media'

# ---- a file opens playing unless the settings say otherwise (the owner's ask, 2026-11-24). the title is left alone
# during play, so it still names no clip a second after the clip came; space stops it, and the title then does
$settings = Join-Path $env:APPDATA 'eyepiece\settings.txt'
Set-Content -LiteralPath $settings -Value 'mute = on', "browser_folder = $env:APPDATA"
Start-Player (Join-Path $media 'h264_64.mp4')
Start-Sleep -Milliseconds 1500
Confirm-That 'by default a file opens playing' ((Get-Title) -eq 'eyepiece') "the title is '$(Get-Title)'"
Send-Key 0x20; Start-Sleep -Milliseconds 500
Confirm-That 'and space stops it' ((Get-Title) -match '^h264_64\.mp4 . \d+ / 12') "the title is '$(Get-Title)'"
Stop-Player
Set-Content -LiteralPath $settings -Value 'mute = on', 'play_on_open = off', "browser_folder = $env:APPDATA"
# ---- hap: our own lane, and everything about the window
Start-Player (Join-Path $media 'hapq_64.mov')
Assert-Title 'hap q opens on frame 0 and reads the file exactly' '^hapq_64\.mov . 0 / 3 . 64 . 64 . hap q . 59.94 fps$'
# the window's class carries the icon linked into the exe (-14 is GCLP_HICON): what the taskbar shows for it
Confirm-That 'the window carries the program''s icon' ([EyepieceE2e]::GetClassLongPtrW($script:h, -14) -ne [IntPtr]::Zero) 'the window''s class has no icon'
# round the picture area, what is seen of the window (9 is DWMWA_EXTENDED_FRAME_BOUNDS) is the system's line and
# no more, the same on every side: the program asks for it in black, so nothing of the window is bare. with the
# line on three sides only and no color asked for, a window behind showed through a pixel's width of this one
$seen = New-Object EyepieceE2e+RECT; $area = New-Object EyepieceE2e+RECT; $corner = New-Object EyepieceE2e+POINT
[void][EyepieceE2e]::DwmGetWindowAttribute($script:h, 9, [ref]$seen, 16); [void][EyepieceE2e]::GetClientRect($script:h, [ref]$area); [void][EyepieceE2e]::ClientToScreen($script:h, [ref]$corner)
$line = ($corner.X - $seen.L), ($corner.Y - $seen.T), ($seen.R - $corner.X - $area.R), ($seen.B - $corner.Y - $area.B)
Confirm-That 'the line round the picture area is the same on every side' (($line | Select-Object -Unique).Count -eq 1 -and $line[0] -le 2) "at the left, top, right, bottom: $($line -join ', ') px"
Send-Key 0x47; Assert-Frame 'G steps forward' 1 3
Send-Key 0x27; Assert-Frame 'right arrow steps forward' 2 3
Send-Key 0x47; Assert-Frame 'a step past the end stays on the last frame' 2 3
Send-Key 0x46; Assert-Frame 'F steps back' 1 3
Send-Key 0x24; Assert-Frame 'home goes to the first frame' 0 3
Send-Key 0x23; Assert-Frame 'end goes to the last frame' 2 3
# the wheel: one notch toward the user is one frame forward, away is one back
Send-Key 0x24
[void][EyepieceE2e]::PostMessage($script:h, 0x20A, [IntPtr](-120 * 65536 + 0x8000), [IntPtr]0); Assert-Frame 'a wheel notch toward the user steps forward' 1 3
[void][EyepieceE2e]::PostMessage($script:h, 0x20A, [IntPtr](120 * 65536 + 0x8000), [IntPtr]0); Assert-Frame 'a wheel notch away steps back' 0 3
# zoom. the pointer is put in the middle of the window, over the middle of the 64 x 64 picture
$mid = Get-Middle
Move-Pointer $mid[0] $mid[1]
Send-Key 0x31; Assert-Title '1 is 1:1, and the title names the pixel under the pointer with its values' ' . 100% . x 32 y 32 . \d+ \d+ \d+$'
[void][EyepieceE2e]::PostMessage($script:h, 0x20A, [IntPtr](120 * 65536 + 0x8004), [IntPtr]0); Assert-Title 'shift + wheel zooms in one stop, about the pointer' ' . 200% . x 32 y 32 . '
# the navigator: zoomed in past the window (as many stops on as that takes: six, to 1200% at 100%, where 64 pixels are
# 768 of the window's 640; seven, to 1600%, at 150%, where the window is 960 of the display's pixels), a plan of the
# picture stands at the lower left, 112 square for this one, its foot 62 above the window's while the bar is up. a
# press near its upper left corner brings that corner of the picture as near the middle as it goes: half the window's
# width and height in the picture's pixels. at 1200% at 100% the window shows 53 by 30 of them, so the middle is then
# at 26, 15
$fit = Get-Fit 64 64; $c = Get-Client; $far = 2; $stops = 0
while (64 * $far -le [math]::Max($c.R, $c.B)) { $far = Get-Stop $far 1 $fit; $stops++ }
$half = [math]::Ceiling($c.R / $far / 2), [math]::Ceiling($c.B / $far / 2)
Send-Key 0xBB $stops
Move-Pointer $mid[0] $mid[1]; Assert-Title 'zoomed far in, the middle of the picture stays under the middle of the window' " . $(Format-Zoom $far)% . x 32 y 32 . "
Click-At 16 -168; Move-Pointer $mid[0] $mid[1]
Wait-Title 'a press in the navigator brings that part of the picture to the middle' { param($t) $t -match ' x (\d+) y (\d+) ' -and [int]$Matches[1] -le $half[0] -and [int]$Matches[2] -le $half[1] } "x $($half[0]) y $($half[1]) or less"
Send-Key 0x30; Assert-Frame '0 fits the picture again' 0 3
# the bar, from the right: fullscreen, sound, screenshots, metadata and the view (30 wide each), then the zoom, the speed
# and the loop by name.
# a menu stands over its own button, its right edge 4 past the button's. the zoom menu's choices are 181 up from the
# bottom, 1:1 the second of five; its field is 143 up
Click-At -203 -32; Click-At -346 -181; Assert-Title 'the zoom menu''s 1:1 choice' ' . 100%'
Click-At -219 -143; Send-Key 0x41 1 4; Send-Char '250'; Send-Key 0x0D; Assert-Title 'a zoom typed into the menu''s field' ' . 250%'
# 1600% at 100%, and as much more as the scale: the picture's pixels are then as large in the window at any scale, and
# an eighth of the window is 5 of them
$typed = [int](1600 * (Get-Scale))
Click-At -219 -143; Send-Key 0x41 1 4; Send-Char "$typed"; Send-Key 0x0D; Send-Key 0x1B
Move-Pointer $mid[0] $mid[1]; Assert-Title "escape closes the menu; at $typed% the middle of the picture is still under the middle of the window" " . $typed% . x 32 y 32 . "
Send-Key 0x25 1 2; Assert-Title 'alt + left moves the picture right by an eighth of the window' " . $typed% . x 2\d y 32 . "
Send-Key 0x30; Assert-Frame '0 fits the picture' 0 3
# a digit the player has no key for (3), typed by its key right after a key that types nothing (home), reaches the
# field: the character of one press is never taken for the command before it. the field holds the fit's whole percent,
# 563 at 100%, and what is typed goes in before it. the field takes no more than 6400%, the ladder's top
Send-Key 0x24; Click-At -203 -32; Click-At -219 -143; Send-Key 0x33; Send-Key 0x0D
Assert-Title 'a digit typed after a key that types nothing reaches the zoom field' " . $([math]::Min([int]"3$(Format-Zoom $fit)", 6400))%"
Send-Key 0x1B; Send-Key 0x30; Move-Pointer $mid[0] $mid[1]; Assert-Frame '0 fits the picture again' 0 3

# speed, loop and loop analysis, by key
# - and = zoom; with shift they step the speed
$next = Format-Zoom (Get-Stop $fit 1 $fit)
Send-Key 0xBB; Assert-Title "= zooms in one stop: from fit, $($fit * 100)%, to $next%" " . $next% . x 32 y 32 . "
Send-Key 0xBD; Assert-Frame '- zooms out one stop, back to fit' 0 3
Send-Key 0xBB 1 1; Assert-Title 'shift + = is one stop faster' ' . 1\.5.$'
Send-Key 0x08; Assert-Frame 'backspace is 1x again' 0 3
Send-Key 0x52; Assert-Title 'R turns looping off' ' . loop off$'
Send-Key 0x52; Assert-Frame 'and on again' 0 3
# three frames: the round is the last frame, the seam, the first frame
Send-Key 0x41; Assert-Title 'A starts loop analysis on the frame before the seam' '^hapq_64\.mov . 2 / 3 . .* . loop analysis$'
Send-Key 0x47; Assert-Title 'a step crosses the seam to the first frame' '^hapq_64\.mov . 0 / 3 . .* . loop analysis$'
Send-Key 0x41; Assert-Frame 'A leaves loop analysis' 0 3
# and by pointer: the speed menu's 2x is the fourth of five choices, 122 up; the loop menu's off is the first of two
Click-At -256 -32; Click-At -323 -122; Assert-Title 'the speed menu''s 2x choice' ' . 2.$'
Send-Key 0x1B; Send-Key 0x08; Assert-Frame 'backspace is 1x again, with the menu closed' 0 3
Click-At -302 -32; Click-At -463 -181; Assert-Title 'the loop menu''s off choice' ' . loop off$'
Click-At -511 -143; Assert-Title 'the loop menu''s switch starts loop analysis' ' . loop analysis$'
Click-At -511 -143; Click-At -343 -181; Send-Key 0x1B; Send-Key 0x24; Assert-Frame 'the switch again, then the one choice: looping as before' 0 3

# the view: guides, the look, one channel
Send-Key 0x44; Assert-Title 'D shows the grid' ' . grid$'
Send-Key 0x43; Assert-Title 'C shows the center lines and circle' ' . grid . center$'
Send-Key 0x44; Send-Key 0x43; Assert-Frame 'and both go away' 0 3
Send-Key 0x48; Move-Pointer $mid[0] $mid[1]; Send-Key 0x31
Assert-Title 'H mirrors: the pixel named is the file''s, from its other side' ' . mirrored . 100% . x 31 y 32 . '
Send-Key 0x48; Assert-Frame 'H again shows the picture as the file has it, fitted' 0 3
Send-Key 0x51; Assert-Title 'Q turns it a quarter' ' . rotated 90.$'
Send-Key 0x56; Assert-Title 'V flips it' ' . flipped . rotated 90.$'
Send-Key 0x56; Send-Key 0x51 3; Assert-Frame 'three more quarters and it is upright' 0 3
# the view menu: the channels are 126 up from the bottom, r the second of five; mirror is the first button, 86 up
Click-At -151 -32; Click-At -314 -126; Assert-Title 'the view menu''s r choice shows red alone' ' . red only$'
Click-At -362 -126; Click-At -347 -86; Assert-Title 'rgb again, and the mirror button' ' . mirrored$'
Click-At -347 -86; Send-Key 0x1B; Assert-Frame 'the mirror button again' 0 3

# the keys (fig. 21). a button's tooltip names what it does and its key, a moment after the pointer rests on it, in a
# chip over the bar: for the play button from its left edge, in the black beside the picture
$tip = 48, -90, 130, -58
Move-Pointer 300 150; Start-Sleep -Milliseconds 900
$before = Get-Bright @tip
Move-Pointer 95 -32; Start-Sleep -Milliseconds 900
Confirm-That 'resting on the play button brings its tooltip' ($before -eq 0 -and (Get-Bright @tip) -gt 0) "bright pixels: $before before, $(Get-Bright @tip) after"
Click-At -256 -32; Move-Pointer 95 -32; Start-Sleep -Milliseconds 900
Confirm-That 'no tooltip while a menu is open' ((Get-Bright @tip) -eq 0) "bright pixels: $(Get-Bright @tip)"
Send-Key 0x1B
# ? (shift + slash) opens help on its keys page (fig. 39), a panel in the middle of the window: in this 640 x 360 one,
# the window less 16 each side under the strip, 16 to 624 across and 48 to 344 down. a press outside it closes it and
# does nothing else: a double click on the picture beside it, 8 in from the left, does not fill the display
Send-Key 0xBF 1 1; DoubleClick-At 8 $mid[1]; Start-Sleep -Milliseconds 500
Confirm-That 'a double click beside the help panel only closes it' (Test-Framed) "framed: $(Test-Framed)"
# the panel is read by its sidebar, at its left, which is in the black beside the picture: of its pages the one that
# is up, keys, is the only bright type there (the others, its heading and the version are dim)
$band = 24, 70, 120, 120
Move-Pointer 300 150; Start-Sleep -Milliseconds 300
$before = Get-Bright @band
Send-Key 0xBF 1 1
Confirm-That '? opens help on its keys page' ($before -eq 0 -and (Get-Bright @band) -gt 0) "bright pixels: $before before, $(Get-Bright @band) with it"
Send-Key 0x1B
Confirm-That 'esc closes it' ((Get-Bright @band) -eq 0) "bright pixels: $(Get-Bright @band)"
Assert-Frame 'and leaves the player as it was' 0 3
# control + , opens settings, read the same way: its first page, general, is the bright one in the sidebar
Send-Key 0xBC 1 4
Confirm-That 'control + , opens settings' ((Get-Bright @band) -gt 0) "bright pixels: $(Get-Bright @band)"
Send-Key 0xBC 1 4
Confirm-That 'and control + , again closes it' ((Get-Bright @band) -eq 0) "bright pixels: $(Get-Bright @band)"
# esc closes help before it leaves fullscreen
Send-Key 0x50; Start-Sleep -Milliseconds 500; Send-Key 0xBF 1 1; Send-Key 0x1B; Start-Sleep -Milliseconds 300
Confirm-That 'esc over help in fullscreen closes help and stays fullscreen' (-not (Test-Framed)) "framed: $(Test-Framed)"
Send-Key 0x1B; Start-Sleep -Milliseconds 500
Confirm-That 'and the next esc leaves fullscreen' (Test-Framed) "framed: $(Test-Framed)"
# a right click on the picture opens every command, at the pointer, in two columns under a field that has the keys:
# what is typed finds the commands that say it. choosing a row does what its key does. "mirror" leaves one row, its
# middle 81 under the menu's top at the pointer (13 to the field, which is 26 high, 10 after it, the section's name 16
# and 4, half a 24-high row)
Set-Size 900 700; Start-Sleep -Milliseconds 300
RightClick-At 120 100
Confirm-That 'a right click opens the menu and chooses nothing' (Test-Framed) "framed: $(Test-Framed)"
Assert-Frame 'and the picture is as it was' 0 3
Move-Pointer 200 200
foreach ($i in 1..40) { [void][EyepieceE2e]::PostMessage($script:h, 0x20A, [IntPtr](-120 * 65536 + 0x8000), [IntPtr]0); Start-Sleep -Milliseconds 20 }
Start-Sleep -Milliseconds 1000
Assert-Frame 'the wheel over the menu turns its list and does not scrub' 0 3
Send-Char 'mirror'; Start-Sleep -Milliseconds 500
Click-At 200 181; Click-At 200 181 -Again; Start-Sleep -Milliseconds 500
Assert-Title 'the mirror row its field finds mirrors the picture' ' . mirrored$'
Confirm-That 'and a click at once on the picture under it makes no double click: the window keeps its frame' (Test-Framed) "framed: $(Test-Framed)"
Send-Key 0x48; Assert-Frame 'H shows it as the file has it again' 0 3
# the click after esc is one on the picture, which plays; a second pauses, and home goes back
RightClick-At 120 100; Send-Key 0x1B; Click-At 200 181; Click-At 200 181
Confirm-That 'esc closes the menu: a click where the row was chooses nothing' ((Get-Title) -notmatch 'mirrored') "the title is '$(Get-Title)'"
Send-Key 0x24; Assert-Frame 'and home is the first frame again' 0 3

# fullscreen: the frame goes and the picture area is a whole display; escape puts the window back
$before = Get-Width
# with the pointer on the bar, so the controls are up as it begins
Move-Pointer 200 -32; Start-Sleep -Milliseconds 300
Send-Key 0x50; Start-Sleep -Milliseconds 500
Confirm-That 'P fills the display' ((-not (Test-Framed)) -and (Get-Width) -gt $before) "framed: $(Test-Framed), width $(Get-Width)"
Confirm-That 'and takes the controls away as it does: the bar''s row is bare' ((Get-Bright 40 -42 150 -22) -eq 0) "bright pixels in the bar's row: $(Get-Bright 40 -42 150 -22)"
Send-Key 0x47; Assert-Frame 'it still steps in fullscreen' 1 3
Send-Key 0x1B; Start-Sleep -Milliseconds 500
Confirm-That 'escape puts the window back as it was' ((Test-Framed) -and (Get-Width) -eq $before) "framed: $(Test-Framed), width $(Get-Width), was $before"
Send-Key 0x24; Assert-Frame 'and it still steps' 0 3
# a double click anywhere on the picture does the same
DoubleClick-At $mid[0] $mid[1]; Start-Sleep -Milliseconds 500
Confirm-That 'a double click on the picture fills the display' (-not (Test-Framed)) "framed: $(Test-Framed)"
$fullMid = Get-Middle
DoubleClick-At $fullMid[0] $fullMid[1]; Start-Sleep -Milliseconds 500
Confirm-That 'and another puts the window back as it was' ((Test-Framed) -and (Get-Width) -eq $before) "framed: $(Test-Framed), width $(Get-Width), was $before"

# the window changes size: the renderer has to follow and keep answering
Set-Size 900 700; Start-Sleep -Milliseconds 300
Send-Key 0x47; Assert-Frame 'still steps after the window is resized' 1 3
[void][EyepieceE2e]::ShowWindow($script:h, 3); Start-Sleep -Milliseconds 400
Send-Key 0x47; Assert-Frame 'still steps when maximized' 2 3
[void][EyepieceE2e]::ShowWindow($script:h, 9); Start-Sleep -Milliseconds 400
Send-Key 0x46; Assert-Frame 'still steps when restored' 1 3
# playing while minimized: no display to wait for, so the loop must pace itself and not spin a core
Send-Key 0x20
[void][EyepieceE2e]::ShowWindow($script:h, 6); Start-Sleep -Milliseconds 500
$before = Get-Cpu; Start-Sleep -Seconds 2; $used = (Get-Cpu) - $before
Confirm-That 'playing while minimized does not spin a core' ($used -lt 0.5) "used $([math]::Round($used, 2)) s of cpu in 2 s"
[void][EyepieceE2e]::ShowWindow($script:h, 9); Start-Sleep -Milliseconds 400
Send-Key 0x20
Assert-Title 'plays and pauses on a real frame, none unshowable' '^hapq_64\.mov . [0-2] / 3 . 64 . 64 . hap q . 59.94 fps( . \d+ late)?$'
# standing still in front, the window draws every 50 ms to keep the graphics card at its clocks (`AWAKE_EVERY`,
# src\player.rs; the owner took the cost, 2026-11-28): a little cpu, 0.16 s in 2 s on tec-b4a. minimized, none
$before = Get-Cpu; Start-Sleep -Seconds 2; $used = (Get-Cpu) - $before
Confirm-That 'standing still in front keeps the card awake on a little cpu' ($used -lt 0.4) "used $([math]::Round($used, 2)) s of cpu in 2 s"
[void][EyepieceE2e]::ShowWindow($script:h, 6); Start-Sleep -Milliseconds 500
$before = Get-Cpu; Start-Sleep -Seconds 2; $used = (Get-Cpu) - $before
Confirm-That 'standing still minimized uses no cpu' ($used -lt 0.05) "used $([math]::Round($used, 2)) s of cpu in 2 s"
[void][EyepieceE2e]::ShowWindow($script:h, 9); Start-Sleep -Milliseconds 400
# what is kept between runs: the grid, switched on, is there when the player starts again
Send-Key 0x44; Assert-Title 'the grid is on' ' . grid$'
Stop-Player
Start-Player (Join-Path $media 'hapq_64.mov')
Assert-Title 'the grid is kept between runs' '^hapq_64\.mov . 0 / 3 . .* . grid$'
Send-Key 0x44; Assert-Frame 'and switched off again' 0 3
Stop-Player

# ---- h.264 in hardware: key frames eight apart, frames stored out of display order
Start-Player (Join-Path $media 'h264_320.mp4')
Assert-Frame 'h.264 opens on frame 0, decoded by the gpu' 0 24 'hardware'
Send-Key 0x23; Assert-Frame 'h.264: end goes to the last frame' 23 24 'hardware'
Send-Key 0x46 8; Assert-Frame 'h.264: eight steps back, across a key frame' 15 24 'hardware'
Send-Key 0x47 2; Assert-Frame 'h.264: and forward again, across it' 17 24 'hardware'
Send-Key 0x24; Assert-Frame 'h.264: home goes to the first frame' 0 24 'hardware'
Send-Key 0x20; Start-Sleep -Milliseconds 1500; Send-Key 0x20
Assert-Title 'h.264 plays and pauses on a real frame, none unshowable' '^h264_320\.mp4 . \d+ / 24 . .*, hardware . 30 fps( . \d+ late)?$'
# the timebar's picture (fig. 04) while a clip with long groups plays, when no frame of it is read: the timebar strip's,
# made while the clip stood still. the window is tall, so the picture's place, 82 to 172 up from the bottom, is over
# black and not over the clip
Set-Size 640 900; Start-Sleep -Milliseconds 300
$picture = 250, -165, 390, -90
Move-Pointer 320 300; Start-Sleep -Milliseconds 300
$before = Get-Bright @picture -Any
Send-Key 0x20; Move-Pointer 320 -5; $during = Get-Bright @picture -Any; Send-Key 0x20
Confirm-That 'while a clip with long groups plays, the timebar shows a picture of its timebar strip' ($before -eq 0 -and $during -gt (Get-Area 2000)) "lit pixels: $before before, $during on the timebar"

# ---- the controls themselves, with a pointer: the bar's buttons, the timebar, the strip's close button.
# places are from the design: the row's buttons are 30 wide, 32 up from the bottom: the pin from 8, then first frame
# from 48 (the owner's word, 2026-11-25), previous frame, play and next frame; the timebar is the bottom edge
Send-Key 0x24; Assert-Frame 'back to the first frame for the pointer checks' 0 24
Click-At 159 -32; Assert-Frame 'the next-frame button steps forward' 1 24
Click-At 159 -32; Assert-Frame 'and again' 2 24
Click-At 95 -32; Assert-Frame 'the previous-frame button steps back' 1 24
Click-At 63 -32; Assert-Frame 'the first-frame button goes to the first frame' 0 24
# a quarter of the way along 24 frames is frame 6 (5.75, to the nearest frame)
Click-At ((Get-Width) * 0.25) -3; Assert-Frame 'a click on the timebar goes to that frame' 6 24
Click-At ((Get-Width) - 1) -3; Assert-Frame 'its right end is the last frame' 23 24
Click-At 0 -3; Assert-Frame 'its left end is the first' 0 24
# the play button: the clip is 24 frames and 0.8 s long. a third of a second of play ends inside it, past frame 0,
# however busy the machine is
Click-At 127 -32; Start-Sleep -Milliseconds 80; Click-At 127 -32 -Again
Wait-Title 'the play button plays, and pauses' { param($t) $t -match ' (\d+) / 24 ' -and [int]$Matches[1] -ge 1 } 'a frame past 0'
# a plain click on the picture plays, and another pauses (the owner's word): two clicks too far apart to be a double
# click, a third of a second of play between them
$m = Get-Middle
Send-Key 0x24; Assert-Frame 'home, for the click on the picture' 0 24
Click-At $m[0] $m[1]; Click-At $m[0] $m[1]
Wait-Title 'a click on the picture plays, and another pauses' { param($t) $t -match ' (\d+) / 24 ' -and [int]$Matches[1] -ge 1 } 'a frame past 0'
Confirm-That 'and two clicks apart are no double click: the window keeps its frame' (Test-Framed) "framed: $(Test-Framed)"
# the pin at the bar's far left keeps the controls up: the play button's mark is still drawn three seconds after
# the pointer came to rest on the picture, where without the pin the controls go after 2.4
$mark = 116, -42, 138, -22
Click-At 23 -32; Move-Pointer $m[0] $m[1]; Start-Sleep -Milliseconds 3200
Confirm-That 'pinned, the controls stay up while the pointer rests' ((Get-Bright @mark) -gt 0) "bright pixels of the play button: $(Get-Bright @mark)"
Click-At 23 -32; Move-Pointer $m[0] $m[1]; Start-Sleep -Milliseconds 3200
Confirm-That 'unpinned, they go again' ((Get-Bright @mark) -eq 0) "bright pixels of the play button: $(Get-Bright @mark)"
# shuttle: L runs forward and K stops; J runs backward. a third of a second ends inside the clip, off frame 0
Send-Key 0x24; Send-Key 0x4C; Start-Sleep -Milliseconds 100; Send-Key 0x4B
Wait-Title 'L plays forward, K stops' { param($t) $t -match ' (\d+) / 24 ' -and [int]$Matches[1] -ge 1 } 'a frame past 0'
Send-Key 0x24; Send-Key 0x4A; Start-Sleep -Milliseconds 100; Send-Key 0x4B
Wait-Title 'J plays backward, K stops' { param($t) $t -match ' (\d+) / 24 ' -and [int]$Matches[1] -ge 1 } 'a frame before the first, which is one near the end'
# with looping off, play stops on the last frame
Send-Key 0x24; Send-Key 0x52; Send-Key 0x20
Assert-Title 'with looping off, play stops by itself on the last frame' '^h264_320\.mp4 . 23 / 24 . .* . loop off$'
Send-Key 0x52; Send-Key 0x24; Assert-Frame 'looping on again' 0 24
# the strip's own window buttons, from the right: close, maximize, minimize, 40 wide each
Click-At -60 16; Start-Sleep -Milliseconds 400
Confirm-That 'the strip''s maximize button maximizes the window' ([EyepieceE2e]::IsZoomed($script:h)) 'the window is not maximized'
Send-Key 0x24; Assert-Frame 'maximized, it still answers' 0 24
Click-At -60 16; Start-Sleep -Milliseconds 400
Confirm-That 'and puts it back' (-not [EyepieceE2e]::IsZoomed($script:h)) 'the window is still maximized'
Click-At -100 16; Start-Sleep -Milliseconds 400
Confirm-That 'the strip''s minimize button minimizes the window' ([EyepieceE2e]::IsIconic($script:h)) 'the window is not minimized'
[void][EyepieceE2e]::ShowWindow($script:h, 9); Start-Sleep -Milliseconds 400
Send-Key 0x47; Assert-Frame 'brought back, it still answers' 1 24
# the close mark at the right end of the strip closes the window
Move-Pointer 100 100
Click-At -20 16
Confirm-That 'the strip''s close button closes the window' ($script:p.WaitForExit(3000) -and $script:p.ExitCode -eq 0) 'still running, or a bad exit code'
if (-not $script:p.HasExited) { $script:p.Kill() }

# ---- tabs: a clip, a new tab with the browser, round them, the browser over a clip, close and bring back
Start-Player (Join-Path $media 'h264_320.mp4')
Send-Key 0x47; Assert-Frame 'the clip is on frame 1' 1 24
Send-Key 0x4E; Assert-Title 'N opens a new tab: the browser, and no clip' '^eyepiece$'
Send-Key 0xDB; Assert-Frame '[ goes round to the clip, which is where it was' 1 24
# trim (the owner's keys, 2026-11-26): with shift, [ and ] are no tab keys. they set the trim's in and out at the frame
# on screen, and the clip stays up. loop one, which a clip opens with, then plays only the trim: from the first frame,
# outside it, play starts on its in frame, and wherever it is stopped it is inside the trim. without a trim, 0.3 s of
# this play ends near frame 9 of the 24 and 1.5 s near frame 21, neither from 16 to 19. shift + backspace clears it
Send-Key 0x47 15; Send-Key 0xDB 1 1
Assert-Title 'shift + [ sets the trim''s in point, and switches no tab' '^h264_320\.mp4 . 16 / 24 . .* fps . trim 16 to the end$'
Send-Key 0x47 3; Send-Key 0xDD 1 1
Assert-Title 'shift + ] sets its out point, on the frame it keeps' '^h264_320\.mp4 . 19 / 24 . .* fps . trim 16 to 19$'
foreach ($ms in 100, 1300) {
    Send-Key 0x24; Send-Key 0x20; Start-Sleep -Milliseconds $ms; Send-Key 0x20
    Wait-Title "loop one plays only the trim: stopped $($ms + 200) ms on, play is inside it" { param($t) $t -match ' (\d+) / 24 .* trim 16 to 19$' -and [int]$Matches[1] -ge 16 -and [int]$Matches[1] -le 19 } 'a frame from 16 to 19'
}
# the trim's markers are dragged along the timebar to move its points (the owner's ask, 2026-11-27). the timebar is as
# wide as the window, its track along the window's foot: frame f of the 24 is f / 23 of the way across. the out marker
# dragged from 19 to 22 moves the out point and nothing else: the clip stays on frame 0, where the same drag on the
# track would leave it on 22. a press on a marker alone moves nothing and goes nowhere, which is looked at once the
# title has had time to say otherwise; the in marker dragged past the out stops on it; and the track beside the
# markers still goes where it is pressed. with a trim set, home goes to its in frame (the owner's word, 2026-11-27):
# two shift + lefts, ten frames back each, take the clip to frame 0
function Get-Along([int]$frame) { (Get-Width) * $frame / 23 }
Send-Key 0x25 2 1
Drag-On (Get-Along 19) -5 (Get-Along 22) -5
Assert-Title 'the out marker dragged along the timebar moves the trim''s out point, and the clip stays on its frame' '^h264_320\.mp4 . 0 / 24 . .* trim 16 to 22$'
Click-At (Get-Along 16) -5; Start-Sleep -Milliseconds 500
Confirm-That 'a press on a marker alone moves nothing, and goes nowhere in the clip' ((Get-Title) -match '^h264_320\.mp4 . 0 / 24 . .* trim 16 to 22$') "the title is '$(Get-Title)'"
Drag-On (Get-Along 16) -5 (Get-Along 23) -5
Assert-Title 'the in marker dragged past the out stops on it' '^h264_320\.mp4 . 0 / 24 . .* trim 22 to 22$'
Click-At (Get-Along 10) -5
Assert-Title 'and the track beside the markers goes there as ever' '^h264_320\.mp4 . 10 / 24 . .* trim 22 to 22$'
Send-Key 0x08 1 1; Send-Key 0x24; Send-Key 0x47; Assert-Frame 'shift + backspace clears the trim' 1 24
Send-Key 0x4F; Assert-Title 'O lays the browser over the clip' ' . browser$'
Send-Key 0x1B; Assert-Frame 'escape takes it away again' 1 24
Send-Key 0xDD; Assert-Title '] goes round to the new tab' '^eyepiece$'
Send-Key 0x57 1 4; Assert-Frame 'control + W closes the tab that is up' 1 24
Send-Key 0x57 1 4; Assert-Title 'closing the last tab leaves an empty one, and the window stays' '^eyepiece$'
Send-Key 0x54 1 5; Assert-Frame 'control + shift + T brings the closed tab back on its frame' 1 24
# the strip: the clip's tab is as wide as its name and 40 more, and 16 for its back arrow (139 here), then the + that
# opens a new tab. the arrow is the tab's first 22, so a click at 60 is on its name
Click-At 155 16; Assert-Title 'the + opens a new tab' '^eyepiece$'
Click-At 60 16; Assert-Frame 'a click on a tab puts it up' 1 24
Click-At 125 16; Assert-Title 'the mark on the tab that is up closes it' '^eyepiece$'
Stop-Player

# ---- a tab's right-click menu (the owner's ask, 2026-11-27): its corner under the pointer, its rows 24 high from 13
# under it (reload, show in browser, reveal, copy path), then a rule of 9 and close, close others. the clip's tab is 139
# wide from the left, its back arrow 6 to 22 in. reload keeps the frame; with a new tab up, close others on the clip's
# tab leaves the clip, alone; copy path puts its path on the clipboard, which is put back after as above; show in
# browser (the owner's ask, 2026-12-02) lays the browser over the clip in the clip's folder, which the settings keep,
# and so does the tab's back arrow (the owner's ask, 2026-12-07). reveal is never pressed here: it would bring
# explorer up in front of whoever is using the machine
function Get-TabRow([int]$n) { 16 + 13 + 24 * ($n + 0.5) + $(if ($n -ge 4) { 9 } else { 0 }) }
$clip = Join-Path $media 'h264_320.mp4'
Start-Player $clip
Send-Key 0x47; Assert-Frame 'the clip is on frame 1, for its tab''s menu' 1 24
RightClick-At 60 16; Click-At 150 (Get-TabRow 0); Start-Sleep -Milliseconds 500
Assert-Frame 'reload, in the tab''s menu, keeps the frame' 1 24
Send-Key 0x4E; Assert-Title 'N opens a new tab, which is up' '^eyepiece$'
RightClick-At 60 16; Click-At 150 (Get-TabRow 5)
Assert-Frame 'close others, in the clip''s tab''s menu, closes the new tab and leaves the clip up' 1 24
Send-Key 0xDD; Start-Sleep -Milliseconds 500
Confirm-That 'and the clip''s is the only tab: ] stays on it' ((Get-Title) -match '^h264_320\.mp4 . 1 / 24 ') "the title is '$(Get-Title)'"
Add-Type -AssemblyName System.Windows.Forms
$held = [System.Windows.Forms.Clipboard]::GetDataObject()
$more = if ($held) { @($held.GetFormats() | Where-Object { $_ -notin 'System.String', 'UnicodeText', 'Text', 'OEMText', 'Locale' }) } else { @() }
if ($more.Count -eq 0) {
    $was = Get-Clipboard -Raw
    RightClick-At 60 16; Click-At 150 (Get-TabRow 3); Start-Sleep -Milliseconds 400
    $copied = Get-Clipboard -Raw
    if ($was) { Set-Clipboard -Value $was } else { [System.Windows.Forms.Clipboard]::Clear() }
    Confirm-That 'copy path, in a tab''s menu, copies its file''s path' ($copied -eq $clip) "the clipboard held '$copied'"
} else { Write-Host 'skip  copy path in a tab''s menu: the clipboard holds more than plain text, which this test would not put back' }
RightClick-At 60 16; Click-At 150 (Get-TabRow 1)
Assert-Title 'show in browser, in the tab''s menu, lays the browser over the clip' ' . browser$'
Send-Key 0x1B; Assert-Frame 'escape takes it away again' 1 24
Click-At 14 16; Assert-Title 'the back arrow at the tab''s left does as show in browser does' ' . browser$'
Send-Key 0x1B; Assert-Frame 'escape takes it away again' 1 24
Send-Key 0x1B; Assert-Title 'escape on the clip, with nothing else to close, does as the back arrow does' ' . browser$'
Stop-Player
$kept = Get-Content -LiteralPath (Join-Path $env:APPDATA 'eyepiece\settings.txt')
Confirm-That 'and the browser is in the clip''s folder' ($kept -contains "browser_folder = $media") "the settings say: $($kept -match 'browser_folder')"

# ---- 10-bit hevc in hardware: its key frames have pictures that are shown before them
Start-Player (Join-Path $media 'hevc10_320.mp4')
Assert-Frame 'hevc opens on frame 0, decoded by the gpu' 0 24 'hardware'
Send-Key 0x23; Assert-Frame 'hevc: end goes to the last frame' 23 24 'hardware'
Send-Key 0x46 9; Assert-Frame 'hevc: nine steps back, across a key frame' 14 24 'hardware'
Send-Key 0x24; Assert-Frame 'hevc: home goes to the first frame' 0 24 'hardware'
Stop-Player

# ---- a stream the gpu does not take (4:2:2, 10-bit): the same clip decodes in software
Start-Player (Join-Path $media 'h264_422_64.mp4')
Assert-Frame 'h.264 4:2:2 opens, decoded in software' 0 6 'software'
Send-Key 0x23; Assert-Frame 'h.264 4:2:2: end goes to the last frame' 5 6 'software'
Send-Key 0x46 3; Assert-Frame 'h.264 4:2:2: steps back across a key frame' 2 6 'software'
Stop-Player

# ---- prores: software, every frame stands alone
Start-Player (Join-Path $media 'prores_64.mov')
Assert-Frame 'prores opens, decoded in software' 0 4 'software'
Send-Key 0x23; Assert-Frame 'prores: end goes to the last frame' 3 4 'software'
Send-Key 0x46; Assert-Frame 'prores: a step back' 2 4 'software'
Stop-Player

# ---- dnx: software, every frame stands alone, in mov and in mxf (whose frames are counted on opening)
foreach ($clip in 'dnxhr_hqx_256.mov', 'dnxhr_lb_256.mxf') {
    Start-Player (Join-Path $media $clip)
    Assert-Frame "$clip opens, decoded in software" 0 3 'software'
    Send-Key 0x23; Assert-Frame "$($clip): end goes to the last frame" 2 3 'software'
    Send-Key 0x46; Assert-Frame "$($clip): a step back" 1 3 'software'
    Stop-Player
}
# one frame each: the title calls it a still
foreach ($clip in 'dnxhr444_rgb_256.mov', 'dnxhr444_act_rgb_256.mov', 'dnxhr444_act_rgb_256.mxf', 'dnxhr444_video_256.mxf', 'dnxhr444_mixed_256.mov') {
    Start-Player (Join-Path $media $clip)
    Assert-Title "$($clip): dnxhr 444 coded as rgb, or rgb and y'cbcr by turns, opens, decoded in software" "^$([regex]::Escape($clip)) . 0 / 1 . 256 . 144 . dnx, software . still$"
    Stop-Player
}

# ---- stills: a numbered run is one clip, opened on the frame of the file given; a frame with no file says so
Start-Player (Join-Path $media 'seq.0004.png')
Assert-Title 'one file of a numbered run opens the whole run, on its own frame' '^seq\.\[0001-0005\]\.png . 3 / 5 . 16 . 16 . png . 24 fps assumed$'
Send-Key 0x46; Assert-Title 'the frame with no file says so' ' . this frame cannot be shown: this frame.s file is missing$'
Send-Key 0x46; Assert-Title 'and the frames around it show' '^seq\.\[0001-0005\]\.png . 1 / 5 . .* . 1 could not be shown$'
# its rate (the owner's ask, 2026-11-26): the button left of the speed, narrow here ("24 fps"); its menu's 25 is the
# third of the first row of four, 204 up
Click-At -309 -32; Click-At -380 -204; Assert-Title 'a rate chosen on the bar is set for the sequence' '^seq\.\[0001-0005\]\.png . 1 / 5 . 16 . 16 . png . 25 fps set( . |$)'
Stop-Player
# and is that sequence's alone: the default for sequences stays as it was (the owner's word, 2026-11-26)
Confirm-That 'the default for sequences stays 24' ((Get-Content -LiteralPath $settings) -contains 'sequence_rate = 24') "settings: $((Get-Content -LiteralPath $settings | Select-String 'sequence_rate') -join ', ')"
Start-Player (Join-Path $media 'still_10bit.dpx')
$mid = Get-Middle
Move-Pointer $mid[0] $mid[1]; Send-Key 0x31
Assert-Title 'a lone still is one frame, and a 10-bit dpx gives its values on the 10-bit scale' '^still_10bit\.dpx . 0 / 1 . 16 . 16 . dpx . still . 100% . x 8 y 8 . 520 512 777$'
Stop-Player
Start-Player (Join-Path $media 'still_half.exr')
Assert-Title 'an exr opens' '^still_half\.exr . 0 / 1 . 16 . 16 . exr . still$'
Stop-Player

# ---- sound files (adr 0012): a tab of their own, counted in frames at the rate for sequences. a cover picture does
# not make an mp3 a video
Start-Player (Join-Path $media 'tone48_stereo.mp3')
Assert-Title 'an mp3 opens as a sound file, in frames at the rate for sequences' '^tone48_stereo\.mp3 . 0 / \d+ . 48 kHz . 2 ch . mp3( . length estimated)? . 24 fps assumed'
Send-Key 0x47; Assert-Title 'G steps it a frame' '^tone48_stereo\.mp3 . 1 / \d+ . '
Stop-Player
Start-Player (Join-Path $media 'tone48_cover.mp3')
Assert-Title 'an mp3 with a cover picture is a sound file all the same' '^tone48_cover\.mp3 . 0 / \d+ . 48 kHz . '
Stop-Player
Start-Player (Join-Path $media 'tone48_mono.wav')
Assert-Title 'a wav states its length exactly: 24 frames at 24' '^tone48_mono\.wav . 0 / 24 . 48 kHz . 1 ch . pcm . 24 fps assumed$'
Stop-Player
# ---- a video's meters (the owner's ask, 2026-12-06): very small ladders on the bar, just left of fullscreen, a ladder
# a channel with no scale, lit from the bottom. they light as the clip plays (muted, they still read what plays) and
# go dark when it stops, and the buttons beside them do not move or change. a click on them pins the meters' panel at
# the top right, 240 wide and 10 in, 34 under the chips' line: it is kept, the metadata panel stands to its left, its
# header drags it to a place that is kept and a double click there puts it back, a second click lets it go, and a view
# saved as shown is the same with it or without. the controls are pinned, so nothing comes or goes with the pointer,
# which rests in the middle of the picture
function Wait-File([string]$file) { foreach ($i in 1..50) { if (Test-Path -LiteralPath $file) { return $true }; Start-Sleep -Milliseconds 100 }; $false }
$was = Get-Content -LiteralPath $settings
$meterShots = Join-Path $env:APPDATA 'meter-shots'
New-Item -ItemType Directory $meterShots | Out-Null
Set-Content -LiteralPath $settings -Value 'mute = on', 'play_on_open = off', 'pin_controls = on', 'loop_file = one', "screenshot_folder = $meterShots"
# the ladders' box, at the middle of the button; the sound button and fullscreen either side; the panel's place, where
# the metadata panel stands left of it, and where the panel stands dragged 200 left and 60 down by its header
$bars = @(-66, -36, -44, -18); $mute = @(-102, -41, -72, -13); $full = @(-38, -41, -8, -13)
$panel = @(-248, 80, -12, 250); $beside = @(-620, 80, -270, 140); $dragged = @(-448, 140, -212, 310)
# the panel but for its left edge, where the shadow of the metadata panel beside it falls
$within = @(-208, 80, -12, 250)
Start-Player (Join-Path $media 'tone48_stereo.mov')
Assert-Frame 'a clip with sound is open, for its meters' 0 24
$mid = Get-Middle; Move-Pointer $mid[0] $mid[1]; Start-Sleep -Milliseconds 500
$quiet = Get-Bright @bars; $sides = (Get-Pixels @mute), (Get-Pixels @full); $before = Get-Pixels @panel; $there = Get-Pixels @dragged
Send-Key 0x20; Start-Sleep -Milliseconds 700
$loud = Get-Bright @bars; $moved = (Get-Changed $sides[0] (Get-Pixels @mute)) + (Get-Changed $sides[1] (Get-Pixels @full))
Send-Key 0x20; Send-Key 0x24; Start-Sleep -Milliseconds 3500
$fallen = Get-Bright @bars
Confirm-That 'the meters on the bar light as the clip plays, and go dark when it stops' ($quiet -eq 0 -and $loud -gt (Get-Area 20) -and $fallen -eq 0) "bright pixels in their box: $quiet still, $loud playing, $fallen stopped"
Confirm-That 'the buttons beside the meters do not move or change as they move' ($moved -eq 0) "$moved pixels changed"
Click-At -55 -32; Move-Pointer $mid[0] $mid[1]
$pinned = Get-Pixels @panel
Confirm-That 'a click on the meters pins their panel at the top right' ((Get-Changed $before $pinned) -gt (Get-Area 5000)) "$(Get-Changed $before $pinned) pixels changed there"
Stop-Player
Confirm-That 'the meters'' panel pinned is kept' ((Get-Content -LiteralPath $settings) -contains 'meters = on') "settings: $((Get-Content -LiteralPath $settings | Select-String 'meters') -join ', ')"
Start-Player (Join-Path $media 'tone48_stereo.mov')
Assert-Frame 'the clip opens again' 0 24
Move-Pointer $mid[0] $mid[1]; Start-Sleep -Milliseconds 1500
$up = Get-Pixels @panel; $upWithin = Get-Pixels @within
Confirm-That 'kept, the panel is up at once' ((Get-Changed $before $up) -gt (Get-Area 5000)) "$(Get-Changed $before $up) pixels changed there"
$asShown = Join-Path $meterShots 'tone48_stereo.f000000.view.png'
Send-Key 0x53 1 1
Confirm-That 'a view saved as shown with the panel up' (Wait-File $asShown) "no $asShown"
$left = Get-Pixels @beside
Send-Key 0x49; Start-Sleep -Milliseconds 400
Confirm-That 'I pins the metadata panel to the meters'' left, and the meters'' panel stays as it was' (((Get-Changed $left (Get-Pixels @beside)) -gt (Get-Area 2000)) -and ((Get-Changed $upWithin (Get-Pixels @within)) -eq 0)) "beside it $(Get-Changed $left (Get-Pixels @beside)) changed, in it $(Get-Changed $upWithin (Get-Pixels @within))"
Send-Key 0x49; Start-Sleep -Milliseconds 400
Drag-On -210 90 -410 150; Move-Pointer $mid[0] $mid[1]
$put = Get-Pixels @dragged
Confirm-That 'a drag on the panel''s header moves it' ((Get-Changed $there $put) -gt (Get-Area 5000)) "$(Get-Changed $there $put) pixels changed where it was put"
Stop-Player
Confirm-That 'where the panel was put is kept' ([bool]((Get-Content -LiteralPath $settings) -match '^meters_place = \d')) "settings: $((Get-Content -LiteralPath $settings | Select-String 'place') -join ', ')"
Start-Player (Join-Path $media 'tone48_stereo.mov')
Assert-Frame 'the clip opens a third time' 0 24
Move-Pointer $mid[0] $mid[1]; Start-Sleep -Milliseconds 1500
Confirm-That 'the panel comes up where it was put' ((Get-Changed $put (Get-Pixels @dragged)) -eq 0) "$(Get-Changed $put (Get-Pixels @dragged)) pixels differ from where it was put"
DoubleClick-At -410 150; Move-Pointer $mid[0] $mid[1]
Confirm-That 'a double click on its header puts it back' ((Get-Changed $up (Get-Pixels @panel)) -eq 0) "$(Get-Changed $up (Get-Pixels @panel)) pixels differ from its own place"
Click-At -55 -32; Move-Pointer $mid[0] $mid[1]
Confirm-That 'a second click lets the panel go' ((Get-Changed $before (Get-Pixels @panel)) -eq 0) "$(Get-Changed $before (Get-Pixels @panel)) pixels differ from before it was pinned"
$without = Join-Path $meterShots 'tone48_stereo.f000000.view (2).png'
Send-Key 0x53 1 1
Confirm-That 'the panel is never in a screenshot: the view as shown is the same with it and without' ((Wait-File $without) -and (Get-FileHash -LiteralPath $asShown).Hash -eq (Get-FileHash -LiteralPath $without).Hash) "$asShown and $without differ"
Stop-Player
Confirm-That 'the panel let go is kept' ((Get-Content -LiteralPath $settings) -contains 'meters = off') "settings: $((Get-Content -LiteralPath $settings | Select-String 'meters') -join ', ')"
Set-Content -LiteralPath $settings -Value $was
foreach ($made in $asShown, $without, $meterShots) {
    if (Test-Path -LiteralPath $made) { Write-Host "removing $made"; Remove-Item -LiteralPath $made }
}

# ---- screenshots: S saves the file's own frame, shift + S the view as shown, in the folder the settings name.
# the tests name a folder of their own, so nothing lands in the owner's pictures
$shots = Join-Path $env:APPDATA 'shots'
$settings = Join-Path $env:APPDATA 'eyepiece\settings.txt'
(Get-Content -LiteralPath $settings) -replace '^screenshot_folder *=.*$', "screenshot_folder = $shots" | Set-Content -LiteralPath $settings
# a png's width and height, from its header
function Get-PngSize([string]$file) { $b = [IO.File]::ReadAllBytes($file); "$($b[18] * 256 + $b[19]) x $($b[22] * 256 + $b[23])" }
Start-Player (Join-Path $media 'hapq_64.mov')
Assert-Frame 'the clip is open' 0 3
$frame = Join-Path $shots 'hapq_64.f000000.png'
Send-Key 0x53
Confirm-That 'S saves the file''s own frame, named for the clip and the frame, at the file''s size' ((Wait-File $frame) -and (Get-PngSize $frame) -eq '64 x 64') "no $frame of 64 x 64"
$view = Join-Path $shots 'hapq_64.f000000.view.png'
# in the display's own pixels, as the window shows it
$c = Get-Client; $window = "$($c.R) x $($c.B)"
Send-Key 0x53 1 1
Confirm-That 'shift + S saves the view as shown, at the window''s size' ((Wait-File $view) -and (Get-PngSize $view) -eq $window) "no $view of $window"
Send-Key 0x53
Confirm-That 'a second S never writes over the first: it gets a name of its own' (Wait-File (Join-Path $shots 'hapq_64.f000000 (2).png')) 'no second file'
Stop-Player
# first_frame = 1 in the settings file numbers frames from 1: the title's, and the name of a saved frame
@((Get-Content -LiteralPath $settings) | Where-Object { $_ -notmatch '^first_frame' }) + 'first_frame = 1' | Set-Content -LiteralPath $settings
Start-Player (Join-Path $media 'hapq_64.mov')
Assert-Frame 'with first_frame = 1 the first frame is frame 1' 1 3
$first = Join-Path $shots 'hapq_64.f000001.png'
Send-Key 0x53
Confirm-That 'and S names the saved frame for it' (Wait-File $first) "no $first"
Send-Key 0x23; Assert-Frame 'and the last frame has the number of the count' 3 3
Stop-Player
(Get-Content -LiteralPath $settings) | Where-Object { $_ -notmatch '^first_frame' } | Set-Content -LiteralPath $settings
# chroma that is smaller than the picture (4:2:0 here, from the hardware decoder) is blended up where the file sites
# it: at an edge from green to yellow the pixel between reads a blend. chroma = nearest in the settings file takes
# the nearest sample instead. six stops in from the fit, about the pointer: 1600% at 100%, from a fit of 200%
Start-Player (Join-Path $media 'h264_320.mp4')
Assert-Frame 'the 4:2:0 clip is open' 0 24
$fit = Get-Fit 320 180; $close = Format-Zoom (Get-Stop $fit 6 $fit)
Move-Pointer 215 150; Send-Key 0xBB 6
Assert-Title "at $close% a pixel on an edge of color is blended from the chroma samples round it" " . $close% . x 107 y 75 . 90 218 0$"
Stop-Player
@((Get-Content -LiteralPath $settings) | Where-Object { $_ -notmatch '^chroma' }) + 'chroma = nearest' | Set-Content -LiteralPath $settings
Start-Player (Join-Path $media 'h264_320.mp4')
Assert-Frame 'the 4:2:0 clip is open again' 0 24
Move-Pointer 215 150; Send-Key 0xBB 6
Assert-Title 'with chroma = nearest the same pixel is the nearest sample''s' " . $close% . x 107 y 75 . 0 255 1$"
Stop-Player
(Get-Content -LiteralPath $settings) | Where-Object { $_ -notmatch '^chroma' } | Set-Content -LiteralPath $settings
# a clip whose file asks to be turned, as a phone held upright tags the picture it stores on its side, is shown
# upright, as other players show it. the title names the file's size as stored and says nothing of the turn, which
# is not the user's. here 320 x 180 tagged a quarter clockwise, so 180 x 320 upright: at 1:1 the middle of the window
# is the file's pixel 160, 89, and 40 right of it is up the file's picture, at the same x
Start-Player (Join-Path $media 'h264_320_turn90.mp4')
Assert-Frame 'a clip the file asks to turn opens, and the title says nothing of the turn' 0 24
$mid = Get-Middle
Move-Pointer $mid[0] $mid[1]; Send-Key 0x31
Assert-Title 'at 1:1 the middle of the upright picture is the middle of the file''s' ' . 100% . x 160 y 89 . '
Move-Pointer ($mid[0] + 40) $mid[1]
Wait-Title 'right of the middle is up the file''s picture: the pixel named is the file''s own' { param($t) $t -match ' x 160 y (\d+) ' -and [int]$Matches[1] -lt 60 } 'x 160 and y under 60'
Send-Key 0x51; Assert-Title 'Q turns it a quarter more, and that is all the chip says' ' fps . rotated 90.$'
Send-Key 0x51 3; Assert-Frame 'three more quarters and it is as the file asks again' 0 24
$upright = Join-Path $shots 'h264_320_turn90.f000000.png'
Send-Key 0x53
Confirm-That 'S saves the frame upright' ((Wait-File $upright) -and (Get-PngSize $upright) -eq '180 x 320') "no $upright of 180 x 320"
Stop-Player
# the window takes the upright picture's shape: taller than wide for 1280 x 720 turned a quarter
Start-Player (Join-Path $media 'h264_720_turn90.mp4')
Assert-Frame 'a 1280 x 720 clip the file asks to turn opens' 0 2
Confirm-That 'in a window taller than wide' ((Get-Height) -gt (Get-Width)) "the picture area is $(Get-Width) x $(Get-Height)"
Stop-Player
foreach ($made in $frame, (Join-Path $shots 'hapq_64.f000000 (2).png'), $view, $first, $upright, $shots) {
    if (Test-Path -LiteralPath $made) { Write-Host "removing $made"; Remove-Item -LiteralPath $made }
}

# ---- saving a trim (the owner's button, 2026-11-26): with a trim set the bar has a trim button, left of the loop. its
# menu says how a copy of the trim is cut, and save new file writes the copy beside the clip under a name of its own.
# h264_320.mp4 has key frames at 0, 8 and 16: a trim from 11 to 13 is copied from the key frame at 8, so the copy has 6
# frames. the clip is the tests' own copy in a folder of their own, as a save writes beside it. in the window it opens
# in (640 x 360) the trim button's middle is 355 in from the right, and the menu's save new file 58 from the left and
# 86 up. the clip has a mark on frames 9 to 12, in its folder's eyepiece.yaml: the copy is logged there on the clip,
# and with include notes on (as it is at first) the mark goes with the copy as its notes, from its frame 1 to 4
Set-Content -LiteralPath $settings -Value 'mute = on', 'play_on_open = off', "browser_folder = $env:APPDATA"
$trims = Join-Path $env:APPDATA 'trims'
New-Item -ItemType Directory -Force $trims | Out-Null
$trimmed = Join-Path $trims 'h264_320.mp4'
Copy-Item -LiteralPath (Join-Path $media 'h264_320.mp4') -Destination $trimmed
$trimNotes = Join-Path $trims 'eyepiece.yaml'
Set-Content -LiteralPath $trimNotes -Value 'version: 1', 'clips:', '  h264_320.mp4:', '    groups:', '      - frames: [9, 12]', '        marks:', '          - { rect: [100, 50, 60, 40], ink: red }'
Start-Player $trimmed
Assert-Frame 'a clip to trim is open' 0 24
Send-Key 0x47 11; Assert-Title 'its mark on 9 to 12, read from its folder''s eyepiece.yaml, shows on 11' ' 11 / 24 .* fps . 1 mark$'
Send-Key 0xDB 1 1; Send-Key 0x47 2; Send-Key 0xDD 1 1
Assert-Title 'a trim from 11 to 13 is set' ' . trim 11 to 13$'
Click-At -355 -32; Start-Sleep -Milliseconds 800
Click-At 58 -86
$copy = Join-Path $trims 'h264_320_trim.mp4'
Confirm-That 'save new file writes the trim beside the clip, named for it' (Wait-File $copy) "no $copy"
# the copy takes its name first, and its log and notes are written after
$written = ''
foreach ($i in 1..50) { $written = Get-Content -LiteralPath $trimNotes -Raw -ErrorAction SilentlyContinue; if ($written -match '(?m)^  h264_320_trim\.mp4:\r?$') { break }; Start-Sleep -Milliseconds 100 }
Confirm-That 'the copy is logged on the clip in eyepiece.yaml: its name, the frames it holds, how' ($written -match '(?m)^  h264_320\.mp4:\r?$' -and $written -match 'file: h264_320_trim\.mp4, frames: \[8, 13\], how: copy \}') "the file says: $written"
Confirm-That 'and the mark on the trimmed frames goes with it as its notes, counted from its first frame' ($written -match '(?m)^  h264_320_trim\.mp4:\r?$' -and $written -match '(?m)^      - frames: \[1, 4\]\r?$') "the file says: $written"
Stop-Player
Start-Player $copy
Assert-Frame 'the copy is the frames from the key frame at 8 to 13' 0 6
Send-Key 0x47; Assert-Title 'and has the mark on its own frame 1' ' 1 / 6 .* fps . 1 mark$'
Stop-Player
foreach ($made in $copy, $trimmed, $trimNotes, "$trimNotes.previous", $trims) {
    if (Test-Path -LiteralPath $made) { Write-Host "removing $made"; Remove-Item -LiteralPath $made }
}

# ---- export (the owner's design, 2026-11-27): control + E opens the export panel, a third panel as big as settings,
# its presets listed at its left with the one up lit (the only bright words there). a press on a preset brings its page
# up, esc closes it, and control + E with it up exports and closes it. the clip is upright in a 1280 x 720 window, so
# the black beside it holds the sidebar: 260 across and 110 down, its items from 31 down, 27 a row, 17 for the rule
# after the copies and 21 for the platforms' name. what is exported then waits or runs (the engine's), and the strip
# says so with a quiet button left of help, whose right edge is 4 left of help's 1064. the clip is the tests' own copy
# in a folder of their own, as an export is written beside it
$exports = Join-Path $env:APPDATA 'exports'
New-Item -ItemType Directory -Force $exports | Out-Null
$upright = Join-Path $exports 'h264_720_turn90.mp4'
Copy-Item -LiteralPath (Join-Path $media 'h264_720_turn90.mp4') -Destination $upright
Start-Player $upright
Assert-Frame 'an upright clip to export' 0 2
Set-Size 1280 720; Start-Sleep -Milliseconds 400
Move-Pointer 640 400
function Get-ExportItem([int]$n) { $top = 110 + 31 + 27 * $n + $(if ($n -ge 3) { 17 } else { 0 }) + $(if ($n -ge 7) { 21 } else { 0 }); Get-Bright 274 ($top + 4) 430 ($top + 22) }
$before = Get-Bright 262 140 436 600
Send-Key 0x45 1 4; Start-Sleep -Milliseconds 400
Confirm-That 'control + E opens the export panel on h.264 for review' ($before -eq 0 -and (Get-ExportItem 3) -gt 0) "bright pixels: $before before, $(Get-ExportItem 3) on its row"
Click-At 320 (110 + 31 + 27 * 7 + 17 + 21 + 13); Start-Sleep -Milliseconds 300
Confirm-That 'a press on youtube brings its page up' ((Get-ExportItem 7) -gt 0 -and (Get-ExportItem 3) -eq 0) "youtube's row $(Get-ExportItem 7), review's $(Get-ExportItem 3)"
Send-Key 0x1B; Start-Sleep -Milliseconds 300
Confirm-That 'esc closes it' ((Get-Bright 262 140 436 600) -eq 0) "bright pixels left: $(Get-Bright 262 140 436 600)"
$strip = Get-Bright 860 6 1060 26
Send-Key 0x45 1 4; Start-Sleep -Milliseconds 300
Send-Key 0x45 1 4; Start-Sleep -Milliseconds 600
Move-Pointer 640 60
Confirm-That 'control + E with the panel up exports and closes it' ((Get-Bright 262 140 436 600) -eq 0) "bright pixels left: $(Get-Bright 262 140 436 600)"
$said = 0
foreach ($i in 1..30) { $said = Get-Bright 860 6 1060 26; if ($said -gt 0) { break }; Start-Sleep -Milliseconds 100 }
Confirm-That 'the strip says the export is under way, or done, left of help' ($strip -eq 0 -and $said -gt 0) "bright pixels: $strip before, $said after"
# where the strip's words start, in the design's pixels, between two corners: the first column with bright text, or -1
function Get-WordsLeft([double]$x0, [double]$y0, [double]$x1, [double]$y1) {
    $a = (Get-Place $x0 $y0).ToInt64(); $b = (Get-Place $x1 $y1).ToInt64()
    $w = [int]($b -band 0xffff) - [int]($a -band 0xffff)
    $pixels = [EyepiecePicture]::Pixels($script:h, [int]($a -band 0xffff), [int]($a -shr 16), [int]($b -band 0xffff), [int]($b -shr 16))
    $left = -1
    for ($i = 0; $i -lt $pixels.Count; $i++) { $p = $pixels[$i]; if ([math]::Min((($p -shr 16) -band 255), [math]::Min((($p -shr 8) -band 255), ($p -band 255))) -gt 200) { $x = $i % $w; if ($left -lt 0 -or $x -lt $left) { $left = $x } } }
    if ($left -lt 0) { -1 } else { $x0 + $left / (Get-Scale) }
}
# the export is done once its file has its own name, and the strip says so with no meter: "1 exported" starts right of
# 950, "exporting 1 of 1" and its meter well left of it. the close then asks nothing. the strip stays up while the
# pointer moves on the picture
function Wait-Exported([string]$file) {
    foreach ($i in 1..80) { Move-Pointer (640 + $i % 2) 60; $script:wordsLeft = Get-WordsLeft 860 6 1060 26; if ((Test-Path -LiteralPath $file) -and $script:wordsLeft -gt 950) { return $true } }
    $false
}
# the panel came up again on the preset it last showed, youtube, and exported that
$uploaded = Join-Path $exports 'h264_720_turn90_youtube.mp4'
Confirm-That 'the export finishes beside the clip, of the preset the panel came up on, and the strip says it is done' (Wait-Exported $uploaded) "the file is there: $(Test-Path -LiteralPath $uploaded), the strip's words start at $($script:wordsLeft)"
Stop-Player
# the copy, the file exported from it and the folder's notes, each by its name, then the folder, which anything else
# left in it keeps. nothing recursive
foreach ($made in $upright, $uploaded, (Join-Path $exports 'eyepiece.yaml'), (Join-Path $exports 'eyepiece.yaml.previous'), $exports) {
    if (Test-Path -LiteralPath $made) { Write-Host "removing $made"; Remove-Item -LiteralPath $made }
}

# ---- an export made for real (the engine's): h.264 for review of a trim of a long-gop clip, by nvidia's encoder
# here. h264_320.mp4 has key frames at 0, 8 and 16: a copy of the trim 11 to 13 starts at the key frame at 8 and keeps
# 6 frames (saving a trim, above), and a re-encode is exactly the trim, 3 frames. control + E opens the panel on the clip
# with only the trim on, at h.264 for review, and control + E again exports it; the strip then says "1 exported". the
# file is written beside the clip, logged on the clip in the folder's eyepiece.yaml with its frames and the command
# that made it, and reads back as the trim's 3 frames. the clip is the tests' own copy in a folder of their own
$forReal = Join-Path $env:APPDATA 'for-real'
New-Item -ItemType Directory -Force $forReal | Out-Null
$long = Join-Path $forReal 'h264_320.mp4'
Copy-Item -LiteralPath (Join-Path $media 'h264_320.mp4') -Destination $long
Start-Player $long
Assert-Frame 'a long-gop clip to export' 0 24
Set-Size 1280 720; Start-Sleep -Milliseconds 400
Send-Key 0x47 11; Send-Key 0xDB 1 1; Send-Key 0x47 2; Send-Key 0xDD 1 1
Assert-Title 'its trim from 11 to 13 is set' ' . trim 11 to 13$'
Send-Key 0x45 1 4; Start-Sleep -Milliseconds 600
Send-Key 0x45 1 4; Start-Sleep -Milliseconds 300
$review = Join-Path $forReal 'h264_320_review.mp4'
Confirm-That 'control + E twice exports the trim beside the clip, and the strip says 1 exported' (Wait-Exported $review) "the file is there: $(Test-Path -LiteralPath $review), the strip's words start at $($script:wordsLeft)"
$forRealNotes = Join-Path $forReal 'eyepiece.yaml'
$written = Get-Content -LiteralPath $forRealNotes -Raw -ErrorAction SilentlyContinue
Confirm-That 'it is logged on the clip: the trim''s frames, the preset, and nvidia''s h.264 in its command' ($written -match 'file: h264_320_review\.mp4, frames: \[11, 13\], how: "?h\.264 for review"?, command: "ffmpeg [^"]*-c:v h264_nvenc ') "the file says: $written"
Stop-Player
Start-Player $review
Assert-Frame 'and it reads back as the trim''s 3 frames, exactly' 0 3
Stop-Player
foreach ($made in $review, $long, $forRealNotes, "$forRealNotes.previous", $forReal) {
    if (Test-Path -LiteralPath $made) { Write-Host "removing $made"; Remove-Item -LiteralPath $made }
}

# ---- markup (fig. 19), and what a saved screenshot carries (figs 18, 20). E turns the pointer into a pen: a drag on
# the picture draws a rectangle on the frame on screen, and control + Z takes it back. the screenshot menu's three
# switches put the marks, the guides and a caption into a saved frame, and are kept between runs.
# marks are a clip's notes, saved beside it (adr 0010): the clip is a copy in a folder of the test's own, so nothing
# is ever written beside the repo's media
Set-Content -LiteralPath $settings -Value 'mute = on', 'play_on_open = off', "browser_folder = $env:APPDATA", "screenshot_folder = $shots"
$notes = Join-Path $env:APPDATA 'notes'
New-Item -ItemType Directory -Force $notes | Out-Null
$noted = Join-Path $notes 'h264_320.mp4'
Copy-Item -LiteralPath (Join-Path $media 'h264_320.mp4') -Destination $noted
# a png's color type, from its header: 2 is red, green and blue; 6 is with alpha
function Get-PngColor([string]$file) { [IO.File]::ReadAllBytes($file)[25] }
Start-Player $noted
Assert-Frame 'the clip is open' 0 24
Send-Key 0x45; Assert-Title 'E turns markup mode on, and the title says so' ' fps . markup$'
# the picture fills the window here; the drag is in its middle, where the pointer does not bring the controls up.
# (that the window stays where it is cannot be told here: posted input never holds the real button, which a move of
# the window needs. the headless test of the controls tells a drag that draws from one that moves the window)
Drag-On 200 120 300 200
Assert-Title 'a drag on the picture draws a mark on the frame' ' fps . 1 mark . markup$'
Send-Key 0x5A 1 4; Assert-Title 'control + Z takes it back' ' fps . markup$'
# shift keeps a box square as the window shows it, pressed in the middle of the drag: a drag 100 across and 50 down
# draws its far side 100 down, in a band the plain drag leaves alone
$band = 220, 212, 280, 228
$untouched = Get-Pixels @band
Drag-On 200 120 300 170
$drawn = Get-Pixels @band
Confirm-That 'without shift the box is as the drag went' ((Get-Changed $untouched $drawn) -eq 0) "$(Get-Changed $untouched $drawn) pixels changed 100 down"
Send-Key 0x5A 1 4
Drag-On 200 120 300 170 -Shift
$drawn = Get-Pixels @band
Confirm-That 'with shift held it is square: its far side is as far down as across' ((Get-Changed $untouched $drawn) -gt (Get-Area 20)) "$(Get-Changed $untouched $drawn) pixels changed 100 down"
Send-Key 0x5A 1 4; Assert-Title 'and control + Z takes that back' ' fps . markup$'
# the select tool: the row of tools stands in the middle under the strip, its items 28 high from 46 down, the tool
# chosen lit near white; select is the tool before the rectangle, which is chosen at first. a press on a mark selects
# it and a drag moves it, a corner of its bounds (4 out from it) dragged scales it, and delete takes it off. each is
# seen in a band of the window's own picture, against how the band was with no mark
function Get-ChosenTool {
    # 4 under the items' top: over every icon
    $scale = Get-Scale; $at = (Get-Place ((Get-Width) / 2) 50).ToInt64()
    [EyepiecePicture]::RunLeft($script:h, [int]($at -band 0xffff), [int]($at -shr 16), [int](20 * $scale)) / $scale
}
$bands = @{ top = 220, 114, 280, 126; moved = 220, 204, 280, 216; grown = 330, 180, 346, 200 }
$bare = @{}; foreach ($b in $bands.Keys) { $band = $bands[$b]; $bare[$b] = Get-Pixels @band }
$changed = { param($b) $band = $bands[$b]; Get-Changed $bare[$b] (Get-Pixels @band) }
Drag-On 200 120 300 170; Assert-Title 'a box to select' ' fps . 1 mark . markup$'
$rectangle = Get-ChosenTool
Click-At ($rectangle - 47) 60
Confirm-That 'a click on the tool before the rectangle chooses select' ([math]::Abs((Get-ChosenTool) - ($rectangle - 32)) -lt 3) "the rectangle tool's right end is at $rectangle, the lit tool's now at $(Get-ChosenTool)"
Drag-On 250 120 250 160
Confirm-That 'a drag from the box''s top side moves it 40 down' ((& $changed 'top') -eq 0 -and (& $changed 'moved') -gt (Get-Area 20)) "$(& $changed 'top') pixels changed where its top was, $(& $changed 'moved') where its bottom went"
Confirm-That 'its far side is not yet past 330' ((& $changed 'grown') -eq 0) "$(& $changed 'grown') pixels changed there"
Drag-On 304 214 344 234
Confirm-That 'its lower right corner dragged 40 across scales it past 330' ((& $changed 'grown') -gt (Get-Area 20)) "$(& $changed 'grown') pixels changed there"
Assert-Title 'moved and scaled, it is still the one mark' ' fps . 1 mark . markup$'
Send-Key 0x2E; Assert-Title 'delete takes the mark selected off' ' fps . markup$'
Send-Key 0x5A 1 4; Assert-Title 'control + Z puts it back' ' fps . 1 mark . markup$'
Send-Key 0x5A 3 4; Assert-Title 'and takes back the scale, the move and the box, one at a time' ' fps . markup$'
# redo: control + Y and control + shift + Z (5 is shift and control held) bring back what was taken back, a step each
Send-Key 0x59 1 4; Assert-Title 'control + Y brings the box back' ' fps . 1 mark . markup$'
Send-Key 0x5A 3 5; Assert-Title 'and control + shift + Z the move, the scale and the delete' ' fps . markup$'
Send-Key 0x5A 1 4; Assert-Title 'which control + Z takes back again' ' fps . 1 mark . markup$'
Send-Key 0x5A 3 4; Assert-Title 'back to no mark' ' fps . markup$'
# alt is held for a drag that moves copies of marks. let go, it must not hand the keys to the window's own menu, which
# took the next key pressed: here alt goes down and comes up round a click, as system keys with no scan code (0x104
# down, 0x105 up; 0x12 is alt), and the key after it is still the player's
[void][EyepieceE2e]::PostMessage($script:h, 0x104, [IntPtr]0x12, [IntPtr]0x20000000); Start-Sleep -Milliseconds 150
Click-At 320 260
[void][EyepieceE2e]::PostMessage($script:h, 0x105, [IntPtr]0x12, [IntPtr]([int64]0xC0000000)); Start-Sleep -Milliseconds 300
Send-Key 0x47; Assert-Title 'alt let go after a click leaves the next key the player''s: G steps' '^h264_320\.mp4 . 1 / 24 .* fps . markup$'
Send-Key 0x46; Assert-Title 'and F steps back' '^h264_320\.mp4 . 0 / 24 .* fps . markup$'
# several marks at once (the owner's ask, 2026-11-27). two boxes are drawn; then, with the select tool, a drag that
# starts on neither draws a marquee round both, and delete takes both off as one change, which one control + Z
# brings back
Click-At ($rectangle - 15) 60
Drag-On 200 110 260 160; Drag-On 300 190 370 240; Assert-Title 'two boxes to select together' ' fps . 2 marks . markup$'
Click-At ($rectangle - 47) 60
Drag-On 180 95 400 270
Send-Key 0x2E; Assert-Title 'a marquee round both boxes selects them, and delete takes both off' ' fps . markup$'
Send-Key 0x5A 1 4; Assert-Title 'as one change: one control + Z brings both back' ' fps . 2 marks . markup$'
# control with a click puts a mark in the selection: a click on the first box's top side, then one on the second's
# with control held, and delete takes off both
Click-At 230 110; Click-At 335 190 -Ctrl
Send-Key 0x2E; Assert-Title 'a click on one box, then control with a click on the other, selects both' ' fps . markup$'
Send-Key 0x5A 1 4; Assert-Title 'and control + Z brings them back' ' fps . 2 marks . markup$'
# copy and paste: with both boxes selected control + C copies them, inside the player: the clipboard, which is this
# pc's own, is left as it was. control + V puts a copy of each on the frame as one change, and the copies come in
# selected. with no mark selected control + C copies the frame, as ever. the check is left out when the clipboard
# holds more than plain text, which a test could not put back, and what it held is put back after
Add-Type -AssemblyName System.Windows.Forms
$held = [System.Windows.Forms.Clipboard]::GetDataObject()
$more = if ($held) { @($held.GetFormats() | Where-Object { $_ -notin 'System.String', 'UnicodeText', 'Text', 'OEMText', 'Locale' }) } else { @() }
if ($more.Count -eq 0) {
    $was = Get-Clipboard -Raw
    Set-Clipboard -Value 'eyepiece e2e'
    Drag-On 180 95 400 270
    Send-Key 0x43 1 4; Start-Sleep -Milliseconds 400
    $after = Get-Clipboard -Raw
    Confirm-That 'control + C with marks selected copies them, and leaves the clipboard as it was' ($after -eq 'eyepiece e2e') "the clipboard holds '$after'"
    Send-Key 0x56 1 4; Assert-Title 'control + V puts a copy of each on the frame' ' fps . 4 marks . markup$'
    Send-Key 0x2E; Assert-Title 'the copies come in selected: delete takes them off, and the boxes stay' ' fps . 2 marks . markup$'
    Send-Key 0x5A 1 4; Assert-Title 'control + Z brings the copies back' ' fps . 4 marks . markup$'
    Send-Key 0x5A 1 4; Assert-Title 'and takes the paste back, as one change' ' fps . 2 marks . markup$'
    Send-Key 0x43 1 4; Start-Sleep -Milliseconds 600
    Confirm-That 'with no mark selected control + C copies the frame' ([System.Windows.Forms.Clipboard]::ContainsImage()) 'the clipboard holds no picture'
    if ($was) { Set-Clipboard -Value $was } else { [System.Windows.Forms.Clipboard]::Clear() }
} else { Write-Host 'skip  copy and paste of marks: the clipboard holds more than plain text, which this test would not put back' }
Send-Key 0x5A 2 4; Assert-Title 'the two boxes are taken back' ' fps . markup$'
# text's styles (the owner's ask, 2026-11-27): with the text tool chosen their row hangs under the tools, a cell under
# each of the five: h1 under select, then h2, h3, h4 and p, 95 down. a click with the text tool opens a field; h1
# chosen while text is typed makes it three times the design's size, and the field stays up for more. enter keeps it,
# and its style is kept with it in eyepiece.yaml, as its size
Click-At ($rectangle + 81) 60
Click-At 200 150; Send-Char 'big'
Click-At ($rectangle - 47) 95
Send-Char '!'; Send-Key 0x0D
Assert-Title 'text typed, h1 chosen as it is typed, then more: enter keeps it as one mark' ' fps . 1 mark . markup$'
$yaml = Join-Path $notes 'eyepiece.yaml'
$written = ''
foreach ($i in 1..50) { $written = Get-Content -LiteralPath $yaml -Raw -ErrorAction SilentlyContinue; if ($written -match 'size: 3\.0') { break }; Start-Sleep -Milliseconds 100 }
Confirm-That 'all that was typed is kept, at h1''s size' ($written -match '\{ text: "?big!"?, at: \[[^\]]*\], size: 3\.0, ink: red \}') "the file says: $written"
Send-Key 0x5A 1 4; Assert-Title 'and control + Z takes the text back' ' fps . markup$'
Click-At ($rectangle - 15) 60
Confirm-That 'the rectangle tool is chosen again' ([math]::Abs((Get-ChosenTool) - $rectangle) -lt 3) "the lit tool's right end is at $(Get-ChosenTool)"
Drag-On 200 120 300 200; Assert-Title 'a mark again' ' fps . 1 mark . markup$'
# a mark is its group's, which shows over a range of frames: 3 seconds from the frame it was drawn on, and here to
# the clip's end. the group a mark went into is selected, and in markup mode shift + ] (0xDD, 1 is shift held) sets its
# out at the frame on screen, where outside markup mode it sets the trim's
Send-Key 0x47; Assert-Title 'a mark shows through its group''s range: the next frame has it too' '^h264_320\.mp4 . 1 / 24 .* fps . 1 mark . markup$'
Send-Key 0xDD 1 1; Send-Key 0x47; Assert-Title 'shift + ] sets the selected group''s out, not the trim''s: the frame after it has no mark' '^h264_320\.mp4 . 2 / 24 .* fps . markup$'
Send-Key 0x46 2; Assert-Title 'and back in its range, there it is' '^h264_320\.mp4 . 0 / 24 .* fps . 1 mark . markup$'
Send-Key 0x4E; Send-Key 0xDB; Assert-Title 'it stays while another tab is up' '^h264_320\.mp4 . 0 / 24 .* fps . 1 mark . markup$'
# markup is on in the screenshot menu by default: S saves the frame with the mark. the menu stands over the
# screenshot button (87 from the right); its switches, from the bottom: markup 120 up, guides 146, the caption 173
$marked = Join-Path $shots 'h264_320.f000000.png'
Send-Key 0x53
Confirm-That 'S saves the frame at its own size, opaque' ((Wait-File $marked) -and (Get-PngSize $marked) -eq '320 x 180' -and (Get-PngColor $marked) -eq 2) "no $marked of 320 x 180 without alpha"
Click-At -87 -32; Click-At -250 -120; Send-Key 0x1B
$plain = Join-Path $shots 'h264_320.f000000 (2).png'
Send-Key 0x53
Confirm-That 'with the markup switch off, the saved frame is another picture' ((Wait-File $plain) -and (Get-FileHash -LiteralPath $plain).Hash -ne (Get-FileHash -LiteralPath $marked).Hash) "no $plain, or the same picture"
Click-At -87 -32; Click-At -250 -173; Send-Key 0x1B
$captioned = Join-Path $shots 'h264_320.f000000 (3).png'
Send-Key 0x53
Confirm-That 'with the caption switch on, the saved frame has the caption under it: as wide, and taller' ((Wait-File $captioned) -and (Get-PngSize $captioned) -match '^320 x (\d+)$' -and [int]$Matches[1] -gt 180) "$captioned is $(if (Test-Path -LiteralPath $captioned) { Get-PngSize $captioned })"
Send-Key 0x45; Assert-Title 'E again ends markup mode, and the mark stays' '^h264_320\.mp4 . 0 / 24 .* fps . 1 mark$'
Stop-Player
# notes are kept (adr 0010): the mark is in the folder's eyepiece.yaml once the window has closed, under the clip's
# name, with its group's range
$yaml = Join-Path $notes 'eyepiece.yaml'
$written = if (Wait-File $yaml) { Get-Content -LiteralPath $yaml -Raw } else { '' }
Confirm-That 'the mark is saved beside the clip, in the folder''s eyepiece.yaml' ($written -match '(?m)^  h264_320\.mp4:\r?$' -and $written -match '(?m)^      - frames: \[0, 1\]\r?$' -and $written -match '(?m)^          - \{ rect: \[') "the file says: $written"
Confirm-That 'and nothing was written beside the repo''s media' (-not (Test-Path -LiteralPath (Join-Path $media 'eyepiece.yaml'))) "there is a $(Join-Path $media 'eyepiece.yaml')"
# the clip opened again has its mark, read from the file; a mark drawn then is back too when the tab is closed
# (control + W) and brought back (control + shift + T): saved as the tab closed, read as the clip came up
Start-Player $noted
Assert-Title 'the clip opened again has its mark' '^h264_320\.mp4 . 0 / 24 .* fps . 1 mark$'
Send-Key 0x45; Drag-On 330 230 400 280; Assert-Title 'a second mark, in the same group' ' fps . 2 marks . markup$'
Send-Key 0x57 1 4; Assert-Title 'control + W closes the tab' '^eyepiece$'
Send-Key 0x54 1 5; Assert-Title 'the tab brought back has both marks' '^h264_320\.mp4 . 0 / 24 .* fps . 2 marks'
Send-Key 0x47 2; Assert-Title 'and they keep their group''s range: none two frames on' '^h264_320\.mp4 . 2 / 24 .* fps( . markup)?$'
Stop-Player
$written = Get-Content -LiteralPath $yaml -Raw
Confirm-That 'both marks are in the file, and the version it replaced is kept beside it' (([regex]::Matches($written, '\{ rect: \[')).Count -eq 2 -and (Test-Path -LiteralPath "$yaml.previous")) "the file says: $written"
# a sound file takes notes as a clip does (the owner, 2026-12-05): marks over its waveform, kept in the same file
$heardNoted = Join-Path $notes 'tone48_mono.wav'
Copy-Item -LiteralPath (Join-Path $media 'tone48_mono.wav') -Destination $heardNoted
Start-Player $heardNoted
Assert-Title 'a sound file is open' '^tone48_mono\.wav . 0 / 24 . '
Send-Key 0x45; Drag-On 200 120 300 200
Assert-Title 'E and a drag draw a mark over a sound file' ' assumed . 1 mark . markup$'
Stop-Player
$written = if (Wait-File $yaml) { Get-Content -LiteralPath $yaml -Raw } else { '' }
Confirm-That 'the sound file''s mark is saved in the folder''s eyepiece.yaml, under its name' ($written -match '(?m)^  tone48_mono\.wav:\r?$') "the file says: $written"
foreach ($made in $yaml, "$yaml.previous", $noted, $heardNoted, $notes) {
    if (Test-Path -LiteralPath $made) { Write-Host "removing $made"; Remove-Item -LiteralPath $made }
}
$kept = Get-Content -LiteralPath $settings
Confirm-That 'the switches are kept between runs' (($kept -contains 'screenshot_caption = on') -and ($kept -contains 'screenshot_markup = off') -and ($kept -contains 'screenshot_guides = off')) "the settings say: $($kept -match 'screenshot_')"
# a still with clear pixels: its saved frame keeps its alpha
Add-Type -AssemblyName System.Drawing
$clear = Join-Path $env:APPDATA 'clear.png'
$bmp = New-Object Drawing.Bitmap 16, 16
foreach ($x in 0..15) { foreach ($y in 0..15) { $bmp.SetPixel($x, $y, [Drawing.Color]::FromArgb($(if ($y -lt 8) { 0 } else { 255 }), 200, 100, 50)) } }
$bmp.Save($clear, [Drawing.Imaging.ImageFormat]::Png); $bmp.Dispose()
Start-Player $clear
Assert-Title 'a still with clear pixels opens' '^clear\.png . 0 / 1 . 16 . 16 . png . still$'
$alpha = Join-Path $shots 'clear.f000000.png'
Send-Key 0x53
Confirm-That 'S keeps its alpha, and the caption switch, kept from the last run, puts the caption under it' ((Wait-File $alpha) -and (Get-PngColor $alpha) -eq 6 -and (Get-PngSize $alpha) -match '^16 x (\d+)$' -and [int]$Matches[1] -gt 16) "$alpha is $(if (Test-Path -LiteralPath $alpha) { "$(Get-PngSize $alpha), color type $(Get-PngColor $alpha)" })"
Stop-Player
foreach ($made in $marked, $plain, $captioned, $alpha, $shots, $clear) {
    if (Test-Path -LiteralPath $made) { Write-Host "removing $made"; Remove-Item -LiteralPath $made }
}

# ---- the metadata panel's values are selected with the pointer, for control + C (the owner's ask, 2026-11-27). I pins
# the panel at the upper right: 372 wide, 10 in from the window's edge, and 76 down while the strip is up, as it is once
# the pointer has moved. its first row is the file's name and size: the value starts 96 in from the panel's padding
# (13), and its middle is 45 down from the panel's top, the padding counted (13 more put it in the gap under the row,
# where a drag selects nothing). a drag along it and on past its end selects it, and control + C then copies that
# text; escape lets go of it, and control + C is the frame's again. the clipboard is this pc's own: the check is left
# out when it holds more than plain text, and what it held is put back after
$held = [System.Windows.Forms.Clipboard]::GetDataObject()
$more = if ($held) { @($held.GetFormats() | Where-Object { $_ -notin 'System.String', 'UnicodeText', 'Text', 'OEMText', 'Locale' }) } else { @() }
if ($more.Count -eq 0) {
    $was = Get-Clipboard -Raw
    Start-Player (Join-Path $media 'hapq_64.mov')
    Assert-Frame 'a clip to read the metadata of' 0 3
    Send-Key 0x49; Start-Sleep -Milliseconds 800
    $value = ((Get-Width) - 10 - 372 + 13 + 96), (32 + 10 + 34 + 45)
    Drag-On ($value[0] + 1) $value[1] ($value[0] + 240) $value[1]
    Send-Key 0x43 1 4; Start-Sleep -Milliseconds 400
    $copied = Get-Clipboard -Raw
    Confirm-That 'a drag along a value of the metadata panel selects it, and control + C copies the text' ($copied -match '^hapq_64\.mov . [\d.]+ \w+$') "the clipboard holds '$copied'"
    Send-Key 0x1B; Send-Key 0x43 1 4; Start-Sleep -Milliseconds 600
    Confirm-That 'escape lets go of the text, and control + C copies the frame again' ([System.Windows.Forms.Clipboard]::ContainsImage()) 'the clipboard holds no picture'
    Stop-Player
    if ($was) { Set-Clipboard -Value $was } else { [System.Windows.Forms.Clipboard]::Clear() }
} else { Write-Host 'skip  copying a value of the metadata panel: the clipboard holds more than plain text, which this test would not put back' }

# ---- the browser, in a tree of the test's own: a folder of two clips, three clips, a clip marked as not on the disk
# (as a cloud folder marks what it has not downloaded) and a file that is no video. the two folders above it hold
# nothing else, so the columns that fit show only what the test made
$wrap = Join-Path $env:APPDATA 'wrap'; $above = Join-Path $wrap 'in'; $tree = Join-Path $above 'browse'; $shots = Join-Path $tree 'shots'
$copies = [ordered]@{ (Join-Path $shots 'h264_320.mp4') = 'h264_320.mp4'; (Join-Path $shots 'wall_v012.mov') = 'hapq_64.mov'; (Join-Path $tree 'hap_64.mov') = 'hap_64.mov'; (Join-Path $tree 'prores_64.mov') = 'prores_64.mov'; (Join-Path $tree 'x_roll.mov') = 'hap_64.mov'; (Join-Path $tree 'z_away.mov') = 'hap_64.mov' }
New-Item -ItemType Directory -Force (Join-Path $env:APPDATA 'eyepiece') | Out-Null
New-Item -ItemType Directory $wrap, $above, $tree, $shots | Out-Null
foreach ($to in $copies.Keys) { Copy-Item -LiteralPath (Join-Path $media $copies[$to]) -Destination $to }
Set-Content -LiteralPath (Join-Path $tree 'notes.txt') -Value 'not a clip'
Set-Content -LiteralPath (Join-Path $tree 'y_broken.mov') -Value 'not a clip either, whatever its name says'
(Get-Item -LiteralPath (Join-Path $tree 'z_away.mov')).Attributes = 'Offline'
# the browser starts in the folder it was last in, which the settings name
Set-Content -LiteralPath (Join-Path $env:APPDATA 'eyepiece\settings.txt') -Value "browser_folder = $tree", 'mute = on', 'play_on_open = off'
# the cards on screen get their posters, kept in the cache: one file more for each clip that is on the disk (the
# cache already holds those of folders the browser showed before, as the tab menu's show in browser)
function Get-Kept { @(Get-ChildItem -LiteralPath $previews -Filter *.previews -ErrorAction SilentlyContinue) }
$keptBefore = (Get-Kept).Count
Start-Player
Assert-Title 'started with no file, the browser is up' '^eyepiece$'
# folders are listed off the drawing thread: each gets a moment to arrive before the keys move in it
Start-Sleep -Milliseconds 1000
foreach ($i in 1..100) { if ((Get-Kept).Count - $keptBefore -ge 3) { break }; Start-Sleep -Milliseconds 100 }
Start-Sleep -Milliseconds 1000
$madeNow = (Get-Kept).Count - $keptBefore
Confirm-That 'each card whose file is on the disk gets a poster, and the one marked as not on the disk is not read' ($madeNow -eq 3) "$madeNow files of pictures made in the cache, for 3 clips on the disk and 1 not"
$before = Get-Cpu; Start-Sleep -Seconds 2; $used = (Get-Cpu) - $before
Confirm-That 'the browser at rest, its folders listed and its posters made, uses no cpu' ($used -lt 0.05) "used $([math]::Round($used, 2)) s of cpu in 2 s"
# a double click opens the card its first click hit, though that click brings in the metadata column and moves the
# cards along. here the first card, with no metadata column
$main = Get-MainLeft; $inner = (Get-Width) - $main - 28
$card = [math]::Min(160, [math]::Floor($inner))
$script:name = 'hap_64.mov'; DoubleClick-At ($main + 14 + $card / 2) (32 + 36 + 36 + 14 + $card * 9 / 32)
Assert-Frame 'a double click opens the card it was on' 0 3
# left from the grid's first card goes back to the columns, home selects the folder of shots there and the main area
# shows it; right enters it on its first clip, down goes to the next
Send-Key 0x4F; Start-Sleep -Milliseconds 500; Send-Key 0x25; Send-Key 0x24; Start-Sleep -Milliseconds 500; Send-Key 0x27; Send-Key 0x28
$script:name = 'wall_v012.mov'; Send-Key 0x0D; Assert-Frame 'the keys walk to a clip in a folder and enter opens it' 0 3
Send-Key 0x4F; Assert-Title 'O lays the browser over it' ' . browser$'
# backspace goes up a folder, where down selects the clip after the folder of shots
Start-Sleep -Milliseconds 500; Send-Key 0x08; Send-Key 0x28
$script:name = 'hap_64.mov'; Send-Key 0x0D; Assert-Frame 'backspace and enter on another clip open it' 0 3
Send-Key 0xDD; Assert-Frame 'in place of the first: ] finds no other tab' 0 3
# letters select by name. a posted key is typed as a keyboard's is, its character too. the player has no use for X,
# and the first letter after O must still reach the browser
Send-Key 0x4F; Start-Sleep -Milliseconds 500; Send-Key 0x58
$script:name = 'x_roll.mov'; Send-Key 0x0D; Assert-Frame 'a letter selects the first name that starts with it' 0 3
Send-Key 0x4F; Start-Sleep -Milliseconds 500; Send-Key 0x50; Send-Key 0x52
$script:name = 'prores_64.mov'; Send-Key 0x0D; Assert-Frame 'letters typed together select by the first letters of a name' 0 4
Send-Key 0x4F; Assert-Title 'the browser is over the clip again' ' . browser$'
# a double click on nothing opens nothing, however recently a clip was clicked: here its row, the fourth of the last
# column (the metadata column is up, so the columns have less room), then the empty grid at the bottom
$main = Get-MainLeft -Meta
Click-At ($main - 84) (32 + 36 + 8 + 26.25 * 3.5); Start-Sleep -Milliseconds 1000
DoubleClick-At ($main + 100) ((Get-Height) - 80); Start-Sleep -Milliseconds 1000
Assert-Title 'a double click on nothing opens nothing' ' . browser$'
Send-Key 0x1B; Assert-Frame 'escape goes back to the clip' 0 4
# the selected card's actions at the foot of the metadata column (fig. 28, less its "new tab", which the owner had
# no use for): open and reveal, 25 high and 12 from the bottom, from 15 in, 44.4 and 57.6 wide with 6 between.
# only open is pressed: reveal would put an explorer window in front of whoever is at the pc
Send-Key 0x4F; Assert-Title 'the browser is over the clip once more' ' . browser$'; Start-Sleep -Milliseconds 500
Click-At (-316 + 15 + 22) -24.5
Assert-Frame 'open, at the foot of the metadata column, opens the selected card' 0 4
Stop-Player
# the folders files were opened from, newest first: the tree's last, the folder of shots before
$kept = Get-Content -LiteralPath (Join-Path $env:APPDATA 'eyepiece\settings.txt')
Confirm-That 'the folders files were opened from are kept as the recent ones, the newest first' ($kept -contains "browser_recent = $tree | $shots") "the settings say: $($kept -match 'browser_recent')"
# reveal (fig. 28) is not pressed here: it would put an explorer window in front of whoever is at the pc

# ---- nothing changes size when something is selected (the owner, 2026-12-06: "zero resize at all on any
# selection"). a card pressed brings in the metadata column, and the main area gives it the room, as on a wide screen
# where every column fits: here the main area keeps all it can, so the columns are the path's last two. the card's
# white outline, 2 above its picture, is looked at in the window's own picture as often as one can be taken from the
# press on: it is always a card's 160 and its outline's 1 at each side wide, never more or less, on the way or after
Set-Content -LiteralPath (Join-Path $env:APPDATA 'eyepiece\settings.txt') -Value "browser_folder = $tree", 'mute = on', 'play_on_open = off', 'browser_main_width = 5000'
Start-Player
Assert-Title 'the browser is up, nothing selected' '^eyepiece$'
Start-Sleep -Milliseconds 2000
$main = 150 + 2 * 168; $card = 160
$row = [int](117 * (Get-Scale)); $wanted = [math]::Round(162 * (Get-Scale))
$before = [EyepiecePicture]::LongestBright($script:h, $row)
Move-Pointer ($main + 14 + $card / 2) (32 + 36 + 36 + 14 + $card * 9 / 32)
# with no wait after the press: the slide is over in 0.18 s
Click-At ($main + 14 + $card / 2) (32 + 36 + 36 + 14 + $card * 9 / 32) -Again
$widths = foreach ($i in 1..40) { [EyepiecePicture]::LongestBright($script:h, $row) }
$outlines = @($widths | Where-Object { $_ -ge 50 })
$off = @($outlines | Where-Object { [math]::Abs($_ - $wanted) -gt 1 })
Confirm-That 'a card pressed keeps its size while the metadata column slides in, and after' ($before -lt 50 -and $outlines.Count -ge 20 -and $off.Count -eq 0) "outline widths seen, in display pixels: $($widths -join ' '), where a card is $wanted (before the press: $before)"
Stop-Player

# ---- the mini player (the owner's ask, 2026-12-07): a click on the picture at the top of the metadata column plays
# the selected card's video there, with its sound (muted here), and a white line marks the place; at its end the
# poster and the play glyph come back. a click while it plays pauses it, and the picture holds. a still's picture
# takes no click. the picture is the column's 316 less 29 wide from 15 in, and 12 under the path line, at 16:9: 287 x
# 161. the clip is a second of gray with a tone, so what moves on it is the line
$miniDir = Join-Path $env:APPDATA 'mini'
New-Item -ItemType Directory $miniDir | Out-Null
Copy-Item -LiteralPath (Join-Path $media 'tone48_stereo.mov') -Destination (Join-Path $miniDir 'a_tone.mov')
Copy-Item -LiteralPath (Join-Path $media 'still_8bit.png') -Destination (Join-Path $miniDir 'b_still.png')
Set-Content -LiteralPath (Join-Path $env:APPDATA 'eyepiece\settings.txt') -Value "browser_folder = $miniDir", 'mute = on', 'play_on_open = off'
Start-Player
Assert-Title 'the browser is up on the mini player''s folder' '^eyepiece$'
Start-Sleep -Milliseconds 2000
$cardY = 32 + 36 + 36 + 14 + 160 * 9 / 32
Click-At ((Get-MainLeft) + 14 + 80) $cardY; Start-Sleep -Milliseconds 1000
$picture = @(-301, 80, -14, 241); $middle = @(-157.5, 160.5); $away = @(((Get-MainLeft -Meta) + 100), ((Get-Height) - 80))
Move-Pointer @away
$poster = Get-Pixels @picture
Click-At @middle; Move-Pointer @away
$playing = Get-Pixels @picture; Start-Sleep -Milliseconds 250; $later = Get-Pixels @picture
Confirm-That 'a click on the column''s picture plays the video there: its place moves' ((Get-Changed $playing $later) -gt 0) "$(Get-Changed $playing $later) pixels changed in 250 ms"
Start-Sleep -Milliseconds 1500
Confirm-That 'at its end the poster and the play glyph come back' ((Get-Changed $poster (Get-Pixels @picture)) -eq 0) "$(Get-Changed $poster (Get-Pixels @picture)) pixels differ from before it played"
Click-At @middle; Start-Sleep -Milliseconds 300; Click-At @middle -Again; Move-Pointer @away
$paused = Get-Pixels @picture; Start-Sleep -Milliseconds 300; $held = Get-Pixels @picture
Confirm-That 'a click while it plays pauses it, and the picture holds where it was' (((Get-Changed $paused $held) -eq 0) -and ((Get-Changed $poster $paused) -gt 0)) "$(Get-Changed $paused $held) pixels changed while paused, $(Get-Changed $poster $paused) differ from the poster"
Click-At ((Get-MainLeft -Meta) + 14 + 80 + 172) $cardY; Start-Sleep -Milliseconds 1000; Move-Pointer @away
$still = Get-Pixels @picture
Click-At @middle; Move-Pointer @away; Start-Sleep -Milliseconds 500
Confirm-That 'a still''s picture takes no click' ((Get-Changed $still (Get-Pixels @picture)) -eq 0) "$(Get-Changed $still (Get-Pixels @picture)) pixels changed"
Assert-Title 'and nothing was opened in a tab' '^eyepiece$'
Stop-Player
foreach ($made in (Join-Path $miniDir 'a_tone.mov'), (Join-Path $miniDir 'b_still.png'), $miniDir) {
    if (Test-Path -LiteralPath $made) { Write-Host "removing $made"; Remove-Item -LiteralPath $made }
}

# ---- an arrow to the next image shows nothing for a frame (the owner's catch, 2026-12-06): the image on its way said
# nothing yet, and an empty toast stood at the foot of the window for the frame before it was up. three copies of one
# image, so the window's picture does not change as they are stepped through; where a toast stands is looked at as
# often as it can be from each press, both ways, five times
$steps = Join-Path $env:APPDATA 'steps'
New-Item -ItemType Directory $steps | Out-Null
foreach ($n in 'a', 'b', 'c') { Copy-Item -LiteralPath (Join-Path $media 'still_8bit.png') -Destination (Join-Path $steps "$n.png") }
Set-Content -LiteralPath (Join-Path $env:APPDATA 'eyepiece\settings.txt') -Value 'mute = on', 'play_on_open = off'
Start-Player (Join-Path $steps 'a.png')
Start-Sleep -Milliseconds 1500
$spot = @(((Get-Width) / 2 - 10), -(64 + 30), ((Get-Width) / 2 + 10), -64)
$calm = Get-Pixels @spot
$flashed = 0
foreach ($key in 0x27, 0x25, 0x27, 0x25, 0x27) {
    [void][EyepieceE2e]::PostMessage($script:h, 0x100, [IntPtr]$key, [IntPtr]0)
    foreach ($i in 1..12) { if ((Get-Changed $calm (Get-Pixels @spot)) -gt 0) { $flashed++ } }
    Start-Sleep -Milliseconds 400
}
Confirm-That 'stepping through images with the arrows flashes nothing where a toast stands' ($flashed -eq 0) "$flashed looks of 60 saw something there"
# and the window stays as it is: sized by hand, an arrow does not put it back to the image's size (seen 2026-12-06 on
# the reel's shoot: each step sized the window to the next image)
Set-Size 900 520
Start-Sleep -Milliseconds 500
$sized = "$(Get-Width) x $(Get-Height)"
[void][EyepieceE2e]::PostMessage($script:h, 0x100, [IntPtr]0x27, [IntPtr]0)
Start-Sleep -Milliseconds 900
Confirm-That 'an arrow to the next image leaves the window the size it was' ("$(Get-Width) x $(Get-Height)" -eq $sized) "it was $sized and is $(Get-Width) x $(Get-Height)"
Stop-Player
foreach ($made in (Join-Path $steps 'a.png'), (Join-Path $steps 'b.png'), (Join-Path $steps 'c.png'), $steps) {
    if (Test-Path -LiteralPath $made) { Write-Host "removing $made"; Remove-Item -LiteralPath $made }
}

# ---- the address: a line across the top of the browser, right of the sidebar, with every folder from the drive
# down to the one shown. control + L makes it a field with the path selected: a folder's name typed over it goes into
# that folder, and the browser keeps where it is between runs, which is how this is read back
Set-Content -LiteralPath (Join-Path $env:APPDATA 'eyepiece\settings.txt') -Value "browser_folder = $tree", 'mute = on', 'play_on_open = off'
Start-Player
Start-Sleep -Milliseconds 1000
# pressed again once the field has the keyboard, it types no letter into it
Send-Key 0x4C 1 4; Start-Sleep -Milliseconds 400; Send-Key 0x4C 1 4; Start-Sleep -Milliseconds 300
Send-Char 'shots'; Send-Key 0x0D; Start-Sleep -Milliseconds 800
Stop-Player
$kept = Get-Content -LiteralPath (Join-Path $env:APPDATA 'eyepiece\settings.txt')
Confirm-That 'a folder''s name typed into the address goes into that folder' ($kept -contains "browser_folder = $shots") "the settings say: $($kept -match 'browser_folder')"
# a press on a folder of the address goes to it: here the one above the folder shown. the names are 6.9 a letter in
# the address's type, from 108 in (after the three buttons), with 20.7 of " / " between them; the line's middle is
# 18 under the strip. the window is made wide enough for the whole address, which is otherwise cut short from the
# left to leave room for the buttons at its right
function Set-Wide { Set-Size 1700 700; Start-Sleep -Milliseconds 400 }
Start-Player
Set-Wide
Start-Sleep -Milliseconds 1000
$names = $shots -split '\\'
$x = 150 + 108; foreach ($part in $names[0..($names.Count - 3)]) { $x += $part.Length * 6.9 + 20.7 }
$crumb = $x + $names[-2].Length * 6.9 / 2
Click-At $crumb (32 + 18); Start-Sleep -Milliseconds 800
Stop-Player
$kept = Get-Content -LiteralPath (Join-Path $env:APPDATA 'eyepiece\settings.txt')
Confirm-That 'a press on a folder of the address goes to that folder' ($kept -contains "browser_folder = $tree") "the settings say: $($kept -match 'browser_folder')"
# a path that is not there: the browser says the folder cannot be read (the unit tests read the words), and the
# address takes the next path all the same, here a whole one
Start-Player
Start-Sleep -Milliseconds 1000
Send-Key 0x4C 1 4; Start-Sleep -Milliseconds 400; Send-Char 'nothere'; Send-Key 0x0D; Start-Sleep -Milliseconds 800
Send-Key 0x4C 1 4; Start-Sleep -Milliseconds 400; Send-Char $shots; Send-Key 0x0D; Start-Sleep -Milliseconds 800
Stop-Player
$kept = Get-Content -LiteralPath (Join-Path $env:APPDATA 'eyepiece\settings.txt')
Confirm-That 'after a path that is not there, the address goes to a whole path typed into it' ($kept -contains "browser_folder = $shots") "the settings say: $($kept -match 'browser_folder')"
# back and forward, the first two buttons at the left of the address: the browser goes along the folders it has
# shown. here from the tree into shots (typed) and to the tree again by its place in the address; two steps back and
# two forward end in the tree, whichever way they are asked for
function Test-Retrace([string]$by, [scriptblock]$back, [scriptblock]$forward) {
    Set-Content -LiteralPath (Join-Path $env:APPDATA 'eyepiece\settings.txt') -Value "browser_folder = $tree", 'mute = on', 'play_on_open = off'
    Start-Player
    Set-Wide
    Start-Sleep -Milliseconds 1000
    Send-Key 0x4C 1 4; Start-Sleep -Milliseconds 400; Send-Char 'shots'; Send-Key 0x0D; Start-Sleep -Milliseconds 800
    Click-At $crumb (32 + 18); Start-Sleep -Milliseconds 800
    # the tree, shots, the tree: two back and two forward end in the tree only if each went one folder along
    & $back; Start-Sleep -Milliseconds 500; & $back; Start-Sleep -Milliseconds 500; & $forward; Start-Sleep -Milliseconds 500; & $forward; Start-Sleep -Milliseconds 800
    Stop-Player
    $kept = Get-Content -LiteralPath (Join-Path $env:APPDATA 'eyepiece\settings.txt')
    Confirm-That "two steps back and two forward by $by end where they began" ($kept -contains "browser_folder = $tree") "the settings say: $($kept -match 'browser_folder')"
}
Test-Retrace 'the address''s buttons' { Click-At 171 50 } { Click-At 203 50 }
Test-Retrace 'alt with left and right' { Send-Key 0x25 1 2 } { Send-Key 0x27 1 2 }
# the side buttons say which of them in the high half of the message's first parameter, and carry the tests' mark
function Send-Side([int]$which) { [void][EyepieceE2e]::PostMessage($script:h, 0x20B, [IntPtr](($which -shl 16) -bor 0x8000), [IntPtr]0) }
Test-Retrace 'the mouse''s side buttons' { Send-Side 1 } { Send-Side 2 }
# read again, the third button, and f5 and control + R: a folder made since the browser listed the one it is in is
# not there until then. each is found by its first letter and entered, which the folder the browser ends in tells
$fresh = Join-Path $env:APPDATA 'fresh'; New-Item -ItemType Directory $fresh | Out-Null
Set-Content -LiteralPath (Join-Path $env:APPDATA 'eyepiece\settings.txt') -Value "browser_folder = $fresh", 'mute = on', 'play_on_open = off'
Start-Player
Start-Sleep -Milliseconds 1000
$late = $fresh
foreach ($again in { Click-At 235 50 }, { Send-Key 0x74 }, { Send-Key 0x52 1 4 }) {
    $late = Join-Path $late 'late'; New-Item -ItemType Directory $late | Out-Null
    & $again; Start-Sleep -Milliseconds 700
    # the letter comes with its key, as from a keyboard: a character alone after control + R would be taken for R's own
    Send-Key 0x4C; Start-Sleep -Milliseconds 300; Send-Key 0x0D; Start-Sleep -Milliseconds 500
}
Stop-Player
foreach ($made in $late, (Split-Path $late), (Split-Path (Split-Path $late)), $fresh) {
    if (Test-Path -LiteralPath $made) { Write-Host "removing $made"; Remove-Item -LiteralPath $made }
}
$kept = Get-Content -LiteralPath (Join-Path $env:APPDATA 'eyepiece\settings.txt')
Confirm-That 'the read-again button, f5 and control + R each show a folder made since the last listing' ($kept -contains "browser_folder = $late") "the settings say: $($kept -match 'browser_folder')"
# what the browser shows of a folder is chosen at the address's right end and kept: its icon, 30 x 28, stands 6 from
# the window's right, its middle 17.5 under the strip; its list opens 4 under it, 132 wide to its right edge, rows of
# 26 after 4
Set-Content -LiteralPath (Join-Path $env:APPDATA 'eyepiece\settings.txt') -Value "browser_folder = $tree", 'mute = on', 'play_on_open = off'
Start-Player
Start-Sleep -Milliseconds 1000
$viewAt = (Get-Width) - 6 - 15; $listTop = 32 + 17.5 + 14 + 4 + 4
Click-At $viewAt 49.5; Start-Sleep -Milliseconds 500
Click-At $viewAt ($listTop + 26 * 2.5); Start-Sleep -Milliseconds 500
Stop-Player
$kept = Get-Content -LiteralPath (Join-Path $env:APPDATA 'eyepiece\settings.txt')
Confirm-That 'the view chosen at the address''s right end is kept between runs' ($kept -contains 'browser_view = list') "the settings say: $($kept -match 'browser_view')"
# the sort's icon stands 2 left of the view's, its list the same: name, size, date modified, date created (windows keeps
# no date added), a rule of 9, ascending, descending. by size, largest first, the second row down after the folder of
# shots is prores_64.mov, where by name it is hap_64.mov. the sort is kept between runs
Set-Content -LiteralPath (Join-Path $env:APPDATA 'eyepiece\settings.txt') -Value "browser_folder = $tree", 'mute = on', 'play_on_open = off'
Start-Player
Start-Sleep -Milliseconds 1000
$sortAt = (Get-Width) - 6 - 30 - 2 - 15
Click-At $sortAt 49.5; Start-Sleep -Milliseconds 500
Click-At $sortAt ($listTop + 26 * 1.5); Start-Sleep -Milliseconds 500
Click-At $sortAt 49.5; Start-Sleep -Milliseconds 500
Click-At $sortAt ($listTop + 9 + 26 * 5.5); Start-Sleep -Milliseconds 500
Send-Key 0x28; Start-Sleep -Milliseconds 300; Send-Key 0x28
$script:name = 'prores_64.mov'; Send-Key 0x0D; Assert-Frame 'sorted by size, largest first, the largest file comes after the folders' 0 4
Stop-Player
$kept = Get-Content -LiteralPath (Join-Path $env:APPDATA 'eyepiece\settings.txt')
Confirm-That 'the sort chosen at the address''s right end is kept between runs' ($kept -contains 'browser_sort = size descending') "the settings say: $($kept -match 'browser_sort')"
# copy and paste in the field go by the clipboard, which is this pc's own: the check is left out when it holds more
# than plain text, which a test could not put back, and what it held is put back after
Add-Type -AssemblyName System.Windows.Forms
$held = [System.Windows.Forms.Clipboard]::GetDataObject()
$more = if ($held) { @($held.GetFormats() | Where-Object { $_ -notin 'System.String', 'UnicodeText', 'Text', 'OEMText', 'Locale' }) } else { @() }
if ($more.Count -eq 0) {
    $was = Get-Clipboard -Raw
    Set-Content -LiteralPath (Join-Path $env:APPDATA 'eyepiece\settings.txt') -Value "browser_folder = $shots", 'mute = on', 'play_on_open = off'
    Start-Player
    Start-Sleep -Milliseconds 1000
    Send-Key 0x4C 1 4; Start-Sleep -Milliseconds 400; Send-Key 0x43 1 4; Start-Sleep -Milliseconds 400
    $copied = Get-Clipboard -Raw
    Set-Clipboard -Value "`"$tree`""
    Send-Key 0x56 1 4; Start-Sleep -Milliseconds 300; Send-Key 0x0D; Start-Sleep -Milliseconds 800
    Stop-Player
    if ($was) { Set-Clipboard -Value $was } else { [System.Windows.Forms.Clipboard]::Clear() }
    $kept = Get-Content -LiteralPath (Join-Path $env:APPDATA 'eyepiece\settings.txt')
    Confirm-That 'control + C in the address copies the path selected in it' ($copied -eq $shots) 'the clipboard does not hold the path of the folder shown'
    Confirm-That 'control + V types a path into the address, in quotes as explorer copies one' ($kept -contains "browser_folder = $tree") "the settings say: $($kept -match 'browser_folder')"
} else { Write-Host 'skip  copy and paste in the address: the clipboard holds more than plain text, which this test would not put back' }

# ---- a played folder: shift + enter plays the folder the browser shows, its clips one after another in name order,
# however the browser sorts them. here hap_64.mov (3 frames), prores_64.mov (4), x_roll.mov (3) and y_broken.mov, which
# is no clip at all; the one marked as not on the disk is left out
Set-Content -LiteralPath (Join-Path $env:APPDATA 'eyepiece\settings.txt') -Value "browser_folder = $tree", 'mute = on', 'play_on_open = off', 'browser_sort = size descending'
Start-Player
Start-Sleep -Milliseconds 1000
function Get-ClipUp { if ((Get-Title) -match ' . clip (\d) of 4') { [int]$Matches[1] } else { 0 } }
function Go-FirstClip { foreach ($i in 1..5) { if ((Get-ClipUp) -eq 1) { break }; Send-Key 0x27 1 4; Start-Sleep -Milliseconds 500 } }
# the title is left alone during play: space stops it, and then it says where the folder is. it has played for
# longer than its three clips last, so it has gone round past the file that does not open
Send-Key 0x0D 1 1; Start-Sleep -Milliseconds 1500; Send-Key 0x20
Assert-Title 'shift + enter plays the folder, past the file that does not open, without the one not on the disk' ' / \d . .* . clip [123] of 4( . \d+ held at cuts)?$'
Go-FirstClip
Assert-Title 'the first clip is the first by name' '^hap_64\.mov . \d / 3 . .* . clip 1 of 4'
Send-Key 0x27 1 4; Assert-Title 'control + right goes to the next clip' '^prores_64\.mov . .* . clip 2 of 4'
Send-Key 0x25 1 4; Assert-Title 'control + left goes back' '^hap_64\.mov . .* . clip 1 of 4'
Send-Key 0x25 1 4; Assert-Title 'control + left from the first clip goes round to the last, which does not open and says why' '^eyepiece . .*y_broken\.mov'
Send-Key 0x25 1 4; Assert-Title 'and control + left again goes on to the clip before it' '^x_roll\.mov . .* . clip 3 of 4'
Go-FirstClip
# the folder's tab (fig. 14): its back arrow, then "browse /" from 28 (8 letters 6.9 wide), then the count, "1 of 4",
# between two arrows 16.9 wide with their room. the arrows do what the page keys do
Click-At 150 16; Assert-Title 'the arrow after the tab''s count goes to the next clip' '^prores_64\.mov . .* . clip 2 of 4'
Click-At 92 16; Assert-Title 'the arrow before it goes back' '^hap_64\.mov . .* . clip 1 of 4'
# a click on the count lists the folder's clips under the tab: 8 in from the left and 8 under the strip, a heading,
# then rows 23 high. a click on the third row goes to the third clip; esc puts the list away
Click-At 121 16; Start-Sleep -Milliseconds 400; Click-At 100 133
Assert-Title 'a click on a row of the folder''s list goes to that clip' '^x_roll\.mov . \d / 3 . .* . clip 3 of 4'
Send-Key 0x1B
Go-FirstClip
# a folder opens on loop all, which the title leaves unsaid; R goes to off, one, and all again
Send-Key 0x52; Assert-Title 'R on a folder turns looping off' ' . loop off . clip 1 of 4'
Send-Key 0x20
Assert-Title 'with looping off the folder plays through once and stops on the last frame of its last clip that opens' '^x_roll\.mov . 2 / 3 . .* . loop off . clip 3 of 4'
Send-Key 0x52; Assert-Title 'R again loops the one clip' ' . loop one . clip 3 of 4'
Send-Key 0x20; Start-Sleep -Milliseconds 700; Send-Key 0x20
Assert-Title 'which play then stays in' '^x_roll\.mov . \d / 3 . .* . loop one . clip 3 of 4'
Send-Key 0x52
Wait-Title 'and R again is all: nothing about the loop in the title' { param($t) $t -match ' . clip 3 of 4' -and $t -notmatch ' loop ' } 'clip 3 of 4 and no loop mode'
Stop-Player
# a folder given to the player at launch opens in the browser, as a dropped one does: here the folder of shots, while
# the settings name the tree. the browser keeps the folder it is in between runs, which is how this is read back
Start-Player $shots
Assert-Title 'a folder given at launch opens the browser' '^eyepiece$'
Start-Sleep -Milliseconds 500
Stop-Player
$kept = Get-Content -LiteralPath (Join-Path $env:APPDATA 'eyepiece\settings.txt')
Confirm-That 'on that folder' ($kept -contains "browser_folder = $shots") "the settings say: $($kept -match 'browser_folder')"
# what the section made, file by file, then its folders, each named before it goes. nothing recursive
foreach ($made in @($copies.Keys) + (Join-Path $tree 'notes.txt'), (Join-Path $tree 'y_broken.mov'), $shots, $tree, $above, $wrap) {
    if (Test-Path -LiteralPath $made) { Write-Host "removing $made"; Remove-Item -LiteralPath $made }
}

# ---- a folder played with its subfolders: its own clips first, then each subfolder's in name order, depth first.
# z_own.mov comes first though it sorts after the folders; the two 01_dusk.mov are told apart by their frames (dome's
# is prores, 4). a junction back to the top is not gone into: it would loop. control + shift + enter plays it, and so
# does the browser's right-click menu, on the folder shown and on a folder's row
$nest = Join-Path $env:APPDATA 'nest'; $dome = Join-Path $nest 'dome'; $inner = Join-Path $dome 'inner'; $wall = Join-Path $nest 'wall'
$nestCopies = [ordered]@{ (Join-Path $nest 'z_own.mov') = 'hap_64.mov'; (Join-Path $dome '01_dusk.mov') = 'prores_64.mov'; (Join-Path $inner 'b.mov') = 'hapq_64.mov'; (Join-Path $wall '01_dusk.mov') = 'hap_64.mov' }
New-Item -ItemType Directory $nest, $dome, $inner, $wall | Out-Null
foreach ($to in $nestCopies.Keys) { Copy-Item -LiteralPath (Join-Path $media $nestCopies[$to]) -Destination $to }
$loop = Join-Path $nest 'loop'
New-Item -ItemType Junction -Path $loop -Target $nest | Out-Null
Confirm-That 'the tree has a junction back to its top' ((Get-Item -LiteralPath $loop).LinkType -eq 'Junction') "$loop is $((Get-Item -LiteralPath $loop).LinkType)"
function Get-ClipOf([int]$count) { if ((Get-Title) -match " . clip (\d) of $count") { [int]$Matches[1] } else { 0 } }
function Go-First([int]$count) { foreach ($i in 1..($count + 1)) { if ((Get-ClipOf $count) -eq 1) { break }; Send-Key 0x27 1 4; Start-Sleep -Milliseconds 500 } }
# the browser in the tree's top, in a window of known size with nothing selected: no metadata column, and the main
# area after the columns, its path line 18 under the address
function Start-Nest {
    Set-Content -LiteralPath (Join-Path $env:APPDATA 'eyepiece\settings.txt') -Value "browser_folder = $nest", 'mute = on', 'play_on_open = off'
    Start-Player
    Set-Size 1240 800
    Start-Sleep -Milliseconds 1000
    $script:mainLeft = Get-MainLeft
}
Start-Nest
Send-Key 0x0D 1 5; Start-Sleep -Milliseconds 1500; Send-Key 0x20
Assert-Title 'control + shift + enter plays the folder with its subfolders, and not through the junction' ' . clip [1-4] of 4( . \d+ held at cuts)?$'
Go-First 4
Assert-Title 'the folder''s own clip is first' '^z_own\.mov . \d / 3 . .* . clip 1 of 4'
Send-Key 0x27 1 4; Assert-Title 'then the first subfolder''s' '^01_dusk\.mov . \d / 4 . .* . clip 2 of 4'
Send-Key 0x27 1 4; Assert-Title 'then the folder in it' '^b\.mov . .* . clip 3 of 4'
Send-Key 0x27 1 4; Assert-Title 'then the next subfolder''s, of the same name' '^01_dusk\.mov . \d / 3 . .* . clip 4 of 4'
Stop-Player
# a right click on the main area's path line is on the folder shown: its menu's second row, 13 into the menu and 24 a
# row, plays it with its subfolders
Start-Nest
RightClick-At ($mainLeft + 30) 86; Click-At ($mainLeft + 90) (86 + 13 + 24 * 1.5)
Start-Sleep -Milliseconds 1500; Send-Key 0x20
Assert-Title 'play with subfolders, in the right-click menu of the folder shown, plays all four' ' . clip [1-4] of 4( . \d+ held at cuts)?$'
Stop-Player
# a right click on a folder's row selects it and offers it: open, play folder, play with subfolders. dome is the first
# row of the folder shown's column, the last before the main area, rows of 26.25 from 8 under the path line's top
Start-Nest
$rowAt = 32 + 36 + 8 + 26.25 / 2
RightClick-At ($mainLeft - 84) $rowAt; Click-At ($mainLeft - 24) ($rowAt + 13 + 24 * 2.5)
Start-Sleep -Milliseconds 1500; Send-Key 0x20
Assert-Title 'play with subfolders, in a folder''s right-click menu, plays that folder''s two' ' . clip [12] of 2( . \d+ held at cuts)?$'
Stop-Player
# copy path, the fourth row of a video's menu (open, open in a new tab, reveal), puts its path on the clipboard. z_own.mov
# is the fourth row of the column, after the three folders. the clipboard is put back after, as above
$held = [System.Windows.Forms.Clipboard]::GetDataObject()
$more = if ($held) { @($held.GetFormats() | Where-Object { $_ -notin 'System.String', 'UnicodeText', 'Text', 'OEMText', 'Locale' }) } else { @() }
if ($more.Count -eq 0) {
    $was = Get-Clipboard -Raw
    Start-Nest
    RightClick-At ($mainLeft - 84) ($rowAt + 26.25 * 3); Click-At ($mainLeft - 24) ($rowAt + 26.25 * 3 + 13 + 24 * 3.5)
    Start-Sleep -Milliseconds 400
    $copied = Get-Clipboard -Raw
    Stop-Player
    if ($was) { Set-Clipboard -Value $was } else { [System.Windows.Forms.Clipboard]::Clear() }
    Confirm-That 'copy path, in a video''s right-click menu, copies its path' ($copied -eq (Join-Path $nest 'z_own.mov')) "the clipboard held '$copied'"
} else { Write-Host 'skip  copy path: the clipboard holds more than plain text, which this test would not put back' }
# the junction first, as a link: removing a directory link removes the link and never what it leads to. then what the
# section made, file by file, then its folders. nothing recursive
Write-Host "removing the junction $loop"; [IO.Directory]::Delete($loop)
foreach ($made in @($nestCopies.Keys) + $inner, $dome, $wall, $nest) {
    if (Test-Path -LiteralPath $made) { Write-Host "removing $made"; Remove-Item -LiteralPath $made }
}

# ---- the browser's keys act in one place at a time, as in finder's column view, and what is selected there is lit:
# up and down move in the column the keys are in, right goes into a folder onto its first entry or into the grid on a
# video, left goes back out, and in the grid left and right go card by card over the ends of the rows. enter opens what
# is selected where the keys are, which the title names. the folders above the tree hold nothing else, and are as many
# as the columns that fit with the column alone showing, so those show only what the test made
$kwrap = Join-Path $env:APPDATA 'kwrap'; $kin = Join-Path $kwrap 'in'; $ka = Join-Path $kin 'a'; $kb = Join-Path $ka 'b'
$keys = Join-Path $kb 'keys'; $kshots = Join-Path $keys 'a_shots'; $kempty = Join-Path $keys 'b_empty'
New-Item -ItemType Directory $kwrap, $kin, $ka, $kb, $keys, $kshots, $kempty | Out-Null
$kcopies = [ordered]@{ (Join-Path $keys 'k1.mov') = 'hap_64.mov'; (Join-Path $keys 'k2.mov') = 'prores_64.mov' }
foreach ($n in 1..5) { $kcopies[(Join-Path $kshots "c$n.mov")] = 'hap_64.mov' }
foreach ($to in $kcopies.Keys) { Copy-Item -LiteralPath (Join-Path $media $kcopies[$to]) -Destination $to }
function Start-Keys([string]$view) {
    Set-Content -LiteralPath (Join-Path $env:APPDATA 'eyepiece\settings.txt') -Value "browser_folder = $keys", 'mute = on', 'play_on_open = off', "browser_view = $view"
    Start-Player; Start-Sleep -Milliseconds 1000
}
# enter opens what is selected where the keys are; O brings the browser back over it, as it was
function Open-Here([string]$clip, [int]$count, [string]$what) {
    $script:name = $clip; Send-Key 0x0D; Assert-Frame $what 0 $count
    Send-Key 0x4F; Start-Sleep -Milliseconds 500
}
Start-Keys 'both'
Send-Key 0x26
Open-Here 'k2.mov' 4 'up with nothing selected selects the last entry'
# home shows the folder of shots; right goes into it on its first clip, end to its last, right into the grid on that
# card, and four lefts there go card by card to the first, over the ends of the rows
Send-Key 0x24; Start-Sleep -Milliseconds 500; Send-Key 0x27; Send-Key 0x23; Send-Key 0x27; Send-Key 0x25 4
Open-Here 'c1.mov' 3 'in the grid, left goes card by card over the ends of the rows'
Send-Key 0x25; Send-Key 0x28
Open-Here 'c2.mov' 3 'left from the first card goes back to the column on it, where down moves on'
# lit: the row where the keys are, here the second clip in the last column, and not the folder of shots selected in the
# column before, on the way there. each row's room right of its name holds its fill alone
$last = (Get-MainLeft -Meta) - 168
$lit = Get-Bright ($last + 100) (76 + 26.25 + 4) ($last + 168 - 25) (76 + 26.25 * 2 - 4) -Any
$way = Get-Bright ($last - 168 + 100) (76 + 4) ($last - 25) (76 + 26.25 - 4) -Any
$room = Get-Area ((168 - 125) * (26.25 - 8))
Confirm-That 'the selection where the keys are is lit, and the one in the column before is not' ($lit -gt 0.8 * $room -and $way -lt 0.05 * $room) "$lit and $way pixels lit of $([math]::Round($room))"
# left goes to the column before, onto the folder of shots; down shows the empty folder, right goes nowhere from it,
# and down moves on to a clip
Send-Key 0x25; Send-Key 0x28; Start-Sleep -Milliseconds 500; Send-Key 0x27; Send-Key 0x28
Open-Here 'k1.mov' 3 'right on a folder with nothing in it goes nowhere'
Stop-Player
# with the column alone: up takes the last entry, right on a video goes nowhere, as there is no grid, and up moves on
Start-Keys 'list'
Send-Key 0x26; Send-Key 0x27; Send-Key 0x26
Open-Here 'k1.mov' 3 'with the column alone, right on a video goes nowhere'
Stop-Player
# with the cards alone the columns list folders only: right from nothing selected goes into the grid on its first
# card, and on to the next; left back to the first and out to the column, where down shows the folder of shots and
# right goes into its cards
Start-Keys 'gallery'
Send-Key 0x27; Send-Key 0x27
Open-Here 'k2.mov' 4 'with the cards alone, right from nothing selected goes into the cards'
Send-Key 0x25; Send-Key 0x25; Send-Key 0x28; Start-Sleep -Milliseconds 500; Send-Key 0x27
Open-Here 'c1.mov' 3 'and left out of them, down to a folder and right into its cards'
Stop-Player
foreach ($made in @($kcopies.Keys) + $kshots, $kempty, $keys, $kb, $ka, $kin, $kwrap) {
    if (Test-Path -LiteralPath $made) { Write-Host "removing $made"; Remove-Item -LiteralPath $made }
}

# ---- a network folder (fig. 29), through this pc's own share: the browser lists it and reads none of its files, so no
# poster is made, until the note's button asks for its previews; then its two clips get theirs. the folders are as deep
# as the columns that fit, so these list only what the test made
$share = Join-Path $env:APPDATA 'share'; $deep = Join-Path $share 'in'; $net = Join-Path $deep 'net'
$netCopies = [ordered]@{ (Join-Path $net 'hap_64.mov') = 'hap_64.mov'; (Join-Path $net 'prores_64.mov') = 'prores_64.mov' }
New-Item -ItemType Directory $share, $deep, $net | Out-Null
foreach ($to in $netCopies.Keys) { Copy-Item -LiteralPath (Join-Path $media $netCopies[$to]) -Destination $to }
$unc = '\\localhost\' + $net.Substring(0, 1) + '$' + $net.Substring(2)
# the main area kept 520 wide, as the settings have it from a drag of its edge: in the 360 it keeps by itself beside a
# path this deep, the note's button stands under its words, not at its right (fig. 29)
Set-Content -LiteralPath (Join-Path $env:APPDATA 'eyepiece\settings.txt') -Value "browser_folder = $unc", 'mute = on', 'play_on_open = off', 'browser_main_width = 520'
$had = (Get-Kept).Count
Start-Player
Start-Sleep -Milliseconds 3000
Confirm-That 'a network folder is listed and none of its files is read: no poster is made' ((Get-Kept).Count -eq $had) "$((Get-Kept).Count - $had) files of pictures made"
# the button stands at the note's right, 220 wide ("make previews · reads 2 files", 29 letters 6.9 wide, and its room)
# and centered on the note's height: found by its white edge, the first bright line under the path line
$top = Get-FirstBright -140 118 -134 436
Confirm-That 'the network folder''s note offers its previews' ($top -gt 0) 'no button found at the right of the note'
if ($top -gt 0) { Click-At -137 ($top + 15) }
foreach ($i in 1..100) { if ((Get-Kept).Count -ge $had + 2) { break }; Start-Sleep -Milliseconds 100 }
Start-Sleep -Milliseconds 500
Confirm-That 'asked for, the network folder''s two clips get their posters' ((Get-Kept).Count -eq $had + 2) "$((Get-Kept).Count - $had) files of pictures made, for 2 clips"
Stop-Player
# played with its subfolders, a network folder is asked about first, with its count, and nothing plays; asked for again
# it plays what was counted
Start-Player
Start-Sleep -Milliseconds 2000
Send-Key 0x0D 1 5; Start-Sleep -Milliseconds 1500
Confirm-That 'control + shift + enter on a network folder asks first, and plays nothing' ((Get-Title) -eq 'eyepiece') "the title is '$(Get-Title)'"
Send-Key 0x0D 1 5; Start-Sleep -Milliseconds 1500; Send-Key 0x20
Assert-Title 'asked for again, it plays the folder''s two clips' ' . clip [12] of 2( . \d+ held at cuts)?$'
Stop-Player
foreach ($made in @($netCopies.Keys) + $net, $deep, $share) {
    if (Test-Path -LiteralPath $made) { Write-Host "removing $made"; Remove-Item -LiteralPath $made }
}

# ---- a render writes over the clip that is open: the new file takes its place, on the frame the old one was on.
# the copy is the test's own; the clip written over it is another of the test clips, 24 frames where it had 3
$render = Join-Path $env:APPDATA 'render.mov'
Copy-Item -LiteralPath (Join-Path $media 'hapq_64.mov') -Destination $render
Start-Player $render
Assert-Frame 'the clip that will be written over is open' 0 3
Send-Key 0x47 2; Assert-Frame 'on its last frame' 2 3
Copy-Item -LiteralPath (Join-Path $media 'h264_320.mp4') -Destination $render -Force
Assert-Title 'written over on disk, the new file is shown in its place, on the same frame' '^render\.mov . 2 / 24 . 320 . 180 . h\.264'
Stop-Player
Write-Host "removing $render"; Remove-Item -LiteralPath $render

# ---- sound: the keys and the bar's button set how loud the player is, and that is kept. the tests' settings are
# muted, and the clip stands still while they are not, so nothing is heard
$settings = Join-Path $env:APPDATA 'eyepiece\settings.txt'
Start-Player (Join-Path $media 'tone48_stereo.mov')
Assert-Frame 'a clip with sound is open' 0 24
# the sound button is the third from the right: on a clip with sound the meters stand between it and fullscreen
Send-Key 0x28; Click-At -87 -32
Stop-Player
$kept = Get-Content -LiteralPath $settings
Confirm-That 'down turns the volume down a tenth, and a click on the sound button ends the mute' (($kept -contains 'volume = 0.7') -and ($kept -contains 'mute = off')) "the settings say: $($kept -match 'volume|mute')"
($kept -replace '^mute = off$', 'mute = on') | Set-Content -LiteralPath $settings
Start-Player (Join-Path $media 'tone48_stereo.mov')
Send-Key 0x20; Start-Sleep -Milliseconds 1500; Send-Key 0x20
Assert-Title 'muted, it plays with its sound as its clock, and stops when asked' '^tone48_stereo\.mov . \d+ / 24 '
Stop-Player
Confirm-That 'and the mute is kept' ((Get-Content -LiteralPath $settings) -contains 'mute = on') 'the settings do not say mute = on'

# ---- files that do not list all their frames up front: their packets are counted on opening. mkv and webm keep
# milliseconds, so their rate is derived; the fragmented mp4's table stops at its first fragment; and frames of two
# lengths. each has 12 frames with a key frame every 4: steps cross them, and play runs to the end and back again
foreach ($clip in @(@('h264_64.mkv', '30 fps derived'), @('h264_frag_64.mp4', '30 fps'), @('vp9_64.webm', '30 fps derived'), @('h264_vfr_64.mp4', 'variable rate'))) {
    $file = $clip[0]; $n = [regex]::Escape($file); $r = [regex]::Escape($clip[1])
    Start-Player (Join-Path $media $file)
    Assert-Title "$file opens on frame 0 of all 12, at $($clip[1])" "^$n . 0 / 12 . 64 . 64 . .* . $r$"
    Send-Key 0x23; Assert-Title "${file}: end goes to the last frame" "^$n . 11 / 12 . .* . $r$"
    Send-Key 0x46 6; Assert-Title "${file}: six steps back, across a key frame" "^$n . 5 / 12 . .* . $r$"
    # with looping off, play forward stops on the last frame and backward on the first. a frame on the way that could
    # not be shown would be counted in the title
    Send-Key 0x24; Send-Key 0x52; Send-Key 0x20
    Assert-Title "${file}: plays to the last frame and stops there" "^$n . 11 / 12 . .* . $r( . \d+ late)? . loop off$"
    Send-Key 0x4A
    Assert-Title "${file}: plays backward to the first frame and stops there" "^$n . 0 / 12 . .* . $r( . \d+ late)? . loop off$"
    Send-Key 0x52
    Stop-Player
}

# ---- what cannot be opened says why, and the window stays
Start-Player (Join-Path $media 'no such clip.mov')
Assert-Title 'a missing file says so' '^eyepiece . .*no such clip\.mov'
Stop-Player

# ---- one player: a second launch hands its file to the window already open and exits, having made no window
# the tests' own player windows, by the class the player names after EYEPIECE_INSTANCE, whatever their titles
# (powershell would pass a plain $null as an empty title)
function Get-Players { $n = 0; $w = [IntPtr]::Zero; while (($w = [EyepieceE2e]::FindWindowEx([IntPtr]::Zero, $w, "eyepiece-$env:EYEPIECE_INSTANCE", [NullString]::Value)) -ne [IntPtr]::Zero) { $n++ }; $n }
# starts the program again: it must exit with 0 within a few seconds and leave one player window
function Start-Again([string]$what, [hashtable]$how) {
    $again = Start-Process $Exe -PassThru @how
    # a process that ends this soon keeps its exit code only for a handle asked for before it ends
    [void]$again.Handle
    $exited = $again.WaitForExit(5000)
    if (-not $exited) { $again.Kill() }
    Confirm-That $what ($exited -and $again.ExitCode -eq 0 -and (Get-Players) -eq 1) "exited: $exited, exit code $(if ($exited) { $again.ExitCode }), $(Get-Players) player window(s)"
}
# the first player runs in the tests folder, where the relative path given below names nothing
Push-Location $PSScriptRoot; Start-Player (Join-Path $media 'hapq_64.mov'); Pop-Location
Assert-Frame 'the first player opens its clip' 0 3
Start-Again 'a second launch with a file exits at once, and no second window opens' @{ ArgumentList = "`"$(Join-Path $media 'prores_64.mov')`"" }
$script:name = 'prores_64.mov'; Assert-Frame 'the first window now shows the second launch''s file' 0 4 'software'
Start-Again 'a launch with a path relative to its own folder exits at once too' @{ ArgumentList = 'hap_64.mov'; WorkingDirectory = $media }
$script:name = 'hap_64.mov'; Assert-Frame 'and the first window opens that path, resolved from the launch''s folder' 0 3
# each file handed over got a tab of its own, and never took the place of what was open: the first clip is two tabs back
Send-Key 0xDB 2; $script:name = 'hapq_64.mov'; Assert-Frame 'the first clip is still there, in its own tab' 0 3
# the first and the last tab hold clips of one size and length: they change places on the same frame, a flip comparison
Send-Key 0x23; Send-Key 0xDB; $script:name = 'hap_64.mov'; Assert-Frame 'two clips of one size and length change places on the same frame' 2 3
Send-Key 0xDD; $script:name = 'hapq_64.mov'; Assert-Frame 'and back' 2 3
# a file dropped on the window opens in a tab of its own too. the drop is posted as the shell sends one: a list of
# names in memory (a 20-byte header that says where the names start and that they are wide, the one name, two ends)
Add-Type @'
using System; using System.Runtime.InteropServices; using System.Text;
public static class EyepieceDrop {
  [DllImport("kernel32.dll")] static extern IntPtr GlobalAlloc(uint flags, UIntPtr bytes);
  [DllImport("kernel32.dll")] static extern IntPtr GlobalLock(IntPtr h);
  [DllImport("kernel32.dll")] static extern bool GlobalUnlock(IntPtr h);
  public static IntPtr Files(string path) {
    byte[] name = Encoding.Unicode.GetBytes(path + "\0\0");
    IntPtr h = GlobalAlloc(0x42, (UIntPtr)(20 + name.Length));
    IntPtr at = GlobalLock(h);
    Marshal.WriteInt32(at, 0, 20); Marshal.WriteInt32(at, 16, 1);
    Marshal.Copy(name, 0, IntPtr.Add(at, 20), name.Length);
    GlobalUnlock(h);
    return h;
  }
}
'@
[void][EyepieceE2e]::PostMessage($script:h, 0x233, [EyepieceDrop]::Files((Join-Path $media 'h264_64.mp4')), [IntPtr]::Zero)
$script:name = 'h264_64.mp4'; Assert-Frame 'a file dropped on the window opens' 0 12
Send-Key 0xDD; $script:name = 'hapq_64.mov'; Assert-Frame 'in a tab of its own: what was open is still there, on its frame' 2 3
# a folder dropped on the window opens in the browser, laid over the clip that is up (the owner's ask, 2026-12-06):
# here a folder of three images and nothing else
$dropped = Join-Path $env:APPDATA 'dropped'
New-Item -ItemType Directory $dropped | Out-Null
$images = [ordered]@{ (Join-Path $dropped 'a.png') = 'still_8bit.png'; (Join-Path $dropped 'b.jpg') = 'still.jpg'; (Join-Path $dropped 'c.png') = 'still_16bit.png' }
foreach ($to in $images.Keys) { Copy-Item -LiteralPath (Join-Path $media $images[$to]) -Destination $to }
# the volume as it stands, which the arrows on the images below must leave as it is
$volume = @((Get-Content -LiteralPath $settings) -match '^volume')
[void][EyepieceE2e]::PostMessage($script:h, 0x233, [EyepieceDrop]::Files($dropped), [IntPtr]::Zero)
Assert-Title 'a folder dropped on the window opens in the browser, over the clip' '^hapq_64\.mov . .* . browser$'
# a folder of images alone plays them, with stills in a played folder off: shift + enter. a held still's transport
# stands still, so the title follows it while it plays
Start-Sleep -Milliseconds 800; Send-Key 0x0D 1 1
Assert-Title 'shift + enter plays a folder of images alone, each held' '^a\.png . 0 / 1 . .* . clip 1 of 3( . \d+ held at cuts)?$'
Send-Key 0x27; Assert-Title 'the right arrow on a played image goes to the next' '^b\.jpg . 0 / 1 . .* . clip 2 of 3( . \d+ held at cuts)?$'
# an image opened alone: the arrows go through its folder's images in its place, round the ends
[void][EyepieceE2e]::PostMessage($script:h, 0x233, [EyepieceDrop]::Files((Join-Path $dropped 'a.png')), [IntPtr]::Zero)
Wait-Title 'a dropped image opens alone' { param($t) $t -match '^a\.png . 0 / 1' -and $t -notmatch ' clip \d' } 'a.png, no folder'
Send-Key 0x27; Wait-Title 'the right arrow on an image alone opens the next in its folder' { param($t) $t -match '^b\.jpg . 0 / 1' -and $t -notmatch ' clip \d' } 'b.jpg, no folder'
Send-Key 0x25 2; Assert-Title 'and the left arrow goes back, round the first to the last' '^c\.png . 0 / 1'
# up and down go through the images too, and turn no volume: an image has no sound
Send-Key 0x28; Assert-Title 'the down arrow on an image goes to the next, round the last to the first' '^a\.png . 0 / 1'
Send-Key 0x26; Assert-Title 'and the up arrow back' '^c\.png . 0 / 1'
[void][EyepieceE2e]::ShowWindow($script:h, 6); Start-Sleep -Milliseconds 400
$before = Get-Title
Start-Again 'a launch with no file exits at once' @{}
Start-Sleep -Milliseconds 400
Confirm-That 'and brings the minimized window back, its clip as it was' ((-not [EyepieceE2e]::IsIconic($script:h)) -and (Get-Title) -eq $before) "minimized: $([EyepieceE2e]::IsIconic($script:h)), title '$(Get-Title)', was '$before'"
Stop-Player
$kept = Get-Content -LiteralPath $settings
Confirm-That 'the arrows on the images left the volume as it was' ((@($kept -match '^volume') -join '') -eq ($volume -join '')) "the settings say: $($kept -match '^volume'), before: $volume"
# the image dropped is the newest of the files last opened, for the file menu; the images the arrows went to are not
$recent = @($kept -match '^recent_files = ') -join ''
Confirm-That 'a dropped file is the newest of the files last opened, and an arrow adds none' ($recent.StartsWith("recent_files = $(Join-Path $dropped 'a.png')") -and $recent -notmatch 'b\.jpg|c\.png') "the settings say: $recent"
# the dropped folder's copies, then the folder, each named before it goes. nothing recursive
foreach ($made in @($images.Keys) + $dropped) {
    if (Test-Path -LiteralPath $made) { Write-Host "removing $made"; Remove-Item -LiteralPath $made }
}

# ---- stills in a played folder (the owner's ask, 2026-11-26): with the setting on, a folder's lone still is one of
# its clips, held for the seconds set while play runs, and play then goes on as at a clip's end. the still is first by
# name, and with the loop off play stops on the clip after it, the folder's last
$held = Join-Path $env:APPDATA 'held'
New-Item -ItemType Directory $held | Out-Null
Copy-Item -LiteralPath (Join-Path $media 'still_8bit.png') -Destination (Join-Path $held 'a_still.png')
Copy-Item -LiteralPath (Join-Path $media 'hapq_64.mov') -Destination (Join-Path $held 'b_clip.mov')
Set-Content -LiteralPath $settings -Value 'mute = on', 'play_on_open = off', "browser_folder = $held", 'loop_folder = off', 'folder_stills = on', 'still_seconds = 3'
# the browser starts in the folder, and shift + enter plays it
Start-Player
Start-Sleep -Milliseconds 800; Send-Key 0x0D 1 1
# a held still's transport stands still, only its hold runs, so the title follows it while it plays
Assert-Title 'with stills on, a played folder''s lone still is one of its clips, and plays' '^a_still\.png . 0 / 1 . .* . loop off . clip 1 of 2$'
Assert-Title 'held its seconds, play goes on to the next clip, and stops at its end' '^b_clip\.mov . 2 / 3 . .* . loop off . clip 2 of 2( . \d+ held at cuts)?$'
Stop-Player
# the folder's two copies, then the folder, each named before it goes. nothing recursive
foreach ($made in (Join-Path $held 'a_still.png'), (Join-Path $held 'b_clip.mov'), $held) {
    if (Test-Path -LiteralPath $made) { Write-Host "removing $made"; Remove-Item -LiteralPath $made }
}

# the pictures the browser made, each named before it goes, then the folders made for them. nothing recursive
if (Test-Path -LiteralPath $previews) {
    foreach ($made in @(Get-ChildItem -LiteralPath $previews -File)) { Write-Host "removing $($made.FullName)"; Remove-Item -LiteralPath $made.FullName }
}
# and the encoders the first export found, kept beside them
foreach ($made in $previews, (Join-Path (Split-Path $previews) 'encoders.txt'), (Split-Path $previews), (Split-Path (Split-Path $previews)), $env:EYEPIECE_CACHE) {
    if (Test-Path -LiteralPath $made) { Write-Host "removing $made"; Remove-Item -LiteralPath $made }
}
# the tests' own settings: the file, then the two folders made for it; and the empty folders nvidia's driver may make
# under them for its compute cache. each named before it goes. nothing recursive
foreach ($made in (Join-Path $env:APPDATA 'eyepiece\settings.txt'), (Join-Path $env:APPDATA 'eyepiece'), (Join-Path $env:APPDATA 'NVIDIA\ComputeCache'), (Join-Path $env:APPDATA 'NVIDIA'), $env:APPDATA) {
    if (Test-Path -LiteralPath $made) { Write-Host "removing $made"; Remove-Item -LiteralPath $made }
}
if ($script:failed) { Write-Host "$($script:failed) check(s) failed"; exit 1 }
Write-Host 'all checks hold'
