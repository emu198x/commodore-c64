# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.61.6](https://github.com/emu198x/commodore-c64/compare/emu198x-runtime-commodore-c64-v0.61.5...emu198x-runtime-commodore-c64-v0.61.6) - 2027-01-02

### Fixed

- type lines into a large program without losing characters

## [0.61.5](https://github.com/emu198x/commodore-c64/compare/emu198x-runtime-commodore-c64-v0.61.4...emu198x-runtime-commodore-c64-v0.61.5) - 2027-01-02

### Added

- turn a C64 or C128 paddle with the mouse

## [0.61.4](https://github.com/emu198x/commodore-c64/compare/emu198x-runtime-commodore-c64-v0.61.3...emu198x-runtime-commodore-c64-v0.61.4) - 2027-01-02

### Fixed

- turn C64 and C128 paddles the right way

## [0.61.3](https://github.com/emu198x/commodore-c64/compare/emu198x-runtime-commodore-c64-v0.61.2...emu198x-runtime-commodore-c64-v0.61.3) - 2027-01-01

### Dependencies

- updated the following local packages: emu198x-common-commodore-c64, emu198x-common-commodore-c128, emu198x-machine-commodore-c128-ntsc, emu198x-machine-commodore-c128-pal, emu198x-machine-commodore-c64-ntsc-breadbin, emu198x-machine-commodore-c64-pal-breadbin, emu198x-machine-commodore-c64c-ntsc, emu198x-machine-commodore-c64c-pal

## [0.61.2](https://github.com/emu198x/commodore-c64/compare/emu198x-runtime-commodore-c64-v0.61.1...emu198x-runtime-commodore-c64-v0.61.2) - 2027-01-01

### Fixed

- *(c128)* power on with a RAM pattern, not blank memory

## [0.61.1](https://github.com/emu198x/commodore-c64/compare/emu198x-runtime-commodore-c64-v0.61.0...emu198x-runtime-commodore-c64-v0.61.1) - 2027-01-01

### Added

- *(runtime)* boot CP/M on a C128

## [0.61.0](https://github.com/emu198x/commodore-c64/compare/emu198x-runtime-commodore-c64-v0.60.5...emu198x-runtime-commodore-c64-v0.61.0) - 2027-01-01

### Added

- *(runtime)* fit, save and reset a C128's RAM expansion
- *(c128)* give the C128 a 1571 as its first drive

## [0.60.5](https://github.com/emu198x/commodore-c64/compare/emu198x-runtime-commodore-c64-v0.60.4...emu198x-runtime-commodore-c64-v0.60.5) - 2027-01-01

### Added

- *(runtime)* load several times faster from a 1571 or 1581 on a C128

## [0.60.4](https://github.com/emu198x/commodore-c64/compare/emu198x-runtime-commodore-c64-v0.60.3...emu198x-runtime-commodore-c64-v0.60.4) - 2027-01-01

### Added

- *(runtime)* save a C128 half-way through a 2 MHz cycle

## [0.60.3](https://github.com/emu198x/commodore-c64/compare/emu198x-runtime-commodore-c64-v0.60.2...emu198x-runtime-commodore-c64-v0.60.3) - 2027-01-01

### Added

- *(runtime)* load, save and autoload C128 tapes, and press its own keys

## [0.60.2](https://github.com/emu198x/commodore-c64/compare/emu198x-runtime-commodore-c64-v0.60.1...emu198x-runtime-commodore-c64-v0.60.2) - 2027-01-01

### Added

- *(runtime)* give the C128 a slot for its internal function ROM

## [0.60.1](https://github.com/emu198x/commodore-c64/compare/emu198x-runtime-commodore-c64-v0.60.0...emu198x-runtime-commodore-c64-v0.60.1) - 2027-01-01

### Added

- *(runtime)* plug C128 cartridges into the C128

## [0.60.0](https://github.com/emu198x/commodore-c64/compare/emu198x-runtime-commodore-c64-v0.59.0...emu198x-runtime-commodore-c64-v0.60.0) - 2027-01-01

### Added

- *(c128)* start C64 cartridges

## [0.59.0](https://github.com/emu198x/commodore-c64/compare/emu198x-runtime-commodore-c64-v0.58.11...emu198x-runtime-commodore-c64-v0.59.0) - 2027-01-01

### Added

- *(c128)* add the control ports and RESTORE

## [0.58.11](https://github.com/emu198x/commodore-c64/compare/emu198x-runtime-commodore-c64-v0.58.10...emu198x-runtime-commodore-c64-v0.58.11) - 2027-01-01

### Added

- *(c128)* run C64 software in C64 mode

## [0.58.10](https://github.com/emu198x/commodore-c64/compare/emu198x-runtime-commodore-c64-v0.58.9...emu198x-runtime-commodore-c64-v0.58.10) - 2027-01-01

### Fixed

- move, stretch and recolour C64 sprites on the dot the write lands

## [0.58.9](https://github.com/emu198x/commodore-c64/compare/emu198x-runtime-commodore-c64-v0.58.8...emu198x-runtime-commodore-c64-v0.58.9) - 2026-12-31

### Added

- load from disk on the Commodore 128

### Fixed

- start a newly chosen disk drive now, not from switch-on

## [0.58.8](https://github.com/emu198x/commodore-c64/compare/emu198x-runtime-commodore-c64-v0.58.7...emu198x-runtime-commodore-c64-v0.58.8) - 2026-12-31

### Fixed

- make RAM expansion transfers take the time a real REU takes
- time paddle and mouse readings as the SID does

### Performance

- stop the C128 hoarding sound, and reuse the C64's audio buffers

## [0.58.7](https://github.com/emu198x/commodore-c64/compare/emu198x-runtime-commodore-c64-v0.58.6...emu198x-runtime-commodore-c64-v0.58.7) - 2026-12-30

### Fixed

- *(c64)* leave the tape and disks in place when the computer is reset

## [0.58.6](https://github.com/emu198x/commodore-c64/compare/emu198x-runtime-commodore-c64-v0.58.5...emu198x-runtime-commodore-c64-v0.58.6) - 2026-12-29

### Performance

- let the C64's disk drives catch up in batches

## [0.58.5](https://github.com/emu198x/commodore-c64/compare/emu198x-runtime-commodore-c64-v0.58.4...emu198x-runtime-commodore-c64-v0.58.5) - 2026-12-28

### Fixed

- *(c128)* find the ROMs in a commodore-c128 folder

### Performance

- *(c64)* spend less time on drives when the serial bus is quiet

## [0.58.4](https://github.com/emu198x/commodore-c64/compare/emu198x-runtime-commodore-c64-v0.58.3...emu198x-runtime-commodore-c64-v0.58.4) - 2026-12-25

### Dependencies

- updated the following local packages: emu198x-machine-commodore-1541, emu198x-machine-commodore-1571

## [0.58.3](https://github.com/emu198x/commodore-c64/compare/emu198x-runtime-commodore-c64-v0.58.2...emu198x-runtime-commodore-c64-v0.58.3) - 2026-12-25

### Added

- *(runtime)* hand back the disk from any of the C64's drives

## [0.58.2](https://github.com/emu198x/commodore-c64/compare/emu198x-runtime-commodore-c64-v0.58.1...emu198x-runtime-commodore-c64-v0.58.2) - 2026-12-24

### Dependencies

- updated the following local packages: emu198x-common-commodore-c64, emu198x-common-commodore-c128, emu198x-machine-commodore-c128-ntsc, emu198x-machine-commodore-c128-pal, emu198x-machine-commodore-c64-ntsc-breadbin, emu198x-machine-commodore-c64-pal-breadbin, emu198x-machine-commodore-c64c-ntsc, emu198x-machine-commodore-c64c-pal

## [0.58.1](https://github.com/emu198x/commodore-c64/compare/emu198x-runtime-commodore-c64-v0.58.0...emu198x-runtime-commodore-c64-v0.58.1) - 2026-12-23

### Added

- play with four joysticks through a user-port adapter

## [0.58.0](https://github.com/emu198x/commodore-c64/compare/emu198x-runtime-commodore-c64-v0.57.1...emu198x-runtime-commodore-c64-v0.58.0) - 2026-12-23

### Added

- [**breaking**] load and save 40-track disks in the 1541 and 1571

## [0.57.1](https://github.com/emu198x/commodore-c64/compare/emu198x-runtime-commodore-c64-v0.57.0...emu198x-runtime-commodore-c64-v0.57.1) - 2026-12-23

### Fixed

- show the project's homepage on crates.io

## [0.57.0](https://github.com/emu198x/commodore-c64/compare/emu198x-runtime-commodore-c64-v0.56.1...emu198x-runtime-commodore-c64-v0.57.0) - 2026-12-22

### Added

- [**breaking**] recognise ROMs by checksum and move to shell 0.45

## [0.56.1](https://github.com/emu198x/commodore-c64/compare/emu198x-runtime-commodore-c64-v0.56.0...emu198x-runtime-commodore-c64-v0.56.1) - 2026-12-22

### Fixed

- return the VIC-II's last fetch from the C64's open bus

## [0.56.0](https://github.com/emu198x/commodore-c64/compare/emu198x-runtime-commodore-c64-v0.55.0...emu198x-runtime-commodore-c64-v0.56.0) - 2026-12-16

### Fixed

- *(c64)* [**breaking**] let some SID voices survive a quick retrigger at sustain 15

## [0.55.0](https://github.com/emu198x/commodore-c64/compare/emu198x-runtime-commodore-c64-v0.54.2...emu198x-runtime-commodore-c64-v0.55.0) - 2026-12-15

### Fixed

- *(c64)* [**breaking**] silence a SID voice retriggered at sustain 15, as the chip does

## [0.54.2](https://github.com/emu198x/commodore-c64/compare/emu198x-runtime-commodore-c64-v0.54.1...emu198x-runtime-commodore-c64-v0.54.2) - 2026-12-12

### Added

- expose CPU bus activity for deterministic replay

## [0.54.1](https://github.com/emu198x/commodore-c64/compare/emu198x-runtime-commodore-c64-v0.54.0...emu198x-runtime-commodore-c64-v0.54.1) - 2026-12-11

### Dependencies

- updated the following local packages: emu198x-common-commodore-c64, emu198x-common-commodore-c128, emu198x-machine-commodore-c128-ntsc, emu198x-machine-commodore-c128-pal, emu198x-machine-commodore-c64-ntsc-breadbin, emu198x-machine-commodore-c64-pal-breadbin, emu198x-machine-commodore-c64c-ntsc, emu198x-machine-commodore-c64c-pal

## [0.54.0](https://github.com/emu198x/commodore-c64/compare/emu198x-runtime-commodore-c64-v0.53.3...emu198x-runtime-commodore-c64-v0.54.0) - 2026-12-11

### Fixed

- *(c64)* [**breaking**] keep long gaps on a recorded tape instead of corrupting them

### Changed

- First release under the `emu198x-runtime-commodore-c64` name. Until now the crate was
  `runtime-commodore-c64`, versioned with the Emu198x suite and unpublished.

## [0.2.0](https://github.com/emu198x/emu198x/releases/tag/runtime-commodore-c64-v0.2.0) - 2026-06-04

### Added

- *(c64)* light up the disasm debug surface (wire a 6502 DebugTarget)

### Fixed

- *(input)* [**breaking**] number joystick ports by the documented hardware labels

### Other

- *(release)* independent per-machine versioning, baseline 0.2.0
- *(debug)* make the debug-target macros storage-agnostic
- cargo fmt --all across the workspace
- Open Emu198x for public release
- Seam 5 (NES + C64): boot invariant suite extensions
- Seam 2 (NES + C64): host input → controller / joystick routing
- Fix new clippy lints introduced by Rust 1.95.0
- Apply cargo fmt updates from Rust toolchain 1.95.0
- Extend Aztec diagnostic with CPU state + mid-frame VIC sample
- Add Aztec player-select VIC state diagnostic
- Post-track tidy: rustfmt sweep + motorola-68000 doc accuracy
- Close Cov-4: directed tests for the isolated C64 runtime modules
- Extract C64 runtime tests into per-topic integration files
- Split C64 runtime into queries/snapshot/input modules
- Add boot_invariants.rs for the four anchor families
- add native channel controls
- normalize family profile layout and game boy contract
- Format C64 files after workspace fmt
- Tighten 1541 IEC behavior and trace helpers
- Add Bomb Jack C64 disk regression
- Add Aztec Challenge C64 disk regression
- Add C64 joystick input and Bruce Lee disk proofs
- Add Bruce Lee C64 disk start proof
- Fix C64 IEC output polarity for 1541 loads
- Improve 1541 byte-ready timing and tracing
- Fix VIA IFR reads and 1541 track-zero sense
- Add first C64 BASIC disk autoload path
- Mount D64 media into live 1541 path
- Attach live 1541 runtime to C64
- Add C64 D64 container import support
- Add Thing on a Spring C64 start interaction proof
- Add Thing on a Spring C64 tape regression
- Add C64 VIC colour-write trace
- Fix C64 6510 banking and Ghostbusters tape flow
- Add C64 tape trace query surface
- Tighten C64 datasette state and tape queries
- Add second C64 tape software regression
- Strengthen C64 Thinker tape regression
- Add C64 tape autoload and T64 import
- Add C64 datasette TAP path
- Add C64 native verifier shell
- Wire live SID into C64 runtime
- Add C64 host-side program import
- Add C64 snapshots and headless runner
- Add C64 runtime boot detection and frame output
- Bootstrap C64 profile and timing crates
