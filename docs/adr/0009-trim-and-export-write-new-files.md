# Trim and export write new files: copies in the player, encodes in a separate process

The plan (section 07) put conversion under "no, a different tool", and adr 0005 said the player only decodes. The owner asked for trim, removing sound and export (2026-11-26), and approved the plan in `trim and export: the plan` with "go". So eyepiece now writes video files, in two ways:

- a **copy** (trim, remove sound, a change of container) moves the file's packets unchanged, inside the player, with the four ffmpeg libraries it already ships. it adds no size, keeps the shared open of the source (adr 0005's files stay openable by a render), and takes under a second for a 578 MB prores file (0.39 s measured with ffmpeg's program doing the same work).
- an **encode** (a preset, advanced settings, a pasted ffmpeg command) runs ffmpeg's program as a separate process, at idle priority on windows (below-normal doubled a 4k prores clip's late frames, measured 2026-11-28) and the utility class on a mac, so an encode can never crash playback and slows it no more than measured below. it needs the program and three more libraries, about 40 MB (estimated), and comes after a legal review of h.264, hevc, aac and prores encoding. which encoders it uses: adr 0011.

A new file goes beside the source by default, never over an existing one. Replacing the original is offered behind a prompt: the new file is written and checked first, then the original goes to the recycle bin or trash, never deleted, so not on a network volume. This reverses the "never write beside a media file" rule for what the user asks for.

## Consequences

- A copy of a long-gop file (h.264, hevc) cuts only at key frames: it is labeled with the frame it really starts on, and an exact cut needs an encode.
- Every copy writes the timecode of its first frame (a copy keeps the source's start otherwise) and keeps rotation, color tags and the creation time.
- While an encode reads a source, ffmpeg's program holds it without delete sharing: a render cannot replace that file until the encode ends.
- adr 0005's "none are needed, the player only decodes" no longer holds for encodes; its lgpl rule still does.
- Playback beside an export, measured 2026-11-28 on the dev pc (i9-9900X, rtx 2080 ti, 4k display at 150%). A 4k clip played from first frame to last, timed, with an encode of a 4k prores hq clip running beside it as the engine runs one, three or four runs each:
  - a 4k prores hq clip at 25 fps: alone, 0.95–0.98 of real time with 5–15 late frames;
    - with an h.264 encode on nvidia, the same;
    - with a prores or hap q encode at below-normal priority, 0.82–0.95 and 16–75 late;
    - with the same encode at idle priority, 0.95–0.98 and 2–13 late, as alone.
  - a 4k hap clip at 30 fps: alone, 0.94–0.98 with 2–15 late; with any of the encodes, 0.98 and 1–2 late, except one hap q run at 0.91 and 24 late.
  - so an export runs at idle priority on windows. the mac was not measured.
