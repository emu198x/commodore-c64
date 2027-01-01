//! The cartridge port: what is plugged into it, and what it puts on the bus.
//!
//! The C64 and the C128 have the same port. A cartridge maps its ROM by pulling
//! two lines low, `/EXROM` and `/GAME`, and each machine feeds them to its own
//! memory map: the C64's PLA, or the C128's MMU and then the PLA in C64 mode.
//! GeoRAM and the REU plug in here too, but are RAM: see `expansion_ram`.

use format198x_commodore_c64_crt::{CrtCartridge, parse as parse_crt};
use serde::{Deserialize, Serialize};

use crate::action_replay::ActionReplay;
use crate::easyflash::EasyFlash;
use crate::final_cartridge3::FinalCartridge3;
use crate::freeze_cart::FreezeCart;

/// One fixed 8K cartridge bank.
type CartBank = Box<[u8; BANK_SIZE]>;
const BANK_SIZE: usize = 0x2000;

/// One 8K cartridge bank: ROML (the `$8000-$9FFF` image) and, for 16K/Ultimax
/// banks, ROMH (`$A000-$BFFF` for 16K, `$E000-$FFFF` for Ultimax).
#[derive(Clone)]
struct CartBankPair {
    roml: Option<CartBank>,
    romh: Option<CartBank>,
}

/// Bank-switching scheme a cartridge drives through its `$DE00` I/O register.
///
/// Plain 8K/16K/Ultimax carts are [`CartBanking::None`]. The simple banked
/// schemes select one of several 8K ROML banks by writing the `$DE00` register.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
enum CartBanking {
    /// No banking — a single fixed bank (plain 8K/16K/Ultimax).
    #[default]
    None,
    /// Ocean type 5: `bank = value & 0x3F`, always enabled.
    Ocean,
    /// Magic Desk type 19: `bank = value & 0x3F`; bit 7 set disables the cart
    /// (EXROM floats high, so the `$8000` window shows RAM).
    MagicDesk,
}

#[derive(Clone)]
struct Cartridge {
    exrom: bool,
    game: bool,
    banking: CartBanking,
    banks: Vec<CartBankPair>,
    current_bank: usize,
    /// Whether the cartridge currently maps ROM (Magic Desk can disable itself).
    enabled: bool,
}

impl Cartridge {
    /// Whether `/EXROM` and `/GAME` are pulled low.
    const fn lines(&self) -> (bool, bool) {
        (self.exrom && self.enabled, self.game && self.enabled)
    }

    /// The currently selected bank, if in range.
    fn active_bank(&self) -> Option<&CartBankPair> {
        self.banks.get(self.current_bank)
    }

    /// A write to the bank register at `$DE00`, on the types that have one.
    fn io1_write(&mut self, value: u8) {
        match self.banking {
            CartBanking::None => {}
            CartBanking::Ocean => self.current_bank = usize::from(value & 0x3F),
            CartBanking::MagicDesk => {
                self.enabled = value & 0x80 == 0;
                self.current_bank = usize::from(value & 0x3F);
            }
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct CartBankSnapshot {
    roml: Option<Vec<u8>>,
    romh: Option<Vec<u8>>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct CartridgeSnapshot {
    exrom: bool,
    game: bool,
    // Bank 0's images, kept as bare fields so pre-banking snapshots still load.
    roml: Option<Vec<u8>>,
    romh: Option<Vec<u8>>,
    #[serde(default)]
    banking: CartBanking,
    #[serde(default)]
    current_bank: u32,
    #[serde(default = "default_true")]
    enabled: bool,
    /// Banks 1.. (bank 0 lives in `roml`/`romh`).
    #[serde(default)]
    extra_banks: Vec<CartBankSnapshot>,
}

const fn default_true() -> bool {
    true
}

/// The cartridge port, empty or with one cartridge in it.
///
/// Every `port` argument is the level on the CPU's own port pins: bit 0 is
/// LORAM and bit 1 HIRAM.
#[derive(Clone, Default)]
pub struct CartridgePort {
    cartridge: Option<Cartridge>,
    easyflash: Option<EasyFlash>,
    freeze_cart: Option<FreezeCart>,
}

/// A [`CartridgePort`] as a save holds it, with the cartridge's ROM.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct CartridgePortState {
    pub(crate) cartridge: Option<CartridgeSnapshot>,
    /// The whole device: its flash chips can be programmed.
    pub(crate) easyflash: Option<EasyFlash>,
    /// The whole device: its RAM, if it has any, and its latched registers.
    pub(crate) freeze_cart: Option<FreezeCart>,
}

impl CartridgePort {
    /// Plug in a `.crt` image, in place of whatever was there.
    ///
    /// Supports the generic unbanked types (hardware type 0: plain 8K/16K and
    /// Ultimax), the simple bank-switched types Ocean (5) and Magic Desk (19),
    /// EasyFlash (32), Action Replay (1) and Final Cartridge III (3). The
    /// caller resets the machine afterwards, which is when it looks for a
    /// cartridge.
    ///
    /// # Errors
    ///
    /// Returns an error if the CRT image is malformed, uses an unsupported
    /// hardware type, or carries no ROM image for the `$8000`/`$A000`/`$E000`
    /// windows. The port is then left as it was.
    pub fn insert_crt(&mut self, bytes: &[u8]) -> Result<(), String> {
        let cart = parse_crt(bytes).map_err(|reason| reason.to_string())?;
        if cart.hardware_type == 32 {
            let (low, high) = map_easyflash_cartridge(&cart)?;
            self.remove();
            self.easyflash = Some(EasyFlash::new(low, high));
            return Ok(());
        }
        if let Some(freeze) = freeze_cart_for_hardware_type(&cart)? {
            self.remove();
            self.freeze_cart = Some(freeze);
            return Ok(());
        }
        let (banking, banks) = match banking_for_hardware_type(cart.hardware_type)? {
            None => {
                let (roml, romh) = map_generic_cartridge(&cart)?;
                (CartBanking::None, vec![CartBankPair { roml, romh }])
            }
            Some(banking) => (banking, map_banked_cartridge(&cart)?),
        };
        self.insert(cart.exrom, cart.game, banking, banks);
        Ok(())
    }

    /// Plug in ROM banks with fixed `/EXROM` and `/GAME` lines (`true` is
    /// pulled low). `banks[0]` is the power-on bank.
    fn insert(&mut self, exrom: bool, game: bool, banking: CartBanking, banks: Vec<CartBankPair>) {
        self.remove();
        self.cartridge = Some(Cartridge {
            exrom,
            game,
            banking,
            banks,
            current_bank: 0,
            enabled: true,
        });
    }

    /// Plug in one unbanked cartridge from its two 8K images.
    #[cfg(test)]
    pub(crate) fn insert_rom(
        &mut self,
        exrom: bool,
        game: bool,
        roml: Option<CartBank>,
        romh: Option<CartBank>,
    ) {
        self.insert(
            exrom,
            game,
            CartBanking::None,
            vec![CartBankPair { roml, romh }],
        );
    }

    /// Unplug whatever is in the port.
    pub fn remove(&mut self) {
        *self = Self::default();
    }

    /// Whether the cartridge pulls `/EXROM` and `/GAME` low, in that order.
    #[must_use]
    pub const fn lines(&self) -> (bool, bool) {
        if let Some(cart) = &self.freeze_cart {
            return cart.lines();
        }
        if let Some(ef) = &self.easyflash {
            return ef.lines();
        }
        match &self.cartridge {
            Some(cart) => cart.lines(),
            None => (false, false),
        }
    }

    /// Whether the lines select Ultimax mode, `/GAME` low and `/EXROM` high,
    /// which takes BASIC, the KERNAL and most of the RAM out of the map.
    #[must_use]
    pub const fn ultimax(&self) -> bool {
        if let Some(cart) = &self.freeze_cart {
            return cart.ultimax();
        }
        if let Some(ef) = &self.easyflash {
            return ef.ultimax();
        }
        matches!(self.lines(), (false, true))
    }

    /// Which of the cartridge's ROM windows `addr` is in, if it is mapped.
    fn window(&self, addr: u16, port: u8) -> Option<Window> {
        let (exrom, game) = match &self.cartridge {
            // An ordinary cartridge fills the windows it has ROM for, even if
            // its image's header names the wrong size.
            Some(cart) if cart.enabled && !self.ultimax() => (true, true),
            _ => self.lines(),
        };
        let ultimax = game && !exrom;
        let (loram, hiram) = (port & 0x01 != 0, port & 0x02 != 0);
        match addr {
            // ROML needs LORAM and HIRAM, except in Ultimax mode.
            0x8000..=0x9FFF if ultimax || (exrom && loram && hiram) => Some(Window::Low),
            // A 16K cartridge's ROMH replaces BASIC. The PLA maps it on HIRAM
            // alone (Prince of Persia EF's launcher runs with $01 = $36).
            0xA000..=0xBFFF if exrom && game && hiram => Some(Window::High),
            0xE000..=0xFFFF if ultimax => Some(Window::High),
            _ => None,
        }
    }

    /// The cartridge ROM byte the CPU reads at `addr`, if one is mapped there.
    #[must_use]
    pub fn rom_read(&self, addr: u16, port: u8) -> Option<u8> {
        if addr < 0x8000 {
            return None;
        }
        let window = self.window(addr, port)?;
        if let Some(cart) = &self.freeze_cart {
            return Some(match window {
                Window::Low => cart.roml_read(addr),
                Window::High => cart.romh_read(addr),
            });
        }
        if let Some(ef) = &self.easyflash {
            return Some(match window {
                Window::Low => ef.roml_read(addr),
                Window::High => ef.romh_read(addr),
            });
        }
        let bank = self.cartridge.as_ref()?.active_bank()?;
        let rom = match window {
            Window::Low => bank.roml.as_ref()?,
            Window::High => bank.romh.as_ref()?,
        };
        Some(rom[usize::from(addr & 0x1FFF)])
    }

    /// A CPU write at `addr`, which reaches a cartridge's flash chips or RAM if
    /// they are mapped there. The machine's own RAM takes the byte as well, except
    /// in Ultimax mode.
    pub fn rom_write(&mut self, addr: u16, port: u8, value: u8) {
        if addr < 0x8000 || (self.freeze_cart.is_none() && self.easyflash.is_none()) {
            return;
        }
        let Some(window) = self.window(addr, port) else {
            return;
        };
        if let Some(cart) = &mut self.freeze_cart {
            if window == Window::Low {
                cart.roml_store(addr, value);
            }
        } else if let Some(ef) = &mut self.easyflash {
            match window {
                Window::Low => ef.roml_store(addr, value),
                Window::High => ef.romh_store(addr, value),
            }
        }
    }

    /// The ROM byte a VIC-II fetch reads at `offset` in its 16 KB bank. In
    /// Ultimax mode the upper half of ROMH answers at `$3000-$3FFF`.
    #[must_use]
    pub fn vic_read(&self, offset: u16) -> Option<u8> {
        if offset & 0x3000 != 0x3000 || !self.ultimax() {
            return None;
        }
        let romh_offset = offset & 0x1FFF;
        if let Some(cart) = &self.freeze_cart {
            return Some(cart.romh_peek(romh_offset));
        }
        if let Some(ef) = &self.easyflash {
            return Some(ef.romh_peek(romh_offset));
        }
        let romh = self.cartridge.as_ref()?.active_bank()?.romh.as_ref()?;
        Some(romh[usize::from(romh_offset)])
    }

    /// What the cartridge answers at `$DE00-$DFFF`, if it does.
    #[must_use]
    pub fn io_read(&self, addr: u16) -> Option<u8> {
        if let Some(cart) = &self.freeze_cart {
            return match addr {
                0xDE00..=0xDEFF => Some(cart.io1_read(addr)),
                0xDF00..=0xDFFF => Some(cart.io2_read(addr)),
                _ => None,
            };
        }
        let ef = self.easyflash.as_ref()?;
        (0xDF00..=0xDFFF).contains(&addr).then(|| ef.io2_read(addr))
    }

    /// Whether the cartridge decodes all of `$DE00-$DFFF`, leaving none of it
    /// to a RAM expansion.
    #[must_use]
    pub fn owns_io(&self) -> bool {
        self.freeze_cart.is_some() || self.easyflash.is_some()
    }

    /// A write to the cartridge's registers at `$DE00-$DFFF`.
    pub fn io_write(&mut self, addr: u16, value: u8) {
        if let Some(cart) = &mut self.freeze_cart {
            match addr {
                0xDE00..=0xDEFF => cart.io1_write(value),
                0xDF00..=0xDFFF => cart.io2_write(addr, value),
                _ => {}
            }
        } else if let Some(ef) = &mut self.easyflash {
            match addr {
                0xDE00..=0xDEFF => ef.io1_write(addr, value),
                0xDF00..=0xDFFF => ef.io2_write(addr, value),
                _ => {}
            }
        } else if let Some(cart) = &mut self.cartridge
            && (0xDE00..=0xDEFF).contains(&addr)
        {
            cart.io1_write(value);
        }
    }

    /// Press the freeze button of an Action Replay or Final Cartridge III: it
    /// latches `/NMI` and banks its ROM in until its own handler lets go.
    /// Returns `false` when the cartridge has no such button.
    pub fn press_freeze(&mut self) -> bool {
        self.freeze_cart.as_mut().map(FreezeCart::freeze).is_some()
    }

    /// Whether the cartridge is pulling `/NMI` low.
    #[must_use]
    pub fn nmi(&self) -> bool {
        self.freeze_cart
            .as_ref()
            .is_some_and(FreezeCart::nmi_asserted)
    }

    /// A freeze cartridge's `(register, bank)`, for debug surfaces.
    #[must_use]
    pub fn freeze_cart_registers(&self) -> Option<(u8, u8)> {
        self.freeze_cart.as_ref().map(FreezeCart::registers)
    }

    /// EasyFlash `(bank, control)` registers, for debug surfaces.
    #[must_use]
    pub fn easyflash_registers(&self) -> Option<(u8, u8)> {
        self.easyflash.as_ref().map(EasyFlash::registers)
    }

    /// One phi2 cycle, for the flash chips' erase timers.
    pub fn tick(&mut self) {
        if let Some(ef) = &mut self.easyflash {
            ef.tick();
        }
    }

    /// The port and its cartridge, for a save.
    #[must_use]
    pub fn state(&self) -> CartridgePortState {
        CartridgePortState {
            cartridge: self.cartridge.as_ref().map(|cart| {
                let images = |bank: &CartBankPair| CartBankSnapshot {
                    roml: bank.roml.as_ref().map(|rom| rom.to_vec()),
                    romh: bank.romh.as_ref().map(|rom| rom.to_vec()),
                };
                let first = cart.banks.first().map(images);
                let (roml, romh) = first.map_or((None, None), |bank| (bank.roml, bank.romh));
                CartridgeSnapshot {
                    exrom: cart.exrom,
                    game: cart.game,
                    roml,
                    romh,
                    banking: cart.banking,
                    current_bank: cart.current_bank as u32,
                    enabled: cart.enabled,
                    extra_banks: cart.banks.iter().skip(1).map(images).collect(),
                }
            }),
            easyflash: self.easyflash.clone(),
            freeze_cart: self.freeze_cart.clone(),
        }
    }

    /// The port a save holds.
    ///
    /// # Errors
    ///
    /// A ROM bank of the wrong size.
    pub fn from_state(state: CartridgePortState) -> Result<Self, String> {
        let bank = |image: Option<Vec<u8>>| -> Result<Option<CartBank>, String> {
            image
                .map(|bytes| {
                    CartBank::try_from(bytes.into_boxed_slice()).map_err(|bytes| {
                        format!(
                            "cartridge bank has {} bytes; expected exactly {BANK_SIZE}",
                            bytes.len()
                        )
                    })
                })
                .transpose()
        };
        let cartridge = state
            .cartridge
            .map(|cart| {
                let mut banks = vec![CartBankPair {
                    roml: bank(cart.roml)?,
                    romh: bank(cart.romh)?,
                }];
                for extra in cart.extra_banks {
                    banks.push(CartBankPair {
                        roml: bank(extra.roml)?,
                        romh: bank(extra.romh)?,
                    });
                }
                Ok::<_, String>(Cartridge {
                    exrom: cart.exrom,
                    game: cart.game,
                    banking: cart.banking,
                    banks,
                    current_bank: cart.current_bank as usize,
                    enabled: cart.enabled,
                })
            })
            .transpose()?;
        Ok(Self {
            cartridge,
            easyflash: state.easyflash,
            freeze_cart: state.freeze_cart,
        })
    }
}

/// A cartridge ROM window.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Window {
    /// ROML, `$8000-$9FFF`.
    Low,
    /// ROMH, `$A000-$BFFF`, or `$E000-$FFFF` in Ultimax mode.
    High,
}

/// Pads or truncates a ROM image slice into one fixed 8K cartridge bank.
fn to_bank(data: &[u8]) -> CartBank {
    let mut bank = Box::new([0u8; 0x2000]);
    let len = data.len().min(0x2000);
    bank[..len].copy_from_slice(&data[..len]);
    bank
}

/// Maps a generic (hardware type 0) cartridge's CHIP packets into the ROML
/// (`$8000`) and ROMH (`$A000`/`$E000`) 8K banks the base PLA exposes.
///
/// The base machine only maps bank 0, so bank-switched carts collapse to their
/// first bank. A single `$8000` chip of 16K is split across ROML and ROMH; two
/// chips at `$8000` and `$A000`/`$E000` fill the banks directly.
fn map_generic_cartridge(
    cart: &CrtCartridge,
) -> Result<(Option<CartBank>, Option<CartBank>), String> {
    let mut roml = None;
    let mut romh = None;
    for chip in cart.chips.iter().filter(|chip| chip.bank == 0) {
        match chip.load_address {
            0x8000 => {
                roml = Some(to_bank(&chip.data));
                // A 16K image carried in one $8000 chip fills ROMH too.
                if chip.data.len() > 0x2000 {
                    romh = Some(to_bank(&chip.data[0x2000..]));
                }
            }
            0xA000 | 0xE000 => romh = Some(to_bank(&chip.data)),
            other => {
                return Err(format!("unsupported cartridge load address ${other:04X}"));
            }
        }
    }

    if roml.is_none() && romh.is_none() {
        return Err("cartridge has no ROM image for the mapped windows".to_owned());
    }
    Ok((roml, romh))
}

/// Builds a freeze-button cartridge device from a CRT, or `None` when the
/// hardware type is not a freeze cartridge (the caller falls through to the
/// banked/generic mappers).
fn freeze_cart_for_hardware_type(cart: &CrtCartridge) -> Result<Option<FreezeCart>, String> {
    match cart.hardware_type {
        1 => Ok(Some(FreezeCart::ActionReplay(ActionReplay::new(
            concat_cart_banks(cart, 0x2000)?,
        )))),
        3 => Ok(Some(FreezeCart::FinalCartridge3(FinalCartridge3::new(
            concat_cart_banks(cart, 0x4000)?,
        )))),
        _ => Ok(None),
    }
}

/// Concatenates a cartridge's CHIP packets into one contiguous ROM image, each
/// placed at `bank * bank_size`. Missing banks stay zero. Used by the freeze
/// cartridges, whose banks are simple contiguous ROM (no ROML/ROMH split at
/// the mapper — the device does its own windowing).
fn concat_cart_banks(cart: &CrtCartridge, bank_size: usize) -> Result<Vec<u8>, String> {
    let bank_count = cart
        .chips
        .iter()
        .map(|chip| usize::from(chip.bank) + 1)
        .max()
        .unwrap_or(0);
    if bank_count == 0 {
        return Err("freeze cartridge has no CHIP banks".to_owned());
    }
    let mut rom = vec![0u8; bank_count * bank_size];
    for chip in &cart.chips {
        let base = usize::from(chip.bank) * bank_size;
        let len = chip.data.len().min(bank_size);
        rom[base..base + len].copy_from_slice(&chip.data[..len]);
    }
    Ok(rom)
}

/// The bank-switching scheme a cartridge hardware type drives, or `None` for the
/// unbanked types the generic mapper handles. Returns an error for hardware
/// types the base machine does not model.
fn banking_for_hardware_type(hardware_type: u16) -> Result<Option<CartBanking>, String> {
    match hardware_type {
        0 => Ok(None),
        5 => Ok(Some(CartBanking::Ocean)),
        19 => Ok(Some(CartBanking::MagicDesk)),
        other => Err(format!("unsupported cartridge hardware type {other}")),
    }
}

/// Maps an EasyFlash CRT's CHIP packets onto the two 512 KiB flash images.
/// Each 8K chip fills bank `chip.bank` of the low (`$8000`) or high
/// (`$A000`/`$E000`) chip; a 16K chip fills both halves of its bank. Banks
/// with no CHIP packet stay `$FF` (erased flash).
fn map_easyflash_cartridge(cart: &CrtCartridge) -> Result<(Vec<u8>, Vec<u8>), String> {
    let mut low = vec![0xFF; 0x8_0000];
    let mut high = vec![0xFF; 0x8_0000];
    for chip in &cart.chips {
        let bank = usize::from(chip.bank);
        if bank >= 64 {
            return Err(format!("EasyFlash CHIP bank {bank} out of range"));
        }
        let base = bank << 13;
        match (chip.load_address, chip.data.len()) {
            (0x8000, 0x2000) => low[base..base + 0x2000].copy_from_slice(&chip.data),
            (0xA000 | 0xE000, 0x2000) => high[base..base + 0x2000].copy_from_slice(&chip.data),
            (0x8000, 0x4000) => {
                low[base..base + 0x2000].copy_from_slice(&chip.data[..0x2000]);
                high[base..base + 0x2000].copy_from_slice(&chip.data[0x2000..]);
            }
            (addr, len) => {
                return Err(format!(
                    "EasyFlash CHIP at ${addr:04X} with {len} bytes is not a supported layout"
                ));
            }
        }
    }
    Ok((low, high))
}

/// Maps a simple bank-switched cartridge's CHIP packets into an indexed vector
/// of 8K banks. Each CHIP's `bank` field selects the slot; `$8000` fills ROML
/// (a 16K chip also fills that bank's ROMH), `$A000`/`$E000` fill ROMH.
fn map_banked_cartridge(cart: &CrtCartridge) -> Result<Vec<CartBankPair>, String> {
    let bank_count = cart
        .chips
        .iter()
        .map(|chip| usize::from(chip.bank) + 1)
        .max()
        .unwrap_or(0);
    if bank_count == 0 {
        return Err("cartridge has no CHIP banks".to_owned());
    }

    let mut banks: Vec<CartBankPair> = (0..bank_count)
        .map(|_| CartBankPair {
            roml: None,
            romh: None,
        })
        .collect();
    for chip in &cart.chips {
        let slot = &mut banks[usize::from(chip.bank)];
        match chip.load_address {
            0x8000 => {
                slot.roml = Some(to_bank(&chip.data));
                if chip.data.len() > 0x2000 {
                    slot.romh = Some(to_bank(&chip.data[0x2000..]));
                }
            }
            0xA000 | 0xE000 => slot.romh = Some(to_bank(&chip.data)),
            other => {
                return Err(format!("unsupported cartridge load address ${other:04X}"));
            }
        }
    }
    Ok(banks)
}
