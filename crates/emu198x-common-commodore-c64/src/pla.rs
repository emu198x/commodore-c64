//! The C64's PLA: what each address reaches, from the processor port's three
//! banking lines and the cartridge port's `/GAME` and `/EXROM`.
//!
//! The C64 and the C128 in C64 mode decode memory by the same rules, so the
//! rules live here and each machine supplies its own RAM and ROMs.

/// What the CPU reads at an address that no cartridge ROM covers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Selected {
    /// RAM.
    Ram,
    /// BASIC V2, `$A000-$BFFF`.
    Basic,
    /// The character ROM, `$D000-$DFFF`.
    CharacterRom,
    /// The I/O chips, `$D000-$DFFF`.
    Io,
    /// The KERNAL, `$E000-$FFFF`.
    Kernal,
}

/// What a CPU read of `addr` reaches, with `port` on the processor port's
/// pins: bit 0 is LORAM, bit 1 HIRAM and bit 2 CHAREN. `ultimax` is set while
/// a cartridge pulls `/GAME` low and leaves `/EXROM` high, which takes BASIC
/// and the KERNAL out of the map and leaves the I/O chips in it whatever the
/// port holds. It takes most of the RAM out too, so there
/// [`Selected::Ram`] means RAM only where [`ram_answers`] says so.
///
/// The character ROM shows with CHAREN low and either LORAM or HIRAM high,
/// not only with both.
#[must_use]
pub const fn select(port: u8, ultimax: bool, addr: u16) -> Selected {
    let (loram, hiram, charen) = (port & 1 != 0, port & 2 != 0, port & 4 != 0);
    match addr {
        0xA000..=0xBFFF if loram && hiram && !ultimax => Selected::Basic,
        0xD000..=0xDFFF if loram || hiram || ultimax => {
            if charen || ultimax {
                Selected::Io
            } else {
                Selected::CharacterRom
            }
        }
        0xE000..=0xFFFF if hiram && !ultimax => Selected::Kernal,
        _ => Selected::Ram,
    }
}

/// Whether the PLA lets RAM answer the CPU at `addr`, for a read where no ROM
/// or chip does, or for a write.
///
/// It always does without a cartridge in Ultimax mode. In that mode only the
/// first 4 KB of RAM is there: a write to `$8000-$9FFF` or `$E000-$FFFF`
/// reaches the cartridge alone, and nothing at all is connected at
/// `$1000-$7FFF`, `$A000-$BFFF` and `$C000-$CFFF` (Thomas Giesel, "The C64 PLA
/// Dissected", 2012, section 2.7 and table A.9). Nicolas Welte's dump of the
/// C128's 8721 PLA (1999) disables its RAM at the same addresses.
#[must_use]
pub const fn ram_answers(ultimax: bool, addr: u16) -> bool {
    !ultimax || addr < 0x1000
}

/// Whether the VIC-II reads the character ROM at `offset` in its 16 KB `bank`:
/// `$1000-$1FFF` of banks 0 and 2, except in Ultimax mode.
#[must_use]
pub const fn vic_reads_character_rom(ultimax: bool, bank: u8, offset: u16) -> bool {
    !ultimax && bank & 1 == 0 && offset & 0x3000 == 0x1000
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The eight settings of the port with no cartridge, as the Commodore 64
    /// Programmer's Reference Guide (1982) lists them.
    #[test]
    fn the_port_selects_the_eight_maps() {
        use Selected::{Basic, CharacterRom, Io, Kernal, Ram};
        for (port, a000, d000, e000) in [
            (0, Ram, Ram, Ram),
            (1, Ram, CharacterRom, Ram),
            (2, Ram, CharacterRom, Kernal),
            (3, Basic, CharacterRom, Kernal),
            (4, Ram, Ram, Ram),
            (5, Ram, Io, Ram),
            (6, Ram, Io, Kernal),
            (7, Basic, Io, Kernal),
        ] {
            assert_eq!(select(port, false, 0xA000), a000, "port {port}");
            assert_eq!(select(port, false, 0xBFFF), a000, "port {port}");
            assert_eq!(select(port, false, 0xD000), d000, "port {port}");
            assert_eq!(select(port, false, 0xE000), e000, "port {port}");
            assert_eq!(select(port, false, 0xFFFF), e000, "port {port}");
            for ram in [0x0000, 0x8000, 0x9FFF, 0xC000, 0xCFFF] {
                assert_eq!(select(port, false, ram), Ram, "port {port}");
            }
        }
    }

    #[test]
    fn ultimax_hides_the_roms_from_the_cpu_and_the_vic() {
        assert_eq!(select(7, true, 0xA000), Selected::Ram);
        assert_eq!(select(7, true, 0xE000), Selected::Ram);
        for port in 0..8 {
            assert_eq!(select(port, true, 0xD000), Selected::Io, "port {port}");
            assert_eq!(select(port, true, 0xDFFF), Selected::Io, "port {port}");
        }
        assert!(!vic_reads_character_rom(true, 0, 0x1000));
    }

    #[test]
    fn ultimax_leaves_only_the_first_4_kb_of_ram() {
        for addr in 0..=0xFFFF {
            assert!(ram_answers(false, addr), "${addr:04X}");
            assert_eq!(ram_answers(true, addr), addr <= 0x0FFF, "${addr:04X}");
        }
    }

    #[test]
    fn the_vic_sees_the_character_rom_in_banks_0_and_2() {
        for bank in 0..4 {
            let seen = bank == 0 || bank == 2;
            assert_eq!(vic_reads_character_rom(false, bank, 0x1000), seen);
            assert_eq!(vic_reads_character_rom(false, bank, 0x1FFF), seen);
            assert!(!vic_reads_character_rom(false, bank, 0x0FFF));
            assert!(!vic_reads_character_rom(false, bank, 0x2000));
        }
    }
}
