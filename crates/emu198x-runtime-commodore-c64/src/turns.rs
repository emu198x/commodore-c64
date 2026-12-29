//! Whose turn it is to run: the computer's or one of its drives'.

use crate::runtime::IEC_PORT_COUNT;

#[derive(Clone, Copy)]
struct Turn {
    /// How far the drive's next cycle lies ahead of the computer's, in seconds
    /// times both clock rates, which keeps it a whole number.
    lead: i128,
    hz: i128,
}

/// Keeps the computer and its drives in step: whichever is furthest behind in
/// virtual time (cycles over clock rate) runs next. Ties favour the lowest
/// port, then the computer.
pub(crate) struct DriveTurns {
    machine_hz: i128,
    drives: [Option<Turn>; IEC_PORT_COUNT],
}

impl DriveTurns {
    /// Start from each clock's cycles so far, with each drive's clock rate.
    pub(crate) fn new(
        machine_cycles: u64,
        machine_hz: u64,
        drives: [Option<(u64, u64)>; IEC_PORT_COUNT],
    ) -> Self {
        let machine_hz = i128::from(machine_hz);
        let machine_next = i128::from(machine_cycles) + 1;
        Self {
            machine_hz,
            drives: drives.map(|drive| {
                let (cycles, hz) = drive?;
                let hz = i128::from(hz);
                Some(Turn {
                    lead: (i128::from(cycles) + 1) * machine_hz - machine_next * hz,
                    hz,
                })
            }),
        }
    }

    /// The port of the drive to run, or `None` for the computer.
    #[inline]
    pub(crate) fn next(&self) -> Option<usize> {
        let mut best: Option<(usize, Turn)> = None;
        for (port, turn) in self.drives.iter().enumerate() {
            if let Some(turn) = turn
                && turn.lead < 0
                && best.is_none_or(|(_, best)| turn.lead * best.hz < best.lead * turn.hz)
            {
                best = Some((port, *turn));
            }
        }
        best.map(|(port, _)| port)
    }

    /// The cycles the drive on `port` is behind the computer.
    pub(crate) fn owed(&self, port: usize) -> u64 {
        let behind = self.drives[port].map_or(0, |turn| (-turn.lead).max(0));
        u64::try_from((behind + self.machine_hz - 1) / self.machine_hz).unwrap_or(u64::MAX)
    }

    /// Record `cycles` cycles of the drive on `port`.
    pub(crate) fn drive_ran(&mut self, port: usize, cycles: u64) {
        if let Some(turn) = &mut self.drives[port] {
            turn.lead += self.machine_hz * i128::from(cycles);
        }
    }

    /// Record one cycle of the computer.
    #[inline]
    pub(crate) fn machine_ticked(&mut self) {
        for turn in self.drives.iter_mut().flatten() {
            turn.lead -= turn.hz;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The rule itself: the earliest next cycle, by cross-multiplication.
    fn furthest_behind(
        machine: (u64, u64),
        drives: &[Option<(u64, u64)>; IEC_PORT_COUNT],
    ) -> Option<usize> {
        let mut best = (u128::from(machine.0) + 1, u128::from(machine.1));
        let mut port = None;
        for (at, drive) in drives.iter().enumerate() {
            if let Some((cycles, hz)) = *drive {
                let next = (u128::from(cycles) + 1, u128::from(hz));
                if next.0 * best.1 < best.0 * next.1 {
                    best = next;
                    port = Some(at);
                }
            }
        }
        port
    }

    #[test]
    fn turns_follow_virtual_time_for_every_mix_of_drives() {
        for machine_hz in [985_248_u64, 1_022_727, 1_000_000] {
            for drives in [
                [None; 4],
                [Some((0, 1_000_000)), None, None, None],
                [Some((0, 1_000_000)), Some((0, 2_000_000)), None, None],
                [
                    Some((7, 2_000_000)),
                    Some((3, 1_000_000)),
                    Some((3, 1_000_000)),
                    Some((0, 2_000_000)),
                ],
                // Attached late, so it has a long way to catch up.
                [None, Some((0, 1_000_000)), None, Some((90_000, 2_000_000))],
            ] {
                let mut machine = (50_000_u64, machine_hz);
                let mut drives = drives;
                let mut turns = DriveTurns::new(machine.0, machine.1, drives);
                for _ in 0..300_000 {
                    let expected = furthest_behind(machine, &drives);
                    assert_eq!(turns.next(), expected);
                    match expected {
                        Some(port) => {
                            drives[port].as_mut().expect("a fitted drive").0 += 1;
                            turns.drive_ran(port, 1);
                        }
                        None => {
                            machine.0 += 1;
                            turns.machine_ticked();
                        }
                    }
                }
            }
        }
    }
}
