#!/usr/bin/env bash
# builds the windows ffmpeg eyepiece ships (adr 0005): lgpl 2.1, shared libraries and the ffmpeg program, from the
# commit the mac's is built from (spike/mac/setup.sh), with no outside codec library. built in, all from pinned source
# and all permissive: zlib (png, exr) and google's snappy (hap's encoder), and the headers of nvidia's nvenc and amd's
# amf, whose runtimes come with the graphics driver. ffmpeg's own codecs are all there, as on the mac. no intel quick
# sync: its vpl dispatcher (v2.16.0) does not compile against msys2's headers, so intel's encoding is windows' own.
# run it in msys2's ucrt64 shell, after installing what it needs once:
#   pacman -S --needed git make diffutils tar xz mingw-w64-ucrt-x86_64-{gcc,nasm,pkgconf,cmake,ninja}
#   bash scripts/ffmpeg-win.sh <work folder>
# it leaves <work>/ffmpeg as scripts\setup.ps1 unpacks it (bin, include, lib, LICENSE.txt, a <part>-source.txt and
# <part>-LICENSE.txt for each part built in) and <work>/eyepiece-ffmpeg-<commit>-source.tar.xz, the source of all of
# it with both build scripts, which every release carries (scripts\release.ps1).
set -euo pipefail
ffmpeg=4d831360c9353b7499398ff6ee2430341502bbf4   # release/9.0, 2026-11-24, "Update for 9.0.3"
zlib=v1.3.2
snappy=1.2.2
nvenc=n12.1.14.1   # the oldest ffmpeg takes, so older drivers still encode
amf=v1.5.2         # the oldest ffmpeg takes

here=$(cd "$(dirname "$0")/.." && pwd)
work=$(mkdir -p "$1" && cd "$1" && pwd)
src="$work/src"          # the pinned trees, as they go into the source archive
deps="$work/deps"        # what the static parts install, for ffmpeg's configure
out="$work/ffmpeg"
mkdir -p "$src" "$deps/lib" "$deps/include"
[ -e "$out" ] && { echo "$out is there already: move it aside first" >&2; exit 1; }

# a tree at one tag or commit, fetched alone
fetch() { # name url ref
    [ -d "$src/$1" ] && return
    git init --quiet "$src/$1"
    git -C "$src/$1" fetch --quiet --depth 1 "$2" "$3"
    # as upstream has it, so eyepiece's patches apply
    git -C "$src/$1" -c advice.detachedHead=false -c core.autocrlf=false checkout --quiet FETCH_HEAD
}
fetch ffmpeg https://github.com/FFmpeg/FFmpeg.git $ffmpeg
# eyepiece's patches to ffmpeg (adr 0005), each applied once. the build is named for the commit and how many there are
patches=0
for p in "$here"/scripts/ffmpeg-patches/*.patch; do
    if git -C "$src/ffmpeg" apply --check "$p" 2>/dev/null; then git -C "$src/ffmpeg" apply "$p"
    else git -C "$src/ffmpeg" apply --reverse --check "$p" || { echo "$p does not apply" >&2; exit 1; }; fi
    patches=$((patches + 1))
done
fetch zlib https://github.com/madler/zlib.git refs/tags/$zlib
fetch snappy https://github.com/google/snappy.git refs/tags/$snappy
fetch nv-codec-headers https://github.com/FFmpeg/nv-codec-headers.git refs/tags/$nvenc
# amf's repository carries its binaries too: only its public headers are fetched, with the files at its root
if [ ! -d "$src/amf" ]; then
    git clone --quiet --depth 1 --branch $amf --filter=blob:none --sparse https://github.com/GPUOpen-LibrariesAndSDKs/AMF.git "$src/amf"
    git -C "$src/amf" sparse-checkout set amf/public/include
fi

jobs=$(nproc)
cmake_static() { # name, then its own options
    local name=$1; shift
    cmake -S "$src/$name" -B "$work/build-$name" -G Ninja -DCMAKE_BUILD_TYPE=Release -DBUILD_SHARED_LIBS=OFF \
        -DCMAKE_INSTALL_PREFIX="$deps" "$@" > "$work/$name-cmake.out" 2>&1
    cmake --build "$work/build-$name" -j "$jobs" > "$work/$name-build.out" 2>&1
    cmake --install "$work/build-$name" > "$work/$name-install.out" 2>&1
}
make -C "$src/zlib" -f win32/Makefile.gcc -j "$jobs" libz.a > "$work/zlib-build.out" 2>&1
cp "$src/zlib/libz.a" "$deps/lib/"
cp "$src/zlib/zlib.h" "$src/zlib/zconf.h" "$deps/include/"
cmake_static snappy -DSNAPPY_BUILD_TESTS=OFF -DSNAPPY_BUILD_BENCHMARKS=OFF
make -C "$src/nv-codec-headers" PREFIX="$deps" install > "$work/nv-codec-headers-install.out" 2>&1
mkdir -p "$deps/include/AMF"
cp -r "$src/amf/amf/public/include/." "$deps/include/AMF/"

# c++ (snappy) wants gcc's c++ runtime and, through it, winpthreads. they are linked in from their
# static archives, which a folder of their own puts ahead of the import libraries, so every dll needs only windows'
mkdir -p "$deps/static"
cp /ucrt64/lib/libstdc++.a /ucrt64/lib/libwinpthread.a /ucrt64/lib/libpthread.a "$deps/static/"

cd "$src/ffmpeg"
git log -1 --format='ffmpeg source %h %cs'
# only pkg-config files of the parts built here count, never msys2's own
export PKG_CONFIG_LIBDIR="$deps/lib/pkgconfig:$deps/share/pkgconfig"
# no gpl or nonfree parts, nothing picked up from the machine by accident: the libraries the player links and, for
# export (adr 0011), the ffmpeg program with avfilter and swscale, the encoders of the graphics card and of windows, and
# snappy for hap. d3d11va decodes for the player (src/media/dec.rs). no avdevice: nothing needs it
./configure --prefix="$out" --enable-shared --disable-static --disable-ffplay --disable-ffprobe --disable-avdevice \
    --disable-doc --disable-debug --disable-autodetect --enable-w32threads --enable-zlib --enable-libsnappy \
    --enable-d3d11va --enable-ffnvcodec --enable-nvenc --enable-amf --enable-mediafoundation \
    --pkg-config-flags=--static --extra-cflags="-I$deps/include" \
    --extra-ldflags="-L$deps/static -L$deps/lib -static-libgcc -static-libstdc++" > "$work/ffmpeg-configure.out" 2>&1
grep -E '^License|^x86 assembler' "$work/ffmpeg-configure.out"
make -j "$jobs" > "$work/ffmpeg-make.out" 2>&1
make install > "$work/ffmpeg-install.out" 2>&1
# the import libraries msvc links with, where the player's build looks for them (ffmpeg-sys-next), as btbn's had them
mv "$out"/bin/*.lib "$out/lib/"

# every dll and the program import windows' own libraries and each other, nothing else
for f in "$out"/bin/*.dll "$out"/bin/*.exe; do
    imports=$(objdump -p "$f" | sed -n 's/^\s*DLL Name: //p')
    [ -n "$imports" ] || { echo "objdump read no imports in $f" >&2; exit 1; }
    other=$(echo "$imports" | grep -viE '^(av|sw)[a-z]+-[0-9]+\.dll$|^api-ms-win-|^(kernel32|user32|advapi32|ole32|oleaut32|shell32|shlwapi|bcrypt|gdi32|mfplat|mf|mfuuid|d3d11|dxgi|ws2_32|secur32|psapi|cfgmgr32|ntdll|msvcrt|ucrtbase)\.dll$' || true)
    [ -z "$other" ] || { echo "$(basename "$f") needs $other" >&2; exit 1; }
    echo "$(basename "$f"): $(echo $imports)"
done

# what the notices say it was built from (scripts/notices.ps1), as the mac's: "<part> source <commit> <day> <ref>"
git log -1 --format="ffmpeg source %h-$patches %cs release/9.0" > "$out/source.txt"
cp COPYING.LGPLv2.1 "$out/LICENSE.txt"
part() { # name ref license-file
    git -C "$src/$1" log -1 --format="$1 source %h %cs $2" > "$out/$1-source.txt"
    cp "$3" "$out/$1-LICENSE.txt"
}
part zlib $zlib "$src/zlib/LICENSE"
part snappy $snappy "$src/snappy/COPYING"
# nvidia's headers carry their mit license in each file's head
part nv-codec-headers $nvenc <(sed -n '/Copyright/,/SOFTWARE\./p' "$src/nv-codec-headers/include/ffnvcodec/nvEncodeAPI.h" | sed 's/^ \* \{0,1\}//')
part amf $amf "$src/amf/LICENSE.txt"
# gcc's runtime is under its runtime library exception; the mingw-w64 runtime and winpthreads ask for their notices
cp /ucrt64/share/licenses/crt/COPYING.MinGW-w64-runtime.txt "$out/mingw-w64-runtime-LICENSE.txt"
cp /ucrt64/share/licenses/winpthreads/COPYING "$out/winpthreads-LICENSE.txt"
pacman -Q mingw-w64-ucrt-x86_64-crt mingw-w64-ucrt-x86_64-winpthreads mingw-w64-ucrt-x86_64-gcc > "$out/toolchain.txt"

# the source of everything built in, with the scripts that built it, for each release
short=$(git log -1 --format=%h)-$patches
cp "$here/scripts/ffmpeg-win.sh" "$here/spike/mac/setup.sh" "$src/"
cp -r "$here/scripts/ffmpeg-patches" "$src/"
tar -C "$src" --exclude=.git -cJf "$work/eyepiece-ffmpeg-$short-source.tar.xz" .
ls -l "$out/bin" "$work/eyepiece-ffmpeg-$short-source.tar.xz"
