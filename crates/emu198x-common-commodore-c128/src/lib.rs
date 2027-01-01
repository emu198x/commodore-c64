//! The Commodore 128 in C128 mode, on 40 or 80 columns, and in C64 mode.
//!
//! Two CPUs share one bus. At power-on the Z80 has it and runs its BIOS,
//! which hands the bus to the 8502 by setting the MMU's MCR bit 0; the 8502
//! then runs its reset sequence and boots BASIC 7.0. Around them: the 8722
//! MMU (`mmu`), 128 KB of RAM, the VIC-IIe in its 8564/8566 forms, two 6526
//! CIAs, a SID, the 8563 VDC (`vdc`) for 80 columns, and 2 KB of colour RAM
//! in two banks the 8502's port selects.
//!
//! CIA 2 drives the serial bus as the C64's does, so whoever owns the bus and
//! its drives ticks the machine with [`C128::tick_with_iec_bus`].
//!
//! `GO64`, and the Commodore key held at a reset, go to C64 mode (`c64_mode`):
//! the ROMs set a bit in the MMU, which then leaves the map to the C64's PLA
//! rules until the next reset. The VIC-IIe's two extra registers and the VDC
//! stay within reach, as on a real C128.
//!
//! The control ports are wired as the C64's are, in both modes, and so is
//! RESTORE, which pulls the 8502's NMI line.
//!
//! The cartridge port takes the C64's cartridges. One pulls `/EXROM` or
//! `/GAME` low, the Z80's BIOS sees that in the MMU as it starts, and it goes
//! to C64 mode, where the PLA maps the cartridge as on a C64. The C128's own
//! cartridges pull neither, and the MMU maps them in C128 mode
//! (`function_rom`).
//!
//! The reference is VICE (`src/c128`, `src/vdc`), with the Commodore
//! C-128/C128D Service Manual (1987) for C64 mode, the 2 MHz clock and the fast
//! serial bus. That bus joins CIA 1's serial port to a 1571's or 1581's, and the
//! MMU's FSDIR bit says which end sends.
//!
//! `$D030` bit 0 runs the 8502 at 2 MHz, in both modes. It then has the bus in
//! both halves of each phi2 cycle and the VIC no longer stops it, but memory
//! refresh and accesses to the I/O chips hold it to 1 MHz. See
//! [`C128::tick_first_half`].

mod c64_mode;
mod function_rom;
mod internal_rom;
mod m93c86;
mod mmu;
mod vdc;

pub use c64_mode::C64Mode;
pub use emu198x_commodore_datasette::Datasette;
use emu198x_common_commodore_c64::KeyboardMatrix;
use emu198x_common_commodore_c64::memory::fill_power_on_ram;
use emu198x_common_commodore_c64::pla::{self, Selected};
use emu198x_common_commodore_c64::prg_loader::{self, RamAccess};
use emu198x_common_commodore_c64::{
    C64Timing, CartridgePort, CartridgePortState, ControlPorts, DmaAccess, ExpansionRam,
    PotConversion, TIMING_NTSC_BREADBIN, TIMING_PAL_BREADBIN,
};
use emu198x_common_commodore_iec::IecBus;
use emu198x_mos_6502::M6502;
use emu198x_mos_cia_6526::{Cia6526, CiaModel};
use emu198x_mos_sid_6581::Sid6581;
use emu198x_mos_vic_ii::{Vic, VicMemory, VicModel, VicPhi2Bus};
use emu198x_zilog_z80::BusOp;
pub use emu198x_zilog_z80::Z80;
use format198x_commodore_c64_crt::{CrtSystem, system as crt_system};
use format198x_commodore_c64_tap::{TapSystem, TapVideo, encode_tap, parse_tap};
pub use function_rom::C128Cartridge;
pub use internal_rom::InternalRom;
use mmu::{Mmu, MmuEvent, Target};
use serde::{Deserialize, Serialize};
use vdc::Vdc;

/// The raster line on which the RESTORE key moves. See [`C128::set_restore`].
const RESTORE_LINE: u16 = 100;
const RAM_SIZE: usize = 0x2_0000;
/// Where BASIC 7.0's program text starts, and the pointer to its end.
const BASIC_TEXT_START: u16 = 0x1C01;
const BASIC_TEXT_TOP: u16 = 0x1210;
const AUDIO_SAMPLE_RATE: u32 = 48_000;
/// Z80 half-cycles per phi2 cycle: the C128's Z80 runs at an effective
/// 2 MHz, two T-states for each 1 MHz cycle.
const Z80_HALF_CYCLES_PER_PHI2: u32 = 4;

/// The C128's ROMs, as VICE ships them.
pub struct C128Roms<'a> {
    /// `kernal-318020-05.bin`: 16 KB holding the screen editor, the Z80
    /// BIOS and the KERNAL, for `$C000`, the Z80's `$0000` and `$E000`.
    pub kernal: &'a [u8],
    /// `basiclo-318018-04.bin`: BASIC 7.0 for `$4000-$7FFF`.
    pub basic_lo: &'a [u8],
    /// `basichi-318019-04.bin`: BASIC 7.0 for `$8000-$BFFF`.
    pub basic_hi: &'a [u8],
    /// `chargen-390059-01.bin`: 8 KB, the C64's character set then the
    /// C128's.
    pub chargen: &'a [u8],
}

/// Which television standard the machine was built for. The two differ in
/// the VIC-IIe (8566 or 8564), the crystal and so the phi2 clock, and the
/// mains rate the CIAs' time-of-day clocks count.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum C128Model {
    /// PAL, 312 lines of 63 cycles at 985,248 Hz.
    #[default]
    Pal,
    /// NTSC, 263 lines of 65 cycles at 1,022,727 Hz.
    Ntsc,
}

impl C128Model {
    /// The board timing for this standard.
    #[must_use]
    pub const fn timing(self) -> C64Timing {
        match self {
            Self::Pal => TIMING_PAL_BREADBIN,
            Self::Ntsc => TIMING_NTSC_BREADBIN,
        }
    }

    const fn vic_model(self) -> VicModel {
        match self {
            Self::Pal => VicModel::Pal8566,
            Self::Ntsc => VicModel::Ntsc8564,
        }
    }
}

/// Why a ROM set was refused.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum RomError {
    #[error("{name} is {got} bytes; expected {expected}")]
    WrongSize {
        name: &'static str,
        got: usize,
        expected: usize,
    },
}

fn checked(name: &'static str, rom: &[u8], expected: usize) -> Result<Vec<u8>, RomError> {
    if rom.len() == expected {
        Ok(rom.to_vec())
    } else {
        Err(RomError::WrongSize {
            name,
            got: rom.len(),
            expected,
        })
    }
}

/// RAM, ROMs, colour RAM and the 8502's port: what the CPUs and the VIC read.
#[derive(Clone, Serialize, Deserialize)]
struct Memory {
    ram: Vec<u8>,
    /// BASIC low then high, 32 KB.
    basic: Vec<u8>,
    kernal: Vec<u8>,
    chargen: Vec<u8>,
    /// Two 1 KB banks of 4-bit colour RAM.
    colour: Vec<u8>,
    port_direction: u8,
    port_data: u8,
    /// The MMU's RCR bank for the VIC, copied in each cycle.
    vic_ram_bank: u32,
    /// Left out of the serialised machine, which saves from before C64 mode
    /// share. See [`C128::c64_mode`].
    #[serde(skip)]
    c64_mode: C64Mode,
    /// Left out in the same way. See [`C128::cartridge_state`].
    #[serde(skip)]
    cartridge: CartridgePort,
    /// A C128 cartridge in that port, which is then empty of a C64 one. Left out
    /// in the same way. See [`C128::c128_cartridge`].
    #[serde(skip)]
    c128_cartridge: Option<C128Cartridge>,
    /// The ROM in the internal socket. Left out in the same way. See
    /// [`C128::internal_rom`].
    #[serde(skip)]
    internal_rom: Option<InternalRom>,
    /// GeoRAM or a REU in the cartridge port. Left out in the same way. See
    /// [`C128::expansion_ram`].
    #[serde(skip)]
    expansion: ExpansionRam,
    /// The tape deck. Left out in the same way. See [`C128::datasette`].
    #[serde(skip)]
    datasette: Datasette,
    /// The CAPS LOCK key is down. Left out in the same way.
    #[serde(skip)]
    caps_lock: bool,
}

impl Memory {
    /// The port's pins as the 8502 reads them: its outputs, and the inputs
    /// that are pulled up. Those are the banking lines (bits 0-2), cassette
    /// sense (4) and CAPS LOCK (6), which a key that is down pulls low. The
    /// cassette's write and motor lines (3 and 5) have no pull-up, and bit 7
    /// is not connected (VICE `mem_pla_config_changed`).
    fn port_pins(&self) -> u8 {
        let mut inputs = 0x57;
        if self.datasette.sense_active() {
            inputs &= !0x10;
        }
        if self.caps_lock {
            inputs &= !0x40;
        }
        (self.port_data & self.port_direction) | (inputs & !self.port_direction)
    }

    /// Put the port's motor and write lines on the tape deck. The motor runs
    /// while bit 5 is an output driven low.
    fn refresh_tape_lines(&mut self) {
        let motor = self.port_direction & !self.port_data & 0x20 != 0;
        self.datasette.set_motor_on(motor);
        self.datasette.set_write_line(self.port_pins() & 0x08 != 0);
    }

    /// Port bit 0 picks the colour RAM bank the CPU sees, bit 1 the one the
    /// VIC sees (VICE `mem_update_config`, C128 mode). C64 mode uses those
    /// bits for its ROMs and has only the first bank.
    fn colour_bank_cpu(&self) -> usize {
        if self.port_pins() & 0x01 != 0 || self.c64_mode.active() {
            0
        } else {
            0x400
        }
    }

    fn colour_bank_vic(&self) -> usize {
        if self.port_pins() & 0x02 != 0 || self.c64_mode.active() {
            0
        } else {
            0x400
        }
    }

    /// The C128's own character set, the ROM's second 4 KB, which C128 mode
    /// uses on the international machine (VICE `mem_update_chargen`). C64 mode
    /// uses the C64's, the first 4 KB.
    fn char_rom(&self, offset: u16) -> u8 {
        let set = if self.c64_mode.active() { 0 } else { 0x1000 };
        self.chargen[set + usize::from(offset & 0x0FFF)]
    }
}

impl VicMemory for Memory {
    fn read_vram(&self, addr: u16) -> u8 {
        if self.is_character_rom(addr) {
            return self.char_rom(addr);
        }
        if self.c64_mode.active()
            && let Some(byte) = self.cartridge.vic_read(addr & 0x3FFF)
        {
            return byte;
        }
        self.ram[((self.vic_ram_bank as usize) << 16) | usize::from(addr)]
    }

    /// The character ROM shows at `$1000-$1FFF` of VIC banks 0 and 2, unless
    /// port bit 2 hides it. That bit has no say in C64 mode, but an Ultimax
    /// cartridge has.
    fn is_character_rom(&self, addr: u16) -> bool {
        if self.c64_mode.active() {
            return pla::vic_reads_character_rom(
                self.cartridge.ultimax(),
                (addr >> 14) as u8,
                addr,
            );
        }
        self.port_pins() & 0x04 == 0 && addr & 0x7000 == 0x1000
    }

    fn read_colour(&self, offset: u16) -> u8 {
        self.colour[self.colour_bank_vic() + usize::from(offset & 0x3FF)]
    }
}

/// What the VIC reads while the 8502 runs at 2 MHz and has the bus: the byte the
/// 8502 is moving, whatever address the VIC asks for. This is the garbled
/// picture that BASIC's `FAST` hides by blanking the screen.
///
/// The sources describe the picture but not where each byte of it comes from.
/// Every access in a cycle sees the first half's byte here, and a colour is its
/// low four bits.
struct FastBus<'a> {
    memory: &'a Memory,
    byte: u8,
}

impl VicMemory for FastBus<'_> {
    fn read_vram(&self, _addr: u16) -> u8 {
        self.byte
    }

    fn is_character_rom(&self, addr: u16) -> bool {
        self.memory.is_character_rom(addr)
    }

    fn read_colour(&self, _offset: u16) -> u8 {
        self.byte & 0x0F
    }
}

/// Both banks as they come up, in the C64's pattern.
///
/// That is an inference: we have no reading from a real C128. Its RAM is the
/// same kind of chip as an early C64's, the 64K by 1 4164 (Commodore
/// C-128/C128D Service Manual, 1987, "Random Access Memory").
fn power_on_ram() -> Vec<u8> {
    let mut ram = vec![0; RAM_SIZE];
    fill_power_on_ram(&mut ram);
    ram
}

/// The cycles of a raster line in which the VIC refreshes the RAM, in the first
/// half of each.
const REFRESH_CYCLES: std::ops::RangeInclusive<u8> = 11..=15;

/// A Commodore 128.
#[derive(Clone, Serialize, Deserialize)]
pub struct C128 {
    model: C128Model,
    cpu: M6502,
    z80: Z80,
    mmu: Mmu,
    vic: Vic,
    vdc: Vdc,
    cia1: Cia6526,
    cia2: Cia6526,
    sid: Sid6581,
    memory: Memory,
    keyboard: KeyboardMatrix,
    /// The three extra key rows K0-K2 scanned through `$D02F`: one byte per
    /// line, a set bit for each pressed key on that port B line.
    extra_keys: [u8; 3],
    phi2_cycles: u64,
    frame_count: u64,
    /// Left out of the serialised machine, as [`Memory::c64_mode`] is. See
    /// [`C128::port_state`].
    #[serde(skip)]
    port_state: PortState,
    /// RESTORE is down. It is the host's key, so no save holds it.
    #[serde(skip)]
    restore_key: bool,
    /// RESTORE is pulling the NMI line. It follows the key at [`RESTORE_LINE`].
    #[serde(skip)]
    restore_nmi: bool,
    /// The byte the 8502 moved in the first half of a cycle whose second half is
    /// still to come. Left out in the same way. See [`C128::first_half`].
    #[serde(skip)]
    first_half: Option<u8>,
}

/// The control ports, and the paddle conversion the SID has in progress.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PortState {
    ports: ControlPorts,
    pots: PotConversion,
}

impl C128 {
    /// A PAL C128 with its ROMs, at power-on.
    ///
    /// # Errors
    ///
    /// A ROM of the wrong size.
    pub fn new(roms: &C128Roms<'_>) -> Result<Self, RomError> {
        Self::with_model(roms, C128Model::Pal)
    }

    /// A C128 for one television standard, at power-on. The ROMs are the
    /// same for both: the KERNAL tells them apart by the VIC's line count.
    ///
    /// # Errors
    ///
    /// A ROM of the wrong size.
    pub fn with_model(roms: &C128Roms<'_>, model: C128Model) -> Result<Self, RomError> {
        let mut basic = checked("BASIC low", roms.basic_lo, 0x4000)?;
        basic.extend(checked("BASIC high", roms.basic_hi, 0x4000)?);
        let memory = Memory {
            ram: power_on_ram(),
            basic,
            kernal: checked("KERNAL", roms.kernal, 0x4000)?,
            chargen: checked("character", roms.chargen, 0x2000)?,
            colour: vec![0; 0x800],
            port_direction: 0,
            port_data: 0,
            vic_ram_bank: 0,
            c64_mode: C64Mode::default(),
            cartridge: CartridgePort::default(),
            c128_cartridge: None,
            internal_rom: None,
            expansion: ExpansionRam::default(),
            datasette: Datasette::new(),
            caps_lock: false,
        };
        let timing = model.timing();
        let mut cia1 = Cia6526::new_with_tod(timing.cia_tod_divider);
        cia1.set_model(CiaModel::Mos6526A);
        let mut cia2 = Cia6526::new_with_tod(timing.cia_tod_divider);
        cia2.set_model(CiaModel::Mos6526A);
        // Hold the VIC bank lines high so it starts in bank 0, as the C64
        // board does.
        cia2.write(0x02, 0x03);
        cia2.write(0x00, 0x03);
        let mut vic = Vic::new(model.vic_model());
        vic.set_bank(0);
        let mut cpu = M6502::new();
        cpu.reset();
        let mut machine = Self {
            model,
            cpu,
            z80: Z80::new(),
            mmu: Mmu::new(),
            vic,
            vdc: Vdc::new(timing.cpu_hz),
            cia1,
            cia2,
            sid: Sid6581::new(timing.cpu_hz, AUDIO_SAMPLE_RATE),
            memory,
            keyboard: KeyboardMatrix::new(),
            extra_keys: [0; 3],
            phi2_cycles: 0,
            frame_count: 0,
            port_state: PortState::default(),
            restore_key: false,
            restore_nmi: false,
            first_half: None,
        };
        machine.refresh_keyboard_scan();
        machine.refresh_vic_bank();
        machine.memory.refresh_tape_lines();
        Ok(machine)
    }

    /// Put back what a snapshot cannot carry: the Z80's microcode position.
    pub fn finish_restore(&mut self) {
        self.z80.rehydrate_walker_sequence();
    }

    /// The byte the 8502 moved in the first half of a 2 MHz cycle, if
    /// [`Self::step_instruction`] stopped there. A serialised machine does not
    /// include this, so a save has to carry it as well.
    #[must_use]
    pub const fn first_half(&self) -> Option<u8> {
        self.first_half
    }

    /// Put back a saved [`Self::first_half`].
    pub const fn set_first_half(&mut self, byte: Option<u8>) {
        self.first_half = byte;
    }

    /// The machine's C64 mode: its ROMs, and whether it is in it. A serialised
    /// machine does not include this, so a save has to carry it as well.
    #[must_use]
    pub const fn c64_mode(&self) -> &C64Mode {
        &self.memory.c64_mode
    }

    /// Fit the C64's ROMs, or put back a saved [`Self::c64_mode`].
    ///
    /// # Errors
    ///
    /// A ROM of the wrong size.
    pub fn set_c64_mode(&mut self, mode: C64Mode) -> Result<(), RomError> {
        self.memory.c64_mode = mode.validated()?;
        Ok(())
    }

    /// The control ports' state. A serialised machine does not include this, so
    /// a save has to carry it as well.
    #[must_use]
    pub const fn port_state(&self) -> PortState {
        self.port_state
    }

    /// Put back a saved [`Self::port_state`]. `None` is a save from before the
    /// C128 had control ports: nothing is plugged in, and the conversion in
    /// progress is of open lines.
    pub fn set_port_state(&mut self, state: Option<PortState>) {
        self.port_state = state.unwrap_or_else(|| {
            let ports = ControlPorts::default();
            PortState {
                ports,
                pots: ports.steady_pots(self.phi2_cycles, &self.cia1),
            }
        });
        self.refresh_keyboard_scan();
    }

    /// The cartridge port's state, with the cartridge in it. A serialised
    /// machine does not include this, so a save has to carry it as well.
    #[must_use]
    pub fn cartridge_state(&self) -> CartridgePortState {
        self.memory.cartridge.state()
    }

    /// Put back a saved [`Self::cartridge_state`].
    ///
    /// # Errors
    ///
    /// A cartridge ROM bank of the wrong size.
    pub fn set_cartridge_state(&mut self, state: CartridgePortState) -> Result<(), String> {
        self.memory.cartridge = CartridgePort::from_state(state)?;
        Ok(())
    }

    /// The C128 cartridge in the port, if that is what is in it. A serialised
    /// machine does not include this, so a save has to carry it as well.
    #[must_use]
    pub const fn c128_cartridge(&self) -> Option<&C128Cartridge> {
        self.memory.c128_cartridge.as_ref()
    }

    /// Put back a saved [`Self::c128_cartridge`]. One takes the place of a C64
    /// cartridge in the port.
    pub fn set_c128_cartridge(&mut self, cartridge: Option<C128Cartridge>) {
        if cartridge.is_some() {
            self.memory.cartridge.remove();
        }
        self.memory.c128_cartridge = cartridge;
    }

    /// Plug in a cartridge, for the C64 or the C128, in place of whatever was in
    /// the port. The machine only looks for one as it starts, so reset it
    /// afterwards.
    ///
    /// # Errors
    ///
    /// The image is malformed or of a type not modelled. The port is then left
    /// as it was.
    pub fn insert_cartridge(&mut self, image: &[u8]) -> Result<(), String> {
        if crt_system(image) == Some(CrtSystem::C64) {
            self.memory.cartridge.insert_crt(image)?;
            self.memory.c128_cartridge = None;
        } else {
            self.set_c128_cartridge(Some(C128Cartridge::from_image(image)?));
        }
        Ok(())
    }

    /// Unplug whatever is in the cartridge port.
    pub fn remove_cartridge(&mut self) {
        self.memory.cartridge.remove();
        self.memory.c128_cartridge = None;
    }

    /// The ROM in the internal function ROM socket, if one is fitted. A
    /// serialised machine does not include this, so a save has to carry it as
    /// well.
    #[must_use]
    pub const fn internal_rom(&self) -> Option<&InternalRom> {
        self.memory.internal_rom.as_ref()
    }

    /// Fit a ROM in the internal socket, or empty it. The KERNAL only looks for
    /// one as it starts, so reset the machine afterwards.
    pub fn set_internal_rom(&mut self, rom: Option<InternalRom>) {
        self.memory.internal_rom = rom;
    }

    /// The expansion RAM in the cartridge port, if any. A serialised machine does
    /// not include this, so a save has to carry it as well.
    #[must_use]
    pub const fn expansion_ram(&self) -> &ExpansionRam {
        &self.memory.expansion
    }

    /// The expansion RAM in the cartridge port, to plug a unit in or put back a
    /// saved one.
    pub const fn expansion_ram_mut(&mut self) -> &mut ExpansionRam {
        &mut self.memory.expansion
    }

    /// Press the cartridge's button. Returns `false` when it has none.
    pub fn press_freeze(&mut self) -> bool {
        match &mut self.memory.c128_cartridge {
            Some(cartridge) => cartridge.press_freeze(),
            None => self.memory.cartridge.press_freeze(),
        }
    }

    /// The cartridge port as a C64 cartridge uses it. [`Self::insert_cartridge`]
    /// and [`Self::remove_cartridge`] are for either machine's.
    pub fn cartridge_port_mut(&mut self) -> &mut CartridgePort {
        &mut self.memory.cartridge
    }

    /// What is plugged into the control ports.
    pub fn control_ports_mut(&mut self) -> &mut ControlPorts {
        &mut self.port_state.ports
    }

    /// Hold the RESTORE key down or let it up. It is not on the keyboard
    /// matrix: it pulls the 8502's NMI line, as CIA 2 does, and the CPU takes
    /// one interrupt as it goes down.
    ///
    /// The key moves when the beam next reaches line 100. Scripts deliver keys
    /// between frames, which on an NTSC machine is always while the C128
    /// KERNAL scans the keyboard. Its NMI handler cannot see RUN/STOP then, so
    /// RUN/STOP and RESTORE would never work together from a script.
    pub fn set_restore(&mut self, down: bool) {
        self.restore_key = down;
    }

    /// The television standard this machine was built for.
    #[must_use]
    pub const fn model(&self) -> C128Model {
        self.model
    }

    /// The board timing: clock, lines and cycles per line.
    #[must_use]
    pub const fn timing(&self) -> C64Timing {
        self.model.timing()
    }

    /// The 8502.
    #[must_use]
    pub fn cpu(&self) -> &M6502 {
        &self.cpu
    }

    /// The 8502, mutably, for debuggers.
    pub fn cpu_mut(&mut self) -> &mut M6502 {
        &mut self.cpu
    }

    /// The VIC-IIe.
    #[must_use]
    pub const fn vic(&self) -> &Vic {
        &self.vic
    }

    /// CIA 1: keyboard and joysticks.
    #[must_use]
    pub const fn cia1(&self) -> &Cia6526 {
        &self.cia1
    }

    /// CIA 2: the VIC bank, the serial bus and the user port.
    #[must_use]
    pub const fn cia2(&self) -> &Cia6526 {
        &self.cia2
    }

    /// One VIC register as a debugger sees it, without side effects.
    #[must_use]
    pub fn vic_register(&self, index: u8) -> u8 {
        self.vic.peek(index & 0x3F)
    }

    /// The beam's raster line.
    #[must_use]
    pub fn raster_line(&self) -> u16 {
        self.vic.raster_line()
    }

    /// The cycle within the raster line.
    #[must_use]
    pub fn cycle_in_line(&self) -> u8 {
        self.vic.raster_cycle()
    }

    /// The SID's output sample rate, in Hz.
    #[must_use]
    pub const fn audio_sample_rate(&self) -> u32 {
        AUDIO_SAMPLE_RATE
    }

    /// Run until the 8502 has finished one whole instruction, and return the
    /// phi2 cycles that took. While the Z80 has the bus the 8502 does not
    /// move, so the step gives up after 1024 cycles rather than wait, not
    /// counting those in which a REU transfer holds it.
    ///
    /// At 2 MHz an instruction can end half-way through a cycle. The step stops
    /// there, and the next [`Self::tick`] runs the other half.
    pub fn step_instruction(&mut self) -> u64 {
        let start = self.phi2_cycles;
        let mut cap = start + 1024;
        for boundary in [true, false] {
            while self.cpu.instruction_complete() == boundary && self.phi2_cycles < cap {
                cap += u64::from(self.memory.expansion.dma_active());
                self.half_tick();
            }
        }
        self.phi2_cycles - start
    }

    /// The Z80.
    #[must_use]
    pub fn z80(&self) -> &Z80 {
        &self.z80
    }

    /// Whether the 8502 has the bus.
    #[must_use]
    pub fn running_8502(&self) -> bool {
        self.mmu.cpu_8502()
    }

    /// The keyboard matrix shared with the C64.
    pub fn keyboard_mut(&mut self) -> &mut KeyboardMatrix {
        &mut self.keyboard
    }

    /// Hold the 40/80 DISPLAY key down (80 columns) or let it up (40).
    pub fn set_80_column_key(&mut self, down: bool) {
        self.mmu.set_80_column_key(down);
    }

    /// Lock the CAPS LOCK key down, or let it up.
    pub fn set_caps_lock(&mut self, down: bool) {
        self.memory.caps_lock = down;
    }

    /// Whether the CAPS LOCK key is down. A serialised machine does not include
    /// this, so a save has to carry it as well.
    #[must_use]
    pub const fn caps_lock(&self) -> bool {
        self.memory.caps_lock
    }

    /// Press or let up one of the keys a C64 does not have, on line K0-K2
    /// (`line` 0-2) and CIA 1 port B's `column`. The VIC-IIe scans them through
    /// `$D02F`.
    pub fn set_extra_key(&mut self, line: u8, column: u8, pressed: bool) {
        let Some(keys) = self.extra_keys.get_mut(usize::from(line)) else {
            return;
        };
        let bit = 1_u8.checked_shl(column.into()).unwrap_or(0);
        if pressed {
            *keys |= bit;
        } else {
            *keys &= !bit;
        }
    }

    /// The tape deck, with the tape in it. A serialised machine does not include
    /// this, so a save has to carry it as well.
    #[must_use]
    pub const fn datasette(&self) -> &Datasette {
        &self.memory.datasette
    }

    /// Plug in `datasette` in place of the tape deck. The machine's motor and
    /// write lines take effect on it at once.
    pub fn connect_datasette(&mut self, datasette: Datasette) {
        self.memory.datasette = datasette;
        self.memory.refresh_tape_lines();
    }

    /// Put a `.tap` image in the tape deck, at its start. The C128 reads the
    /// C64's tapes.
    ///
    /// # Errors
    ///
    /// The image is malformed, or for a machine other than the C64.
    pub fn load_tap_bytes(&mut self, bytes: &[u8]) -> Result<(), String> {
        let tape = parse_tap(bytes).map_err(|reason| reason.to_string())?;
        if tape.system != TapSystem::C64 {
            return Err(format!(
                "expected a C64 or C128 TAP image, found {:?}",
                tape.system
            ));
        }
        self.memory.datasette.load_tap(tape);
        Ok(())
    }

    /// Put in a blank tape that `SAVE` records on.
    pub fn insert_blank_writable_tape(&mut self) {
        let video = match self.model {
            C128Model::Pal => TapVideo::Pal,
            C128Model::Ntsc => TapVideo::Ntsc,
        };
        self.memory
            .datasette
            .insert_blank_writable_tape(TapSystem::C64, video);
    }

    /// The tape `SAVE` has recorded, as a `.tap` image, or `None` without a
    /// writable tape.
    ///
    /// # Errors
    ///
    /// A pulse that does not fit the format.
    pub fn flush_tape_image(&self) -> Result<Option<Vec<u8>>, String> {
        self.memory
            .datasette
            .recorded_tap_image()
            .map(encode_tap)
            .transpose()
            .map_err(|err| format!("cannot write the recorded tape: {err}"))
    }

    /// Press PLAY on the tape deck, or RECORD and PLAY for a blank tape.
    pub fn play_tape(&mut self) {
        self.memory.datasette.play();
    }

    /// Press STOP on the tape deck. The tape stays where it is.
    pub fn stop_tape(&mut self) {
        self.memory.datasette.stop();
    }

    /// Hold the keys that are down on `previous`, the machine this one
    /// replaces at a reset, and leave its control ports as they are. The
    /// KERNAL looks at the 40/80 and Commodore keys as it starts.
    pub fn keep_keys(&mut self, previous: &Self) {
        self.keyboard = previous.keyboard.clone();
        self.extra_keys = previous.extra_keys;
        self.memory.caps_lock = previous.memory.caps_lock;
        self.mmu.set_80_column_key(previous.mmu.key_80_columns());
        self.port_state.ports = previous.port_state.ports;
        self.refresh_keyboard_scan();
    }

    /// The VIC-II's picture.
    #[must_use]
    pub fn framebuffer(&self) -> &[u32] {
        self.vic.framebuffer()
    }

    /// The 8563 VDC's 80-column picture, [`Self::VDC_WIDTH`] by
    /// [`Self::VDC_HEIGHT`].
    #[must_use]
    pub fn vdc_framebuffer(&self) -> &[u32] {
        self.vdc.framebuffer()
    }

    /// The VDC picture's width in pixels.
    pub const VDC_WIDTH: usize = vdc::VDC_FB_WIDTH;
    /// The VDC picture's height in lines.
    pub const VDC_HEIGHT: usize = vdc::VDC_FB_HEIGHT;

    /// The 8563's video RAM.
    #[must_use]
    pub fn vdc_ram(&self) -> &[u8] {
        self.vdc.vram()
    }

    /// Drain the SID's samples.
    pub fn take_audio_buffer(&mut self) -> Vec<f32> {
        self.sid.take_buffer()
    }

    /// Move the SID's mixed samples into `out`, replacing its contents, and
    /// discard the per-voice samples generated beside them. Both sides keep
    /// their allocations.
    pub fn drain_audio_into(&mut self, out: &mut Vec<f32>) {
        self.sid.drain_buffer_into(out);
    }

    /// Phi2 cycles since power-on.
    #[must_use]
    pub fn phi2_cycles(&self) -> u64 {
        self.phi2_cycles
    }

    /// Frames completed since power-on.
    #[must_use]
    pub fn frame_count(&self) -> u64 {
        self.frame_count
    }

    /// RAM by its 17-bit address: bank 1 is `0x1_0000` up.
    #[must_use]
    pub fn ram(&self, address: u32) -> u8 {
        self.memory.ram[address as usize % RAM_SIZE]
    }

    /// What the 8502 would read at `addr`, without side effects.
    #[must_use]
    pub fn peek(&self, addr: u16) -> u8 {
        match addr {
            0 => self.memory.port_direction,
            1 => self.memory.port_pins(),
            _ => match self.target_8502(addr) {
                Target::Io => self.io_peek(addr),
                target => self.read_target(target),
            },
        }
    }

    /// A debugger write to what the 8502 sees at `addr`. It lands in the RAM
    /// under any ROM or I/O, or that an Ultimax cartridge hides, so it never
    /// sets off a chip; an MMU register at `$FF00-$FF04` is written, since that
    /// is all the address holds.
    pub fn poke(&mut self, addr: u16, value: u8) {
        match self.target_8502(addr) {
            Target::MmuMirror(index) => self.mmu.write_mirror(index, value),
            target => self.write_ram_under(target, addr, value),
        }
    }

    /// Put a PRG file's bytes into bank 0 RAM at the address its first two
    /// bytes give, and return that address. A program loaded at `$1C01`, the
    /// start of BASIC 7.0's text, also moves BASIC's end-of-program pointer
    /// at `$1210` to follow it, so `LIST` and `RUN` see it.
    ///
    /// In C64 mode it loads as on a C64, whose BASIC text starts at `$0801`.
    ///
    /// # Errors
    ///
    /// A file shorter than its two-byte header, or one running past `$FFFF`.
    pub fn load_prg(&mut self, data: &[u8]) -> Result<u16, String> {
        if self.memory.c64_mode.active() {
            return prg_loader::load_prg(self, data);
        }
        let [lo, hi, body @ ..] = data else {
            return Err("PRG file is shorter than its two-byte load address".to_owned());
        };
        let start = u16::from_le_bytes([*lo, *hi]);
        let end = usize::from(start) + body.len();
        if end > 0x1_0000 {
            return Err(format!(
                "PRG of {} bytes at ${start:04X} runs past $FFFF",
                body.len()
            ));
        }
        self.memory.ram[usize::from(start)..end].copy_from_slice(body);
        if start == BASIC_TEXT_START {
            let [end_lo, end_hi] = (end as u16).to_le_bytes();
            self.memory.ram[usize::from(BASIC_TEXT_TOP)] = end_lo;
            self.memory.ram[usize::from(BASIC_TEXT_TOP) + 1] = end_hi;
        }
        Ok(start)
    }

    /// The screen code `offset` characters into the 40-column screen the VIC is
    /// showing, or into BASIC's at `$0400` while it shows a bitmap.
    #[must_use]
    pub fn screen_code(&self, offset: u16) -> u8 {
        if self.vic.peek(0x11) & 0x20 != 0 {
            return self.memory.ram[0x0400 + usize::from(offset)];
        }
        let matrix = u16::from(self.vic.peek(0x18) >> 4) << 10;
        let addr = (u16::from(self.vic.bank()) << 14) | matrix | offset;
        self.memory.ram[((self.memory.vic_ram_bank as usize) << 16) | usize::from(addr)]
    }

    /// The 40-column screen as text: 25 lines, with screen codes turned into
    /// ASCII where they have one.
    #[must_use]
    pub fn screen_text(&self) -> Vec<String> {
        (0..25)
            .map(|row| {
                (0..40)
                    .map(|col| screen_code_char(self.screen_code(row * 40 + col)))
                    .collect::<String>()
                    .trim_end()
                    .to_owned()
            })
            .collect()
    }

    /// Run to the end of the next frame and return the cycles it took.
    pub fn run_frame(&mut self) -> u64 {
        let start = self.phi2_cycles;
        while !self.tick() {}
        self.phi2_cycles - start
    }

    /// The 8502's extra access at 2 MHz, in the first half of the cycle, if it
    /// gets one.
    ///
    /// It gets none while the VIC refreshes the RAM. Nor does it when it is at an
    /// I/O chip, all of which run at 1 MHz: the VIC stretches its clock, and the
    /// access is made in the second half (Commodore C-128/C128D Service Manual,
    /// 1987, "Clock Stretching" and "2 MHz Operation").
    fn tick_first_half(&mut self) {
        if self.first_half.is_some()
            || !self.vic.fast_mode()
            || !self.mmu.cpu_8502()
            || self.memory.expansion.dma_active()
            || REFRESH_CYCLES.contains(&self.vic.raster_cycle())
        {
            return;
        }
        let addr = self.cpu.addr;
        if addr > 1 && matches!(self.target_8502(addr), Target::Io) {
            return;
        }
        self.cpu.rdy = true;
        self.first_half = Some(self.access_8502());
        self.cpu.tick();
    }

    /// Make the access the 8502 has on its pins, and return its byte.
    fn access_8502(&mut self) -> u8 {
        if self.cpu.rw {
            self.cpu.data_in = self.read_8502(self.cpu.addr);
            self.cpu.data_in
        } else {
            self.write_8502(self.cpu.addr, self.cpu.data);
            self.cpu.data
        }
    }

    /// Run until the 8502 may have reached an instruction boundary: half a cycle
    /// at 2 MHz, or a whole one.
    fn half_tick(&mut self) {
        let waiting = self.first_half.is_some();
        self.tick_first_half();
        if waiting || self.first_half.is_none() {
            self.tick();
        }
    }

    /// One phi2 cycle, or the rest of one that [`Self::step_instruction`] left
    /// half-way. Returns `true` when it finished a frame.
    pub fn tick(&mut self) -> bool {
        self.phi2_cycles += 1;
        let fast = self.vic.fast_mode() && self.mmu.cpu_8502();
        self.tick_first_half();
        let first_half = self.first_half.take();
        self.memory.vic_ram_bank = self.mmu.vic_bank();
        let phi2_bus = VicPhi2Bus {
            cpu_data: match self.memory.expansion.next_dma_access() {
                Some(DmaAccess::Read(addr)) => self.dma_peek(addr),
                Some(DmaAccess::Write(_, value)) => value,
                Some(DmaAccess::None) => 0xFF,
                None if self.cpu.rw => self.peek(self.cpu.addr),
                None => self.cpu.data,
            },
        };
        if fast && !REFRESH_CYCLES.contains(&self.vic.raster_cycle()) {
            let bus = FastBus {
                memory: &self.memory,
                byte: first_half.unwrap_or(phi2_bus.cpu_data),
            };
            self.vic.tick(&bus, phi2_bus);
        } else {
            self.vic.tick(&self.memory, phi2_bus);
        }
        self.vdc.tick();
        self.cia1.flag = !self.memory.datasette.advance_phi2_cycle();
        self.refresh_keyboard_scan();
        self.cia1.tick();
        self.cia2.tick();
        self.port_state.ports.tick_pots(
            &mut self.port_state.pots,
            self.phi2_cycles,
            &self.cia1,
            &mut self.sid,
        );
        self.refresh_vic_bank();
        if self.restore_nmi != self.restore_key && self.vic.raster_line() == RESTORE_LINE {
            self.restore_nmi = self.restore_key;
        }
        if fast {
            self.memory.expansion.ba_is_high();
        } else {
            self.memory.expansion.watch_ba(&self.vic);
        }
        let irq = self.vic.irq || self.cia1.irq || self.memory.expansion.irq();
        let dma = self.memory.expansion.dma_active();
        if dma {
            self.tick_dma(!fast && self.vic.aec_is_low());
        }
        if self.mmu.cpu_8502() {
            self.cpu.irq = irq;
            self.cpu.nmi = self.cia2.irq
                || self.restore_nmi
                || self.memory.cartridge.nmi()
                || self
                    .memory
                    .c128_cartridge
                    .as_ref()
                    .is_some_and(C128Cartridge::nmi);
            self.cpu.rdy = !(dma || self.vic.ba_low && !fast) || !self.cpu.rw;
            if self.cpu.rdy {
                // A transfer takes the 8502 off the bus at once, but it stops
                // only at a read. A write it still has to make goes nowhere.
                if !dma {
                    self.access_8502();
                }
                self.cpu.tick();
            }
        } else if !dma && !self.vic.ba_low {
            // The VIC's DMA stops the Z80's clock as well as the 8502's.
            self.z80.irq = irq;
            for _ in 0..Z80_HALF_CYCLES_PER_PHI2 {
                self.z80.tick();
                self.z80_bus();
                if self.mmu.cpu_8502() || self.memory.expansion.dma_active() {
                    break;
                }
            }
        }
        let low = self
            .port_state
            .ports
            .light_pen_line_low(&self.keyboard, &self.cia1);
        self.vic.set_light_pen_line(low);
        self.sid.tick();
        self.memory.cartridge.tick();
        if let Some(cartridge) = &mut self.memory.c128_cartridge {
            cartridge.tick();
        }
        if self.vic.take_frame_complete() {
            self.frame_count += 1;
            self.port_state.ports.start_mouse_frame();
            return true;
        }
        false
    }

    /// One phi2 cycle with drives on the serial bus. Returns `true` when it
    /// finished a frame.
    pub fn tick_with_iec_bus(&mut self, bus: &mut IecBus) -> bool {
        self.read_serial_lines(bus);
        let before = (self.serial_outputs(), self.fast_serial_outputs());
        let frame_complete = self.tick();
        if (self.serial_outputs(), self.fast_serial_outputs()) != before {
            self.sync_iec_bus(bus);
        }
        frame_complete
    }

    /// Whether the next cycle may read or drive the serial bus, or finish a
    /// frame, so that drives which have fallen behind must catch up first.
    #[must_use]
    pub fn needs_serial_bus(&self) -> bool {
        // The Z80 can reach a new address within the cycle, and has the bus
        // only while the machine starts up. So can the 8502 at 2 MHz.
        !self.mmu.cpu_8502()
            || self.vic.fast_mode()
            || (0xDD00..=0xDDFF).contains(&self.cpu.addr)
            // A REU transfer can reach the chips as the CPU can.
            || self.memory.expansion.dma_active()
            || self.needs_fast_serial_lines()
            || (self.vic.raster_line() + 1 == self.vic.model().lines_per_frame()
                && self.vic.raster_cycle() + 1 == self.vic.model().cycles_per_line())
    }

    /// Whether CIA 1's serial port is listening to the fast serial lines, which
    /// it does by itself whatever the CPU is doing.
    #[must_use]
    pub fn hears_fast_serial(&self) -> bool {
        !self.mmu.fast_serial_out()
    }

    /// Whether the fast serial lines matter to the next cycle: CIA 1 is sending
    /// on them, or the computer may notice what it has received. It can read
    /// SDR or the interrupts, be interrupted, or have a timer counting CNT.
    fn needs_fast_serial_lines(&self) -> bool {
        const SERIAL_OUTPUT: u8 = 0x40;
        const COUNTS_CNT: u8 = 0x20;
        if self.mmu.fast_serial_out() {
            return self.cia1.cra() & SERIAL_OUTPUT != 0;
        }
        (self.cpu.addr & 0xFF0E == 0xDC0C)
            || self.cia1.icr_mask() & 0x08 != 0
            || (self.cia1.cra() | self.cia1.crb()) & COUNTS_CNT != 0
    }

    /// Put the computer's serial outputs on the bus and read its lines back. Safe to
    /// repeat: it changes nothing once the two agree.
    pub fn sync_iec_bus(&mut self, bus: &mut IecBus) {
        bus.write_cpu_port_a(self.serial_outputs());
        let (srq, data) = self.fast_serial_outputs();
        bus.write_cpu_fast_lines(srq, data);
        self.read_serial_lines(bus);
    }

    fn read_serial_lines(&mut self, bus: &IecBus) {
        self.cia2.pa_in = (self.cia2.pa_in & 0x3F) | (bus.cpu_port() & 0xC0);
        // CIA 1's serial port sees only itself while it is the sender.
        let listening = !self.mmu.fast_serial_out();
        self.cia1.cnt_in = !listening || bus.fast_srq_high();
        self.cia1.sp_in = !listening || bus.fast_data_high();
    }

    /// The levels CIA 1's CNT and SP put on SRQ and the fast serial data. The
    /// MMU's FSDIR turns the buffers between them (*C-128/C128D Service
    /// Manual*, Commodore, 1987, "The Fast Serial Bus").
    fn fast_serial_outputs(&self) -> (bool, bool) {
        if self.mmu.fast_serial_out() {
            (self.cia1.cnt_line(), self.cia1.sp_line())
        } else {
            (true, true)
        }
    }

    /// The serial lines CIA 2 pulls low, as [`IecBus::write_cpu_port_a`] takes
    /// them. The outputs go through open-collector inverters, so only a pin
    /// driven high pulls its line low.
    fn serial_outputs(&self) -> u8 {
        !(self.cia2.port_a_latch() & self.cia2.ddr_a())
    }

    fn z80_bus(&mut self) {
        match self.z80.bus_request() {
            Some(BusOp::MemRead) => {
                let target = self.mmu.target_z80(self.z80.addr, false);
                self.z80.data_in = self.read_target(target);
            }
            Some(BusOp::MemWrite) => {
                let (addr, value) = (self.z80.addr, self.z80.data);
                match self.mmu.target_z80(addr, true) {
                    Target::MmuMirror(index) => self.mmu.write_mirror(index, value),
                    Target::ColourRam(offset) => self.write_colour(offset, value),
                    target => self.write_ram_under(target, addr, value),
                }
                if addr == 0xFF00 {
                    self.memory.expansion.ff00_write();
                }
            }
            // The Z80 reaches the chips with IN and OUT at $D000-$DFFF.
            Some(BusOp::IoRead) => {
                let port = self.z80.addr;
                self.z80.data_in = if (0xD000..=0xDFFF).contains(&port) {
                    self.io_read(port)
                } else {
                    0xFF
                };
            }
            Some(BusOp::IoWrite) => {
                let (port, value) = (self.z80.addr, self.z80.data);
                if (0xD000..=0xDFFF).contains(&port) {
                    self.io_write(port, value);
                }
            }
            Some(BusOp::IntAck) => self.z80.data_in = 0xFF,
            None => {}
        }
    }

    /// Where an 8502 access lands: the MMU decides in C128 mode and the C64's
    /// PLA in C64 mode, where `$FF00-$FF04` are ordinary addresses.
    fn target_8502(&self, addr: u16) -> Target {
        if !self.memory.c64_mode.active() {
            return self.mmu.target_8502(addr);
        }
        let port = self.memory.port_pins();
        if let Some(byte) = self.memory.cartridge.rom_read(addr, port) {
            return Target::Cartridge(byte);
        }
        match pla::select(port, self.memory.cartridge.ultimax(), addr) {
            Selected::Ram if self.ram_hidden(addr) => Target::OpenBus,
            Selected::Ram => Target::Ram(self.mmu.ram_address(addr)),
            Selected::Basic => Target::C64Basic(addr - 0xA000),
            Selected::CharacterRom => Target::CharRom(addr - 0xD000),
            Selected::Io => Target::Io,
            Selected::Kernal => Target::C64Kernal(addr - 0xE000),
        }
    }

    /// Whether a C64 cartridge in Ultimax mode keeps the RAM at `addr` off the
    /// bus, for reads and writes alike. The PLA does the same for the 8502 and
    /// a REU transfer, and at either clock speed.
    fn ram_hidden(&self, addr: u16) -> bool {
        self.memory.c64_mode.active() && !pla::ram_answers(self.memory.cartridge.ultimax(), addr)
    }

    fn read_8502(&mut self, addr: u16) -> u8 {
        match addr {
            0 => self.memory.port_direction,
            1 => self.memory.port_pins(),
            _ => match self.target_8502(addr) {
                Target::Io => self.io_read(addr),
                target => self.read_target(target),
            },
        }
    }

    fn write_8502(&mut self, addr: u16, value: u8) {
        match addr {
            // The port's registers, with the RAM under them written too.
            0 => self.memory.port_direction = value,
            1 => self.memory.port_data = value,
            _ => {}
        }
        if addr < 2 {
            self.memory.refresh_tape_lines();
        }
        if self.memory.c64_mode.active() {
            let port = self.memory.port_pins();
            self.memory.cartridge.rom_write(addr, port, value);
        }
        match self.target_8502(addr) {
            Target::Io => self.io_write(addr, value),
            Target::MmuMirror(index) => self.mmu.write_mirror(index, value),
            target => {
                if let Target::ExternalFunctionRom(addr) = target
                    && let Some(cartridge) = &mut self.memory.c128_cartridge
                {
                    cartridge.rom_write(addr, value);
                }
                if !self.ram_hidden(addr) {
                    self.write_ram_under(target, addr, value);
                }
            }
        }
        if addr == 0xFF00 {
            self.memory.expansion.ff00_write();
        }
    }

    /// Run a cycle of the REU transfer that is holding the CPU. `aec_low` is
    /// whether the VIC has taken the bus.
    fn tick_dma(&mut self, aec_low: bool) {
        let Some(access) = self.memory.expansion.begin_dma_cycle(aec_low) else {
            return;
        };
        let data = match access {
            DmaAccess::None => 0xFF,
            DmaAccess::Read(addr) => match self.target_dma(addr) {
                Target::Io => self.io_read(addr),
                target => self.read_target(target),
            },
            DmaAccess::Write(addr, value) => {
                match self.target_dma(addr) {
                    Target::Io => self.io_write(addr, value),
                    _ if self.ram_hidden(addr) => {}
                    _ => {
                        let address = self.mmu.dma_ram_address(addr);
                        self.memory.ram[address as usize] = value;
                    }
                }
                value
            }
        };
        self.memory.expansion.finish_dma_access(data);
    }

    /// What a REU transfer would read at `addr`, without side effects.
    fn dma_peek(&self, addr: u16) -> u8 {
        match self.target_dma(addr) {
            Target::Io => self.io_peek(addr),
            target => self.read_target(target),
        }
    }

    /// Where an access from the expansion port lands. Addresses 0 and 1 are
    /// RAM: the port is inside the 8502.
    fn target_dma(&self, addr: u16) -> Target {
        let ram = Target::Ram(self.mmu.dma_ram_address(addr));
        if addr < 2 {
            return ram;
        }
        if !self.memory.c64_mode.active() {
            return match (self.mmu.target_dma(addr), addr >> 8) {
                // The MMU's registers don't answer, so nothing does.
                (Target::Io, 0xD5) => Target::OpenBus,
                (target, _) => target,
            };
        }
        match self.target_8502(addr) {
            Target::Ram(_) => ram,
            target => target,
        }
    }

    /// Read whatever `target` names. I/O goes through [`Self::io_read`].
    fn read_target(&self, target: Target) -> u8 {
        let memory = &self.memory;
        match target {
            Target::Ram(address) => memory.ram[address as usize],
            Target::Basic(offset) => memory.basic[usize::from(offset)],
            Target::Editor(offset) => memory.kernal[usize::from(offset)],
            Target::Z80Bios(offset) => memory.kernal[0x1000 + usize::from(offset)],
            Target::Kernal(offset) => {
                let cartridge = memory.c128_cartridge.as_ref();
                match cartridge.and_then(C128Cartridge::nmi_vector_byte) {
                    Some(byte) if matches!(offset, 0x1FFA | 0x1FFB) => byte,
                    _ => memory.kernal[0x2000 + usize::from(offset)],
                }
            }
            Target::CharRom(offset) => memory.char_rom(offset),
            Target::ColourRam(offset) => {
                memory.colour[memory.colour_bank_cpu() + usize::from(offset & 0x3FF)]
            }
            Target::MmuMirror(index) => self.mmu.read_mirror(index),
            Target::C64Basic(offset) => memory.c64_mode.basic(offset),
            Target::C64Kernal(offset) => memory.c64_mode.kernal(offset),
            Target::Cartridge(byte) => byte,
            // With nothing there, the CPU reads the byte the VIC fetched in the
            // Phi1 half of this cycle.
            Target::ExternalFunctionRom(addr) => memory
                .c128_cartridge
                .as_ref()
                .and_then(|cartridge| cartridge.rom_read(addr))
                .unwrap_or_else(|| self.vic.phi1_data()),
            Target::InternalFunctionRom(addr) => memory
                .internal_rom
                .as_ref()
                .map_or_else(|| self.vic.phi1_data(), |rom| rom.read(addr)),
            Target::OpenBus => self.vic.phi1_data(),
            Target::Io => 0xFF,
        }
    }

    /// A write to ROM or an empty socket reaches the RAM underneath.
    fn write_ram_under(&mut self, target: Target, addr: u16, value: u8) {
        let address = match target {
            Target::Ram(address) => address,
            _ => self.mmu.ram_address(addr),
        };
        self.memory.ram[address as usize] = value;
    }

    fn write_colour(&mut self, offset: u16, value: u8) {
        let index = self.memory.colour_bank_cpu() + usize::from(offset & 0x3FF);
        self.memory.colour[index] = value & 0x0F;
    }

    /// Whether nothing answers at `addr`: no second SID is fitted at `$D700`,
    /// the cartridge, if there is one, has not answered at `$DE00-$DFFF`, and
    /// in C64 mode the MMU's registers have gone from `$D500`. The CPU then
    /// reads the byte the VIC fetched in the Phi1 half of this cycle, as on a
    /// C64. VICE bug 1531 (2021) has readings of all three pages from two real
    /// machines in C128 mode, which vary as that byte does.
    fn open_io(&self, addr: u16) -> bool {
        match addr >> 8 {
            0xD5 => self.memory.c64_mode.active(),
            page => matches!(page, 0xD7 | 0xDE | 0xDF),
        }
    }

    /// An MMU register. MCR bits 4 and 5 are the cartridge port's `/GAME` and
    /// `/EXROM` lines, which read 0 while a C64 cartridge pulls them low.
    fn mmu_read(&self, addr: u16) -> u8 {
        let reg = (addr & 0xFF) as u8;
        let value = self.mmu.read(reg);
        if reg != 5 {
            return value;
        }
        let (exrom, game) = self.memory.cartridge.lines();
        value & !(u8::from(game) << 4 | u8::from(exrom) << 5)
    }

    fn io_read(&mut self, addr: u16) -> u8 {
        if addr >= 0xDE00
            && let Some(byte) = self.memory.cartridge.io_read(addr)
        {
            return byte;
        }
        if addr >= 0xDE00
            && let Some(cartridge) = &mut self.memory.c128_cartridge
            && let Some(byte) = cartridge.io_read(addr, self.vic.phi1_data())
        {
            return byte;
        }
        if addr >= 0xDE00
            && let Some(byte) = self.memory.expansion.io_read(addr)
        {
            return byte;
        }
        match addr {
            _ if self.open_io(addr) => self.vic.phi1_data(),
            0xD000..=0xD3FF => self.vic.read((addr & 0x3F) as u8),
            0xD400..=0xD4FF => self.sid.cpu_read((addr & 0x1F) as u8),
            0xD500..=0xD5FF => self.mmu_read(addr),
            0xD600..=0xD6FF => self.vdc.read(addr),
            0xD800..=0xDBFF => self.colour_read(addr),
            0xDC00..=0xDCFF => {
                self.refresh_keyboard_scan();
                // The ports read their pins, which a key or a stick can pull
                // low against an output, as on the C64's board.
                match addr & 0x0F {
                    0x00 => self.cia1.port_a_drive_state() & self.cia1.pa_in,
                    0x01 => self
                        .cia1
                        .timer_port_b_override(self.cia1.port_b_drive_state() & self.cia1.pb_in),
                    reg => self.cia1.read(reg as u8),
                }
            }
            0xDD00..=0xDDFF => self.cia2.read((addr & 0x0F) as u8),
            _ => 0xFF,
        }
    }

    fn io_peek(&self, addr: u16) -> u8 {
        if addr >= 0xDE00
            && let Some(byte) = self.memory.cartridge.io_read(addr)
        {
            return byte;
        }
        if addr >= 0xDE00
            && let Some(cartridge) = &self.memory.c128_cartridge
            && let Some(byte) = cartridge.io_peek(addr, self.vic.phi1_data())
        {
            return byte;
        }
        if addr >= 0xDE00
            && let Some(byte) = self.memory.expansion.io_peek(addr)
        {
            return byte;
        }
        match addr {
            _ if self.open_io(addr) => self.vic.phi1_data(),
            0xD000..=0xD3FF => self.vic.peek((addr & 0x3F) as u8),
            0xD500..=0xD5FF => self.mmu_read(addr),
            0xD600..=0xD6FF => self.vdc.peek(addr),
            0xD800..=0xDBFF => self.colour_read(addr),
            _ => 0xFF,
        }
    }

    /// Colour RAM keeps four bits; the top four are the byte the VIC fetched
    /// in the Phi1 half of this cycle.
    fn colour_read(&self, addr: u16) -> u8 {
        let index = self.memory.colour_bank_cpu() + usize::from(addr & 0x3FF);
        self.memory.colour[index] | (self.vic.phi1_data() & 0xF0)
    }

    fn io_write(&mut self, addr: u16, value: u8) {
        if let Some(cartridge) = &mut self.memory.c128_cartridge {
            cartridge.io_write(addr, value);
        }
        match addr {
            0xDE00..=0xDFFF => {
                if self.memory.cartridge.owns_io() || !self.memory.expansion.io_write(addr, value) {
                    self.memory.cartridge.io_write(addr, value);
                }
            }
            _ if self.open_io(addr) => {}
            0xD000..=0xD3FF => self.vic.write((addr & 0x3F) as u8, value),
            0xD400..=0xD4FF => self.sid.write((addr & 0x1F) as u8, value),
            0xD500..=0xD5FF => match self.mmu.write((addr & 0xFF) as u8, value) {
                Some(MmuEvent::CpuSwitched) => self.cpu_switched(),
                Some(MmuEvent::C64Mode) => self.memory.c64_mode.enter(),
                None => {}
            },
            0xD600..=0xD6FF => self.vdc.write(addr, value),
            0xD800..=0xDBFF => self.write_colour(addr, value),
            0xDC00..=0xDCFF => {
                self.cia1.write((addr & 0x0F) as u8, value);
                self.refresh_keyboard_scan();
            }
            0xDD00..=0xDDFF => {
                self.cia2.write((addr & 0x0F) as u8, value);
                self.refresh_vic_bank();
            }
            _ => {}
        }
    }

    /// The other CPU has the bus. The one giving it up stops where it is
    /// and resumes from there when it gets the bus back; the 8502's first
    /// turn is the reset sequence it has held since power-on.
    fn cpu_switched(&mut self) {}

    fn refresh_vic_bank(&mut self) {
        self.vic.set_bank((!self.cia2.pa) & 0x03);
    }

    /// Scan the keyboard: the C64's matrix through CIA 1, which shares its
    /// lines with the control ports as on a C64, plus the C128's
    /// extra rows, which pull port B low on the lines `$D02F` drives low.
    fn refresh_keyboard_scan(&mut self) {
        let (pa, mut pb) = self.keyboard.resolve_ports(
            self.cia1.port_a_drive_state(),
            self.cia1
                .timer_port_b_override(self.cia1.port_b_drive_state()),
            self.cia1.ddr_a() & !self.cia1.port_a_latch(),
            self.cia1.ddr_b() & self.cia1.port_b_latch(),
            self.port_state.ports.lines(2),
            self.port_state.ports.lines(1),
        );
        let lines = self.vic.keyboard_lines();
        for (line, keys) in self.extra_keys.iter().enumerate() {
            if lines & (1 << line) == 0 {
                pb &= !keys;
            }
        }
        self.cia1.pa_in = pa;
        self.cia1.pb_in = pb;
    }
}

/// The 8502's RAM under whatever ROM or I/O covers it.
impl RamAccess for C128 {
    fn ram_read(&self, addr: u16) -> u8 {
        self.ram(self.mmu.ram_address(addr))
    }

    fn ram_write(&mut self, addr: u16, val: u8) {
        self.memory.ram[self.mmu.ram_address(addr) as usize] = val;
    }
}

/// A screen code as the character it shows, for the upper-case set.
fn screen_code_char(code: u8) -> char {
    match code & 0x7F {
        0 => '@',
        c @ 1..=26 => char::from(b'A' + c - 1),
        c @ 27..=31 => char::from(b"[\\]^_"[usize::from(c - 27)]),
        c @ 32..=63 => char::from(c),
        _ => ' ',
    }
}

#[cfg(test)]
mod tests;

pub mod board;
