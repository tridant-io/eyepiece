# Encodes use the hardware's and the system's own encoders

Export re-encodes h.264 and hevc only through the graphics card's encoder (nvidia nvenc, amd amf), apple's videotoolbox, or, on a pc with neither, windows' own media foundation encoder. Sound is aac from windows' media foundation or apple's audiotoolbox, or it is copied or written uncompressed. Our lgpl ffmpeg build (adr 0005) has no software h.264 or hevc encoder of its own (no x264, x265, openh264 or kvazaar), and the hardware is the fast path anyway.

The reason first given here, that the os and gpu makers had already licensed these encoders' patents, was wrong (checked 2026-12-02): nvidia's, amd's and intel's licenses leave codec patents to the application, and windows' and macos' cover only a consumer's personal use. How eyepiece stands on those patents is in adr 0005.

ProRes is encoded by apple's videotoolbox where the chip has a prores engine. Elsewhere it uses FFmpeg's encoder, labeled "ProRes (FFmpeg)", because apple calls that encoder unauthorized; "Apple ProRes" and "ProRes" are apple's trademarks, said so in about (adr 0005).

The owner agreed this on 2026-11-27, with the export panel's design: the review page "Eyepiece export panel", decisions 1 to 15. The licensing it rests on was checked on 2026-12-02 (adr 0005): eyepiece ships without a patent pool license, as other free, open-source players do, the owner's call.

## Measured, 2026-11-27

Each encoder was run for real: the pinned ffmpeg n9.0.2 on the dev pc (rtx 2080 ti), and homebrew's ffmpeg 7.1.1 on the test mac (a base m2), each to a null output or a short file.

- **Windows.**
  - Working: h264_nvenc and hevc_nvenc with `-rc vbr -cq`, h264_mf, aac_mf, prores_ks, hap, png.
  - Failing: hevc_mf, because microsoft's hevc extension isn't installed. h264_qsv and h264_amf, because there is no intel or amd hardware.
  - h264_mf in software makes constrained baseline only. Its hardware path failed format negotiation.
  - aac_mf gives at most 256 kb/s: asking for 384k gives 256k.
- **Mac.**
  - Working: h264_videotoolbox and hevc_videotoolbox with `-q:v`, and prores_videotoolbox. Prores ran in hardware on the base m2: 100 frames of 4k in about 1 s.
  - aac_at gives at most 320 kb/s.
- **The ffmpeg program.** ffmpeg.exe also loads avdevice, avfilter and swscale. That is 38.0 MB more than the four libraries shipped today (0.5 + 4.7 + 30.6 + 2.2), uncompressed.
- **The mac's build.** It was configured with `--disable-programs --disable-avdevice --disable-avfilter --disable-swscale` and without audiotoolbox, so export there needs those turned on. Its source is release/9.0, as on windows.
- **Hap on the mac** (2026-11-28, the owner's ask). The mac's build now has google's snappy 1.2.2 (BSD-3) built into libavcodec as a static library, as hap's encoder needs (`spike/mac/setup.sh`), so hap and hap q encode there too, and the app ships no library more. The probe finds `hap` on the base m2; the notices carry snappy's license. Windows' build had snappy already.
- **The probe, as export runs it** (the same evening). On the dev pc it found h264_nvenc, hevc_nvenc, h264_mf, aac_mf, prores_ks, hap, png and pcm_s24le, in 0.7 to 1.9 s. On the mac, with its ffmpeg rebuilt with the program, avfilter, swscale and audiotoolbox and still without avdevice, it found h264_videotoolbox, hevc_videotoolbox, prores_videotoolbox, aac_at, prores_ks, png and pcm_s24le, in 0.16 s. That build has no hap encoder: ffmpeg's needs snappy, which `--disable-autodetect` leaves out. The program with avfilter and swscale adds 5.5 MB to the mac's app (0.4 + 3.9 + 1.2).

So a platform's aac is the system's best: youtube asks 384 kb/s and gets 256 on windows and 320 on a mac. The preset says which.

## Consequences

- A machine with no hardware encoder and no media foundation h.264 has no h.264 export, and the preset says why. Hevc on windows needs microsoft's hevc extension.
- Windows' own h.264 encoder gives baseline profile only (measured 2026-11-26), so it is the fallback, not the default.
- Every platform preset's aac comes from the system. That is why export sound is not limited to copies and uncompressed audio.
- The first export probes which encoders this machine has and caches the answer, keyed by gpu, driver and ffmpeg version.
- No intel quick sync since 2026-12-02: our windows build leaves out intel's vpl dispatcher, which does not compile against msys2's headers, so an intel pc encodes with windows' own.
- Encoders and figures that come later: av1 (needs an rtx 40, intel arc, amd 7000 or newer), dnxhr, and hdr to sdr, which waits until a tone-mapping filter is checked in the lgpl build.
