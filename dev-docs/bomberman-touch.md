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

## Quartz text during the intro

After the file and window changes, a Linux run reached the game's EAGL
render loop and stopped at `CGContextSelectFont` with Helvetica-Bold at
15 points. Resolve named fonts through UIKit's replacement table and
retain the selected face in the graphics context. Character spacing
belongs to the graphics state and affects glyph advances before the text
transform. Bitmap contexts draw synchronously, so `CGContextFlush` has
no pending work. Legacy byte-string text encodings remain unimplemented.

With these changes, the ARMv6 game displayed the story text, title menu
and save-slot selector on Linux using GLES1-on-GL2 and Mesa llvmpipe.
The test used a null audio output. Check audio separately on real hosts.
