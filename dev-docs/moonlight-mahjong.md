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

The ARM TestApp passed 123 checks including array copying, lookup, sorting,
scanner position, processor count and rounding. Rust tests cover both turn
directions, a straight segment and version matching. 93 library tests passed.
The excluded no_duplicate_functions test previously reported __Block_object_dispose,
already exported by both src/libc/blocks.rs and src/objc.rs at 859daab3.

On Windows and Android, check orientation, readable help, matching, dragging,
two-finger controls where available and sound. Level completion and persistence of an entire game
remain unverified. See the local multiplayer checks below.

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
  browser reports no peers. See below for opt-in local games.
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

## Local multiplayer (experimental)

Use **matching full builds** on a trusted private IPv4 LAN. Both 1.3 and
2.0.1 expose Game Type and request the same Bonjour service type. Discovery
is separated by CFBundleVersion. In 2.1.4 Game Mode offers Game Center
and Bluetooth instead. Those transports are outside this implementation.

1. Enable **Network access** in the touchHLE picker on each device before
   starting the game. This grants general network access. For LAN only,
   leave that switch off and use the per-app option below instead.
2. Open the gear and select **Game Type**. On one device choose
   **Multiplayer Scramble** or **Multiplayer Puzzle** under **Host a Local
   Network Game**. Start with a disposable round.
3. On the other devices wait for **Game on "..."** under **Join a Local
   Network Game** and tap the host. Finish any welcome prompts.
4. In Scramble, take turns removing pairs. Each pair should disappear on
   every screen and increase the matching player's tally. Puzzle gives
   each player a separate copy. Watch the opponent thumbnail for changes.
5. Choose Untimed Puzzle to leave. The game can promote disconnected
   clients to hosts. Rejoin one of them manually to continue together.

Optional entries for touchHLE_options.txt (one per device, replace any
existing line for the same bundle or merge its options)

```text
com.midnightmartian.moonlightmahjong: --moonlight-lan --moonlight-name=Wing
```

If broadcast is filtered, on the joining device substitute the host's
private IPv4 address for the example below. The host can keep automatic
discovery. The address also limits incoming peers on that device.

```text
com.midnightmartian.moonlightmahjong: --moonlight-lan=192.168.1.20 --moonlight-name=Watch
```

Names default to a per-session PlayerXXXX alias. Use different names on
each device. A shared "iPhone" name originally left the client showing
"No other players" despite receiving the board. No hardware identifiers
are needed. The alias option alone does not grant network access.

### Existing saves and one-way Scramble updates

The Windows client in the recording already showed "No other players"
when it joined. The Android host displayed two rows named iPhone. The
client could score on the host while the host's matches stayed invisible
on the client. A successful TCP connection and an identical initial board
are insufficient to verify synchronization.

Offline play stores the default device name in both `networkPlayerName`
and `myPlayer.name` in Documents/savedGame.plist. Restoring this file can
bypass UIDevice.name. The game uses names to identify peers, so two
players can appear to be the same person. Fresh installs missed this case.

With LAN enabled in 1.3 and 2.0.1, the file loader now applies the session
alias to those two fields in memory. It replaces iPhone, an empty name or
a generated PlayerXXXX alias (four hex digits). Other names survive unless
overridden with --moonlight-name. The game can persist the result on its
next save. No file deletion, fresh profile or manual plist edit is needed.
Network messages and offline loading are unchanged.

Restart both apps after updating. Check for two **different** names on
both screens before making a move. Each device lists itself first. If
both players use the same custom alias, configure different names.
The log line "LAN applied player alias to saved Moonlight identity"
only appears when overriding a saved identity.

* Before the fix, two Linux instances using copies of the same offline
  2.0.1 save reproduced the duplicate rows and the missing host move.
* After the fix, the same save with one automatic name and one explicit
  name supported a match in each direction and a guest-requested reset
  to zero on both boards. Two copies of a 1.3 offline save with automatic
  aliases reached 1/1 with identical rendered board regions.
* The Rust regression test covers incomplete saves, numeric wins, alias
  refresh and custom names. The ARM TestApp passed 123 checks using
  Clang's -Wno-error=implicit-function-declaration for existing missing
  graphics declarations.
* After the identity fix (65c80481), the tester played three or four
  boards with two players on a Redmi Note 7 (Android) and a Windows PC.
  Both players stayed in sync. Audio worked throughout and the tester
  observed no crashes or freezes. The tester got stuck on each board,
  so round completion and the transition to the next board remain
  unverified.

### How the emulator connects players

* The game asks NSNetServiceBrowser to look for
  `_moonlightmahjong._tcp.`. The old browser always returned an empty
  list. For these versions, touchHLE sends an IPv4 UDP query to port
  45821 once a second during discovery. Compatible hosts answer directly.
  Entries expire after five seconds without a response. This implements
  the required Bonjour callbacks between touchHLE instances using a
  private discovery protocol. Native Bonjour clients cannot discover it.
* The original host code asks for an IPv4 CFSocket with an accept callback.
  It used to receive NULL. Error reporting could then fail on the missing
  NSError description. A successful bind now reports TCP port 45822 to
  the guest via a Darwin sockaddr. Only local IPv4 sources that recently
  queried the matching service can enter the accept callback. One host
  per machine can use these ports at a time.
* The game creates paired input and output streams from the accepted
  handle or resolved service. The main run loop drives nonblocking I/O
  notifications. The app owns the rules, login, board generation, move
  validation and scores. No screen sharing or input mirroring is involved.
* The first client message exposed a second layer of problems. The game
  requests XML property lists (100), while touchHLE only wrote binary
  plists (200). With XML enabled the host received the first 279 bytes,
  then failed on an empty mutable buffer. The client also needed to
  remove the sent bytes. NSMutableData now supports this queue behavior,
  including overlapping replacements. NSData can extract a received frame.

### Test coverage and limits

* Linux processes with independent saves, software graphics and real
  sockets on the same machine. The 1.3 Puzzle test showed both names and
  opponent thumbnails. Closing the host produced the game's lost connection
  alert and promoted the remaining client to host.
* In 2.0.1 Puzzle a client removed a pair of three-dot tiles. The host
  received the move and updated its thumbnail. In Scramble two players
  scored one pair each. A third joined via a directed loopback query,
  inherited the current board and scored another pair. All three showed
  1/1/1. A separate two-player run with automatic names and general
  network access confirmed discovery and a synchronized red dragon pair.
* The user confirmed the help and layout fixes and reported successful
  LAN play. Round completion and extended sessions remain unverified.
* Use a trusted network. Discovery and gameplay are unauthenticated.
  No Internet matchmaking, encryption, relay, Game Center, Bluetooth or
  native iOS interoperability is provided. Guest Wi-Fi isolation can
  prevent both discovery and TCP connections. A directed query helps
  with broadcast filtering only. On Windows allow the emulator on private
  networks. No router port forwarding is required.
* Check both logs for "LAN browsing", "LAN service", "LAN discovered",
  "LAN TCP connected" and "LAN accepted". Some Wi-Fi adapters, VPNs and
  mobile power-saving modes can affect discovery. Keep both games active.

## Start Over after a match

The user confirmed LAN play and reported a second failure during a
round. Start Over replays the original deal. New Shuffle deals a fresh
board, so testing that option never exercised the failing path.

In 2.0.1, restarting before removing any tiles worked. Removing a pair
first reproduced a missing Objective-C class at the same return address
(0x476d) in both Untimed Puzzle and the host of a Scramble game when the
guest requested the reset. A client losing its host can start a server
of its own, which can make the original failure look like a network error.

The loop in `-[Board resetUsingAnimation:]` borrows the last NSNumber
from a mutable array, pops it, then sends it `intValue` to look up the tile.
The pop released the array's ownership immediately. With no remaining
owner, the next message used an already deallocated object. The 1.3 and
2.1.4 binaries contain the same ordering. The observed behavior does not
establish how a specific version of Apple's Foundation kept such numbers
alive.

For the three full builds, `removeLastObject` now transfers the release of
an NSNumber to the current autorelease pool. The array shrinks immediately
and the loop can read the number until the pool drains. The compatibility
exception applies to numeric pops throughout those builds. Other objects
and other apps keep immediate release. The lifetime fix does
not change network messages or game rules.

### Scramble requester synchronization

After the lifetime fix, a second problem was visible when a guest asked
to restart after the host had scored. The host restored the board but
the requesting guest could keep the old tiles and tally. The in-game
help says that Start Over restarts Scramble for everyone.

The Scramble client skips its own reset and sends a request. The host
then calls `broadcastMessageToRemoteClients:excludingClientName:` with
the requester's name. The compatibility hook passes a nil exclusion for
that single call so the original broadcaster includes the requester.
The app still builds, sends and handles the reset message. The hook
requires an active LAN host in the run loop, the correct bundle, version,
guest method entry, selector and Thumb return address. It makes no
changes to the IPA. A differently linked executable can miss this check.

| Build | Broadcast entry | Scramble return | Puzzle return (unchanged) |
| --- | --- | --- | --- |
| 1.3 | 0x18b50 | 0x1a8dd | 0x1a973 |
| 2.0.1 | 0x17350 | 0x15e31 | 0x15ecf |

### Regression checks

* In 1.3, 2.0.1 and 2.1.4, removing a pair in solo play and using Start
  Over restored the tiles without aborting. For 2.1.4 switch from the
  default Tilebot Scramble to Puzzle to expose Start Over. The test
  used two North winds in Mini Temple.
* In two local Scramble instances of each version, the host scored and
  the guest requested Start Over. Both counters returned to zero and
  the rendered board regions matched pixel for pixel. Host-initiated
  resets also worked. In 1.3 the guest scored after the first reset and
  the host then restarted the same deal again.
* Update both players, especially the host. For a guest-initiated
  Scramble reset the host log should include
  "LAN Scramble reset includes the requesting player".
  Repeat on physical devices. Long sessions remain untested.

## Switching builds

Both 2.x builds first request OpenGL ES 2. When that request returns nil,
they successfully create an ES 1.1 context. The tests exercised this fallback.

All full builds share the same sandbox. With copies of Documents/savedLayouts
from fresh games, 2.0.1 replaced the 1.3 file with the same bytes as a clean
2.0.1 launch. The reverse test left the 2.0.1 file unchanged. 2.1.4 reached
the board with a 1.3 file present. This does not establish that custom
layouts or progress survive migration. Back up the sandbox before switching
builds if the data matters.
