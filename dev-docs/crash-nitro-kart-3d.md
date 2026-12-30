# Crash Bandicoot Nitro Kart 3D

Version 1.0 · `com.vgmobile.cnk2` · `iFuse.app` · ARMv6

## Why the game crashed after the intro

The Windows report from build `a9a2efe7` recorded a successful native
start of `cbnkintroconv.mp4` (17.88 seconds), followed by
`Native movie finished: reason=0`. That is normal completion. The next
message was a fatal Objective-C dispatch failure. The same address
(`0x30025150`) first identified the movie controller and later an
NSAutoreleasePool receiving the selector `stop`.

The Linux backend reproduced this with the one-second simulated finish.
The crash therefore does not require the native decoder or a particular
movie duration. The app's symbols and selector references explain the
sequence in this build.

1. `-[iMediaPlayer myMovieFinishedCallback:]` at `0x4c400` clears the
   status, removes the notification observer and releases the controller.
   The game leaves the old pointer in `theMovie`.
2. When notification delivery returns, the emulator releases the queue's
   retain. The controller can now be freed and its memory reused.
3. `-[iMediaPlayer stopMovie]` at `0x4c460` sends `stop` to that saved
   pointer. The Linux failure has return address `0x4c47b`, immediately
   after the message send. The pool in the error message is the new
   occupant of the freed address. Other allocations could land there.

## Compatibility behavior

The existing app profile now includes `--legacy-movie-late-stop`.
Completion tears down native playback as before. The emulator transfers
the active playback reference to a single finished controller before
delivering the notification. A matching late stop releases this reference
once, without stopping another movie or sending another notification.
Starting the next movie also clears the old reference. If neither happens,
one controller and its URL can remain alive for the rest of the session.

Scrabble and EA Sudoku use `--legacy-movie-stop-notify` to deliver a
completion when the app explicitly stops an active movie. Crash already
received completion before asking for a stop. Its profile leaves the EA
option off. The video, timing, controls and IPA are unchanged.

## Verification

* Linux x86-64, GLES1-on-GL2, simulated completion. On first launch
  select Spanish. With the profile enabled, the game reached **Carrera
  rápida**, showed the driving tutorial, accepted pause and **Omitir
  tutorial**, and started a race with opponents. The lap timer and
  position changed. A subsequent launch offered to resume the game.
* On the same build, adding `--no-legacy-movie-late-stop` reproduced the
  invalid stop at `0x4c47b`, this time at object address `0x3008a5b0`.
  Restoring the default profile reached the menu and grid again.
* Both new tests passed. They check one-time release of the matching
  controller and separate app options for Crash, Scrabble and Sudoku.
  The ARM integration app passed 111/111. The Rust suite passed 66/67
  with the existing duplicate `__Block_object_dispose` export failure.
* In [build 323b09c8](https://github.com/stranno/touchHLE-Compat/actions/runs/52761799428)
  the tester confirmed normal playback on Windows. Android played audio
  over a black screen. Skip opened the menu.

## Android video workaround

The intro has a 480 × 320 MPEG-4 Visual Simple Profile track (`mp4v`,
25 fps) and stereo AAC-LC audio at 44.1 kHz. The symptom isolates the
problem to video decoding or presentation. It does not establish which
part of the device's MediaPlayer or TextureView path failed.

[Android build df64543d](https://github.com/stranno/touchHLE-Compat/actions/runs/52791674543)
uses JCodec 0.2.5 to decode this one clip on a worker thread. An
ImageView presents the frames on the UI thread, using MediaPlayer's
audio clock. MediaPlayer still controls pause, resume, Skip and normal
completion through the existing overlay. The worker decodes reference
pictures even when late frames are dropped from display. Closing the
overlay stops the worker and invalidates pending frame callbacks.

The code checks the length and SHA-256 digest of the local MP4 before
selecting this decoder. Repacked games with identical video bytes match.
Other encodes, rotated copies and all unrelated movies keep native playback.
The APK includes the JCodec license. No movie files are bundled or changed.

### Checks and remaining verification

* The standalone Java decoder produced 447 frames with timestamps from
  0 through 17,840 ms at 40 ms intervals. Comparing RGB output against
  FFmpeg across all frames gave a mean absolute difference of 0.73 per
  channel on a 0–255 scale. A different file of identical size was excluded.
* To repeat the optional JVM check, compile
  `android/app/src/main/java/org/touchhle/android/LegacyMp4v.java` and
  `tests/android/LegacyMp4vCheck.java` with JCodec 0.2.5 on the classpath.
  Run `org.touchhle.android.LegacyMp4vCheck` with the original local
  `cbnkintroconv.mp4` path as the only argument.
* A local simulation with a mock UI and clock checked pause, resume and
  shutdown. Actual Android rendering, performance and sync still need a
  phone test. Decline any resume prompt, let the intro run to the menu,
  then test Skip on a second launch. Logcat tag `touchHLE` should report
  `Using software MPEG-4 Visual video with MediaPlayer audio` for this clip.
  Full races and progression were not assessed.
