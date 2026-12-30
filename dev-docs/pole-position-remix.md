# Pole Position Remix (Namco, 2008)

Pole Position 1.0.0 · `com.namconetworks.PPRemix` · ARMv6 · iPhone OS 2.0

## Startup and the two similar title screens

The bundled `Default.png` already contains the game and Namco logos.
The live loading screen adds a progress bar. The title menu eventually
shows **Touch Screen to Start**. The logos alone do not establish that
the game has presented its first frame.

The Windows log shows the native ES attempt failing, followed by a
successful GLES1-on-GL2 context on AMD hardware. Linux reproduced the
subsequent assertion in `BindTexture` with that same translation layer.
The return address `0x13271` points into the `MusicTrackInfo` constructor.

1. The constructor binds a texture using `0x84f5` (GL_TEXTURE_RECTANGLE).
2. After handling that call, the next failure was a `TexImage2D` with
   the same target, a 128 × 128 RGB565 image and a null data pointer
   (return address `0x13293`).

Desktop GL can accept rectangle textures. ES 1.1 does not support this
target. Passing it through or changing it to GL_TEXTURE_2D could disturb
the game's texture state. The translator now rejects both operations
and records GL_INVALID_ENUM on that context for glGetError. The native
ES backend already delegates these calls to its driver.

## Loading the first race

After **Play → Single → Default → Namco → Normal**, the game called
`glGetFixedv(GL_PROJECTION_MATRIX, ...)` (R0 = `0x0ba7`). The missing
export stopped execution. The game needs all 16 projection coefficients
in signed 16.16 format, where 65536 represents 1.0.

The native ES backend uses its own glGetFixedv. The desktop backend reads
floating-point state, scales and rounds each component, and preserves
integer state such as enumerants. Query sizes come from the existing
state table. Compressed format queries use the guest's advertised list.

## Short AIFF effects

`AudioFileOpenURL` repeatedly failed for `LO_100.aiff`. The app also
ships `LO_100_neo.aiff` and `LO_100_ret.aiff`. All three contain signed
8-bit mono PCM at 8 kHz. Enabling the AIFF reader and accepting signed
8-bit PCM exposed a second problem. Symphonia 0.6 returned
`UnexpectedEof` while probing the seekable file.

The base file's sound data is complete. Its trailing MARK chunk is
74 bytes long but starts with the count bytes `06 00`, which mean
1,536 entries in big-endian AIFF. The COMT chunk also contains only
the two count bytes. The streaming AIFF reader stops scanning metadata
at SSND. Other containers keep their seekable input. Each of the three
files decoded to 3,176 samples (6,352 bytes of 16-bit mono PCM).
The regression test uses four synthetic samples and a truncated marker
list. No game assets are required to run it.

## Reproduction and scope

Use the default app settings. No game-specific profile or IPA edits are
required. Local tests used Linux x86-64, Mesa software rendering,
GLES1-on-GL2, mouse input and a null audio output.

1. Wait for the progress bar and tap the title screen. Select
   **Play → Single → Default → Namco → Normal** and accept the driving tip.
2. Check the starting lights, track, scenery, car, lap counter, speed and
   countdown during qualifying. With **Tilt to Steer**, hold the right
   mouse button and move left and right. Steering, automatic acceleration,
   collision and respawn were observed.
3. Close the emulator normally during qualifying. The game created
   `Documents/PPII_save.dat` (212 bytes) and `Documents/PPII_static.dat`
   (14,024 bytes). On relaunch it offered **Resume Game** over the
   paused track. The score advanced after resuming.
4. Tap pause and select **Controls → Steering → Slider → OK**. Return
   to the pause menu and resume. Dragging the slider with the left
   mouse button moved the control and steered the car. **Touch Wheel**
   was listed but was not tested.
5. The final run had no audio decode or AudioFileOpenURL failures.
   The game uses accelerometer input directly. Leave automatic
   orientation disabled.

## Windows and Android playtesting

The tester reported normal game speed and correct engine rev sounds on
Windows and Android. On the Android phone, tilt steering responded well
with the default sensitivity. The tester reported no issues during
short play sessions on either platform.

Completing qualifying, racing against opponents, Grand Prix, other themes
and unlocks remain unverified. These longer checks can wait for extended
play or community reports. For any reported issue, record the platform,
build, circuit, mode and steps to reproduce it.

## Regression checks

The ARM integration app passed 111/111 checks. All three new Rust tests
passed (rectangle targets, fixed-point state, AIFF decoding). The library
suite passed 64/65. The known duplicate export of `__Block_object_dispose`
still fails `no_duplicate_functions`.

[Windows x64 and Android ARM64 workflow for a9a2efe7](https://github.com/stranno/touchHLE-Compat/actions/runs/52641821798)
