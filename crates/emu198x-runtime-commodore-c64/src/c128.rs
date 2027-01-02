//! The Commodore 128 as a [`C64FamilyMachine`].
//!
//! The C128 shares the C64's chips and keyboard, so the family runtime's
//! frame loop, snapshots, shared queries and debug target serve it unchanged.
//! What is its own: four ROMs beside the C64's two that C64 mode runs, the
//! Z80 and the MMU, and the 8563 VDC, whose 80-column picture the runtime can
//! show in place of the VIC-IIe's
//! ([`C64FamilyRuntime::set_alternate_screen`]).
//!
//! Its disk drives are the C64's, on the same serial bus and in the same media
//! slots, and its cartridge slot takes the C64's cartridges. A slot of its own
//! stands for the function ROM socket inside it. Its tape deck is the C64's
//! too. The hooks for the C64's user port keep their defaults.

use crate::boards::C128;
use emu198x_common_commodore_c64::timing::C64Timing;
use emu198x_common_commodore_c64::{
    CartridgePortState, ControlPorts, ExpansionRam, ExpansionRamState, KeyboardMatrix,
};
use emu198x_common_commodore_c128::{C64Mode, C128Roms, RomError};
use emu198x_common_commodore_c128::{C128Cartridge, Datasette, InternalRom};
use emu198x_common_commodore_iec::IecBus;
use emu198x_mos_6502::M6502;
use emu198x_mos_cia_6526::Cia6526;
use emu198x_mos_vic_ii::Vic;
use emu198x_shell::{
    ControlCommand, FirmwareSet, FirmwareSource, HeadlessSession, InputEvent, LoaderError,
    MachineError, MachineProfile, MediaImage, MediaKind, QueryError, RomConvention,
    SessionQueryProvider, TapeAutoloaded,
};
use serde_json::json;

use crate::drives::DriveKind;
use crate::profiles::{C128Model, c128_profile_for};
use crate::runtime::{C64FamilyRuntime, drive_slot_device};
use crate::variants::{C64FamilyMachine, C64FamilyModel};

const KERNAL_ROM_SIZE: usize = 0x4000;
const BASIC_HALF_ROM_SIZE: usize = 0x4000;
const CHARACTER_ROM_SIZE: usize = 0x2000;
const CARTRIDGE_SLOT: &str = "cartridge-1";
const TAPE_SLOT: &str = crate::autoload::DEFAULT_TAPE_AUTOLOAD_SLOT;
pub(crate) const INTERNAL_ROM_SLOT: &str = "internal-rom";

/// The Commodore 128 runtime.
pub type C128Runtime = C64FamilyRuntime<C128>;

/// The C128's four ROMs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct C128RomSet {
    /// 16 KB: the screen editor, the Z80 BIOS and the KERNAL.
    pub kernal: Vec<u8>,
    /// 16 KB: BASIC 7.0's lower half.
    pub basic_lo: Vec<u8>,
    /// 16 KB: BASIC 7.0's upper half.
    pub basic_hi: Vec<u8>,
    /// 8 KB: the C64's character set, then the C128's.
    pub chargen: Vec<u8>,
}

/// Query paths only the C128 answers.
pub(crate) const C128_QUERY_PATHS: &[&str] = &[
    "c128.cpu_8502_active",
    "c128.screen.80_column",
    "c128.z80.pc",
    "c128.vdc.text.lines",
    "c128.c64_mode.active",
    "c128.c64_mode.roms_fitted",
    "tape.loaded",
    "tape.motor_on",
    "tape.playing",
    "tape.pulse_count",
    "tape.pulse_index",
    "tape.sense",
];

impl C64FamilyModel for C128Model {
    fn variant_ids() -> &'static [&'static str] {
        &Self::VARIANT_IDS
    }

    fn from_variant_id(id: &str) -> Option<Self> {
        Self::from_variant_id(id)
    }

    fn variant_id(self) -> &'static str {
        self.variant_id()
    }

    fn profile(self) -> MachineProfile {
        c128_profile_for(self)
    }

    fn timing(self) -> C64Timing {
        self.machine_model().timing()
    }

    fn is_pal(self) -> bool {
        self == Self::C128Pal
    }

    fn firmware_sources(self) -> Vec<FirmwareSource> {
        self.firmware_sources()
    }

    fn known_firmware(self) -> &'static [emu198x_shell::KnownFirmware] {
        crate::known_firmware::C128
    }
}

impl C64FamilyMachine for C128 {
    type Model = C128Model;
    type Roms = C128RomSet;
    type Snapshot = emu198x_common_commodore_c128::C128;

    /// The directory the machine's own boot tests read, by the same
    /// variable, plus the usual places under `~/.emu198x/roms`.
    fn rom_convention() -> RomConvention {
        RomConvention {
            env_var: Some("EMU198X_C128_ROM_DIR"),
            dirs: &["commodore-c128", "c128"],
        }
    }

    fn build(model: C128Model, roms: &C128RomSet) -> Result<Self, MachineError> {
        Self::with_model(
            &C128Roms {
                kernal: &roms.kernal,
                basic_lo: &roms.basic_lo,
                basic_hi: &roms.basic_hi,
                chargen: &roms.chargen,
            },
            model.machine_model(),
        )
        .map_err(|reason| MachineError::InvalidRequest {
            reason: reason.to_string(),
        })
    }

    fn blank_roms() -> C128RomSet {
        C128RomSet {
            kernal: vec![0; KERNAL_ROM_SIZE],
            basic_lo: vec![0; BASIC_HALF_ROM_SIZE],
            basic_hi: vec![0; BASIC_HALF_ROM_SIZE],
            chargen: vec![0; CHARACTER_ROM_SIZE],
        }
    }

    fn runtime_from_firmware(
        model: C128Model,
        firmware: &FirmwareSet<'_>,
    ) -> Result<C128Runtime, MachineError> {
        firmware.validate_for_profile(&model.profile())?;
        // Each image is checked against its own size, so a wrong one is named
        // by its firmware id rather than by the machine's ROM label.
        let rom = |id: &str, size: usize| {
            let bytes = firmware
                .bytes(id)
                .ok_or_else(|| MachineError::MissingFirmware { id: id.to_owned() })?;
            if bytes.len() != size {
                return Err(MachineError::InvalidFirmware {
                    id: id.to_owned(),
                    reason: format!("expected exactly {size} bytes, got {}", bytes.len()),
                });
            }
            Ok(bytes.to_vec())
        };
        let roms = C128RomSet {
            kernal: rom("commodore-c128-kernal-rom", KERNAL_ROM_SIZE)?,
            basic_lo: rom("commodore-c128-basic-lo-rom", BASIC_HALF_ROM_SIZE)?,
            basic_hi: rom("commodore-c128-basic-hi-rom", BASIC_HALF_ROM_SIZE)?,
            chargen: rom("commodore-c128-character-rom", CHARACTER_ROM_SIZE)?,
        };
        let mut machine = Self::build(model, &roms)?;
        if let Some(c64_mode) = c64_mode_roms(firmware)? {
            machine
                .set_c64_mode(c64_mode)
                .map_err(|reason| MachineError::InvalidRequest {
                    reason: reason.to_string(),
                })?;
        }
        let mut runtime = C128Runtime::assemble(model, machine, roms);
        // The 1571 is the C128's own drive: it reads the 1541's disks too, and
        // loads several times as fast.
        runtime.fit_default_drives(firmware, &[DriveKind::C1571, DriveKind::C1541])?;
        Ok(runtime)
    }

    fn tick(&mut self) -> bool {
        Self::tick(self)
    }

    fn phi2_cycles(&self) -> u64 {
        Self::phi2_cycles(self)
    }

    fn frame_count(&self) -> u64 {
        Self::frame_count(self)
    }

    fn timing(&self) -> C64Timing {
        Self::timing(self)
    }

    fn cpu(&self) -> &M6502 {
        Self::cpu(self)
    }

    fn vic(&self) -> &Vic {
        Self::vic(self)
    }

    fn cia1(&self) -> &Cia6526 {
        Self::cia1(self)
    }

    fn cia2(&self) -> &Cia6526 {
        Self::cia2(self)
    }

    fn vic_register(&self, index: u8) -> u8 {
        Self::vic_register(self, index)
    }

    fn raster_line(&self) -> u16 {
        Self::raster_line(self)
    }

    fn cycle_in_line(&self) -> u8 {
        Self::cycle_in_line(self)
    }

    fn framebuffer(&self) -> &[u32] {
        Self::framebuffer(self)
    }

    fn take_audio_buffer(&mut self) -> Vec<f32> {
        Self::take_audio_buffer(self)
    }

    fn drain_audio_into(&mut self, out: &mut Vec<f32>) {
        Self::drain_audio_into(self, out);
    }

    fn audio_sample_rate(&self) -> u32 {
        Self::audio_sample_rate(self)
    }

    fn ram_read(&self, addr: u16) -> u8 {
        self.ram(u32::from(addr))
    }

    fn screen_code(&self, offset: u16) -> u8 {
        Self::screen_code(self, offset)
    }

    fn load_prg(&mut self, data: &[u8]) -> Result<u16, String> {
        Self::load_prg(self, data)
    }

    fn keyboard_mut(&mut self) -> &mut KeyboardMatrix {
        Self::keyboard_mut(self)
    }

    fn control_ports_mut(&mut self) -> &mut ControlPorts {
        Self::control_ports_mut(self)
    }

    fn set_georam(&mut self, size_kb: Option<usize>) {
        match size_kb {
            Some(kb) => self.expansion_ram_mut().attach_georam(kb),
            None => self.expansion_ram_mut().detach_georam(),
        }
    }

    fn set_reu(&mut self, size_kb: Option<usize>) {
        match size_kb {
            Some(kb) => self.expansion_ram_mut().attach_reu(kb),
            None => self.expansion_ram_mut().detach_reu(),
        }
    }

    fn apply_input_event(&mut self, event: &InputEvent) {
        apply_c128_input_event(self, event);
    }

    fn snapshot_state(&self) -> emu198x_common_commodore_c128::C128 {
        self.snapshot_state()
    }

    fn restore_snapshot_state(
        &mut self,
        snapshot: emu198x_common_commodore_c128::C128,
    ) -> Result<(), String> {
        self.restore_snapshot_state(snapshot)
    }

    /// The machine's C64 mode, its control ports, its cartridge port, the C128
    /// cartridge in that port, the ROM in its internal socket, its tape deck,
    /// whether CAPS LOCK is down, the half of a 2 MHz cycle it has run, then its
    /// expansion RAM if it has any.
    ///
    /// Each was added at the end by a later version, and a save from before it
    /// has none: version 37 the expansion RAM, 35 the half cycle, 34 the tape deck and CAPS LOCK, 33
    /// the internal ROM, 32 the C128 cartridge, 31 the cartridge port, 30 the
    /// control ports and 29 C64 mode. Version 28 has the extras, left empty.
    fn snapshot_extras(&self) -> Option<Vec<u8>> {
        let extras = (
            self.c64_mode(),
            self.port_state(),
            self.cartridge_state(),
            self.c128_cartridge(),
            self.internal_rom(),
            self.datasette(),
            self.caps_lock(),
            self.first_half(),
        );
        let mut bytes = postcard::to_allocvec(&extras).expect("they always encode");
        if has_expansion_ram(self) {
            bytes = postcard::to_extend(&self.expansion_ram().state(), bytes)
                .expect("it always encodes");
        }
        Some(bytes)
    }

    fn extras_version() -> u32 {
        crate::snapshot::C128_FAST_VERSION
    }

    fn newer_extras_version(&self) -> Option<u32> {
        has_expansion_ram(self).then_some(crate::snapshot::C128_EXPANSION_VERSION)
    }

    fn restore_snapshot_with_extras(
        &mut self,
        snapshot: emu198x_common_commodore_c128::C128,
        extras: &[u8],
    ) -> Result<(), String> {
        // A save from before C64 mode is in C128 mode and has no C64 ROMs.
        let (saved, rest) = match extras {
            [] => (C64Mode::default(), extras),
            _ => postcard::take_from_bytes(extras).map_err(|reason| reason.to_string())?,
        };
        let (ports, rest) = match rest {
            [] => (None, rest),
            _ => postcard::take_from_bytes(rest)
                .map(|(ports, rest)| (Some(ports), rest))
                .map_err(|reason| reason.to_string())?,
        };
        let (cartridge, rest) = match rest {
            [] => (CartridgePortState::default(), rest),
            _ => postcard::take_from_bytes(rest).map_err(|reason| reason.to_string())?,
        };
        let (c128_cartridge, rest): (Option<C128Cartridge>, _) = match rest {
            [] => (None, rest),
            _ => postcard::take_from_bytes(rest).map_err(|reason| reason.to_string())?,
        };
        let (internal_rom, rest): (Option<InternalRom>, _) = match rest {
            [] => (None, rest),
            _ => postcard::take_from_bytes(rest).map_err(|reason| reason.to_string())?,
        };
        let ((datasette, caps_lock), rest) = match rest {
            [] => ((Datasette::new(), false), rest),
            _ => postcard::take_from_bytes(rest).map_err(|reason| reason.to_string())?,
        };
        let (first_half, rest) = match rest {
            [] => (None, rest),
            _ => postcard::take_from_bytes(rest).map_err(|reason| reason.to_string())?,
        };
        let expansion = match rest {
            [] => ExpansionRamState::default(),
            _ => postcard::from_bytes(rest).map_err(|reason| reason.to_string())?,
        };
        if let Some(rom) = &internal_rom {
            rom.check()?;
        }
        let c64_mode = saved.or_roms_of(self.c64_mode());
        let mut restored = self.clone();
        restored.restore_snapshot_state(snapshot)?;
        restored
            .set_c64_mode(c64_mode)
            .map_err(|reason| reason.to_string())?;
        restored.set_port_state(ports);
        restored.set_cartridge_state(cartridge)?;
        restored.set_c128_cartridge(c128_cartridge);
        restored.set_internal_rom(internal_rom);
        restored.connect_datasette(datasette);
        restored.set_caps_lock(caps_lock);
        restored.set_first_half(first_half);
        *restored.expansion_ram_mut() = ExpansionRam::from_state(expansion)?;
        *self = restored;
        Ok(())
    }

    /// The keys are held or locked down through a reset, and the KERNAL reads
    /// two of them as it starts: the Commodore key, for C64 mode, and 40/80.
    /// The C64's ROMs stay in their sockets, and the control ports as they are.
    /// So does a C128 cartridge, with what its RAM, flash and EEPROM hold,
    /// the ROM in the internal socket, and the tape in its deck.
    fn keep_from_before_reset(&mut self, previous: &Self) {
        self.keep_keys(previous);
        self.set_c64_mode(previous.c64_mode().after_reset())
            .expect("the ROMs were fitted before");
        let mut cartridge = previous.c128_cartridge().cloned();
        if let Some(cartridge) = &mut cartridge {
            cartridge.reset();
        }
        self.set_c128_cartridge(cartridge);
        self.set_internal_rom(previous.internal_rom().cloned());
        self.connect_datasette(previous.datasette().clone());
    }

    /// The cartridge stays in its slot, started afresh. A C128 one already has.
    /// The expansion RAM is plugged in again with its RAM clear.
    fn reattach_after_reset(runtime: &mut C128Runtime) -> Result<(), MachineError> {
        runtime.reattach_expansion_ram();
        if runtime.machine().c128_cartridge().is_some() {
            return Ok(());
        }
        let Some(image) = runtime.cartridge_image_bytes().map(<[u8]>::to_vec) else {
            return Ok(());
        };
        insert_cartridge(runtime.machine_mut(), &image)
    }

    fn had_no_drives(extras: Option<&[u8]>) -> bool {
        extras.is_none()
    }

    fn tick_with_iec_bus(&mut self, bus: &mut IecBus) -> bool {
        Self::tick_with_iec_bus(self, bus)
    }

    fn needs_serial_bus(&self) -> bool {
        Self::needs_serial_bus(self)
    }

    fn hears_fast_serial(&self) -> bool {
        Self::hears_fast_serial(self)
    }

    fn sync_iec_bus(&mut self, bus: &mut IecBus) {
        Self::sync_iec_bus(self, bus);
    }

    fn load_media_image(
        runtime: &mut C128Runtime,
        image: &MediaImage<'_>,
    ) -> Result<(), MachineError> {
        let slot = image.slot.as_ref();
        let takes_cartridges = matches!(slot, CARTRIDGE_SLOT | INTERNAL_ROM_SLOT);
        if takes_cartridges && image.kind != MediaKind::Cartridge {
            return Err(MachineError::UnsupportedMediaKind { kind: image.kind });
        }
        if slot == INTERNAL_ROM_SLOT {
            let rom = InternalRom::from_image(image.bytes).map_err(|reason| {
                MachineError::InvalidMedia {
                    slot: INTERNAL_ROM_SLOT.to_owned(),
                    reason,
                }
            })?;
            runtime.machine_mut().set_internal_rom(Some(rom));
            return Ok(());
        }
        if slot == CARTRIDGE_SLOT {
            insert_cartridge(runtime.machine_mut(), image.bytes)?;
            runtime.set_cartridge_image(Some(image.bytes.to_vec()));
            return Ok(());
        }
        if slot == TAPE_SLOT {
            if image.kind != MediaKind::Tape {
                return Err(MachineError::UnsupportedMediaKind { kind: image.kind });
            }
            if image.writable {
                // A blank tape for SAVE to record on.
                runtime.machine_mut().insert_blank_writable_tape();
                return Ok(());
            }
            return runtime
                .machine_mut()
                .load_tap_bytes(image.bytes)
                .map_err(|reason| MachineError::InvalidMedia {
                    slot: TAPE_SLOT.to_owned(),
                    reason,
                });
        }
        runtime.load_drive_image(drive_in_slot(slot)?, image)
    }

    fn eject_media_slot(runtime: &mut C128Runtime, slot: &str) -> Result<(), MachineError> {
        if slot == CARTRIDGE_SLOT {
            runtime.machine_mut().remove_cartridge();
            runtime.set_cartridge_image(None);
            return Ok(());
        }
        if slot == INTERNAL_ROM_SLOT {
            runtime.machine_mut().set_internal_rom(None);
            return Ok(());
        }
        if slot == TAPE_SLOT {
            // As on the C64, whose deck cannot be emptied either.
            return Err(MachineError::UnsupportedOperation {
                operation: "eject_media",
            });
        }
        runtime.eject_drive(drive_in_slot(slot)?)
    }

    fn command(runtime: &mut C128Runtime, command: &ControlCommand) -> Result<(), MachineError> {
        if crate::runtime::tape_plays_after(command)? {
            runtime.machine_mut().play_tape();
        } else {
            runtime.machine_mut().stop_tape();
        }
        Ok(())
    }

    fn autoload_tape<Q: SessionQueryProvider<C128Runtime>>(
        session: &mut HeadlessSession<C128Runtime, Q>,
        slot: &str,
        max_boot_frames: u32,
    ) -> Result<TapeAutoloaded, LoaderError> {
        crate::autoload::autoload_tape_step(session, slot, max_boot_frames)
    }

    fn alternate_framebuffer(&self) -> Option<(&[u32], u32, u32)> {
        Some((
            self.vdc_framebuffer(),
            Self::VDC_WIDTH as u32,
            Self::VDC_HEIGHT as u32,
        ))
    }

    /// BASIC 7.0 is slower than the C64's. A 140-character expression needs up
    /// to 93 frames with 5 KB of program. With 20 KB, a short new line needs 90
    /// and one that replaces another needs 143. A line that goes in ahead of 50
    /// KB needs 300, which this does not cover.
    fn line_storing_frames(line_length: u32) -> u32 {
        150 + line_length
    }

    fn is_extra_key_name(name: &str) -> bool {
        is_40_80_key(name)
            || name.eq_ignore_ascii_case("capslock")
            || extra_key_position(name).is_some()
    }

    /// The KERNAL's 80-column screen: 25 rows of 80 at VDC address `$0000`.
    fn alternate_screen_codes(&self) -> Option<(&[u8], u16)> {
        Some((&self.vdc_ram()[..80 * 25], 80))
    }

    fn extra_query_paths(_runtime: &C128Runtime) -> Vec<String> {
        C128_QUERY_PATHS
            .iter()
            .chain(crate::queries::DRIVE_QUERY_PATHS)
            .copied()
            .map(str::to_owned)
            .collect()
    }

    fn extra_query(
        runtime: &C128Runtime,
        path: &str,
    ) -> Result<Option<serde_json::Value>, QueryError> {
        let c128 = runtime.machine();
        Ok(Some(match path {
            "c128.cpu_8502_active" => json!(c128.running_8502()),
            "c128.screen.80_column" => json!(runtime.alternate_screen()),
            "c128.z80.pc" => json!(c128.z80().regs.pc),
            "c128.vdc.text.lines" => json!(vdc_text_lines(c128)),
            "c128.c64_mode.active" => json!(c128.c64_mode().active()),
            "c128.c64_mode.roms_fitted" => json!(c128.c64_mode().has_roms()),
            "tape.loaded" => json!(c128.datasette().is_loaded()),
            "tape.motor_on" => json!(c128.datasette().motor_on()),
            "tape.playing" => json!(c128.datasette().is_playing()),
            "tape.pulse_count" => json!(c128.datasette().pulse_count()),
            "tape.pulse_index" => json!(c128.datasette().pulse_index()),
            "tape.sense" => json!(c128.datasette().sense_active()),
            _ => return crate::queries::drive_query(runtime, path),
        }))
    }
}

impl C128Runtime {
    /// The tape `SAVE` has recorded, as a `.tap` image, or `None` without a
    /// blank tape in the deck.
    ///
    /// # Errors
    ///
    /// The recording cannot be written as TAP.
    pub fn flush_tape_image(&self) -> Result<Option<Vec<u8>>, String> {
        self.machine().flush_tape_image()
    }
}

/// Whether there is a GeoRAM or a REU in the cartridge port.
fn has_expansion_ram(machine: &C128) -> bool {
    machine.expansion_ram().has_georam() || machine.expansion_ram().has_reu()
}

/// C64 mode's ROMs, when the firmware has both.
fn c64_mode_roms(firmware: &FirmwareSet<'_>) -> Result<Option<C64Mode>, MachineError> {
    const BASIC: &str = "commodore-c64-basic-rom";
    const KERNAL: &str = "commodore-c64-kernal-rom";
    let (Some(basic), Some(kernal)) = (firmware.bytes(BASIC), firmware.bytes(KERNAL)) else {
        return Ok(None);
    };
    C64Mode::with_roms(basic, kernal)
        .map(Some)
        .map_err(|reason| {
            let RomError::WrongSize { got, expected, .. } = reason;
            MachineError::InvalidFirmware {
                id: if basic.len() == expected {
                    KERNAL
                } else {
                    BASIC
                }
                .to_owned(),
                reason: format!("expected exactly {expected} bytes, got {got}"),
            }
        })
}

/// Plug in a cartridge, for the C64 or the C128. The machine starts it at its
/// next reset.
fn insert_cartridge(machine: &mut C128, image: &[u8]) -> Result<(), MachineError> {
    machine
        .insert_cartridge(image)
        .map_err(|reason| MachineError::InvalidMedia {
            slot: CARTRIDGE_SLOT.to_owned(),
            reason,
        })
}

/// The serial device a media slot names.
fn drive_in_slot(slot: &str) -> Result<u8, MachineError> {
    drive_slot_device(slot).ok_or_else(|| MachineError::UnknownMediaSlot {
        slot: slot.to_owned(),
    })
}

/// The KERNAL's 80-column screen as text: 25 rows of 80 screen codes from
/// VDC address `$0000`, where the screen editor keeps them.
fn vdc_text_lines(c128: &C128) -> Vec<String> {
    let vram = c128.vdc_ram();
    (0..25)
        .map(|row| {
            (0..80)
                .map(|col| crate::queries::decode_screen_code(vram[row * 80 + col] & 0x7F))
                .collect()
        })
        .collect()
}

/// Keys reach the matrix the C64 shares; the `40/80` key latches which
/// screen the KERNAL comes up on at the next reset. Everything but a key is
/// for the control ports, which are the C64's.
pub(crate) fn apply_c128_input_event(machine: &mut C128, event: &InputEvent) {
    let InputEvent::Key { name, pressed } = event else {
        crate::input::apply_control_port_event(machine.control_ports_mut(), event);
        return;
    };
    let name = name.as_ref();
    if let Some((row, col)) = crate::input::c64_key_position(name) {
        machine.keyboard_mut().set_key(row, col, *pressed);
    } else if let Some((line, column)) = extra_key_position(name) {
        machine.set_extra_key(line, column, *pressed);
    } else if name.eq_ignore_ascii_case("capslock") {
        machine.set_caps_lock(*pressed);
    } else if name.eq_ignore_ascii_case("shiftlock") {
        machine.keyboard_mut().set_shift_lock(*pressed);
    } else if name.eq_ignore_ascii_case("restore") {
        machine.set_restore(*pressed);
    } else if name.eq_ignore_ascii_case("freeze") {
        if *pressed {
            machine.press_freeze();
        }
    } else if is_40_80_key(name) {
        machine.set_80_column_key(*pressed);
    }
}

/// The keys a C64 does not have, by line K0-K2 and CIA 1 port B bit: the order
/// of the KERNAL's own decoding table, from key code 64. The four cursor keys
/// are the grey ones along the top.
const EXTRA_KEYS: [[&str; 8]; 3] = [
    [
        "help", "keypad8", "keypad5", "tab", "keypad2", "keypad4", "keypad7", "keypad1",
    ],
    [
        "escape",
        "keypadplus",
        "keypadminus",
        "linefeed",
        "keypadenter",
        "keypad6",
        "keypad9",
        "keypad3",
    ],
    [
        "alt",
        "keypad0",
        "keypadperiod",
        "cursorup",
        "cursordown",
        "cursorleft",
        "cursorright",
        "noscroll",
    ],
];

/// Where [`EXTRA_KEYS`] has a key, as its line and port B bit.
fn extra_key_position(name: &str) -> Option<(u8, u8)> {
    let name = if name.eq_ignore_ascii_case("esc") {
        "escape"
    } else {
        name
    };
    (0..).zip(&EXTRA_KEYS).find_map(|(line, keys)| {
        (0..)
            .zip(keys)
            .find(|(_, key)| name.eq_ignore_ascii_case(key))
            .map(|(column, _)| (line, column))
    })
}

/// The names the 40/80 DISPLAY key answers to.
pub(crate) fn is_40_80_key(name: &str) -> bool {
    ["40/80", "4080", "display4080"]
        .iter()
        .any(|key| name.eq_ignore_ascii_case(key))
}
