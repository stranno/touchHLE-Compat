# Quick options

Open the app picker without an IPA argument and tap **Quick options**.
The blue strip shows the active profile. It starts at **All games**.
Tap **Change** to select a game and build. Use Previous and Next for longer
lists. Copies with the same bundle identifier and CFBundleVersion share
one profile. Selecting a profile edits preferences without launching it.

Tap a category, then a setting. Choosing a preset saves it immediately.
For custom values, use **Enter value**, then **Save**, **Apply** or the
keyboard Return key. Back cancels an unfinished edit. Saved values are
green. The home screen counts overrides for this profile. Use **Use
inherited value** to remove one override. **Reset** asks for confirmation
before clearing the current category or, on the home screen, this profile.
Other profiles, saves and both text configuration files stay intact.

## Moonlight Mahjong

1. Change from All games to Moonlight 2.0.1 or 1.3.
2. Open Network. Leave Network access off and set Moonlight LAN to Discover
   on each device. Discovery and gameplay use a trusted private network.
   To direct discovery to the host, use Enter value for a private IPv4
   address on the joining device.
3. Keep the automatic alias or give each player a distinct short name.
   Choose Done, launch the matching build and check both scoreboards.

Network access grants general networking. Enabling it in All games
affects every app unless overridden. Moonlight can also use general
network access for discovery. To disable both routes for this game,
set both Network access and Moonlight LAN to Off.

## Override order

From lowest to highest priority, the launcher applies built-in defaults,
touchHLE_default_options.txt, touchHLE_options.txt, global Quick options,
the exact game profile and explicit command-line arguments. The picker
shows file defaults for the selected game before command-line overrides.
The global view uses built-in defaults. Direct IPA launches also load
saved preferences.

Settings are stored in touchHLE_quick_options.plist in the user data
directory. Each save writes a temporary file before replacing the old
one. Invalid values are ignored at launch. An unreadable profile file
disables editing to avoid overwriting it. Close touchHLE before moving
the file for backup or recovery.

## Coverage

* Display covers resolution, orientation, fullscreen, FPS limit, experimental
  frame generation, forced composition and isolated fullscreen.
* Controls covers automatic orientation, stick tilt, deadzone, ranges and
  offsets. Android always uses fullscreen. Tilt settings affect simulated
  sensors and do not recalibrate a physical accelerometer.
* Sound & vibration covers system vibration, THPS2 rumble, duration and
  intensity, Trism menu sounds and legacy 2D audio. The THPS2 multipliers
  require rumble to be enabled. Try duration 3 and intensity 1.5.
* Movies covers native playback, rotation, filename filtering and the
  late-stop and stop-notification workarounds.
* Diagnostics covers FPS logging, compatibility tracing, error popups,
  ignoring GL errors and direct memory access.
* Compatibility covers legacy layout, bundle paths, frame pacing, GPU
  composition, the Objective-C cache and empty PNG handling.

Game-specific fixes can be necessary for startup. Prefer an individual
profile when testing changes. Options such as debugger addresses, symbol
dumps and arbitrary controller mappings remain available through text
configuration or the command line.

## Verification

With Linux software rendering, saved LAN discovery and a manual alias
for Moonlight 2.0.1, relaunched the picker and saw discovery enabled
only there. The launch log showed general access off and LAN on. Checked
the inherited 1.3 orientation, a separate Pole Position frame generation
override, invalid input rejection, a custom multiplier, a category reset
and saving via Return. Rust tests check every preset, invalid input and
profile isolation after a disk round trip. Physical Android keyboard and
Windows device tests are pending.

## Input demos on experimental-input-replay

Tap **Demos** on the home page and select a game if the global profile
is active. The selection applies to one game version only and stays
active across launches. Use **Off** to stop automatic recording or
playback, or **Use inherited value** to restore the text configuration.

* Record time and Record frames create a new Demo-<timestamp>.jsonl
  in the user data directory on each launch. Release your fingers before
  quitting. Check available storage when recording long sessions.
* Play script and Loop script scan that directory for .jsonl files
  matching the bundle identifier and version. On Android this is the
  directory containing touchHLE_options.txt. Copy trusted scripts there
  before choosing them. Select a filename, choose Done and launch the game.
* The picker checks the header. Playback validates the full script at
  launch. Missing files and mismatched headers fall back to live input.
  A matching script can still depend on the exact starting save.
* Frame timing disables frame generation for the demo session without
  changing the saved display preference. Explicit --record or --replay
  arguments bypass the demo selection. See [Input replay](input-replay.md).

With both Moonlight and Pole Position examples installed, choosing
Pole Position 1.0.0 showed only its two matching files. Selecting
Pole-Position-Start.jsonl and launching from the icon loaded 17 events.
