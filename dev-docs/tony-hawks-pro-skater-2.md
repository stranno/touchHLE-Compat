# Tony Hawk's Pro Skater 2 (iOS 1.02 and 1.2.1)

Bundle ID `com.activision.thps2`. [Windows and Android test build](https://github.com/stranno/touchHLE-Compat/actions/runs/52823444743) at `b9bf2630`.

## Saving a career on Windows

Open Options > Saved Data > Save Data and choose an empty slot. The Windows
log shows two different operations. The game first tries to create a file
in the read-only guest root. It receives an error and retries in Documents.
That second call used to panic inside the host file open helper with Windows
error 123. A representative guest filename is
`THPS2 CAREER- Tony 12-30-26 19:13:40 $0.SAV`. The two colons in the time
are valid on iOS. Windows reserves colons for special path syntax including
alternate data streams. Spaces and the dollar sign can stay as they are.

The writable sandbox now stores this component as
`~thle~THPS2 CAREER- Tony 12-30-26 19%3A13%3A40 $0.SAV` on all hosts.
Using the same spelling allows copying a new save between hosts. Names
beginning with the reserved marker also get encoded. Within encoded names,
literal percent signs become `%25` before colons become `%3A`.

The guest directory keeps the original name. On remount the sandbox decodes
only canonical marked names, checking that encoding them again reproduces
the on-disk spelling. It never decodes arbitrary path separators. Existing
unmarked names (including old Unix saves with colons) and app bundle names
are left alone. Avoid importing two representations of the same guest name
into one directory. A pre-existing literal host name matching the reserved
encoding is indistinguishable from an encoded name. The scheme targets
colons and does not cover every Windows naming restriction.

Host errors creating files and directories now propagate through the
filesystem error path so the guest can handle failure. No game-specific
save parser or changes to movie playback are involved.

## Test career and Marseille

A separate instrumented session called the game's Career_ClearGameWithEveryone
and Career_UnlockCheat routines and filled the gap checklist as the game's
completion cheat does. The game reported 16 unlocked cheats and a complete
gap list. Its own Save Data menu wrote the 7,936-byte file. All 19 career
records showed $900,000 earned and $500,000 available. The instrumentation
and test save are excluded from the emulator source and builds.

With touchHLE closed, back up Documents and extract the single .SAV into
`touchHLE_sandbox/com.activision.thps2/Documents/` without renaming it.
Use Career Mode > Load Career and select the Tony entry with $900,000.
Choose Tony and advance two parks from The Hangar to Marseille, France.
After accepting the completion rewards, the game saved again. The final
.SAV alone loaded in a fresh sandbox. All ten parks appeared in the selector,
including Chopper Drop and Skate Heaven. The eight regular parks showed
100% goals and Tony had three gold medals. Individual bonus items and
videos have not all been checked.

## Checks

- Both sandbox name tests passed, including enumeration, read, overwrite,
  rename and deletion across mounts. The ARM TestApp passed 115/115.
  The host library suite passed 68/69 with the existing duplicate
  `__Block_object_dispose` export reported by `no_duplicate_functions`.
- After restarting with an ordinary Linux debug build (software Mesa,
  GLES 1 on GL 2), the game listed the original time, loaded the career,
  opened Marseille and reached first-heat scores and standings. No obvious
  broken geometry was visible in the sampled views. No rendering change
  was made for this report.
- On Windows and Android, check a fresh slot after restarting, then load
  the test career and inspect the skater and park in Marseille. If there
  is corruption, record the GPU, renderer, game version and camera angle.
  For a crash, include the log and whether it occurred on entry or mid-run.

## Optional rumble restoration

[Windows and Android test build](https://github.com/stranno/touchHLE-Compat/actions/runs/52830329491)
at `c024ded5`. The unmodified iOS port does not issue iPhone vibration
requests. This enhancement is off by default. To enable it, add the following
line to `touchHLE_options.txt`. If an entry already exists for the game,
append the flag to that line instead. Only the first matching entry is read.

```text
com.activision.thps2: --thps2-rumble
```

Remove the flag to return to stock behavior. The global `--no-vibration`
switch also suppresses the enhancement. Ordinary system vibration, including
Space Monkey's 400 ms pulse, keeps its existing defaults.

### How it works

The engine still generates controller effects. Calls from jump, terrain,
rail, bail and collision code can reach Pad_ActuatorOn, which forwards
the pad, duration, motor and power to PCINPUT_ActuatorOn. Both PCINPUT
actuator routines immediately return in this port.

Before CPU startup, check the bundle ID, version, both ARM symbol addresses,
their placement in __text and both return instructions. If any check fails,
leave the executable alone. Otherwise bind the one-word On stub in guest
memory to a host function via touchHLE's existing SVC return mechanism.
The IPA and career saves are never patched. A stripped or different build
may be rejected even if its marketing version matches.

Pad_Update sends Off for both motors on both pads every frame when it sees
no console hardware. Passing these through would cut pulses short. Instead,
leave Off untouched and issue self-terminating pulses for player one.
Timing is an approximation at 60 ticks per second, capped at 500 ms. A new
request replaces the previous effect. Motor 0 drives the high-frequency
motor at full strength. Motor 1 maps 8-bit power to the low-frequency motor.
Android uses a single vibrator with amplitude control where available,
otherwise the platform default. Very short pulses may feel weak on some
devices. The original controller waveforms have not been measured.

### Verification

In The Hangar, tap Ollie. The first pulse should log a duration of 33 ms,
motor 1 and power 255. Look for "controller pulse requested" on Windows
or "Android pulse requested" on Android. A successful request alone cannot
confirm that the hardware moved. Check a jump and a fall on a real device.

- On Windows 11, the tester confirmed physical rumble with an Xbox
  Series X controller. The game version and tuning values were unspecified.
- A Linux test build with a temporary SDL virtual controller recorded
  nine low-frequency pulses at 65535, each followed by a return to zero.
  The virtual device is excluded from distributed builds.
- With no controller, the regular build reported the unavailable device
  on the first jump and gameplay continued.
- Both new tests passed, including disabled defaults, invalid requests,
  motor mapping and the duration limit. ARM TestApp passed 115/115.
  Host tests passed 70/71 with the same duplicate export noted above.
- With both flags set (`--thps2-rumble --no-vibration`), repeated jumps
  in The Hangar produced zero virtual controller rumble callbacks.

## Version 1.2.1 and rumble tuning

[Windows and Android test build](https://github.com/stranno/touchHLE-Compat/actions/runs/52834426260)
at `91d9b0c7`. The two tested packages report CFBundleVersion 1.02 and
1.2.1. Both use com.activision.thps2 and target iPhone OS 2.2.1 or later.

### Focused comparison

- The five ARM functions CBruce::Vibrate, Pad_ActuatorOn/Off and
  PCINPUT_ActuatorOn/Off are byte-identical across the two executables.
  The two PCINPUT stubs still return immediately. Neither executable
  imports AudioServicesPlaySystemSound. The opt-in enhancement now accepts
  1.2.1 with the same symbol, address and instruction checks.
- Comparing the PKR2 directory and payloads by path found all 2,113
  original entries unchanged. The eight additions are four sizes of the
  Neversoft logo (data/logos/D_NEVE01 through D_NEVE04) and four button
  labels (data/lti/BTNFNT1 through BTNFNT4, GRIND, GRAB, OLLIE, FLIP).
  The earlier executable already references the four logo filenames.
- MainWindow.nib reorders the delegate, window and glView connections
  with the same endpoints. The executables differ, including code in
  the trick selection menus. This comparison does not establish a list
  of gameplay fixes. Package signing and repackaging differences are
  excluded from the gameplay analysis.

### Adjusting the feel

On Android, we recommend starting with 3× duration and 1.5× intensity.
In a comparison with the default multipliers on one phone, the tester
preferred this setting and particularly liked the feedback during grinds.
Other combinations were not tested on that device.

Use a single entry in `touchHLE_options.txt` and keep any other options
for the game on the same line.

```text
com.activision.thps2: --thps2-rumble --thps2-rumble-scale=3 --thps2-rumble-intensity=1.5
```

Both multipliers accept 0.1 through 4.0, default to 1.0 and require
`--thps2-rumble`. Scale multiplies duration before rounding to milliseconds,
with a 500 ms maximum. Intensity multiplies the output strength after
motor selection, with a maximum of 255. A full-power Ollie can only
be made longer. On Android without amplitude control, only the timing
change is felt. The global vibration switch continues to take priority.

On Linux, the 1.02 career loaded in 1.2.1 and The Hangar was playable.
For a two-tick Ollie, the first pulse log showed 100 ms and output 255
on 1.02 with scale 3 and intensity 1.5. On 1.2.1 it showed 100 ms and
output 128 with scale 3 and intensity 0.5. These runs verified the
requested values without a physical controller. The ARM suite passed
115/115. Host tests passed 71/72 with the existing duplicate export.
