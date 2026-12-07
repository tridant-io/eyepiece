# eyepiece

a video review player for video professionals: extremely fast, lightweight, and only what you need. the design is `docs/design/plan.html`; what the owner settled is its section 10. read it before changing behavior.

use the terms in `GLOSSARY.md` and read the ADRs in `docs/adr/` for the area you touch.

## rules the code can't show

- **media is read-only unless the user asks.** never write into a media file, never delete or rename one. trim and export write a new file, beside the source by default, never over an existing file. replacing the original is offered only behind a prompt: the new file is written and checked first, then the original goes to the recycle bin or trash, never deleted, so not on a network volume (the owner, 2026-11-26, adr 0009). files are opened shared (read, write and delete sharing) so a render can overwrite a clip that is open.
- **notes live in one `eyepiece.yaml` per folder** (adr 0010): written only when there is a note or an export to keep, whole to a temporary file then swapped in, re-read before each save, and never over a file eyepiece cannot read.
- **network volumes are look-only.** on a network path, use the folder listing and nothing else: no open, no stat call that opens, no probe, until the user opens that file or asks. unknown volume types count as network. the writes there are only what the user asks for: saving notes (adr 0010), and a trim or export saved beside a clip there (adr 0009); replacing an original is never offered there. tests and gates never touch the owner's nas except in a scratch folder they named.
- **the cache** lives only in the os cache folder, in its own `eyepiece` folder. eviction removes one cache file at a time, never a directory, never recursively, and refuses to run if its root resolves to nothing, a drive root or a home folder.
- **no number without a measurement.** a speed or size figure in docs or ui copy is either measured (say where) or called a target.
- **exact or labeled.** a metadata value comes from the file, or the ui says the file does not carry it and shows the assumption in use. never trust ffmpeg's summary fields for frame count, frame rate, range or color tags (adr 0003, plan section 05).

## ui rules

- copy is lowercase, american spelling: color, center.
- mono (ibm plex mono) only for titles and numbers: headings, values, file names and paths, key caps. every sentence, note, message, tooltip, button and menu word is archivo; a sentence with numbers in it is archivo throughout (the owner's word, 2026-11-24).
- the owner's keys are fixed: F/G step, shift+F/G first/last, O open, N new tab, [ ] tabs, shift+[ ] trim in and out, 0/1/2 fit/1:1/2x, P fullscreen, esc. add aliases, never move these.
- a trim keeps its out frame, as editors' marks do (in 55, out 129 is 75 frames), and loop one plays only the trim (the owner, 2026-11-26).
- no accent color on the tab strip or the control bar, not even for a button that is there only for a moment (trim). the accent (orange) lives only in menus, popups and panels: sliders, switches, the focused field, and the action a popup asks you to confirm (the owner, 2026-11-26). amber marks a fault in a file and nothing else.
- anything that changes what you see (speed, zoom, mirror, a single channel) leaves a chip on screen.

## working here

- `spike/` is throwaway. it answers the gates in `docs/phase-0.md`. it stays while the mac renderer still has gates to rerun, and is deleted after that with the owner's ok. the player never depends on it.
- the player is the crate at the repo root. `cargo test` and `cargo run` need `scripts\setup.ps1` once.
- commits: `type: details`, lowercase, one line. types: fix, feat, chore, docs, refactor, test, release.
- every release brings `docs/guide.md` and the readme up to date and retakes the screenshots (`scripts\shots.ps1`), before or in the release commit (the owner, 2026-11-26). the guide holds every detail; the readme stays short: what eyepiece is, how to get, use and build it (the owner, 2026-12-06: "as simple as possible, but no simpler"). `scripts\release.ps1` refuses a release until the guide's `up to date with eyepiece <version>.` line names it.
- every release audits the app's help page ("what eyepiece does", `fn what` in `src/ui/panel.rs`) against every feature, so it is up to date with all of them, then sets its `// help checked against eyepiece <version>.` line; `scripts\release.ps1` refuses a release until it names it (the owner, 2026-12-06).
- a phase is done when its build is installed and checked on the owner's machine, not when it passes here.
- every new build that leaves this machine (installed on the owner's, run on the mac for him, or released) carries a version of its own: bump `version` in `Cargo.toml` once for each batch of changes, before its first build, and never hand out two different builds under one number (the owner, 2026-12-06).
- checks scale with the change: a simple change (a version bump, a one-line string or comment) is built with `scripts\package.ps1 -NoChecks`, with no tests or end-to-end run. code changes run `cargo test`, and the end-to-end test only when what a user does or sees changed (the owner, 2026-12-06).
