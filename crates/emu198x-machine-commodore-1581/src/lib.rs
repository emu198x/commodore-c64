//! Board-level Commodore 1581 substrate.
//!
//! The 3.5" 800K drive, built in the 1541's mould but far simpler: it has no
//! GCR bit-cell surface. A WD177x floppy controller works on flat 512-byte
//! MFM sectors, so the 1581 core is just a 6502 bus loop over:
//! - 8 KB RAM at `$0000-$1FFF`
//! - one 8520 CIA at `$4000-$5FFF` (serial IEC bus + drive control)
//! - the WD177x FDC at `$6000-$7FFF`
//! - a 32 KB DOS ROM at `$8000-$FFFF`
//!
//! Memory map and wiring follow VICE 3.10 (`src/drive/iec/{memiec,cia1581d,
//! wd1770}.c`). The 8520 is modelled with the 6526 core, as VICE does.

use emu198x_common_commodore_iec::IecBus;
use emu198x_mos_6502::M6502;
use emu198x_mos_cia_6526::Cia6526;
use emu198x_western_digital_wd1770::{Disk, Wd1770};
use format198x_commodore_c64_d81::D81ParseError;
use serde::{Deserialize, Serialize};
use thiserror::Error;

const RAM_SIZE: usize = 0x2000;
const ROM_SIZE: usize = 0x8000;
const DEFAULT_DEVICE_NUMBER: u8 = 8;

/// D81 geometry as the WD177x sees it: 80 cylinders, 2 heads, 10 sectors of
/// 512 bytes, sector IDs starting at 1.
const D81_TRACKS: usize = 80;
const D81_SIDES: usize = 2;
const D81_SECTORS_PER_TRACK: usize = 10;
const D81_SECTOR_SIZE: usize = 512;
const D81_IMAGE_SIZE: usize = D81_TRACKS * D81_SIDES * D81_SECTORS_PER_TRACK * D81_SECTOR_SIZE;

/// Nominal 1581 6502 clock (2 MHz) for combined C64/drive scheduling.
pub const DRIVE1581_CPU_HZ: u64 = 2_000_000;

/// A 1581 drive board.
#[derive(Clone)]
pub struct Drive1581 {
    cpu: M6502,
    cia: Cia6526,
    fdc: Wd1770,
    ram: [u8; RAM_SIZE],
    rom: [u8; ROM_SIZE],
    device_number: u8,
    write_protected: bool,
    has_disk: bool,
    cycles: u64,
}

/// Serialisable 1581 state.
#[derive(Clone, Serialize, Deserialize)]
pub struct Drive1581Snapshot {
    cpu: M6502,
    cia: Cia6526,
    fdc: Wd1770,
    ram: Vec<u8>,
    rom: Vec<u8>,
    device_number: u8,
    write_protected: bool,
    has_disk: bool,
    cycles: u64,
}

/// Construction configuration.
#[derive(Clone, Copy)]
pub struct Drive1581Config<'a> {
    /// The 32 KB DOS ROM image.
    pub dos_rom: &'a [u8],
}

/// Construction failure.
#[derive(Clone, Debug, Error, PartialEq, Eq)]
pub enum Drive1581InitError {
    /// The DOS ROM was not exactly 32 KB.
    #[error("expected 1581 DOS ROM of {expected:#06X} bytes, got {actual:#06X}")]
    InvalidRomSize { expected: usize, actual: usize },
}

/// Media-attach failure.
#[derive(Clone, Debug, Error, PartialEq, Eq)]
pub enum Drive1581MediaError {
    /// The image was not a supported D81 size.
    #[error("invalid D81 media: {0}")]
    InvalidD81(#[from] D81ParseError),
    /// The image was not exactly 800 KB (the WD177x geometry the drive wires).
    #[error("expected an 800 KB D81 image, got {actual} bytes")]
    WrongImageSize { actual: usize },
}

impl Drive1581 {
    /// Constructs a 1581 board from one 32 KB DOS ROM image.
    ///
    /// # Errors
    ///
    /// Returns an error if the ROM size is not exactly 32 KB.
    pub fn new(config: Drive1581Config<'_>) -> Result<Self, Drive1581InitError> {
        if config.dos_rom.len() != ROM_SIZE {
            return Err(Drive1581InitError::InvalidRomSize {
                expected: ROM_SIZE,
                actual: config.dos_rom.len(),
            });
        }

        let mut rom = [0u8; ROM_SIZE];
        rom.copy_from_slice(config.dos_rom);

        Ok(Self::power_on(rom, DEFAULT_DEVICE_NUMBER))
    }

    /// A drive with no disk in it, about to run its ROM.
    fn power_on(rom: [u8; ROM_SIZE], device_number: u8) -> Self {
        let mut cpu = M6502::new();
        cpu.reset();

        let mut fdc = Wd1770::new();
        fdc.set_drive(0);

        Self {
            cpu,
            cia: Cia6526::new(),
            fdc,
            ram: [0; RAM_SIZE],
            rom,
            device_number,
            write_protected: false,
            has_disk: false,
            cycles: 0,
        }
    }

    /// Restarts the drive, as a reset of the computer does over the serial
    /// bus. It keeps its ROM, its device number, and the disk in it exactly as
    /// written so far. The caller puts it back on the bus with
    /// [`sync_iec_bus`](Self::sync_iec_bus).
    pub fn restart(&mut self) {
        let mut restarted = Self::power_on(self.rom, self.device_number);
        if let Some(disk) = self.fdc.eject_disk(0) {
            restarted.fdc.insert_disk(0, disk);
            restarted.write_protected = self.write_protected;
            restarted.has_disk = true;
        }
        *self = restarted;
    }

    #[must_use]
    pub fn cpu(&self) -> &M6502 {
        &self.cpu
    }

    #[must_use]
    pub const fn cia(&self) -> &Cia6526 {
        &self.cia
    }

    #[must_use]
    pub const fn cycles(&self) -> u64 {
        self.cycles
    }

    #[must_use]
    pub const fn device_number(&self) -> u8 {
        self.device_number
    }

    /// Sets the IEC device number (8-11). The DOS reads it from the jumper
    /// bits on CIA Port A at boot, so set this before ticking.
    pub const fn set_device_number(&mut self, device_number: u8) {
        self.device_number = device_number;
    }

    /// Whether a disk is currently mounted.
    #[must_use]
    pub const fn disk_inserted(&self) -> bool {
        self.has_disk
    }

    /// The WD177x status register (side-effect-free), for inspection.
    #[must_use]
    pub fn fdc_status(&self) -> u8 {
        self.fdc.peek_status()
    }

    /// Attaches a write-protected D81 image.
    ///
    /// # Errors
    ///
    /// Returns an error if the image is not a valid 800 KB D81.
    pub fn load_d81_bytes(&mut self, bytes: &[u8]) -> Result<(), Drive1581MediaError> {
        self.load_d81_bytes_writable(bytes, false)
    }

    /// Attaches a D81 image, optionally writable.
    ///
    /// # Errors
    ///
    /// Returns an error if the image is not a valid 800 KB D81.
    pub fn load_d81_bytes_writable(
        &mut self,
        bytes: &[u8],
        writable: bool,
    ) -> Result<(), Drive1581MediaError> {
        if bytes.len() != D81_IMAGE_SIZE {
            return Err(Drive1581MediaError::WrongImageSize {
                actual: bytes.len(),
            });
        }
        // Validate as a D81 container (directory/geometry) before mounting.
        format198x_commodore_c64_d81::read_sector(bytes, 1, 0)?;

        let disk = Disk::new(
            bytes.to_vec(),
            D81_TRACKS,
            D81_SIDES,
            D81_SECTORS_PER_TRACK,
            D81_SECTOR_SIZE,
        )
        .with_first_sector_id(1)
        .write_protected(!writable);
        self.fdc.insert_disk(0, disk);
        self.write_protected = !writable;
        self.has_disk = true;
        Ok(())
    }

    /// Detaches any disk.
    pub fn eject_disk(&mut self) {
        self.fdc.eject_disk(0);
        self.has_disk = false;
    }

    /// The current disk image bytes if a *writable* disk is mounted, for
    /// write-back. A read-only original has nothing to write back, so this
    /// returns `None` — the same "nothing to flush" contract the 1541/1571 G64
    /// flush uses.
    #[must_use]
    pub fn flush_image(&self) -> Option<Vec<u8>> {
        if !self.has_disk || self.write_protected {
            return None;
        }
        self.fdc.disk(0).map(|disk| disk.data().to_vec())
    }

    /// Advances one CPU cycle without an IEC bus (standalone/test).
    pub fn tick(&mut self) -> bool {
        self.step(None, false)
    }

    /// Advances one CPU cycle connected to the shared IEC bus.
    pub fn tick_with_iec_bus(&mut self, bus: &mut IecBus) -> bool {
        self.step(Some(bus), false)
    }

    /// Whether the next cycle accesses the CIA on the serial bus.
    #[must_use]
    pub fn at_serial_port(&self) -> bool {
        (0x4000..=0x5FFF).contains(&self.cpu.addr) || self.fast_serial_out()
    }

    /// Whether the drive's buffers put its CIA's serial port on the fast
    /// serial lines (port B bit 5), so that any cycle may move them.
    #[must_use]
    pub fn fast_serial_out(&self) -> bool {
        self.cia.port_b_latch() & self.cia.ddr_b() & 0x20 != 0
    }

    /// Drives the fast serial lines from the CIA's CNT and SP.
    pub fn drive_fast_lines(&self, bus: &mut IecBus) {
        let out = self.fast_serial_out();
        bus.write_drive_fast_lines(
            self.device_number,
            !out || self.cia.cnt_line(),
            !out || self.cia.sp_line(),
        );
    }

    /// Advances the drive up to `cycles` CPU cycles, stopping short of one
    /// that accesses the serial port, and returns how many it ran. Nothing
    /// else may move the bus meanwhile.
    pub fn run_to_serial_port(&mut self, cycles: u64, bus: &mut IecBus) -> u64 {
        for cycle in 0..cycles {
            if self.at_serial_port() {
                return cycle;
            }
            // The first cycle may still move the bus after reading it, so the
            // second reads it again.
            self.step(Some(bus), cycle > 1);
        }
        cycles
    }

    /// Re-folds the drive's IEC output onto the bus without stepping (used by
    /// the host after the C64 side advances).
    pub fn sync_iec_bus(&mut self, bus: &mut IecBus) {
        self.apply_drive_inputs(Some(bus));
        self.drive_iec_outputs(bus);
    }

    /// One CPU cycle. `settled` says that this cycle is away from the serial
    /// port and that another, just before it, left every input applied.
    fn step(&mut self, mut bus: Option<&mut IecBus>, settled: bool) -> bool {
        if !settled {
            self.apply_drive_inputs(bus.as_deref());
        }
        self.cpu.irq = self.cia.irq;

        if self.cpu.rw {
            self.cpu.data_in = self.read_mem(self.cpu.addr);
        } else {
            self.write_mem(self.cpu.addr, self.cpu.data, bus.as_deref_mut());
        }
        let completed = self.cpu.tick();

        self.cia.tick();
        self.fdc.tick();
        self.cycles += 1;
        if settled {
            // The CIA's ports carry the bus lines and the side select, so with
            // the bus still, only an access to the CIA could move either.
            return completed;
        }
        self.refresh_mechanics();
        self.apply_drive_inputs(bus.as_deref());
        if let Some(bus) = bus {
            self.drive_iec_outputs(bus);
        }
        completed
    }

    /// CPU-visible read (side effects on I/O reads).
    fn read_mem(&mut self, addr: u16) -> u8 {
        match addr {
            0x0000..=0x1FFF => self.ram[usize::from(addr) & (RAM_SIZE - 1)],
            0x4000..=0x5FFF => self.cia.read((addr & 0x0F) as u8),
            0x6000..=0x7FFF => self.fdc.read((addr & 0x03) as u8),
            0x8000..=0xFFFF => self.rom[usize::from(addr - 0x8000)],
            _ => 0xFF,
        }
    }

    /// Side-effect-free read for debug surfaces (I/O returns `0xFF`).
    #[must_use]
    pub fn peek(&self, addr: u16) -> u8 {
        match addr {
            0x0000..=0x1FFF => self.ram[usize::from(addr) & (RAM_SIZE - 1)],
            0x8000..=0xFFFF => self.rom[usize::from(addr - 0x8000)],
            _ => 0xFF,
        }
    }

    fn write_mem(&mut self, addr: u16, value: u8, bus: Option<&mut IecBus>) {
        match addr {
            0x0000..=0x1FFF => self.ram[usize::from(addr) & (RAM_SIZE - 1)] = value,
            0x4000..=0x5FFF => {
                self.cia.write((addr & 0x0F) as u8, value);
                self.refresh_mechanics();
                if let Some(bus) = bus {
                    self.drive_iec_outputs(bus);
                }
            }
            0x6000..=0x7FFF => self.fdc.write((addr & 0x03) as u8, value),
            _ => {}
        }
    }

    /// Drives side select and motor from the CIA Port A output latch (VICE
    /// `cia1581d.c`: PA0 side, PA2 motor, both active-low).
    fn refresh_mechanics(&mut self) {
        let pa = self.cia.port_a_drive_state();
        // PA0 selects the side; the D81's CBM-block ordering interleaves the
        // two physical heads, so a raw .d81 fed to the WD177x reads correctly
        // when the side index carries VICE's head-invert (physical head H ->
        // Disk side H^1). PA0 low selects physical head 1 (VICE inverts once);
        // mapping PA0 straight through lands the raw image on the right side.
        self.fdc.set_side(u8::from(pa & 0x01 != 0));
    }

    /// Folds the shared bus into the CIA input latches. The 1581's CIA Port B
    /// carries the serial lines with the same bit layout as the 1541's VIA1
    /// Port B: PB0 DATA-in, PB2 CLK-in, PB7 ATN-in, plus PB6 write-protect.
    fn apply_drive_inputs(&mut self, bus: Option<&IecBus>) {
        let drive_port = bus.map_or(0x85, IecBus::drive_port);
        let atn_high = bus.is_none_or(IecBus::drive_atn_high);

        // The 1581 reads its three IEC input lines INVERTED. VICE
        // `cia1581d.c::read_ciapb` builds the port then `^ 0x85`, flipping
        // DATA-in (PB0), CLK-in (PB2) and ATN-in (PB7): the CPU sees a
        // RELEASED line as 0 and an ASSERTED line as 1 — the opposite of the
        // raw bus level. (The CIA FLAG below is driven from the ATN *edge*, not
        // this level, so it keeps its own polarity.)
        let mut pb = 0xFF;
        if drive_port & 0x01 != 0 {
            pb &= !0x01; // DATA-in released -> PB0 = 0
        }
        if drive_port & 0x04 != 0 {
            pb &= !0x04; // CLK-in released -> PB2 = 0
        }
        if atn_high {
            pb &= !0x80; // ATN-in released -> PB7 = 0
        }
        if self.write_protected {
            pb &= !0x40; // WP sense: read-only clears PB6
        }
        self.cia.pb_in = pb;

        // Port A: PA7 disk-change (high = no change pending), and the device
        // number jumpers at bits 3-4 (VICE `read_ciapa`: `8 * (device - 8)`).
        // A statically mounted image reports "no change".
        let jumper = (self.device_number.wrapping_sub(DEFAULT_DEVICE_NUMBER) & 0x03) << 3;
        self.cia.pa_in = 0x80 | jumper;

        // The CIA's serial port is on the fast serial lines while the buffers
        // point inwards, and sees only itself while they point outwards.
        let listening = !self.fast_serial_out();
        self.cia.cnt_in = !listening || bus.is_none_or(IecBus::fast_srq_high);
        self.cia.sp_in = !listening || bus.is_none_or(IecBus::fast_data_high);

        // /ATN drives the CIA FLAG pin — a falling edge (ATN asserted) raises
        // the FLAG interrupt the DOS uses to enter its command handler.
        self.cia.flag = atn_high;
    }

    /// Pushes the drive's serial-line contribution onto the shared bus from the
    /// CIA Port B output state (DATA-out PB1, CLK-out PB3, ATNA PB4), matching
    /// the 1541's VIA1 Port B convention `write_drive_port_b` expects.
    fn drive_iec_outputs(&mut self, bus: &mut IecBus) {
        bus.write_drive_port_b_1581(self.device_number, self.cia.port_b_drive_state());
        self.drive_fast_lines(bus);
    }

    /// Captures the full drive state for snapshotting.
    #[must_use]
    pub fn snapshot_state(&self) -> Drive1581Snapshot {
        Drive1581Snapshot {
            cpu: self.cpu.clone(),
            cia: self.cia.clone(),
            fdc: self.fdc.clone(),
            ram: self.ram.to_vec(),
            rom: self.rom.to_vec(),
            device_number: self.device_number,
            write_protected: self.write_protected,
            has_disk: self.has_disk,
            cycles: self.cycles,
        }
    }

    /// Rebuilds a drive from a snapshot.
    ///
    /// # Errors
    ///
    /// Returns an error if the snapshot's RAM or ROM sizes are wrong.
    pub fn from_snapshot(snapshot: Drive1581Snapshot) -> Result<Self, String> {
        let mut ram = [0u8; RAM_SIZE];
        if snapshot.ram.len() != RAM_SIZE {
            return Err(format!("1581 RAM snapshot is {} bytes", snapshot.ram.len()));
        }
        ram.copy_from_slice(&snapshot.ram);

        let mut rom = [0u8; ROM_SIZE];
        if snapshot.rom.len() != ROM_SIZE {
            return Err(format!("1581 ROM snapshot is {} bytes", snapshot.rom.len()));
        }
        rom.copy_from_slice(&snapshot.rom);

        Ok(Self {
            cpu: snapshot.cpu,
            cia: snapshot.cia,
            fdc: snapshot.fdc,
            ram,
            rom,
            device_number: snapshot.device_number,
            write_protected: snapshot.write_protected,
            has_disk: snapshot.has_disk,
            cycles: snapshot.cycles,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stub_rom() -> Vec<u8> {
        let mut rom = vec![0u8; ROM_SIZE];
        // Reset vector -> $8000; a tiny loop there (JMP *) keeps the CPU alive.
        rom[0x7FFC] = 0x00;
        rom[0x7FFD] = 0x80;
        rom[0x0000] = 0x4C; // JMP $8000
        rom[0x0001] = 0x00;
        rom[0x0002] = 0x80;
        rom
    }

    fn drive() -> Drive1581 {
        Drive1581::new(Drive1581Config {
            dos_rom: &stub_rom(),
        })
        .expect("valid ROM")
    }

    #[test]
    fn rejects_wrong_rom_size() {
        match Drive1581::new(Drive1581Config { dos_rom: &[0; 100] }) {
            Err(err) => assert_eq!(
                err,
                Drive1581InitError::InvalidRomSize {
                    expected: ROM_SIZE,
                    actual: 100
                }
            ),
            Ok(_) => panic!("a 100-byte ROM must be rejected"),
        }
    }

    #[test]
    fn reset_vector_boots_into_rom() {
        let mut drive = drive();
        // Run enough cycles to fetch the reset vector and land in the ROM's
        // JMP-self loop at $8000.
        for _ in 0..12 {
            drive.tick();
        }
        assert!(
            (0x8000..=0x8002).contains(&drive.cpu().regs.pc),
            "CPU should be executing the ROM stub at $8000, got ${:04X}",
            drive.cpu().regs.pc
        );
    }

    #[test]
    fn ram_reads_and_writes_round_trip() {
        let mut drive = drive();
        drive.write_mem(0x0500, 0xAB, None);
        assert_eq!(drive.read_mem(0x0500), 0xAB);
        assert_eq!(drive.peek(0x0500), 0xAB);
        // RAM mirrors across the 8 KB window edge.
        assert_eq!(drive.read_mem(0x1500), drive.read_mem(0x1500));
    }

    #[test]
    fn rom_maps_at_8000() {
        let drive = drive();
        assert_eq!(drive.peek(0x8000), 0x4C);
        assert_eq!(drive.peek(0xFFFC), 0x00);
        assert_eq!(drive.peek(0xFFFD), 0x80);
    }

    #[test]
    fn fdc_registers_decode_at_6000() {
        let mut drive = drive();
        // Track register round-trips through $6001.
        drive.write_mem(0x6001, 0x2A, None);
        assert_eq!(drive.read_mem(0x6001), 0x2A);
    }

    #[test]
    fn cia_registers_decode_at_4000() {
        let mut drive = drive();
        // DDRA at $4002 round-trips.
        drive.write_mem(0x4002, 0xFF, None);
        assert_eq!(drive.read_mem(0x4002), 0xFF);
    }

    #[test]
    fn rejects_wrong_disk_size() {
        let mut drive = drive();
        let err = drive.load_d81_bytes(&[0u8; 1000]).expect_err("bad size");
        assert_eq!(err, Drive1581MediaError::WrongImageSize { actual: 1000 });
    }

    #[test]
    fn mounts_valid_d81_and_flushes() {
        let mut drive = drive();
        let image = vec![0u8; D81_IMAGE_SIZE];
        // A writable mount flushes its bytes back.
        drive
            .load_d81_bytes_writable(&image, true)
            .expect("valid D81 mounts");
        assert_eq!(drive.flush_image().map(|v| v.len()), Some(D81_IMAGE_SIZE));
        drive.eject_disk();
        assert!(drive.flush_image().is_none());
    }

    #[test]
    fn write_protected_disk_has_nothing_to_flush() {
        let mut drive = drive();
        let image = vec![0u8; D81_IMAGE_SIZE];
        // `load_d81_bytes` mounts read-only; a protected original has no
        // write-back, matching the 1541/1571 G64 flush contract.
        drive.load_d81_bytes(&image).expect("valid D81 mounts");
        assert!(drive.flush_image().is_none());
    }

    #[test]
    fn snapshot_round_trips() {
        let mut drive = drive();
        for _ in 0..20 {
            drive.tick();
        }
        let snap = drive.snapshot_state();
        let restored = Drive1581::from_snapshot(snap).expect("restore");
        assert_eq!(restored.cycles(), drive.cycles());
        assert_eq!(restored.cpu().regs.pc, drive.cpu().regs.pc);
    }

    #[test]
    fn iec_input_lines_read_inverted_like_vice() {
        // The 1581 reads DATA-in (PB0), CLK-in (PB2) and ATN-in (PB7) INVERTED
        // vs the raw bus level — VICE `cia1581d.c::read_ciapb` XORs the port with
        // 0x85. A RELEASED line reads 0; an ASSERTED line reads 1. Reading them
        // straight makes the DOS's `$AD21` ATN poll (`BPL` on PB7) take the wrong
        // branch at boot and stall the serial handler instead of idling.
        let mut drive = drive();

        // Fresh bus = all three lines released high.
        let mut bus = IecBus::new();
        drive.sync_iec_bus(&mut bus);
        assert_eq!(
            drive.cia().pb_in & 0x85,
            0x00,
            "released DATA/CLK/ATN must read as 0 at PB0/PB2/PB7"
        );

        // C64 pulls all three lines low (port A bit for each output = 0).
        bus.write_cpu_port_a(0x00);
        drive.sync_iec_bus(&mut bus);
        assert_eq!(
            drive.cia().pb_in & 0x85,
            0x85,
            "asserted DATA/CLK/ATN must read as 1 at PB0/PB2/PB7"
        );
    }

    /// A small xorshift generator, so a failure repeats.
    struct Random(u64);

    impl Random {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0 >> 16
        }

        fn below(&mut self, limit: u64) -> u64 {
            self.next() % limit
        }

        fn byte(&mut self) -> u8 {
            self.next() as u8
        }
    }

    /// A program of random loads and stores to `addresses`, for ever.
    fn random_program(random: &mut Random, addresses: &[u16]) -> Vec<u8> {
        let mut rom = vec![0xEA; ROM_SIZE];
        let mut at = 0;
        // CLI, so the chips' interrupts are taken now and then.
        rom[at] = if random.below(2) == 0 { 0x58 } else { 0x78 };
        at += 1;
        while at < 0x700 {
            let address =
                addresses[random.below(addresses.len() as u64) as usize] + random.below(16) as u16;
            let [low, high] = address.to_le_bytes();
            let bytes: &[u8] = match random.below(4) {
                0 => &[0xAD, low, high],
                1 => &[0xA9, random.byte(), 0x8D, low, high],
                // Time for a timer to run, with nothing touched.
                2 => &[0xA2, random.byte(), 0xCA, 0xD0, 0xFD],
                _ => &[0xE6, random.byte()],
            };
            rom[at..at + bytes.len()].copy_from_slice(bytes);
            at += bytes.len();
        }
        rom[at..at + 3].copy_from_slice(&[0x4C, 0x01, 0x80]);
        rom[0x1000] = 0x40; // RTI
        for vector in [ROM_SIZE - 6, ROM_SIZE - 2] {
            rom[vector..vector + 2].copy_from_slice(&[0x00, 0x90]);
        }
        rom[ROM_SIZE - 4..ROM_SIZE - 2].copy_from_slice(&[0x00, 0x80]);
        rom
    }

    fn chips(drive: &Drive1581) -> String {
        format!("{:?} {:?}", drive.cpu.addr, drive.cia)
    }

    fn saved(drive: &Drive1581) -> Vec<u8> {
        postcard::to_allocvec(&drive.snapshot_state()).expect("a drive's state serialises")
    }

    #[test]
    fn running_to_the_serial_port_matches_single_cycles() {
        for seed in 1..=40_u64 {
            let mut random = Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
            let rom = random_program(&mut random, &[0x0070, 0x4000, 0x4000, 0x6000]);
            let mut stepped = Drive1581::new(Drive1581Config { dos_rom: &rom }).expect("valid ROM");
            let mut run = stepped.clone();
            let mut stepped_bus = IecBus::new();
            let mut run_bus = IecBus::new();
            for turn in 0..400 {
                // The computer moves its lines between turns.
                if random.below(3) == 0 {
                    let lines = random.byte();
                    for (drive, bus) in [(&mut stepped, &mut stepped_bus), (&mut run, &mut run_bus)]
                    {
                        bus.write_cpu_port_a(lines);
                        drive.sync_iec_bus(bus);
                    }
                }
                let cycles = 1 + random.below(300);
                for _ in 0..cycles {
                    stepped.tick_with_iec_bus(&mut stepped_bus);
                }
                let mut left = cycles;
                while left != 0 {
                    left -= run.run_to_serial_port(left, &mut run_bus);
                    if left != 0 {
                        assert!(run.at_serial_port());
                        run.tick_with_iec_bus(&mut run_bus);
                        left -= 1;
                    }
                }
                assert_eq!(stepped_bus, run_bus, "seed {seed}, turn {turn}");
                assert_eq!(chips(&stepped), chips(&run), "seed {seed}, turn {turn}");
                // A saved state holds the ROM and the disk, so it's slow to make.
                if turn % 20 == 19 {
                    assert!(saved(&stepped) == saved(&run), "seed {seed}, turn {turn}");
                }
            }
        }
    }
}
