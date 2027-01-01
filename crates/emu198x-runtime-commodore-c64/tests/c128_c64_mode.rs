//! The C128's C64 mode: both ways in, the one way out, and what runs there.
//!
//! The real-ROM tests are gated `#[ignore]`. They read the C128's ROMs from
//! EMU198X_C128_ROM_DIR or `~/.emu198x/roms/commodore-c128`, and the C64's and
//! the drives' from EMU198X_C64_ROM_DIR or `~/.emu198x/roms/commodore-c64`.

mod common;

use common::c128::{firmware, insert, query, real_firmware, run_frames};
use emu198x_runtime_commodore_c64::{
    C64SessionQueryProvider, C128Model, C128Runtime, DriveKind, press_key, type_string,
};
use emu198x_shell::{FamilyRuntime, HeadlessSession, InputEvent, MachineCore, ResetKind};
use format198x_commodore_c64_d64::{D64Program, master};
use serde_json::json;

type Session = HeadlessSession<C128Runtime, C64SessionQueryProvider>;

/// Made-up ROMs. The Z80 BIOS sets MCR bit 6 as it starts the 8502, as the
/// real one does with the Commodore key held. The C64's KERNAL counts in
/// `$0400` and reads `$D500` and `$FF00` into `$0401` and `$0402`.
fn stub_images() -> Vec<(&'static str, Vec<u8>)> {
    let mut c128_kernal = vec![0xEA; 0x4000];
    // LD BC,$D505; LD A,$F1; OUT (C),A; spin.
    c128_kernal[0x1000..0x1009]
        .copy_from_slice(&[0x01, 0x05, 0xD5, 0x3E, 0xF1, 0xED, 0x79, 0x18, 0xFE]);
    let mut kernal = vec![0x5A; 0x2000];
    kernal[..18].copy_from_slice(&[
        0xAD, 0x00, 0xD5, 0x8D, 0x01, 0x04, // LDA $D500, STA $0401
        0xAD, 0x00, 0xFF, 0x8D, 0x02, 0x04, // LDA $FF00, STA $0402
        0xEE, 0x00, 0x04, // INC $0400
        0x4C, 0x0C, 0xE0, // JMP $E00C
    ]);
    kernal[0x1FFC..0x1FFE].copy_from_slice(&[0x00, 0xE0]);
    vec![
        ("commodore-c128-kernal-rom", c128_kernal),
        ("commodore-c128-basic-lo-rom", vec![0; 0x4000]),
        ("commodore-c128-basic-hi-rom", vec![0; 0x4000]),
        ("commodore-c128-character-rom", vec![0; 0x2000]),
        ("commodore-c64-basic-rom", vec![0; 0x2000]),
        ("commodore-c64-kernal-rom", kernal),
    ]
}

fn stub_runtime(images: &[(&'static str, Vec<u8>)]) -> C128Runtime {
    C128Runtime::from_firmware(C128Model::C128Pal, &firmware(images)).expect("made-up ROMs")
}

#[test]
fn setting_the_mode_bit_runs_the_c64s_kernal_without_the_mmu() {
    let mut runtime = stub_runtime(&stub_images());
    assert_eq!(
        query(&runtime, "c128.c64_mode.roms_fitted"),
        Some(json!(true))
    );
    run_frames(&mut runtime, 2);
    assert_eq!(query(&runtime, "c128.c64_mode.active"), Some(json!(true)));
    let counted = runtime.machine().ram(0x0400);
    run_frames(&mut runtime, 1);
    assert_ne!(runtime.machine().ram(0x0400), counted, "the C64's KERNAL");
    assert_eq!(
        runtime.machine().ram(0x0402),
        0x5A,
        "$FF00 is the C64's KERNAL, not the configuration register"
    );
}

/// A C128 with no C64 ROMs works as before, and says what it needs when a
/// program enters C64 mode.
#[test]
fn c64_mode_without_its_roms_says_what_is_missing() {
    let images = stub_images();
    for missing in [&images[..4], &images[..5]] {
        let mut runtime = stub_runtime(missing);
        assert_eq!(
            query(&runtime, "c128.c64_mode.roms_fitted"),
            Some(json!(false))
        );
        run_frames(&mut runtime, 5);
        assert_eq!(query(&runtime, "c128.c64_mode.active"), Some(json!(true)));
        let screen = query(&runtime, "screen.text.lines").expect("screen");
        let lines: Vec<_> = screen
            .as_array()
            .expect("lines")
            .iter()
            .map(|line| line.as_str().expect("text").trim_end())
            .collect();
        assert_eq!(lines[3], "C64 MODE NEEDS THE C64'S OWN ROMS,");
        assert_eq!(lines[8], "RESET GOES BACK TO C128 MODE.");
        assert!(
            lines[..3]
                .iter()
                .chain(&lines[9..])
                .all(|line| line.is_empty()),
            "{lines:?}"
        );
    }
}

#[test]
fn a_c64_rom_of_the_wrong_size_is_named() {
    for (at, id) in [
        (4, "commodore-c64-basic-rom"),
        (5, "commodore-c64-kernal-rom"),
    ] {
        let mut images = stub_images();
        images[at].1.truncate(0x1000);
        let err = C128Runtime::from_firmware(C128Model::C128Pal, &firmware(&images))
            .err()
            .expect("refused")
            .to_string();
        assert!(err.contains(id) && err.contains("8192"), "{err}");
    }
}

#[test]
fn a_save_in_c64_mode_carries_the_mode_and_its_roms() {
    let mut runtime = stub_runtime(&stub_images());
    run_frames(&mut runtime, 3);
    let saved = runtime.snapshot().expect("save");
    // Into a machine with no C64 ROMs, still in C128 mode.
    let mut restored = C128Runtime::blank(C128Model::C128Pal);
    restored.restore(&saved).expect("restore");
    assert_eq!(query(&restored, "c128.c64_mode.active"), Some(json!(true)));
    assert!(restored.snapshot().expect("save") == saved);
    run_frames(&mut runtime, 3);
    run_frames(&mut restored, 3);
    assert!(restored.snapshot().expect("save") == runtime.snapshot().expect("save"));
}

/// A save made without the C64's ROMs must not take away the ones fitted here,
/// whichever mode it is in.
#[test]
fn a_save_without_c64_roms_leaves_the_fitted_ones() {
    let in_c64_mode = stub_images();
    let mut in_c128_mode = stub_images();
    in_c128_mode[0].1[0x1004] = 0x01; // MCR = $01: the 8502, in C128 mode
    for (images, active) in [(in_c64_mode, true), (in_c128_mode, false)] {
        let mut bare = stub_runtime(&images[..4]);
        run_frames(&mut bare, 2);
        let saved = bare.snapshot().expect("save");
        let mut runtime = stub_runtime(&images);
        runtime.restore(&saved).expect("restore");
        let flag = |runtime: &C128Runtime, path| query(runtime, path) == Some(json!(true));
        assert_eq!(flag(&runtime, "c128.c64_mode.active"), active);
        assert!(flag(&runtime, "c128.c64_mode.roms_fitted"));
        runtime.reset(ResetKind::Hard);
        run_frames(&mut runtime, 3);
        assert_eq!(flag(&runtime, "c128.c64_mode.active"), active);
        assert_eq!(runtime.machine().peek(0xFF00) == 0x5A, active);
    }
}

/// The save was made by Emu198x v0.82.0, which had no C64 mode.
#[test]
fn a_save_from_before_c64_mode_loads_in_c128_mode() {
    let saved = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../test-data/commodore/c128-v28/commodore-c128-pal.state"
    ))
    .expect("the released save");
    assert_eq!(saved[0], 28);
    let mut runtime = stub_runtime(&stub_images());
    run_frames(&mut runtime, 3);
    runtime.restore(&saved).expect("restore");
    assert_eq!(query(&runtime, "c128.c64_mode.active"), Some(json!(false)));
    assert_eq!(
        query(&runtime, "c128.c64_mode.roms_fitted"),
        Some(json!(true))
    );
    let counted = runtime.machine().ram(0x0400);
    run_frames(&mut runtime, 1);
    assert_ne!(runtime.machine().ram(0x0400), counted, "it runs on");
    assert_eq!(runtime.snapshot().expect("save")[0], 34);
}

/// The keys are held down through a reset, which is how the KERNAL can look at
/// two of them.
#[test]
fn a_reset_keeps_the_keys_that_are_down_and_the_c64_roms() {
    let mut runtime = stub_runtime(&stub_images());
    run_frames(&mut runtime, 2);
    runtime.machine_mut().keyboard_mut().set_key(7, 5, true);
    runtime.machine_mut().set_80_column_key(true);
    runtime.reset(ResetKind::Hard);
    assert_eq!(query(&runtime, "c128.c64_mode.active"), Some(json!(false)));
    assert_eq!(
        query(&runtime, "c128.c64_mode.roms_fitted"),
        Some(json!(true))
    );
    assert_eq!(
        runtime.machine().peek(0xD505),
        0x30,
        "the 40/80 key reads 0"
    );
    assert_eq!(
        runtime.machine_mut().keyboard_mut().scan(0x7F) & 0x20,
        0,
        "the Commodore key"
    );
}

/// A machine with the real ROMs, at power-on, with one drive on the bus.
fn real_session(model: C128Model, drive: DriveKind, disk: &[u8]) -> Session {
    let mut runtime = C128Runtime::from_firmware(model, &real_firmware()).expect("firmware");
    runtime.set_port_drive(9, None).expect("no second drive");
    runtime.set_port_drive(8, Some(drive)).expect("the drive");
    insert(&mut runtime, "drive-8", disk).expect("insert");
    let ticks = runtime.machine().timing().cycles_per_frame.into();
    HeadlessSession::new_with_query_provider(runtime, ticks, C64SessionQueryProvider)
}

/// The lines on the 40-column screen that have something on them.
fn screen(session: &Session) -> Vec<String> {
    session
        .query("screen.text.lines")
        .expect("screen")
        .value
        .as_array()
        .expect("lines")
        .iter()
        .map(|line| line.as_str().expect("text").trim().to_owned())
        // A `?` by itself is the cursor, which blinks.
        .filter(|line| !line.is_empty() && line != "?")
        .collect()
}

/// Run until the screen ends with `expected`.
fn wait_for(session: &mut Session, frames: u32, expected: &[&str]) {
    for _ in 0..frames {
        if screen(session).ends_with(&expected.iter().map(ToString::to_string).collect::<Vec<_>>())
        {
            return;
        }
        session.run_frames(1).expect("frame");
    }
    panic!(
        "no {expected:?} in {frames} frames:\n{}",
        screen(session).join("\n")
    );
}

fn command(session: &mut Session, line: &str) {
    type_string(session, line, 3, 2).expect("typing");
    press_key(session, "return", 3).expect("typing");
}

const C64_BANNER: [&str; 3] = [
    "**** COMMODORE 64 BASIC V2 ****",
    "64K RAM SYSTEM  38911 BASIC BYTES FREE",
    "READY.",
];

fn in_c64_mode(session: &Session) -> bool {
    session
        .query("c128.c64_mode.active")
        .expect("query")
        .value
        .as_bool()
        .expect("a flag")
}

fn go64(session: &mut Session) {
    wait_for(session, 400, &["READY."]);
    assert!(screen(session)[0].contains("BASIC V7.0"));
    command(session, "GO64");
    wait_for(session, 60, &["ARE YOU SURE?"]);
    command(session, "Y");
    wait_for(session, 400, &C64_BANNER);
    assert!(in_c64_mode(session));
}

/// A BASIC V2 program that prints its own name, then adds up the lengths of 40
/// lines of DATA, so that it takes several disk blocks.
fn program(name: &str) -> D64Program {
    let mut data = vec![0x01, 0x08];
    let mut line = |number: u8, text: &[u8]| {
        // BASIC works the link out again when it loads.
        data.extend([0x01, 0x01, number, 0]);
        data.extend(text);
        data.push(0);
    };
    // PRINT "THIS IS name"
    line(1, &[b"\x99\"THIS IS ", name.as_bytes(), b"\""].concat());
    // FOR I=1 TO 40:READ A$:N=N+LEN(A$):NEXT:PRINT N
    line(2, b"\x81I\xB21\xA440:\x87A$:N\xB2N\xAA\xC3(A$):\x82:\x99N");
    for index in 0..40 {
        let mut text = vec![0x83];
        text.extend([b'A' + index % 26; 50]);
        line(100 + index, &text);
    }
    data.extend([0, 0]);
    D64Program {
        name: name.to_owned(),
        blocks: 0,
        data,
    }
}

fn disk() -> Vec<u8> {
    master("C64 GAMES", "64", &[program("ALPHA")]).expect("a D64")
}

#[test]
#[ignore = "FIXTURE: requires the C128, C64 and drive ROMs"]
fn go64_and_the_commodore_key_reach_the_c64_and_a_reset_comes_back() {
    for model in C128Model::ALL {
        let mut session = real_session(model, DriveKind::C1541, &disk());
        go64(&mut session);
        command(
            &mut session,
            "PRINT PEEK(65533)*256+PEEK(65532);FRE(0)+65536",
        );
        wait_for(&mut session, 60, &["64738  38909", "READY."]);

        session.machine_mut().reset(ResetKind::Hard);
        assert!(!in_c64_mode(&session));
        wait_for(&mut session, 400, &["READY."]);
        assert!(screen(&session)[0].contains("BASIC V7.0"), "{model:?}");

        // Held at a reset, then from power-on.
        let held = |pressed| InputEvent::Key {
            name: "commodore".into(),
            pressed,
        };
        session.queue_input(held(true));
        session.run_frames(2).expect("frames");
        session.machine_mut().reset(ResetKind::Hard);
        wait_for(&mut session, 200, &C64_BANNER);
        session.queue_input(held(false));
        command(&mut session, "PRINT 6*7");
        wait_for(&mut session, 60, &["42", "READY."]);

        let mut session = real_session(model, DriveKind::C1541, &disk());
        session.queue_input(held(true));
        wait_for(&mut session, 200, &C64_BANNER);
        assert!(in_c64_mode(&session), "{model:?}");
    }
}

/// `SAVE` as well as `LOAD`, so the bus runs both ways.
#[test]
#[ignore = "FIXTURE: requires the C128, C64 and drive ROMs"]
fn c64_mode_loads_runs_and_saves_a_program_on_a_1541_and_a_1571() {
    for model in C128Model::ALL {
        for drive in [DriveKind::C1541, DriveKind::C1571] {
            let mut session = real_session(model, drive, &disk());
            go64(&mut session);
            command(&mut session, "LOAD\"ALPHA\",8");
            session.run_frames(150).expect("into the load");

            // A save part-way through finishes the load after a restore.
            let saved = session.machine().snapshot().expect("save");
            let mut session = real_session(model, DriveKind::C1581, &[0; 819_200]);
            session.machine_mut().restore(&saved).expect("restore");

            wait_for(
                &mut session,
                800,
                &["SEARCHING FOR ALPHA", "LOADING", "READY."],
            );
            command(&mut session, "RUN");
            wait_for(&mut session, 200, &["THIS IS ALPHA", "2000", "READY."]);
            command(&mut session, "SAVE\"COPY\",8");
            wait_for(&mut session, 1200, &["SAVING COPY", "READY."]);
            command(&mut session, "NEW");
            command(&mut session, "LOAD\"COPY\",8");
            wait_for(&mut session, 800, &["LOADING", "READY."]);
            command(&mut session, "RUN");
            wait_for(&mut session, 200, &["THIS IS ALPHA", "2000", "READY."]);
        }
    }
}

/// The registers C64 software can still reach, and the ones it cannot.
#[test]
#[ignore = "FIXTURE: requires the C128, C64 and drive ROMs"]
fn c64_mode_hides_the_mmu_and_keeps_the_vic_and_vdc_registers() {
    let mut session = real_session(C128Model::C128Pal, DriveKind::C1541, &disk());
    go64(&mut session);
    // Writing CR and MCR changes nothing: this line would otherwise be the
    // machine's last.
    command(
        &mut session,
        "POKE54528,63:POKE54533,177:PRINT\"STILL HERE\"",
    );
    wait_for(&mut session, 60, &["STILL HERE", "READY."]);
    assert!(in_c64_mode(&session));
    // $D02F keeps K0-K2 and $D030 its clock and test bits.
    command(&mut session, "POKE53295,2:PRINTPEEK(53295);PEEK(53296)");
    wait_for(&mut session, 60, &["250  252", "READY."]);
    // The 80-column chip's status: ready.
    command(&mut session, "PRINTPEEK(54784)AND128");
    wait_for(&mut session, 60, &["128", "READY."]);
}

#[test]
#[ignore = "FIXTURE: requires the C128, C64 and drive ROMs"]
fn a_prg_loads_as_on_a_c64() {
    let mut session = real_session(C128Model::C128Ntsc, DriveKind::C1541, &disk());
    go64(&mut session);
    let at = session
        .machine_mut()
        .load_prg_bytes(&program("DIRECT").data)
        .expect("a PRG");
    assert_eq!(at, 0x0801);
    command(&mut session, "RUN");
    wait_for(&mut session, 200, &["THIS IS DIRECT", "2000", "READY."]);
}
