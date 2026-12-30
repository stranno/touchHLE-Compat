# Tony Hawk's Pro Skater 2 (iOS 1.02)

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
