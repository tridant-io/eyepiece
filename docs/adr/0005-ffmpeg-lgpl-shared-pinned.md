# FFmpeg as our own LGPL shared build, one pinned version

FFmpeg is used only as an LGPL build, shipped as separate shared libraries and never linked statically, with no GPL or non-free components, so the player itself stays free of copyleft. One commit is pinned for both systems, because the metadata and HAP code depend on behavior that changes between releases. Both builds are ours, made from source by `spike/mac/setup.sh` and `scripts/ffmpeg-win.sh`, with no outside codec library: only permissive parts are built in, each from pinned source. Every release carries the source of FFmpeg and of everything built into it, as FFmpeg's license checklist asks (ffmpeg.org/legal.html).

## Consequences

- No x264, x265 or other GPL encoders or filters. (The player no longer only decodes: trim and export write files, see adr 0009; which encoders an export uses, see adr 0011.)
- Through 0.3.6, Windows shipped BtbN's general LGPL build. It enabled 59 outside libraries and interfaces, among them software H.264, HEVC and VVC encoders (OpenH264, kvazaar, vvenc), and the release carried none of their notices. It was LGPL v3, which asks for the GPL's text as well, and its source link pointed at builds that BtbN removes after a while. Our own build replaced it in 0.3.7 (2026-12-02). Older releases stay as they were.
- FFmpeg's ProRes and NotchLC decoders are unofficial. Nothing found bars them: no patent and no suit (checked 2026-12-02). Apple ProRes and ProRes are Apple's trademarks, said so in about and the readme.
- Patents: the pools for H.264, HEVC and AAC do not exempt free software, and the graphics card makers and Windows and macOS leave that license to the application. eyepiece ships as other free, open-source players do, without a pool license (the owner, 2026-12-02).
- The libraries load after the single-instance check, so a second launch never pays for them.
