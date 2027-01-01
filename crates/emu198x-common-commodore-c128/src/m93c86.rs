//! M93C86: a 2 KB serial EEPROM on four wires, which the GMod2-C128 cartridge
//! keeps its saves in.
//!
//! Wired as 1,024 words of 16 bits. Chip select frames an instruction and each
//! rising clock edge takes one bit: a 1 to start, two bits of operation, then
//! ten of address. Reads shift out a 0 and then words, highest bit first, for
//! as long as the clock runs. Writes and erases begin when chip select falls,
//! and until they finish the output reads 0 for busy.

use serde::{Deserialize, Serialize};

const WORDS: usize = 1024;
const ADDRESS_BITS: u32 = 10;
/// Start bit, operation and address.
const INSTRUCTION_BITS: u32 = 3 + ADDRESS_BITS;
/// The longest the data sheet lets a write or an erase take, 5 ms, in cycles
/// at about 1 MHz.
const WRITE_CYCLES: u16 = 5_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum State {
    /// Taking in an instruction, or waiting for its start bit.
    Instruction,
    /// Sending words, with the next bit's place in the current one.
    Reading { address: u16, bit: u8 },
    /// A whole instruction is in. What it writes waits for chip select.
    Complete(Option<Write>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum Write {
    Word(u16, u16),
    All(u16),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct M93c86 {
    words: Vec<u16>,
    state: State,
    /// The bits of the instruction so far, from its start bit.
    shift: u32,
    bits: u32,
    select: bool,
    clock: bool,
    output: bool,
    writes_enabled: bool,
    /// Cycles until the write in progress is done.
    busy: u16,
}

impl M93c86 {
    /// An erased chip: every bit is set.
    pub(crate) fn new() -> Self {
        Self {
            words: vec![0xFFFF; WORDS],
            state: State::Instruction,
            shift: 0,
            bits: 0,
            select: false,
            clock: false,
            output: true,
            writes_enabled: false,
            busy: 0,
        }
    }

    /// Drive the three input lines.
    pub(crate) fn set_lines(&mut self, select: bool, clock: bool, data: bool) {
        if select != self.select {
            self.select = select;
            if !select && let State::Complete(Some(write)) = self.state {
                self.write(write);
            }
            self.state = State::Instruction;
            self.shift = 0;
            self.bits = 0;
            self.output = true;
        }
        let rising = clock && !self.clock;
        self.clock = clock;
        if select && rising && self.busy == 0 {
            self.clock_in(data);
        }
    }

    /// The output line: data while reading, and whether it is ready otherwise.
    pub(crate) fn output(&self) -> bool {
        self.output && self.busy == 0
    }

    pub(crate) fn tick(&mut self) {
        self.busy = self.busy.saturating_sub(1);
    }

    fn clock_in(&mut self, data: bool) {
        match self.state {
            State::Instruction => {
                if self.bits == 0 && !data {
                    return;
                }
                self.shift = self.shift << 1 | u32::from(data);
                self.bits += 1;
                self.decode();
            }
            State::Reading { address, bit } => {
                let word = self.words[usize::from(address) % WORDS];
                self.output = word >> bit & 1 != 0;
                self.state = match bit {
                    0 => State::Reading {
                        address: (address + 1) % WORDS as u16,
                        bit: 15,
                    },
                    _ => State::Reading {
                        address,
                        bit: bit - 1,
                    },
                };
            }
            State::Complete(_) => {}
        }
    }

    /// Act on the instruction once enough of it is in.
    fn decode(&mut self) {
        if self.bits < INSTRUCTION_BITS {
            return;
        }
        let data = self.shift as u16;
        let head = self.shift >> (self.bits - INSTRUCTION_BITS);
        let address = head as u16 & (WORDS as u16 - 1);
        // The top two address bits tell the operations numbered 0 apart.
        let (operation, extended) = (head >> ADDRESS_BITS & 3, address >> 8);
        let whole = self.bits == INSTRUCTION_BITS + 16;
        self.state = match (operation, extended) {
            (0b10, _) => {
                self.output = false;
                State::Reading { address, bit: 15 }
            }
            (0b11, _) => State::Complete(Some(Write::Word(address, 0xFFFF))),
            (0b00, 0b10) => State::Complete(Some(Write::All(0xFFFF))),
            (0b00, 0b00 | 0b11) => {
                self.writes_enabled = extended == 0b11;
                State::Complete(None)
            }
            (0b01, _) if whole => State::Complete(Some(Write::Word(address, data))),
            (0b00, _) if whole => State::Complete(Some(Write::All(data))),
            _ => State::Instruction,
        };
    }

    fn write(&mut self, write: Write) {
        if !self.writes_enabled {
            return;
        }
        match write {
            Write::Word(address, word) => self.words[usize::from(address) % WORDS] = word,
            Write::All(word) => self.words.fill(word),
        }
        self.busy = WRITE_CYCLES;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn send(chip: &mut M93c86, bits: &str) {
        for bit in bits.bytes().filter(|bit| *bit != b' ') {
            chip.set_lines(true, false, bit == b'1');
            chip.set_lines(true, true, bit == b'1');
        }
    }

    fn instruction(chip: &mut M93c86, bits: &str) {
        chip.set_lines(false, false, false);
        send(chip, bits);
        chip.set_lines(false, false, false);
    }

    fn finish(chip: &mut M93c86) {
        chip.set_lines(true, false, false);
        assert!(!chip.output(), "busy");
        for _ in 0..WRITE_CYCLES {
            chip.tick();
        }
        assert!(chip.output(), "ready");
    }

    fn read(chip: &mut M93c86, address: u16, count: usize) -> Vec<u16> {
        chip.set_lines(false, false, false);
        send(chip, &format!("110 {address:010b}"));
        assert!(!chip.output(), "a 0 comes before the data");
        (0..count)
            .map(|_| {
                (0..16).fold(0, |word, _| {
                    send(chip, "0");
                    word << 1 | u16::from(chip.output())
                })
            })
            .collect()
    }

    #[test]
    fn a_word_is_written_only_once_writes_are_enabled() {
        let mut chip = M93c86::new();
        let write = format!("0 101 {:010b} {:016b}", 1023, 0x1234);
        instruction(&mut chip, &write);
        assert_eq!(read(&mut chip, 1023, 1), [0xFFFF]);

        instruction(&mut chip, "100 11 00000000");
        instruction(&mut chip, &write);
        finish(&mut chip);
        assert_eq!(read(&mut chip, 1023, 2), [0x1234, 0xFFFF], "and it wraps");

        instruction(&mut chip, "100 00 00000000");
        instruction(&mut chip, &format!("111 {:010b}", 1023));
        assert_eq!(read(&mut chip, 1023, 1), [0x1234], "disabled again");
    }

    #[test]
    fn it_erases_a_word_and_fills_and_erases_the_chip() {
        let mut chip = M93c86::new();
        instruction(&mut chip, "100 11 00000000");
        instruction(&mut chip, &format!("100 01 00000000 {:016b}", 0xABCD));
        finish(&mut chip);
        assert_eq!(read(&mut chip, 6, 2), [0xABCD, 0xABCD]);
        instruction(&mut chip, &format!("111 {:010b}", 7));
        finish(&mut chip);
        assert_eq!(read(&mut chip, 6, 2), [0xABCD, 0xFFFF]);
        instruction(&mut chip, "100 10 00000000");
        finish(&mut chip);
        assert_eq!(read(&mut chip, 6, 1), [0xFFFF]);
    }

    #[test]
    fn an_instruction_cut_short_does_nothing() {
        let mut chip = M93c86::new();
        instruction(&mut chip, "100 11 00000000");
        instruction(&mut chip, "101 0000000000 1111");
        assert!(chip.output(), "not busy");
        assert_eq!(read(&mut chip, 0, 1), [0xFFFF]);
    }
}
