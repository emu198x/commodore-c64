//! The drives fall behind the computer between its looks at the serial bus.
//! Tracing a drive's ROM makes them keep up cycle by cycle instead, so a
//! traced and an untraced machine must always agree.
//!
//! No Commodore ROM is needed: the computer and the drives run random programs
//! that keep reading and driving the bus.

mod common;

use emu198x_common_commodore_c64::timing::TIMING_PAL_BREADBIN;
use emu198x_runtime_commodore_c64::{C64Runtime, C64SessionQueryProvider, DriveKind, Model};
use emu198x_shell::{FirmwareImage, FirmwareSet, HeadlessSession, MachineCore, MachineTime};

use common::{BASIC_ROM_SIZE, CHARACTER_ROM_SIZE, DOS1541_ROM_SIZE, KERNAL_ROM_SIZE};

const BIG_DOS_ROM_SIZE: usize = 0x8000;

/// A small xorshift generator, so a failure repeats.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 >> 16
    }

    fn below(&mut self, limit: u64) -> u64 {
        self.next() % limit
    }

    fn byte(&mut self) -> u8 {
        self.next() as u8
    }
}

/// A ROM whose reset code runs `setup`, then random reads, writes and
/// read-modify-writes of `ports` for ever, with pauses between them. What it
/// reads goes to RAM, so a wrong value lasts.
fn program(random: &mut Random, size: usize, setup: &[u8], ports: &[u16]) -> FirmwareBytes {
    let start = u16::try_from(0x1_0000 - size).expect("a ROM fits the address space");
    let mut code = setup.to_vec();
    let repeat = start + code.len() as u16;
    while code.len() < 0x600 {
        let [low, high] = ports[random.below(ports.len() as u64) as usize].to_le_bytes();
        match random.below(5) {
            0 => code.extend([0xA9, random.byte(), 0x8D, low, high]),
            1 => code.extend([0xAD, low, high, 0x85, random.byte() | 0x80]),
            2 => code.extend([0xEE, low, high]),
            3 => code.extend([0xA2, random.byte(), 0xCA, 0xD0, 0xFD]),
            _ => code.extend([0xA2, random.byte() & 7, 0xCA, 0xD0, 0xFD]),
        }
    }
    let [low, high] = repeat.to_le_bytes();
    code.extend([0x4C, low, high]);

    let mut rom = vec![0x40; size]; // RTI, wherever a vector may point.
    rom[..code.len()].copy_from_slice(&code);
    let [low, high] = start.to_le_bytes();
    rom[size - 6..].copy_from_slice(&[0x00, high + 0x10, low, high, 0x00, high + 0x10]);
    Box::leak(rom.into_boxed_slice())
}

type FirmwareBytes = &'static [u8];

#[test]
fn drives_that_fall_behind_match_drives_that_keep_up() {
    use DriveKind::{C1541, C1571, C1581};
    let layouts = [
        [Some(C1541), None, None, None],
        [Some(C1541), Some(C1581), None, None],
        [Some(C1541), Some(C1581), Some(C1571), Some(C1541)],
        [Some(C1541), None, None, Some(C1571)],
    ];
    std::thread::scope(|scope| {
        for seed in 0..12 {
            scope.spawn(move || check(seed, layouts[seed as usize % 4]));
        }
    });
}

/// Race the two machines, stopping often to compare their saved states.
fn check(seed: u64, layout: [Option<DriveKind>; 4]) {
    let mut random = Random((seed + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15));
    // SEI; the serial lines as outputs.
    let kernal = program(
        &mut random,
        KERNAL_ROM_SIZE,
        &[0x78, 0xA9, 0x3F, 0x8D, 0x02, 0xDD],
        &[0xDD00, 0xDD00, 0xDD00, 0xDD02, 0xD020],
    );
    let via = [0x78, 0xA9, 0x1A, 0x8D, 0x02, 0x18];
    // The 1571 also has its clock and fast serial buffers on $1801, and a CIA at
    // $4000. On a 1541 those are mirrors of the VIAs, or nothing.
    let via_ports = [0x1800, 0x1800, 0x1800, 0x1802, 0x1C00];
    let fast_ports = [0x1800, 0x1800, 0x1801, 0x1803, 0x400C, 0x400D, 0x400E];
    let cia = [0x78, 0xA9, 0x1A, 0x8D, 0x03, 0x40];
    let cia_ports = [0x4001, 0x4001, 0x4001, 0x4003, 0x4000, 0x400C, 0x400E];
    let mut firmware = FirmwareSet::new();
    for (id, rom) in [
        ("commodore-c64-kernal-rom", kernal),
        ("commodore-c64-basic-rom", &[0; BASIC_ROM_SIZE]),
        ("commodore-c64-character-rom", &[0; CHARACTER_ROM_SIZE]),
        (
            "commodore-1541-dos-rom",
            program(&mut random, DOS1541_ROM_SIZE, &via, &via_ports),
        ),
        (
            "commodore-1571-dos-rom",
            program(&mut random, BIG_DOS_ROM_SIZE, &via, &fast_ports),
        ),
        (
            "commodore-1581-dos-rom",
            program(&mut random, BIG_DOS_ROM_SIZE, &cia, &cia_ports),
        ),
    ] {
        firmware.push(FirmwareImage::new(id, rom));
    }

    let [mut behind, mut abreast] = [None, Some((0, 0))].map(|window| {
        let mut runtime = C64Runtime::from_firmware(Model::C64PalBreadbin, &firmware)
            .expect("ROMs of the right size make a machine");
        for (port, drive) in (8..).zip(layout) {
            runtime.set_port_drive(port, drive).expect("a known drive");
        }
        runtime.set_trace_drive_rom_window(window);
        HeadlessSession::new_with_query_provider(
            runtime,
            u64::from(TIMING_PAL_BREADBIN.cycles_per_frame),
            C64SessionQueryProvider,
        )
    });

    let mut time = 0;
    for stop in 0..24 {
        if stop % 8 == 7 {
            for session in [&mut behind, &mut abreast] {
                session.run_frames(1).expect("the machine runs a frame");
            }
            time = behind.machine().time().get();
        } else {
            time += 1 + random.below(5_000);
            for session in [&mut behind, &mut abreast] {
                session
                    .run_until(MachineTime::new(time))
                    .expect("the machine runs");
            }
        }
        let [behind, abreast] = [&behind, &abreast]
            .map(|session| session.machine().snapshot().expect("a machine saves"));
        assert!(behind == abreast, "seed {seed}, stop {stop}, cycle {time}");
    }
}
