# Moonlight Mahjong

**Partial compatibility.** The three full builds below reach a playable board.
Opening the gear still terminates emulation. Keep this limitation visible when
testing or reporting compatibility.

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

The gear opens an options controller derived from UITableViewController.
All three builds currently stop at class initialization. The 1.3 application
uses section and row callbacks, custom cells and selection handlers for
several screens, including layouts and controls. A placeholder class alone
would leave those screens unusable. Table navigation needs a separate pass.

The ARM TestApp passed 119 checks including array copying, lookup, sorting,
scanner position, processor count and rounding. Rust tests cover both turn
directions, a straight segment and version matching. 87 library tests passed.
The remaining no_duplicate_functions test reports __Block_object_dispose,
already exported by both src/libc/blocks.rs and src/objc.rs at 859daab3.

On Windows and Android, check orientation, readable help, matching, dragging,
two-finger controls where available and sound. Avoid the gear during gameplay
tests. Level completion, persistence of an entire game and network features
remain unverified. The 2.1.4 loader still warns about __dispatch_main_q and
_kCFStreamPropertyShouldCloseNativeSocket.

## Switching builds

Both 2.x builds first request OpenGL ES 2. When that request returns nil,
they successfully create an ES 1.1 context. The tests exercised this fallback.

All full builds share the same sandbox. With copies of Documents/savedLayouts
from fresh games, 2.0.1 replaced the 1.3 file with the same bytes as a clean
2.0.1 launch. The reverse test left the 2.0.1 file unchanged. 2.1.4 reached
the board with a 1.3 file present. This does not establish that custom
layouts or progress survive migration. Back up the sandbox before switching
builds if the data matters.
