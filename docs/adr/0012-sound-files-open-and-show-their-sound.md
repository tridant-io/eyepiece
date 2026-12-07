# Sound files open as tabs, and the picture area shows their sound

The design said an audio-only file is not opened: "this is a picture tool" (plan section 02). The owner reversed that on 2026-12-04: wav, aiff, mp3, flac, m4a, ogg and the other common sound files open as tabs of their own, and the picture area shows the sound (concepts reviewed as an artifact the same day; he chose "d" and every recommendation on it). Both ffmpeg builds already carried the decoders, and the player already played sound, so this adds no library and no license.

What a sound tab shows: the whole file's waveform, one lane per channel, with the played part bright and any clip (a sample at full scale) in amber, eyepiece's color for a fault in a file; under it, 31 third-octave bars of what is playing; at the right, the master meters (what goes to the output). The waveform is read once, in the background, on a local disk only. On a network volume the file is read only as it plays (adr 0004), so the tab shows the bars and meters without it.

A sound file is decided by its streams: no picture, or only an attached picture (cover art), is sound. It counts in frames at the settings' rate for image sequences, shown as assumed and settable on the bar, so the trim, loop one and stepping work as they do for clips. Time is shown beside the frames. A sound file takes notes (the owner, 2026-12-05): markup draws on a canvas of 2000 by 1000 fitted to the window as a picture is, so it lies over the waveform and the bars, and its groups are ranges of frames as a clip's are. A saved trim does not work on a sound file yet: a copy is cut at a picture's key frames.

The owner also asked for the master meters over videos with sound, behind a switch on the bar that is remembered (off until turned on). On 2026-12-06 he changed that: a video with sound has very small meters on the bar beside the sound, with no labels, and they are a button. A click pins the meters' panel: the spectrum and the master meters with their scale, held peaks and clip lights, drawn as the metadata panel is. The panel replaced the meters over the picture, and the remembered setting now says whether it is pinned. The same day, after trying it: the small meters became ladders of rungs (two solid bars read as the pause icon), and both this panel and the metadata panel are dragged by their headers to a place that is remembered.

## Consequences

- Picture-only tools (screenshot, zoom, guides, look) do nothing on a sound tab, and their buttons are not shown. Markup works (E), without its save image.
- Changing the rate moves a sound file's trim to the frames that keep its times.
- A variable-bit-rate mp3 that states no length is labeled "about" until the waveform's read gives its exact length.
- In the browser a sound file's card shows its waveform, or the cover art an mp3 or m4a carries. Resting the pointer on it plays the file from the place under the pointer, and a move across it scrubs (the owner, 2026-12-05); on a network volume only once its folder's previews are asked for, as its pictures are.
