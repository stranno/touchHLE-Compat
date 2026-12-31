# touchHLE-Compat

An unofficial research fork of [touchHLE](https://github.com/touchHLE/touchHLE), a high-level emulator for early 32-bit iOS applications. The `ios2-compat` branch focuses on early App Store games. The project also preserves the SnowCraft baseline and the separate Paper Titans investigation.

This is not an official touchHLE release, a native port of any game, or a replacement for the upstream project. The games themselves are not distributed here.

## Project status

| Investigation | Status |
| --- | --- |
| [Bejeweled 2 v1.0](dev-docs/bejeweled-2.md) | Two levels completed on Android after fixing the startup crash. Windows retains its existing rendering path. |
| [Texas Hold’em 1.0](dev-docs/texas-holdem.md) | Played and resumed a Garage hand in Single Player on Linux. Tested portrait and landscape at launch. Multiplayer unverified. |
| [Bomberman Touch 1.0](dev-docs/bomberman-touch.md) | Reached Jungle Area, tested movement and bombs, and reloaded a save after restarting. See the linked investigation for both crashes and test coverage. |
| SnowCraft | Gameplay, graphics, audio and input tested on Windows and Android during the investigation. The `snowcraft` branch freezes the v0.1.9 compatibility baseline with tracing disabled by default. |
| Paper Titans | Experimental startup work on `legacy-compat-diag`. ARMv7/iOS 6 initialization progressed to the application delegate, but the game is not playable. Significant framework and OpenGL ES 2.0 support is still missing. |
| Ahead-of-time translation | A separate [touchHLE-AOT](https://github.com/stranno/touchHLE-AOT) experiment with synthetic benchmarks; not included in this stable branch. |

The later ARC, exception-context and data-symbol experiments for Paper Titans are kept on the diagnostic branch rather than merged into the SnowCraft release. No broader iOS 6 compatibility is claimed.

## Releases

The intended build targets for the stable branch are Windows x64 and Android ARM64. Download builds from [Releases](https://github.com/stranno/touchHLE-Compat/releases). Only use app bundles or IPA files you have legally obtained; no game executable, graphics, audio or other game assets are bundled.

On Windows, extract the complete ZIP and launch `touchHLE.exe`. Load your own app using the app picker, or pass its path on the command line. On Android, install the APK and use its app picker to select your own app. The stable profile activates the necessary compatibility options automatically for SnowCraft; detailed tracing and summary profiling are off by default.

For general emulator usage and build prerequisites, see [upstream touchHLE](https://github.com/touchHLE/touchHLE), [touchhle.org](https://touchhle.org/), [OPTIONS_HELP.txt](OPTIONS_HELP.txt) and [dev-docs/building.md](dev-docs/building.md).

## Compatibility work

- Extended Audio File Services: unsigned PCM8 to signed PCM16 conversion, GSM610/WAV49 decoding, frame counts, independent source/client formats and correct partial reads.
- Legacy OpenAL audio: optional non-spatial playback to avoid inaudible effects.
- Foundation: partial number and currency formatting, sort descriptors and stable array sorting with correct temporary ownership.
- UIKit and Core Animation: legacy fullscreen/NIB layout, transparent text fields, touch passthrough for disabled fields, layer shadow properties, animation completion callbacks and C block lifetime helpers. Shadow properties are stored; shadows are not rendered by the new implementation.
- Presentation: monotonic run-loop timing, prompt EAGL presentation, coalesced composition, preserved FPS limiting and reusable layer textures.
- Android GPU path: shared renderbuffer snapshots where supported, EGL fence synchronization, and readback fallback.
- Runtime: bounded Objective-C method lookup cache with invalidation on class mutations; indexed EAGL context lookup. Diagnostics remain opt-in for investigation.
- Build infrastructure: Windows x64 and Android ARM64 workflow, persistent Android signing, automated regression checks and optional Telegram build notifications.

## Credits and licensing

touchHLE © 2023–2026 touchHLE project contributors. This fork builds on their work, including [Dynarmic](https://github.com/merryhime/dynarmic), SDL, OpenAL Soft and the other upstream dependencies. Some compatibility work adapts code from [HyperHLE-Reborn](https://github.com/KlugKlugTG/HyperHLE-Reborn); original source notices and third-party licenses remain in place.

Following upstream touchHLE's licensing, the emulator source is licensed under the [Mozilla Public License 2.0](LICENSE); distributed emulator binaries are under the [GNU General Public License, version 3 or later](LICENSE.binary). Bundled libraries and fonts have their own licensing terms; see their directories and the emulator's Copyright info screen (or `--copyright`). The GSM decoder retains its own copyright notice. Corresponding source, including submodule references and build instructions, is available from the release tag in this repository.

SnowCraft and Paper Titans are the works of their respective rights holders. This project is not affiliated with or endorsed by those rights holders, Apple, or the upstream touchHLE project.
