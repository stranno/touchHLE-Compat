# Experimental 2x frame generation

[Windows x64 and Android ARM64 test build](https://github.com/stranno/touchHLE-Compat/actions/runs/53071729833)
at `19de0cab`. This branch is separate from `ios2-compat`. No ROM or IPA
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

## Original prototype checks (34d76268)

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

## Motion refinement (19de0cab)

A single 16×16 tile can straddle a scrolling road and a fixed button.
Keep the coarse search, then let each 8×8 quadrant choose between the
parent displacement, zero, camera motion and the two adjacent tile
vectors on its sides. Stop early for a good match. Averaging the vectors
would move both surfaces at an intermediate speed.

Preserve a pixel with identical RGBA in the two sources if the aligned
samples disagree in luminance or the pixel lies on a horizontal brightness
transition. This protects narrow stationary details. On a flat background,
an object can still cross between the two source positions. A translucent
control over moving scenery may change color every frame and evade this
check. The algorithm has no depth or object IDs. It can still split a
sprite or mistake a repeating pattern for a stationary edge.

The motion grid uses 4,800 bytes at 320×480. Skip unchanged stationary
row segments and avoid clamping each sample of an interior patch.
Scheduling, input handling, resolution limits and profiles are unchanged.

### Reconstruction check

Capture consecutive distinct 320×480 frames with FG off. For each
overlapping triple, synthesize the middle image from its two neighbors
and compare it with the withheld frame. This doubles the typical motion
distance and assumes roughly uniform timing. The samples cover Training
in de Blob 1.0.8 (30 frames) and qualifying in Pole Position Remix 1.0.0
(150 frames). Game images are excluded from the repository.

| Game | Predictions | Mean absolute RGB error (0–255) | Large errors | Static errors |
| --- | ---: | ---: | ---: | ---: |
| de Blob | 28 | 8.060 → 7.843 | 287,351 → 276,744 | 36,436 → 10,768 |
| Pole Position | 148 | 3.624 → 3.439 | 737,598 → 685,734 | 33,644 → 215 |

Values run from the original prototype to the refined build. Counts
accumulate pixel occurrences over all predictions. Large errors exceed
32 levels of mean absolute RGB difference. Static errors exceed 8 levels
at positions with identical RGB in all three real images. These positions
include scenery. Neither count measures perceived artifacts directly.

Time both luminance conversions and interpolation on **adjacent** pairs
with optimized Rust on Linux. Take the median of five run medians,
alternating builds on the same host. de Blob rose from 1.832 to 2.365 ms
per pair and Pole Position fell from 1.928 to 1.717 ms. The latter can
benefit from unchanged spans. These measurements exclude GPU transfers,
display and guest execution. Compare device logs separately.

Repeating the six-second Linux sampling check above yielded 174 changes
in de Blob (30.2 ms median interval) and 314 in Pole Position (17.5 ms).
Both counts are lower than the first FG run, despite similar median
intervals. These are individual runs under variable load. Check frame
pacing on Windows and Android before drawing conclusions about throughput.

The ARM CLI suite passed 118/118. The Rust suite passed 79 tests with
the same duplicate export check filtered out. A new regression test
requires both a fixed one-pixel marker and the correct camera displacement
beside it. Physical device validation of this revision is pending.
