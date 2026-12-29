# Texas Hold’em (Apple, 2008)

**HoldEm 1.0** · `com.apple.Holdem` · ARMv6 · `ios2-compat`

Single Player reached the Garage table in both orientations on Linux. A
saved hand resumed after a process restart. The game used its original
files. The app profile enables live rotation. Multiplayer remains
unverified.

## 1. The Windows startup failure

The [reported build](https://github.com/stranno/touchHLE-Compat/actions/runs/52612440859)
displayed the launch image. touchHLE can show that image before the game
presents a frame. The native OpenGL ES attempt failed, but the next
GLES1-on-GL2 attempt succeeded. The OpenAL warning also allowed execution
to continue. The first fatal error was in Core Foundation.

```text
src/frameworks/core_foundation/cf_dictionary.rs:38:5
assertion 'left == right' failed
  left: 5
 right: 0
```

A dictionary stores associations between keys and values. HoldEm asked for
an empty mutable dictionary with room for an estimated five entries.
touchHLE accepted only zero. The SDK's CFDictionary.h describes capacity as
an optional hint. Zero means no estimate. Negative values are undefined.

[3f1df4ee](https://github.com/stranno/touchHLE-Compat/commit/3f1df4ee)
lets the [backing map](../src/frameworks/core_foundation/cf_dictionary.rs)
grow as needed. This avoids reserving arbitrary amounts of host memory based
on a guest estimate. A small ARMv6 program reproduced the exact assertion
on the previous build. The patched build accepted six keys with a hint of
five and reported a count of six.

Two related changes cover other legal uses of dictionaries.

- Key and value callbacks control how the dictionary compares or manages
  its contents. Either table can be omitted independently. Previously,
  one combination asserted and the reverse combination ignored callbacks.
- The loader reported an unresolved `_kCFNull`. The new export points to
  the same singleton as `[NSNull null]`. This lets a collection distinguish
  an explicit null marker from the absence of an object.

Only the capacity assertion was established as the first crash.

## 2. Why opening a sound file failed after loading a font

The next Linux run reached the game's graphics code and then stopped in
[fopen](../src/libc/stdio.rs). The stream table already contained the
address just allocated for a new file. Temporary instrumentation traced
the following sequence. Addresses are specific to this run.

| Operation | Observation |
| --- | --- |
| Open and close `en.lproj/holdem.txt` | Stream at `0x30013f50` removed normally |
| Query `ferror` after close | A lazy lookup recreated the stream as standard input |
| Open and close `Fonts/Roman.blob` | The same sequence occurred at `0x30013a90` |
| Open `Audio/game_won.wav` | The allocator reused `0x30013a90`. The stale entry triggered the assertion |

The C standard leaves use of a stream after close undefined. The old
implementation read the descriptor from released guest memory. A zero
there happened to mean standard input. The lock check then registered a
stream that no longer existed. The next open exposed the inconsistency
before audio decoding could begin.

[6f279a24](https://github.com/stranno/touchHLE-Compat/commit/6f279a24)
registers standard streams when their symbols are created and uses the
same registration path for regular and temporary files. A late `ferror`
on an unregistered pointer returns zero without reading guest memory.
Duplicate registration still triggers an assertion. This compatibility
choice does not implement full error tracking for open streams.

A separate ARMv6 reproducer opened a file, closed it and issued the late
query repeatedly. The baseline stopped at the same duplicate-stream
assertion. The patched emulator completed 32 cycles. Keep this deliberately
invalid C sequence out of tests intended to run on real devices.

## 3. Other imports and regression coverage

[d7bc5e9f](https://github.com/stranno/touchHLE-Compat/commit/d7bc5e9f)
implements the imported BSD functions [bcopy and bcmp](../src/libc/string.rs).
The former takes its source first and supports overlapping ranges through
`memmove`. The latter returns zero for equal bytes through `memcmp`.
Neither was independently observed to cause a crash.

The [guest test suite](../tests/TestApp_source/cli_tests.m) passed 111/111
checks, including growth beyond the estimate, the null marker, independent
callbacks and overlapping copies in both directions. The local integration
run used the common 3.0 SDK, Clang 19 with implicit declaration errors
downgraded for existing GUI tests, and a local symlink for Cargo's changed
test output path. No SDK files or build products are included.

The Rust library suite passed 59/60 checks. The existing duplicate export
of `__Block_object_dispose` in libc and Objective-C still fails
`no_duplicate_functions`. See the [Windows and Android workflow](https://github.com/stranno/touchHLE-Compat/actions/runs/52618524646)
for target builds.

## 4. Gameplay and persistence checks

Local environment: Linux x86-64, Mesa llvmpipe, GLES1-on-GL2, mouse input,
null audio output. Start with a separate sandbox to protect existing saves.

1. Launch in portrait. Wait for the main menu. On first run, reads of
   `Documents/data` and `Documents/game` can fail because no save exists yet.
2. Select **Single Player → Garage → Play**. Verify the animated dealer,
   opponents, chips and cards. Dragging the cards toward the table folded
   the hand. The next deal showed an ace of clubs and a nine of clubs.
3. Close the emulator window normally during play. The game wrote
   `Documents/data` (79 bytes) and `Documents/game` (1,171 bytes) in this run.
   Forced termination may skip the game's shutdown handler.
4. Restart and select **Single Player → Continue Game? → Yes**. The same
   two cards returned. Tap the chips and confirm the call. The game
   displayed **Call $20**. Close normally again.
5. Launch with `--landscape-left` and resume. The overhead table showed
   the same cards, a $20 call and $980 remaining.
6. In **Settings**, check **Game Music**. It was initially off and could
   be enabled. Check music and effects on an audible target. Also verify
   the two-corner pause gesture on a multitouch device.

The Multiplayer menu opened with Play disabled in the test environment.
The loader still reports missing CFStream properties and networking APIs.
No peer session was attempted. Later venues and a full tournament remain
untested.

## 5. Switching cameras during a hand

The Android tester could play hands and pause by touching two corners.
The character animations looked consistent with the game. A comparison
of the audio with an iPod touch is pending. Before the fix, rotating the phone did not
switch cameras, even though tilt steering worked in Cro-Mag Rally.

Steering consumes a stream of acceleration samples. HoldEm subscribes to
`UIDeviceOrientationDidChangeNotification` instead. Previously touchHLE
could notify the game at launch or after a rotation requested by the app.
A physical turn alone never updated the emulated orientation.

The HoldEm profile now enables `--auto-orientation`. While the app requests
orientation notifications, UIKit samples gravity every 50 ms independently
of the UIAccelerometer delegate. A consistent direction for 250 ms rotates
the emulated device before UIKit posts the notification. HoldEm itself
chooses the camera. Flat, diagonal, upside-down and high-acceleration
readings cancel a pending change. Other profiles retain their defaults.

The tester confirmed that rotating a physical Android phone during a hand
switched the camera to the overhead table with the
[ARM64 build of `f4b6d2df`](https://github.com/stranno/touchHLE-Compat/actions/runs/52626474054).
The landscape screenshot showed upright Spanish betting labels, euro
amounts and the player’s four of clubs and jack of diamonds.

### Reproducing the live switch

* On Linux without a sensor, add `--x-tilt-range=180 --y-tilt-range=180`.
  Hold the right mouse button near the middle of the left edge for about
  half a second, then release. Repeat at the opposite edge to return.
  Test the other direction starting at the right edge in portrait.
  Both round trips showed the overhead table in landscape and the dealer
  in portrait. The ace and nine of clubs remained in hand throughout.
* On an Android phone with a portrait natural orientation, use the updated
  default options file. Hold the phone upright during a hand, turn it 90°
  each way, returning to portrait between turns. Verify the camera,
  upright text and touch targets.
  Check the log for `--auto-orientation` and `Device tilt:` transitions
  to distinguish profile loading, tilt detection and display issues.
* For a fixed overhead view use `--no-auto-orientation --landscape-left`.

Both new tilt tests passed. The ARM integration suite passed 111/111.
The library suite passed 61/62 with the same duplicate export as in §3.
