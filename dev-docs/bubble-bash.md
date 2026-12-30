# Bubble Bash 1.0 (Gameloft, 2008)

Bundle ID `com.gameloft.BubbleBash`. The two reports concern separate
subsystems. The Windows log from 46267b8a records a missing pthread import.
The Android screenshots show rectangular sprite backgrounds, streaks and
missing transparency on Adreno. The log describes an AMD Windows driver,
so it cannot establish which GL state changed on Android.

## Crab Fever

Select Game Mode → Crab Fever and skip the optional tutorial. The game
creates a thread, then calls `pthread_setcancelstate(1, NULL)` at 0x306d8
and `pthread_setcanceltype(0, NULL)` at 0x306e0. Both calls affect the
calling thread. The first call used to stop in the dynamic linker. The
second was a logging stub.

Each pthread now starts with cancellation enabled and deferred. The two
setters separately track state and type using the Darwin values in the
test SDK. They return the previous value when requested and reject invalid
values with EINVAL. This game does not import pthread_cancel. Delivering
cancellation requests and unwinding cleanup handlers remain outside this
implementation.

## Android fullscreen presentation

Ordinary direct presentation draws a textured rectangle in the guest
context. This temporarily changes blend, texture and client array state,
then restores it. Reports that Force Composition avoids the artifacts
suggested isolating this step. The precise Adreno failure is unconfirmed.

The profile enables `--isolated-fullscreen`. On native Android GLES, the
first eligible EAGL context must pass the existing renderbuffer sharing
probe. For an opaque fullscreen layer on the main thread, the internal
context copies the shared renderbuffer to a reusable GPU texture and
draws that texture directly to the display. The copy uses the existing
fences or glFinish fallback. This avoids changing guest drawing state,
reading the image back to the CPU or traversing the entire layer tree.
The ordinary fullscreen path remains available if sharing or copying
fails. Other apps retain their existing defaults.

## Validation and device checks

The tester confirmed that Crab Fever works on both Windows and Android
with [build c532441a](https://github.com/stranno/touchHLE-Compat/actions/runs/52812371046).
On the tested Android device, corruption had affected every screen and
was most severe during gameplay. With the new profile, both menus and
gameplay rendered correctly without enabling Force Composition.

## Test coverage
- ARM TestApp passed 115/115, including parent/worker isolation, invalid
  inputs, optional output and both setters. Rust library tests passed
  66/67 with the pre-existing duplicate __Block_object_dispose export.
- Linux Mesa GLES1-on-GL2, regular direct presentation, Spanish. Entered
  Modo cangrejo, scored 110, paused and resumed. A temporary Linux build
  also exercised the shared GPU path on Mesa with two GL contexts and
  glFinish, reached Crab Fever and scored 290. The test override is
  excluded from the shipped code. The device report confirms the visual
  result. It does not identify which EGL synchronization path ran.
- Local tests used dummy audio and logged SoundEngine warnings during
  music changes. Full progression and other modes were not tested exhaustively.

## If graphics regress

Check the Android log for "Presenting fullscreen frames in the shared GPU
context". Compare the same scene under the default profile and with
`--no-isolated-fullscreen`. Use `--force-composition` separately as a
reference. A saved session may open in the pause menu.
