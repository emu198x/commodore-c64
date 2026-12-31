//! User-port adapters that add joysticks 3 and 4.
//!
//! The wiring is from the notes Groepaz of Hitmen published for each adapter
//! (copies of 14 March 2012), checked against the read routines they
//! quote:
//!
//! | | Protovision | Digital Excess/Hitmen | Kingsoft | Starbyte |
//! |---|---|---|---|---|
//! | Joystick 3 up, down, left, right | PB0–PB3, PB7 high | PB0–PB3 | PA2, PB7, PB6, PB5 | PB3, PB0, PB2, PB1 |
//! | Joystick 3 fire | PB4 | PA2 | PB4 | SP2 |
//! | Joystick 4 up, down, left, right | PB0–PB3, PB7 low | PB4–PB7 | PB3, PB2, PB1, PB0 | PA2, PB5, PB7, PB6 |
//! | Joystick 4 fire | PB5 | SP2 | SP2 | PB4 |
//!
//! Every switch pulls its line low. The last three join CNT1 to CNT2, so that
//! CIA #1's serial port can clock the state of SP2 into CIA #2's.
//!
//! The Protovision schematic has the two fire lines the other way round from
//! the routine beside it, and the 74LS257's two sides too. The routine is
//! right: *Space Lords* (The New Dimension, 2011) seats player 3 on PB4 and
//! player 4 on PB5.

use serde::{Deserialize, Serialize};

use crate::variants::C64FamilyMachine;

/// Which adapter is in the user port.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum UserPortJoysticks {
    /// Classical Games' adapter (1997), later sold by Protovision.
    Protovision,
    /// Digital Excess and Hitmen's adapter (1999).
    Hitmen,
    /// The adapter *Bug Bomber* (Kingsoft, 1992) said how to build.
    Kingsoft,
    /// Starbyte's adapter for *adidas Championship Tie Break* (1990).
    Starbyte,
}

/// An adapter with a joystick in each socket.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Adapter {
    pub(crate) kind: UserPortJoysticks,
    /// Joysticks 3 and 4.
    sticks: [Stick; 2],
}

/// `true` while a switch is closed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Stick {
    up: bool,
    down: bool,
    left: bool,
    right: bool,
    fire: bool,
}

/// The levels an adapter puts on the port, `true` or 1 where it leaves a line
/// to its pull-up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Levels {
    pb: u8,
    pa2: bool,
    sp2: bool,
    /// CNT1 is joined to CNT2.
    cnt_joined: bool,
}

impl Adapter {
    pub(crate) fn new(kind: UserPortJoysticks) -> Self {
        Self {
            kind,
            sticks: Default::default(),
        }
    }

    /// Move joystick `port`, 3 or 4. `control` is a name the control ports
    /// take, such as `UP`.
    pub(crate) fn set_control(&mut self, port: u8, control: &str, pressed: bool) {
        let Some(stick) = port
            .checked_sub(3)
            .and_then(|index| self.sticks.get_mut(usize::from(index)))
        else {
            return;
        };
        match control {
            "UP" => stick.up = pressed,
            "DOWN" => stick.down = pressed,
            "LEFT" => stick.left = pressed,
            "RIGHT" => stick.right = pressed,
            "FIRE" => stick.fire = pressed,
            _ => {}
        }
    }

    /// One `phi2` cycle: read the port, then set its lines for the next.
    pub(crate) fn drive<M: C64FamilyMachine>(&self, machine: &mut M) {
        let levels = self.levels(machine.user_port_pb() & 0x80 != 0);
        machine.set_user_port_pb(levels.pb);
        machine.set_user_port_pa2(levels.pa2);
        if levels.cnt_joined {
            let cnt1 = machine.user_port_cnt1();
            machine.set_user_port_cnt2(cnt1);
            machine.set_user_port_sp2(levels.sp2);
        }
    }

    /// The levels with PB7 at `pb7`, the one line an adapter reads.
    fn levels(&self, pb7: bool) -> Levels {
        let [three, four] = self.sticks;
        let pb = |closed: [bool; 8]| {
            closed
                .into_iter()
                .rev()
                .fold(0, |byte, closed| byte << 1 | u8::from(!closed))
        };
        match self.kind {
            UserPortJoysticks::Protovision => {
                let s = if pb7 { three } else { four };
                Levels {
                    pb: pb([
                        s.up, s.down, s.left, s.right, three.fire, four.fire, false, false,
                    ]),
                    pa2: true,
                    sp2: true,
                    cnt_joined: false,
                }
            }
            UserPortJoysticks::Hitmen => Levels {
                pb: pb([
                    three.up,
                    three.down,
                    three.left,
                    three.right,
                    four.up,
                    four.down,
                    four.left,
                    four.right,
                ]),
                pa2: !three.fire,
                sp2: !four.fire,
                cnt_joined: true,
            },
            UserPortJoysticks::Kingsoft => Levels {
                pb: pb([
                    four.right,
                    four.left,
                    four.down,
                    four.up,
                    three.fire,
                    three.right,
                    three.left,
                    three.down,
                ]),
                pa2: !three.up,
                sp2: !four.fire,
                cnt_joined: true,
            },
            UserPortJoysticks::Starbyte => Levels {
                pb: pb([
                    three.down,
                    three.right,
                    three.left,
                    three.up,
                    four.fire,
                    four.down,
                    four.right,
                    four.left,
                ]),
                pa2: !four.up,
                sp2: !three.fire,
                cnt_joined: true,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{C64Runtime, Model};
    use emu198x_shell::{
        HostIo, InputEvent, MachineCore, NullAudioSink, NullFrameSink, NullTraceSink, ResetKind,
    };

    const CONTROLS: [&str; 5] = ["up", "down", "left", "right", "fire"];
    const KINDS: [UserPortJoysticks; 4] = [
        UserPortJoysticks::Protovision,
        UserPortJoysticks::Hitmen,
        UserPortJoysticks::Kingsoft,
        UserPortJoysticks::Starbyte,
    ];

    /// A blank machine whose ROMs are zeroes: the CPU never touches a CIA.
    fn runtime(kind: UserPortJoysticks) -> C64Runtime {
        let mut runtime = C64Runtime::blank(Model::ALL[0]);
        runtime.set_user_port_joysticks(Some(kind));
        runtime
    }

    fn run(runtime: &mut C64Runtime, events: &[InputEvent]) {
        let target = emu198x_shell::MachineTime::new(runtime.time().get() + 300);
        runtime
            .run_until(
                target,
                &mut HostIo {
                    input_events: events,
                    frame_sink: &mut NullFrameSink,
                    audio_sink: &mut NullAudioSink,
                    trace_sink: &mut NullTraceSink,
                },
            )
            .expect("runs");
    }

    fn button(port: u8, name: &str, pressed: bool) -> InputEvent {
        InputEvent::Button {
            port,
            name: name.to_owned().into(),
            pressed,
        }
    }

    /// Clock SP2 into CIA #2 as the Hitmen notes' `setup` and `read` do.
    fn serial(runtime: &mut C64Runtime) -> u8 {
        for (address, value) in [
            (0xDC0D, 0x7F),
            (0xDD0D, 0x7F),
            (0xDD0E, 0x11),
            (0xDC04, 0x01),
            (0xDC05, 0x00),
            (0xDC0E, 0x51),
            (0xDC0C, 0xFF),
        ] {
            runtime.machine_mut().cpu_write(address, value);
        }
        run(runtime, &[]);
        runtime.machine_mut().cpu_read(0xDD0C)
    }

    /// Joysticks 3 and 4 as a game for `kind` reads them: bits 0 to 4 are up,
    /// down, left, right and fire, set while pressed.
    fn read(runtime: &mut C64Runtime, kind: UserPortJoysticks) -> [u8; 2] {
        let pick = |byte: u8, bits: [u8; 4]| {
            bits.iter()
                .enumerate()
                .fold(0, |out, (i, bit)| out | (!byte >> bit & 1) << i)
        };
        let machine = runtime.machine_mut();
        machine.cpu_write(0xDD02, 0x3B);
        machine.cpu_write(0xDD03, 0x00);
        if kind == UserPortJoysticks::Protovision {
            machine.cpu_write(0xDD03, 0x80);
            machine.cpu_write(0xDD01, 0x80);
            run(runtime, &[]);
            let three = !runtime.machine_mut().cpu_read(0xDD01) & 0x1F;
            runtime.machine_mut().cpu_write(0xDD01, 0x00);
            run(runtime, &[]);
            let four = !runtime.machine_mut().cpu_read(0xDD01);
            return [three, four & 0x0F | (four & 0x20) >> 1];
        }
        run(runtime, &[]);
        let pb = runtime.machine_mut().cpu_read(0xDD01);
        let pa2 = u8::from(runtime.machine_mut().cpu_read(0xDD00) & 0x04 == 0);
        let sp2 = u8::from(serial(runtime) != 0xFF);
        let fire = |bit: u8| !pb >> bit & 1;
        match kind {
            UserPortJoysticks::Protovision => unreachable!(),
            UserPortJoysticks::Hitmen => [
                pick(pb, [0, 1, 2, 3]) | pa2 << 4,
                pick(pb, [4, 5, 6, 7]) | sp2 << 4,
            ],
            UserPortJoysticks::Kingsoft => [
                pick(pb, [7, 7, 6, 5]) & !1 | pa2 | fire(4) << 4,
                pick(pb, [3, 2, 1, 0]) | sp2 << 4,
            ],
            UserPortJoysticks::Starbyte => [
                pick(pb, [3, 0, 2, 1]) | sp2 << 4,
                pick(pb, [5, 5, 7, 6]) & !1 | pa2 | fire(4) << 4,
            ],
        }
    }

    #[test]
    fn each_switch_reads_as_itself_and_nothing_else() {
        for kind in KINDS {
            let mut runtime = runtime(kind);
            assert_eq!(read(&mut runtime, kind), [0, 0], "{kind:?} at rest");
            for stick in 0..2 {
                for (bit, name) in CONTROLS.into_iter().enumerate() {
                    let port = stick as u8 + 3;
                    run(&mut runtime, &[button(port, name, true)]);
                    let mut expected = [0, 0];
                    expected[stick] = 1 << bit;
                    assert_eq!(read(&mut runtime, kind), expected, "{kind:?} {port} {name}");
                    run(&mut runtime, &[button(port, name, false)]);
                }
            }
        }
    }

    #[test]
    fn unplugging_an_adapter_lets_go_of_the_port() {
        for kind in KINDS {
            let mut runtime = runtime(kind);
            let held: Vec<_> = [3, 4]
                .into_iter()
                .flat_map(|port| CONTROLS.map(|name| button(port, name, true)))
                .collect();
            run(&mut runtime, &held);
            assert_ne!(read(&mut runtime, kind), [0, 0]);
            runtime.set_user_port_joysticks(None);
            run(&mut runtime, &[]);
            // CIA #2 keeps the last byte it was clocked, so look at the pins.
            let machine = runtime.machine_mut();
            machine.cpu_write(0xDD02, 0x3B);
            machine.cpu_write(0xDD03, 0x00);
            run(&mut runtime, &[]);
            let machine = runtime.machine();
            assert_eq!(machine.user_port_pb(), 0xFF, "{kind:?}");
            assert!(machine.user_port_pa2(), "{kind:?}");
            assert!(machine.user_port_sp2(), "{kind:?}");
            assert!(machine.user_port_cnt2(), "{kind:?}");
        }
    }

    #[test]
    fn a_version_26_save_still_loads_with_its_adapter() {
        let mut runtime = runtime(UserPortJoysticks::Starbyte);
        run(&mut runtime, &[button(4, "left", true)]);
        let saved = runtime.snapshot().expect("save");
        // The adapter went straight after the version-25 state, and nothing
        // followed it.
        let adapter = postcard::to_allocvec(&runtime.user_port_joysticks).expect("adapter");
        let extras = C64FamilyMachine::snapshot_extras(runtime.machine()).expect("extras");
        let state = saved.len() - extras.len() - adapter.len();
        let mut old = [&saved[..state], &adapter[1..]].concat();
        old[0] = 26;

        let mut restored = C64Runtime::blank(Model::ALL[0]);
        restored.restore(&old).expect("restore");
        assert_eq!(
            restored.user_port_joysticks(),
            Some(UserPortJoysticks::Starbyte)
        );
        assert_eq!(restored.snapshot().expect("again"), saved);
    }

    #[test]
    fn an_adapter_is_saved_only_while_it_is_plugged_in() {
        let mut runtime = runtime(UserPortJoysticks::Starbyte);
        run(&mut runtime, &[button(4, "left", true)]);
        let with = runtime.snapshot().expect("with an adapter");
        runtime.set_user_port_joysticks(None);
        let without = runtime.snapshot().expect("without");
        assert_eq!((with[0], without[0]), (28, 28));
        assert!(with.len() > without.len());

        let mut restored = C64Runtime::blank(Model::ALL[0]);
        restored.restore(&with).expect("restore");
        assert_eq!(
            restored.user_port_joysticks(),
            Some(UserPortJoysticks::Starbyte)
        );
        assert_eq!(restored.snapshot().expect("again"), with);
        assert_eq!(
            read(&mut restored, UserPortJoysticks::Starbyte),
            [0, 1 << 2]
        );
        restored.restore(&without).expect("restore");
        assert_eq!(restored.user_port_joysticks(), None);
    }

    #[test]
    fn an_adapter_stays_plugged_in_through_a_reset() {
        let mut runtime = runtime(UserPortJoysticks::Hitmen);
        runtime.reset(ResetKind::Hard);
        run(&mut runtime, &[button(3, "up", true)]);
        assert_eq!(read(&mut runtime, UserPortJoysticks::Hitmen), [1, 0]);
    }
}
