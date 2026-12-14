# makes the tiny clips the tests read, and the referee picture for one of them. needs a full ffmpeg on the path
# (the hap, x264, x265 and prores encoders are not in the lgpl build the player ships with). the results are committed;
# rerun only to change them.
$ErrorActionPreference = 'Stop'
$here = $PSScriptRoot
function Out-Clip([string]$name) { Join-Path $here $name }

ffmpeg -v error -y -f lavfi -i 'testsrc2=s=64x64:r=60' -frames:v 3 -c:v hap -format hap -chunks 2 (Out-Clip 'hap_64.mov')
ffmpeg -v error -y -f lavfi -i 'testsrc2=s=64x64:r=60000/1001' -frames:v 3 -c:v hap -format hap_q -chunks 4 (Out-Clip 'hapq_64.mov')
ffmpeg -v error -y -f lavfi -i 'testsrc2=s=64x64:r=30,format=rgba' -frames:v 2 -c:v hap -format hap_alpha (Out-Clip 'hapalpha_64.mov')
# ffmpeg's own decode of the first hap frame: the referee our blocks are checked against
ffmpeg -v error -y -i (Out-Clip 'hap_64.mov') -frames:v 1 -f rawvideo -pix_fmt rgb24 (Out-Clip 'hap_64.frame0.rgb')

# clips ffmpeg decodes. key frames close together, so steps cross them; b-frames, so frames are stored out of order
ffmpeg -v error -y -f lavfi -i 'testsrc2=s=64x64:r=30' -frames:v 12 -c:v libx264 -g 4 -bf 2 -pix_fmt yuv420p -an (Out-Clip 'h264_64.mp4')
ffmpeg -v error -y -f lavfi -i 'testsrc2=s=64x64:r=30' -frames:v 12 -c:v libx265 -x265-params 'keyint=4:min-keyint=4:bframes=2:log-level=error' -pix_fmt yuv420p10le -tag:v hvc1 -an (Out-Clip 'hevc10_64.mp4')
ffmpeg -v error -y -f lavfi -i 'testsrc2=s=64x64:r=24' -frames:v 4 -c:v prores_ks -profile:v 3 -pix_fmt yuv422p10le -an (Out-Clip 'prores_64.mov')
# avid dnx, at about the smallest its encoder takes (256x120): dnxhr hqx (10-bit 4:2:2) and 444 in mov, 444 stored
# as rgb (full range), and lb (8-bit) in mxf: op1a with a tone and a timecode, and
# avid's op-atom (the picture alone), 120 lines high, which mxf states as 128 stored. mxf lists no frames up front, so
# they are counted
ffmpeg -v error -y -f lavfi -i 'testsrc2=s=256x144:r=24' -frames:v 3 -c:v dnxhd -profile:v dnxhr_hqx -pix_fmt yuv422p10le -an (Out-Clip 'dnxhr_hqx_256.mov')
ffmpeg -v error -y -f lavfi -i 'testsrc2=s=256x144:r=24' -frames:v 1 -c:v dnxhd -profile:v dnxhr_444 -pix_fmt yuv444p10le -an (Out-Clip 'dnxhr444_256.mov')
# rgb as avid lays it out (red, green, blue: ffmpeg's encoder writes its own green, blue, red, so the planes go in
# shuffled) in four bars, red, green, blue and gray. then the same with the header allowing the color transform that no
# block uses, as adobe media encoder's "rgb 444" writes it
$bars = 'color=red:s=64x144[a];color=0x00ff00:s=64x144[b];color=blue:s=64x144[c];color=0x808080:s=64x144[d];[a][b][c][d]hstack=inputs=4[out0]'
ffmpeg -v error -y -f lavfi -i $bars -frames:v 1 -vf 'format=gbrp10le,shuffleplanes=2:0:1' -c:v dnxhd -profile:v dnxhr_444 -pix_fmt gbrp10le -an (Out-Clip 'dnxhr444_rgb_256.mov')
$b = [IO.File]::ReadAllBytes((Out-Clip 'dnxhr444_rgb_256.mov'))
$at = @(0..($b.Length - 0x2d) | Where-Object { $b[$_] -eq 0 -and $b[$_ + 1] -eq 0 -and $b[$_ + 2] -eq 2 -and $b[$_ + 3] -eq 0x80 -and $b[$_ + 4] -eq 3 })
if ($at.Count -ne 1) { throw "dnxhr444_rgb_256.mov: $($at.Count) frame headers found, not 1" }
$b[$at[0] + 0x2c] = $b[$at[0] + 0x2c] -bor 1
[IO.File]::WriteAllBytes((Out-Clip 'dnxhr444_act_rgb_256.mov'), $b)
# the same frame in mxf, as adobe writes it
ffmpeg -v error -y -i (Out-Clip 'dnxhr444_act_rgb_256.mov') -c copy (Out-Clip 'dnxhr444_act_rgb_256.mxf')
# and a frame that mixes both, as davinci resolve and nuke write dnxhr 444: the bars' rows of blocks coded as rgb (the
# frame above) and as y'cbcr (bt.709, video range), in turn. a dnx row starts afresh, so rows splice: the y'cbcr frame
# takes every other row of the rgb one, and its row table says where each now starts
function Find-DnxFrame([byte[]]$f, [string]$name) {
    $at = @(0..($f.Length - 0x2d) | Where-Object { $f[$_] -eq 0 -and $f[$_ + 1] -eq 0 -and $f[$_ + 2] -eq 2 -and $f[$_ + 3] -eq 0x80 -and $f[$_ + 4] -eq 3 })
    if ($at.Count -ne 1) { throw "$($name): $($at.Count) frame headers found, not 1" }
    $at[0]
}
# media composer's 444 mxf stores video-level rgb and names those levels in its rgba descriptor. ffmpeg's muxer
# always writes 0 and 1023, so set the two references to 64 and 940 and allow the color transform as above.
$video = Out-Clip 'dnxhr444_video_256.mxf'
ffmpeg -v error -y -f lavfi -i $bars -frames:v 1 -vf 'format=gbrp10le,lutrgb=r=64+val*876/1023:g=64+val*876/1023:b=64+val*876/1023,shuffleplanes=2:0:1' -c:v dnxhd -profile:v dnxhr_444 -pix_fmt gbrp10le -an $video
$limited = [IO.File]::ReadAllBytes($video)
$frame = Find-DnxFrame $limited $video
$limited[$frame + 0x2c] = $limited[$frame + 0x2c] -bor 1
$refs = [regex]::Matches([BitConverter]::ToString($limited), '34-06-00-04-00-00-03-FF-34-07-00-04-00-00-00-00')
if ($refs.Count -ne 1) { throw "$($video): expected one pair of rgb references" }
$maxAt = $refs[0].Index / 3
$limited[$maxAt + 7] = 0xac
$limited[$maxAt + 15] = 64
[IO.File]::WriteAllBytes($video, $limited)

function Get-DnxRows([byte[]]$f, [int]$at) {
    $n = $f[$at + 0x16c] * 256 + $f[$at + 0x16d]
    @(0..($n - 1) | ForEach-Object { $o = $at + 0x170 + 4 * $_; (($f[$o] * 256 + $f[$o + 1]) * 256 + $f[$o + 2]) * 256 + $f[$o + 3] })
}
$mixed = Out-Clip 'dnxhr444_mixed_256.mov'
ffmpeg -v error -y -f lavfi -i $bars -frames:v 1 -vf 'scale=out_color_matrix=bt709:out_range=tv,format=yuv444p10le' -c:v dnxhd -profile:v dnxhr_444 -an $mixed
$y = [IO.File]::ReadAllBytes($mixed)
$yAt = Find-DnxFrame $y 'dnxhr444_mixed_256.mov'
$rgbAt = Find-DnxFrame $b 'dnxhr444_act_rgb_256.mov'
$yRows = Get-DnxRows $y $yAt
$rgbRows = Get-DnxRows $b $rgbAt
$data = New-Object System.Collections.Generic.List[byte]
for ($r = 0; $r -lt $yRows.Count; $r++) {
    $f, $at, $rows = if ($r % 2 -eq 0) { $b, $rgbAt, $rgbRows } else { $y, $yAt, $yRows }
    # flat bars code every row alike
    $length = $rows[1] - $rows[0]
    $o = $yAt + 0x170 + 4 * $r
    $y[$o], $y[$o + 1], $y[$o + 2], $y[$o + 3] = [byte](($data.Count -shr 24) -band 255), [byte](($data.Count -shr 16) -band 255), [byte](($data.Count -shr 8) -band 255), [byte]($data.Count -band 255)
    $data.AddRange([byte[]]$f[($at + 0x280 + $rows[$r])..($at + 0x280 + $rows[$r] + $length - 1)])
}
# the rgb frame, the same size, held more
if ($data.Count -gt $rgbRows[-1] + $rgbRows[1]) { throw "dnxhr444_mixed_256.mov: the rows do not fit the frame" }
$data.ToArray().CopyTo($y, $yAt + 0x280)
[IO.File]::WriteAllBytes($mixed, $y)
ffmpeg -v error -y -f lavfi -i 'testsrc2=s=256x144:r=24' -f lavfi -i 'sine=f=440:r=48000:d=0.125' -frames:v 3 -c:v dnxhd -profile:v dnxhr_lb -pix_fmt yuv422p -c:a pcm_s24le -shortest -timecode '01:00:00:00' (Out-Clip 'dnxhr_lb_256.mxf')
ffmpeg -v error -y -f lavfi -i 'testsrc2=s=256x120:r=24' -frames:v 3 -c:v dnxhd -profile:v dnxhr_lb -pix_fmt yuv422p -an -f mxf_opatom (Out-Clip 'dnxhr_lb_atom_256.mxf')
# other codecs in mxf: h.264 with b-frames and key frames 8 apart, and prores
ffmpeg -v error -y -f lavfi -i 'testsrc2=s=320x180:r=30' -frames:v 24 -c:v libx264 -g 8 -bf 2 -pix_fmt yuv420p -an (Out-Clip 'h264_320.mxf')
ffmpeg -v error -y -i (Out-Clip 'prores_64.mov') -c copy -an (Out-Clip 'prores_64.mxf')
# big enough for a gpu's decoder to take
ffmpeg -v error -y -f lavfi -i 'testsrc2=s=320x180:r=30' -frames:v 24 -c:v libx264 -g 8 -bf 2 -pix_fmt yuv420p -an (Out-Clip 'h264_320.mp4')
ffmpeg -v error -y -f lavfi -i 'testsrc2=s=320x180:r=30' -frames:v 24 -c:v libx265 -x265-params 'keyint=8:min-keyint=8:bframes=2:log-level=error' -pix_fmt yuv420p10le -tag:v hvc1 -an (Out-Clip 'hevc10_320.mp4')
# x265's open groups, with key frames far enough apart that one is reached by a seek: after each key frame but the
# first is stored a picture that is shown before it and needs the group before (key frames at places 23 and 47 are
# frames 24 and 48)
ffmpeg -v error -y -f lavfi -i 'testsrc2=s=320x180:r=30' -frames:v 72 -c:v libx265 -x265-params 'keyint=24:min-keyint=24:bframes=2:log-level=error' -pix_fmt yuv420p -tag:v hvc1 -an (Out-Clip 'hevc_open_320.mp4')
# a stream gpus do not take (4:2:2, 10-bit), and a container that lists no frames up front
ffmpeg -v error -y -f lavfi -i 'testsrc2=s=64x64:r=30' -frames:v 6 -c:v libx264 -g 3 -pix_fmt yuv422p10le -an (Out-Clip 'h264_422_64.mp4')
ffmpeg -v error -y -i (Out-Clip 'h264_64.mp4') -c copy (Out-Clip 'h264_64.mkv')
# a clip cut from a longer one without re-encoding, starting between key frames: 24 samples stored, an edit list
# hides the first 6, 18 are shown
ffmpeg -v error -y -ss 0.2 -i (Out-Clip 'h264_320.mp4') -c copy (Out-Clip 'h264_cut_320.mp4')
# more containers that list no frames up front: the same clip as a fragmented mp4 (a fragment from each key frame),
# and vp9 in webm. without an sidx, ffmpeg reads every fragment on opening; with one it stops after the first, and
# its table holds 4 of the 12 frames. (an sidx without default_base_moof makes a file ffmpeg itself cannot decode)
ffmpeg -v error -y -i (Out-Clip 'h264_64.mp4') -c copy -movflags frag_keyframe+empty_moov+default_base_moof+global_sidx (Out-Clip 'h264_frag_64.mp4')
ffmpeg -v error -y -f lavfi -i 'testsrc2=s=64x64:r=30' -frames:v 12 -c:v libvpx-vp9 -g 4 -pix_fmt yuv420p (Out-Clip 'vp9_64.webm')
# frames that do not all last the same: six a 30th of a second apart, then six a 15th, with b-frames
ffmpeg -v error -y -f lavfi -i 'testsrc2=s=64x64:r=30' -frames:v 12 -vf "setpts='if(lt(N,6),N,2*N-6)/(30*TB)'" -fps_mode passthrough -c:v libx264 -g 4 -bf 2 -pix_fmt yuv420p -an (Out-Clip 'h264_vfr_64.mp4')

# for the metadata panel. 12 frames at 30000/1001 (0.4004 s) with a drop-frame timecode track and two audio
# tracks: one 0.4 s long, within a frame of the picture, and one 0.3 s long, three frames short
ffmpeg -v error -y -f lavfi -i 'testsrc2=s=64x64:r=30000/1001' -f lavfi -i 'sine=f=440:r=8000:d=0.4' -f lavfi -i 'sine=f=880:r=8000:d=0.3' -map 0:v -map 1:a -map 2:a -frames:v 12 -c:v libx264 -g 4 -pix_fmt yuv420p -c:a pcm_s16le -ac:a:0 2 -timecode '01:00:00;00' (Out-Clip 'av_tc_64.mov')
# tagged bt.709 in the stream and the container, and untagged at 720 lines, where the assumption is bt.709
ffmpeg -v error -y -f lavfi -i 'testsrc2=s=64x64:r=30,setparams=range=tv:color_primaries=bt709:color_trc=bt709:colorspace=bt709' -frames:v 2 -c:v libx264 -pix_fmt yuv420p -an (Out-Clip 'h264_709_64.mp4')
ffmpeg -v error -y -f lavfi -i 'color=c=gray:s=1280x720:r=30' -frames:v 2 -c:v libx264 -pix_fmt yuv420p -an (Out-Clip 'h264_720.mp4')
# tagged bt.709 and video range in the stream alone, with no tags in the container
ffmpeg -v error -y -i (Out-Clip 'h264_64.mp4') -c copy -bsf:v 'h264_metadata=colour_primaries=1:transfer_characteristics=1:matrix_coefficients=1:video_full_range_flag=0' (Out-Clip 'h264_vui709_64.mp4')
# tagged to be turned, as a phone held upright tags what it stores on its side: named for the quarter turns clockwise
# a player makes, which ffmpeg's -display_rotation counts the other way. the 720-line one opens a window taller than wide
foreach ($turn in 90, 180, 270) { ffmpeg -v error -y -display_rotation (360 - $turn) -i (Out-Clip 'h264_320.mp4') -c copy (Out-Clip "h264_320_turn$turn.mp4") }
ffmpeg -v error -y -display_rotation 270 -i (Out-Clip 'h264_720.mp4') -c copy (Out-Clip 'h264_720_turn90.mp4')
# prores 4444 with alpha, tagged bt.709 in its frame header
ffmpeg -v error -y -f lavfi -i 'testsrc2=s=64x64:r=24,format=yuva444p10le,setparams=color_primaries=bt709:color_trc=bt709:colorspace=bt709' -frames:v 1 -c:v prores_ks -profile:v 4 -pix_fmt yuva444p10le -an (Out-Clip 'prores4444_64.mov')
# the same with an alpha that is not opaque: clear at the left, 16 of 1023 more each pixel across
ffmpeg -v error -y -f lavfi -i "testsrc2=s=64x64:r=24,format=yuva444p10le,geq=lum='lum(X,Y)':cb='cb(X,Y)':cr='cr(X,Y)':a='X*16',setparams=color_primaries=bt709:color_trc=bt709:colorspace=bt709" -frames:v 1 -c:v prores_ks -profile:v 4 -pix_fmt yuva444p10le -an (Out-Clip 'prores4444a_64.mov')
# clips with sound: 1 s of tone under a plain picture. aac in stereo with a different tone on each side, so the
# channels can be told apart; pcm in mono (8-bit: 16-bit would not fit the size these clips keep to)
ffmpeg -v error -y -f lavfi -i 'color=c=gray:s=64x64:r=24:d=1' -f lavfi -i 'aevalsrc=0.5*sin(2*PI*440*t)|0.5*sin(2*PI*660*t):s=48000:c=stereo:d=1' -c:v libx264 -pix_fmt yuv420p -c:a aac -b:a 128k (Out-Clip 'tone48_stereo.mov')
ffmpeg -v error -y -f lavfi -i 'color=c=gray:s=64x64:r=24:d=1' -f lavfi -i 'sine=frequency=440:sample_rate=44100:duration=1' -c:v libx264 -pix_fmt yuv420p -c:a pcm_u8 (Out-Clip 'tone44_mono.mov')
# the stereo one in matroska, whose index has no entries for sound
ffmpeg -v error -y -i (Out-Clip 'tone48_stereo.mov') -c copy (Out-Clip 'tone48_stereo.mkv')
# sound files with no picture: 1 s of tone at 48 kHz. made with the player's own ffmpeg too (third_party\ffmpeg\bin),
# which has no lavfi input: the tones come from -filter_complex. its mp3 encoder is windows' own (mp3_mf), which puts
# out nothing for mono
ffmpeg -v error -y -filter_complex 'sine=frequency=440:sample_rate=48000:duration=1' -c:a pcm_u8 (Out-Clip 'tone48_mono.wav')
ffmpeg -v error -y -filter_complex 'sine=frequency=440:sample_rate=48000:duration=1' -c:a flac -sample_fmt s16 (Out-Clip 'tone48_mono.flac')
ffmpeg -v error -y -filter_complex 'aevalsrc=0.5*sin(2*PI*440*t)|0.5*sin(2*PI*660*t):s=48000:c=stereo:d=1' -c:a aac -b:a 64k (Out-Clip 'tone48_stereo.m4a')
ffmpeg -v error -y -filter_complex 'aevalsrc=0.5*sin(2*PI*440*t)|0.5*sin(2*PI*660*t):s=48000:c=stereo:d=1' -c:a mp3_mf -b:a 64k (Out-Clip 'tone48_stereo.mp3')
# an mp3 with no header that states its length (no xing frame): its length is a guess from its bit rate
ffmpeg -v error -y -filter_complex 'aevalsrc=0.5*sin(2*PI*440*t)|0.5*sin(2*PI*660*t):s=48000:c=stereo:d=1' -c:a mp3_mf -b:a 64k -write_xing 0 (Out-Clip 'tone48_bare.mp3')
# an mp3 with cover art: a picture stream marked as an attached picture, which is no picture of the clip's
ffmpeg -v error -y -i (Out-Clip 'still_8bit.png') -filter_complex 'aevalsrc=0.5*sin(2*PI*440*t)|0.5*sin(2*PI*660*t):s=48000:c=stereo:d=1[a]' -map '[a]' -map 0:v -c:a mp3_mf -b:a 64k -c:v copy -disposition:v attached_pic (Out-Clip 'tone48_cover.mp3')
# stills, from patterns whose numbers the tests know. no name may end in digits unless it is a frame of a sequence:
# the tests open stills from this folder, and numbered names that share a stem fold into one sequence.
# 8-bit: pixel (x, y) is red 16x, green 16y, blue 128; the tga adds alpha 16x + 15
ffmpeg -v error -y -f lavfi -i "nullsrc=s=16x16,format=gbrp,geq=r='X*16':g='Y*16':b='128'" -frames:v 1 -pix_fmt rgb24 (Out-Clip 'still_8bit.png')
ffmpeg -v error -y -f lavfi -i "nullsrc=s=16x16,format=gbrap,geq=r='X*16':g='Y*16':b='128':a='X*16+15'" -frames:v 1 -pix_fmt bgra (Out-Clip 'still.tga')
# 16-bit: red 4096x + y, green 4096y + x, blue 1234; the tiff adds alpha 65535 - x
ffmpeg -v error -y -f lavfi -i "nullsrc=s=16x16,format=gbrp16le,geq=r='X*4096+Y':g='Y*4096+X':b='1234'" -frames:v 1 -pix_fmt rgb48be (Out-Clip 'still_16bit.png')
ffmpeg -v error -y -f lavfi -i "nullsrc=s=16x16,format=gbrap16le,geq=r='X*4096+Y':g='Y*4096+X':b='1234':a='65535-X'" -frames:v 1 -pix_fmt rgba64le (Out-Clip 'still_16bit.tif')
# 10-bit: red 64x + y, green 64y, blue 777
ffmpeg -v error -y -f lavfi -i "nullsrc=s=16x16,format=gbrp10le,geq=r='X*64+Y':g='Y*64':b='777'" -frames:v 1 -pix_fmt gbrp10le (Out-Clip 'still_10bit.dpx')
# 16-bit gray: 4096x + y
ffmpeg -v error -y -f lavfi -i "nullsrc=s=16x16,format=gray16be,geq=lum='X*4096+Y'" -frames:v 1 -pix_fmt gray16be (Out-Clip 'still_gray.png')
# one flat color, so a lossy jpeg comes back close to it: red 0x33, green 0x66, blue 0x99
ffmpeg -v error -y -f lavfi -i 'color=c=0x336699:s=16x16' -frames:v 1 -q:v 1 (Out-Clip 'still.jpg')
# exr: the floats are written by hand, as ffmpeg's filters do not give exact float values. pixel (x, y) is red x/8,
# green y/16, blue 2.5 (above 1, so nothing may clip it) and alpha 0.5, all exact in half floats too
$raw = New-Object byte[] (16 * 16 * 4 * 4)
for ($y = 0; $y -lt 16; $y++) {
    for ($x = 0; $x -lt 16; $x++) {
        # gbrapf32le: the green, blue, red and alpha planes, one after another
        foreach ($p in @(@(0, ($y / 16)), @(1, 2.5), @(2, ($x / 8)), @(3, 0.5))) {
            [BitConverter]::GetBytes([single]$p[1]).CopyTo($raw, $p[0] * 1024 + ($y * 16 + $x) * 4)
        }
    }
}
# left in the temp folder afterwards: 4 KB, written over on each run
$rawPath = Join-Path $env:TEMP 'eyepiece-exr-pattern.raw'
[IO.File]::WriteAllBytes($rawPath, $raw)
# the float one states its rate, as exr can. ffmpeg stores it premultiplied, as exr is: red x/16, green y/32, blue 1.25
ffmpeg -v error -y -f rawvideo -pix_fmt gbrapf32le -s 16x16 -framerate 30000/1001 -i $rawPath -frames:v 1 -format float -compression zip1 (Out-Clip 'still_float.exr')
# the half one has no alpha: the same planes but the last, rather than an ffmpeg conversion, which clips floats to 0..1
[IO.File]::WriteAllBytes($rawPath, [byte[]]$raw[0..3071])
ffmpeg -v error -y -f rawvideo -pix_fmt gbrpf32le -s 16x16 -i $rawPath -frames:v 1 -format half -compression rle (Out-Clip 'still_half.exr')
# a numbered run with its third frame left out: frame n (from 1) is red 40n, all else 0
ffmpeg -v error -y -f lavfi -i "nullsrc=s=16x16,format=gbrp,geq=r='(N+1)*40':g='0':b='0'" -frames:v 2 -start_number 1 -pix_fmt rgb24 (Out-Clip 'seq.%04d.png')
ffmpeg -v error -y -f lavfi -i "nullsrc=s=16x16,format=gbrp,geq=r='(N+4)*40':g='0':b='0'" -frames:v 2 -start_number 4 -pix_fmt rgb24 (Out-Clip 'seq.%04d.png')
