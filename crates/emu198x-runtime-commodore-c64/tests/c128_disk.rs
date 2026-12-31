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

use std::path::{Path, PathBuf};

use common::{local_rom_dir, make_d64, write_d64_sector};
use emu198x_runtime_commodore_c64::{
    C64RuntimeKind, C64SessionQueryProvider, C64Variant, C128Model, C128Runtime, DriveKind,
    type_string,
};
use emu198x_shell::{
    FamilyRuntime, FirmwareImage, FirmwareSet, HeadlessSession, HostIo, MachineCore, MachineError,
    MachineTime, MediaImage, MediaKind, MediaSet, NullAudioSink, NullFrameSink, NullTraceSink,
    ResetKind, SessionQueryProvider,
};
use format198x_commodore_c64_d64::{D64Program, master};
use serde_json::json;

type Session = HeadlessSession<C128Runtime, C64SessionQueryProvider>;

fn firmware(images: &[(&'static str, Vec<u8>)]) -> FirmwareSet<'static> {
    let mut firmware = FirmwareSet::new();
    for (id, bytes) in images {
        firmware.push(FirmwareImage::new(
            *id,
            Box::leak(bytes.clone().into_boxed_slice()),
        ));
    }
    firmware
}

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

fn insert(runtime: &mut C128Runtime, slot: &'static str, disk: &[u8]) -> Result<(), MachineError> {
    let mut media = MediaSet::new();
    media.push(MediaImage::new(slot, MediaKind::Disk, disk).writable(true));
    runtime.load_media(&media)
}

fn run_frames(runtime: &mut C128Runtime, frames: u32) {
    for _ in 0..frames {
        runtime
            .run_frame(&mut HostIo {
                input_events: &[],
                frame_sink: &mut NullFrameSink,
                audio_sink: &mut NullAudioSink,
                trace_sink: &mut NullTraceSink,
            })
            .expect("frame");
    }
}

fn query(runtime: &C128Runtime, path: &str) -> Option<serde_json::Value> {
    C64SessionQueryProvider
        .query(runtime, path)
        .expect("query")
        .map(|result| result.value)
}

#[test]
fn the_dos_roms_fit_a_1541_and_a_1581_in_the_c64s_slots() {
    let mut runtime = stub_runtime();
    let slots: Vec<_> = runtime
        .profile()
        .media_slots
        .iter()
        .map(|slot| slot.id.to_string())
        .collect();
    assert_eq!(slots, ["drive-8", "drive-9"]);
    assert_eq!(runtime.port_drive_kind(8), Some(DriveKind::C1541));
    assert_eq!(runtime.port_drive_kind(9), Some(DriveKind::C1581));
    assert!(runtime.drive_kind_available(DriveKind::C1571));
    runtime
        .set_port_drive(8, Some(DriveKind::C1571))
        .expect("a 1571 on device 8");
    assert_eq!(runtime.port_drive_kind(8), Some(DriveKind::C1571));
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
        runtime.eject_media("cartridge-1"),
        Err(MachineError::UnknownMediaSlot { .. })
    ));
    let mut no_drives = C128Runtime::blank(C128Model::C128Pal);
    assert!(matches!(
        insert(&mut no_drives, "drive-8", &make_d64()),
        Err(MachineError::MissingFirmware { .. })
    ));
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
    assert_eq!(restored.port_drive_kind(8), Some(DriveKind::C1541));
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
    assert_eq!(runtime.port_drive_kind(8), Some(DriveKind::C1541));
    assert_eq!(runtime.flush_drive_image(8), Some(disk));
    // They start again from the moment the save was made.
    let frame = 312 * 63;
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

/// The C128's ROMs and every drive's.
fn real_firmware() -> FirmwareSet<'static> {
    let c128 = std::env::var("EMU198X_C128_ROM_DIR").map_or_else(
        |_| {
            PathBuf::from(std::env::var("HOME").expect("HOME")).join(".emu198x/roms/commodore-c128")
        },
        PathBuf::from,
    );
    let read = |path: PathBuf| {
        std::fs::read(&path).unwrap_or_else(|err| panic!("{}: {err}", path.display()))
    };
    let mut images = vec![
        (
            "commodore-c128-kernal-rom",
            read(c128.join("kernal-318020-05.bin")),
        ),
        (
            "commodore-c128-basic-lo-rom",
            read(c128.join("basiclo-318018-04.bin")),
        ),
        (
            "commodore-c128-basic-hi-rom",
            read(c128.join("basichi-318019-04.bin")),
        ),
        (
            "commodore-c128-character-rom",
            read(c128.join("chargen-390059-01.bin")),
        ),
    ];
    for (id, file) in [
        ("commodore-1541-dos-rom", "1541.rom"),
        ("commodore-1571-dos-rom", "1571.rom"),
        ("commodore-1581-dos-rom", "1581.rom"),
    ] {
        images.push((id, read(local_rom_dir().join(file))));
    }
    firmware(&images)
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

/// The drives fall behind while the C128 leaves the serial bus alone, then
/// catch up. Nothing may come out differently from running them side by side.
#[test]
#[ignore = "FIXTURE: requires the C128 ROMs plus the 1541, 1571 and 1581 DOS ROMs"]
fn a_load_goes_the_same_way_when_the_drive_never_falls_behind() {
    let case = Case {
        model: C128Model::C128Pal,
        drive: DriveKind::C1541,
        eighty_column: false,
    };
    let mut session = case.session(&disk());
    case.wait_for(&mut session, 400, &["READY."]);
    case.command(&mut session, "DLOAD\"ALPHA\"");
    session.run_frames(150).expect("into the load");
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
