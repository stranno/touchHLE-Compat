# Bejeweled 2 (PopCap, 2008)

Tested guest: `com.popcap.bejeweled2`, CFBundleVersion `1.0`.
[Windows and Android test build at fa78ec1d](https://github.com/stranno/touchHLE-Compat/actions/runs/52962216544).

## Android startup failure

The original Android investigation reported a crash while creating context
35 after 34 successes. That number is specific to the report. It does not
establish an EGL limit across devices or identify the exact driver failure.
Windows could already run the game with the legacy bundle resource aliases.

A local trace of the unpooled game recorded EAGL creation, destruction,
thread selection and guest GL calls. The menu required one primary context
and 47 children of the same sharegroup, with no child destruction by then.
Two children ran on guest threads 1 and 2. Of the remaining children, 42
repeated the same sequence of 32 GL calls. They set up a projection, create
a texture, attach it to a framebuffer, clear and draw into it, and flush.
Classic created another two children. One was selected 21 times during the
transition into play. A flush cannot be treated as the end of a context's
lifetime. Deferring native creation until first use would still run most
of these passes.

## Sharing the renderer

On Android only, this bundle and version use one native offscreen context
per parent for shared contexts created on guest thread zero. The primary
screen context and background uploaders keep dedicated native contexts.
The child EAGL objects keep their identities and retain their owner.
Each slot has its own saved state. A weak reference tracks the active slot
so destroying a child and reusing its guest address cannot revive old state.

On the first GL operation after a slot switch, the worker saves the old
slot and restores the incoming one. New slots start from the driver's
initial state. The saved fields include framebuffer, renderbuffer and
texture bindings, viewport and scissor, colors, blending, client arrays,
and the projection and modelview matrices. The framebuffer objects live
in the worker and keep their individual texture attachments.

This is a narrow compatibility path. The sampled passes use client memory,
one texture unit and no nested matrix stacks across switches. The code
does not virtualize arbitrary ES state, GL errors or general object
deletion semantics. Do not enable it globally. The separate fullscreen
presentation workaround used by Bubble Bash has no role here.

## Missing voices

The game asks for Go.wav, Good.wav and Incredible.wav under the sandbox
home's sounds directory. The supplied bundle contains lowercase names.
For direct sound files reached through the opt-in legacy resource alias,
exact names win and a unique ASCII case-insensitive match is accepted.
Ambiguous names fail. Ordinary paths, writes and save directories keep
their existing rules. The file lookup change applies on both platforms.

## Reproduction and validation

- On Linux with Mesa llvmpipe and GLES1-on-GL2, temporarily enable the
  Android gate locally for the comparison. Count successful context
  creations in the emulator log, including the internal compositor.
  The original Classic run reached 51. The pooled run used five, with
  four belonging to guest rendering. Both Classic and Action reached
  playable boards and scored points (10 and 200 respectively).
- In Action, Save and Quit wrote a 16,838-byte timed.sav. Re-entering
  Action from the menu and accepting Continue restored the board and
  200 points in the same process, still at five native creations.
  A separate Linux run with the production Android gate in place reached
  Classic with the original 51 creations and no pooling message.
- The Action run included the voice fix. All three sound-loading errors
  disappeared. The test used null audio output, so listening is pending.
- All five filesystem tests passed. The full library run passed 72/73.
  The existing duplicate export of __Block_object_dispose still fails
  dyld::dylib_list::tests::no_duplicate_functions.
- This host could not create even the initial native ES 1 context with
  EGL or GLX. The counts above come from Linux.

## Android device validation

The tester completed two levels on Android using the build at
`fa78ec1d` and reported no issues. This confirms that the game passes
the previous startup failure and remains playable through level changes
on the tested device. The exact driver failure and the number of native
contexts on Android were not measured in this test. Longer sessions and
individual voice cues remain unverified.
