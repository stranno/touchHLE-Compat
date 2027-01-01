# Experimental input replay

The experimental-input-replay branch records input reaching UIKit. Scripts
are plain UTF-8 JSON Lines files. You can write one by hand, change a turn
or remove idle time without playing the full sequence again.

## Quick start

Use a separate Windows extraction with its own sandbox. Run from the
directory containing touchHLE.exe. These PowerShell examples assume the
script and a copy of the IPA are in D:\. Use your actual IPA filename.

```powershell
.\touchHLE.exe "D:\Pole Position.ipa" --frame-generation=off --replay=D:\Pole-Position-Start.jsonl
.\touchHLE.exe "D:\Pole Position.ipa" --record=D:\Drive01.jsonl --demo-frames --frame-generation=off
.\touchHLE.exe "D:\Pole Position.ipa" --replay=D:\Drive01.jsonl --frame-generation=off
```

Record to a new filename. Release all fingers before closing the app.
The recorder writes each event immediately. Closing normally adds a final
wait when UIKit receives the quit event. A truncated recording with a
missing up event must be repaired before replay.

On Android copy the script to the touchHLE user data directory alongside
touchHLE_options.txt. For the diagnostic package and a connected device:

```powershell
adb push "D:\Pole-Position-Start.jsonl" /sdcard/Android/data/org.touchhle.android.compatdiag/files/
```

Add the flags to the existing per-game entry or create one if absent.
Remove the replay flags afterwards. Use paths without spaces in options files.

```text
com.namconetworks.PPRemix: --frame-generation=off --replay=Pole-Position-Start.jsonl
```

For recording replace --replay=... with --record=Drive01.jsonl. Retrieve it with:

```powershell
adb pull /sdcard/Android/data/org.touchhle.android.compatdiag/files/Drive01.jsonl "D:\Drive01.jsonl"
```

Replay blocks live touches while the script runs. System events, quit,
debugger and keyboard input remain live. After the last step, touch and
tilt control return automatically. To interrupt early, close the app.
Use trusted scripts only. Touches can change saves or confirm dialogs.
Keep the same game build, initial save, language, orientation, presentation
path and speed settings. Back up saves before testing. No automatic save
restore, RNG seeding, game-state checkpoints or network synchronization
are provided.

## Examples

* [Pole Position start](demos/Pole-Position-Start.jsonl) targets 1.0.0,
  fresh profile, default tilt steering. It selects Play, Single, Default,
  Namco and Normal, accepts the driving tip and hands over near the start
  lights. An existing Resume Game prompt changes the sequence.
* [Pole Position steering](demos/Pole-Position.jsonl) adds two short tilt
  changes. This is a steering test. The car can hit the verge.
* [Moonlight Options](demos/Moonlight-Options.jsonl) is an actual recording
  on a fresh Moonlight Mahjong 2.0.1 profile. It dismisses the two welcome
  pages after about 23 seconds and opens Options. A saved game may skip
  those pages. Tile positions vary.
* [Moonlight loop](demos/Moonlight-Loop.jsonl) targets an **existing**
  2.0.1 save with the welcome pages already dismissed. Use --replay-loop.
  It opens Options, returns to the board and repeats every ten seconds.
  Two captures show the expected screens on the first pass.

## Format

The first line specifies the format version, bundle identifier, exact
CFBundleVersion and clock. Each following line is [time, action]. Use
absolute, nondecreasing integer times. Equal timestamps preserve file order.
For example, this is a drag followed by a capture request:

```jsonl
{"v":1,"app":"com.example.game","version":"1.0","clock":"ms"}
[1000,{"down":[[0,100,200]]}]
[1100,{"move":[[0,140,200]]}]
[1200,{"up":[[0,180,200]]}]
[1500,"shot"]
[2000,"wait"]
```

* **ms** uses elapsed monotonic time since the first UIKit event pump.
  A slow frame can group multiple overdue events. Use for static menus.
* **frame** counts completed viewport draws after that pump starts.
  Record with --demo-frames. Replay reads the header. Disable frame
  generation for this clock. Frame progress can stop on static screens.
  A presentation can repeat the same image or cover multiple simulation
  updates. This is not a deterministic CPU clock.
* **down**, **move**, **up** carry one or more [finger, x, y] triples in
  unrotated guest coordinates (normally 320 by 480 on an early iPhone).
  The origin is at the top left. Use the same nonnegative integer finger
  ID until release. Group simultaneous touches in one array. Mouse,
  virtual cursor and controller-to-touch mappings are recorded after
  conversion. Raw button states and typed text are omitted.
* **tilt** takes [x, y, z] in device axes in g. UIAccelerometer samples the
  last value at the game's own rate. The default is [0, 0, -1]. Add a
  final wait to hold a tilt. Automatic orientation still uses real device
  state, so disable it when testing scripted steering.
* **shot** saves the next rendered viewport as a numbered 32-bit BMP next
  to the script. Existing files are skipped. Requests before one draw
  coalesce. Readback and disk I/O can affect timing. This does not capture
  native movie overlays, sound or a video stream.
* **wait** keeps playback active until that timestamp.
* **--replay-loop** repeats a positive-duration script, resetting only
  the input clock and tilt. Use a sequence that returns to its starting
  screen. Captures run only on the first pass.

## Validation

Linux with software GL, separate app sandboxes and default presentation
settings. Replaying a recorded Moonlight launch opened the same Options
screen. The saved-profile loop opened Options three times and produced
only the two first-pass images. Two independent Pole Position runs reached qualifying but diverged
after steering. Wider menu spacing helped when loads differed. The start
variant produced three captures and returned control at the lights.
Windows and Android device playback still need confirmation.
