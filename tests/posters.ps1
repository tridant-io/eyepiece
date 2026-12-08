# how long a folder's posters take in the player: a player of its own on the folder, with an empty cache of its own so
# every poster is made anew. it says when the first and the last poster were stored (by the cache's files), the
# player's memory while they were made and eight seconds after, and with -Out saves a picture of the window.
#   tests\posters.ps1 -Folder C:\clips [-Exe target\release\eyepiece.exe] [-Out posters.png]
# the folder under %TEMP% it makes for the player's settings and cache is left there.
param([string]$Folder, [string]$Exe = (Join-Path (Split-Path $PSScriptRoot -Parent) 'target\release\eyepiece.exe'), [string]$Out)
$ErrorActionPreference = 'Stop'
if (-not $Folder) { throw '-Folder names the folder' }
Add-Type -AssemblyName System.Drawing
Add-Type @'
using System; using System.Runtime.InteropServices;
public static class B {
  public struct R { public int L, T, Rt, B; }
  [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr dc, uint flags);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out R r);
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int w, int ht, uint flags);
}
'@
[void][B]::SetProcessDPIAware()
$env:PATH = (Join-Path (Split-Path $PSScriptRoot -Parent) 'third_party\ffmpeg\bin') + ";$env:PATH"
$env:EYEPIECE_POSTED_POINTER = '1'
$env:APPDATA = Join-Path $env:TEMP ("eyepiece-posters-" + [DateTime]::Now.Ticks)
New-Item -ItemType Directory -Force (Join-Path $env:APPDATA 'eyepiece') | Out-Null
Set-Content -LiteralPath (Join-Path $env:APPDATA 'eyepiece\settings.txt') -Value 'mute = on', 'play_on_open = off', "browser_folder = $Folder"
$env:EYEPIECE_CACHE = Join-Path $env:APPDATA 'os-cache'
$env:EYEPIECE_INSTANCE = "posters-$PID"
$category = New-Object System.Diagnostics.PerformanceCounterCategory('GPU Process Memory')
$counters = @{}
# the player's dedicated memory on the graphics card, in bytes
function Get-Gpu($id) {
    $gpu = 0
    try {
        foreach ($name in $category.GetInstanceNames()) {
            if ($name -like "pid_${id}_*") {
                if (-not $counters.ContainsKey($name)) { $counters[$name] = New-Object System.Diagnostics.PerformanceCounter('GPU Process Memory', 'Dedicated Usage', $name, $true) }
                $gpu += $counters[$name].NextValue()
            }
        }
    } catch {}
    $gpu
}
# the first look at the counters can take seconds: it is had before the clock starts
[void](Get-Gpu $PID)
$clock = [Diagnostics.Stopwatch]::StartNew()
$p = Start-Process $Exe -PassThru
$h = [IntPtr]::Zero
$sized = $false
$count = 0; $first = $null; $last = $null; $peakSet = 0; $peakGpu = 0
while ($true) {
    $p.Refresh()
    if (-not $sized -and $p.MainWindowHandle -ne [IntPtr]::Zero) { $h = $p.MainWindowHandle; [void][B]::SetWindowPos($h, [IntPtr]::Zero, 0, 0, 1900, 1300, 0x0006); $sized = $true }
    $now = @(Get-ChildItem -LiteralPath $env:EYEPIECE_CACHE -Recurse -Filter '*.previews' -ErrorAction SilentlyContinue).Count
    $t = $clock.Elapsed.TotalSeconds
    if ($now -ne $count) { if ($null -eq $first) { $first = $t }; $count = $now; $last = $t }
    if ($p.WorkingSet64 -gt $peakSet) { $peakSet = $p.WorkingSet64 }
    $gpu = Get-Gpu $p.Id; if ($gpu -gt $peakGpu) { $peakGpu = $gpu }
    # done when no poster has come for four seconds
    if (($null -ne $last -and $t - $last -gt 4) -or $t -gt 90) { break }
    Start-Sleep -Milliseconds 40
}
# at rest: eight seconds after the last poster
Start-Sleep -Seconds 4
$p.Refresh()
$restSet = $p.WorkingSet64; $restGpu = Get-Gpu $p.Id
if ($Out) {
    $r = New-Object B+R; [void][B]::GetWindowRect($h, [ref]$r)
    $bmp = New-Object System.Drawing.Bitmap ($r.Rt - $r.L), ($r.B - $r.T)
    $g = [System.Drawing.Graphics]::FromImage($bmp); $dc = $g.GetHdc(); [void][B]::PrintWindow($h, $dc, 2); $g.ReleaseHdc($dc); $g.Dispose()
    $bmp.Save($Out)
}
[void]$p.CloseMainWindow(); if (-not $p.WaitForExit(3000)) { $p.Kill() }
"{0} posters, first at {1:N2} s, last at {2:N2} s; peak {3:N0} MB and {4:N0} MB of gpu; at rest {5:N0} MB and {6:N0} MB of gpu" -f $count, $first, $last, ($peakSet / 1MB), ($peakGpu / 1MB), ($restSet / 1MB), ($restGpu / 1MB)
