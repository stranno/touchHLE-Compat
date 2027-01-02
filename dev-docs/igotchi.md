# iGotchi 1.0 through 1.3

The four supplied builds use the same bundle identifier, `com.smackfumaster`.
The supplied Windows log covers 1.3. Reproduction started at 98c3a601.
All changes are in the emulator. No modified guest code or data is required.

## What changed in the app

Counts below come from the supplied IPAs and one store catalog per version.
An item count includes food, drinks and accessories. The Games column counts
entries in the Games category, including simple activities.

| CFBundleVersion | IPA (MiB) | JPEG | WAV | NIB | Store items | Games |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 1.0 | 6.13 | 781 | 2 | 1 | — | — |
| 1.1.1 | 8.84 | 587 | 21 | 5 | 24 | 0 |
| 1.1.4 | 23.59 | 1,705 | 22 | 6 | 40 | 3 |
| 1.3 | 26.27 | 1,891 | 22 | 7 | 47 | 4 |

1.0 also ships two CAF files. 1.1.1 adds separate About, Settings, Status and
Store interfaces. 1.1.4 adds Care and three free activities at the end of the
store list (See Saw, Merry Go Round and Volley Ball). 1.3 adds Tooth Decay,
a Top Gotchi interface and resources in English, German and Spanish. Some
labels and item names remain in English with Spanish selected. The two
later builds declare a minimum OS of 2.0. The earlier ones omit this field.

## Following the failures

1. **Finding the save and loading the interface.** 1.0 and 1.1.1 request
   search directory 14 (Application Support). The emulator stopped on the
   unknown value. 1.1.4 and 1.3 instead stopped decoding a UIBarButtonItem
   in MainWindow.nib. Toolbar items now decode titles, icons, enabled state
   and target/action connections. The first layout pass holds the views
   alive because a toolbar can replace buttons during that same pass.
2. **Creating the pet.** The app reads preferences, dates and store data
   even before the player finishes onboarding. Foundation now handles a
   missing source dictionary, Gregorian year/month/day components, numeric
   date parsing, locale identifiers and object getters used by store items.
   The name, color and sex screen uses segmented controls. Confirming the
   name requires UIActionSheet. The host dialog preserves action-sheet
   indexing, with the destructive action first when present and cancel last.
3. **Saving and loading.** The keyed archive includes dates, numbers and
   mutable strings, including initially empty strings. Keeping their types
   matters when the app loads the file and edits those fields. With Spanish
   selected, 1.3 hit an additional ASCII assertion while archiving strings.
   The property list writer already supports Unicode. Removing the assertion
   lets localized content pass through unchanged.
4. **Showing a living pet.** UIImageView previously used just the first
   image. The run loop now advances image sequences by elapsed time, handles
   repeat counts and restores the static image on stop. Explicit animation
   transactions can cross a run-loop boundary in 1.0. Only implicit work
   is committed automatically, leaving explicit work for the guest to commit.
   A longer run exposed another 1.0 problem. At 0xaeea the guest reads
   animationImages, then releases the returned array at 0xaef2 before
   replacing it at 0xaf04. If that destroyed the array, the setter used to
   release it again. The setter now checks liveness before the incoming
   copy can reuse the address. This is local to UIImageView.
5. **Using the store.** Loading store rows needs bundle lookup, a legacy
   grouped background and section/row access by index. The compositor now
   intersects nested rectangular masks in framebuffer pixels. The scissor
   is restored on return so rows stop at the edge of the list and the
   balance remains readable. Help tables can request a separator style.
6. **Playing Tooth Decay.** Entering this activity in 1.3 called the missing
   CATransform3DRotate. The emulator now exports the identity matrix and
   axis-angle rotation, handles the 16-float guest ABI and preserves the
   matrix for layer readback. The renderer uses the affine part on the
   screen plane. Full perspective rendering remains unsupported.

## Verification and limits

Local Linux tests used separate sandboxes, SDL, Mesa software rendering
and a null audio driver. All four builds completed onboarding with a named
pet and reopened an existing save. The pet slept during nighttime testing.
A process-local 12-hour clock offset and fresh sandboxes allowed daytime
testing without changing the system clock or shipping a time override.

- 1.1.4 and 1.3 showed the pet's name and status bars. Buying Potato Chips
  reduced the balance by 1.75 and the inventory still showed one after restart.
- Opened care instructions and played the Volley Ball scene in 1.1.4.
  Entered Tooth Decay and observed scoring in 1.3. Tested a separate
  Spanish 1.3 first run, store, restart and status screen with
  `--preferred-languages=es`.
- The ARM integration suite passed 128 checks, including the 1.0 extra
  release sequence and a round trip for
  mutable and localized strings, a date, a float and action-sheet indexing.
  Local Clang needed `CCC_OVERRIDE_OPTIONS=+-Wno-error=implicit-function-declaration`
  for a pre-existing guest test build issue. Rust tests passed 98 checks,
  including date validation and rotation. The baseline duplicate export
  check still fails on `__Block_object_dispose`.

Keep separate backups of `touchHLE_sandbox/com.smackfumaster` when testing
different versions. 1.0 wrote `Library/Application Support/iGotchi.arch`.
The other three wrote `Documents/iGotchi.arch`. Cross-version migration
has not been verified.

The date parser covers space-separated numeric fields in UTC for 1970–2037.
Action sheets use host dialogs. Large sheets may extend beyond a small host
window. Flip transitions and patterned backgrounds are approximated.
Rotated masks use enclosing rectangles. Sound output, long-term pet health,
every shop item, online services, backup and device-specific interaction
remain unverified. For a quick device check, name a pet, buy an item,
restart, check the inventory and try a free activity at the bottom of Store.
