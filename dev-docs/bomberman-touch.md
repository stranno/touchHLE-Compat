# Bomberman Touch: The Legend of Mystic Bomb

**Version 1.0** · `jp.co.hudson.BombermanTouch` · ARMv6 · `ios2-compat`

The game now reaches Jungle Area and can load a saved slot after a restart.
Two separate calls stopped execution. The first occurred during file access,
the second while preparing text for the introduction. Both fixes live in the
emulator. The game needs no special launch options or changes to its files.

## 1. Why the game disappeared after the launch image

The launch image comes from touchHLE. It can appear before the game draws
anything. The [original Windows build](https://github.com/stranno/touchHLE-Compat/actions/runs/52389483661)
at `cd2ef916` produced several plausible leads.

| Log entry | What it established |
| --- | --- |
| Native OpenGL ES 1.1 initialization failed | The next attempt succeeded through GLES1-on-GL2. CPU execution began, so the graphics fallback worked. |
| Unhandled `_UIWindowLevelNormal` and `_UIWindowLevelAlert` | UIKit was missing two exported values. The loader continued. |
| `NSFileManager` only returns a subset of attributes | A warning about limited metadata support. Execution continued into a different file API. |
| `NSFileHandle` does not respond to selector `synchronizeFile` | The fatal error. The game had a file handle and asked it to perform an operation the emulator did not implement. |

### File synchronization

A write can return while the operating system still holds data in memory.
`synchronizeFile` asks the system to commit pending changes while keeping the
file open. An empty implementation could let startup continue without making
that request. Closing the file would break subsequent reads or writes.

[Commit 42ad58d9](https://github.com/stranno/touchHLE-Compat/commit/42ad58d9)
routes the [Foundation method](../src/frameworks/foundation/ns_file_handle.rs)
through the existing [POSIX fsync implementation](../src/libc/posix_io.rs).
Both use the same open file descriptor and preserve its position. This also
inherits the existing platform-specific error handling. A reported failure
still triggers a panic pending support for Objective-C file exceptions.

The original log did not identify the file involved. Later tests found a
256-byte `Documents/bomberman.dat` in the game's sandbox. That observation
alone cannot identify the handle in the original crash.

### Window levels

The same commit addresses a separate compatibility gap. The executable
references both `windowLevel` and `setWindowLevel:`. A game can raise a
window above another, for example to show a dialog. Drawing the dialog on top
while sending touches to the window underneath would give inconsistent results.

[UIWindow](../src/frameworks/uikit/ui_view/ui_window.rs) now exports normal
(0), status bar (1000) and alert (2000) levels as 32-bit floating-point
values. Composition, direct EAGL presentation and touch handling share one
back-to-front order. Touch handling checks the front first. Reassigning the
same level preserves order, and changing a level leaves the key window alone.

The original log proved the constants were missing. We did not isolate a
crash caused by them. The file and window changes were tested together.

## 2. Why it then stopped during the introduction

With the first commit, the Linux run logged EAGL frames near 30 FPS before
stopping at a new error. That was the first clear evidence that the game
had reached its own rendering loop.

```text
Call to unimplemented function _CGContextSelectFont
R1: 0x0001d288    R2: 0x41700000    R3: 0x00000001
```

The ARM arguments identified the request. The address in R1 pointed to the
string `Helvetica-Bold` in this build. R2 represents the floating-point
value 15.0. The game was selecting a 15-point font before drawing its text.
The executable also imported two related calls missing from Core Graphics.
An import shows that a call is possible. Only font selection was observed
as a fatal error in this run.

[Commit 1b465fb4](https://github.com/stranno/touchHLE-Compat/commit/1b465fb4)
implements three [Quartz operations](../src/frameworks/core_graphics/cg_context.rs).

| Operation | How touchHLE handles it |
| --- | --- |
| `CGContextSelectFont` | Reuse [UIKit's font mapping](../src/frameworks/uikit/ui_font.rs). Helvetica-Bold maps to the bundled bold sans-serif face. Keep the selected font and size on the drawing context. |
| `CGContextSetCharacterSpacing` | Add the requested spacing to the distance between successive glyphs before applying the text transform. Save and restore spacing with the graphics state. |
| `CGContextFlush` | Bitmap drawing already writes directly into the pixel buffer, so there is no queued drawing to submit. This differs from synchronizing a file, where the OS can still have pending writes. |

The font is a substitute. Its metrics can differ from Apple's. Legacy
byte-string encodings remain unimplemented. Explicit glyph IDs do not
require that conversion.

## 3. Reproduction and regression checks

The local test used Linux, Mesa llvmpipe and GLES1-on-GL2 with null audio
output. A comparable invocation from the touchHLE directory is

```sh
./target/debug/touchHLE /path/to/game.ipa --gles1=gles1_on_gl2 --print-fps --no-error-popup
```

Use a separate test sandbox to preserve existing saves. Repeat the following
checks with default options on each target platform.

1. Wait for the story text and title menu. Check for legible text and correct
   orientation. The launch image alone is insufficient.
2. Tap **Play**, select an empty slot and confirm **Play** and **Yes**.
   Advance the story and tutorial dialogs until the Jungle Area timer runs.
3. Move the character and place a bomb. The local run reached Game Over,
   returned to the main menu and exited through **Exit**.
4. Restart with the same sandbox. The first slot now displayed a date and
   play time. Loading it returned directly to Jungle Area. This verifies
   slot persistence and loading at the first stage. Later stages are untested.
5. Check music, sound effects, input timing and performance on the target
   device. For a regression, record the game version, commit, host and first
   fatal error. Enable `--compat-trace` if the ordinary log is inconclusive.

## Evidence and limits

- [First build](https://github.com/stranno/touchHLE-Compat/actions/runs/52609429165)
  and [second build](https://github.com/stranno/touchHLE-Compat/actions/runs/52612440859)
  both passed on Windows x64 and Android ARM64. Use the second for gameplay.
- The maintainer reported no issues in follow-up playtesting. The report
  did not specify device models or separate results for each platform.
  Local testing could not verify audible output or hardware performance.
- `cargo test --locked --lib` passed 59 of 60 tests, including
  `window_order_tracks_levels_without_changing_key_window`. The remaining
  test, `no_duplicate_functions`, reported duplicate exports of
  `__Block_object_dispose` in [libc](../src/libc/blocks.rs) and
  [Objective-C](../src/objc.rs). Both exports were present at `cd2ef916`.
