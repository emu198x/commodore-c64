//! C64 mode: the C64's own BASIC and KERNAL, and whether they have taken over.
//!
//! Setting MCR bit 6 takes the MMU's registers out of the memory map and puts
//! the C64's PLA rules in charge (`emu198x_common_commodore_c64::pla`). With
//! no registers left to write, only a reset goes back. The RAM bank in the
//! configuration register stays as it was.
//!
//! A real C128 holds the two ROMs in one 16 KB chip, 251913-01, whose halves
//! are the C64's own 901226-01 and 901227-03. C128 mode cannot read them, so a
//! machine without them runs, and says what it lacks on entering C64 mode.

use serde::{Deserialize, Serialize};

use crate::{RomError, checked};

const ROM_SIZE: usize = 0x2000;

/// The C64 half of a C128: its two ROMs, if fitted, and whether the machine is
/// in C64 mode.
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct C64Mode {
    state: State,
    roms: Option<Roms>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
enum State {
    /// C128 mode.
    #[default]
    Off,
    /// C64 mode.
    On,
    /// C64 mode was entered without the ROMs, so [`notice_rom`] runs.
    WithoutRoms,
}

#[derive(Clone, Serialize, Deserialize)]
struct Roms {
    basic: Vec<u8>,
    kernal: Vec<u8>,
}

impl C64Mode {
    /// C128 mode, with C64 BASIC V2 and the C64 KERNAL fitted.
    ///
    /// # Errors
    ///
    /// A ROM that is not 8 KB.
    pub fn with_roms(basic: &[u8], kernal: &[u8]) -> Result<Self, RomError> {
        Ok(Self {
            state: State::Off,
            roms: Some(Roms {
                basic: checked("C64 BASIC", basic, ROM_SIZE)?,
                kernal: checked("C64 KERNAL", kernal, ROM_SIZE)?,
            }),
        })
    }

    /// Whether the machine is in C64 mode.
    #[must_use]
    pub fn active(&self) -> bool {
        self.state != State::Off
    }

    /// Whether the C64's ROMs are fitted.
    #[must_use]
    pub fn has_roms(&self) -> bool {
        self.roms.is_some()
    }

    /// The same ROMs after a reset, which always goes back to C128 mode.
    #[must_use]
    pub fn after_reset(&self) -> Self {
        Self {
            state: State::Off,
            roms: self.roms.clone(),
        }
    }

    /// This state, from a save, on a machine with `fitted`'s ROMs. They stay
    /// if the save has none of its own.
    #[must_use]
    pub fn or_roms_of(mut self, fitted: &Self) -> Self {
        if self.roms.is_none() {
            self.roms.clone_from(&fitted.roms);
        }
        self
    }

    /// Check a state from a save.
    pub(crate) fn validated(self) -> Result<Self, RomError> {
        if let Some(roms) = &self.roms {
            Self::with_roms(&roms.basic, &roms.kernal)?;
        }
        Ok(self)
    }

    /// MCR bit 6 has been set.
    pub(crate) fn enter(&mut self) {
        self.state = if self.has_roms() {
            State::On
        } else {
            State::WithoutRoms
        };
    }

    pub(crate) fn basic(&self, offset: u16) -> u8 {
        match &self.roms {
            Some(roms) if self.state == State::On => roms.basic[usize::from(offset)],
            _ => 0xFF,
        }
    }

    pub(crate) fn kernal(&self, offset: u16) -> u8 {
        match &self.roms {
            Some(roms) if self.state == State::On => roms.kernal[usize::from(offset)],
            _ => NOTICE_ROM[usize::from(offset)],
        }
    }
}

/// What the screen says when the C64's ROMs are missing.
const NOTICE: [&[u8]; 6] = [
    b"C64 MODE NEEDS THE C64'S OWN ROMS,",
    b"AND THEY ARE NOT INSTALLED.",
    b"",
    b"PUT THE C64 BASIC AND KERNAL WITH YOUR",
    b"OTHER C64 ROMS, THEN START AGAIN.",
    b"RESET GOES BACK TO C128 MODE.",
];
/// Where the notice sits in [`NOTICE_ROM`], and how long it is on screen.
const NOTICE_AT: usize = 0x0100;
const NOTICE_LEN: u8 = (NOTICE.len() * 40) as u8;
const RTI_AT: usize = 0x00FF;

/// The 8502 program that shows [`NOTICE`], for `$E000`. It is this emulator's
/// own, and no part of it comes from a Commodore ROM.
static NOTICE_ROM: [u8; ROM_SIZE] = notice_rom();

const fn notice_rom() -> [u8; ROM_SIZE] {
    #[rustfmt::skip]
    const CODE: &[u8] = &[
        0x78, 0xD8, 0xA2, 0xFF, 0x9A,                   // SEI, CLD, LDX #$FF, TXS
        0xA9, 0x37, 0x85, 0x01, 0xA9, 0x2F, 0x85, 0x00, // the port: ROMs and I/O in
        0xA9, 0x3F, 0x8D, 0x02, 0xDD,                   // VIC bank 0
        0xA9, 0x07, 0x8D, 0x00, 0xDD,
        0xA9, 0x1B, 0x8D, 0x11, 0xD0,                   // text, 25 lines
        0xA9, 0x08, 0x8D, 0x16, 0xD0,                   // 40 columns
        0xA9, 0x14, 0x8D, 0x18, 0xD0,                   // screen $0400, character ROM
        0xA9, 0x06, 0x8D, 0x20, 0xD0, 0x8D, 0x21, 0xD0, // blue
        0xA2, 0x00, 0x8E, 0x15, 0xD0,                   // no sprites; LDX #0
        // clear:
        0xA9, 0x20,
        0x9D, 0x00, 0x04, 0x9D, 0x00, 0x05,             // spaces
        0x9D, 0x00, 0x06, 0x9D, 0xE8, 0x06,
        0xA9, 0x01,
        0x9D, 0x00, 0xD8, 0x9D, 0x00, 0xD9,             // white
        0x9D, 0x00, 0xDA, 0x9D, 0xE8, 0xDA,
        0xE8, 0xD0, 0xE1,                               // INX, BNE clear
        // copy:
        0xBD, 0x00, 0xE1, 0x9D, 0x78, 0x04,             // from the fourth line
        0xE8, 0xE0, NOTICE_LEN, 0xD0, 0xF5,             // INX, CPX, BNE copy
        // stop:
        0xF0, 0xFE,                                     // BEQ stop
    ];
    let mut rom = [0xFF; ROM_SIZE];
    let mut at = 0;
    while at < CODE.len() {
        rom[at] = CODE[at];
        at += 1;
    }
    rom[RTI_AT] = 0x40;
    let mut row = 0;
    while row < NOTICE.len() {
        let mut column = 0;
        while column < 40 {
            let character = if column < NOTICE[row].len() {
                NOTICE[row][column]
            } else {
                b' '
            };
            // Letters are 1-26 on the screen, and the rest are as in ASCII.
            rom[NOTICE_AT + row * 40 + column] = character & 0x3F;
            column += 1;
        }
        row += 1;
    }
    // NMI, reset, IRQ.
    let vectors = [RTI_AT, 0, RTI_AT];
    let mut vector = 0;
    while vector < vectors.len() {
        rom[0x1FFA + vector * 2] = vectors[vector] as u8;
        rom[0x1FFB + vector * 2] = 0xE0;
        vector += 1;
    }
    rom
}
