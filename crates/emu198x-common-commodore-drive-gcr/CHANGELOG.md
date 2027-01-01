# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.55.1](https://github.com/emu198x/commodore-c64/compare/emu198x-common-commodore-drive-gcr-v0.55.0...emu198x-common-commodore-drive-gcr-v0.55.1) - 2027-01-01

### Added

- *(drives)* talk fast serial, and run a 1571 at 2 MHz

## [0.55.0](https://github.com/emu198x/commodore-c64/compare/emu198x-common-commodore-drive-gcr-v0.54.1...emu198x-common-commodore-drive-gcr-v0.55.0) - 2026-12-23

### Added

- [**breaking**] load and save 40-track disks in the 1541 and 1571

## [0.54.1](https://github.com/emu198x/commodore-c64/compare/emu198x-common-commodore-drive-gcr-v0.54.0...emu198x-common-commodore-drive-gcr-v0.54.1) - 2026-12-23

### Fixed

- show the project's homepage on crates.io

## [0.54.0](https://github.com/emu198x/commodore-c64/compare/emu198x-common-commodore-drive-gcr-v0.53.3...emu198x-common-commodore-drive-gcr-v0.54.0) - 2026-12-11

### Fixed

- *(c64)* [**breaking**] keep long gaps on a recorded tape instead of corrupting them

### Changed

- First release under the `emu198x-common-commodore-drive-gcr` name. Until now the crate was
  `common-commodore-drive-gcr`, versioned with the Emu198x suite and unpublished.
