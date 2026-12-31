# C64/C128 version-25 continuations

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

They were saved a third time at version 24, when each voice's envelope gained its
pipelines (`emu198x-mos-sid-6581` 0.11.0). Every picture and time delta is still
byte-identical. The sound changed in 18 of the 36 fields, because envelope
steps now land a few cycles later, and each state grew by five bytes a voice.

They were saved a fourth time at version 25, when the VIC-II gained its Phi1
byte and refresh counter
([emu198x#1713](https://github.com/emu198x/emu198x/issues/1713)). Every picture,
sample and time delta is byte-identical to version 24. Each state grew by two
bytes.

The four C128 files were saved again, still at version 25, when the runtime
stopped keeping every C128 voice sample since power-on
([emu198x#3026](https://github.com/emu198x/emu198x/issues/3026)). Every picture,
sample and time delta is byte-identical. The states lost that backlog and
nothing else: a save with it still restores, and reaches the new final state.

Later versions are checked against these same files. A C64 now saves at version
28, which adds the paddle conversion and REU transfer in progress to the end
([emu198x#2526](https://github.com/emu198x/emu198x/issues/2526)). The test
expects every byte of the version-25 state after the version number, and loads
these files as earlier saves.
