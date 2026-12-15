# C64/C128 version-23 continuations

Project-written synthetic KERNAL/BIOS, BASIC and character ROMs run on the
pre-extraction engine. The guest initializes active VIC video and SID audio;
keyboard contacts and C64 joystick fire remain held. Each case saves at a
137-cycle partial field after three completed fields. Complete `.state` files
and `.output` files retain the next three native frames, sample bits, time deltas
and final runtime state. The test also compares direct/restored reset states.

The six files pairs cover breadbin and C64C PAL/NTSC and C128 PAL/NTSC. They
contain no third-party firmware. `EMU198X_COMMODORE_CAPTURE=1` creates missing
fixtures only and refuses to replace differing existing ones. Normal runs always
compare against the committed original bytes. Deliberately changing an output
byte fails the direct-continuation comparison.

The files were first saved at snapshot version 22, before the fixed-owner
extraction. They were saved again at version 23, when each SID voice's
envelope gained its hold at zero and its rate counter kept running through
sustain (`emu198x-mos-sid-6581` 0.10.0). Every field's picture, sample bits and
time delta stayed byte-identical to the version-22 originals; only the saved
and final states changed, by the version byte, the three hold flags and one
voice's rate counter.
