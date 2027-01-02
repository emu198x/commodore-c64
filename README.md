# commodore-c64

The Commodore 64 family: the IEC bus and the 1541, 1571 and 1581 drives, shared C64 and C128 wiring, the C64, C64C and C128 boards in NTSC and PAL, and the headless runtime.

| Crate | Registry |
|---|---|
| [`emu198x-commodore-datasette`](crates/emu198x-commodore-datasette) | [crates.io](https://crates.io/crates/emu198x-commodore-datasette) |
| [`emu198x-common-commodore-iec`](crates/emu198x-common-commodore-iec) | [crates.io](https://crates.io/crates/emu198x-common-commodore-iec) |
| [`emu198x-common-commodore-drive-gcr`](crates/emu198x-common-commodore-drive-gcr) | [crates.io](https://crates.io/crates/emu198x-common-commodore-drive-gcr) |
| [`emu198x-common-commodore-iec-drive`](crates/emu198x-common-commodore-iec-drive) | [crates.io](https://crates.io/crates/emu198x-common-commodore-iec-drive) |
| [`emu198x-machine-commodore-1541`](crates/emu198x-machine-commodore-1541) | [crates.io](https://crates.io/crates/emu198x-machine-commodore-1541) |
| [`emu198x-machine-commodore-1571`](crates/emu198x-machine-commodore-1571) | [crates.io](https://crates.io/crates/emu198x-machine-commodore-1571) |
| [`emu198x-machine-commodore-1581`](crates/emu198x-machine-commodore-1581) | [crates.io](https://crates.io/crates/emu198x-machine-commodore-1581) |
| [`emu198x-common-commodore-c64`](crates/emu198x-common-commodore-c64) | [crates.io](https://crates.io/crates/emu198x-common-commodore-c64) |
| [`emu198x-common-commodore-c128`](crates/emu198x-common-commodore-c128) | [crates.io](https://crates.io/crates/emu198x-common-commodore-c128) |
| [`emu198x-machine-commodore-c64-ntsc-breadbin`](crates/emu198x-machine-commodore-c64-ntsc-breadbin) | [crates.io](https://crates.io/crates/emu198x-machine-commodore-c64-ntsc-breadbin) |
| [`emu198x-machine-commodore-c64-pal-breadbin`](crates/emu198x-machine-commodore-c64-pal-breadbin) | [crates.io](https://crates.io/crates/emu198x-machine-commodore-c64-pal-breadbin) |
| [`emu198x-machine-commodore-c64c-ntsc`](crates/emu198x-machine-commodore-c64c-ntsc) | [crates.io](https://crates.io/crates/emu198x-machine-commodore-c64c-ntsc) |
| [`emu198x-machine-commodore-c64c-pal`](crates/emu198x-machine-commodore-c64c-pal) | [crates.io](https://crates.io/crates/emu198x-machine-commodore-c64c-pal) |
| [`emu198x-machine-commodore-c128-ntsc`](crates/emu198x-machine-commodore-c128-ntsc) | [crates.io](https://crates.io/crates/emu198x-machine-commodore-c128-ntsc) |
| [`emu198x-machine-commodore-c128-pal`](crates/emu198x-machine-commodore-c128-pal) | [crates.io](https://crates.io/crates/emu198x-machine-commodore-c128-pal) |
| [`emu198x-runtime-commodore-c64`](crates/emu198x-runtime-commodore-c64) | [crates.io](https://crates.io/crates/emu198x-runtime-commodore-c64) |

Part of [Emu198x](https://github.com/emu198x/emu198x), a family of
cycle-accurate retro-computing emulators. Used by the Emu198x C64 binary, the Commodore browser player, the catalogue and the browser fleet.

The runtime recognises the ROMs in MAME's `c64`, `c128`, `c1541`, `c1571` and
`c1581` sets by checksum, so it finds them in the ROM directory as zips or loose
files under any name.

## Controllers

The runtime takes host input events by control port, 1 or 2, on the C64 and the
C128. Port 0 means port 2, where most games look for a joystick:

| Event | Names | What it moves |
|---|---|---|
| `Button` | `up`, `down`, `left`, `right`, `fire` | the joystick in that port |
| `Axis` | `x`, `y` | the port's two paddles, positive clockwise |
| `Button` | `left`, `right` | the `x` and `y` paddle's button, which share those joystick lines |
| `Aim` | | the `x` paddle, left to right across the picture |

A paddle reads 0 fully clockwise and 255 fully anticlockwise, and a port with no
paddle reads 255 too. *Clowns* and *Omega Race* both ask for the paddle in
port 1.

Each crate is versioned on its own and bumps only when it changes. Releases go
through release-plz: merging its release pull request tags the crate and
publishes it.

Licensed GPL-2.0-or-later.
