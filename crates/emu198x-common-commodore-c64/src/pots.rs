//! The SID's two pot converters, fed by the board's control-port switch.
//!
//! POTX and POTY are updated every 512 phi2 cycles, and count from 0 at
//! minimum resistance to 255 at maximum (*Commodore 64 Programmer's Reference
//! Guide*, 1982, Appendix O). Each converter times how long the resistance on
//! its line takes to charge a capacitor. A count of up to 255 fills half the
//! period, and the capacitor must be emptied before it can be timed, so here
//! the first 256 cycles discharge it and the last 256 count.
//!
//! One pair of converters serves both control ports, through an analogue
//! switch that the keyboard scan also drives. A conversion that runs while
//! the switch moves sees part of each port. That is why the *1351 Mouse
//! User's Manual* (Commodore, 1986, "SID Register Cautions") warns that the
//! keyboard interrupt disturbs these registers.
//!
//! Not modelled: the few counts of jitter a real paddle shows, and whether
//! the register takes its value as the line crosses the threshold rather than
//! at the end of the period.

use serde::{Deserialize, Serialize};

/// Phi2 cycles from one update of POTX and POTY to the next.
const PERIOD: u64 = 512;
/// The part of each period that empties the capacitors.
const DISCHARGE: u64 = 256;

/// Charge at which a line reads high. Each cycle adds this divided by the
/// line's reading, rounded down. It is far larger than any product of two
/// readings and a count, so the rounding never moves a reading.
const THRESHOLD: u64 = 1 << 40;

/// What one control port puts on one pot line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PotSource {
    /// A resistor, given as the reading it produces alone. `0xFF` is an open
    /// line.
    Resistor(u8),
    /// A 1351 mouse, which has no resistor: it watches the converter and pulls
    /// the line high at the count it wants read.
    Mouse(u8),
}

impl PotSource {
    /// The charge this source adds at `count`.
    fn charge(self, count: u8) -> u64 {
        match self {
            Self::Resistor(0xFF) => 0,
            Self::Resistor(0) => THRESHOLD + 1,
            Self::Resistor(reading) => THRESHOLD / u64::from(reading),
            Self::Mouse(reading) if count >= reading => THRESHOLD + 1,
            Self::Mouse(_) => 0,
        }
    }
}

/// The conversion in progress on both lines, X then Y. The phase within the
/// period is the machine's cycle count, so it isn't kept here.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct PotConversion {
    /// Charge on each line, above [`THRESHOLD`] once it reads high.
    charge: [u64; 2],
    /// The count each line has reached, which stops as it reads high.
    count: [u8; 2],
}

impl PotConversion {
    /// Run the converters through phi2 cycle `cycle`. `ports` holds each
    /// port's X and Y sources, or `None` while the switch has it disconnected.
    ///
    /// Returns the new POTX and POTY on the cycle that completes a period.
    pub(crate) fn tick(
        &mut self,
        cycle: u64,
        ports: impl FnOnce() -> [Option<[PotSource; 2]>; 2],
    ) -> Option<[u8; 2]> {
        let phase = cycle % PERIOD;
        if phase < DISCHARGE {
            return (phase == 0).then(|| std::mem::take(self).count);
        }
        // At most 255, which is also the count of a line that never charges.
        let count = (phase - DISCHARGE) as u8;
        let ports = ports();
        for axis in 0..2 {
            if self.charge[axis] > THRESHOLD {
                continue;
            }
            self.count[axis] = count;
            self.charge[axis] += ports
                .iter()
                .flatten()
                .map(|port| port[axis].charge(count))
                .sum::<u64>();
        }
        None
    }

    /// The conversion in progress after `cycle` if `ports` has been connected
    /// since the period began. For a save that doesn't hold one.
    pub(crate) fn as_if_steady(cycle: u64, ports: [Option<[PotSource; 2]>; 2]) -> Self {
        let mut conversion = Self::default();
        for earlier in cycle - cycle % PERIOD + 1..=cycle {
            conversion.tick(earlier, || ports);
        }
        conversion
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The reading when `ports_at` gives the ports for each phase.
    fn convert(ports_at: impl Fn(u64) -> [Option<[PotSource; 2]>; 2]) -> [u8; 2] {
        let mut conversion = PotConversion::default();
        for cycle in 1..PERIOD {
            assert_eq!(conversion.tick(cycle, || ports_at(cycle)), None);
        }
        conversion
            .tick(PERIOD, || ports_at(0))
            .expect("the period is complete")
    }

    fn resistors(x: u8, y: u8) -> Option<[PotSource; 2]> {
        Some([PotSource::Resistor(x), PotSource::Resistor(y)])
    }

    #[test]
    fn a_steady_line_reads_its_own_value() {
        for reading in 0..=255 {
            let y = 255 - reading;
            assert_eq!(
                convert(|_| [resistors(reading, y), None]),
                [reading, y],
                "paddle"
            );
            assert_eq!(
                convert(|_| [None, Some([PotSource::Mouse(reading), PotSource::Mouse(y)])]),
                [reading, y],
                "mouse"
            );
        }
    }

    #[test]
    fn two_paddles_on_one_line_read_as_parallel_resistors() {
        for a in 1..=254_u8 {
            for b in 1..=254_u8 {
                let expected = (u32::from(a) * u32::from(b) / (u32::from(a) + u32::from(b))) as u8;
                assert_eq!(
                    convert(|_| [resistors(a, 0), resistors(b, 0xFF)]),
                    [expected, 0],
                    "{a} and {b}"
                );
            }
        }
        assert_eq!(
            convert(|_| [resistors(0xFF, 90), resistors(90, 0xFF)]),
            [90, 90]
        );
    }

    #[test]
    fn nothing_connected_reads_255() {
        assert_eq!(convert(|_| [None, None]), [0xFF, 0xFF]);
    }

    #[test]
    fn a_line_disconnected_for_part_of_the_count_reads_high_by_that_much() {
        // 100 cycles into the count the switch opens for 30 cycles.
        let reading = convert(|phase| {
            let open = (DISCHARGE + 100..DISCHARGE + 130).contains(&phase);
            [resistors(150, 60).filter(|_| !open), None]
        });
        assert_eq!(reading, [180, 60], "Y had finished before the gap");
        // Moving the switch while the lines discharge changes nothing.
        let reading = convert(|phase| [resistors(150, 60).filter(|_| phase >= DISCHARGE), None]);
        assert_eq!(reading, [150, 60]);
    }

    #[test]
    fn an_assumed_conversion_matches_one_that_ran() {
        let ports = [resistors(150, 60), None];
        let mut ran = PotConversion::default();
        for cycle in 1..=3 * PERIOD {
            ran.tick(cycle, || ports);
            assert_eq!(PotConversion::as_if_steady(cycle, ports), ran, "{cycle}");
        }
    }
}
