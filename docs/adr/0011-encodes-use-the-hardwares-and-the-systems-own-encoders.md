# Encodes use the hardware's and the system's own encoders

Export re-encodes h.264 and hevc only through an encoder someone else licenses. That means the graphics card's (nvidia nvenc, intel quick sync, amd amf), apple's videotoolbox, or, on a pc with none of those, windows' own media foundation encoder. Sound is aac from windows' media foundation or apple's audiotoolbox, or it is copied or written uncompressed. Our lgpl ffmpeg build (adr 0005) has no x264 or x265, and software h.264, hevc and aac encoding carries patent exposure that the os and gpu makers have already licensed.

ProRes is encoded by apple's videotoolbox where the chip has a prores engine. Elsewhere it uses ffmpeg's encoder, labeled "ffmpeg prores", because apple calls that encoder unauthorized.

The owner agreed this on 2026-11-27, with the export panel's design: the review page "Eyepiece export panel", decisions 1 to 15. Counsel reviews the whole line before export ships.

## Consequences

- A machine with no hardware encoder and no media foundation h.264 has no h.264 export, and the preset says why. Hevc on windows needs microsoft's hevc extension.
- Windows' own h.264 encoder gives baseline profile only (measured 2026-11-26), so it is the fallback, not the default.
- Every platform preset's aac comes from the system. That is why export sound is not limited to copies and uncompressed audio.
- The first export probes which encoders this machine has and caches the answer, keyed by gpu, driver and ffmpeg version.
- Encoders and figures that come later: av1 (needs an rtx 40, intel arc, amd 7000 or newer), dnxhr, and hdr to sdr, which waits until a tone-mapping filter is checked in the lgpl build.
