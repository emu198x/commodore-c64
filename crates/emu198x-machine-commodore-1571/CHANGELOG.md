# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.55.6](https://github.com/emu198x/commodore-c64/compare/emu198x-machine-commodore-1571-v0.55.5...emu198x-machine-commodore-1571-v0.55.6) - 2027-01-01

### Fixed

- *(1571)* load disks that have no CBM directory

## [0.55.5](https://github.com/emu198x/commodore-c64/compare/emu198x-machine-commodore-1571-v0.55.4...emu198x-machine-commodore-1571-v0.55.5) - 2027-01-01

### Added

- *(drives)* talk fast serial, and run a 1571 at 2 MHz

## [0.55.4](https://github.com/emu198x/commodore-c64/compare/emu198x-machine-commodore-1571-v0.55.3...emu198x-machine-commodore-1571-v0.55.4) - 2026-12-30

### Fixed

- *(c64)* leave the tape and disks in place when the computer is reset

## [0.55.3](https://github.com/emu198x/commodore-c64/compare/emu198x-machine-commodore-1571-v0.55.2...emu198x-machine-commodore-1571-v0.55.3) - 2026-12-29

### Performance

- let the C64's disk drives catch up in batches

## [0.55.2](https://github.com/emu198x/commodore-c64/compare/emu198x-machine-commodore-1571-v0.55.1...emu198x-machine-commodore-1571-v0.55.2) - 2026-12-28

### Dependencies

- updated the following local packages: emu198x-common-commodore-iec, emu198x-common-commodore-iec-drive

## [0.55.1](https://github.com/emu198x/commodore-c64/compare/emu198x-machine-commodore-1571-v0.55.0...emu198x-machine-commodore-1571-v0.55.1) - 2026-12-25

### Fixed

- *(drives)* keep what was written to a disk in a save state

## [0.55.0](https://github.com/emu198x/commodore-c64/compare/emu198x-machine-commodore-1571-v0.54.1...emu198x-machine-commodore-1571-v0.55.0) - 2026-12-23

### Added

- [**breaking**] load and save 40-track disks in the 1541 and 1571

## [0.54.1](https://github.com/emu198x/commodore-c64/compare/emu198x-machine-commodore-1571-v0.54.0...emu198x-machine-commodore-1571-v0.54.1) - 2026-12-23

### Fixed

- show the project's homepage on crates.io

## [0.54.0](https://github.com/emu198x/commodore-c64/compare/emu198x-machine-commodore-1571-v0.53.3...emu198x-machine-commodore-1571-v0.54.0) - 2026-12-11

### Fixed

- *(c64)* [**breaking**] keep long gaps on a recorded tape instead of corrupting them

### Changed

- First release under the `emu198x-machine-commodore-1571` name. Until now the crate was
  `machine-commodore-1571`, versioned with the Emu198x suite and unpublished.
