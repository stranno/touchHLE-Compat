# Experimental 2x frame generation

[Windows x64 and Android ARM64 test build](https://github.com/stranno/touchHLE-Compat/actions/runs/53068760129)
at `34d76268`. This branch is separate from `ios2-compat`. No ROM or IPA
changes are needed. Use a separate Windows directory. Android installs as
**touchHLE FG Experimental** (`org.touchhle.android.experimentalfg`) with
its own files, settings and saves. Import the IPA there separately.

## Quick test

The experimental default profiles enable FG and counters for de Blob and
Pole Position Remix. Start at native internal resolution. Compare a long
pan in Training and a straight in qualifying. Look at floor tiles, the
player silhouette, the car, road edges and stationary overlays. Check
steering response as well as smoothness. Pause, resume and change scenes.

To disable either profile, add its line to touchHLE_options.txt or append
the option to the existing entry for that identifier. Restart the game.

```text
com.universomo.blob: --frame-generation=off
com.namconetworks.PPRemix: --frame-generation=off
```

Other games default to off. To opt in, use `--frame-generation=2 --print-fps`
on the command line or in the game's entry. Search the log for
`touchHLE FG:`. The reported source and generated counts are distinct
compositor inputs and candidate midpoints per second. They cannot establish
the number of unique frames actually displayed. The cost includes readback
and CPU processing, excluding output upload, swap and guest rendering.

## How it works

The emulator already draws the Core Animation layer tree into an RGBA
texture before scaling, rotation and the virtual cursor. Opting in routes
fullscreen GLES through that compositor too. This can add a second GPU
readback, especially on mobile. The internal GLES 1.1 interface has no
programmable shaders. This prototype uses CPU block matching without
new runtime dependencies. It bypasses synthesis outside 64–1024 pixels
per axis or above 262,144 pixels total. Composition can still cost time
in those cases.

* Compare the freshly rendered image with the last real input. Repeated
  images provide presentation slots. Never feed an interpolated image
  into the next motion estimate.
* For input gaps of 25–110 ms, estimate camera motion on sparse luminance
  samples. Refine five candidates and use denser scoring to distinguish
  repeating backgrounds. A 32-pixel tile pattern in de Blob could turn a
  displacement of -15 pixels into an apparent +17.
* Match 16 by 16 tiles around the midpoint. Favor coherent camera motion
  and stationary details. Reject likely cuts, and use one endpoint when
  aligned samples disagree strongly. Hard tile boundaries, thin objects,
  transparent HUDs, particles and newly revealed areas remain difficult.
* Show the midpoint when the new source arrives, then show that real
  source on a subsequent compositor refresh near half the estimated
  period. There is no extra sleep or guest timer adjustment. A newer
  input can preempt this schedule. The completed real image typically
  arrives about one refresh later at 30 fps and two at 16.7 fps on a
  60 Hz compositor. This is a scheduling estimate, not measured input
  latency. GPU stalls and the display can add further delay.

The 2x setting is an upper target. It relies on spare refreshes and will
not turn a 60 Hz source into 120 Hz. Fast motion can produce duplicates,
tears within sprites or ghosting. A game with little time left for
composition can lose performance. Native movie surfaces are outside this
path. Disable the option if controls feel worse or the source rate drops.

## Local checks

Linux x86-64, Mesa llvmpipe, Xvfb, GLES1-on-GL2, native 320 by 480
internal resolution, optimized Rust emulator crate. Sample a region of
the actual output window repeatedly for six seconds, excluding the clock
and pointer. Count changes from the preceding sample. These short runs
can miss frames or count artifacts. They do not measure display scanout,
motion quality or touch-to-photon latency.

| Game and input | FG off | FG 2x | Median interval off / on |
| --- | ---: | ---: | ---: |
| Pole Position Remix 1.0.0, resume the same qualifying save | 176 | 334 | 33.7 / 17.1 ms |
| de Blob 1.0.8, alternate horizontal directions in Training each second | 98 | 186 | 62.3 / 30.5 ms |

During a steady reporting interval in Pole Position, the guest presented
about 30 fps. The FG log recorded 30 source changes and 29 midpoints
per second. In de Blob one interval gave 16.9 and 15.9 respectively.
The host can become the bottleneck. A separate loaded run with several
other emulator processes competing for CPU captured only 162 changes in
six seconds of Pole Position with FG. Avoid running two copies side by
side for performance comparisons.

Inspect the translucent controls and the edges of moving sprites. The
multi-candidate search resolved a specific reversed pan in de Blob, but
discontinuities remain near overlays. Physical Windows and Android tests
are pending.

The ARM CLI suite passed 118/118. The Rust suite passed 78 tests with
the known duplicate export check filtered out. Four motion tests cover
panning, odd dimensions, periodic textures, repeated images, fast input,
long gaps and scene cuts.
