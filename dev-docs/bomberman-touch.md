# Bomberman Touch: The Legend of Mystic Bomb

Version 1.0, `jp.co.hudson.BombermanTouch`, ARMv6. The Windows log from
`cd2ef916` ends at an unrecognized `-[NSFileHandle synchronizeFile]` during
startup. The launch image is drawn by the emulator and does not demonstrate
that the game rendered a frame.

## Implementation

- Route file synchronization through the same guest descriptor and `fsync`
  implementation used by POSIX callers. This preserves the file position
  and lets the guest keep using the handle. File errors follow the existing
  NSFileHandle panic convention until Objective-C exceptions are supported.
- The loader also reported unresolved `UIWindowLevelNormal` and
  `UIWindowLevelAlert`. The app references both window level accessors.
  Export the 32-bit CGFloat constants and keep the window list ordered
  back to front for composition, direct EAGL presentation and touch routing.
  Changing a level does not transfer key window status.

## Regression checks

Run on Windows and Android with default options. Record the build and device.

1. Launch with a fresh sandbox. Check that the game draws its own first
   screen, reaches the title menu and responds to a tap.
2. Start a game, check audio and movement, and trigger a save. Exit and
   relaunch with the same sandbox. Verify that progress is retained.
3. If an overlay appears, check that only its controls receive touches
   and that the underlying game responds again after dismissal.
4. If startup fails, capture the first error and the preceding messages
   with `--compat-trace`. Keep the original save files for comparison.
