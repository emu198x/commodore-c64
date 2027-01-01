//! A 17xx RAM Expansion Unit: expansion RAM and the controller that moves
//! blocks between it and the C64.
//!
//! The registers sit at `$DF00-$DF0A` (*1764 RAM Expansion Module User's
//! Guide*, Commodore, 1986). A transfer starts on the cycle after the command
//! is written, or after the next write to `$FF00`. The controller then holds
//! the CPU off the bus and uses each cycle the VIC-II leaves free: one per
//! byte, or two to swap a byte. Its registers don't answer until it is done.
//!
//! What it does as BA falls, and the odd cycles after a failed verify, come
//! from programs in VICE's test suite whose expected results were recorded on
//! real machines (`testprogs/REU`: `reutiming2`, `badoublewrite` and
//! `bonzai/spritetiming`).

use serde::{Deserialize, Serialize};

/// `$DF00`: an enabled interrupt is waiting.
const INTERRUPT_PENDING: u8 = 0x80;
/// `$DF00`: the whole block was transferred.
const END_OF_BLOCK: u8 = 0x40;
/// `$DF00`: a verify found a difference.
const FAULT: u8 = 0x20;

/// `$DF01`: start a transfer.
const EXECUTE: u8 = 0x80;
/// `$DF01`: restore the programmed addresses and length afterwards.
const AUTOLOAD: u8 = 0x20;
/// `$DF01`: start at once instead of at the next write to `$FF00`.
const FF00_DISABLED: u8 = 0x10;

/// `$DF0A`: keep the C64 address fixed.
const FIX_C64: u8 = 0x80;
/// `$DF0A`: keep the REU address fixed.
const FIX_REU: u8 = 0x40;

/// The registers and RAM. A save holds exactly these fields in this order.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct ReuState {
    ram: Vec<u8>,
    /// `$DF00` flags.
    status: u8,
    /// `$DF01`. Bits 1-0 are the transfer type.
    command: u8,
    /// Working registers, which advance during a transfer.
    c64_addr: u16,
    reu_addr: u32,
    /// Bytes left. Zero stands for 65,536.
    length: u16,
    /// The last-written values, which autoload restores.
    c64_base: u16,
    reu_base: u32,
    length_base: u16,
    /// `$DF09`.
    irq_mask: u8,
    /// `$DF0A`.
    addr_control: u8,
    /// A transfer is waiting for a write to `$FF00`.
    ff00_armed: bool,
    /// The `/IRQ` line is held.
    irq: bool,
}

/// Where a transfer has got to, beyond what the registers hold.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Stage {
    /// Nothing has been transferred.
    #[default]
    Start,
    /// A fetch has written its first byte, but too late to count it.
    Uncounted,
    /// The first or only access for a byte.
    Byte,
    /// A swap has read this from the C64 and has yet to write.
    SwapWrite(u8),
    /// A swap has read this but couldn't write, and is due to read again.
    SwapRead(u8),
    /// A verify has failed with bytes left, which costs one more cycle.
    Failed,
}

/// The bus access a REU transfer makes in a cycle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DmaAccess {
    /// The cycle passes without one.
    None,
    /// Read this address.
    Read(u16),
    /// Write this byte there.
    Write(u16, u8),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Stash,
    Fetch,
    Swap,
    Verify,
}

impl ReuState {
    /// Whether it has no RAM, which no unit could.
    pub(crate) fn has_no_ram(&self) -> bool {
        self.ram.is_empty()
    }
}

#[derive(Clone)]
pub(crate) struct Reu {
    state: ReuState,
    transfer: Option<Stage>,
    /// The REU address bits that count. The controller has 19, and a 1700
    /// uses 17 of them.
    block: u32,
    /// The bank bits that are kept. A unit of more than 512K adds a latch for
    /// the others.
    banks: u8,
    /// `$DF00` bit 4: fitted with 256K chips, as all but the 1700 are.
    size: u8,
}

/// `word` with one byte replaced.
fn with_byte(word: u16, high: bool, value: u8) -> u16 {
    let [low, top] = word.to_le_bytes();
    u16::from_le_bytes(if high { [low, value] } else { [value, top] })
}

impl Reu {
    pub(crate) fn new(size_bytes: usize) -> Self {
        Self::from_state(ReuState {
            ram: vec![0; size_bytes.max(0x20000)],
            status: 0,
            command: 0,
            c64_addr: 0,
            reu_addr: 0,
            length: 0,
            c64_base: 0,
            reu_base: 0,
            length_base: 0,
            irq_mask: 0,
            addr_control: 0,
            ff00_armed: false,
            irq: false,
        })
    }

    /// A unit with no transfer in progress.
    pub(crate) fn from_state(state: ReuState) -> Self {
        let kib = state.ram.len() / 1024;
        Self {
            block: if kib <= 128 { 0x1_FFFF } else { 0x7_FFFF },
            banks: if kib <= 512 { 0x07 } else { 0xFF },
            size: if kib <= 128 { 0 } else { 0x10 },
            state,
            transfer: None,
        }
    }

    pub(crate) fn state(&self) -> &ReuState {
        &self.state
    }

    pub(crate) fn transfer(&self) -> Option<Stage> {
        self.transfer
    }

    pub(crate) fn set_transfer(&mut self, transfer: Option<Stage>) {
        self.transfer = transfer;
    }

    pub(crate) fn irq(&self) -> bool {
        self.state.irq
    }

    /// The register at `addr`, or `None` where the controller doesn't answer.
    /// The registers repeat every 32 bytes, and the unused ones read as `$FF`.
    pub(crate) fn read(&mut self, addr: u16) -> Option<u8> {
        let value = self.peek(addr)?;
        if addr & 0xFF1F == 0xDF00 {
            // Reading the status clears the flags and the IRQ line.
            self.state.status = 0;
            self.state.irq = false;
        }
        Some(value)
    }

    /// What [`Self::read`] would give, without its side effects.
    pub(crate) fn peek(&self, addr: u16) -> Option<u8> {
        if self.transfer.is_some() || addr < 0xDF00 {
            return None;
        }
        let state = &self.state;
        Some(match addr & 0xFF1F {
            0xDF00 => state.status | self.size,
            0xDF01 => state.command,
            0xDF02 => state.c64_addr as u8,
            0xDF03 => (state.c64_addr >> 8) as u8,
            0xDF04 => state.reu_addr as u8,
            0xDF05 => (state.reu_addr >> 8) as u8,
            0xDF06 => (state.reu_addr >> 16) as u8 | 0xF8,
            0xDF07 => state.length as u8,
            0xDF08 => (state.length >> 8) as u8,
            0xDF09 => state.irq_mask | 0x1F,
            0xDF0A => state.addr_control | 0x3F,
            _ => 0xFF,
        })
    }

    /// Write a register. Returns `false` where the controller doesn't answer.
    ///
    /// Writing either byte of an address or the length also reloads the other
    /// byte from its last-written value.
    pub(crate) fn write(&mut self, addr: u16, value: u8) -> bool {
        let addr = addr & 0xFF1F;
        if self.transfer.is_some() || !(0xDF00..=0xDF0A).contains(&addr) {
            return false;
        }
        let state = &mut self.state;
        let high = addr & 1 != 0;
        match addr {
            0xDF01 => {
                state.command = value;
                state.ff00_armed = value & (EXECUTE | FF00_DISABLED) == EXECUTE;
                if value & EXECUTE != 0 && !state.ff00_armed {
                    self.start();
                }
            }
            0xDF02 | 0xDF03 => {
                state.c64_base = with_byte(state.c64_base, high, value);
                state.c64_addr = state.c64_base;
            }
            0xDF04 | 0xDF05 => {
                let low = with_byte(state.reu_base as u16, high, value);
                state.reu_base = state.reu_base & 0xFF_0000 | u32::from(low);
                state.reu_addr = state.reu_addr & 0xFF_0000 | u32::from(low);
            }
            0xDF06 => {
                let bank = u32::from(value & self.banks) << 16;
                state.reu_base = state.reu_base & 0xFFFF | bank;
                state.reu_addr = state.reu_addr & 0xFFFF | bank;
            }
            0xDF07 | 0xDF08 => {
                state.length_base = with_byte(state.length_base, !high, value);
                state.length = state.length_base;
            }
            0xDF09 => {
                state.irq_mask = value;
                self.raise_irq(self.state.status);
            }
            0xDF0A => state.addr_control = value,
            // The status is read-only.
            _ => {}
        }
        true
    }

    /// The CPU has written to `$FF00`.
    pub(crate) fn ff00_write(&mut self) {
        if self.state.ff00_armed {
            self.start();
        }
    }

    fn start(&mut self) {
        self.state.ff00_armed = false;
        self.transfer = Some(Stage::default());
    }

    fn kind(&self) -> Kind {
        match self.state.command & 0x03 {
            0 => Kind::Stash,
            1 => Kind::Fetch,
            2 => Kind::Swap,
            _ => Kind::Verify,
        }
    }

    fn cell(&self) -> usize {
        self.state.reu_addr as usize % self.state.ram.len()
    }

    /// The access the transfer makes next, once it has the bus.
    pub(crate) fn next_access(&self) -> DmaAccess {
        let Some(stage) = self.transfer else {
            return DmaAccess::None;
        };
        let addr = self.state.c64_addr;
        match stage {
            Stage::Start | Stage::Uncounted | Stage::Byte if self.kind() == Kind::Fetch => {
                DmaAccess::Write(addr, self.state.ram[self.cell()])
            }
            Stage::Start | Stage::Uncounted | Stage::Byte | Stage::SwapRead(_) => {
                DmaAccess::Read(addr)
            }
            Stage::SwapWrite(_) => DmaAccess::Write(addr, self.state.ram[self.cell()]),
            // A last byte is still compared.
            Stage::Failed if self.state.length == 1 => DmaAccess::Read(addr),
            Stage::Failed => DmaAccess::None,
        }
    }

    /// Start a cycle of the transfer. Returns whether it uses the bus, in
    /// which case [`Self::finish_access`] must follow.
    ///
    /// `ba_low` is how many cycles the VIC-II has held BA low for, including
    /// this one, and `aec_low` is whether it has taken the bus.
    pub(crate) fn begin_cycle(&mut self, ba_low: u8, aec_low: bool) -> bool {
        let last = self.state.length == 1;
        match (self.kind(), self.transfer) {
            // A fetch that starts as BA falls writes its first byte, but writes
            // it again when BA is back.
            (Kind::Fetch, Some(Stage::Start)) if ba_low == 1 => {
                self.transfer = Some(Stage::Uncounted);
                true
            }
            (_, Some(Stage::Start)) => ba_low == 0,
            // A swap alternates between reading and writing whether or not it
            // has the bus, and goes back to reading if it couldn't write. It
            // reads until the VIC-II takes the bus, but writes only while BA
            // is high. For its last byte those two are the other way round.
            (Kind::Swap, Some(Stage::Byte)) => ba_low <= 1,
            (Kind::Swap, Some(Stage::SwapRead(held))) => {
                let reads = ba_low <= 1 || (!last && !aec_low);
                if !reads {
                    self.transfer = Some(Stage::SwapWrite(held));
                }
                reads
            }
            (Kind::Swap, Some(Stage::SwapWrite(held))) => {
                let writes = ba_low == 0 || (last && ba_low > 1 && !aec_low);
                if !writes {
                    self.transfer = Some(Stage::SwapRead(held));
                }
                writes
            }
            // A fetch stops a cycle late, except before its last byte.
            (Kind::Fetch, _) => ba_low == 0 || (ba_low == 1 && !last),
            _ => ba_low == 0,
        }
    }

    /// Complete the access from [`Self::next_access`]. `data` is the byte that
    /// was on the bus.
    pub(crate) fn finish_access(&mut self, data: u8) {
        let Some(stage) = self.transfer.replace(Stage::Byte) else {
            return;
        };
        let cell = self.cell();
        match (stage, self.kind()) {
            (Stage::Uncounted, _) => return,
            (Stage::Start | Stage::Byte, Kind::Swap) | (Stage::SwapRead(_), _) => {
                self.transfer = Some(Stage::SwapWrite(data));
                return;
            }
            (Stage::Start | Stage::Byte, Kind::Verify) => {
                let equal = self.state.ram[cell] == data;
                let last = self.advance();
                match (equal, last) {
                    (true, true) => self.finish(END_OF_BLOCK),
                    (true, false) => {}
                    (false, true) => self.finish(FAULT | END_OF_BLOCK),
                    (false, false) => self.transfer = Some(Stage::Failed),
                }
                return;
            }
            (Stage::Failed, _) => {
                let ended = self.state.length == 1 && self.state.ram[cell] == data;
                self.finish(FAULT | if ended { END_OF_BLOCK } else { 0 });
                return;
            }
            (Stage::Start | Stage::Byte, Kind::Stash) => self.state.ram[cell] = data,
            (Stage::Start | Stage::Byte, Kind::Fetch) => {}
            (Stage::SwapWrite(from_c64), _) => self.state.ram[cell] = from_c64,
        }
        if self.advance() {
            self.finish(END_OF_BLOCK);
        }
    }

    /// Step the addresses and length past a byte. Returns whether it was the
    /// last, which leaves the length at 1.
    fn advance(&mut self) -> bool {
        let state = &mut self.state;
        if state.addr_control & FIX_C64 == 0 {
            state.c64_addr = state.c64_addr.wrapping_add(1);
        }
        if state.addr_control & FIX_REU == 0 {
            let addr = state.reu_addr;
            state.reu_addr = addr & !self.block | (addr + 1) & self.block;
        }
        if state.length == 1 {
            return true;
        }
        state.length = state.length.wrapping_sub(1);
        false
    }

    /// End the transfer with `flags` as its outcome.
    fn finish(&mut self, flags: u8) {
        self.transfer = None;
        let state = &mut self.state;
        if state.command & AUTOLOAD != 0 {
            state.c64_addr = state.c64_base;
            state.reu_addr = state.reu_base;
            state.length = state.length_base;
        }
        state.command = state.command & !EXECUTE | FF00_DISABLED;
        state.status |= flags;
        self.raise_irq(flags);
    }

    /// Interrupt if any of `flags` is enabled.
    fn raise_irq(&mut self, flags: u8) {
        let state = &mut self.state;
        if state.irq_mask & 0x80 != 0 && state.irq_mask & flags & (END_OF_BLOCK | FAULT) != 0 {
            state.status |= INTERRUPT_PENDING;
            state.irq = true;
        }
    }
}
