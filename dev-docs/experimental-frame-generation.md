# Experimental 2x frame generation

## Using FG on ios2-compat

Revision 4 is **off by default for every game**, including de Blob and
Pole Position Remix. The regular Android app still uses
`org.touchhle.android.compatdiag`. It keeps its own saves and options
when updated with the same signing key. The separate FG test app and
its files stay independent. The test branch remains available.

Add the desired line to `touchHLE_options.txt` and restart the game.
If the bundle ID already has a line, edit that line. Only the first
matching entry is read. Keep other options on the same line.

```text
com.universomo.blob: --frame-generation=2
com.namconetworks.PPRemix: --frame-generation=2
```

Remove the flag or use `--frame-generation=off` to restore ordinary
presentation. The same flags work on the command line. The 2 is the
maximum multiplier. FG 4 refers to the algorithm revision. Start with
native resolution and 15–30 fps content. Verify compatibility with FG
off first. Interpolation can introduce distortion and delay even if
the game logic runs at its original speed.

## Reading the counters

Append `--print-fps` to log the normal counters. These rates describe
different stages and must not be added together to estimate scanout.

* EAGLContext FPS counts guest presentation calls for a context.
* Core Animation compositor FPS counts compositor swaps after drawing.
  Earlier builds counted requests before the timing check and could
  report 140 fps even when many requests returned immediately.
  Fullscreen direct presentation can bypass this counter altogether.
* With FG on, `touchHLE FG:` reports changed inputs, synthesized midpoints
  and milliseconds per pass every three seconds. Time includes readback
  and CPU processing and excludes the final upload, output probe and swap.
* Use `--print-distinct-fps` for short diagnostics with FG on or off.
  This includes `--print-fps`. The output counter compares consecutive
  RGB images in the final viewport before swap, including a virtual
  cursor. It ignores alpha, establishes a baseline on resize and can
  report zero on a static screen. The extra GPU readback and two RGBA
  buffers can reduce performance. Sampling skips empty viewports and
  those above 8,847,360 pixels. Both diagnostics default to off.

For example, 30 guest presentations per second can produce roughly
60 output changes with 2x FG. A 75 Hz display may repeat frames. None
of these counters measures physical scanout or touch-to-photon latency.

## Testing

Compare a long pan in Training and a straight in qualifying. Look at
floor tiles, building edges, player silhouettes, road markings and
stationary controls. Reverse direction, pause and resume. Check steering
response as well as smoothness. Historical measurements below used
the separate experimental builds with both test profiles enabled.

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

## Overlap and confidence (b653166d)

The previous build felt responsive on Windows and Android. The tester
reported persistent distortion around buildings in de Blob and lane
markings and curbs in Pole Position. Static pixel accuracy missed these
moving features. Keep the feature experimental and preserve the original
presentation as the default outside the two test profiles.

Store all refined 8×8 vectors before warping (19,200 extra bytes at
320×480). In a coherent pan, try a short local search on uncertain
moving patches so foreground and background can scroll at different
speeds. At a seam, compare the neighboring prediction within two pixels
of the boundary. Switch when it reduces the luminance mismatch by more
than eight levels. Preserve the camera prediction during a confident
pan. This softens abrupt transitions without blurring the entire frame.

If aligned samples still disagree by more than 32 levels without a
coherent pan, use the unwarped current pixel, subject to border handling.
This can reduce local smoothness. The first attempt used this fallback
even during pans and increased large errors on city edges. Keep the
aligned endpoint in that case. No extra frame is buffered. The search
has no information about perspective, depth or hidden surfaces.

### Moving detail and seam checks

Repeat the withheld-frame check above against 19de0cab. Add 99 native
frames from de Blob 1.0.8, Free Splash, Government block 16, alternating
vertical input for six seconds near the buildings (97 predictions).
Use the same inputs for both builds. These clips informed tuning and
are not an independent validation set.

| Scene | Large errors, full frame | Spurious edges at 8-pixel boundaries | Static errors |
| --- | ---: | ---: | ---: |
| de Blob Training | 276,744 → 272,637 | 17,340 → 15,572 | 10,768 → 10,812 |
| de Blob city | 754,183 → 717,083 | 46,286 → 38,331 | 11,177 → 11,588 |
| Pole Position | 685,734 → 663,728 | 27,149 → 12,810 | 215 → 217 |

Count horizontal and vertical adjacent pixel pairs spanning a tile
boundary where mean absolute RGB contrast is at most 8 in the reference
and above 32 in the prediction. This catches false discontinuities and
misplaced edges. It misses errors inside a tile and temporal flicker.
Static errors increased slightly in all three clips.

| Reference mask | Pixel samples | Large errors before → after |
| --- | ---: | ---: |
| City high-contrast edges | 425,171 | 136,793 → 136,723 |
| Red road details | 289,229 | 166,452 → 163,911 |
| Bright road details | 382,517 | 188,055 → 184,416 |

Masks approximate moving features. In the 320×480 bottom-up city
capture, sample x=15–304 and y=110–354, excluding x=118–201 combined
with y=194–283. Require a red-channel change above 30 to the right or
above. For the upright 480×320 race, sample rows 136–279 excluding
columns 184–294 from row 205 down. Select red pixels with R > 115 and
R − G > 50, then bright pixels with R and G > 145 among the rest.
The latter includes both stripes and curbs. The improvement on building
edges is negligible despite fewer grid discontinuities.

Using the same adjacent-pair CPU timing method after compilation finished,
the five-run medians in milliseconds were 2.195 → 2.396 (Training),
2.392 → 2.551 (city) and 1.682 → 1.782 (race). Device readback and
presentation costs remain unmeasured for this revision. The ARM suite
passed 118/118. The Rust suite passed 80 tests with the existing duplicate
export check filtered out. A new synthetic test checks a 12-pixel
foreground displacement over an 8-pixel pan.

A GPU implementation could keep images on the device and parallelize
the search. Porting the same predictions would retain the same ambiguity
at occlusions. The internal GLES 1.1 interface would need a programmable
path and fallback with validation on both desktop and mobile drivers.

Repeating the six-second Linux smoke tests yielded 189 image changes
in Training (30.0 ms median interval) and 328 in qualifying (18.3 ms).
These single-run counts are consistent with the earlier FG samples.
They do not measure input latency. Windows and Android feedback on this
revision is pending.

## Temporal coherence only (0b4cc58d)

After the third revision the tester reported substantially fewer artifacts
in de Blob, an especially noticeable improvement in Pole Position and no
perceptible change in latency. Keep that build as the comparison point.
This experiment changes only CPU motion selection. Profiles, timing,
resolution, the 2x target and presentation order stay the same.

* Keep one previous camera displacement. During a coherent pan, check
  this additional candidate against the current pair on both six-pixel
  and five-pixel sampling grids. It must win or tie on both. A periodic
  pattern can make two directions indistinguishable. In that case the
  previous direction can help, but can also conceal a genuine reversal
  until distinct visual evidence appears.
* Keep one independent estimate per 8×8 patch at the same screen location
  (19,200 bytes at 320×480). Skip local history when entering or leaving a
  pan, reversing it or changing its displacement by more than five pixels
  in Manhattan distance. Reject local vectors that point against the new
  estimate. Skip good matches and recheck ambiguous ones against both real
  inputs. Allow up to 20 extra levels of total absolute luminance error
  across 25 samples, with a strict total below 400. Store the estimate
  before the local tie-break so that a local choice cannot reinforce itself.
* Repeated refreshes do not advance history. Clear it on a rejected cut,
  missed timing window, overlapping presentation, size change, unsupported
  dimensions or failed capture. No generated image enters motion search.
  No additional source frame or wait is required.

### Comparison with b653166d

Use the same native captures and held-out predictions as above. For
triples at stride two, keep separate odd and even histories so the hidden
frame cannot leak into its own prediction. For each channel and screen
position, compare the signed prediction error with its previous value
in the same stream. Sum absolute changes, skipping the first prediction
per stream. Lower variation can indicate steadier reconstruction, but
a consistently wrong prediction can also be steady.

| Clip | Change in summed error variation | Large errors | Spurious grid edges | CPU ms per adjacent pair |
| --- | ---: | ---: | ---: | ---: |
| Training | −0.03% | 272,637 → 272,574 | 15,572 → 15,561 | 2.269 → 2.266 |
| Race | −0.47% | 663,728 → 663,359 | 12,810 → 12,903 | 1.705 → 1.722 |
| City | −0.12% | 717,083 → 716,673 | 38,331 → 38,271 | 2.426 → 2.445 |

The same Linux timing method used five alternating runs. Tiny timing
differences may be noise. An additional 94 withheld predictions near
the city entrance showed 211,470 → 211,521 large errors. Results are
mixed, including more spurious grid edges in the race.

Compare both generated outputs directly at normal source spacing.
The share of pixels differing by more than 32 levels of mean absolute
RGB difference averaged 0.008% in Training, 0.056% in the race and
0.040% in the city. One city midpoint accounted for 3,166 of the 6,012
changed samples there. This measures how often the output differs,
not whether a change looks better.

All nine FG tests passed, including a 32-pixel periodic texture with
two valid directions, a clear reversal on the first changed pair,
repeated refreshes, a timing gap and a cut. The ARM suite passed
118/118 and the Rust suite passed 83 tests with the existing duplicate
export check filtered out.

Single six-second Linux smoke tests recorded 183 image changes in Training
(30.9 ms median interval) and 334 in qualifying (17.9 ms). These runs
cannot establish a latency difference. Compare against b653166d with the
same resolution and settings. Watch the building edges as the direction
reverses and the lane markings on a straight. Check for a brief pull in
the previous direction. Windows and Android feedback is pending.

## ios2-compat integration checks

The integrated implementation in aa20b667 uses the unchanged revision 4
interpolator. The 118 ARM checks and 85 Rust tests passed with the known
duplicate export test filtered out. Linux software GL tests used the
same Pole Position Remix 1.0.0 qualifying save with the output probe.

* With the default FG setting, a paused menu recorded zero output changes
  while the compositor continued swapping at about 60 Hz. Driving gave
  about 30 guest presentations and 30 output changes per second.
* With `--frame-generation=2`, driving produced approximately 54–60 output
  changes per second in sampled intervals. A three-second FG report gave
  29.8 input changes and 28.8 midpoints per second. These rates are
  host-dependent. The counters use independent reporting intervals.
