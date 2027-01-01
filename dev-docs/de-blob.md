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

## Repeating sound effects during gameplay

[Windows x64 and Android ARM64 test build](https://github.com/stranno/touchHLE-Compat/actions/runs/53060725670)
at `aa555143`. The first smoke tests used a null audio device and missed
this issue. A Windows player reported an indefinitely repeating effect
while movement and rendering continued.

### Why the effect could repeat

The game submits several buffers to an AudioQueue. Its
`AudioPlayer::handleOutputBuffer` decrements a positive loop count at
end of file. When the last play is exhausted, it requests
`AudioQueueStop(queue, false)`. The pending samples should still play.
If asked for more audio at EOF with the counter already at zero, the
player goes through its looping path and reads from the beginning.

touchHLE used to request another refill for every processed buffer,
even while draining. It also took a snapshot of the playback state
before calling guest code. The second buffer could therefore restart
the effect indefinitely. Music ran on an independent queue.

AudioQueue now checks the live state before each refill, including
multiple buffers retired in a single run-loop pass. After guest code
returns it looks up the queue again. A draining queue plays any data
already submitted and finishes when its pending list is empty. This
also covers buffers still waiting to be submitted to OpenAL. The fix
is shared by applications and requires no bundle ID or user option.

### Regression check

1. Start Training with sound enabled and tilt disabled. Dismiss the
   movement prompts and touch the first yellow robot. Stop touching the
   screen for ten seconds. Keep the game running.
2. Check for one pickup effect over continuing music. Move again and
   check that another pickup can play the effect once more.
3. For an instrumented run, enable audio_queue debug logging and capture
   the OpenAL Soft wave output. Check for an asynchronous stop followed
   by completion without further refill requests for that playback.

On Linux, normalized cross-correlation against the opening of the
supplied `au12.wav` found 14 matches before the fix and one after it
in ten-second windows covering the first pickup in 1.0.8. The analysis
used 12 kHz mono, a 2,200-sample reference, a 0.80 threshold and at
least 150 ms between peaks. A later pickup played the same sound again.
The queue log confirmed the stop completed each time. The corrected
1.0.3 and 1.0.4 runs also produced one match each over ten seconds.
The Windows and Android builds still need listening checks on devices.

## Every second frame missing during movement

[Windows x64 and Android ARM64 test build](https://github.com/stranno/touchHLE-Compat/actions/runs/53066267800)
at `108b030a`. The reference recording pairs an iPod touch 4 on iOS 6.1.6
with touchHLE. The level clock kept counting down while the scenery moved
in much larger steps on the emulator. Camera motion and display persistence
limit the precision of measurements on the filmed device.

### Where the frame went

1. The native static initializer stores 60 ms in `tickInterval`.
   `_startMainLoop` schedules a repeating task with that period.
   `TickerTask::run` calls `_tick` and requests a repaint. This gives
   roughly 16.67 opportunities per second for a new game image.
2. On the old build, a trace of timer callbacks and UIView drawing during
   steady movement showed both running about every 60 ms. The expensive
   and nearly empty drawing calls alternated. Counting compositor swaps
   alone would have missed the problem.
3. Each time `blobView` draws, it scales the current transform by (1, -1).
   `GraphicsFlusher::commitFlush` draws into (0, -480, 320, 480). With the
   vertical flip, this covers the visible 320 by 480 bitmap.
4. touchHLE reused the layer's bitmap context and only tried to undo the
   bounds translation. The flip survived. The next flip cancelled it,
   putting the entire image below the visible rectangle. Even clearing
   was affected by the previous transform. The player saw the old pixels
   until the third pass.

Commit `74f47b81` saves the graphics state before translating the layer
bounds and restores it when the drawing delegate returns. This keeps the
backing store reusable and prevents the transform leaking across passes.
The ARM test `test_layer_drawing_state` flips a small UIView twice on
successive displays. It failed on the old implementation and passed with
the fix.

Commit `108b030a` accelerates full clears of packed RGBA buffers and
opaque 1:1 draws into those buffers. For a vertical flip it copies complete
rows in reverse order. A transparent source pixel, global opacity below
one, another blend mode, padding, clipping or an unsupported transform
takes the existing rasterization path. The unit test covers both row
orders and rejected inputs.

### Local comparison

Linux, Xvfb, Mesa llvmpipe, optimized emulator crate with temporary timing
probes. In Training with tilt disabled, alternate left and right once per
second for six seconds. Sample the same gameplay region excluding the
clock and count changes in its pixel bytes. These are sample runs, subject
to host load and capture timing. They measure visible content changes.

| Game | Emulator | Changes in 6 s | Median interval |
| --- | --- | ---: | ---: |
| 1.0.8 | Before | 48 | 118.4 ms |
| 1.0.8 | Fixed | 98 | 60.8 ms |
| 1.0.3 | Fixed | 100 | 58.9 ms |
| 1.0.4 | Fixed | 99 | 59.9 ms |

The final build excludes the probes. The ARM CLI suite passed 118/118.
The Rust suite passed 74 tests with the existing duplicate export failure
for `__Block_object_dispose` in `no_duplicate_functions`.

### Scope and device checks

The game supplies the emulator with a finished bitmap. Drawing that
bitmap more often repeats the same scene. Shortening the timer would also
run game logic and input processing more often. Generating intermediate
frames would require a separate interpolation strategy with potential
latency and artifacts around sprites, text and camera motion. Neither
the timer nor the game binary changed.

On Windows and Android, hold a direction in Training and watch the floor
tiles scroll. Compare the countdown against elapsed time. Check that the
image stays upright through pause and resume. No special options required.
