# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.55.6](https://github.com/emu198x/commodore-c64/compare/emu198x-machine-commodore-1541-v0.55.5...emu198x-machine-commodore-1541-v0.55.6) - 2027-01-01

### Fixed

- *(1541)* load disks that have no CBM directory

## [0.55.5](https://github.com/emu198x/commodore-c64/compare/emu198x-machine-commodore-1541-v0.55.4...emu198x-machine-commodore-1541-v0.55.5) - 2027-01-01

### Dependencies

- updated the following local packages: emu198x-common-commodore-iec, emu198x-common-commodore-drive-gcr, emu198x-common-commodore-iec-drive

## [0.55.4](https://github.com/emu198x/commodore-c64/compare/emu198x-machine-commodore-1541-v0.55.3...emu198x-machine-commodore-1541-v0.55.4) - 2026-12-30

### Fixed

- *(c64)* leave the tape and disks in place when the computer is reset

## [0.55.3](https://github.com/emu198x/commodore-c64/compare/emu198x-machine-commodore-1541-v0.55.2...emu198x-machine-commodore-1541-v0.55.3) - 2026-12-29

### Performance

- let the C64's disk drives catch up in batches

## [0.55.2](https://github.com/emu198x/commodore-c64/compare/emu198x-machine-commodore-1541-v0.55.1...emu198x-machine-commodore-1541-v0.55.2) - 2026-12-28

### Dependencies

- updated the following local packages: emu198x-common-commodore-iec, emu198x-common-commodore-iec-drive

## [0.55.1](https://github.com/emu198x/commodore-c64/compare/emu198x-machine-commodore-1541-v0.55.0...emu198x-machine-commodore-1541-v0.55.1) - 2026-12-25

### Fixed

- *(drives)* keep what was written to a disk in a save state

## [0.55.0](https://github.com/emu198x/commodore-c64/compare/emu198x-machine-commodore-1541-v0.54.1...emu198x-machine-commodore-1541-v0.55.0) - 2026-12-23

### Added

- [**breaking**] load and save 40-track disks in the 1541 and 1571

## [0.54.1](https://github.com/emu198x/commodore-c64/compare/emu198x-machine-commodore-1541-v0.54.0...emu198x-machine-commodore-1541-v0.54.1) - 2026-12-23

### Fixed

- show the project's homepage on crates.io

## [0.54.0](https://github.com/emu198x/commodore-c64/compare/emu198x-machine-commodore-1541-v0.53.3...emu198x-machine-commodore-1541-v0.54.0) - 2026-12-11

### Fixed

- *(c64)* [**breaking**] keep long gaps on a recorded tape instead of corrupting them

### Changed

- First release under the `emu198x-machine-commodore-1541` name. Until now the crate was
  `machine-commodore-1541`, versioned with the Emu198x suite and unpublished.

## [0.2.0](https://github.com/emu198x/emu198x/releases/tag/machine-commodore-1541-v0.2.0) - 2026-06-04

### Other

- *(release)* independent per-machine versioning, baseline 0.2.0
- Open Emu198x for public release
- Fix more clippy lints from Rust 1.95.0
- Cov-5c wave 2: directed-test passes across five chip crates
- Update test fixtures for 7-cycle 6502 reset + expose reset_phase
- Tighten 1541 IEC behavior and trace helpers
- Tighten 1541 read path timing
- Improve 1541 byte-ready timing and tracing
- Fix VIA IFR reads and 1541 track-zero sense
- Add first C64 BASIC disk autoload path
- Mount D64 media into live 1541 path
- Attach live 1541 runtime to C64
- Wire first C64 and 1541 IEC bus state
- Format VIA and 1541 sources
- Add VIA and 1541 drive substrate
