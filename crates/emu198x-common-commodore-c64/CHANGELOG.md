# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.57.14](https://github.com/emu198x/commodore-c64/compare/emu198x-common-commodore-c64-v0.57.13...emu198x-common-commodore-c64-v0.57.14) - 2027-01-01

### Fixed

- *(c64)* keep the C64's own RAM off the bus under an Ultimax cartridge

## [0.57.13](https://github.com/emu198x/commodore-c64/compare/emu198x-common-commodore-c64-v0.57.12...emu198x-common-commodore-c64-v0.57.13) - 2027-01-01

### Added

- *(c64)* share the power-on RAM pattern

## [0.57.12](https://github.com/emu198x/commodore-c64/compare/emu198x-common-commodore-c64-v0.57.11...emu198x-common-commodore-c64-v0.57.12) - 2027-01-01

### Added

- *(c64)* share the expansion RAM with other machines

## [0.57.11](https://github.com/emu198x/commodore-c64/compare/emu198x-common-commodore-c64-v0.57.10...emu198x-common-commodore-c64-v0.57.11) - 2027-01-01

### Added

- *(iec)* carry the fast serial lines

## [0.57.10](https://github.com/emu198x/commodore-c64/compare/emu198x-common-commodore-c64-v0.57.9...emu198x-common-commodore-c64-v0.57.10) - 2027-01-01

### Added

- *(c64)* share the flash chip with the C128

## [0.57.9](https://github.com/emu198x/commodore-c64/compare/emu198x-common-commodore-c64-v0.57.8...emu198x-common-commodore-c64-v0.57.9) - 2027-01-01

### Added

- *(c64)* share the cartridge port with other boards

## [0.57.8](https://github.com/emu198x/commodore-c64/compare/emu198x-common-commodore-c64-v0.57.7...emu198x-common-commodore-c64-v0.57.8) - 2027-01-01

### Added

- *(c64)* share the control ports with other boards

## [0.57.7](https://github.com/emu198x/commodore-c64/compare/emu198x-common-commodore-c64-v0.57.6...emu198x-common-commodore-c64-v0.57.7) - 2027-01-01

### Added

- *(c64)* offer the memory map rules and program loader to other machines

## [0.57.6](https://github.com/emu198x/commodore-c64/compare/emu198x-common-commodore-c64-v0.57.5...emu198x-common-commodore-c64-v0.57.6) - 2027-01-01

### Fixed

- move, stretch and recolour C64 sprites on the dot the write lands

## [0.57.5](https://github.com/emu198x/commodore-c64/compare/emu198x-common-commodore-c64-v0.57.4...emu198x-common-commodore-c64-v0.57.5) - 2026-12-31

### Fixed

- make RAM expansion transfers take the time a real REU takes
- time paddle and mouse readings as the SID does

### Performance

- stop the C128 hoarding sound, and reuse the C64's audio buffers

## [0.57.4](https://github.com/emu198x/commodore-c64/compare/emu198x-common-commodore-c64-v0.57.3...emu198x-common-commodore-c64-v0.57.4) - 2026-12-30

### Fixed

- *(c64)* leave the tape and disks in place when the computer is reset

## [0.57.3](https://github.com/emu198x/commodore-c64/compare/emu198x-common-commodore-c64-v0.57.2...emu198x-common-commodore-c64-v0.57.3) - 2026-12-28

### Dependencies

- updated the following local packages: emu198x-common-commodore-iec

## [0.57.2](https://github.com/emu198x/commodore-c64/compare/emu198x-common-commodore-c64-v0.57.1...emu198x-common-commodore-c64-v0.57.2) - 2026-12-24

### Added

- give the Commodore tape deck its own crate

## [0.57.1](https://github.com/emu198x/commodore-c64/compare/emu198x-common-commodore-c64-v0.57.0...emu198x-common-commodore-c64-v0.57.1) - 2026-12-23

### Fixed

- import packed programs without damaging them

## [0.57.0](https://github.com/emu198x/commodore-c64/compare/emu198x-common-commodore-c64-v0.56.2...emu198x-common-commodore-c64-v0.57.0) - 2026-12-23

### Added

- [**breaking**] load and save 40-track disks in the 1541 and 1571

## [0.56.2](https://github.com/emu198x/commodore-c64/compare/emu198x-common-commodore-c64-v0.56.1...emu198x-common-commodore-c64-v0.56.2) - 2026-12-23

### Fixed

- show the project's homepage on crates.io

## [0.56.1](https://github.com/emu198x/commodore-c64/compare/emu198x-common-commodore-c64-v0.56.0...emu198x-common-commodore-c64-v0.56.1) - 2026-12-22

### Fixed

- return the VIC-II's last fetch from the C64's open bus

## [0.56.0](https://github.com/emu198x/commodore-c64/compare/emu198x-common-commodore-c64-v0.55.0...emu198x-common-commodore-c64-v0.56.0) - 2026-12-16

### Fixed

- *(c64)* [**breaking**] let some SID voices survive a quick retrigger at sustain 15

## [0.55.0](https://github.com/emu198x/commodore-c64/compare/emu198x-common-commodore-c64-v0.54.2...emu198x-common-commodore-c64-v0.55.0) - 2026-12-15

### Fixed

- *(c64)* [**breaking**] silence a SID voice retriggered at sustain 15, as the chip does

## [0.54.2](https://github.com/emu198x/commodore-c64/compare/emu198x-common-commodore-c64-v0.54.1...emu198x-common-commodore-c64-v0.54.2) - 2026-12-12

### Added

- expose CPU bus activity for deterministic replay

### Fixed

- preserve unwind safety when tracing CPU bus activity

## [0.54.1](https://github.com/emu198x/commodore-c64/compare/emu198x-common-commodore-c64-v0.54.0...emu198x-common-commodore-c64-v0.54.1) - 2026-12-11

### Fixed

- *(c64)* read a cartridge name only up to its first NUL

## [0.54.0](https://github.com/emu198x/commodore-c64/compare/emu198x-common-commodore-c64-v0.53.3...emu198x-common-commodore-c64-v0.54.0) - 2026-12-11

### Fixed

- *(c64)* [**breaking**] keep long gaps on a recorded tape instead of corrupting them

### Changed

- First release under the `emu198x-common-commodore-c64` name. Until now the crate was
  `common-commodore-c64`, versioned with the Emu198x suite and unpublished.

## [0.2.0](https://github.com/emu198x/emu198x/releases/tag/machine-commodore-c64-v0.2.0) - 2026-06-04

### Added

- *(c64)* light up the disasm debug surface (wire a 6502 DebugTarget)

### Other

- *(release)* independent per-machine versioning, baseline 0.2.0
- cargo fmt --all across the workspace
- Open Emu198x for public release
- Seam 3 (NES + C64): serde-skip audit lock + real PAL APU fidelity fix
- C64 Seam 1: VIC-II BA/RDY audit landed
- add native channel controls
- Update test fixtures for 7-cycle 6502 reset + expose reset_phase
- Format C64 files after workspace fmt
- Add C64 joystick input and Bruce Lee disk proofs
- Fix C64 IEC output polarity for 1541 loads
- Fix VIA IFR reads and 1541 track-zero sense
- Wire first C64 and 1541 IEC bus state
- Fix C64 6510 banking and Ghostbusters tape flow
- Add C64 tape trace query surface
- Tighten C64 datasette state and tape queries
- Add C64 datasette TAP path
- Fix C64 keyboard matrix scan orientation
- Wire live SID into C64 runtime
- Add C64 host-side program import
- Add C64 snapshots and headless runner
- Add C64 runtime boot detection and frame output
- Add MOS VIC-II and wire it into C64
- Add MOS 6526 CIA and wire it into C64
- Add MOS 6502 core and C64 CPU loop
- Add C64 machine substrate crate
