<img src="assets/icon/eyepiece.png" alt="the eyepiece icon" width="128">

# eyepiece

a video player for video professionals: extremely fast, lightweight, and only what you need.

<p><picture><source media="(prefers-color-scheme: dark)" srcset="assets/brand/tridant-star-turning-light.svg"><img src="assets/brand/tridant-star-turning.svg" alt="" width="18" height="18" align="absmiddle"></picture> a <a href="https://tridant.io">tridant</a> system</p>

![eyepiece playing a milky way time-lapse, tabs above, controls below](docs/images/hero.png)

- **opens at once, playing:** a 4K clip is on screen 269 ms (h.264) or 203 ms (hap q) after launch. medians of twelve launches on a 10-core Windows development machine, 2026-11-24.
- **true frames and pixels:** a step is one frame of the file, and at 100% one video pixel is one display pixel.
- **exact or labeled:** metadata comes from the file, and anything assumed is labeled.
- **your media is read-only:** trims, exports and notes are new files beside it, never over one.

https://github.com/user-attachments/assets/10cdebf4-ee97-412a-bbe3-04f22cc3f85d

## get it

download the [latest release](https://github.com/tridant-io/eyepiece/releases/latest).

- **Windows 11, 64-bit:** run `eyepiece-<version>-windows-setup.exe`. no admin prompt.
- **macOS 13 or later, Apple silicon:** open `eyepiece-<version>-macos.dmg` and drag eyepiece to Applications.

eyepiece is listed under **Open with** for videos and sound files, and checks for updates: a newer release shows a button to get it.

## use it

1. **open:** drop a file or folder on the window, or press **O** for the browser.
2. **play:** **space**. **step:** **F** and **G**, or **←** and **→**. the wheel scrubs.
3. **fullscreen:** **P** or a double-click. **esc** leaves, and from a clip goes back to the browser.
4. **find anything:** right-click for every command, and type to find one. **?** lists the keys. on a Mac, the menu bar has them too.

## what it does

- **tabs:** a file opened gets a tab. clips of one size flip on the same frame, to compare versions.
- **trim and export:** set in and out with **shift+[** and **shift+]**, save the trim, or export to h.264, prores, hap, png and platform presets with **ctrl+E**.
- **inspect:** zoom to 6400% with a pixel grid, guides, one channel, mirror and flip. a chip says whenever the picture differs from the file.
- **metadata:** **I** pins it. faults, such as missing frames, are amber.
- **loop analysis:** **A** plays the end into the start, to check a seam.
- **markup and notes:** **E** draws on the frame. notes are kept beside the clip, in the folder's `eyepiece.yaml`.
- **screenshots:** **S** saves the frame at full size, **shift+S** what you see.
- **the browser:** columns and cards you scrub with the pointer, and a picture that plays the selected file. network folders are look-only.
- **played folders:** a folder's clips, or its images, in one tab.
- **svg:** drawings open as stills and stay sharp at any zoom.
- **sound:** a sound file's waveform, spectrum and meters; a video's meters on the bar.

![the browser: address, folder columns, cards and metadata column](docs/images/browser.png)

the [guide](docs/guide.md) has every feature, key and format in detail.

## privacy

the update check is all eyepiece sends: at start and once a day it asks GitHub for the latest release, with only `eyepiece/<version>` as its user agent. settings turn it off. everything else stays on your machine.

## build from source

needs Windows, Rust (stable, msvc target) and the Visual Studio C++ build tools. the tests need a GPU with a video decoder.

```powershell
# once: downloads our LGPL FFmpeg build, its source and libclang into third_party
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\setup.ps1

cargo build --release
cargo run --release -- wall_v012.mov
cargo test
```

testing, packaging, releasing and the macOS build: [docs/development.md](docs/development.md).

## license

eyepiece is open source under the [Common Public Attribution License 1.0](LICENSE) (CPAL-1.0). Copyright (c) 2026 Tridant, Inc. every copy and derivative must show the attribution in Exhibit B of the license each time it runs. "eyepiece", "tridant", "a tridant system" and the tridant mark are trademarks of Tridant, Inc., not covered by the license: see [TRADEMARKS.md](TRADEMARKS.md).

eyepiece uses [FFmpeg](https://ffmpeg.org) under the [LGPLv2.1](https://www.gnu.org/licenses/old-licenses/lgpl-2.1.html), as separate libraries you may replace; each release carries its source (`eyepiece-ffmpeg-<build>-source.tar.xz`), with eyepiece's two small fixes to FFmpeg (`scripts/ffmpeg-patches`): DNxHR 4:4:4 that mixes RGB and Y'CbCr blocks, and its C inverse DCT, which wrapped at its limit on the Mac. the other notices ship with the program. Apple ProRes and ProRes are trademarks of Apple Inc.; where the system's decoder does not take a file, eyepiece plays ProRes with FFmpeg's decoder, which Apple has not certified. Avid, DNxHD and DNxHR are trademarks of Avid Technology, Inc.; eyepiece plays them with FFmpeg's decoder, which Avid has not certified.

## credits

the screenshots show six-second excerpts, without sound and re-encoded, of:

- [Moon Phase and Libration, 2026](https://svs.gsfc.nasa.gov/5587/): NASA's Scientific Visualization Studio, Ernie Wright, Noah Petro and James Tralie. public domain.
- [Thermonuclear Art](https://svs.gsfc.nasa.gov/12034/): NASA's Goddard Space Flight Center; the SDO Team, Genna Duberstein and Scott Wiessinger, producers. public domain.
- [Zoom into Webb's View of the Pillars of Creation](https://esawebb.org/videos/weic2216d/): NASA, ESA, CSA, and STScI, ESO, NOIRLab/NSF/AURA, T.A.Rector, B.A.Wolpa, ESA/Hubble, J. DePasquale, A. Koekemoer, A. Pagan, N. Bartmann, M. Zamani. [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/).
- [Dusk till dawn over Paranal](https://www.eso.org/public/videos/uhd_cm_paranal_3/): ESO / C. Malin. [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/).

none of them endorses eyepiece or tridant.
