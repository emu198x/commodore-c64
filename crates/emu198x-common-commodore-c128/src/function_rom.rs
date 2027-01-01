//! The C128's own cartridges, which put a function ROM in C128 mode's map.
//!
//! One pulls neither `/EXROM` nor `/GAME`, so the machine stays in C128 mode.
//! The MMU maps its two 16 KB areas instead: the low one at `$8000-$BFFF` and
//! the high one at `$C000-$FFFF`. As it starts, the KERNAL looks in each for
//! `CBM` seven bytes in, and calls the cartridges it finds (*Commodore 128
//! Programmer's Reference Guide*, 1986). Registers, where a cartridge has any,
//! are in the I/O area from `$DE00`.
//!
//! The types and their registers follow VICE 3.10 (`src/c128/cart`) and its
//! manual's "C128 Cartridge Specifics".

use emu198x_common_commodore_c64::flash040::{FLASH_SIZE, Flash040};
use format198x_commodore_c64_crt::{CrtCartridge, CrtSystem, parse_as};
use serde::{Deserialize, Serialize};

use crate::m93c86::M93c86;

/// The size of each of the two areas.
const AREA: usize = 0x4000;
const LOW: u16 = 0x8000;
const HIGH: u16 = 0xC000;
const PARTNER_BLOCK: usize = 0x80;
const PARTNER_BLOCKS: usize = 64;
const MAGIC_DESK_BANKS: usize = 64;

/// A cartridge for C128 mode: its ROM, and whatever else is on it.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct C128Cartridge {
    kind: Kind,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
enum Kind {
    /// ROM in either area, or both.
    Generic {
        low: Option<Vec<u8>>,
        high: Option<Vec<u8>>,
    },
    /// Warpspeed 128: one ROM in both areas, and its last but one pages also
    /// at `$DE00-$DFFF`.
    Warpspeed {
        rom: Vec<u8>,
    },
    Partner(Partner),
    /// Comal 80: six ROMs that take turns in the high area.
    Comal80 {
        roms: Vec<Vec<u8>>,
        register: u8,
    },
    /// Magic Desk 128: up to 64 ROMs that take turns in the low area.
    MagicDesk {
        banks: Vec<Vec<u8>>,
        bank: u8,
    },
    /// GMod2-C128: a flash chip in the low area, and an EEPROM for saves.
    GMod2 {
        flash: Flash040,
        eeprom: M93c86,
        register: u8,
    },
}

/// Partner 128: a ROM in both areas, 8 KB of RAM a block at a time, and a
/// button that interrupts the 8502.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Partner {
    rom: Vec<u8>,
    ram: Vec<u8>,
    block: u8,
    /// The button was pressed, and its program has not let go yet.
    frozen: bool,
}

impl Partner {
    fn ram_address(&self, offset: u16) -> usize {
        usize::from(self.block) * PARTNER_BLOCK + usize::from(offset) % PARTNER_BLOCK
    }
}

impl C128Cartridge {
    /// Read a cartridge image: a `.crt` file for the C128, or the bare contents
    /// of a function ROM, which has `CBM` seven bytes in.
    ///
    /// # Errors
    ///
    /// The image is malformed, of an unknown type, or has ROM the type does not.
    pub fn from_image(image: &[u8]) -> Result<Self, String> {
        let kind = if image.get(7..10) == Some(b"CBM") {
            bare(image)?
        } else {
            let crt = parse_as(image, CrtSystem::C128).map_err(|reason| reason.to_string())?;
            from_crt(crt)?
        };
        Ok(Self { kind })
    }

    /// Start it afresh, as a reset does. What is in its RAM, its flash and its
    /// EEPROM stays.
    pub fn reset(&mut self) {
        match &mut self.kind {
            Kind::Generic { .. } | Kind::Warpspeed { .. } => {}
            Kind::Partner(partner) => {
                partner.block = 0;
                partner.frozen = false;
            }
            Kind::Comal80 { register, .. } => *register = 0,
            Kind::MagicDesk { bank, .. } => *bank = 0,
            Kind::GMod2 {
                eeprom, register, ..
            } => {
                *register = 0;
                eeprom.set_lines(false, false, false);
            }
        }
    }

    /// The ROM byte at `addr`, from `$8000` up, if it has one there.
    pub(crate) fn rom_read(&self, addr: u16) -> Option<u8> {
        let offset = usize::from(addr) % AREA;
        let is_low = addr < HIGH;
        let rom = match &self.kind {
            Kind::Generic { low, high } => if is_low { low } else { high }.as_ref(),
            Kind::Warpspeed { rom } | Kind::Partner(Partner { rom, .. }) => Some(rom),
            Kind::Comal80 { roms, register } if !is_low => roms.get(comal80_rom(*register)),
            Kind::MagicDesk { banks, bank } if is_low => banks.get(usize::from(*bank)),
            Kind::GMod2 {
                flash, register, ..
            } if is_low => return Some(flash.read(flash_address(*register, offset))),
            _ => None,
        };
        rom.and_then(|rom| rom.get(offset)).copied()
    }

    /// A write at `addr` while the cartridge is mapped there, which only a flash
    /// chip takes. The RAM underneath takes it as well.
    pub(crate) fn rom_write(&mut self, addr: u16, value: u8) {
        if let Kind::GMod2 {
            flash, register, ..
        } = &mut self.kind
            && addr < HIGH
            && *register & 0x80 != 0
        {
            let offset = usize::from(addr) % AREA;
            flash.store(flash_address(*register, offset), value);
        }
    }

    /// What it answers at `$DE00-$DFFF`, if it does. `bus` is the byte the VIC
    /// fetched in this cycle, which is there when nothing drives the bus.
    pub(crate) fn io_read(&mut self, addr: u16, bus: u8) -> Option<u8> {
        // The bank latch does not tell a read from a write, so a read puts
        // whatever is on the bus in it.
        if let Kind::MagicDesk { .. } = &self.kind
            && addr < 0xDF00
        {
            self.io_write(addr, bus);
            return Some(bus);
        }
        self.io_peek(addr, bus)
    }

    /// [`Self::io_read`] without side effects.
    pub(crate) fn io_peek(&self, addr: u16, bus: u8) -> Option<u8> {
        let first_page = addr < 0xDF00;
        match &self.kind {
            Kind::Warpspeed { rom } => rom.get(0x1E00 + usize::from(addr - 0xDE00)).copied(),
            Kind::Partner(partner) if addr < 0xDE80 => {
                partner.ram.get(partner.ram_address(addr)).copied()
            }
            Kind::Partner(partner) if first_page => {
                partner.rom.get(0x1E00 + usize::from(addr & 0xFF)).copied()
            }
            Kind::Comal80 { register, .. } if first_page => Some(*register),
            Kind::GMod2 {
                eeprom, register, ..
            } if first_page && register & 0x40 != 0 => {
                Some(u8::from(eeprom.output()) << 7 | bus & 0x7F)
            }
            _ => None,
        }
    }

    /// A write in the I/O area. Partner 128 also takes the VDC's writes.
    pub(crate) fn io_write(&mut self, addr: u16, value: u8) {
        let registers = (0xDE00..0xDF00).contains(&addr);
        match &mut self.kind {
            Kind::Partner(partner) => match addr {
                0xD600..=0xD60F | 0xDE00..=0xDE7F => {
                    let at = partner.ram_address(addr);
                    if let Some(byte) = partner.ram.get_mut(at) {
                        *byte = value;
                    }
                }
                0xDE80..=0xDEFF => {
                    partner.block = value & 0x3F;
                    if value & 0x40 != 0 {
                        partner.frozen = false;
                    }
                }
                _ => {}
            },
            Kind::Comal80 { register, .. } if registers => *register = value & 0xF0,
            Kind::MagicDesk { banks, bank } if registers => {
                let mask = banks.len().next_power_of_two() - 1;
                *bank = value & 0x3F & mask as u8;
            }
            Kind::GMod2 {
                eeprom, register, ..
            } if registers => {
                *register = value;
                let line = |bit: u8| value >> bit & 1 != 0;
                eeprom.set_lines(line(6), line(5), line(4));
            }
            _ => {}
        }
    }

    /// The NMI vector it puts in place of the KERNAL's. While Partner 128 is
    /// frozen it answers both bytes of the vector, and `$DEDE` is in its ROM.
    pub(crate) fn nmi_vector_byte(&self) -> Option<u8> {
        self.nmi().then_some(0xDE)
    }

    /// Whether it is pulling `/NMI` low.
    pub(crate) fn nmi(&self) -> bool {
        matches!(&self.kind, Kind::Partner(partner) if partner.frozen)
    }

    /// Press its button. Returns `false` when it has none.
    pub(crate) fn press_freeze(&mut self) -> bool {
        if let Kind::Partner(partner) = &mut self.kind {
            partner.frozen = true;
            return true;
        }
        false
    }

    /// One phi2 cycle, for the chips that take time to write.
    pub(crate) fn tick(&mut self) {
        if let Kind::GMod2 { flash, eeprom, .. } = &mut self.kind {
            flash.tick();
            eeprom.tick();
        }
    }
}

/// Comal 80's three sockets hold two ROMs each. Bits 5 and 6 pick the socket,
/// with 1 unused, and bit 4 the half.
fn comal80_rom(register: u8) -> usize {
    let socket = usize::from(register >> 5 & 3).saturating_sub(1);
    socket * 2 + usize::from(register >> 4 & 1)
}

fn flash_address(register: u8, offset: usize) -> u32 {
    u32::from(register & 0x1F) << 14 | offset as u32
}

/// `rom` repeated to fill an area, as a smaller chip's unused address lines
/// make it.
fn fill_area(rom: &[u8]) -> Result<Vec<u8>, String> {
    if rom.is_empty() || rom.len() > AREA || !rom.len().is_power_of_two() {
        return Err(format!("a {}-byte ROM does not fit", rom.len()));
    }
    Ok(rom.repeat(AREA / rom.len()))
}

/// A function ROM's bare contents: up to 32 KB from `$8000`. One that only fills
/// the low area shows in the high one too.
fn bare(rom: &[u8]) -> Result<Kind, String> {
    let (low, high) = match rom.len() {
        0x8000 => (rom[..AREA].to_vec(), rom[AREA..].to_vec()),
        _ => (fill_area(rom)?, fill_area(rom)?),
    };
    Ok(Kind::Generic {
        low: Some(low),
        high: Some(high),
    })
}

fn from_crt(crt: CrtCartridge) -> Result<Kind, String> {
    match crt.hardware_type {
        0 => generic(&crt),
        1 => Ok(Kind::Warpspeed {
            rom: only_rom(&crt, LOW)?,
        }),
        2 => Ok(Kind::Partner(Partner {
            rom: only_rom(&crt, LOW)?,
            ram: vec![0xFF; PARTNER_BLOCK * PARTNER_BLOCKS],
            block: 0,
            frozen: false,
        })),
        3 => {
            let roms: Vec<_> = crt
                .chips
                .iter()
                .map(|chip| whole_area(chip.load_address, &chip.data, HIGH))
                .collect::<Result<_, _>>()?;
            match roms.len() {
                6 => Ok(Kind::Comal80 { roms, register: 0 }),
                count => Err(format!("Comal 80 has 6 ROMs, and this has {count}")),
            }
        }
        4 => Ok(Kind::MagicDesk {
            banks: banked(&crt, MAGIC_DESK_BANKS)?,
            bank: 0,
        }),
        5 => Ok(Kind::GMod2 {
            flash: Flash040::new(banked(&crt, FLASH_SIZE / AREA)?.concat()),
            eeprom: M93c86::new(),
            register: 0,
        }),
        other => Err(format!("C128 cartridge type {other} is not supported")),
    }
}

/// One or two chips, each in one area or, at 32 KB, in both.
fn generic(crt: &CrtCartridge) -> Result<Kind, String> {
    let (mut low, mut high) = (None, None);
    for chip in &crt.chips {
        match (chip.load_address, chip.data.len()) {
            (LOW, 0x8000) => {
                low = Some(chip.data[..AREA].to_vec());
                high = Some(chip.data[AREA..].to_vec());
            }
            (LOW, _) => low = Some(fill_area(&chip.data)?),
            (HIGH, _) => high = Some(fill_area(&chip.data)?),
            (address, _) => return Err(format!("no cartridge ROM goes at ${address:04X}")),
        }
    }
    Ok(Kind::Generic { low, high })
}

fn whole_area(address: u16, rom: &[u8], expected: u16) -> Result<Vec<u8>, String> {
    if address != expected || rom.len() != AREA {
        return Err(format!(
            "expected a 16 KB ROM at ${expected:04X}, not {} bytes at ${address:04X}",
            rom.len()
        ));
    }
    Ok(rom.to_vec())
}

fn only_rom(crt: &CrtCartridge, address: u16) -> Result<Vec<u8>, String> {
    match crt.chips.as_slice() {
        [chip] => whole_area(chip.load_address, &chip.data, address),
        chips => Err(format!("expected one ROM, not {}", chips.len())),
    }
}

/// ROMs for the low area in bank order, with any bank left out reading `$FF`.
fn banked(crt: &CrtCartridge, limit: usize) -> Result<Vec<Vec<u8>>, String> {
    let mut banks = Vec::new();
    for chip in &crt.chips {
        let bank = usize::from(chip.bank);
        if bank >= limit {
            return Err(format!("bank {bank} is past the last, {}", limit - 1));
        }
        if banks.len() <= bank {
            banks.resize(bank + 1, vec![0xFF; AREA]);
        }
        banks[bank] = whole_area(chip.load_address, &chip.data, LOW)?;
    }
    Ok(banks)
}

#[cfg(test)]
mod tests {
    use super::*;
    use format198x_commodore_c64_crt::{CrtChip, encode_as};

    fn crt(hardware_type: u16, chips: &[(u16, u16, Vec<u8>)]) -> Result<C128Cartridge, String> {
        let chips = chips.iter().map(|(bank, load_address, data)| CrtChip {
            chip_type: 0,
            bank: *bank,
            load_address: *load_address,
            data: data.clone(),
        });
        let cart = CrtCartridge {
            hardware_type,
            exrom: true,
            game: true,
            name: "TEST".to_owned(),
            chips: chips.collect(),
        };
        let image = encode_as(&cart, CrtSystem::C128).expect("encodes");
        C128Cartridge::from_image(&image)
    }

    fn filled(value: u8) -> Vec<u8> {
        vec![value; AREA]
    }

    #[test]
    fn a_generic_cartridge_fills_the_areas_it_has_rom_for() {
        let mut small = vec![0x11; 0x1000];
        small[1] = 0x22;
        let cart = crt(0, &[(0, LOW, small)]).expect("4 KB");
        assert_eq!(cart.rom_read(0x8000), Some(0x11));
        assert_eq!(cart.rom_read(0xB001), Some(0x22), "repeated");
        assert_eq!(cart.rom_read(0xC000), None);
        let cart = crt(0, &[(0, HIGH, filled(0x33))]).expect("high");
        assert_eq!(cart.rom_read(0xBFFF), None);
        assert_eq!(cart.rom_read(0xFFFF), Some(0x33));
        let both = [filled(1), filled(2)].concat();
        for chips in [
            vec![(0, LOW, both)],
            vec![(0, LOW, filled(1)), (0, HIGH, filled(2))],
        ] {
            let cart = crt(0, &chips).expect("32 KB");
            assert_eq!(cart.rom_read(0x8000), Some(1));
            assert_eq!(cart.rom_read(0xC000), Some(2));
        }
    }

    #[test]
    fn a_bare_function_rom_is_known_by_its_header() {
        let mut rom = vec![0x55; 0x8000];
        assert!(C128Cartridge::from_image(&rom).is_err());
        rom[7..10].copy_from_slice(b"CBM");
        rom[0x4000] = 0x66;
        let cart = C128Cartridge::from_image(&rom).expect("32 KB");
        assert_eq!(cart.rom_read(0xC000), Some(0x66));
        rom.truncate(0x4000);
        let cart = C128Cartridge::from_image(&rom).expect("16 KB");
        assert_eq!(cart.rom_read(0xC007), Some(b'C'));
        rom.truncate(0x3000);
        assert!(C128Cartridge::from_image(&rom).is_err());
    }

    #[test]
    fn images_that_do_not_suit_their_type_are_refused() {
        assert!(crt(0, &[(0, 0xA000, filled(0))]).is_err());
        assert!(crt(0, &[(0, LOW, vec![0; 0x3000])]).is_err());
        assert!(crt(1, &[(0, LOW, vec![0; 0x2000])]).is_err());
        assert!(crt(2, &[(0, HIGH, filled(0))]).is_err());
        assert!(crt(3, &[(0, HIGH, filled(0))]).is_err());
        assert!(crt(4, &[(64, LOW, filled(0))]).is_err());
        assert!(crt(5, &[(32, LOW, filled(0))]).is_err());
        assert!(crt(6, &[(0, LOW, filled(0))]).is_err());
    }

    #[test]
    fn warpspeed_shows_two_pages_of_its_rom_in_the_io_area() {
        let mut rom = filled(0);
        rom[0x1E00] = 0xA1;
        rom[0x1FFF] = 0xA2;
        let mut cart = crt(1, &[(0, LOW, rom)]).expect("Warpspeed");
        assert_eq!(cart.io_read(0xDE00, 0), Some(0xA1));
        assert_eq!(cart.io_read(0xDFFF, 0), Some(0xA2));
        assert_eq!(cart.rom_read(0xDE00), Some(0xA1));
    }

    #[test]
    fn partner_has_ram_blocks_and_a_button() {
        let mut rom = filled(0);
        rom[0x1EDE] = 0xC3;
        let mut cart = crt(2, &[(0, LOW, rom)]).expect("Partner");
        assert_eq!(cart.io_read(0xDE00, 0), Some(0xFF));
        assert_eq!(cart.io_read(0xDEDE, 0), Some(0xC3));
        assert_eq!(cart.io_read(0xDF00, 0), None);
        cart.io_write(0xDE05, 0x11);
        cart.io_write(0xDEFF, 0x3F);
        assert_eq!(cart.io_read(0xDE05, 0), Some(0xFF), "another block");
        cart.io_write(0xD605, 0x22);
        assert_eq!(cart.io_read(0xDE05, 0), Some(0x22), "the VDC's write");

        assert!(!cart.nmi() && cart.press_freeze() && cart.nmi());
        assert_eq!(cart.nmi_vector_byte(), Some(0xDE));
        cart.io_write(0xDE80, 0x00);
        assert!(cart.nmi());
        cart.io_write(0xDE80, 0x40);
        assert!(!cart.nmi());
        assert_eq!(cart.nmi_vector_byte(), None);
        assert_eq!(cart.io_read(0xDE05, 0), Some(0x11), "block 0 again");
        cart.press_freeze();
        cart.reset();
        assert!(!cart.nmi());
        assert_eq!(cart.io_read(0xDE05, 0), Some(0x11), "RAM outlives a reset");
    }

    #[test]
    fn comal80_banks_six_roms_into_the_high_area() {
        let chips: Vec<_> = (0..6).map(|n| (n, HIGH, filled(n as u8))).collect();
        let mut cart = crt(3, &chips).expect("Comal 80");
        assert_eq!(cart.rom_read(0x8000), None);
        // Socket 1 is unused, and reads as socket 0.
        for (register, rom) in [
            (0x00, 0),
            (0x10, 1),
            (0x20, 0),
            (0x30, 1),
            (0x40, 2),
            (0x50, 3),
            (0x60, 4),
            (0x7F, 5),
        ] {
            cart.io_write(0xDE00, register);
            assert_eq!(cart.rom_read(0xC000), Some(rom), "{register:02X}");
            assert_eq!(cart.io_read(0xDE00, 0), Some(register & 0xF0));
        }
        cart.reset();
        assert_eq!(cart.rom_read(0xC000), Some(0));
    }

    #[test]
    fn magic_desk_banks_change_on_a_write_and_on_a_read() {
        let chips: Vec<_> = (0..3).map(|n| (n, LOW, filled(n as u8))).collect();
        let mut cart = crt(4, &chips).expect("Magic Desk");
        cart.io_write(0xDE00, 0x06); // three banks decode two bits
        assert_eq!(cart.rom_read(0x8000), Some(2));
        assert_eq!(cart.rom_read(0xC000), None);
        assert_eq!(cart.io_peek(0xDE00, 1), None);
        assert_eq!(cart.rom_read(0x8000), Some(2));
        assert_eq!(cart.io_read(0xDE00, 1), Some(1));
        assert_eq!(cart.rom_read(0x8000), Some(1));
        cart.io_write(0xDE00, 0x03);
        assert_eq!(cart.rom_read(0x8000), None, "no ROM there");
        cart.reset();
        assert_eq!(cart.rom_read(0x8000), Some(0));
    }

    #[test]
    fn gmod2_programs_its_flash_and_answers_for_its_eeprom() {
        let chips = [(0, LOW, filled(1)), (31, LOW, filled(0xFF))];
        let mut cart = crt(5, &chips).expect("GMod2");
        assert_eq!(cart.rom_read(0x8000), Some(1));
        assert_eq!(cart.rom_read(0xC000), None);
        let program = [(0x8555, 0xAA), (0x82AA, 0x55), (0x8555, 0xA0), (0x9000, 7)];
        cart.io_write(0xDE00, 31);
        for (addr, value) in program {
            cart.rom_write(addr, value);
        }
        assert_eq!(cart.rom_read(0x9000), Some(0xFF), "writes are off");
        cart.io_write(0xDE00, 0x80 | 31);
        for (addr, value) in program {
            cart.rom_write(addr, value);
        }
        assert_eq!(cart.rom_read(0x9000), Some(7));

        assert_eq!(
            cart.io_read(0xDE00, 0x12),
            None,
            "the EEPROM is not selected"
        );
        cart.io_write(0xDE00, 0x40);
        assert_eq!(cart.io_read(0xDE00, 0x12), Some(0x92), "ready");
        // Read word 0: its leading 0 follows the instruction.
        for bit in "1100000000000".bytes() {
            let data = (bit - b'0') << 4;
            cart.io_write(0xDE00, 0x40 | data);
            cart.io_write(0xDE00, 0x60 | data);
        }
        assert_eq!(cart.io_read(0xDE00, 0x12), Some(0x12));
    }
}
