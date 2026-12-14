# the eyepiece guide

everything eyepiece does, in detail. the [readme](../README.md) is the short version.

up to date with eyepiece 0.3.30.

## installing

**Windows:** download `eyepiece-<version>-windows-setup.exe` and run it. it installs for the current user only, with no admin prompt, into `%LOCALAPPDATA%\Programs\eyepiece`, and adds a Start menu entry. uninstall it from Windows Settings > Apps. it adds eyepiece to Explorer's **Open with** for mov, mp4, m4v, mkv, webm and mxf files and for sound files (see [sound files](#sound-files)), and makes it the default for none of them: to do that, settings > general > **make eyepiece the default for videos** opens eyepiece's page in Windows' Default apps, where you choose. it updates itself: a newer release shows an **update** button, which says what changed and installs it. it needs 64-bit Windows 11 and a GPU with Direct3D 11.

**macOS:** download `eyepiece-<version>-macos.dmg`, open it and drag eyepiece to Applications. it is signed with an Apple Developer ID and notarized by Apple, and needs a Mac with Apple silicon and macOS 13 or later. Finder lists it under **Open With** for mov, mp4, m4v, mkv, webm and mxf files and for sound files, and leaves the default as it is: to make eyepiece the default for a kind of video, select one in Finder, choose **Get Info**, pick eyepiece under **Open with** and press **Change All**. it does not update itself yet: a newer release shows a **download** button, which opens it.

eyepiece uses code of [FFmpeg](https://ffmpeg.org) licensed under the [LGPLv2.1](https://www.gnu.org/licenses/old-licenses/lgpl-2.1.html), and its source can be downloaded from each release: `eyepiece-ffmpeg-<commit>-source.tar.xz`, with the source of everything built into it.

## quick start

1. **open:** drop a file on the window, or a folder to open it in the browser, or press **O** for the browser.
2. **play:** **space** or a click plays and pauses.
3. **step:** **F** and **G**, or **←** and **→**. **shift** with an arrow steps ten. the wheel scrubs.
4. **fullscreen:** **P** or a double-click. **esc** leaves.
5. **controls** show when the pointer moves. the pin at the left of the bar keeps them up.
6. **find a key:** **?** for help, or right-click for every command and type to find one. its first section, **file**, has open, the last five files you opened (by a drop, the browser, the command line or this menu; not a played folder going on), and export. on a mac the menu bar has the same commands, each with its key: file with **open recent** (the last ten), loop and speed as menus of their own, and sliders for speed, volume and zoom; the **eyepiece** menu has **about eyepiece** and **settings…** (⌘,).

## features

### the window

- **the strip** on top holds the tabs, help and settings, and while exports run, how far they have come. drag it to move the window.
- **the bar** at the bottom holds first frame, step and play, the readout, the menus, metadata, screenshot, sound, a video's meters and the timebar, and the trim's button while a trim is set. an image sequence adds its frame rate, beside the speed. in a narrow window nothing on it overlaps: as room runs out the readout goes, the loop shows its icon alone, the rate its number, the speed hides while it is 1× (shift+- and shift+= still set it), and the zoom shows its number. for a still it holds only the zoom, the view, metadata, screenshot and fullscreen; a still that a played folder holds for a time adds play, the loop, and a timebar and readout in seconds.
- **chips** stay on the picture while it differs from the file.
- the window takes the shape of a clip opened, up to 90% of the screen. an arrow to the next image of a folder leaves the window as it is.
- **one window:** a file opened while eyepiece runs, or dropped on it, gets a tab of its own.

---

### playing and stepping

- **J K L** shuttle, each press of J or L doubling the speed up to 8×. **speed** runs from 0.1× to 8×.
- **R** turns looping off and on. a file loops by default.
- **T** switches frames and timecode. timecode is the file's own, drop-frame included, or counts from zero.
- **a file that changes on disk**, such as a new render, takes the old one's place on the same frame.
- **an image sequence's rate:** a numbered run of stills plays at its files' own rate when they state one (exr), else at the default for sequences: 24, or what settings > playback > image sequences > **play at** says. the rate button beside the speed reads the rate and where it comes from: `24 fps assumed` for the default, `25 fps set` for one chosen for this sequence, the rate alone for the files' own (a narrow window shows the rate alone). its menu has 23.976, 24, 25, 29.97, 30, 50, 59.94 and 60, the files' own first when they state one, and a field for any other: a number (12, 47.952) or a ratio (30000/1001), 1 to 240. 23.976, 29.97 and 59.94, chosen or typed, are exactly 24000/1001, 30000/1001 and 60000/1001.
- a rate chosen on the bar is that sequence's alone, and holds at once: the frame stays and play goes on. its timecode counts at the new rate, and an export of it goes at it; its frames, trim, markers and notes stay where they are. the speed multiplies whatever the rate is. the title and the metadata panel's **plays at** say the rate and where it comes from too.

---

### the timebar

![hovering the timebar shows that frame's picture and number](images/timebar.png)
*hovering the timebar shows that frame's picture and number*

click or drag to go to a frame: while playing, play goes on from where you let go. hover for a picture of the frame under the pointer. a thin bar over the track stands for each group of marks (see markup), and missing frames of a sequence are amber.

- **trim:** **shift+[** sets the in point at the frame on screen and **shift+]** the out point. the out frame is kept: in 55, out 129 is 75 frames. a point alone trims to the clip's end or start. **shift+backspace**, or **clear** in the trim's menu, clears both.
- two markers stand on the timebar and the track outside the trim is dimmed. a chip names the trim, and the hover picture gives a frame's place in it.
- **drag a marker** to move its point. with the pointer on one it lights, and the pointer turns to a two-way arrow. a press takes it and goes nowhere in the clip; it then follows the pointer a frame at a time, and stops at the other marker. the clip takes the new trim when you let go, and stays on the frame it was on. a marker taken while playing holds play until you let go.
- on a marker, the box over the timebar names its point, its frame and the frames the trim keeps (`in 000055 · 75 f`), and its picture is the very frame it trims to, in h.264 and hevc too: the nearest picture had shows until that frame is read. while an h.264 or hevc clip plays nothing is read for the timebar, so there the frame comes once the marker is taken, which holds play.
- where a group's bar passes over a marker, a press on the bar is the group's and a press on the track under it is the marker's.
- with a trim set, loop one plays only the trim, and loop analysis plays its out into its in. steps and the timebar still reach every frame. loop off plays the whole clip, as does loop all on its way through a played folder.
- a trim's in and out belong to its clip and are kept nowhere: they go when the tab closes or another clip takes its place. a still has none. a copy of the trim is saved with its button, below.

---

### saving a trim

- with a trim set, a **trim** button stands on the bar, left of the loop. its menu says what the trim keeps, saves it and clears it.
- a copy moves the file's own frames and sound into a new file of the same kind: nothing is re-encoded. where every frame is a key frame (prores, dnx, hap, notchlc) it is exactly the trim, and the menu says nothing more. with long groups (h.264, hevc) it starts at the key frame at or before the in point, and where frames are stored out of order it can end a frame or two past the out point; the menu names the frame it starts on and how many frames it keeps. an exact cut of those is a re-encode, which **export…** makes (see [exporting](#exporting)). image sequences are not saved yet.
- **save new file** writes `<name>_trim.mov` beside the clip, never over a file: then `<name>_trim 2.mov`, and so on. **keep sound** off leaves the sound out: `<name>_trim_nosound.mov`.
- **replace original…** asks first. the copy is written and checked, then the original goes to the recycle bin (the trash on macOS) and the copy takes its name, and the tab shows it. the original is never deleted: replace is not offered where it could not go to a bin (a network volume, which has none; a bin that is off, or smaller than the file; a drive whose bin Windows keeps no setting for), and Windows is stopped at anything it would delete rather than recycle. if the original cannot go, both are kept and the note says why.
- **include notes** (on at first, and kept between runs) gives the copy the clip's groups of marks on the frames it holds as notes of its own, in the folder's `eyepiece.yaml` (see [notes](#notes)): counted from the copy's first frame and cut to its length, a group wholly outside it left out. a copy cannot change the picture, so the marks are not drawn into it. off, the copy has no notes. in the clip's place, the new file's notes are those groups or none, as its frames changed; the groups the clip had are kept in `eyepiece.yaml.previous`, and the original is in the recycle bin. the right-click menu's **exclude notes from a copy** (or **include notes in a copy**) is the same switch.
- every copy saved is logged on its clip in the folder's `eyepiece.yaml`: when, the new file's name, the clip's frames it holds (from the key frame it starts at) and how (`copy`, or `copy, no sound`). a copy in the clip's place is logged under the clip's name, which it takes. a copy that fails or is stopped is not logged. with **save notes beside the clip** off, or where the folder's file cannot be written, the log and the copy's notes are kept in eyepiece's own folder, as notes are.
- the copy keeps the timecode of its first frame (drop-frame stays drop-frame), the rotation, the color tags and the creation time. its sound is copied packet for packet, never cut inside one, so it can end up to one packet past the picture: 21 ms for aac at 48 kHz. other tracks (subtitles, data, a second picture) are not kept, and the menu and the note say so.
- it is fast: a whole 552 MB prores 422 hq clip without its sound took 0.78 s, written and on the disk, and 51 frames of it 0.30 s (measured on the Windows development machine, 2026-11-26, with the clip in the system's cache).
- before it says saved, eyepiece reads the copy back its own way: its frames, how long they last, its timecode and its sound. if one is not what was asked, the note says what differs. a copy that fails or is stopped is kept as `<name>.failed`, never deleted.
- a copy runs while you keep working. the note low in the window says how far it has got, and **stop** stops it. one copy is saved at a time.
- **export…**, beside save new file, opens the export panel on the clip with only the trim on (below).

---

### exporting

- **ctrl+E** (cmd+E on a Mac), or **export** in the right-click menu, opens the export panel on the clip up; over the browser, on the videos, sequences and images picked there. a sound file has no picture and an svg is a drawing, which export does not take yet: they are left out, and with nothing else picked there is no export. the browser has **export** under the metadata too, and in its right-click menu, which with several picked says what they are and how many: **export 4 videos**, **export 1 video and 2 images**. plain **E** is still markup mode.
- an export is a new file made from the clip up, or from each file picked, to a preset. each goes beside its clip, or in a folder you choose, named for the preset: `wall_review.mp4`, then `wall_review 2.mp4`. nothing is written over, and the clip itself is only read.
- the list at the panel's left, which **↑** and **↓** go through:
  - **the copies** are made in eyepiece, as a saved trim is, with nothing re-encoded: **same as source**, **remove audio**, and **sound alone · wav**, the clip's sound decoded to a wav of 24-bit pcm.
  - **for work**: **h.264 for review**, fitted inside 1920 × 1080 and never enlarged, in mp4; **prores 422 hq** and **hap q for media servers**, in mov; and an **image sequence** of png, 16-bit from a clip deeper than 8 bits, in a folder named for the clip, each file numbered as the clip numbers its frames.
  - **for a platform**: **youtube**, **9:16 · shorts, reels, tiktok** (1080 × 1920, cropped to fill at the part you choose, or the whole picture with bars), **framerate.tv**, **x**, **facebook**, **linkedin** and **vimeo**. each is an h.264 mp4 that starts playing before it has all arrived, with aac sound, at the clip's rate up to 60 frames a second. the quality slider's middle stop is the platform's own published bit rate: youtube's at 1080p is 8 Mb/s, 12 at 48 to 60 frames a second. x's **fit under** starts at 512 MB, and works the bit rate out from the length.
- **simple** says what the new file will be: from, the clip as its export reads it, and to, the new file, with what changes bright. files picked on a network volume are only named there, and read as they are exported. then its rows: **only the trim** (on when the tab has one), for 9:16 the **frame** (crop to fill, or fit with bars) and **where** the upright part is kept, **quality** (five stops from smaller to higher, on every re-encode), **sound** (keep or remove), **include notes** (the trim menu's switch) and **save to**: beside the clip, or a folder you **choose**, which is kept between runs.
- **advanced** has every row that applies, and leaves out the rest: container, codec, size (keep the shape), frame rate, a bit rate in place of the quality, key frames, fit under a size and, for the platforms, loudness at -14 lufs. a preset changed there says **changed**, and **back to the preset** undoes it.
- the foot says how it will run, in words: a copy, or a re-encode on the gpu or on the cpu, and what makes it. **export** (or **ctrl+E** with the panel up) starts it, and the panel closes. what this machine cannot make is said there instead, and export is off.
- re-encodes run in ffmpeg's own program, which ships beside eyepiece, at a lower priority than the player, and which ends with eyepiece however eyepiece ends; a file it was writing when eyepiece itself crashed stays, named `.partial`. h.264 and hevc are made only by the graphics card's encoder (nvidia, amd), apple's, or, where there is neither, windows' own, which makes baseline h.264 only; aac only by windows' or apple's own. so youtube's 384 kb/s of sound is 256 on windows and 320 on a mac. prores is apple's on a mac, ffmpeg's elsewhere; hap is ffmpeg's everywhere.
- the first export finds which encoders work here, with a one-frame encode of each, and keeps the answer until the graphics card, its driver or ffmpeg changes: 0.7 to 1.9 s on the windows development machine, 0.16 s on an m2 (measured 2026-11-27). eyepiece never does this at launch.
- the exports run in the order asked, one on the graphics card and one on the cpu at a time, copies alongside. each says how far it has got and can be canceled. a new file is written as `<name>.partial.<ext>` and takes its own name only when it is whole; one canceled or failed leaves nothing behind: an image sequence's frames written so far are taken away one at a time by their own names, and its `.partial` folder with them, unless something else is in it; the note says how many went. when one is done, a note says so and offers to reveal it.
- a re-encode of a trim is exactly the trim, and starts at its in frame's timecode. every export carries the clip's color tags; an hdr clip keeps its own, and youtube takes it as 10-bit hevc. **loudness** normalizes the sound to -14 lufs.
- with notes on, the clip's groups of marks go with the new file as its own notes, as a saved trim's do. every export is logged on its clip in the folder's `eyepiece.yaml`, a re-encode with the ffmpeg command that made it.
- **exports**, at the foot of the list, holds every export asked for: waiting, under way with a gray meter, or finished. **cancel**, **remove** and **reveal** are on each, **cancel all** and **clear the list** at the foot. a failure says what happened in plain words; amber is used only for a fault in the clip itself: a file that does not read as a clip, or a sequence with a frame missing in the part exported.
- while exports wait or run, the strip has a quiet **exporting 2 of 4** button; once they are done it says **4 exported** until you press it or look at the list. closing eyepiece with exports running asks first: **keep exporting**, or **stop them and close**; once none is left, the close goes on. an update's restart waits until none runs.
- not yet: a trim of a clip whose frames do not all last the same (export the whole of it), a sequence with frames missing in the part exported, more than a re-encode's first sound track, an image sequence's alpha, an svg.

---

### zoom, pan and the navigator

![the picture at 1200% with pixel grid, zoom chip and navigator](images/zoom-navigator.png)
*the picture at 1200% with pixel grid, zoom chip and navigator*

- **0** fits, **1** is 1:1, **2** is 2×. **-**, **=** and **shift+wheel** zoom about the pointer, up to 6400%.
- the zoom chip names the pixel under the pointer and its values. from 1000%, a grid marks every pixel.
- drag or **alt+arrows** to pan. **the navigator** at the lower left shows the whole picture: press in it to go there.
- an svg zoomed past 1:1 stays sharp: once the view has stood still for 150 ms, what is on screen is drawn again from the file at the screen's own pixels, and the picture drawn when it opened shows until then. the zoom, the pixel readout, marks and a full-frame screenshot still count in that picture's pixels, and a screenshot as shown saves the sharp view. it has no pixel grid. a part that would take more drawing than one picture may (a pattern deep in, for one) stays as the picture drawn when it opened.

---

### guides

![the view menu with grid and center guides drawn](images/guides.png)
*the view menu with grid and center guides drawn*

**D** shows a grid of tiles and **C** the center lines and circle. they are drawn on the picture, so they stay true zoomed or letterboxed. a screenshot can carry them.

---

### looking at the picture

- the view menu shows one channel (r, g, b or alpha) as gray. **H** mirrors, **V** flips, **Q** turns a quarter. each leaves a chip and never changes the file.
- a clip shot upright, as on a phone, plays upright, as its rotation tag asks.
- deep files go to the screen as 16-bit. values above 1.0 stop at white: there is no tone map.

---

### metadata

![the metadata panel pinned at the top right](images/metadata.png)
*the metadata panel pinned at the top right*

rest the pointer on the metadata button to read it. click it or press **I** to pin it. drag it by its header to put it anywhere in the window, and it stays there, the next time too; dragging it while it is up on rest pins it. double-click its header to put it back at the top right. it covers the file, its path, container and date, the codec with its profile and level, size and aspect, frames, rate, bit rate, bit depth, chroma, color and range, alpha, rotation, audio, timecode, key frames and how it is decoded; a sound file's are under [sound files](#sound-files). an svg is a drawing with no pixels of its own: its size is the one it was drawn at, dim, beside the size it states, and it has no bit depth. a value the file does not state is dim, with the assumption in use. faults, such as missing frames or a variable rate, are amber.

for avid dnx, the first frame gives the depth eyepiece decodes. when a media composer mov gives a different export depth, the panel shows both. a 10-bit dnxhr lb mov can read “10-bit avid · 8-bit decoded · 4:2:2”. the file name plays no part.

for media composer dnx 4:4:4, eyepiece reads the range from the mov track or the mxf picture descriptor. playback and export use those levels, and a trim keeps them. when converting to rgb for png or hap, eyepiece uses the color matrix the dnx frame states.

a value's text can be selected: drag across it, down several values too, double-click a word or triple-click a whole value. **ctrl+C** then copies the text, unless marks are selected in markup mode, and a click anywhere else or **esc** lets go of it. **copy all**, at the panel's top, copies every row.

---

### loop analysis

![loop analysis with its seam chip and the loop menu](images/loop-analysis.png)
*loop analysis with its seam chip and the loop menu*

**A** plays the clip's last seconds into its first, over and over, so the seam is the only cut you see. the chip gives the seam's change, or warns in amber that the last and first frames are the same: the doubled frame that makes a loop stutter.

---

### tabs and comparing versions

- **N** or **+** opens a tab, **[** and **]** go round them, **ctrl+W** closes one and **ctrl+shift+T** brings it back.
- **the back arrow** at the left of a tab that shows its file takes you back to the browser, laid over the tab in the file's folder with the file selected, as **show in browser** does. it shows on the tab that is up, and on another while the pointer is on it. a tab that shows the browser has none. **esc** does the same on the tab that is up when there is nothing else for it to do.
- **right-click** a tab for what can be done with it: **reload** reads its file from disk again and keeps the frame, trim, zoom and pan, as a file that changed on disk does; **show in browser** opens the browser on its folder; **reveal in explorer** (finder on macOS), a file on a network volume too, which says "waiting for explorer" when explorer is slow to answer and brings its window forward when it does; **copy path**; **close**; **close others**.
- **compare versions:** open `wall_v011.mov` and `wall_v012.mov` in two tabs and flip with **[** and **]**. clips of one size and length switch on the same frame, zoom and pan.

---

### sound files

wav, w64, aif, aiff, caf, mp3, flac, m4a, aac, ogg, opus, wma, ac3, eac3 and dts open in a tab of their own, as does a mov, mp4 or mkv with sound and no picture. a cover picture in an mp3 or m4a does not count as a picture.

- **the picture area** shows the whole file's waveform on top, a lane a channel, bright up to the playhead, with any sample at full scale marked in amber; under it the spectrum of what plays, 31 bands of a third of an octave with their peaks falling; and at the right the master meters, a channel each in dBFS, with a held peak and a clip light that stays lit until another file comes up. the waveform is read once in the background and kept in the cache. on a network volume it is not read (the file is read only as it plays), and the spectrum and meters show alone.
- **time** counts in frames at the rate settings give image sequences, as an assumed rate that the rate button on the bar can change, so the trim, loop one and F and G work as for a clip. the time played stands beside the frames.
- **the metadata panel** gives the codec and bit depth, sample rate, channels and layout, duration (with the sample count where the file states it), bit rate, and the peak, once the waveform is read. a length the file does not state, as in some mp3s, is labeled "about", from the bit rate, until the waveform's read counts it; then it says "counted".
- **notes:** **E** turns on markup over a sound tab as over a clip: marks lie over the waveform and the bars, and their groups are ranges on the timebar, kept in `eyepiece.yaml` as a clip's are. screenshot, zoom, guides and the view do nothing on a sound tab, and their buttons are not shown. a trim of a sound file cannot be saved yet.
- **a video's meters:** a video with sound has small meters on the bar, between the sound button and fullscreen: a ladder a channel, its rungs lit from the bottom as it plays, with no scale. click them to pin the meters' panel at the top right: the spectrum and the master meters with their scale, held peaks and clip lights, as a sound tab shows them. click again to let it go. it is off at first and remembered. with the metadata panel up too, that one stands to its left. drag the panel by its header to put it anywhere in the window; it stays there, the next time too, and double-clicking its header puts it back. a panel put by hand stays where you put it, even over the other. the meters and their panel are never in a screenshot.
- in **the browser** a sound file's card shows its cover, or else its waveform, and the count says "2 videos · 3 sound files". rest the pointer on the card to hear it from that point, and move across it to scrub: the card says the time under the pointer. on a network volume, only once you press **make previews**. a mov, mp4 or mkv with only sound shows a gray card for now. **open folder** with a sound file selected plays the folder's sound files; with a video, its videos.

---

### played folders

![a played folder's clip list, odd rates and size in amber](images/played-folder.png)
*a played folder's clip list, odd rates and size in amber*

a folder's clips, played in name order in one tab. press **open folder** in the browser.

- **R** goes round loop all, one and off. **ctrl+←** and **ctrl+→** go to the clip before and after.
- every clip starts from its first frame, whether play runs on to it or you step to it.
- click the tab to list the clips. a size or rate unlike the first clip's is amber. on the tab, the folder's name opens it in the browser, and **‹** **›** go to the clip before or after.
- nothing jumps at a cut: the window is sized once and the next clip is ready.
- **play with subfolders** (right-click a folder, or **ctrl+shift+enter**) plays its own clips, then each subfolder's, depth first. the list names each by its path from the folder. it stops at 2000 clips or 10000 folders, and says so.
- a folder dropped on the window, or given to eyepiece at launch, opens in the browser, laid over the tab that is up, as **O** does.
- **sound files:** a folder with sound files and no video plays its sound files.
- **stills:** a folder of images alone, with no video or sound file, plays its images, each held as below. otherwise a played folder plays its videos and sequences. turn on settings > playback > **play stills in a played folder** and its lone stills play too, in name order with the rest: each holds for 5 seconds while play runs (**hold a still for** sets 0.5 to 60), then play goes on as at a clip's end. paused, a still stays. a still among files picked together in the browser holds the same way, whatever the setting.

---

### the browser

![the browser: address, folder columns, cards and metadata column](images/browser.png)
*the browser: address, folder columns, cards and metadata column*

**O** lays the browser over the tab and **esc** goes back. **esc** on a clip, with nothing else to close, lays it over the tab in the clip's folder, the clip selected.

- **the sidebar** lists places, volumes and recent folders.
- **columns** lead to the folder. its videos, sequences, images and sound files are **cards**: move the pointer across a video's or a sequence's to scrub its preview, with its frame number, and rest on a sound file's to hear it. an image has no frames, and its card does not scrub. a video's own picture, before the pointer has rested on its card, is a key frame near the middle of the clip: the frames it scrubs through are the very frames. a video with sound in it has a small speaker at the foot of its picture, once the picture is there. the count over them names each kind: "3 videos · 1 sequence · 12 images". a path deeper than fits scrolls: each step along it slides the columns there, and the scrollbar under them, dragged or under the wheel, goes back up the path. a click on a folder back up the path leaves the columns under the pointer, and a moment later they slide along to fill the room it left.
- drag the edge of the sidebar, of a column or of the metadata column to resize it; a double click puts it back. cards are one size, 160 wide, whatever is selected: as many go across as fit, and a selection that moves the edges never resizes them. the cards give the room, down to 72 wide, and only a main area narrower than a card makes them narrower. while not all the columns fit, the cards have an edge of their own just inside their left: drag it right for narrower cards and more columns.
- **the metadata column** shows the selected card's picture and its facts: a video's, a sound file's, an image's and a drawing's from its own file, and a sequence's from its first file, under the sequence's name, frames and size. click the picture of a video or a sound file to play it there from the start, with its sound and a thin line along its foot for how far along it is, and again to pause: it stops at its end, when another card is selected or when the browser goes, and while it plays no card is heard.
- the keys act in one column or in the cards, as in finder's column view. what is selected there is lit; the folders on the way are dim.
- **the address** shows the path. press it, or **ctrl+L**, to type one.
- the two icons at its right **sort** the folder by name, size, date modified or created (and on a mac, date added), either way, folders first; and switch between **list**, **gallery** and both.
- **shift+click** or **ctrl+click** picks several files to play as a played folder. the right-click menu names what is picked, as the count over the cards names it: **play the picked images**, **play the picked video and sound file**.
- **shift+click** or **ctrl+click** on folders in a column picks several of them: the cards then show the videos of them all, folder after folder, and **open folder** plays them as one played folder. a plain click goes back to one folder. in the list view, which has no cards, the folders only light up.
- **right-click** a folder, a video or the empty area for what can be done with it: open in this tab or a new one, play, reveal, copy path, read metadata on a network volume, and more.
- **network folders are look-only:** names, sizes and dates, until you open a file, play it in the metadata column, or press **make previews**.
- previews are cached in the system's cache folder, never near your media.
- a file that does not list its frames up front (an mkv, an mxf, a fragmented mp4) has to be read through once before its card can have a picture. on this machine's own disks that is done for files up to 1 GB; a larger one, and one on a removable or network volume, keeps a plain card with its type until it is opened.
- the cards' pictures are made two files at a time, behind everything else, and never while a clip plays: a card whose picture was on its way when a clip began gets it when the clip stops. a few seconds after the last one is made, eyepiece lets go of the memory it made them with.

---

### screenshots and markup

![markup on a frame: rectangle, circle, text and the tools](images/markup.png)
*markup on a frame: rectangle, circle, text and the tools*

![a saved screenshot with its marks and caption](images/saved-frame.png)
*a saved screenshot with its marks and caption*

- **S**, **full frame**, saves the file's frame at its own size as a png, 16-bit when the file is deeper, whatever the zoom. **shift+S**, **as shown**, saves the window's view: its size, zoom, pan, mirror and channel. **ctrl+C** copies the full frame, unless marks are selected in markup mode or text is selected in the metadata panel: then it copies the marks, or else the text.
- the screenshot menu can add a caption, the guides and the markup.
- screenshots go to `eyepiece` in your pictures folder, or the folder settings > screenshots names, never over an earlier one. the note that says where has **reveal in explorer** (finder on macOS), and stays up while the pointer is on it.
- **markup:** **E** pauses and shows the tools: select, rectangle, circle, pen, text, and ten inks: red, orange, yellow, green, blue, indigo, violet, white, black and gray. hold **shift** while drawing for a square or a round circle, as you see it; press or let go of it mid-drag. pen strokes are smoothed a little as you draw; settings > screenshots sets how much, or turns it off. in a text field, **enter** keeps and **esc** drops.
- **text styles:** text has five preset styles: **h1**, the largest, at three times the plain size, then **h2** (2), **h3** (1.5), **h4** (1.25) and **p**, the plain size, which text starts as. their buttons hang under the tools while the text tool is chosen, text is being typed or a text is selected. choose one before you type or while you type, and the field shows the size and stays up; or with texts selected, to set them all, as one change. a style is a size: drag a text's corner and it has a size of its own, and no style is lit unless the drag ends on a style's size, until you choose one again. an ink chosen while you type leaves the field up too.
- **groups:** every mark belongs to a group, and a group shows over a range of frames, while the clip plays too. a mark drawn on a frame no group covers starts a group there that lasts 3 seconds (settings > screenshots, 0.5 to 60) and no further than the clip's end; a still's group is its one frame. a mark drawn on a frame a group covers joins it: the group selected when its range holds the frame, else the newest that does. the group a mark went into is selected.
- **ranges:** on the timebar each group is a thin bar just over the track, a lane higher where it overlaps another. a click on a bar selects its group, and a chip names its range. drag an end of the bar to move the group's in or out, and the rest of it to move the whole range. in markup mode with a group selected, **shift+[** and **shift+]** set its in and out at the frame on screen; with none selected, and outside markup mode, they set the trim's. the out frame is kept, as a trim's is. a mark's menu has **own range**, which moves the mark into a group of its own with the range it had. the tools' clear takes off the group selected, or with none every group on the frame on screen.
- **changing marks:** with select, a click selects a mark, a drag moves it and a drag of a corner handle scales it; **shift** keeps its proportion, and text always keeps its own. **delete** or **backspace** takes the selected marks off. a right click on a mark, with any tool, opens its menu: delete, edit text for text, own range, and its color. **ctrl+Z** takes back the last change to the clip's marks and ranges, one at a time, and **ctrl+shift+Z** or **ctrl+Y** brings it back, until a new change; the row of tools has both. **esc** lets go of the selected marks and group.
- **the pointer** says what a press would do: four arrows on a mark a drag moves, a diagonal arrow on a handle, the arrow on empty picture, where a drag draws a marquee; with a drawing tool a cross on the picture, and with text, or on a text field, an i-beam. it keeps its shape until the drag ends. a mark's text is edited from its menu, so a text mark shows the four arrows too. on macOS a handle shows the plain arrow and a move shows a hand.
- **selecting several:** with select, a drag that starts on no mark draws a marquee, and every mark it touches or holds is selected. **ctrl+click** puts a mark in the selection or takes it out, and with **ctrl** held a marquee adds to it. drag one of the selected marks and they all move; delete, an ink and the menu's delete are for them all. each is one change, which one **ctrl+Z** takes back. several marks have no handles: scale them one at a time. the other tools still draw on a drag: the marquee is the select tool's.
- **copy, paste and duplicate:** with marks selected, **ctrl+C** copies them, and a note says how many. **ctrl+V** pastes them on the frame on screen, of this clip or another, in the same place in the picture; where a mark just like one of them already stands, as on the frame they were copied from, the copies go a step right and down so you see them, and on a smaller clip where they would be off the picture they go to its middle. the copies join a group as a mark drawn there would, come in selected, and the select tool is chosen to move them. hold **alt** and drag a selected mark to drag copies, and the marks stay. a paste, and a drag's copies, are each one change. marks are copied inside eyepiece only: the system's clipboard is left as it was.

---

### notes

a clip's groups of marks are its notes, and they are kept. each folder gets one `eyepiece.yaml` that holds the notes on its clips and a log of the copies saved from them, and eyepiece reads it when a clip there opens. here a trim of 55 to 129, copied from the key frame at 48, took the group with it:

```yaml
# eyepiece's notes for the clips in this folder
version: 1
clips:
  pillars_v012.mov:
    file: { bytes: 578123456, modified: 2026-11-26T19:40:12Z }
    groups:
      - frames: [55, 129]
        marks:
          - { circle: [812, 440, 120, 120], ink: red }
          - { rect: [100, 100, 300, 200], ink: yellow }
          - { pen: [10, 10, 12, 14, 15, 20], ink: red }
          - { text: "this flickers", at: [900, 300], size: 1.0, ink: white }
    exports:
      - { when: 2026-11-26T19:52:03Z, file: pillars_v012_trim.mov, frames: [48, 129], how: copy }
  pillars_v012_trim.mov:
    file: { bytes: 97534122, modified: 2026-11-26T19:52:03Z }
    groups:
      - frames: [7, 81]
        marks:
          - { circle: [812, 440, 120, 120], ink: red }
          - { rect: [100, 100, 300, 200], ink: yellow }
          - { pen: [10, 10, 12, 14, 15, 20], ink: red }
          - { text: "this flickers", at: [900, 300], size: 1.0, ink: white }
```

- `frames` are a group's in and out, counted as the file counts, from 0. places are the file's pixels: a rectangle and a circle by left, top, width and height, a pen by its points, text by its upper left corner. inks go by name. a text's `size` is its style: 1.0 is p, 1.25 h4, 1.5 h3, 2.0 h2 and 3.0 h1, and any other size is one it was dragged to. text with no `size` is p.
- `exports` logs each copy saved from the clip (see [saving a trim](#saving-a-trim)) and each export made from it (see [exporting](#exporting)): when, in utc, the new file's name, the clip's frames it holds, and how it was made, a preset by its name. a re-encode's line ends with the ffmpeg command that made it; a copy runs none, so its line names none.
- a numbered run is one clip, named with a `#` for each digit (`name.####.exr`), and its frames are its files' numbers, so frames rendered later leave its notes where they are.
- `file` is the clip's size and when it was written. a clip that is another file now still shows its notes, with a chip that says they were made on an earlier version of the file, until you change them. a renamed clip leaves its notes under its old name.
- the file is there only while there is a note or a copy's or an export's log to keep. opening a clip never makes it. a clip whose last note is taken off loses its entry, and a file left with no clip in it is not deleted: it becomes `eyepiece.yaml.previous`.
- notes are saved a moment after a change, when a tab closes and when the window does, off the drawing thread.
- saving is careful. the file is read again before each save and only the clip saved is changed, so notes on other clips, another person's or another window's, stay. the new file is written whole beside the old one, flushed to the disk and read back, then swapped in in one step, and the version it replaced is kept as `eyepiece.yaml.previous`. two saves of the same clip at the same moment: the last one wins for that clip.
- a file eyepiece cannot read is never written over. eyepiece says which line it cannot read, and keeps that folder's notes in its own folder until it can.
- a folder that cannot be written (a read-only share, a camera card) keeps its notes in eyepiece's own folder, and eyepiece says so once. notes kept there are shown with those in the folder's file, and move into it at the first save that can be made there.
- network folders too: notes are saved beside the clips on a network volume as anywhere, so a team on a shared folder sees each other's notes.
- settings > screenshots has **save notes beside the clip**. off, notes are kept in eyepiece's own folder (`%APPDATA%\eyepiece\notes`, on macOS `~/Library/Application Support/eyepiece/notes`), a file for each folder of clips, saved with the same care.

---

### sound

the clip's sound plays with it and keeps the clock. pitch holds from half to double speed. beyond that, in reverse and in loop analysis, sound is off and a chip says so. **M** mutes, **↑** and **↓** set the volume.

---

### settings, help and about

![the settings panel on its general page](images/settings.png)
*the settings panel on its general page*

![the about page](images/about.png)
*the about page*

the gear, or **ctrl+,** (on a mac also **settings…** in the eyepiece menu), opens settings. a change takes effect at once, and each page can be reset.

- **general:** play a file when it opens, open from the browser in this tab or a new one, one window, make eyepiece the default for videos (Windows), keep the controls up and how long they stay, remember the window's size, check for updates, and the settings file.
- **about:** the version and build, the update, and the links. the mark on the strip opens it too, and on a mac **about eyepiece**.
- **playback:** loop for a file and for a played folder, loop analysis's length, frames or timecode, frame numbers from 0 or 1, the rate for image sequences, stills in a played folder, volume and mute.
- **display:** what is behind the picture, chroma blended or nearest, the grid's tile size and the guides' color.
- **browser:** where it starts, recent folders, and the preview cache's limit.
- **screenshots:** the folder, caption, guides and markup, pen smoothing, a new group's length, and notes beside the clip.
- **open-source notices:** the notices and ffmpeg's license, as installed with the program. type in the field with the magnifier to find a word: every match is lit, the one it is on in white and brought into view, with a count such as 2 of 9 beside the field; **enter** goes to the next match and **shift+enter** to the one before, round from the last to the first. **reveal the file** shows the notices file.

a new rate for image sequences holds for sequences opened after it changes. settings are also a plain text file you can edit. **?** opens help: the keys, and what eyepiece does.

## keys

on a Mac, command does what control does.

| | key | does |
|---|---|---|
| **play** | space | play / pause |
| | F · G, or ← · → | previous / next frame; on an image, the arrows (↑ · ↓ too) go to the image before / after in its folder |
| | shift+F · shift+G, or home · end | first / last frame (with a trim set, first is its in frame) |
| | shift+← · shift+→ | ten frames back / forward |
| | J · K · L | reverse · stop · forward (J and L double the speed each press) |
| | wheel | scrub, one frame a notch |
| **zoom** | shift+wheel | zoom at the pointer |
| | 0 · 1 · 2 | fit · 1:1 · 2× |
| | - · = | zoom out / in |
| | double-click | fullscreen |
| | alt+arrows | pan |
| **tabs** | O | open: the browser over this tab |
| | N | new tab |
| | [ · ] | previous / next tab |
| | ctrl+← · ctrl+→ | previous / next clip of the folder |
| | ctrl+W | close tab |
| | ctrl+shift+T | reopen closed tab |
| | right-click a tab | reload · show in browser · reveal · copy path · close · close others |
| **loop, speed** | R | loop off · one · all |
| | A | loop analysis |
| | shift+- · shift+= | slower / faster |
| | backspace | 1× speed |
| **trim** | shift+[ · shift+] | set in / set out, at the frame on screen |
| | drag a marker on the timebar | move the in or out point |
| | shift+backspace | clear in and out |
| | trim button | save the trim: beside the clip, or in its place |
| **view** | T | frames / timecode |
| | I | pin metadata |
| | D · C | grid · center lines |
| | H · V · Q | mirror · flip · rotate |
| **screenshot** | S | screenshot, full frame: the file's frame at its own size |
| | shift+S | screenshot, as shown: the window's view |
| | ctrl+C | copy: the marks selected in markup mode, else the text selected in the metadata panel, else the frame |
| | ctrl+V | in markup mode: paste the copied marks on the frame on screen |
| | E | markup mode |
| | shift+[ · shift+] | in markup mode with a group selected: its in / out, at the frame on screen |
| | ctrl+Z | undo a change to marks |
| | ctrl+shift+Z · ctrl+Y | redo a change to marks |
| | delete · backspace | take off the selected marks (backspace is 1× speed when none is selected) |
| | drag on no mark, with select | a marquee: select the marks it touches or holds |
| | ctrl+click, with select | put a mark in the selection, or take it out |
| | alt+drag, with select | drag copies of the selected marks |
| **sound** | M | mute |
| | ↑ · ↓ | volume up / down, but on an image: the image before / after |
| **window** | P | fullscreen |
| | shift+P | fullscreen on the next display |
| | right-click | every command |
| | ? | help, on its page of keys |
| | ctrl+, | settings |
| | ctrl+E | export: the panel, or with it up, export |
| | esc | leave fullscreen, close; with nothing to close, the file in the browser |

**esc** leaves fullscreen, then lets go of text selected in the metadata panel, then drops markup text being typed, then closes a menu, then lets go of the selected marks and group, then ends markup mode, then shows the tab's file in the browser, as the tab's back arrow does. with help up, any key closes it and then does what it does. **esc** and **?** only close it.

in the browser, letters select names instead of running commands:

| key | does |
|---|---|
| ↑ · ↓ | move in the column. with nothing selected, ↓ takes the first and ↑ the last |
| → · ← | into a folder, on what was selected there, else its first; from a video, into the cards · back to the column before |
| arrows, in the cards | card by card, over the ends of rows; ↑ · ↓ a row. ← from the first card goes back to the column |
| home · end | first / last |
| enter | open the selected card or folder, or play the files picked |
| shift+enter | open folder: play the folder |
| ctrl+shift+enter | play the folder with its subfolders |
| backspace | up a folder |
| letters | select the first name that starts with them (a second's pause starts over) |
| ctrl+L | type or paste a path into the address |
| alt+← · alt+→ (or ctrl) | back / forward (also the keyboard's back and forward keys and the mouse's side buttons) |
| f5 · ctrl+R | read again |
| esc | back to the clip |

## formats

| | |
|---|---|
| **video** | hap (hap, hap alpha, hap q, hap q alpha, hap alpha-only, hap r, hap hdr), notchlc, prores (422 proxy to 4444 xq), avid dnxhd and dnxhr (lb to 444, 8 to 12-bit, 444 stored as y'cbcr, as rgb, or block by block as either, as davinci resolve and nuke write it), h.264, hevc (8 and 10-bit), vp9 |
| **containers** | mov, mp4 (fragmented too), m4v, mkv, webm, mxf (dnx and prores, in op1a and avid's op-atom, whose sound is in files of its own and is not heard) |
| **stills** | png, jpeg, tiff, tga, dpx, exr: one file, or a numbered sequence as one clip. svg, drawn at the size it states with its longer side brought up to 2048 pixels or down to 4096, and smaller, or not at all, when it asks for more drawing than one picture may take; the title says "drawn". a numbered run of svgs is a set of drawings, each its own, not a sequence. an image inside an svg is drawn up to 4096 × 4096, an svg inside it not at all, and nothing it names outside itself is read |
| **sound** | a clip's sound track, and wav, w64, aif, aiff, caf, mp3, flac, m4a, aac, ogg, opus, wma, ac3, eac3 and dts files (see [sound files](#sound-files)) |
| **decoding** | hap on the GPU. h.264, hevc and vp9 on the GPU where it can, else in software. prores, dnx and notchlc in software. on macOS, h.264, hevc and prores 422 use the system's decoder |
| **export** | copies of any of these. h.264 and hevc from the GPU's or the system's own encoder, prores, hap and png sequences. sound as aac from the system, or as pcm |
| **untested** | hap q alpha and hap alpha-only on real files. exr compressions other than none, rle and zip |
| **not yet** | mpeg-ts and other containers that do not list their frames up front, avi, codecs with long groups (h.264, hevc) in mxf |

## privacy

- **the update check is all eyepiece sends.** when it starts, and once a day while it is open, it asks GitHub for the latest release's manifest, with only `eyepiece/<version>` as its user agent: no account, id, file name or setting. a switch in settings turns it off, and a release is downloaded only when you press **update**.
- on a network volume, the browser reads only the folder's listing until you open a file or ask.
- what eyepiece keeps stays on your machine: its settings file, the preview cache and your screenshots. your notes are saved beside the clips they are on, in each folder's `eyepiece.yaml`, and go where the folder goes; a setting keeps them on your machine instead. a trim you save is written beside its clip, and an export beside its clip or in the folder you chose for exports; each is logged in its clip's folder's `eyepiece.yaml`. the encoders the first export found are kept in eyepiece's own cache folder.
