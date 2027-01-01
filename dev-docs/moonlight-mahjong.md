# Moonlight Mahjong

**Partial compatibility.** The three full builds below reach a playable board.
The gear opens Options and Back to Game resumes play. Local tests also
cover the 2.x help reader and layout picker. See the device checks below.

## Builds examined

| CFBundleVersion | Minimum OS | Contents and observed behavior |
| --- | --- | --- |
| Lite 1.0.1 | Unspecified | Seven .layout resources. Encrypted executable. |
| Lite 1.3 | 2.0 | Includes Classic, Pyramid, Mini Pavilion and Mini Pyramid layouts. Encrypted executable. |
| Full 1.3 | 2.0 | Plist layouts with fractional coordinates, PNG help pages, landscape board. |
| Full 2.0.1 | 3.0 | Additional layout lists, 17 CAF resources and shader files. Portrait welcome and Classic board. |
| Full 2.1.4 | 3.0 | Built-in layout data, high-resolution images, 18 CAF resources. Live help text and a Scramble game against Tilebot. |

The two Lite executables declare encrypted code. The loader stops before
guest execution, so the warning in the SDL dialog tells us nothing about
the compatibility of their gameplay. Only package metadata and resource
names were inspected for Lite. All full builds were tested unmodified.

## Why startup failed

The Windows log for 1.3 and all three Linux reproductions stopped at
`-[NSMutableArray getObjects:]`. The game asks Foundation to write an
array's object references into guest memory. The objects stay owned by
the array. Implementing this on NSArray through count and objectAtIndex:
also covers mutable arrays. Once this succeeded, the builds took different
paths through board setup.

* **1.3** reads coordinates such as `-3.5,3.5,0.0`. NSScanner now consumes
  a signed decimal prefix, including optional exponents. A failed scan
  restores the original position. Mutable strings can split on a character
  set through the inherited NSString method.
* **2.0.1 and 2.1.4** request sorted copies of mutable arrays. The operation
  now lives on NSArray and leaves the input order intact. 2.0.1 also looks
  up a particular object by identity, which compares pointers.
* **1.3 and 2.0.1** call rintf. This uses the same emulated rounding mode
  as rint, including ties to even in the default mode.
* **2.1.4** queries processorCount. It now reports one guest CPU, consistent
  with hw.ncpu. Drawing also reached CGContextMoveToPoint. The context now
  accepts moves, lines and tangent arcs through the existing path machinery.
  Arc tangency is calculated in user coordinates before transforming samples.

## Presentation

The older games request single-line NSString sizing with a minimum font
size. Measurement and drawing now use the same fitting logic and can return
the chosen point size. The Objective-C bridge accepts the longer drawing
selector. Overlong text clips at the minimum size. Ellipsis placement and
locale-specific decimal parsing remain outside this implementation.

After startup, the pre-rendered welcome pages in 1.3 and 2.0.1 were upside
down. UIImage now reverses the vertical image axis within the destination
rectangle, restoring the graphics state afterwards. This is a shared UIKit
change. Raw Quartz drawing and the OpenGL board keep their own coordinates.

A separate issue affected the entire 1.3 board. All full builds use
`com.midnightmartian.moonlightmahjong`, but only 1.3 needed
`--landscape-right`. An options file can now match `bundleID@CFBundleVersion`
exactly. The first matching entry in each file wins, so put specific
versions above a catch-all. User options still follow packaged defaults.

## Verification and remaining work

Linux with Mesa llvmpipe and GLES 1 on GL 2, using isolated app data per
version. All three builds passed their welcome pages and removed a matching
pair. In 1.3, Undo restored the pair and dragging moved the board. In 2.1.4
the score changed from 0 to 10. These checks cover initial interaction only.

The ARM TestApp passed 121 checks including array copying, lookup, sorting,
scanner position, processor count and rounding. Rust tests cover both turn
directions, a straight segment and version matching. 89 library tests passed.
The remaining no_duplicate_functions test reports __Block_object_dispose,
already exported by both src/libc/blocks.rs and src/objc.rs at 859daab3.

On Windows and Android, check orientation, readable help, matching, dragging,
two-finger controls where available and sound. Level completion, persistence of an entire game and network features
remain unverified. The 2.1.4 loader still warns about __dispatch_main_q and
_kCFStreamPropertyShouldCloseNativeSocket.

## Options and navigation

The Android recording shows the same failure reproduced on Linux.
At about two seconds, while the welcome page is still visible, touchHLE
reports an unimplemented UITableViewController during class initialization.
This happens before UIKit can even ask the app for the first row.

The gear presents a modal navigation controller. Its root controller asks
the game's data source for sections, headings, row counts, heights and
cells. The game supplies its own labels, icons, thumbnails and callbacks.
The emulator stores the section and row in NSIndexPath, distinguishes a
drag from a tap and forwards selection to the delegate. Pushing a controller
opens a submenu. Popping it exposes the previous table and refreshes the
values. Back to Game dismisses the modal and returns to the existing board.

* 1.3 draws the board in landscape but presents portrait-only options.
  The presentation remembers the previous orientation for dismissal.
  Game Type starts Bonjour discovery even for a solo player. The offline
  browser reports no peers. Hosting and joining games are unsupported.
* The 2.0.1 background picker uses single-line labels with automatic font
  fitting. UILabel now uses the same fitting code as the earlier NSString
  fix. The game receives the selected row and applies the background.
* 2.1.4 asks its OpenGL view to update layout on return. UIView now runs
  layout synchronously with a guard against recursive invalidation. UIKit
  would normally defer and combine these requests.

### Local smoke tests

| Build | Checked with mouse input on Linux |
| --- | --- |
| 1.3 | Open Options, visit Game Type, return to landscape. Open Layout, inspect thumbnails, select Advancing Waves and reach the newly dealt board. |
| 2.0.1 | Change Highlighting, return to Options, select Egg Nebula under Background, reopen Options and confirm the value. Scroll down to Other Settings. |
| 2.1.4 | Open Options, enter Highlighting, go back and dismiss to the welcome page over the live board. |

### How to Play / About This App and Layout (2.x)

The two rows push different controllers. Opening the gear successfully
only exercises the parent table. Each child creates more UIKit objects
when first displayed.

**Help.** The 2.0.1 iPhone app opens a bundled HTML index named
`iPad_about.htm`. It builds a toolbar and loads local documents through
UIWebView. The emulator lacked the controls and a way to display these
files with networking disabled. Local file requests now resolve inside
the emulated filesystem. The reader lays out text in a scrolling view,
makes links to adjacent HTML pages tappable and tracks navigation history.
The toolbar uses the game's actions. The navigation bar stays above the
content so Back can return to Options independently of document history.

This is a small UTF-8 help reader. It supports a title query, skips images
and CSS, and does not execute JavaScript or open external sites. The text
and buttons may look different from Safari. Sharing is unsupported.

**Layout.** Unlike the 1.3 picker, 2.0.1 creates a UISearchBar. Allocating
that missing class stopped emulation before the list appeared. The new
control forwards edits and cancellation to the game's delegate, which
filters its own data. Drawing the picker also needs Core Graphics color
access. CGColorGetComponents exposes stable guest memory for the lifetime
of a color. CGContextSetFillColor reads components according to the current
fill color space, including grayscale. This lets the game draw its rows
and thumbnails without replacing its selection or board generation logic.

**Local checks on Linux with software graphics and isolated saves**

* 2.0.1 opened Controls from the index, scrolled the text and navigated
  back and forward. Back returned to Options. Filtering for `castle`
  and choosing Castle 1 dealt a new 144-tile board.
* 2.1.4 opened Puzzle Strategy. Selecting a layout in Scramble prompted
  a switch to Relaxation and the loss of the current round. Accepting
  reached a board after a warning that a solution was not guaranteed.
  Completing that board was outside this check.
* Rust tests cover local links and rejected targets. The ARM URL test
  checks both file URL spellings, rejection of a remote authority and
  request construction without a network connection.

### Boundaries and device checks

* On Android and Windows open Controls, scroll and try the history arrows.
  Return to Options, open Layout, type `castle` and cancel the search.
  Check that all rows return. Only choose a new board on a disposable round.
* Rows are built eagerly without recycling. All taps in a cell currently
  go to the row. Embedded switches, sliders and text fields therefore cannot
  be assumed to work. Full editing, search, animations and system styling
  are incomplete. Long navigation titles may be clipped.
* On Windows and Android, open the gear while the welcome page is visible.
  Use Back to Game, finish the tutorial, make a match and reopen Options.
  Verify the same board remains after dismissal. On 1.3 also check that the
  device returns to the correct orientation. No special flags are required.
* The ARM test reloads a two-section table twice and checks the subview count,
  hit testing inside and outside rows, and lookup by section and row.

## Switching builds

Both 2.x builds first request OpenGL ES 2. When that request returns nil,
they successfully create an ES 1.1 context. The tests exercised this fallback.

All full builds share the same sandbox. With copies of Documents/savedLayouts
from fresh games, 2.0.1 replaced the 1.3 file with the same bytes as a clean
2.0.1 launch. The reverse test left the 2.0.1 file unchanged. 2.1.4 reached
the board with a 1.3 file present. This does not establish that custom
layouts or progress survive migration. Back up the sandbox before switching
builds if the data matters.
