# A C64 saved with its sprites half drawn

`commodore-c64-pal-breadbin.state` is a version-28 save made by
`emu198x-runtime-commodore-c64` 0.58.8 with `emu198x-mos-vic-ii` 0.1.3, at
cycle 30 of raster line 110. Eight sprites are on that line, some of them part
way through. The program, ROMs and sprites are written for this test; there is
no third-party firmware in it.

Later versions of the picture chip draw a sprite as its cell leaves the colour
stage, two cells later than 0.1.3 did
([emu198x#1681](https://github.com/emu198x/emu198x/issues/1681)). The save's
layout did not change, so this file still loads, but its sprites have already
moved on by two cells. The rest of that one line can therefore show a few
wrong dots. The next frame must match a machine that was never saved.
