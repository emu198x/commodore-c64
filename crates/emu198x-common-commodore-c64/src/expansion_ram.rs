//! RAM plugged into the cartridge port: a GeoRAM, a 17xx REU, or both.
//!
//! The C64 and the C128 have the same port. What a REU transfer finds at an
//! address is the machine's business, so it makes the accesses and this says
//! which.

use emu198x_mos_vic_ii::Vic;
use serde::{Deserialize, Serialize};

pub use crate::reu::DmaAccess;
use crate::reu::{Reu, ReuState, Stage};

/// A GeoRAM-style paged RAM expansion. The CPU sees a 256-byte window at
/// `$DE00-$DEFF` into a much larger backing store, positioned by a block
/// register (`$DFFF`, 16 KiB granularity) and a page register (`$DFFE`,
/// 256-byte granularity within the block).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct GeoRam {
    ram: Vec<u8>,
    page: u8,
    block: u8,
}

impl GeoRam {
    fn new(size_bytes: usize) -> Self {
        Self {
            ram: vec![0; size_bytes.max(0x4000)],
            page: 0,
            block: 0,
        }
    }

    /// Mask for the block register, derived from the backing size (one bit per
    /// 16 KiB block; sizes are powers of two, so this is `blocks - 1`).
    fn block_mask(&self) -> u8 {
        let blocks = (self.ram.len() / 0x4000).max(1);
        u8::try_from(blocks - 1).unwrap_or(0xFF)
    }

    /// Backing-store index for one `$DE00` window offset.
    fn window_index(&self, offset: u8) -> usize {
        (usize::from(self.block) << 14) | (usize::from(self.page) << 8) | usize::from(offset)
    }

    /// The byte at `addr`, or `None` outside the window. The registers are
    /// write-only.
    fn read(&self, addr: u16) -> Option<u8> {
        (0xDE00..=0xDEFF)
            .contains(&addr)
            .then(|| self.ram.get(self.window_index(addr as u8)).copied())?
    }

    /// Write the window or a register. Returns `false` where it has neither.
    fn write(&mut self, addr: u16, value: u8) -> bool {
        match addr {
            0xDE00..=0xDEFF => {
                let index = self.window_index(addr as u8);
                if let Some(slot) = self.ram.get_mut(index) {
                    *slot = value;
                }
            }
            0xDFFE => self.page = value & 0x3F,
            0xDFFF => self.block = value & self.block_mask(),
            _ => return false,
        }
        true
    }
}

/// The expansion RAM in the port, if any.
#[derive(Clone, Default)]
pub struct ExpansionRam {
    georam: Option<GeoRam>,
    reu: Option<Reu>,
    watch: BaWatch,
}

/// What a REU has seen of the VIC-II's BA line.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub(crate) struct BaWatch {
    /// Sprite 0's DMA was on when last decided.
    sprite_0_dma: bool,
    /// Cycles for which BA has been low, up to 2.
    low: u8,
}

/// An [`ExpansionRam`] as a save holds it, with what its RAM holds and any
/// transfer in progress.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ExpansionRamState {
    georam: Option<GeoRam>,
    reu: Option<ReuState>,
    transfer: Option<Stage>,
    watch: BaWatch,
}

impl ExpansionRam {
    /// Plug in a GeoRAM of `size_kb` KiB, at least 16, with its RAM clear.
    /// Replaces any other GeoRAM.
    pub fn attach_georam(&mut self, size_kb: usize) {
        self.georam = Some(GeoRam::new(size_kb.saturating_mul(1024)));
    }

    /// Unplug any GeoRAM.
    pub fn detach_georam(&mut self) {
        self.georam = None;
    }

    /// Whether a GeoRAM is plugged in.
    #[must_use]
    pub const fn has_georam(&self) -> bool {
        self.georam.is_some()
    }

    /// Plug in a 17xx REU of `size_kb` KiB (128, 256 or 512, or more for an
    /// enlarged one), with its RAM clear. Replaces any other REU.
    pub fn attach_reu(&mut self, size_kb: usize) {
        self.reu = Some(Reu::new(size_kb.saturating_mul(1024)));
    }

    /// Unplug any REU.
    pub fn detach_reu(&mut self) {
        self.reu = None;
    }

    /// Whether a REU is plugged in.
    #[must_use]
    pub const fn has_reu(&self) -> bool {
        self.reu.is_some()
    }

    /// What answers a read of `addr`, in `$DE00-$DFFF`, if anything does.
    pub fn io_read(&mut self, addr: u16) -> Option<u8> {
        self.reu
            .as_mut()
            .and_then(|reu| reu.read(addr))
            .or_else(|| self.georam.as_ref()?.read(addr))
    }

    /// What [`Self::io_read`] would give, without its side effects.
    #[must_use]
    pub fn io_peek(&self, addr: u16) -> Option<u8> {
        self.reu
            .as_ref()
            .and_then(|reu| reu.peek(addr))
            .or_else(|| self.georam.as_ref()?.read(addr))
    }

    /// Write `addr`, in `$DE00-$DFFF`. Returns `false` if nothing answers.
    pub fn io_write(&mut self, addr: u16, value: u8) -> bool {
        self.reu.as_mut().is_some_and(|reu| reu.write(addr, value))
            || self
                .georam
                .as_mut()
                .is_some_and(|ram| ram.write(addr, value))
    }

    /// The CPU has written to `$FF00`, which a REU transfer may be waiting for.
    pub fn ff00_write(&mut self) {
        if let Some(reu) = &mut self.reu {
            reu.ff00_write();
        }
    }

    /// Whether the REU holds the `/IRQ` line.
    #[must_use]
    pub fn irq(&self) -> bool {
        self.reu.as_ref().is_some_and(Reu::irq)
    }

    /// Whether a REU transfer is holding the CPU off the bus.
    #[must_use]
    pub fn dma_active(&self) -> bool {
        self.reu
            .as_ref()
            .is_some_and(|reu| reu.transfer().is_some())
    }

    /// Count the cycles for which the REU has seen BA low. Call it once a cycle,
    /// after the VIC-II's.
    ///
    /// Sprite 0 pulls BA low three cycles before its pointer fetch, and that
    /// is also the cycle that decides whether its DMA is on. When it has just
    /// come on, BA falls too late in the cycle for the REU to see. The VIC-II
    /// doesn't report DMA by sprite, so this takes it as already on if BA was
    /// low for it on the line before. That is wrong only where sprite 0 starts
    /// again on the line after it ended.
    pub fn watch_ba(&mut self, vic: &Vic) {
        let mut low = vic.ba_low;
        // The cycle is 55 on a PAL chip and 56 on an NTSC one, and the VIC-II
        // has already moved on to the next.
        let ntsc = u8::from(vic.model().cycles_per_line() > 63);
        if vic.raster_cycle() == 56 + ntsc {
            let on = vic.sprite_ba_is_low();
            low &= !on || self.watch.sprite_0_dma;
            self.watch.sprite_0_dma = on;
        }
        self.watch.low = if low { (self.watch.low + 1).min(2) } else { 0 };
    }

    /// BA is high this cycle whatever the VIC-II is doing, as on a C128 at 2 MHz.
    /// Call it in place of [`Self::watch_ba`].
    pub fn ba_is_high(&mut self) {
        self.watch.low = 0;
    }

    /// The bus access a transfer in progress makes next, or `None` without one.
    #[must_use]
    pub fn next_dma_access(&self) -> Option<DmaAccess> {
        let reu = self.reu.as_ref()?;
        reu.transfer().is_some().then(|| reu.next_access())
    }

    /// Run a cycle of the transfer. Returns the bus access it makes, if it has
    /// the bus, in which case [`Self::finish_dma_access`] must follow.
    /// `aec_low` is whether the VIC-II has taken the bus.
    pub fn begin_dma_cycle(&mut self, aec_low: bool) -> Option<DmaAccess> {
        let reu = self.reu.as_mut()?;
        let access = reu.next_access();
        reu.begin_cycle(self.watch.low, aec_low).then_some(access)
    }

    /// Complete the access from [`Self::begin_dma_cycle`]. `data` is the byte
    /// that was on the bus.
    pub fn finish_dma_access(&mut self, data: u8) {
        if let Some(reu) = &mut self.reu {
            reu.finish_access(data);
        }
    }

    /// Everything a save has to carry.
    #[must_use]
    pub fn state(&self) -> ExpansionRamState {
        let (transfer, watch) = self.timing();
        ExpansionRamState {
            georam: self.georam.clone(),
            reu: self.reu_state().cloned(),
            transfer,
            watch,
        }
    }

    /// Put back a saved [`Self::state`].
    ///
    /// # Errors
    ///
    /// A unit with no RAM.
    pub fn from_state(state: ExpansionRamState) -> Result<Self, String> {
        let mut expansion = Self::from_units(state.georam, state.reu)?;
        expansion.set_timing(state.transfer, state.watch);
        Ok(expansion)
    }

    pub(crate) fn from_units(
        georam: Option<GeoRam>,
        reu: Option<ReuState>,
    ) -> Result<Self, String> {
        if reu.as_ref().is_some_and(ReuState::has_no_ram) {
            return Err("the saved REU has no RAM".to_owned());
        }
        Ok(Self {
            georam,
            reu: reu.map(Reu::from_state),
            watch: BaWatch::default(),
        })
    }

    pub(crate) const fn georam(&self) -> Option<&GeoRam> {
        self.georam.as_ref()
    }

    pub(crate) fn reu_state(&self) -> Option<&ReuState> {
        self.reu.as_ref().map(Reu::state)
    }

    /// Where a transfer has got to, and what the REU has seen of BA. A C64's
    /// save holds these apart from the rest.
    pub(crate) fn timing(&self) -> (Option<Stage>, BaWatch) {
        (self.reu.as_ref().and_then(Reu::transfer), self.watch)
    }

    pub(crate) fn set_timing(&mut self, transfer: Option<Stage>, watch: BaWatch) {
        self.watch = watch;
        if let Some(reu) = &mut self.reu {
            reu.set_transfer(transfer);
        }
    }
}
