//! C64 cartridges on the C128, which starts them in C64 mode.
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

fn seen<const N: usize>(runtime: &C128Runtime) -> [u8; N] {
    std::array::from_fn(|at| runtime.machine().ram(0x0400 + at as u32))
}

fn in_c64_mode(runtime: &C128Runtime) -> bool {
    query(runtime, "c128.c64_mode.active") == Some(json!(true))
}

#[test]
fn the_slot_takes_only_c64_cartridges_and_keeps_them() {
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

/// Version 30 is version 31 without the cartridge port at the end.
#[test]
fn a_save_from_before_the_slot_has_no_cartridge() {
    let empty = C128Runtime::blank(C128Model::C128Pal);
    let mut saved = empty.snapshot().expect("save");
    assert_eq!(saved[0], 31);
    let port = postcard::to_allocvec(&empty.machine().cartridge_state()).expect("port");
    assert!(saved.ends_with(&port));
    saved.truncate(saved.len() - port.len());
    saved[0] = 30;
    let mut runtime = C128Runtime::blank(C128Model::C128Pal);
    let image = crt(0, 0, 1, &[(0, 0x8000, vec![0x11; 0x2000])]);
    plug_in(&mut runtime, &image).expect("cartridge");
    runtime.restore(&saved).expect("restore");
    assert!(runtime.snapshot().expect("save") == empty.snapshot().expect("save"));
}

fn started_with(model: C128Model, image: &[u8]) -> C128Runtime {
    let mut runtime = C128Runtime::from_firmware(model, &real_firmware()).expect("firmware");
    plug_in(&mut runtime, image).expect("cartridge");
    runtime.reset(ResetKind::Hard);
    run_frames(&mut runtime, 150);
    runtime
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
    run_frames(&mut runtime, 2);
    assert_eq!(ram(&runtime, 0x0410), runs);
    assert_eq!(ram(&runtime, 0x0411), before.wrapping_add(1));
}
