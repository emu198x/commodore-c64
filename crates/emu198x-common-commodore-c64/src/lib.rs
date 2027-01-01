//! Shared C64 engine, peripherals, timing and fixed-board binding.
//!
//! Concrete owners live in the four regional breadbin/C64C machine crates.
//! The original regression suite is family evidence, not board-exclusive evidence.
//!
//! The memory map rules ([`pla`]) and the program loader ([`prg_loader`]) are
//! public because the C128 uses both in C64 mode, and the control ports
//! ([`control_ports`]) and cartridge port ([`cartridge_port`]) because it has
//! the same ones. The flash chip ([`flash040`]) is on cartridges for both.

mod action_replay;
pub mod cartridge_port;
pub mod config;
pub mod control_ports;
mod easyflash;
pub mod expansion_ram;
mod final_cartridge3;
pub mod flash040;
mod freeze_cart;
pub mod keyboard;
pub mod machine;
pub mod memory;
pub mod pla;
mod pots;
pub mod prg_loader;
mod reu;
mod serde_skip_audit;

pub use cartridge_port::{CartridgePort, CartridgePortState};
pub use config::{C64Config, C64Model};
pub use control_ports::ControlPorts;
pub use emu198x_mos_sid_6581::{AudioControls, SidChannel};
pub use expansion_ram::{DmaAccess, ExpansionRam, ExpansionRamState};
pub use keyboard::KeyboardMatrix;
pub use machine::{C64, C64Extras, C64Snapshot};
pub use memory::{C64Memory, MemoryInitError};
pub use pots::PotConversion;

extern crate self as emu198x_common_commodore_c64;
pub mod timing;
pub use timing::{C64Timing, FRAMEBUFFER_WIDTH, TIMING_NTSC_BREADBIN, TIMING_PAL_BREADBIN};
pub mod board;
