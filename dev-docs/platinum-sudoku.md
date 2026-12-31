# Platinum Sudoku

Gameloft, ARMv6, `com.gameloft.PlatinumSudoku`, versions 1.4.1 and 1.5.7.
[Windows and Android test build](https://github.com/stranno/touchHLE-Compat/actions/runs/52949749779)
at `d45ccf90`.

## Why the first launch could fail

With a fresh sandbox, 1.4.1 repeatedly crashed immediately after
`movie finished callback`. The user independently reproduced this with
1.4.1 and reached gameplay with 1.5.7. On Linux, simulated completion
reproduced the fault without decoding the movie. An existing save also
changed the outcome in one 1.4.1 run.

The bad receiver in the original trace was an NSString at `0x3001ec40`.
The movie controller was a distinct object at `0x3001fe30`. Addresses can
vary. Temporary Objective-C lifetime tracing showed the following sequence.

1. The game asks the main bundle for `pathForResource:@"Splash.mp4" ofType:nil`.
   The returned string is scheduled for release when the autorelease pool drains.
2. Creating the file URL retains that immutable path. The game also sends
   its own release to the borrowed path. The guest return addresses for
   this release were `0x22d7` in 1.4.1 and `0x2424` in 1.5.7.
3. Draining the pool now frees the string while the URL still needs it.
4. Disposing of the controller releases the URL. Its destructor sends
   release to the stale path address. In the failing run it had no valid
   class. In a successful 1.5.7 run the address had already been reused
   by a static string that tolerated the message.

## Scope of the fix

The two-argument NSBundle lookup supplies one extra retain for this exact
request in the two verified versions. The game's explicit release consumes
it. In both fixed traces the controller, URL and path were destroyed in
that order. Other bundles, versions and resources use normal ownership.

Crash Nitro Kart 3D needs its controller for a later stop call. Sudoku did
not issue such a stop in the trace. Using `--legacy-movie-late-stop` only
deferred the invalid release by holding the controller. Leave that option
off for Sudoku. No movie timing, decoder or global Objective-C changes
are needed.

## Version notes and regression checks

The supplied builds share the same Splash.mp4, grids.bar, rubic.bar,
51 WAV files and 18 M4A files. Version 1.5.7 changes the graphics archives,
template.dat and promotional data. The impact on handwriting recognition
has not been measured.

- For each version use a separate empty sandbox. Back up existing saves
  first since both versions share the bundle ID. Select Yes for sound,
  let the intro finish, choose Quick game and decline the tutorial.
- Both builds reached the playable board on Linux from empty sandboxes
  with simulated movie completion, no trace instrumentation and no late-stop flag.
- On Windows and Android also check skipping the native movie. Look for
  the intro path message once per lookup and no crash on return to the menu.
- ARM TestApp passed 115/115. Host tests passed 71/72 with the pre-existing
  duplicate function export failure in no_duplicate_functions.
