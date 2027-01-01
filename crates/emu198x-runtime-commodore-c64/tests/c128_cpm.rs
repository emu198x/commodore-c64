//! CP/M 3 on the C128, from Commodore's own system disks.
//!
//! Every test is gated `#[ignore]`: they need the ROMs `c128_disk.rs` does, and
//! the disks in EMU198X_C128_CPM_DIR or `~/.emu198x/media/commodore-128`, which
//! we can't distribute.

mod common;

use std::path::PathBuf;

use common::c128::{insert, real_firmware};
use emu198x_runtime_commodore_c64::{
    C64SessionQueryProvider, C128Model, C128Runtime, DriveKind, type_string,
};
use emu198x_shell::{FamilyRuntime, HeadlessSession, MachineCore};

type Session = HeadlessSession<C128Runtime, C64SessionQueryProvider>;

/// Commodore's first release, on both sides of a disk.
const AUGUST_1985: &str = "cpm-1985-08-01.d71";
/// Its last, side A, which a 1541 can read.
const MAY_1987: &str = "cpm-1987-05-28-side-a.d64";
/// The last with a faster BIOS by Linards Ticmanis, on a 1581 disk.
const ON_A_1581: &str = "cpm-fast-1999-08-28.d81";

fn system_disk(name: &str) -> Vec<u8> {
    let dir = std::env::var("EMU198X_C128_CPM_DIR").map_or_else(
        |_| {
            PathBuf::from(std::env::var("HOME").expect("HOME")).join(".emu198x/media/commodore-128")
        },
        PathBuf::from,
    );
    let path = dir.join(name);
    std::fs::read(&path).unwrap_or_else(|err| panic!("{}: {err}", path.display()))
}

/// The machine at power-on, with the disk in the only drive.
fn session(model: C128Model, drive: DriveKind, eighty_column: bool, disk: &[u8]) -> Session {
    let mut runtime = C128Runtime::from_firmware(model, &real_firmware()).expect("firmware");
    runtime.set_port_drive(9, None).expect("no second drive");
    runtime.set_port_drive(8, Some(drive)).expect("the drive");
    insert(&mut runtime, "drive-8", disk).expect("insert");
    runtime.machine_mut().set_80_column_key(eighty_column);
    runtime.set_alternate_screen(eighty_column);
    let ticks = runtime.machine().timing().cycles_per_frame.into();
    HeadlessSession::new_with_query_provider(runtime, ticks, C64SessionQueryProvider)
}

fn screen(session: &Session, eighty_column: bool) -> String {
    let path = if eighty_column {
        "c128.vdc.text.lines"
    } else {
        "screen.text.lines"
    };
    let lines = session.query(path).expect("screen").value;
    lines
        .as_array()
        .expect("lines")
        .iter()
        .map(|line| line.as_str().expect("text").trim_end())
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

/// Run until the screen passes `expected`.
fn wait_for(
    session: &mut Session,
    eighty_column: bool,
    frames: u32,
    expected: impl Fn(&str) -> bool,
) -> String {
    for _ in 0..frames.div_ceil(10) {
        let text = screen(session, eighty_column);
        if expected(&text) {
            return text;
        }
        session.run_frames(10).expect("frames");
    }
    panic!(
        "not in {frames} frames:\n{}",
        screen(session, eighty_column)
    );
}

/// CP/M is asking for a command, with `expected` on the screen after the
/// last `before`. The decoder gives every letter as a capital.
fn asks_after(text: &str, before: &str, expected: &[&str]) -> bool {
    text.rsplit_once(before).is_some_and(|(_, after)| {
        after.lines().any(|line| matches!(line, "A>" | "A>?"))
            && expected.iter().all(|file| after.contains(file))
    })
}

/// A 1541 takes about two minutes.
fn boot(session: &mut Session, eighty_column: bool) {
    wait_for(session, eighty_column, 9000, |text| {
        asks_after(text, "CP/M 3.0", &[])
    });
    // It can miss a key pressed as the prompt appears.
    session.run_frames(25).expect("frames");
}

fn boots_and_lists(disk: &str, drive: DriveKind, cases: &[(C128Model, bool)], files: &[&str]) {
    let disk = system_disk(disk);
    for &(model, eighty_column) in cases {
        let mut session = session(model, drive, eighty_column, &disk);
        boot(&mut session, eighty_column);
        type_string(&mut session, "dir\n", 3, 2).expect("typing");
        wait_for(&mut session, eighty_column, 1000, |text| {
            asks_after(text, "A>DIR", files)
        });
    }
}

const SOME: [(C128Model, bool); 2] = [(C128Model::C128Pal, true), (C128Model::C128Ntsc, false)];

#[test]
#[ignore = "FIXTURE: requires the C128 and drive ROMs, and the CP/M system disks"]
fn the_first_release_boots_from_a_1571_on_either_screen() {
    let cases = [
        (C128Model::C128Pal, false),
        (C128Model::C128Pal, true),
        (C128Model::C128Ntsc, false),
        (C128Model::C128Ntsc, true),
    ];
    // SETUP is on the disk's second side.
    let files = ["CPM+", "CCP", "HELP", "SETUP"];
    boots_and_lists(AUGUST_1985, DriveKind::C1571, &cases, &files);
}

#[test]
#[ignore = "FIXTURE: requires the C128 and drive ROMs, and the CP/M system disks"]
fn the_last_release_boots_from_a_1541() {
    boots_and_lists(MAY_1987, DriveKind::C1541, &SOME, &["CPM+", "KEYFIG"]);
}

#[test]
#[ignore = "FIXTURE: requires the C128 and drive ROMs, and the CP/M system disks"]
fn the_last_release_boots_from_a_1571() {
    boots_and_lists(MAY_1987, DriveKind::C1571, &SOME, &["CPM+", "KEYFIG"]);
}

/// This disk starts by copying programs to `M:`, CP/M's disk in a RAM expansion.
#[test]
#[ignore = "FIXTURE: requires the C128 and drive ROMs, and the CP/M system disks"]
fn a_1581_boots_cpm_which_uses_an_reu_as_a_disk() {
    let mut session = session(
        C128Model::C128Pal,
        DriveKind::C1581,
        true,
        &system_disk(ON_A_1581),
    );
    session.machine_mut().set_reu(Some(512));
    wait_for(&mut session, true, 6000, |text| {
        asks_after(text, "A>CONF CHAR=1", &[])
    });
    assert!(!screen(&session, true).contains("INVALID DRIVE"));
    type_string(&mut session, "dir m:\n", 3, 2).expect("typing");
    wait_for(&mut session, true, 1000, |text| {
        asks_after(text, "A>DIR M:", &["SUPERDIR"])
    });
}

/// A file PIP writes is there after a save, and when another machine starts
/// from the disk.
#[test]
#[ignore = "FIXTURE: requires the C128 and drive ROMs, and the CP/M system disks"]
fn a_copied_file_stays_on_the_disk() {
    let new = |disk: &[u8]| session(C128Model::C128Pal, DriveKind::C1571, true, disk);
    let list = |session: &mut Session| {
        type_string(session, "dir copy.*\n", 3, 2).expect("typing");
        wait_for(session, true, 1000, |text| {
            asks_after(text, "A>DIR COPY.*", &["COPY     COM"])
        });
    };
    let mut first = new(&system_disk(AUGUST_1985));
    boot(&mut first, true);
    type_string(&mut first, "pip copy.com=show.com\n", 3, 2).expect("typing");
    wait_for(&mut first, true, 3000, |text| {
        asks_after(text, "A>PIP COPY.COM=SHOW.COM", &[])
    });
    let saved = first.machine().snapshot().expect("save");
    list(&mut first);

    let mut restored = new(&system_disk(MAY_1987));
    restored.machine_mut().restore(&saved).expect("restore");
    list(&mut restored);

    let disk = restored.machine_mut().flush_drive_image(8).expect("disk");
    assert_ne!(disk, system_disk(AUGUST_1985));
    let mut second = new(&disk);
    boot(&mut second, true);
    list(&mut second);
}
