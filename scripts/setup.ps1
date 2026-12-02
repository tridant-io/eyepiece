# once: fetches what the player builds against into third_party (ignored by git).
#   powershell -NoProfile -ExecutionPolicy Bypass -File scripts\setup.ps1
# safe to re-run: it skips what is already there, and it deletes nothing.
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$root = Join-Path (Split-Path $PSScriptRoot -Parent) 'third_party'
New-Item -ItemType Directory -Force $root | Out-Null

# ffmpeg: our lgpl build, shared libraries, one pinned commit (adr 0005). scripts\ffmpeg-win.sh made it; it and its
# source, which every release carries (scripts\release.ps1), are kept on the github release ffmpeg-<commit>
$ffCommit = '4d83136'
$ffAssets = @(
    @{ Name = "eyepiece-ffmpeg-$ffCommit-win64.zip"; Sha256 = '49BA9516CC73113E2EFC3494E1E9CF76AD6763954B5DD44E38062E53B97BBD8B' },
    @{ Name = "eyepiece-ffmpeg-$ffCommit-source.tar.xz"; Sha256 = 'FC800736749EDA21619A1ADF627158BEC744B4E1C01620C0577D05FEB63F540B' })
foreach ($a in $ffAssets) {
    $file = Join-Path $root $a.Name
    if (-not (Test-Path -LiteralPath $file)) {
        Write-Host "[setup] downloading $($a.Name)"
        Invoke-WebRequest "https://github.com/tridant-io/eyepiece/releases/download/ffmpeg-$ffCommit/$($a.Name)" -OutFile $file
    }
    if ((Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash -ne $a.Sha256) { throw "$file is not the pinned $($a.Name): move it aside and run this again" }
}
$ff = Join-Path $root 'ffmpeg'
$ffSource = Join-Path $ff 'source.txt'
if (Test-Path -LiteralPath $ff) {
    if (-not (Test-Path -LiteralPath $ffSource) -or ((Get-Content -LiteralPath $ffSource -TotalCount 1) -split ' ')[2] -ne $ffCommit) {
        throw "$ff is another ffmpeg than ours at $ffCommit`: move it aside and run this again"
    }
} else {
    $tmp = Join-Path $root 'ffmpeg-unzip'
    Expand-Archive (Join-Path $root $ffAssets[0].Name) -DestinationPath $tmp -Force
    Move-Item (Join-Path $tmp 'ffmpeg') $ff
}

# libclang, which reads ffmpeg's headers at build time. the pypi "libclang" wheel is a zip that holds the dll.
$lc = Join-Path $root 'libclang'
if (-not (Test-Path (Join-Path $lc 'libclang.dll'))) {
    Write-Host '[setup] downloading libclang'
    $meta = Invoke-RestMethod 'https://pypi.org/pypi/libclang/json'
    $url = ($meta.urls | Where-Object { $_.filename -like '*win_amd64.whl' } | Select-Object -First 1).url
    $whl = Join-Path $root 'libclang-win_amd64.zip'
    Invoke-WebRequest $url -OutFile $whl
    $tmp = Join-Path $root 'libclang-unzip'
    Expand-Archive $whl -DestinationPath $tmp -Force
    New-Item -ItemType Directory -Force $lc | Out-Null
    $dll = Get-ChildItem $tmp -Recurse -Filter 'libclang.dll' | Select-Object -First 1
    if (-not $dll) { throw 'libclang.dll not found inside the wheel' }
    Copy-Item $dll.FullName $lc
}

Write-Host ('[setup] ' + (& (Join-Path $ff 'bin\ffmpeg.exe') -hide_banner -version | Select-Object -First 1))
Write-Host ('[setup] libclang ' + [math]::Round((Get-Item (Join-Path $lc 'libclang.dll')).Length / 1MB) + ' MB')
