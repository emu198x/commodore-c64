//! The C128's disk drives.
//!
//! The drives are the C64's, on the same serial bus, so these cover what is
//! the C128's own: its CIA 2 on the bus, its media slots, its saves, and its
//! KERNAL and BASIC 7.0 talking to a drive.
//!
//! The real-ROM tests are gated `#[ignore]`. They read the C128's ROMs from
//! EMU198X_C128_ROM_DIR or `~/.emu198x/roms/commodore-c128`, and the drives'
//! from EMU198X_C64_ROM_DIR or `~/.emu198x/roms/commodore-c64`.

mod common;

use std::path::Path;

use common::c128::{firmware, insert, query, real_firmware, run_frames};
use common::{make_d64, write_d64_sector};
use emu198x_runtime_commodore_c64::{
    C64RuntimeKind, C64SessionQueryProvider, C64Variant, C128Model, C128Runtime, DriveKind,
    type_string,
};
use emu198x_shell::{
    FamilyRuntime, HeadlessSession, HostIo, MachineCore, MachineError, MachineTime, MediaImage,
    MediaKind, MediaSet, NullAudioSink, NullFrameSink, NullTraceSink, ResetKind,
    SessionQueryProvider,
};
use format198x_commodore_c64_d64::{D64Program, master};
use serde_json::json;

type Session = HeadlessSession<C128Runtime, C64SessionQueryProvider>;

/// Made-up ROMs: a Z80 BIOS that hands the bus to the 8502, a KERNAL that
/// spins, and drives full of NOPs.
fn stub_images() -> Vec<(&'static str, Vec<u8>)> {
    let mut kernal = vec![0xEA; 0x4000];
    kernal[0x1000..0x1009].copy_from_slice(&[1, 5, 0xD5, 0x3E, 1, 0xED, 0x79, 0x18, 0xFE]);
    kernal[0x2000..0x2003].copy_from_slice(&[0x4C, 0x00, 0xE0]);
    kernal[0x3FFC..0x3FFE].copy_from_slice(&[0x00, 0xE0]);
    vec![
        ("commodore-c128-kernal-rom", kernal),
        ("commodore-c128-basic-lo-rom", vec![0; 0x4000]),
        ("commodore-c128-basic-hi-rom", vec![0; 0x4000]),
        ("commodore-c128-character-rom", vec![0; 0x2000]),
        ("commodore-1541-dos-rom", vec![0xEA; 0x4000]),
        ("commodore-1571-dos-rom", vec![0xEA; 0x8000]),
        ("commodore-1581-dos-rom", vec![0xEA; 0x8000]),
    ]
}

fn stub_runtime() -> C128Runtime {
    C128Runtime::from_firmware(C128Model::C128Pal, &firmware(&stub_images())).expect("made-up ROMs")
}

#[test]
fn the_dos_roms_fit_a_1571_and_a_1581_in_the_c64s_slots() {
    let mut runtime = stub_runtime();
    let slots: Vec<_> = runtime
        .profile()
        .media_slots
        .iter()
        .map(|slot| slot.id.to_string())
        .collect();
    assert_eq!(
        slots,
        [
            "tape-1",
            "drive-8",
            "drive-9",
            "cartridge-1",
            "internal-rom"
        ]
    );
    assert_eq!(runtime.port_drive_kind(8), Some(DriveKind::C1571));
    assert_eq!(runtime.port_drive_kind(9), Some(DriveKind::C1581));
    assert!(runtime.drive_kind_available(DriveKind::C1541));
    runtime
        .set_port_drive(8, Some(DriveKind::C1541))
        .expect("a 1541 on device 8");
    assert_eq!(runtime.port_drive_kind(8), Some(DriveKind::C1541));
}

#[test]
fn device_8_is_a_1541_without_the_1571s_rom() {
    let mut images = stub_images();
    images.retain(|(id, _)| *id != "commodore-1571-dos-rom");
    let runtime =
        C128Runtime::from_firmware(C128Model::C128Pal, &firmware(&images)).expect("made-up ROMs");
    assert_eq!(runtime.port_drive_kind(8), Some(DriveKind::C1541));
    assert!(!runtime.drive_kind_available(DriveKind::C1571));
}

#[test]
fn disks_go_in_and_out_and_other_media_are_refused() {
    let mut runtime = stub_runtime();
    let disk = make_d64();
    insert(&mut runtime, "drive-8", &disk).expect("insert");
    assert_eq!(
        query(&runtime, "drive8.disk.inserted"),
        Some(json!(true)),
        "the drive's queries answer on a C128"
    );
    assert_eq!(runtime.flush_drive_image(8), Some(disk));
    runtime.eject_media("drive-8").expect("eject");
    assert_eq!(runtime.port_disk_inserted(8), Some(false));

    let mut tape = MediaSet::new();
    tape.push(MediaImage::new("drive-8", MediaKind::Tape, &[0; 4]));
    assert!(matches!(
        runtime.load_media(&tape),
        Err(MachineError::UnsupportedMediaKind { .. })
    ));
    assert!(matches!(
        runtime.eject_media("drive-12"),
        Err(MachineError::UnknownMediaSlot { .. })
    ));
    let mut no_drives = C128Runtime::blank(C128Model::C128Pal);
    assert!(matches!(
        insert(&mut no_drives, "drive-8", &make_d64()),
        Err(MachineError::MissingFirmware { .. })
    ));
}

/// Scripts read the same facts about the drive whichever of the two is fitted.
#[test]
fn a_1571_answers_every_query_a_1541_does() {
    let mut runtime = stub_runtime();
    insert(&mut runtime, "drive-8", &make_d64()).expect("insert");
    let paths: Vec<String> = C64SessionQueryProvider
        .query_paths(&runtime, Some("drive8."))
        .into_iter()
        .filter(|path| !path.contains('<'))
        .chain(["drive8.mem.0000".to_owned()])
        .collect();
    assert!(paths.len() > 40, "{paths:?}");
    for path in &paths {
        let answer = query(&runtime, path);
        assert!(answer.is_some_and(|value| !value.is_null()), "{path}");
    }
    assert_eq!(query(&runtime, "drive8.attached"), Some(json!(true)));
}

#[test]
fn a_reset_restarts_the_drives_and_leaves_their_disks_in() {
    let mut runtime = stub_runtime();
    let disk = make_d64();
    insert(&mut runtime, "drive-8", &disk).expect("insert");
    run_frames(&mut runtime, 3);
    runtime.reset(ResetKind::Hard);
    assert_eq!(query(&runtime, "drive8.cpu.cycles"), Some(json!(0)));
    assert_eq!(runtime.flush_drive_image(8), Some(disk));
}

#[test]
fn a_save_carries_the_drives_and_their_disks() {
    let mut runtime = stub_runtime();
    let disk = make_d64();
    insert(&mut runtime, "drive-8", &disk).expect("insert");
    run_frames(&mut runtime, 3);
    let saved = runtime.snapshot().expect("save");
    // Into a machine with no drives of its own.
    let mut restored = C128Runtime::blank(C128Model::C128Pal);
    restored.restore(&saved).expect("restore");
    assert_eq!(restored.port_drive_kind(8), Some(DriveKind::C1571));
    assert_eq!(restored.port_drive_kind(9), Some(DriveKind::C1581));
    assert_eq!(restored.flush_drive_image(8), Some(disk));
    run_frames(&mut runtime, 3);
    run_frames(&mut restored, 3);
    assert!(restored.snapshot().expect("save") == runtime.snapshot().expect("save"));
}

/// The C128 had no drives until save version 28. The file is a save the last
/// release before the board split made.
#[test]
fn a_save_from_before_the_c128_had_drives_keeps_the_ones_plugged_in() {
    let saved = std::fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../test-data/commodore/board-split-v25/commodore-c128-pal.state"),
    )
    .expect("version 25 save");
    let mut runtime = stub_runtime();
    let disk = make_d64();
    insert(&mut runtime, "drive-8", &disk).expect("insert");
    run_frames(&mut runtime, 20);
    runtime.restore(&saved).expect("restore");
    assert!(runtime.time() > MachineTime::default(), "the save's time");
    assert_eq!(runtime.port_drive_kind(8), Some(DriveKind::C1571));
    assert_eq!(runtime.flush_drive_image(8), Some(disk));
    // They start again from the moment the save was made. A 1571's time is
    // counted in 2 MHz clocks.
    let frame = 2 * 312 * 63;
    run_frames(&mut runtime, 2);
    let ran = query(&runtime, "drive8.cpu.cycles").and_then(|cycles| cycles.as_u64());
    assert!(
        ran.is_some_and(|ran| (frame..3 * frame).contains(&ran)),
        "{ran:?} cycles"
    );
}

#[test]
fn a_host_reaches_either_machines_drives_through_the_family_runtime() {
    let c128 = stub_images();
    let mut c64 = vec![
        ("commodore-c64-kernal-rom", vec![0; 0x2000]),
        ("commodore-c64-basic-rom", vec![0; 0x2000]),
        ("commodore-c64-character-rom", vec![0; 0x1000]),
    ];
    // The drives' DOS ROMs come after the C128's four.
    c64.extend_from_slice(&c128[4..]);
    for (variant, stub) in [("c128-ntsc", c128), ("pal", c64)] {
        let variant = C64Variant::from_variant_id(variant).expect("a variant");
        let mut runtime =
            C64RuntimeKind::from_firmware(variant, &firmware(&stub)).expect("made-up ROMs");
        assert!(runtime.drive_kind_available(DriveKind::C1571));
        runtime
            .set_port_drive(10, Some(DriveKind::C1571))
            .expect("a 1571 on device 10");
        assert_eq!(runtime.port_drive_kind(10), Some(DriveKind::C1571));
        assert_eq!(runtime.flush_drive_image(8), None);
        let disk = make_d64();
        let mut media = MediaSet::new();
        media.push(MediaImage::new("drive-8", MediaKind::Disk, &disk).writable(true));
        runtime.load_media(&media).expect("insert");
        assert_eq!(runtime.flush_drive_image(8), Some(disk));
    }
}

/// A BASIC 7.0 program that prints its own name, then adds up the lengths of
/// `lines` lines of DATA. With enough of them it takes several disk blocks.
fn program(name: &str, lines: u8) -> D64Program {
    const DATA: u8 = 0x83;
    let mut data = vec![0x01, 0x1C];
    let mut line = |number: u8, text: &[u8]| {
        // BASIC works the link out again when it loads. It only has to be
        // there.
        data.extend([0x01, 0x01, number, 0]);
        data.extend(text);
        data.push(0);
    };
    // PRINT "THIS IS name"
    line(1, &[b"\x99\"THIS IS ", name.as_bytes(), b"\""].concat());
    // FOR I=1 TO lines:READ A$:N=N+LEN(A$):NEXT:PRINT N
    let count = lines.to_string();
    line(
        2,
        &[
            b"\x81I\xB21\xA4".as_slice(),
            count.as_bytes(),
            b":\x87A$:N\xB2N\xAA\xC3(A$):\x82:\x99N",
        ]
        .concat(),
    );
    for index in 0..lines {
        let mut text = vec![DATA];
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

const LINES: u8 = 40;
/// What a program from [`program`] prints last.
const TOTAL: &str = "2000";

fn disk() -> Vec<u8> {
    master(
        "C128 GAMES",
        "8X",
        &[program("ALPHA", LINES), program("BETA", 1)],
    )
    .expect("a D64")
}

/// A disk of the kind `drive` takes, holding [`program`] `ALPHA` with `lines`
/// lines.
fn disk_for(drive: DriveKind, lines: u8) -> Vec<u8> {
    let file = program("ALPHA", lines);
    if drive != DriveKind::C1581 {
        return master("C128 GAMES", "8X", &[file]).expect("a D64");
    }
    // Commodore 1581 User's Guide (1987), appendix C. Track 40 holds the header
    // on sector 0 and the directory from sector 3. The file fills track 1, and
    // then the next ones.
    const SECTOR: usize = 256;
    let at = |track: usize, sector: usize| ((track - 1) * 40 + sector) * SECTOR;
    let mut disk = vec![0; 819_200];
    let header = at(40, 0);
    disk[header..header + 3].copy_from_slice(&[40, 3, b'D']);
    disk[header + 4..header + 0x1D].fill(0xA0);
    disk[header + 4..header + 14].copy_from_slice(b"C128 GAMES");
    disk[header + 0x16..header + 0x18].copy_from_slice(b"8X");
    disk[header + 0x19..header + 0x1B].copy_from_slice(b"3D");
    for (sector, link) in [(1, [40, 2]), (2, [0, 255])] {
        let map = at(40, sector);
        disk[map..map + 2].copy_from_slice(&link);
        disk[map + 2..map + 7].copy_from_slice(&[b'D', !b'D', b'8', b'X', 0xC0]);
    }
    let blocks: Vec<_> = file.data.chunks(SECTOR - 2).collect();
    let entry = at(40, 3);
    disk[entry + 1] = 255;
    disk[entry + 2..entry + 5].copy_from_slice(&[0x82, 1, 0]);
    disk[entry + 5..entry + 21].fill(0xA0);
    disk[entry + 5..entry + 10].copy_from_slice(b"ALPHA");
    disk[entry + 30] = u8::try_from(blocks.len()).expect("a short file");
    for (index, block) in blocks.iter().enumerate() {
        let start = at(1, index);
        let next = index + 1;
        let link = if next == blocks.len() {
            [0, block.len() + 1]
        } else {
            [1 + next / 40, next % 40]
        };
        disk[start..start + 2].copy_from_slice(&link.map(|byte| byte as u8));
        disk[start + 2..start + 2 + block.len()].copy_from_slice(block);
    }
    disk
}

/// The example boot sector from the Commodore 128 Programmer's Reference Guide
/// (Bantam, 1986), pages 446-447: it names itself, loads nothing, and gives
/// BASIC a statement to run.
fn disk_with_a_boot_sector() -> Vec<u8> {
    let mut boot = b"CBM\0\0\0\0EMU198X\0\0".to_vec();
    // The sector is read to $0B00. LDX and LDY point at the byte before the
    // statement that follows the code, for the JMP into BASIC to run it.
    let before = u8::try_from(boot.len() + 6).expect("one page");
    boot.extend([0xA2, before, 0xA0, 0x0B, 0x4C, 0xA5, 0xAF]);
    boot.extend(b"RUN\"BETA\"\0");
    boot.resize(256, 0);
    let mut disk = disk();
    write_d64_sector(
        &mut disk,
        1,
        0,
        boot.as_slice().try_into().expect("256 bytes"),
    );
    disk
}

/// One combination the C128 has to load on.
#[derive(Clone, Copy, Debug)]
struct Case {
    model: C128Model,
    drive: DriveKind,
    eighty_column: bool,
}

impl Case {
    fn all() -> impl Iterator<Item = Self> {
        C128Model::ALL.into_iter().flat_map(|model| {
            [DriveKind::C1541, DriveKind::C1571]
                .into_iter()
                .flat_map(move |drive| {
                    [false, true].map(|eighty_column| Self {
                        model,
                        drive,
                        eighty_column,
                    })
                })
        })
    }

    /// The machine at power-on, with only this drive on the bus.
    fn session(self, disk: &[u8]) -> Session {
        let mut runtime =
            C128Runtime::from_firmware(self.model, &real_firmware()).expect("firmware");
        runtime.set_port_drive(9, None).expect("no second drive");
        runtime
            .set_port_drive(8, Some(self.drive))
            .expect("the drive");
        insert(&mut runtime, "drive-8", disk).expect("insert");
        runtime.machine_mut().set_80_column_key(self.eighty_column);
        runtime.set_alternate_screen(self.eighty_column);
        let ticks = runtime.machine().timing().cycles_per_frame.into();
        HeadlessSession::new_with_query_provider(runtime, ticks, C64SessionQueryProvider)
    }

    fn screen(self, session: &Session) -> Vec<String> {
        let path = if self.eighty_column {
            "c128.vdc.text.lines"
        } else {
            "screen.text.lines"
        };
        session
            .query(path)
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

    /// Run until the screen's last lines are `expected`.
    fn wait_for(self, session: &mut Session, frames: u32, expected: &[&str]) {
        for _ in 0..frames {
            if self
                .screen(session)
                .iter()
                .rev()
                .zip(expected.iter().rev())
                .filter(|(line, want)| line == want)
                .count()
                == expected.len()
            {
                return;
            }
            session.run_frames(1).expect("frame");
        }
        panic!(
            "{self:?}: no {expected:?} in {frames} frames:\n{}",
            self.screen(session).join("\n")
        );
    }

    fn command(self, session: &mut Session, line: &str) {
        type_string(session, line, 3, 2).expect("typing");
        type_string(session, "\n", 3, 2).expect("typing");
    }
}

#[test]
#[ignore = "FIXTURE: requires the C128 ROMs plus the 1541, 1571 and 1581 DOS ROMs"]
fn directory_dload_and_run_work_from_a_real_disk() {
    for case in Case::all() {
        let mut session = case.session(&disk());
        case.wait_for(&mut session, 400, &["READY."]);
        case.command(&mut session, "DIRECTORY");
        case.wait_for(&mut session, 400, &["653 BLOCKS FREE.", "READY."]);
        for file in ["\"ALPHA\"", "\"BETA\""] {
            let screen = case.screen(&session);
            assert!(
                screen.iter().any(|line| line.contains(file)),
                "{case:?}: {file}:\n{}",
                screen.join("\n")
            );
        }
        case.command(&mut session, "DLOAD\"ALPHA\"");
        case.wait_for(&mut session, 800, &["LOADING", "READY."]);
        case.command(&mut session, "RUN");
        case.wait_for(&mut session, 200, &["THIS IS ALPHA", TOTAL, "READY."]);
    }
}

#[test]
#[ignore = "FIXTURE: requires the C128 ROMs plus the 1541, 1571 and 1581 DOS ROMs"]
fn a_disk_with_a_boot_sector_starts_by_itself() {
    for case in Case::all() {
        let mut session = case.session(&disk_with_a_boot_sector());
        case.wait_for(
            &mut session,
            900,
            &["BOOTING EMU198X...", "THIS IS BETA", "50", "READY."],
        );
    }
}

/// The 1571 and 1581 send whole bytes over the fast serial lines, and the 1541
/// takes its time over each bit.
#[test]
#[ignore = "FIXTURE: requires the C128 ROMs plus the 1541, 1571 and 1581 DOS ROMs"]
fn a_1571_and_a_1581_load_several_times_as_fast_as_a_1541() {
    const LONG: u8 = 150;
    for model in C128Model::ALL {
        let frames = [DriveKind::C1541, DriveKind::C1571, DriveKind::C1581].map(|drive| {
            let case = Case {
                model,
                drive,
                eighty_column: false,
            };
            let mut session = case.session(&disk_for(drive, LONG));
            case.wait_for(&mut session, 400, &["READY."]);
            case.command(&mut session, "DLOAD\"ALPHA\"");
            let mut frames = 0;
            while !case
                .screen(&session)
                .ends_with(&["LOADING".into(), "READY.".into()])
            {
                assert!(frames < 2_500, "{case:?}: still loading");
                session.run_frames(1).expect("frame");
                frames += 1;
            }
            case.command(&mut session, "RUN");
            case.wait_for(&mut session, 400, &["THIS IS ALPHA", "7500", "READY."]);
            frames
        });
        println!("{model:?}: {frames:?} frames for a 1541, 1571 and 1581");
        assert!(frames[1] * 4 < frames[0], "1571: {frames:?}");
        assert!(frames[2] * 4 < frames[0], "1581: {frames:?}");
    }
}

/// A 1571 at 2 MHz formats both sides, so a single-sided image has to grow.
#[test]
#[ignore = "FIXTURE: requires the C128 ROMs plus the 1541, 1571 and 1581 DOS ROMs"]
fn a_1571_formats_both_sides_of_a_disk_from_a_d64() {
    let case = Case {
        model: C128Model::C128Pal,
        drive: DriveKind::C1571,
        eighty_column: false,
    };
    let mut session = case.session(&disk());
    let d64 = disk();
    let mut media = MediaSet::new();
    media.push(MediaImage::new("drive-8", MediaKind::Disk, &d64).writable(true));
    session.machine_mut().load_media(&media).expect("insert");
    case.wait_for(&mut session, 400, &["READY."]);
    case.command(
        &mut session,
        "OPEN1,8,15,\"N0:BOTH SIDES,2S\":CLOSE1:PRINT\"DONE\"",
    );
    case.wait_for(&mut session, 3_000, &["DONE", "READY."]);
    case.command(&mut session, "10 PRINT\"KEPT\"");
    case.command(&mut session, "DSAVE\"NEW\"");
    case.wait_for(&mut session, 600, &["SAVING 0:NEW", "READY."]);
    case.command(&mut session, "PRINT DS$");
    case.wait_for(&mut session, 200, &["00, OK,00,00", "READY."]);
    session.run_frames(100).expect("the drive settles");
    let image = session.machine().flush_drive_image(8).expect("an image");
    assert_eq!(image.len(), 349_696, "a D71");

    let mut session = case.session(&image);
    case.wait_for(&mut session, 400, &["READY."]);
    case.command(&mut session, "DIRECTORY");
    case.wait_for(&mut session, 400, &["1327 BLOCKS FREE.", "READY."]);
    case.command(&mut session, "DLOAD\"NEW\"");
    case.wait_for(&mut session, 400, &["LOADING", "READY."]);
    case.command(&mut session, "RUN");
    case.wait_for(&mut session, 200, &["KEPT", "READY."]);
}

#[test]
#[ignore = "FIXTURE: requires the C128 ROMs plus the 1541, 1571 and 1581 DOS ROMs"]
fn a_1581_formats_a_blank_disk() {
    let case = Case {
        model: C128Model::C128Pal,
        drive: DriveKind::C1581,
        eighty_column: false,
    };
    let blank = vec![0; 819_200];
    let mut session = case.session(&blank);
    let mut media = MediaSet::new();
    media.push(MediaImage::new("drive-8", MediaKind::Disk, &blank).writable(true));
    session.machine_mut().load_media(&media).expect("insert");
    // It looks for a boot sector first, and tries hard.
    case.wait_for(&mut session, 1_500, &["READY."]);
    case.command(
        &mut session,
        "OPEN1,8,15,\"N0:BLANK,2S\":CLOSE1:PRINT\"DONE\"",
    );
    case.wait_for(&mut session, 3_000, &["DONE", "READY."]);
    case.command(&mut session, "DIRECTORY");
    case.wait_for(&mut session, 400, &["3160 BLOCKS FREE.", "READY."]);
}

/// The drives fall behind while the C128 leaves the serial bus alone, then
/// catch up. Nothing may come out differently from running them side by side.
#[test]
#[ignore = "FIXTURE: requires the C128 ROMs plus the 1541, 1571 and 1581 DOS ROMs"]
fn a_load_goes_the_same_way_when_the_drive_never_falls_behind() {
    for drive in [DriveKind::C1541, DriveKind::C1571, DriveKind::C1581] {
        loads_the_same_side_by_side(Case {
            model: C128Model::C128Pal,
            drive,
            eighty_column: false,
        });
    }
}

fn loads_the_same_side_by_side(case: Case) {
    let mut session = case.session(&disk_for(case.drive, 150));
    case.wait_for(&mut session, 400, &["READY."]);
    case.command(&mut session, "DLOAD\"ALPHA\"");
    case.wait_for(&mut session, 400, &["LOADING"]);
    let saved = session.machine().snapshot().expect("save");
    let mut stepped = C128Runtime::from_firmware(case.model, &real_firmware()).expect("firmware");
    stepped.restore(&saved).expect("restore");

    session.run_frames(5).expect("frames");
    while stepped.time() < session.machine().time() {
        let next = MachineTime::new(stepped.time().get() + 1);
        stepped
            .run_until(
                next,
                &mut HostIo {
                    input_events: &[],
                    frame_sink: &mut NullFrameSink,
                    audio_sink: &mut NullAudioSink,
                    trace_sink: &mut NullTraceSink,
                },
            )
            .expect("one cycle");
    }
    assert!(
        stepped.snapshot().expect("save") == session.machine().snapshot().expect("save"),
        "the two went different ways"
    );
}

/// A save made part-way through a load finishes it after a restore.
#[test]
#[ignore = "FIXTURE: requires the C128 ROMs plus the 1541, 1571 and 1581 DOS ROMs"]
fn a_load_carries_on_from_a_save_and_a_reset_leaves_the_disk_in() {
    for drive in [DriveKind::C1541, DriveKind::C1571] {
        let case = Case {
            model: C128Model::C128Ntsc,
            drive,
            eighty_column: false,
        };
        let mut session = case.session(&disk());
        case.wait_for(&mut session, 400, &["READY."]);
        case.command(&mut session, "DLOAD\"ALPHA\"");
        case.wait_for(&mut session, 400, &["LOADING"]);
        let saved = session.machine().snapshot().expect("save");

        // Another disk, and no drive in common with the save.
        let mut session = Case {
            drive: DriveKind::C1581,
            ..case
        }
        .session(&[0; 819_200]);
        session.machine_mut().restore(&saved).expect("restore");
        case.wait_for(&mut session, 800, &["LOADING", "READY."]);
        case.command(&mut session, "RUN");
        case.wait_for(&mut session, 200, &["THIS IS ALPHA", TOTAL, "READY."]);

        session.machine_mut().reset(ResetKind::Hard);
        case.wait_for(&mut session, 400, &["READY."]);
        case.command(&mut session, "DLOAD\"BETA\"");
        case.wait_for(&mut session, 800, &["LOADING", "READY."]);
        case.command(&mut session, "RUN");
        case.wait_for(&mut session, 200, &["THIS IS BETA", "50", "READY."]);
    }
}
