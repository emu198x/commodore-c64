//! The empty ROM socket inside the C128, U36, for a function ROM.
//!
//! The MMU maps it in the same two 16 KB areas as a cartridge's: the low one at
//! `$8000-$BFFF` and the high one at `$C000-$FFFF`. The KERNAL looks for `CBM`
//! seven bytes into each, and starts what it finds there (*Commodore 128
//! Programmer's Reference Guide*, 1986). SuperChip (1986) was made
//! for it.

use serde::{Deserialize, Serialize};

/// The size of the two areas together.
const SIZE: usize = 0x8000;

/// A ROM for the internal socket.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InternalRom {
    /// 16 or 32 KB.
    rom: Vec<u8>,
}

impl InternalRom {
    /// Read the bare contents of a ROM. A 32 KB one fills both areas, and a
    /// 16 KB one shows in each, as in VICE 3.10 (`src/c128/functionrom.c`).
    ///
    /// # Errors
    ///
    /// The image is neither 16 KB nor 32 KB.
    pub fn from_image(image: &[u8]) -> Result<Self, String> {
        let rom = Self {
            rom: image.to_vec(),
        };
        rom.check()?;
        Ok(rom)
    }

    /// Whether this is a size the socket takes, which a damaged save may not
    /// hold.
    ///
    /// # Errors
    ///
    /// The ROM is neither 16 KB nor 32 KB.
    pub fn check(&self) -> Result<(), String> {
        match self.rom.len() {
            0x4000 | SIZE => Ok(()),
            length => Err(format!(
                "the internal ROM socket takes a bare 16 KB or 32 KB ROM, not {length} bytes"
            )),
        }
    }

    /// The byte at `addr`, from `$8000` up.
    pub(crate) fn read(&self, addr: u16) -> u8 {
        self.rom[usize::from(addr) % self.rom.len()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_32k_rom_fills_both_areas_and_a_16k_one_shows_in_each() {
        let mut image = vec![0x11; 0x4000];
        image.extend(vec![0x22; 0x4000]);
        image[0] = 0x80;
        image[0x7FFF] = 0xFF;
        let rom = InternalRom::from_image(&image).expect("32 KB");
        let seen = [0x8000, 0xBFFF, 0xC000, 0xFFFF].map(|addr| rom.read(addr));
        assert_eq!(seen, [0x80, 0x11, 0x22, 0xFF]);

        let rom = InternalRom::from_image(&image[..0x4000]).expect("16 KB");
        let seen = [0x8000, 0xBFFF, 0xC000, 0xFFFF].map(|addr| rom.read(addr));
        assert_eq!(seen, [0x80, 0x11, 0x80, 0x11]);
    }

    #[test]
    fn other_sizes_do_not_fit() {
        for length in [0, 0x2000, 0x4040, 0x8001] {
            assert!(InternalRom::from_image(&vec![0; length]).is_err());
        }
    }
}
