#!/bin/sh
# once, on the mac: builds an lgpl shared ffmpeg 9.0 with videotoolbox, and its program, into spike/third_party/ffmpeg (ignored by git),
# for macos 13 and later ($MACOSX_DEPLOYMENT_TARGET to change it): built without it, the libraries ask for the build
# machine's own macos, and the released app would open on nothing older.
#   sh spike/mac/setup.sh
# needs apple's command line tools and cmake. the source and build trees go to /private/tmp (about 0.5 GB); the install is
# about 40 MB.
set -eu
here=$(cd "$(dirname "$0")/.." && pwd)
prefix="$here/third_party/ffmpeg"
min=${MACOSX_DEPLOYMENT_TARGET:-13.0}
# one pinned commit for both systems (adr 0005): windows' is built from it too (scripts/ffmpeg-win.sh)
commit=4d831360c9353b7499398ff6ee2430341502bbf4   # release/9.0, 2026-11-24, "Update for 9.0.3"
branch=release/9.0
# a tree of its own for each minimum: make does not rebuild what was compiled for another
src=/private/tmp/eyepiece-ffmpeg-src-$min
mkdir -p "$here/third_party"
# hap's encoder needs google's snappy (bsd-3): a pinned release, built from source as a static library into the
# prefix and linked into libavcodec, so the app ships no library more. needs cmake
snappy=1.2.2
snappy_src=/private/tmp/eyepiece-snappy-$snappy-$min
[ -d "$snappy_src" ] || git clone --quiet --depth 1 --branch $snappy https://github.com/google/snappy.git "$snappy_src"
git -C "$snappy_src" log -1 --format="snappy source %h %cs $snappy"
cmake -S "$snappy_src" -B "$snappy_src/build" -DCMAKE_BUILD_TYPE=Release -DBUILD_SHARED_LIBS=OFF -DSNAPPY_BUILD_TESTS=OFF \
  -DSNAPPY_BUILD_BENCHMARKS=OFF -DCMAKE_POSITION_INDEPENDENT_CODE=ON -DCMAKE_OSX_DEPLOYMENT_TARGET="$min" \
  -DCMAKE_INSTALL_PREFIX="$prefix" > "$snappy_src/cmake.out" 2>&1
nice -n 10 cmake --build "$snappy_src/build" -j4 > "$snappy_src/build.out" 2>&1
cmake --install "$snappy_src/build" > "$snappy_src/install.out" 2>&1
if [ ! -d "$src" ]; then
  git init --quiet "$src"
  git -C "$src" fetch --quiet --depth 1 https://github.com/FFmpeg/FFmpeg.git $commit
  git -C "$src" -c advice.detachedHead=false checkout --quiet FETCH_HEAD
fi
cd "$src"
[ "$(git rev-parse HEAD)" = "$commit" ] || { echo "$src is not at $commit: move it aside" >&2; exit 1; }
# eyepiece's patches to ffmpeg (adr 0005), each applied once. the build is named for the commit and how many there are
patches=0
for p in "$here"/../scripts/ffmpeg-patches/*.patch; do
  if git apply --check "$p" 2>/dev/null; then git apply "$p"
  else git apply --reverse --check "$p" || { echo "$p does not apply" >&2; exit 1; }; fi
  patches=$((patches + 1))
done
git log -1 --format='ffmpeg source %h %cs'
# snappy is c++, whose runtime on a mac is libc++: ffmpeg's check asks for libstdc++, which apple no longer ships
sed -i '' 's/-lsnappy -lstdc++/-lsnappy -lc++/' configure
# no gpl or nonfree parts, nothing picked up from the machine by accident: the libraries the player links, and for
# export (adr 0011) the ffmpeg program with avfilter and swscale, audiotoolbox for aac and snappy for hap. no avdevice:
# the program runs without it
./configure --prefix="$prefix" --enable-shared --disable-static --disable-ffplay --disable-ffprobe --disable-avdevice \
  --disable-doc --disable-debug --disable-autodetect --enable-videotoolbox --enable-audiotoolbox --enable-zlib \
  --enable-libsnappy --extra-cflags="-mmacosx-version-min=$min -I$prefix/include" \
  --extra-ldflags="-mmacosx-version-min=$min -L$prefix/lib" > configure.out 2>&1
grep -E '^License' configure.out
# niced and on half the cores: this mac is somebody's desk machine
nice -n 10 make -j4 > make.out 2>&1
make install > install.out 2>&1
# what the notices say it was built from (scripts/notices.ps1 -Target aarch64-apple-darwin)
git log -1 --format="ffmpeg source %h-$patches %cs $branch" > "$prefix/source.txt"
cp COPYING.LGPLv2.1 "$prefix/LICENSE.txt"
git -C "$snappy_src" log -1 --format="snappy source %h %cs $snappy" > "$prefix/snappy-source.txt"
cp "$snappy_src/COPYING" "$prefix/snappy-LICENSE.txt"
# hap and hap q encode with it (a filter's picture: this build has no lavfi input, which is avdevice's)
for format in hap hap_q; do
  "$prefix/bin/ffmpeg" -hide_banner -loglevel error -filter_complex 'color=c=gray:s=64x64:d=0.1[o]' -map '[o]' -c:v hap -format $format -f null -
  echo "$format encodes"
done
ls "$prefix/lib" | grep -c dylib
