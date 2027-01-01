//! Cartridges on the C128: the C64's, which start C64 mode, and its own. And
//! the function ROM that goes in the socket inside it.
//!
//! The real-ROM tests are gated `#[ignore]` and read the same folders as
//! `c128_c64_mode.rs`. Every cartridge here is made up.

mod common;

use common::c128::{query, real_firmware, run_frames};
use emu198x_runtime_commodore_c64::{C128Model, C128Runtime};
use emu198x_shell::{
    FamilyRuntime, HostIo, InputEvent, MachineCore, MachineError, MediaImage, MediaKind, MediaSet,
    NullAudioSink, NullFrameSink, NullTraceSink, ResetKind,
};
use serde_json::json;

/// A `.crt` image: its hardware type, its lines (0 is pulled low), and its
/// chips by bank and address.
fn crt(hardware_type: u8, exrom: u8, game: u8, chips: &[(u8, u16, Vec<u8>)]) -> Vec<u8> {
    let mut crt = b"C64 CARTRIDGE   \0\0\0\x40\x01\0".to_vec();
    crt.extend([0, hardware_type, exrom, game]);
    crt.resize(0x40, 0);
    for (bank, address, rom) in chips {
        crt.extend(b"CHIP\0\0\x20\x10\0\0\0");
        crt.push(*bank);
        crt.extend(address.to_be_bytes());
        crt.extend([0x20, 0x00]);
        crt.extend(rom);
    }
    crt
}

/// An 8 KB chip with `program` at its offset 9 and the vectors and signature
/// that make the C64's KERNAL start it at `$8009`.
fn autostart(program: &[u8]) -> Vec<u8> {
    let mut rom = vec![0; 0x2000];
    rom[..9].copy_from_slice(&[0x09, 0x80, 0x09, 0x80, 0xC3, 0xC2, 0xCD, 0x38, 0x30]);
    rom[9..9 + program.len()].copy_from_slice(program);
    rom
}

/// Copy a byte from each address to `$0400` up, count the runs in `$0410`,
/// and stop.
fn report(addresses: &[u16]) -> Vec<u8> {
    let mut program = vec![0x78]; // SEI
    for (to, from) in addresses.iter().enumerate() {
        let [lo, hi] = from.to_le_bytes();
        program.extend([0xAD, lo, hi, 0x8D, to as u8, 0x04]);
    }
    program.extend([0xEE, 0x10, 0x04, 0xD0, 0xFE, 0xF0, 0xFE]); // INC, then loop
    program
}

fn plug_in(runtime: &mut C128Runtime, image: &[u8]) -> Result<(), MachineError> {
    let mut media = MediaSet::new();
    media.push(MediaImage::new("cartridge-1", MediaKind::Cartridge, image));
    runtime.load_media(&media)
}

fn fit_rom(runtime: &mut C128Runtime, image: &[u8]) -> Result<(), MachineError> {
    let mut media = MediaSet::new();
    media.push(MediaImage::new("internal-rom", MediaKind::Cartridge, image));
    runtime.load_media(&media)
}

fn seen<const N: usize>(runtime: &C128Runtime) -> [u8; N] {
    std::array::from_fn(|at| runtime.machine().ram(0x0400 + at as u32))
}

fn in_c64_mode(runtime: &C128Runtime) -> bool {
    query(runtime, "c128.c64_mode.active") == Some(json!(true))
}

#[test]
fn the_slot_takes_only_cartridges_and_keeps_them() {
    let mut runtime = C128Runtime::blank(C128Model::C128Pal);
    assert!(plug_in(&mut runtime, b"not a cartridge").is_err());
    let mut media = MediaSet::new();
    let image = crt(0, 0, 1, &[(0, 0x8000, vec![0x11; 0x2000])]);
    media.push(MediaImage::new("cartridge-1", MediaKind::Disk, &image));
    assert!(runtime.load_media(&media).is_err());
    // No lines are pulled low yet.
    assert!(runtime.machine().peek(0xD505) & 0x30 == 0x30);

    let sensed = |runtime: &C128Runtime| runtime.machine().peek(0xD505) & 0x30;
    plug_in(&mut runtime, &image).expect("cartridge");
    assert_eq!(sensed(&runtime), 0x10);
    runtime.reset(ResetKind::Hard);
    assert_eq!(sensed(&runtime), 0x10, "through a reset");

    let saved = runtime.snapshot().expect("save");
    let mut restored = C128Runtime::blank(C128Model::C128Pal);
    restored.restore(&saved).expect("restore");
    assert!(restored.snapshot().expect("save") == saved);
    assert_eq!(sensed(&restored), 0x10, "through a save");
    restored.reset(ResetKind::Hard);
    assert_eq!(sensed(&restored), 0x10, "and a reset after it");

    runtime.eject_media("cartridge-1").expect("eject");
    assert_eq!(sensed(&runtime), 0x30);
    runtime.reset(ResetKind::Hard);
    assert_eq!(sensed(&runtime), 0x30);
}

/// Version 34 is version 35 without the half cycle at the end, version 33 has
/// no tape deck or CAPS LOCK before it,
/// version 32 has no internal ROM before them, version 31 has
/// no C128 cartridge before it either, and version 30 no cartridge port.
#[test]
fn a_save_from_before_each_slot_has_it_empty() {
    let empty = C128Runtime::blank(C128Model::C128Pal);
    let mut saved = empty.snapshot().expect("save");
    assert_eq!(saved[0], 35);
    let half = postcard::to_allocvec(&empty.machine().first_half()).expect("none");
    let tape = postcard::to_allocvec(&(empty.machine().datasette(), empty.machine().caps_lock()))
        .expect("tape");
    let internal = postcard::to_allocvec(&empty.machine().internal_rom()).expect("none");
    let c128 = postcard::to_allocvec(&empty.machine().c128_cartridge()).expect("none");
    let port = postcard::to_allocvec(&empty.machine().cartridge_state()).expect("port");
    for (version, part) in [
        (34, half),
        (33, tape),
        (32, internal),
        (31, c128),
        (30, port),
    ] {
        assert!(saved.ends_with(&part));
        saved.truncate(saved.len() - part.len());
        saved[0] = version;
        for image in [
            crt(0, 0, 1, &[(0, 0x8000, vec![0x11; 0x2000])]),
            c128_crt(0, &[(0, 0x8000, vec![0x11; 0x4000])]),
        ] {
            let mut runtime = C128Runtime::blank(C128Model::C128Pal);
            plug_in(&mut runtime, &image).expect("cartridge");
            fit_rom(&mut runtime, &[0x44; 0x4000]).expect("ROM");
            runtime.restore(&saved).expect("restore");
            assert!(runtime.snapshot().expect("save") == empty.snapshot().expect("save"));
        }
    }
}

/// A C128 `.crt` image of 16 KB chips, by bank and address.
fn c128_crt(hardware_type: u8, chips: &[(u8, u16, Vec<u8>)]) -> Vec<u8> {
    let mut crt = b"C128 CARTRIDGE  \0\0\0\x40\x02\0\0".to_vec();
    crt.push(hardware_type);
    crt.resize(0x40, 0);
    for (bank, address, rom) in chips {
        crt.extend(b"CHIP\0\0\x40\x10\0\0\0");
        crt.push(*bank);
        crt.extend(address.to_be_bytes());
        crt.extend([0x40, 0x00]);
        crt.extend(rom);
    }
    crt
}

/// A 16 KB function ROM for `address`, which the KERNAL calls at its first byte.
/// With `id` 1 that is at once, and with any other, once BASIC has started.
fn function_rom(address: u16, id: u8, program: &[u8]) -> Vec<u8> {
    let [page, _] = address.to_be_bytes();
    let mut rom = vec![0; 0x4000];
    rom[..10].copy_from_slice(&[0x4C, 0x10, page, 0x4C, 0x10, page, id, 0x43, 0x42, 0x4D]);
    rom[0x10..0x10 + program.len()].copy_from_slice(program);
    rom
}

/// The 8502's map with the cartridge in both areas and I/O on, set through the
/// MMU as a program in common RAM would.
fn map_cartridge(runtime: &mut C128Runtime) {
    runtime.machine_mut().poke(0xFF00, 0x2A);
}

#[test]
fn a_c128_cartridge_takes_the_slot_and_leaves_the_machine_in_c128_mode() {
    let mut runtime = C128Runtime::blank(C128Model::C128Pal);
    let c64 = crt(0, 0, 1, &[(0, 0x8000, vec![0x11; 0x2000])]);
    let image = c128_crt(
        0,
        &[
            (0, 0x8000, vec![0x22; 0x4000]),
            (0, 0xC000, vec![0x33; 0x4000]),
        ],
    );
    plug_in(&mut runtime, &c64).expect("C64 cartridge");
    plug_in(&mut runtime, &image).expect("C128 cartridge");
    let seen = |runtime: &mut C128Runtime| {
        map_cartridge(runtime);
        let machine = runtime.machine();
        assert_eq!(machine.peek(0xD505) & 0x30, 0x30, "no line pulled low");
        [machine.peek(0x8000), machine.peek(0xFFFF)]
    };
    assert_eq!(seen(&mut runtime), [0x22, 0x33]);
    runtime.reset(ResetKind::Hard);
    assert_eq!(seen(&mut runtime), [0x22, 0x33], "through a reset");

    let saved = runtime.snapshot().expect("save");
    let mut restored = C128Runtime::blank(C128Model::C128Pal);
    plug_in(&mut restored, &c64).expect("C64 cartridge");
    restored.restore(&saved).expect("restore");
    assert!(restored.snapshot().expect("save") == saved);
    restored.reset(ResetKind::Hard);
    assert_eq!(
        seen(&mut restored),
        [0x22, 0x33],
        "through a save and a reset"
    );

    plug_in(&mut restored, &c64).expect("C64 cartridge");
    assert_eq!(restored.machine().peek(0xD505) & 0x30, 0x10);
    assert!(restored.machine().c128_cartridge().is_none());
    runtime.eject_media("cartridge-1").expect("eject");
    runtime.reset(ResetKind::Hard);
    assert!(runtime.machine().c128_cartridge().is_none());
}

/// The internal ROM has its own places in the map, so it and a cartridge can be
/// in together.
#[test]
fn an_internal_rom_stays_in_its_socket_beside_a_cartridge() {
    let mut runtime = C128Runtime::blank(C128Model::C128Pal);
    let image = c128_crt(0, &[(0, 0x8000, vec![0x22; 0x4000])]);
    plug_in(&mut runtime, &image).expect("cartridge");
    assert!(fit_rom(&mut runtime, &image).is_err(), "not a bare ROM");
    assert!(runtime.machine().internal_rom().is_none());
    let rom = [vec![0x44; 0x4000], vec![0x55; 0x4000]].concat();
    fit_rom(&mut runtime, &rom).expect("ROM");

    let seen = |runtime: &mut C128Runtime| {
        // Internal in both areas, then the cartridge in the low one.
        let machine = runtime.machine_mut();
        machine.poke(0xFF00, 0x16);
        let internal = [machine.peek(0x8000), machine.peek(0xFFFF)];
        machine.poke(0xFF00, 0x1A);
        (internal, machine.peek(0x8000))
    };
    assert_eq!(seen(&mut runtime), ([0x44, 0x55], 0x22));
    runtime.reset(ResetKind::Hard);
    assert_eq!(seen(&mut runtime), ([0x44, 0x55], 0x22), "through a reset");

    let saved = runtime.snapshot().expect("save");
    let mut restored = C128Runtime::blank(C128Model::C128Pal);
    restored.restore(&saved).expect("restore");
    assert!(restored.snapshot().expect("save") == saved);
    restored.reset(ResetKind::Hard);
    assert_eq!(seen(&mut restored), ([0x44, 0x55], 0x22), "through a save");

    restored.eject_media("cartridge-1").expect("eject");
    assert!(restored.machine().internal_rom().is_some());
    restored.eject_media("internal-rom").expect("eject");
    restored.reset(ResetKind::Hard);
    assert!(restored.machine().internal_rom().is_none());
}

fn started_with(model: C128Model, image: &[u8]) -> C128Runtime {
    started_with_frames(model, image, 150)
}

fn started_with_frames(model: C128Model, image: &[u8], frames: u32) -> C128Runtime {
    let mut runtime = C128Runtime::from_firmware(model, &real_firmware()).expect("firmware");
    plug_in(&mut runtime, image).expect("cartridge");
    runtime.reset(ResetKind::Hard);
    run_frames(&mut runtime, frames);
    runtime
}

fn press_freeze(runtime: &mut C128Runtime) {
    runtime
        .run_frame(&mut HostIo {
            input_events: &[InputEvent::Key {
                name: "freeze".into(),
                pressed: true,
            }],
            frame_sink: &mut NullFrameSink,
            audio_sink: &mut NullAudioSink,
            trace_sink: &mut NullTraceSink,
        })
        .expect("frame");
}

#[test]
#[ignore = "needs the real C128 and C64 ROMs"]
fn the_real_roms_start_each_kind_of_cartridge() {
    for model in C128Model::ALL {
        // 8K, with BASIC still in the map above it.
        let rom = autostart(&report(&[0x9FFF, 0xA004, 0xFF80]));
        let mut runtime = started_with(model, &crt(0, 0, 1, &[(0, 0x8000, rom)]));
        assert!(in_c64_mode(&runtime));
        assert_eq!(seen::<3>(&runtime), [0x00, 0x43, 0x03], "C of CBMBASIC");

        // The port empty again, it is a C128.
        runtime.eject_media("cartridge-1").expect("eject");
        runtime.reset(ResetKind::Hard);
        run_frames(&mut runtime, 400);
        assert!(!in_c64_mode(&runtime));
        let screen = query(&runtime, "screen.text.lines").expect("screen");
        assert!(screen.to_string().contains("COMMODORE BASIC V7.0"));

        // 16K, which replaces BASIC.
        let chips = [
            (0, 0x8000, autostart(&report(&[0xA004, 0xFF80]))),
            (0, 0xA000, vec![0x77; 0x2000]),
        ];
        let runtime = started_with(model, &crt(0, 0, 0, &chips));
        assert_eq!(seen::<2>(&runtime), [0x77, 0x03]);

        // Ultimax, which replaces the KERNAL and has its own reset vector.
        let mut high = vec![0x66; 0x2000];
        let program = report(&[0xE100, 0x8000]);
        high[..program.len()].copy_from_slice(&program);
        high[0x1FFC..0x1FFE].copy_from_slice(&[0x00, 0xE0]);
        let chips = [(0, 0x8000, vec![0x55; 0x2000]), (0, 0xE000, high)];
        let runtime = started_with(model, &crt(0, 1, 0, &chips));
        assert!(in_c64_mode(&runtime));
        assert_eq!(seen::<2>(&runtime), [0x66, 0x55]);

        // Ocean: bank 1 through $DE00, by a program running in RAM.
        let program = [
            0xA2, 0x0F, 0xBD, 0x19, 0x80, 0x9D, 0x00, 0xC0, 0xCA, 0x10, 0xF7, // copy
            0x4C, 0x00, 0xC0, 0xEA, 0xEA, // JMP $C000; the copied code is at $8019
            0xA9, 0x01, 0x8D, 0x00, 0xDE, 0xAD, 0x00, 0x9F, 0x8D, 0x00, 0x04, // bank 1
            0xD0, 0xFE, 0xF0, 0xFE, 0xEA,
        ];
        let chips = [
            (0, 0x8000, autostart(&program)),
            (1, 0x8000, vec![0xB1; 0x2000]),
        ];
        let runtime = started_with(model, &crt(5, 0, 1, &chips));
        assert_eq!(seen::<1>(&runtime), [0xB1]);
    }
}

/// `INC $0410`, then back to the KERNAL.
const COUNT_AND_RETURN: [u8; 4] = [0xEE, 0x10, 0x04, 0x60];

#[test]
#[ignore = "needs the real C128 and C64 ROMs"]
fn the_real_roms_start_function_roms_in_either_area() {
    for model in C128Model::ALL {
        for address in [0x8000, 0xC000] {
            // ID 1 takes over before BASIC starts.
            let rom = function_rom(address, 1, &report(&[address + 7, address + 0x3000]));
            let mut runtime = started_with(model, &c128_crt(0, &[(0, address, rom)]));
            assert!(!in_c64_mode(&runtime));
            assert_eq!(seen::<2>(&runtime), [0x43, 0x00], "{address:04X}");
            assert_eq!(runtime.machine().ram(0x0410), 1);
            runtime.reset(ResetKind::Hard);
            run_frames(&mut runtime, 150);
            assert_eq!(runtime.machine().ram(0x0410), 1, "after a reset");

            // Any other ID is called once BASIC is up, and can return to it.
            let mut program = COUNT_AND_RETURN.to_vec();
            program[1..3].copy_from_slice(&[0x10, 0x13]);
            let rom = function_rom(address, 0xFF, &program);
            let runtime = started_with_frames(model, &c128_crt(0, &[(0, address, rom)]), 700);
            assert_eq!(runtime.machine().ram(0x1310), 1, "{address:04X}");
            let screen = query(&runtime, "screen.text.lines").expect("screen");
            assert!(screen.to_string().contains("READY."), "{address:04X}");
        }
    }
}

/// The KERNAL looks for the internal ROM as it does for a cartridge, in both
/// areas, and lists the ID of each it finds at `$0AC1-$0AC4`.
#[test]
#[ignore = "needs the real C128 and C64 ROMs"]
fn the_real_roms_start_an_internal_rom() {
    for model in C128Model::ALL {
        for (area, address) in [(0, 0x8000), (1, 0xC000)] {
            let mut program = COUNT_AND_RETURN.to_vec();
            program[1..3].copy_from_slice(&[0x10, 0x13]);
            let mut image = vec![0; 0x8000];
            image[area * 0x4000..][..0x4000]
                .copy_from_slice(&function_rom(address, 0xFE, &program));
            let mut runtime =
                C128Runtime::from_firmware(model, &real_firmware()).expect("firmware");
            fit_rom(&mut runtime, &image).expect("ROM");
            runtime.reset(ResetKind::Hard);
            run_frames(&mut runtime, 700);
            let ram = |addr| runtime.machine().ram(addr);
            assert_eq!(ram(0x1310), 1, "{address:04X}");
            let ids: Vec<u8> = (0x0AC1..=0x0AC4).map(ram).collect();
            assert_eq!(
                ids.iter().filter(|id| **id == 0xFE).count(),
                1,
                "{ids:02X?}"
            );
            assert!(!in_c64_mode(&runtime));
            let screen = query(&runtime, "screen.text.lines").expect("screen");
            assert!(screen.to_string().contains("READY."), "{address:04X}");
        }
    }
}

/// Partner 128's button runs the program at `$DEDE`, whose ROM is at offset
/// `$1EDE`, in place of the KERNAL's own handler.
#[test]
#[ignore = "needs the real C128 and C64 ROMs"]
fn the_partner_button_runs_its_own_handler() {
    let mut rom = function_rom(0x8000, 0xFF, &[0x60]);
    // INC $1311; LDA #$40; STA $DE80; RTI: count, let go and carry on.
    rom[0x1EDE..0x1EE7].copy_from_slice(&[0xEE, 0x11, 0x13, 0xA9, 0x40, 0x8D, 0x80, 0xDE, 0x40]);
    for model in C128Model::ALL {
        let image = c128_crt(2, &[(0, 0x8000, rom.clone())]);
        let mut runtime = started_with_frames(model, &image, 400);
        let count = |runtime: &C128Runtime| runtime.machine().ram(0x1311);
        let before = count(&runtime);
        for presses in 1..=2 {
            press_freeze(&mut runtime);
            run_frames(&mut runtime, 2);
            assert_eq!(count(&runtime), before.wrapping_add(presses));
        }
        assert!(!in_c64_mode(&runtime));
    }
}

/// An Action Replay's button interrupts the 8502 with the cartridge's own ROM
/// in place of the KERNAL.
#[test]
#[ignore = "needs the real C128 and C64 ROMs"]
fn the_freeze_button_reaches_the_cartridge() {
    let mut rom = autostart(&report(&[0x8000]));
    // The handler is at $E100 once frozen: INC $0411, and stop.
    rom[0x0100..0x0107].copy_from_slice(&[0xEE, 0x11, 0x04, 0xD0, 0xFE, 0xF0, 0xFE]);
    rom[0x1FFA..0x1FFC].copy_from_slice(&[0x00, 0xE1]);
    let mut runtime = started_with(C128Model::C128Pal, &crt(1, 0, 1, &[(0, 0x8000, rom)]));
    let ram = |runtime: &C128Runtime, addr| runtime.machine().ram(addr);
    let (runs, before) = (ram(&runtime, 0x0410), ram(&runtime, 0x0411));
    press_freeze(&mut runtime);
    run_frames(&mut runtime, 2);
    assert_eq!(ram(&runtime, 0x0410), runs);
    assert_eq!(ram(&runtime, 0x0411), before.wrapping_add(1));
}
