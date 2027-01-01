# de Blob (Universomo / THQ Wireless)

[Windows x64 and Android ARM64 test build](https://github.com/stranno/touchHLE-Compat/actions/runs/53058083268)
at `b75ab657`. All three supplied IPAs use `com.universomo.blob`. Test with
separate sandboxes to avoid sharing preferences and progress.

## What changed between the preserved packages?

| CFBundleVersion | MinimumOSVersion | Executable size (bytes) | ARM __text (bytes) | Icon.png (bytes) |
| --- | --- | ---: | ---: | ---: |
| 1.0.3 | unspecified | 923,056 | 618,608 | 1,304 |
| 1.0.4 | unspecified | 923,056 | 618,608 | 1,885 |
| 1.0.8 | 2.2 | 928,528 | 622,132 | 1,304 |

The internal versions agree with blob.cfg. The 57 x 57 app icon in 1.0.4
adds the logo and changes the composition. Versions 1.0.3 and 1.0.8 use
byte-identical icons. All three have the same iTunesArtwork file.

The 197 changed bytes in the first two Mach-O files all fall within the
LC_CODE_SIGNATURE range. Their executable code is identical. The metadata,
icon and packaging changed. Version 1.0.8 has different code, declares
the iPhone OS 2.2 SDK and changes db, fnt, en, $check and blob.cfg.
It adds an Orange France URL, link settings and two English strings
about visiting a WAP site. The levels, outfits, main image archive and
bundled audio files match across all three versions.

The native ARM binaries contain C++ symbols for Java-style I/O classes
and paths referencing Nimbus, cpp-midp and generated game code. The
configuration retains MIDlet fields including a reference to blob.jar.
These are signs of a shared mobile toolchain. The packages run native
code and do not contain a JAR. This comparison cannot establish exactly
which platform's game source was used.

## Startup sequence

The Windows log for 1.0.3 stopped on the first failure. Linux reproduced
the same sequence in all three packages as each missing feature was added.

1. UIKit received `+[UIView setAnimationsEnabled:YES]`. Implement the
   class switch and getter with an enabled default. The switch gates
   implicit changes on view-backed layers inside animation blocks.
   Standalone Core Animation layers keep their usual behavior.
2. Foundation received `+[NSInputStream inputStreamWithFileAtPath:]` for
   blob.cfg, followed by reads of the splash screens and resource archives.
   The new synchronous streams use touchHLE's guest filesystem. They
   provide open, close, status, availability, bounded reads and writes,
   append and truncation. Asynchronous events and delegates remain outside
   this implementation. The legacy file system attributes query forwards
   to the existing free-space estimate for saves.
3. Core Graphics rejected bitmap flags 0x2006. This is 32-bit little-endian
   RGB with a skipped first component. A logical XRGB pixel occupies bytes
   B, G, R, X. The observed surface is 320 x 480 with a 1,280-byte stride.
   Drawing and image snapshots now use the same component offsets, with
   opaque alpha for skipped components. No app-specific option is needed.

## Verification

- Linux, Mesa llvmpipe, independent sandboxes. In each version, enable
  sound, choose Play, enter Training, decline tilt, dismiss the movement
  instructions and touch the yellow robot. All three reached the training
  arena, moved and changed color. The debug runs used a null audio device.
- In 1.0.8, changing Sound from 3 to 2 and leaving Options created a
  327-byte Documents/blobgd.rs file. A fresh process with that saved
  sandbox showed Sound 2 in Options. This verifies preference persistence.
- The ARM suite passed 117/117, including animation switch restoration and
  a binary file stream round trip with truncation, append, short read and
  EOF. Local Clang needed -Wno-error=implicit-function-declaration for
  unrelated GUI declarations. The host suite passed 73/74, including the
  new pixel layout test. The existing duplicate __Block_object_dispose
  export still fails no_duplicate_functions.
- On devices, check the loading sequence, sound, touch and tilt controls,
  color changes and progress after Training. Full progression is untested.

## Legacy keypad cheats

All three builds retain a working numeric parser. In 1.0.3 and 1.0.4,
`_checkCheat` and `cheat` start at guest addresses 0x505d8 and 0x52c44.
In 1.0.8 they start at 0x50e04 and 0x53470. `initCheats` reads
`Enable-Cheats` from the MIDlet properties. The game checks `useCheats`
before applying the gameplay codes and stores a separate `cheatsUsed`
flag in its options.

The original parser clears its buffer on `*`, shifts in one four-bit
digit at a time and submits on `#`. For example, `*8653#` corresponds to
UNLK on a telephone keypad. The iOS touch path sends coordinates to
`_setPointer`. No built-in way to send this keypad sequence was found.
These codes are not touchHLE keyboard shortcuts.

| Sequence | Effect | Evidence |
| --- | --- | --- |
| `*8653#` | Unlock all 16 blocks in both Revolution and Free Splash | Tested in both modes across two builds |
| `*4483#` | Add 20,000 points | Tested in Free Splash |
| `*2258#` | Collect a blue bot | Tested in Free Splash |
| `*3948#` | Mark the block complete | Tested in Free Splash |
| `*2733#`, `*2935#` | Collect a bot of color index 2 or 4, likely red or yellow | Code inspection |
| `*5639#` | Set the remaining time to five seconds | Code inspection |
| `*8463#` | Set the timer from a level database value multiplied by 10,000 ms | Code inspection |
| `*6837#` | Clear the completion flag and request the same in-game exit as 3948 | Code inspection |
| `*7246#` | Set the painted building tile count to the total | Code inspection |
| `*7373#` | Set Blob's size to 0 and color index to 7 | Code inspection |
| `*8767#` | Award the selected trophy | Code inspection |
| `*6674#` | Set the messageWaiting flag | Code inspection |

The parser also dispatches test mode (878), string checks (787) and
bitmap font checks (368). A test of 878 through synthetic key presses
ended in an Objective-C assertion. The cause remains unclear.

Local diagnostic copies routed a narrow touch strip to `_keyPressed`
(1.0.3) or `_checkCheat` (1.0.8). The parser, cheat handlers and save
logic stayed intact. The probes reached Free Splash block 16 on 1.0.3
and the Revolution block 16 selector on 1.0.8. No input modification
is included in the emulator. Keep test saves separate from real progress.

Changing the volume after unlocking produced a 327-byte options save.
On restart it still led to Training. The game serializes the two sets of
16 unlock flags only when `gameExists` is set. Completing Free Splash
block 16 with the diagnostic 1.0.3 copy produced a 405-byte
`Documents/blobgd.rs`. A fresh process running the unmodified 1.0.8 IPA
loaded that save and offered block 16 in both modes. It includes a test
record and the cheats flag. Use a separate sandbox for progression tests.
