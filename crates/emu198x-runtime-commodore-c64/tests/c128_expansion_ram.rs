//! GeoRAM and the 17xx REU on the C128, through the runtime and the real ROMs.
//!
//! The real-ROM tests are gated `#[ignore]` and read the same folders as
//! `c128_c64_mode.rs`. Some also run the REU programs `reu_testprogs.rs` does.

mod common;

use std::path::PathBuf;

use common::c128::{firmware, real_firmware, run_frames};
use emu198x_runtime_commodore_c64::{
    C64SessionQueryProvider, C128Model, C128Runtime, press_key, type_string,
};
use emu198x_shell::{FamilyRuntime, HeadlessSession, InputEvent, MachineCore, ResetKind};

type Session = HeadlessSession<C128Runtime, C64SessionQueryProvider>;

/// Made-up ROMs whose 8502 copies 64 KB to the REU again and again.
fn stub_runtime() -> C128Runtime {
    let mut kernal = vec![0xEA; 0x4000];
    kernal[0x1000..0x1009].copy_from_slice(&[0x01, 0x05, 0xD5, 0x3E, 0x01, 0xED, 0x79, 0x18, 0xFE]);
    // LDA #$1B  STA $D011  LDA #$90  STA $DF01  INC $0400  JMP $E005.
    kernal[0x2000..0x2010].copy_from_slice(&[
        0xA9, 0x1B, 0x8D, 0x11, 0xD0, 0xA9, 0x90, 0x8D, 0x01, 0xDF, 0xEE, 0x00, 0x04, 0x4C, 0x05,
        0xE0,
    ]);
    kernal[0x3FFC..0x3FFE].copy_from_slice(&[0x00, 0xE0]);
    let images = [
        ("commodore-c128-kernal-rom", kernal),
        ("commodore-c128-basic-lo-rom", vec![0; 0x4000]),
        ("commodore-c128-basic-hi-rom", vec![0; 0x4000]),
        ("commodore-c128-character-rom", vec![0; 0x2000]),
    ];
    C128Runtime::from_firmware(C128Model::C128Pal, &firmware(&images)).expect("made-up ROMs")
}

#[test]
fn a_save_made_during_a_transfer_carries_on_from_there() {
    let mut runtime = stub_runtime();
    runtime.set_reu(Some(512));
    runtime.set_georam(Some(512));
    run_frames(&mut runtime, 3);
    assert!(runtime.machine().expansion_ram().dma_active());
    let saved = runtime.snapshot().expect("save");
    assert_eq!(saved[0], 37, "the version");

    let mut restored = stub_runtime();
    restored.restore(&saved).expect("restore");
    assert!(restored.machine().expansion_ram().dma_active());
    assert_eq!(
        (restored.reu_kb(), restored.georam_kb()),
        (Some(512), Some(512))
    );
    run_frames(&mut runtime, 10);
    run_frames(&mut restored, 10);
    assert!(restored.snapshot().expect("save") == runtime.snapshot().expect("save"));
}

#[test]
fn a_save_without_an_expansion_has_the_older_version_and_unplugs_one() {
    let mut runtime = stub_runtime();
    run_frames(&mut runtime, 3);
    let saved = runtime.snapshot().expect("save");
    assert_eq!(saved[0], 35);
    runtime.set_reu(Some(128));
    runtime.restore(&saved).expect("restore");
    assert!(!runtime.machine().expansion_ram().has_reu());
    assert_eq!(runtime.reu_kb(), None);
}

#[test]
fn an_expansion_stays_plugged_in_through_a_reset() {
    let mut runtime = stub_runtime();
    runtime.set_reu(Some(256));
    runtime.set_georam(Some(512));
    runtime.reset(ResetKind::Hard);
    assert!(runtime.machine().expansion_ram().has_reu());
    assert!(runtime.machine().expansion_ram().has_georam());
    runtime.set_reu(None);
    runtime.set_georam(None);
    runtime.reset(ResetKind::Hard);
    assert!(!runtime.machine().expansion_ram().has_reu());
    assert!(!runtime.machine().expansion_ram().has_georam());
}

fn screen(session: &Session) -> String {
    let lines = session.query("screen.text.lines").expect("screen").value;
    lines
        .as_array()
        .expect("lines")
        .iter()
        .map(|line| line.as_str().expect("text").trim_end())
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

fn wait_for(session: &mut Session, frames: u32, expected: impl Fn(&str) -> bool) {
    for _ in 0..frames {
        if expected(&screen(session)) {
            return;
        }
        session.run_frames(1).expect("frame");
    }
    panic!("not within {frames} frames:\n{}", screen(session));
}

fn line(session: &mut Session, text: &str) {
    type_string(session, text, 3, 2).expect("typing");
    press_key(session, "return", 3).expect("typing");
}

/// Boot the real ROMs with a 512 KB REU, in C64 mode if asked.
fn booted(model: C128Model, c64_mode: bool) -> Session {
    let mut runtime = C128Runtime::from_firmware(model, &real_firmware()).expect("firmware");
    runtime.set_reu(Some(512));
    let ticks = runtime.machine().timing().cycles_per_frame.into();
    let mut session =
        HeadlessSession::new_with_query_provider(runtime, ticks, C64SessionQueryProvider);
    let hold = |session: &mut Session, pressed| {
        session.queue_input(InputEvent::Key {
            name: "commodore".into(),
            pressed,
        });
    };
    if c64_mode {
        hold(&mut session, true);
        session.run_frames(150).expect("frames");
        hold(&mut session, false);
    }
    wait_for(&mut session, 700, |text| text.ends_with("READY."));
    assert_eq!(session.machine().machine().c64_mode().active(), c64_mode);
    session
}

/// BASIC 7.0's own commands, each through the KERNAL's DMA CALL.
#[test]
#[ignore = "FIXTURE: requires the C128 ROMs"]
fn basic_stashes_fetches_and_swaps() {
    for model in C128Model::ALL {
        for speed in ["SLOW", "FAST"] {
            let mut session = booted(model, false);
            for text in [
                "10 FOR I=0 TO 9:POKE 8192+I,I+1:POKE 8448+I,100+I:NEXT",
                &format!("20 {speed}:STASH 10,8192,5,7"),
                "30 FETCH 10,8704,5,7",
                "40 SWAP 10,8448,5,7",
                "50 FETCH 10,8960,5,7:SLOW",
                "60 FOR J=8192 TO 8960 STEP 256",
                "70 PRINT PEEK(J);PEEK(J+9);PEEK(J+10):NEXT:PRINT\"DONE\"",
                "RUN",
            ] {
                line(&mut session, text);
            }
            wait_for(&mut session, 600, |text| text.contains("DONE\nREADY."));
            let text = screen(&session);
            let results: Vec<Vec<u32>> = text
                .lines()
                .skip_while(|line| *line != "RUN")
                .skip(1)
                .take(4)
                .map(|line| line.split_whitespace().flat_map(str::parse).collect())
                .collect();
            // What was stashed, what the swap brought in, the fetched copy, and
            // what the swap sent out.
            for (result, ends) in results.iter().zip([[1, 10], [1, 10], [1, 10], [100, 109]]) {
                assert_eq!(result[..2], ends, "{model:?} {speed}:\n{text}");
            }
            assert_eq!(results.len(), 4, "{text}");
        }
    }
}

fn testprogs_dir() -> PathBuf {
    std::env::var("EMU198X_C64_REU_TESTPROGS_DIR").map_or_else(
        |_| {
            PathBuf::from(std::env::var("HOME").expect("HOME")).join(".emu198x/test-suites/c64-reu")
        },
        PathBuf::from,
    )
}

fn run_program(session: &mut Session, name: &str, frames: u32) {
    let path = testprogs_dir().join(name);
    let prg = std::fs::read(&path).unwrap_or_else(|err| panic!("{}: {err}", path.display()));
    let machine = session.machine_mut().machine_mut();
    machine.load_prg(&prg).expect("load");
    line(session, "RUN");
    session.run_frames(frames).expect("program");
}

/// Oziphantom's `REU/c128` programs copy `$4000` to the REU and back to
/// `$4100`, at each speed and with the VIC in either RAM bank.
#[test]
#[ignore = "FIXTURE: requires the C128 ROMs + ~/.emu198x/test-suites/c64-reu"]
fn a_transfer_works_at_both_speeds_and_in_the_vics_bank() {
    for (name, bank) in [
        ("128_REU_Bankl0_0_1MHZ", 0),
        ("128_REU_Bankl0_0_2MHZ", 0),
        ("128_REU_Bankl0_0_2MHZ_VIC_BANK1", 1),
        ("128_REU_Bankl0_1_2MHZ_VIC_BANK_1", 1),
    ] {
        for model in C128Model::ALL {
            let mut session = booted(model, false);
            // Something to copy in the bank the program doesn't fill.
            let fill = "BANK1:FOR I=0 TO 255:POKE 16384+I,255-I:NEXT:BANK 15:PRINT\"SET\"";
            line(&mut session, fill);
            wait_for(&mut session, 300, |text| {
                text.ends_with("SET\n\nREADY.") || text.ends_with("SET\nREADY.")
            });
            assert_eq!(session.machine().machine().ram(0x1_4042), 0xBD);
            run_program(&mut session, &format!("c128/{name}.prg"), 60);
            let ram = |addr| session.machine().machine().ram(addr);
            let base = bank << 16;
            for at in 0..0xFF {
                assert_eq!(
                    ram(base + 0x4100 + at),
                    ram(base + 0x4000 + at),
                    "{name} {model:?} {at}"
                );
            }
            assert_eq!(ram(0x4000 + 0x42), 0x42, "{name}: the program ran");
            if bank == 1 {
                assert_eq!(ram(0x4100 + 0x42), 0, "{name}: bank 0 is left alone");
            }
        }
    }
}

/// In C64 mode the same programs give the same answers as on a C64.
#[test]
#[ignore = "FIXTURE: requires the C64 and C128 ROMs + ~/.emu198x/test-suites/c64-reu"]
fn c64_mode_passes_the_c64s_reu_programs() {
    for (model, expected) in [
        (C128Model::C128Pal, "1ST $5B, 2ND $88"),
        (C128Model::C128Ntsc, "1ST $5F, 2ND $8E"),
    ] {
        let mut session = booted(model, true);
        run_program(&mut session, "bonzai/spritetiming.prg", 600);
        let text = screen(&session);
        assert!(text.contains(expected), "{model:?}:\n{text}");
    }
    for (name, border) in [
        ("misc/twoblocks-auto", 5),
        ("misc/twoblocks-ff00-auto", 5),
        ("mirrors/mirrors512k", 13),
    ] {
        let mut session = booted(C128Model::C128Pal, true);
        run_program(&mut session, &format!("{name}.prg"), 500);
        let colour = session.machine().machine().vic_register(0x20) & 0x0F;
        assert_eq!(colour, border, "{name}");
    }
}
