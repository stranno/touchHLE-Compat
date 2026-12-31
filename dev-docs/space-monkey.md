# Space Monkey (Glu, 2008)

Tested with version 1.0, bundle ID `com.glu.spacemonkey1`. The tester confirmed
playable builds on Windows and Android at 46267b8a. The tester also confirmed
physical Android vibration on [build a9efefca](https://github.com/stranno/touchHLE-Compat/actions/runs/52803274993).

## Movie orientation

The Windows log from 323b09c8 identifies the first movie as `glu.m4v`.
All twelve M4V files have 480 × 320 video and identity video track display
matrices. Info.plist supplies no interface orientation hint. The pixels
themselves distinguish the files. The Glu logo is sideways, while the
“SPACE SANITATION” sign and characters in `intro.m4v` are already upright.

The profile combines `--movie-rotation=90` with
`--movie-rotation-file=glu.m4v`. The filter compares the exact basename.
Without a filter, existing rotation profiles keep their previous behavior.
Only the temporary copy receives the clockwise display transform. The
original IPA stays untouched. A standalone check using TempMovie applied
the transform once, rejected a second rotation and produced an upright
320 × 480 display at 16.5 seconds. FFmpeg streamhash produced identical
SHA-256 values for each compressed stream before and after the edit.

## Failures after playback

1. Windows logged normal completion (`reason=0`) immediately before an
   assertion in `ns_data.rs`. The assertion required both a non-null
   pointer and a positive length. The ARM regression reproduced it with
   empty data. Empty NSData now yields an empty slice without reading a
   guest pointer. UIImage releases the receiver and returns nil when
   decoding fails. Nonempty data still requires a valid pointer.
2. With the assertion removed, a missing texture led to an invalid
   Objective-C receiver during CImage::GetWidth. In a traced startup,
   49 of 88 image inputs had zero length despite pointing to PNG data.
   In this build CBigFileReader::GetFile (0x4e328) can return a copy of
   an uncompressed entry without setting its output length. CImage::Load
   passes that length to NSData. A nil image alone cannot recover the
   texture the game expects.
3. The opt-in `--legacy-zero-length-png` path only affects UIImage.
   It requires an owned buffer at the exact base of a live default heap
   allocation and checks the PNG signature. The decoder gets at most the
   allocation size, which may include padding. NSData still reports zero.
   Other apps keep the normal decoding rules. Disable with
   `--no-legacy-zero-length-png` for comparison.
4. The next stop was a missing `_mbsrtowcs` import. The implementation
   follows the single-byte C locale model used by mbstowcs. It supports
   sizing, advancing the source on partial writes and clearing the source
   pointer after writing the terminator. Stateful encodings are outside
   this implementation.

## Validation

- Linux, Mesa software rendering, GLES1-on-GL2 and dummy audio. Movie
  completion is simulated on this platform. Reached Play, advanced the
  tutorial, dragged to rotate, caught an object and scored 10 points.
  Relaunch restored the tutorial with that score.
- ARM TestApp passed 113/113, including test_NSData_empty_decoding and
  test_mbsrtowcs. The Rust library suite passed 66/67. The duplicate
  export check finds _Block_object_dispose in both src/objc.rs and
  src/libc/blocks.rs, already present at 79b9c08d.
- [Windows and Android build 46267b8a](https://github.com/stranno/touchHLE-Compat/actions/runs/52800585176)
  passed the tester's playback and skip checks on both platforms. They
  completed several Android levels with working graphics and audio.
  Vibration was enabled in the game but the emulator only logged a TODO.

## Resuming a session

The tester confirmed that Space Monkey resumes play after relaunch, as
[Pole Position Remix](pole-position-remix.md) does. In the Linux tutorial
test, the game restored the score and tutorial step. Its sandbox contained
`Documents/savegame.dat` (532 bytes in this sample) and `Documents/prefs.dat`
(20 bytes). The game manages this save through its own files. Reproducing
the resume behavior requires no emulator-wide memory snapshot.

## System vibration

The ARM executable calls AudioServicesPlaySystemSound with 0xFFF from
CLevel::OnLevelFailed, CMonkey::Hurt, CMonkey::HitEnemy and CTiltMeter::Update.
These are conditional call sites. For a short hardware check, enable vibration
in the game and fail a level. Collecting ordinary items is not a reliable test.

The shared AudioServices implementation approximates a pulse with 400 ms
because the guest supplies no timing or strength. Android uses the device
vibrator with game audio attributes and system default strength. Desktop
builds request half strength on both motors of the first SDL controller
that accepts rumble. Use --no-vibration to disable it or --vibration to
restore the default. Neither option forces the game to request a pulse.

Look for "System vibration:" in touchHLE_log.txt. A request confirms that
the platform API accepted the call. Device policy or hardware can still
suppress feedback. If the line is absent, check the build and in-game event.

The updated ARM test app passed 114/114 headless and in windowed Linux
tests. A temporary SDL virtual controller recorded 32768 on each motor
with vibration enabled and no rumble callback with --no-vibration. The
test also passed with no controller attached. On Windows 11, the tester confirmed
physical vibration with an Xbox Series X controller.
