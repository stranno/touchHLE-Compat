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

## Settings follow-up (Android 1.3, Spanish)

The Android report from b3fad423 (Adreno 750) ends after selecting button
index 0, General. Reproduced locally by opening the gear menu and selecting
General. SettingsView loads the country picker used by Top Gotchi along
with the other settings. UIPickerView had no setDataSource: implementation
and ignored its delegate. The nearby network reachability message was
incidental. The failure occurred before the General pane could appear.

The picker now asks the data source for component and row counts, asks
the delegate for visible titles and centers the selection. Tapping an
adjacent row or dragging vertically changes the selection on release.
Only user changes trigger didSelectRow. The game initially reports zero
countries while wiring its outlets. A second query after initialization
returns 195 rows. A programmatic selection can also refresh an empty
component before applying a saved index. The presentation uses flat text
rows without wheel inertia or custom delegate views.

- Opened General on 1.1.4 and 1.3. On 1.3 changed Brown to Pink, Medium
  maintenance to Low and the laugh from New to Original. All three
  selections persisted after closing and reopening the app.
- Opened Top Gotchi settings, tapped United Kingdom and dragged to Italy.
  Reopening the game restored Italy. Opened Backup offline. No upload,
  restore or contact with the historical server was attempted.
- ARM regression coverage includes a two-component picker, selection of
  the final row, shrinking the data set and ensuring that programmatic
  updates do not send selection callbacks. All 129 guest checks passed.
  The Rust test result remains 98 passes and the known duplicate export.

### Animation timing

Temporary local instrumentation measured the interval requested by
displayNextManualAnimationImage and the median time between image changes
on the busiest image view. These samples cover particular animations
under Linux. They are neither display refresh rates nor measurements of
an original iPod.

| Version | Requested interval | Observed median | Image assignments |
| --- | ---: | ---: | ---: |
| 1.1.4 | 64.87 ms | 64.95 ms | 299 |
| 1.3 | 63.51 ms | 63.46 ms | 310 |

In 1.0 a separate UIImageView sequence requested 31 frames in two seconds.
In 1.3, changing maintenance from Medium to Low changed the viewsAndActions:
timer from 90 to 300 seconds after restart. The sampled frame interval
remained close to 63.5 ms. No timing override was added. A physical-device
comparison should use the same release, maintenance setting and activity.
For the resting pose, the supplied swaying and sunglasses JPEGs show
the same shoe orientation. The plain image itself has no visible eyes.

## Number 1 toolbar button (Top Gotchi leaderboard)

On Android build de129285, opening the leaderboard in 1.3 sent
`setSeparatorColor:` to UITableView. This is a separate screen from the
country picker in Settings. The missing selector stopped the emulator
while the app was styling the table, before it could display any scores.

UITableView now retains the requested color and fills the existing one-point
gaps with non-interactive separators. Reloading removes the old lines.
Section headers and tables with separators disabled do not receive lines.

Reproduced with the Spanish 1.3 save on Linux. Opened the leaderboard
three times, switched to the store and returned home to the animated pet.
With networking disabled the guest displayed “Updating” and the toolbar
remained usable. No server, submission or live ranking was tested.
The ARM guest suite passed 130 checks, including separator color readback,
two consecutive reloads and disabling separators.
