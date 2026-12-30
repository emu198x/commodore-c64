//! A reset restarts the computer and its drives. The tape and the disks stay
//! where they are, with whatever has been written to them.
//!
//! No Commodore ROM is needed: each drive runs a few instructions that write
//! to its disk.

mod common;

use emu198x_common_commodore_c64::timing::TIMING_PAL_BREADBIN;
use emu198x_runtime_commodore_c64::{C64Runtime, C64SessionQueryProvider, DriveKind, Model};
use emu198x_shell::{
    ControlCommand, FirmwareImage, FirmwareSet, HeadlessSession, MachineCore, MediaImage,
    MediaKind, MediaSet, MediaTransportAction, MediaTransportCommand, ResetKind,
};
use format198x_commodore_c64_g64::G64_SIGNATURE;

use common::{BASIC_ROM_SIZE, CHARACTER_ROM_SIZE, DOS1541_ROM_SIZE, blank_firmware, make_d64};

const BIG_DOS_ROM_SIZE: usize = 0x8000;
const KERNAL_START: usize = 0xE000;
const D81_SIZE: usize = 80 * 40 * 256;
const D71_SIZE: usize = 349_696;

/// Turns the motor on and writes $55 round the track under the head.
const GCR_WRITER: &[u8] = &[
    0xA9, 0x6F, 0x8D, 0x02, 0x1C, // LDA #$6F  STA $1C02  motor, density: outputs
    0xA9, 0x64, 0x8D, 0x00, 0x1C, // LDA #$64  STA $1C00  motor on
    0xA9, 0xFF, 0x8D, 0x03, 0x1C, // LDA #$FF  STA $1C03  head data: outputs
    0xA9, 0x55, 0x8D, 0x01, 0x1C, // LDA #$55  STA $1C01
    0xA9, 0xCE, 0x8D, 0x0C, 0x1C, // LDA #$CE  STA $1C0C  write
    0xD0, 0xFE, // BNE *
];

/// Fills track 0, sector 1 with $55.
const SECTOR_WRITER: &[u8] = &[
    0xA9, 0x00, 0x8D, 0x01, 0x60, // LDA #$00  STA $6001  track
    0xA9, 0x01, 0x8D, 0x02, 0x60, // LDA #$01  STA $6002  sector
    0xA9, 0xA0, 0x8D, 0x00, 0x60, // LDA #$A0  STA $6000  write sector
    0xAD, 0x00, 0x60, // LDA $6000
    0x29, 0x02, // AND #$02  data request
    0xF0, 0xF9, // BEQ back to LDA $6000
    0xA9, 0x55, 0x8D, 0x03, 0x60, // LDA #$55  STA $6003
    0xD0, 0xF2, // BNE back to LDA $6000
];

/// A ROM of `size` bytes, ending at $FFFF, that starts by running `code`.
fn rom(size: usize, code: &[u8]) -> &'static [u8] {
    let mut rom = vec![0xEA; size];
    rom[..code.len()].copy_from_slice(code);
    let [low, high] = ((0x1_0000 - size) as u16).to_le_bytes();
    rom[size - 4..size - 2].copy_from_slice(&[low, high]);
    Box::leak(rom.into_boxed_slice())
}

/// A computer that does nothing, with `kinds` on devices 8 upwards.
fn session_with_drives(
    kinds: &[DriveKind],
) -> HeadlessSession<C64Runtime, C64SessionQueryProvider> {
    let mut firmware = FirmwareSet::new();
    for (id, rom) in [
        (
            "commodore-c64-kernal-rom",
            rom(0x1_0000 - KERNAL_START, &[0x78, 0x4C, 0x01, 0xE0]), // SEI  JMP *
        ),
        ("commodore-c64-basic-rom", &[0; BASIC_ROM_SIZE]),
        ("commodore-c64-character-rom", &[0; CHARACTER_ROM_SIZE]),
        ("commodore-1541-dos-rom", rom(DOS1541_ROM_SIZE, GCR_WRITER)),
        ("commodore-1571-dos-rom", rom(BIG_DOS_ROM_SIZE, GCR_WRITER)),
        (
            "commodore-1581-dos-rom",
            rom(BIG_DOS_ROM_SIZE, SECTOR_WRITER),
        ),
    ] {
        firmware.push(FirmwareImage::new(id, rom));
    }
    let mut runtime = C64Runtime::from_firmware(Model::C64PalBreadbin, &firmware)
        .expect("ROMs of the right size make a machine");
    let mut kinds = kinds.iter().copied();
    for device in 8..=11 {
        runtime
            .set_port_drive(device, kinds.next())
            .expect("every drive has a ROM");
    }
    HeadlessSession::new_with_query_provider(
        runtime,
        u64::from(TIMING_PAL_BREADBIN.cycles_per_frame),
        C64SessionQueryProvider,
    )
}

fn insert(runtime: &mut C64Runtime, slot: &str, kind: MediaKind, bytes: &[u8], writable: bool) {
    let mut media = MediaSet::new();
    media.push(MediaImage::new(slot.to_owned(), kind, bytes).writable(writable));
    runtime.load_media(&media).expect("the image is valid");
}

/// A G64 with every whole track full of $AA, so a write anywhere shows.
fn g64() -> Vec<u8> {
    const HALF_TRACKS: usize = 84;
    const TRACK_LENGTH: usize = 7_692;
    let mut bytes = G64_SIGNATURE.to_vec();
    bytes.extend([0, HALF_TRACKS as u8]);
    bytes.extend(7_928u16.to_le_bytes());
    let data = bytes.len() + HALF_TRACKS * 8;
    for half_track in 0..HALF_TRACKS {
        let offset = match half_track % 2 {
            0 => data + half_track / 2 * (TRACK_LENGTH + 2),
            _ => 0,
        };
        bytes.extend((offset as u32).to_le_bytes());
    }
    for _ in 0..HALF_TRACKS {
        bytes.extend(3u32.to_le_bytes());
    }
    for _ in 0..HALF_TRACKS / 2 {
        bytes.extend((TRACK_LENGTH as u16).to_le_bytes());
        bytes.extend([0xAA; TRACK_LENGTH]);
    }
    bytes
}

#[test]
fn every_drive_keeps_its_disk_and_what_was_written_to_it() {
    use DriveKind::{C1541, C1571, C1581};
    let kinds = [C1541, C1571, C1581, C1541];
    let blank_d81 = vec![0; D81_SIZE];
    let disks = [g64(), g64(), blank_d81, g64()];

    let mut session = session_with_drives(&kinds);
    for (device, disk) in (8..).zip(&disks) {
        let slot = format!("drive-{device}");
        insert(session.machine_mut(), &slot, MediaKind::Disk, disk, true);
    }
    session.run_frames(100).expect("the drives write");
    let written: Vec<_> = (8..=11)
        .map(|device| session.machine().flush_drive_image(device))
        .collect();
    for ((kind, disk), written) in kinds.iter().zip(&disks).zip(&written) {
        assert_ne!(written.as_ref(), Some(disk), "the {kind:?} wrote nothing");
    }

    session.machine_mut().reset(ResetKind::Hard);

    for (device, (kind, written)) in (8..).zip(kinds.iter().zip(&written)) {
        let runtime = session.machine();
        assert_eq!(runtime.port_drive_kind(device), Some(*kind));
        assert_eq!(runtime.port_disk_inserted(device), Some(true), "{kind:?}");
        assert!(
            runtime.flush_drive_image(device) == *written,
            "the {kind:?} on device {device} lost what was written"
        );
    }
}

#[test]
fn a_protected_disk_is_still_protected_after_a_reset() {
    use DriveKind::{C1541, C1571, C1581};
    let blank_d81 = vec![0; D81_SIZE];
    let blank_d71 = vec![0; D71_SIZE];
    let mut session = session_with_drives(&[C1541, C1571, C1581]);
    for (slot, disk) in [
        ("drive-8", &make_d64()),
        ("drive-9", &blank_d71),
        ("drive-10", &blank_d81),
    ] {
        insert(session.machine_mut(), slot, MediaKind::Disk, disk, false);
    }

    session.machine_mut().reset(ResetKind::Hard);
    session.run_frames(100).expect("the drives try to write");

    let runtime = session.machine();
    let disk = runtime
        .drive8()
        .and_then(|drive| drive.disk())
        .expect("disk");
    assert!(disk.write_protected());
    assert_eq!(disk.disk_name(), "DEMO DISK");
    assert_eq!(runtime.flush_drive_image(8), Some(make_d64()));
    assert_eq!(runtime.port_disk_inserted(9), Some(true));
    assert!(runtime.flush_drive_image(9) == Some(blank_d71));
    // A 1581 has nothing to flush from a protected disk.
    assert_eq!(runtime.port_disk_inserted(10), Some(true));
    assert_eq!(runtime.flush_drive_image(10), None);
}

#[test]
fn an_empty_drive_and_an_empty_port_stay_empty() {
    let mut session = session_with_drives(&[DriveKind::C1541]);
    session.machine_mut().reset(ResetKind::Hard);
    assert_eq!(session.machine().port_disk_inserted(8), Some(false));
    assert_eq!(session.machine().port_drive_kind(9), None);
}

#[test]
fn a_tape_stays_in_the_deck_where_it_was() {
    let mut runtime = C64Runtime::from_firmware(Model::C64cNtsc, &blank_firmware())
        .expect("blank firmware makes a machine");
    let tape = common::make_tap(&[0x30; 100]);
    insert(&mut runtime, "tape-1", MediaKind::Tape, &tape, false);
    runtime
        .command(&ControlCommand::MediaTransport(MediaTransportCommand::new(
            "tape-1",
            MediaTransportAction::Start,
        )))
        .expect("PLAY goes down");

    runtime.reset(ResetKind::Hard);

    assert_eq!(runtime.machine().tape_pulse_count(), 100);
    // The deck has no reset line: only the user lifts the PLAY key.
    assert!(runtime.machine().tape_sense_active());
}

#[test]
fn a_tape_being_recorded_is_still_a_recording_after_a_reset() {
    let mut runtime = C64Runtime::from_firmware(Model::C64PalBreadbin, &blank_firmware())
        .expect("blank firmware makes a machine");
    insert(&mut runtime, "tape-1", MediaKind::Tape, &[], true);
    let before = runtime.flush_tape_image().expect("the tape encodes");
    assert!(before.is_some());

    runtime.reset(ResetKind::Hard);

    assert_eq!(runtime.flush_tape_image().expect("encodes"), before);
}
