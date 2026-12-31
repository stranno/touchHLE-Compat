# Ms. PAC-MAN (Namco, 2008)

[Windows x64 and Android ARM64 test build](https://github.com/stranno/touchHLE-Compat/actions/runs/53053921083)
at `c9075ebb`. Both supplied packages use `mspacman` and the executable
`MsPacMan`. Use separate sandboxes for clean comparisons because the
versions share an app identifier.

## Why the smaller package looks like a demo

| Measurement in bytes | 1.0 | 1.0.2 |
| --- | ---: | ---: |
| Supplied IPA | 12,132,230 | 1,555,617 |
| Total uncompressed entries | 12,138,990 | 12,233,505 |
| Same ZIP settings for both (DEFLATE level 6) | 1,559,183 | 1,552,847 |
| Executable | 4,758,720 | 4,833,328 |
| tex.fcat | 4,497,408 | 4,562,944 |

Both ZIP integrity checks passed. In the 1.0 archive, only iTunesArtwork
uses DEFLATE. In 1.0.2, 43 of 58 entries use it. Over 94% of each
executable consists of zero bytes, which compress particularly well.
For the comparison, Python zipfile rewrote all entries in memory with
the same compression settings. No repacked games are distributed.

The only changed Info.plist field is CFBundleVersion. Both packages
contain 11 localizations. The two changed Spanish strings wrap the
D-pad label onto two lines and change "1 CONTINUACIONES" to
"1 CONTINUACIONE". The latter still appears to be a typo.
ImagePackInfo.pl adds 12 left/right arrow image identifiers. The newer
build gives the selector arrow a larger circular button. With Spanish
selected, the D-pad label uses two lines and the button grows taller. The evidence supports a
revision of the same game. Full progression has not been compared.

## What happened to the sounds?

1.0 contains 20 WAV files. Its executable references 19 WAV names and
uses Audio Queue Services. The extra file, coin.wav, has no matching
filename string in that executable. 1.0.2 uses OpenAL and a single
1,290,272-byte mspacman_sounds.dat. The first 7,232 bytes hold 64 slots
of 113 bytes each, with 19 named entries. Read each little-endian length
at offset 90 in its slot and advance through the PCM payload in order.
The final offset equals the file length. Comparing those slices with the
corresponding WAV data chunks gives 18 exact matches. Only fruit.wav
differs, with the same 8,450-byte sample payload length. The three
coffeebreak cues and start.wav all match.

Temporary tracing covered AudioQueueStart, alSourcePlay and system sound
creation/playback. Neither version requested playback on the title screen,
main menu, game setup or control selection in the tested flow. After the
final Start Game tap, 1.0 started audio queues and 1.0.2 issued OpenAL
play calls. No menu sound was added. These observations concern guest
requests. The Linux tests used a null audio device.

## Why 1.0 crashed

The Windows log and a Linux reproduction both stopped at the
`!left_justified` assertion in the narrow string conversion in
[printf.rs](../src/libc/stdio/printf.rs). The guest prints an audio
description using `%2d ch, %6.0f Hz, '%-4.4s' (0x%08X)`. The four-byte
format identifier is `lpcm`. The minus sign left-aligns it, the first
4 sets the minimum width and the precision limits the read to four bytes.
The emulator rejected this valid combination while formatting diagnostics.
After the fix the game prints mono, 11025 Hz, 16-bit signed little-endian
PCM and continues to the menu.

The shared formatter now stops at the byte limit or NUL, whichever comes
first, then pads the field on the appropriate side. Calling strlen first
would read beyond a fixed-size field lacking a terminator. This change
needs no bundle override and leaves wide string conversions alone.

## Verification

- Linux, Mesa llvmpipe, GLES1-on-GL2, separate clean sandboxes. Both builds
  reached the first maze via Play Game, Easy, stage 1 and D-pad controls.
  Scores advanced in both. The temporary audio traces were removed.
- With the production build and --preferred-languages=es, both versions
  also reached the maze in swipe mode. An upward swipe changed direction
  and both scores advanced to 70.
- The ARM [test_vsnprintf](../tests/TestApp_source/cli_tests.m) regression
  covers an unterminated four-byte array, truncation, both padding
  directions and zero precision. All 115 guest tests passed. Local Clang
  19 needed -Wno-error=implicit-function-declaration for unrelated GUI
  tests with missing SDK declarations. No compiler flags were committed.
- Host library tests passed 72/73. The known duplicate export of
  __Block_object_dispose still fails no_duplicate_functions.
- On Android, the tester reported normal game audio and confirmed all
  three control schemes (D-pad, swipe and accelerometer). The report did
  not distinguish between the two game versions. Later stages and a
  Windows gameplay retest remain unverified.
