# Chopper 1.0 and 1.2

Both builds use `com.majicjungle.chopper`. Reproduced on the Quick options
baseline (2892133b). The supplied Windows log covers 1.0. Local tests used
separate data directories under Linux with SDL, Mesa software rendering
and a null audio driver.

## Why choosing a difficulty closed the game

Choosing Normal loads `corporatePickupEasy.chop` before the mission briefing.
The first failure happened at the end of reading this level. The game
explicitly sends `finishDecoding` to NSKeyedUnarchiver. touchHLE had already
read the property list and decoded the requested objects synchronously,
but it lacked this selector. Both builds stopped there.

Finishing now dispatches optional will-finish and did-finish callbacks.
The delegate is non-retained and can change between calls. Decoded objects
and byte buffers keep their existing lifetime until decoder destruction.

The next stop was a missing Foundation import, NSCopyObject. The runtime
now creates an independently owned instance of the same class and copies
the guest instance bytes. This is a shallow copy. Pointer fields still
refer to the original targets and the caller handles ownership adjustments.
Only instances with trivial host state are supported. Copying native host
resources byte for byte would be unsafe. Custom allocation zones are ignored.

## Saving and restoring

Pause > Save Game > Save exposed two further failures in both builds.

* NSKeyedArchiver lacked initForWritingWithMutableData:. The game supplies
  a mutable buffer and expects to find the binary archive there after
  finishEncoding. The archiver now holds that destination until deallocation,
  writes once at completion and supports keyed Boolean and float values.
* The slot list uses NSDateFormatter date and time styles. A missing
  setDateStyle: stopped the game after it wrote the index but before the
  slot payload appeared. The formatter now supports a basic English style
  fallback including short dates and times. Full locale and time zone
  support remains incomplete.

Check both Documents/saveGames (the index) and Documents/saveGameSlot0
(the first manual slot). An index entry alone does not demonstrate a
successful save. A clean exit during play also produced Documents/latestGameState
and both builds resumed into the paused mission on the next launch.
Back up the sandbox before swapping versions. Cross-version save compatibility
has not been established.

## Version differences and checks

| Build | Bundle metadata | Mission data | Additional local checks |
| --- | --- | --- | --- |
| 1.0 | No minimum OS or initial orientation declared | 60 .chop files | Harder loaded corporatePickupHard |
| 1.2 | Minimum iOS 2.1, LandscapeRight | 80 .chop files | Pacifist loaded corporatePickupPacifist without attack buttons. Load Game includes an Auto row. |

Each difficulty has 20 files. The extra 20 in 1.2 are Pacifist variants.
Normal, Hard and Harder correspond to Easy, Medium and Hard in filenames.

1. In both builds, start a Normal game, tap through Corporate Pickup and
   check that tilting using the right mouse button moves the helicopter.
2. Pause, save to slot 1 and check Save Complete and the timestamp.
3. Exit and restart. Check automatic restoration, then end the game,
   use Load Saved, load slot 1 and resume flight.

All three checks passed locally. The ARM regression test
`test_finishDecoding_and_NSCopyObject` covers mutable archive round trips,
callback order, object identity, shallow fields and separate ownership.
The local harness used Clang -Wno-error=implicit-function-declaration for
unrelated GUI test declarations. All 124 ARM checks passed. The Rust suite
passed 96 tests with one existing duplicate export failure
(`__Block_object_dispose`). These local checks did not cover physical
controls, audible sound or mission progression.

## Restarting after leaving the main menu

On 8b23de7e, quit from the main menu without starting a mission and launch
again. Both 1.0 and 1.2 produced the same 360-byte Documents/latestGameState
as the Windows 1.2 report. Both failed on the next launch with an NSString
receiving timeEnum. The earlier paused-flight test missed this path because
it always saved a real LevelState.

The archive is valid. Both currentLevelState and highScoreUserName reference
UID 0, the reserved "$null" entry in the keyed archive object table.
NSKeyedUnarchiver previously materialized that entry as an NSString.
Sending timeEnum to nil should return zero. Sending it to a string triggers
an unrecognized selector. Decode the sentinel as nil and preserve literal
"$null" strings stored at other UIDs. No save migration or deletion is needed.

Retested with separate copies of the reported sandbox on Linux. Both builds
opened the menu, exited, reopened it and started Corporate Pickup on Normal.
Existing in-flight archives also resumed in both builds. The ARM regression
test test_keyed_archive_nil_and_literal_null failed before the fix and passed
afterwards, alongside the 124 existing checks.

## Mission 1 crash while scrolling on Hard

The Android 1.2 log from 029b830c identifies corporatePickupMedium (Hard).
The return address 0x11654 is in -[LevelView drawBuildings:levelState:scroll:],
immediately after the message send at 0x11650. R2 and R3 hold the two
NSRange fields for removeObjectsInRange: (location 4, length 1). The game
is trimming a mutable array by one entry as the visible buildings change.
The selector was missing from Foundation. Earlier short flights on Normal
did not exercise this path.

NSMutableArray now checks the entire range before mutation and calls
removeObjectAtIndex: in descending order. This preserves survivor order
and lets the array implementation release each removed reference. Invalid
ranges still use a host assertion, not a guest NSRangeException.

* Reproduce on 1.0 or 1.2 with New Game > Hard. Start Corporate Pickup,
  climb and fly right past the first buildings. Both builds reproduced
  the missing selector on Linux with simulated tilt.
* With the fix, both builds flew past the buildings and back toward
  the helipad. This checks scrolling in both directions.
* After the fix (8f413c5c), the Android tester completed four missions on
  Hard and reported responsive flight controls. The scrolling crash did
  not recur during that run. Later missions remain unverified.
* The ARM test test_NSMutableArray_removeObjectsInRange reproduced the
  missing selector before the fix. It checks the reported tail removal,
  duplicate references, survivor order, ownership, empty and full ranges.
  All 126 ARM checks passed after the change. The Rust suite still reports
  the pre-existing duplicate __Block_object_dispose export (96 passed).
