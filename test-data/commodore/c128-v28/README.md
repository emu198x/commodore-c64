# A C128 saved before C64 mode

`commodore-c128-pal.state` is a version-28 save made by the released Emu198x
v0.82.0, five frames after power-on. The ROMs are written for this test: the
8502 counts in `$0400` for as long as it runs. There is no third-party firmware
in the file.

Version 29 adds the machine's C64 mode
([emu198x#2527](https://github.com/emu198x/emu198x/issues/2527)). This save has
none, so it loads in C128 mode, and the C64 ROMs fitted to the machine stay.
