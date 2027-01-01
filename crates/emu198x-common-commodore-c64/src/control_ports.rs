//! The two control ports: joysticks, paddles and 1351 mice.
//!
//! Public because the C128 wires its ports as the C64 does, to the same pins
//! of CIA 1 and the same switch in front of the SID (VICE `c128cia1.c` and
//! `c64cia1.c`).

use emu198x_mos_cia_6526::Cia6526;
use emu198x_mos_sid_6581::Sid6581;
use serde::{Deserialize, Serialize};

use crate::keyboard::KeyboardMatrix;
use crate::pots::{PotConversion, PotSource};

/// What is plugged into control ports 1 and 2, and how it is being held.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ControlPorts {
    joysticks: [JoystickState; 2],
    /// Paddle pot positions, `[port][axis]` (port 0/1, axis 0 = X, 1 = Y).
    /// Lines are open (`0xFF`) until a host axis arrives.
    paddles: [[u8; 2]; 2],
    /// A 1351 proportional mouse per control port, `None` when nothing is
    /// plugged in. A mouse overrides that port's paddles and adds its two
    /// button lines.
    mice: [Option<Mouse1351>; 2],
}

impl Default for ControlPorts {
    /// Nothing plugged in.
    fn default() -> Self {
        Self {
            joysticks: [JoystickState::default(); 2],
            paddles: [[0xFF; 2]; 2],
            mice: [None; 2],
        }
    }
}

/// The index of control port 1 or 2.
fn index(port: u8) -> Option<usize> {
    matches!(port, 1 | 2).then(|| usize::from(port - 1))
}

impl ControlPorts {
    /// Sets one joystick control on control port 1 or 2.
    ///
    /// Returns `false` when the port or control name is unknown.
    pub fn set_joystick_control(&mut self, port: u8, name: &str, pressed: bool) -> bool {
        index(port).is_some_and(|port| self.joysticks[port].set_control(name, pressed))
    }

    /// Sets a paddle pot position on control port 1 or 2. `axis` 0 = X
    /// (POTX), 1 = Y (POTY); `value` is the 8-bit pot reading.
    /// Returns `false` for an unknown port or axis.
    pub fn set_paddle(&mut self, port: u8, axis: u8, value: u8) -> bool {
        let Some(slot) = index(port).and_then(|port| self.paddles[port].get_mut(usize::from(axis)))
        else {
            return false;
        };
        *slot = value;
        true
    }

    /// Plugs a 1351 proportional mouse into control port 1 or 2, centred with
    /// both buttons released. Returns `false` for an unknown port.
    pub fn attach_mouse_1351(&mut self, port: u8) -> bool {
        self.fit_mouse(port, Some(Mouse1351::default()))
    }

    /// Unplugs the 1351 mouse from control port 1 or 2, returning that port's
    /// paddle pots to the POT lines. Returns `false` for an unknown port.
    pub fn detach_mouse_1351(&mut self, port: u8) -> bool {
        self.fit_mouse(port, None)
    }

    fn fit_mouse(&mut self, port: u8, mouse: Option<Mouse1351>) -> bool {
        let Some(port) = index(port) else {
            return false;
        };
        self.mice[port] = mouse;
        true
    }

    /// Whether a 1351 mouse is plugged into control port 1 or 2.
    #[must_use]
    pub fn has_mouse_1351(&self, port: u8) -> bool {
        index(port).is_some_and(|port| self.mice[port].is_some())
    }

    /// Moves the 1351 on control port 1 or 2 by a host delta, in the mouse's
    /// own counts: `dx` to the right and `dy` *down*, as hosts report it. The
    /// 1351 counts Y upwards, so `dy` is subtracted. Motion beyond what a
    /// frame lets through waits for the next frame. Returns `false` if no
    /// mouse is plugged into that port.
    pub fn move_mouse_1351(&mut self, port: u8, dx: i32, dy: i32) -> bool {
        let Some(mouse) = self.mouse_mut(port) else {
            return false;
        };
        mouse.pending.0 = mouse.pending.0.saturating_add(dx);
        mouse.pending.1 = mouse.pending.1.saturating_sub(dy);
        mouse.release();
        true
    }

    /// Presses or releases a 1351 button (`"left"` or `"right"`) on control
    /// port 1 or 2. Returns `false` for an unknown port, button, or an empty
    /// port. The buttons surface on the joystick digital lines: left → FIRE,
    /// right → UP.
    pub fn set_mouse_1351_button(&mut self, port: u8, button: &str, pressed: bool) -> bool {
        let Some(mouse) = self.mouse_mut(port) else {
            return false;
        };
        match button.to_ascii_lowercase().as_str() {
            "left" | "fire" => mouse.left = pressed,
            "right" => mouse.right = pressed,
            _ => return false,
        }
        true
    }

    fn mouse_mut(&mut self, port: u8) -> Option<&mut Mouse1351> {
        index(port).and_then(|port| self.mice[port].as_mut())
    }

    /// A frame ended: each 1351 lets through the motion that waited.
    pub fn start_mouse_frame(&mut self) {
        for mouse in self.mice.iter_mut().flatten() {
            mouse.start_frame();
        }
    }

    /// The digital lines of control port 1 or 2, low where something pulls
    /// them. A 1351's buttons share them with a joystick.
    #[must_use]
    pub fn lines(&self, port: u8) -> u8 {
        index(port).map_or(0xFF, |port| {
            self.joysticks[port].input_mask()
                & self.mice[port].map_or(0xFF, Mouse1351::digital_mask)
        })
    }

    /// Whether the VIC-II's light-pen input is low. It is CIA 1 port B bit 4,
    /// which the keyboard matrix and control port 1 also pull low. VICE x64sc
    /// and x128 wire it the same way (`cia1_internal_lightpen_check`). A
    /// program can therefore latch the beam position by writing port B,
    /// which some stable-raster routines do.
    #[must_use]
    pub fn light_pen_line_low(&self, keyboard: &KeyboardMatrix, cia1: &Cia6526) -> bool {
        let pb = cia1.port_b_drive_state()
            & keyboard.scan(cia1.port_a_drive_state() & self.lines(2))
            & self.lines(1);
        pb & 0x10 == 0
    }

    /// Run the SID's pot converters for phi2 cycle `cycle`. Both control
    /// ports' pots share the SID's single POTX/POTY pair through a 4066
    /// analogue switch, selected by CIA 1 port A bits 6 and 7: with both set
    /// the two ports are in parallel, and with neither the lines are open.
    pub fn tick_pots(
        &self,
        pots: &mut PotConversion,
        cycle: u64,
        cia1: &Cia6526,
        sid: &mut Sid6581,
    ) {
        if let Some([x, y]) = pots.tick(cycle, || self.pot_sources(cia1)) {
            (sid.potx, sid.poty) = (x, y);
        }
    }

    /// The conversion in progress after `cycle` if neither the switch nor the
    /// paddles have moved since it began. For a save that doesn't hold one.
    #[must_use]
    pub fn steady_pots(&self, cycle: u64, cia1: &Cia6526) -> PotConversion {
        PotConversion::as_if_steady(cycle, self.pot_sources(cia1))
    }

    /// What the switch connects to the pot lines, by control port.
    fn pot_sources(&self, cia1: &Cia6526) -> [Option<[PotSource; 2]>; 2] {
        let selected = cia1.port_a_drive_state() >> 6;
        std::array::from_fn(|port| {
            (selected >> port & 1 != 0).then(|| {
                std::array::from_fn(|axis| match self.mice[port] {
                    Some(mouse) => PotSource::Mouse(mouse.pot(axis)),
                    None => PotSource::Resistor(self.paddles[port][axis]),
                })
            })
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct JoystickState {
    up: bool,
    down: bool,
    left: bool,
    right: bool,
    fire: bool,
}

impl JoystickState {
    fn set_control(&mut self, name: &str, pressed: bool) -> bool {
        match name.to_ascii_uppercase().as_str() {
            "UP" => self.up = pressed,
            "DOWN" => self.down = pressed,
            "LEFT" => self.left = pressed,
            "RIGHT" => self.right = pressed,
            "FIRE" => self.fire = pressed,
            _ => return false,
        }
        true
    }

    const fn input_mask(self) -> u8 {
        let mut value = 0xFF;
        if self.up {
            value &= !0x01;
        }
        if self.down {
            value &= !0x02;
        }
        if self.left {
            value &= !0x04;
        }
        if self.right {
            value &= !0x08;
        }
        if self.fire {
            value &= !0x10;
        }
        value
    }
}

/// A Commodore 1351 proportional mouse plugged into one control port.
///
/// The 1351 reports movement as *deltas on the analogue POT lines*, not as
/// an absolute position. Each axis is a free-running count of the mouse's
/// movement, which reaches the SID pot register modulo 64 in bits 1–6, with
/// bit 0 left to noise (the *Commodore 1351 Mouse User's Manual*'s
/// proportional mode, as C64-Wiki's "Mouse 1351" page summarises it; the
/// reference library holds no copy yet). Software reads the pot, takes the
/// 7-bit difference from its last reading and halves it: the manual's
/// driver, which cc65's `libsrc/c64/mou/c64-1351.s` carries, adds that to the
/// pointer's X and subtracts it from its Y, one count to one step of the
/// pointer. So one count here moves the pot by
/// two, X rises to the right and Y rises as the mouse moves *up*. The pot
/// reads `0x40..=0xBF` (VICE `mouse_get_1351_x`). The two buttons are
/// digital lines shared with the joystick: left → FIRE (bit 4), right → UP
/// (bit 0).
///
/// A difference of 32 counts or more between two readings looks like
/// movement the other way, so host motion is let through at most
/// [`MOUSE_1351_COUNTS_PER_FRAME`] counts an axis a frame, and the rest
/// waits for the next frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Mouse1351 {
    /// Free-running X/Y counts. Only the low 6 bits are observable; `i16`
    /// keeps a wide accumulation range so fast host motion wraps cleanly.
    x: i16,
    y: i16,
    left: bool,
    right: bool,
    /// Host motion not yet let through, as the mouse's own counts.
    pending: (i32, i32),
    /// Counts let through so far this frame.
    this_frame: (i32, i32),
}

/// Most counts a 1351 axis moves in one frame. Software that reads the
/// mouse once a frame then sees at most twice this between readings, since
/// a frame's motion can straddle a reading, which stays under the 32 that
/// would wrap.
const MOUSE_1351_COUNTS_PER_FRAME: i32 = 15;

impl Mouse1351 {
    /// The POT reading for one axis (0 = X, 1 = Y): the low 6 bits of the
    /// count in bits 1–6, with the noise bit clear, offset by `0x40`.
    const fn pot(self, axis: usize) -> u8 {
        let counter = if axis == 0 { self.x } else { self.y };
        (((counter << 1) & 0x7E) as u8) + 0x40
    }

    /// Let through as much pending motion as this frame allows.
    fn release(&mut self) {
        let step = |pending: &mut i32, done: &mut i32| {
            let step = (*pending).clamp(
                -MOUSE_1351_COUNTS_PER_FRAME - *done,
                MOUSE_1351_COUNTS_PER_FRAME - *done,
            );
            *pending -= step;
            *done += step;
            step as i16
        };
        self.x = self
            .x
            .wrapping_add(step(&mut self.pending.0, &mut self.this_frame.0));
        self.y = self
            .y
            .wrapping_add(step(&mut self.pending.1, &mut self.this_frame.1));
    }

    /// A new frame: let through what waited.
    fn start_frame(&mut self) {
        self.this_frame = (0, 0);
        self.release();
    }

    /// Active-low digital-line mask for the two buttons, ANDed into the port:
    /// left → FIRE (bit 4), right → UP (bit 0), per VICE
    /// `mouse_1351_button_left/right`.
    const fn digital_mask(self) -> u8 {
        let mut value = 0xFF;
        if self.left {
            value &= !0x10;
        }
        if self.right {
            value &= !0x01;
        }
        value
    }
}
