# Sound files open as tabs, and the picture area shows their sound

The design said an audio-only file is not opened: "this is a picture tool" (plan section 02). The owner reversed that on 2026-12-04: wav, aiff, mp3, flac, m4a, ogg and the other common sound files open as tabs of their own, and the picture area shows the sound (concepts reviewed as an artifact the same day; he chose "d" and every recommendation on it). Both ffmpeg builds already carried the decoders, and the player already played sound, so this adds no library and no license.

What a sound tab shows: the whole file's waveform, one lane per channel, with the played part bright and any clip (a sample at full scale) in amber, eyepiece's color for a fault in a file; under it, 31 third-octave bars of what is playing; at the right, the master meters (what goes to the output). The waveform is read once, in the background, on a local disk only. On a network volume the file is read only as it plays (adr 0004), so the tab shows the bars and meters without it.

A sound file is decided by its streams: no picture, or only an attached picture (cover art), is sound. It counts in frames at the settings' rate for image sequences, shown as assumed and settable on the bar, so the trim, loop one and stepping work as they do for clips. Time is shown beside the frames. Notes and a saved trim do not work on a sound file yet: markup draws on a picture, and a copy is cut at a picture's key frames.

The owner also asked for the master meters over videos with sound, behind a switch on the bar that is remembered (off until turned on).

## Consequences

- Picture-only tools (screenshot, markup, zoom, guides, look) do nothing on a sound tab, and their buttons are not shown.
- Changing the rate moves a sound file's trim to the frames that keep its times.
- A variable-bit-rate mp3 that states no length is labeled "about" until the waveform's read gives its exact length.
- In the browser a sound file's card shows its waveform, or the cover art an mp3 or m4a carries.
