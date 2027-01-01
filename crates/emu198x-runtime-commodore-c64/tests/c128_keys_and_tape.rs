//! The keys and the tape deck a C128 has: the keys a C64 lacks, CAPS LOCK, and
//! the datasette, in C128 and C64 mode.
//!
//! The real-ROM tests are gated `#[ignore]` and read the same folders as
//! `c128_c64_mode.rs`.

mod common;

use common::c128::{firmware, real_firmware};
use emu198x_runtime_commodore_c64::{
    C64SessionQueryProvider, C128_TAPE_AUTOLOAD_BOOT_FRAMES, C128Model, C128Runtime,
    DEFAULT_TAPE_AUTOLOAD_SLOT, DEFAULT_TAPE_AUTOLOAD_WAIT_FRAMES, autoload_basic_tape, press_key,
    type_string,
};
use emu198x_shell::{
    ControlCommand, FamilyRuntime, HeadlessSession, InputEvent, KeyboardTarget, MachineCore,
    MediaImage, MediaKind, MediaSet, MediaTransportAction, MediaTransportCommand, ResetKind,
};

type Session = HeadlessSession<C128Runtime, C64SessionQueryProvider>;

/// Where the stub program reads its port direction: a byte that powers on at 0.
const DIRECTION: u16 = 0x0490;

/// What no key down looks like to [`stub_session`]'s program.
const NO_KEYS: [u8; 4] = [0xFF, 0xFF, 0xFF, 0x57];

/// Made-up ROMs whose 8502 reads `$DC01` with each of lines K0-K2 low in turn,
/// then its own port, into `$0400-$0403` for ever. It also copies [`DIRECTION`]
/// to the port's direction register, where bit 5 alone runs the tape motor.
fn stub_session() -> Session {
    let mut kernal = vec![0xEA; 0x4000];
    kernal[0x1000..0x1009].copy_from_slice(&[0x01, 0x05, 0xD5, 0x3E, 0x01, 0xED, 0x79, 0x18, 0xFE]);
    let mut program = Vec::new();
    for line in 0..3u8 {
        // LDA #line  STA $D02F  LDA $DC01  STA $0400+line
        let select = !(1 << line);
        program.extend([0xA9, select, 0x8D, 0x2F, 0xD0]);
        program.extend([0xAD, 0x01, 0xDC, 0x8D, line, 0x04]);
    }
    let [lo, hi] = DIRECTION.to_le_bytes();
    program.extend([0xAD, lo, hi, 0x85, 0x00]);
    program.extend([0xA5, 0x01, 0x8D, 0x03, 0x04, 0x4C, 0x00, 0xE0]);
    kernal[0x2000..0x2000 + program.len()].copy_from_slice(&program);
    kernal[0x3FFC..0x3FFE].copy_from_slice(&[0x00, 0xE0]);
    let images = [
        ("commodore-c128-kernal-rom", kernal),
        ("commodore-c128-basic-lo-rom", vec![0; 0x4000]),
        ("commodore-c128-basic-hi-rom", vec![0; 0x4000]),
        ("commodore-c128-character-rom", vec![0; 0x2000]),
    ];
    session(
        C128Runtime::from_firmware(C128Model::C128Pal, &firmware(&images)).expect("made-up ROMs"),
    )
}

fn session(runtime: C128Runtime) -> Session {
    let ticks = runtime.machine().timing().cycles_per_frame.into();
    HeadlessSession::new_with_query_provider(runtime, ticks, C64SessionQueryProvider)
}

fn real_session(model: C128Model) -> Session {
    session(C128Runtime::from_firmware(model, &real_firmware()).expect("firmware"))
}

fn hold(session: &mut Session, name: &'static str, pressed: bool) {
    session.queue_input(InputEvent::Key {
        name: name.into(),
        pressed,
    });
}

fn seen(session: &mut Session) -> [u8; 4] {
    session.run_frames(2).expect("frames");
    std::array::from_fn(|at| session.machine().machine().ram(0x0400 + at as u32))
}

fn insert(session: &mut Session, tape: &[u8], writable: bool) {
    let mut media = MediaSet::new();
    media.push(
        MediaImage::new(DEFAULT_TAPE_AUTOLOAD_SLOT, MediaKind::Tape, tape).writable(writable),
    );
    session.load_media(&media).expect("tape");
}

fn press_play(session: &mut Session) {
    session
        .command(&ControlCommand::MediaTransport(MediaTransportCommand::new(
            DEFAULT_TAPE_AUTOLOAD_SLOT,
            MediaTransportAction::Start,
        )))
        .expect("PLAY");
}

#[test]
fn each_extra_key_pulls_its_own_line_low() {
    let lines = [
        "help keypad8 keypad5 tab keypad2 keypad4 keypad7 keypad1",
        "escape keypadplus keypadminus linefeed keypadenter keypad6 keypad9 keypad3",
        "alt keypad0 keypadperiod cursorup cursordown cursorleft cursorright noscroll",
    ];
    let mut session = stub_session();
    assert_eq!(seen(&mut session), NO_KEYS);
    for (line, keys) in lines.into_iter().enumerate() {
        for (column, key) in keys.split(' ').enumerate() {
            assert!(session.machine().key_name_is_valid(key), "{key}");
            hold(&mut session, key, true);
            let mut expected = NO_KEYS;
            expected[line] = !(1 << column);
            assert_eq!(seen(&mut session), expected, "{key}");
            hold(&mut session, key, false);
        }
    }
    assert_eq!(seen(&mut session), NO_KEYS);
    assert!(!session.machine().key_name_is_valid("keypad10"));
}

#[test]
fn caps_lock_stays_down_through_a_save_and_a_reset() {
    let mut session = stub_session();
    hold(&mut session, "capslock", true);
    let down = [0xFF, 0xFF, 0xFF, 0x17];
    assert_eq!(seen(&mut session), down);
    let saved = session.machine().snapshot().expect("save");
    session.machine_mut().reset(ResetKind::Hard);
    assert_eq!(seen(&mut session), down, "through a reset");
    let mut restored = stub_session();
    restored.machine_mut().restore(&saved).expect("restore");
    assert_eq!(seen(&mut restored), down, "through a save");
    hold(&mut restored, "capslock", false);
    assert_eq!(seen(&mut restored), NO_KEYS);
}

#[test]
fn a_tape_stays_in_the_deck_through_a_save_and_a_reset() {
    // 5,000 pulses of 400 cycles. Byte 13 is the computer: 0 a C64, 1 a VIC-20.
    let tape = |computer| {
        let mut tap = b"C64-TAPE-RAW\x01".to_vec();
        tap.extend([computer, 0, 0]);
        tap.extend(5000u32.to_le_bytes());
        tap.extend([50; 5000]);
        tap
    };
    let mut session = stub_session();
    let mut media = MediaSet::new();
    let vic = tape(1);
    media.push(MediaImage::new("tape-1", MediaKind::Tape, &vic));
    assert!(session.load_media(&media).is_err(), "a VIC-20 tape");

    insert(&mut session, &tape(0), false);
    press_play(&mut session);
    // PLAY pulls cassette sense low. The motor is off, so the tape is still.
    let playing = [0xFF, 0xFF, 0xFF, 0x47];
    assert_eq!(seen(&mut session), playing);
    let index = |session: &Session| session.machine().machine().datasette().pulse_index();
    assert_eq!(index(&session), 0);

    session.machine_mut().machine_mut().poke(DIRECTION, 0x20);
    session.run_frames(10).expect("frames");
    let reached = index(&session);
    assert!(reached > 100, "{reached}");
    let saved = session.machine().snapshot().expect("save");
    session.run_frames(5).expect("frames");

    let mut restored = stub_session();
    restored.machine_mut().restore(&saved).expect("restore");
    assert_eq!(index(&restored), reached);
    restored.run_frames(5).expect("frames");
    assert_eq!(index(&restored), index(&session));

    // A reset stops the motor, and leaves PLAY down.
    session.machine_mut().reset(ResetKind::Hard);
    assert_eq!(seen(&mut session), playing);
    assert!(index(&session) > reached);
}

fn screen(session: &Session) -> String {
    let lines = session.query("screen.text.lines").expect("screen").value;
    lines
        .as_array()
        .expect("lines")
        .iter()
        .map(|line| line.as_str().expect("text").trim())
        .filter(|line| !line.is_empty() && *line != "?")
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

/// Press every extra key under a program that notes the character each gives.
fn kernal_reads_extra_keys(model: C128Model) {
    let characters = [
        ("keypad0", 48),
        ("keypad1", 49),
        ("keypad2", 50),
        ("keypad3", 51),
        ("keypad4", 52),
        ("keypad5", 53),
        ("keypad6", 54),
        ("keypad7", 55),
        ("keypad8", 56),
        ("keypad9", 57),
        ("keypadplus", 43),
        ("keypadminus", 45),
        ("keypadperiod", 46),
        ("keypadenter", 13),
        ("esc", 27),
        ("tab", 9),
        ("linefeed", 10),
        ("cursorup", 145),
        ("cursordown", 17),
        ("cursorleft", 157),
        ("cursorright", 29),
        // HELP is a function key. Its text is HELP and RETURN.
        ("help", 72),
    ];
    let mut session = real_session(model);
    wait_for(&mut session, 700, |text| text.ends_with("READY."));
    line(&mut session, "10 GETKEY A$:POKE 2816,ASC(A$):GOTO 10");
    line(&mut session, "RUN");
    session.run_frames(20).expect("frames");
    let last = |session: &Session| session.machine().machine().ram(2816);
    for (name, code) in characters {
        press_key(&mut session, name, 3).expect("key");
        session.run_frames(1).expect("frame");
        if name == "help" {
            // The first of its five characters is soon replaced.
            session.run_frames(20).expect("frames");
            assert_eq!(last(&session), 13, "HELP ends with RETURN");
        } else {
            session.run_frames(8).expect("frames");
            assert_eq!(last(&session), code, "{name}");
        }
    }
    hold(&mut session, "capslock", true);
    press_key(&mut session, "a", 3).expect("key");
    session.run_frames(8).expect("frames");
    assert_eq!(last(&session), 193, "A with CAPS LOCK");
    hold(&mut session, "capslock", false);
    press_key(&mut session, "a", 3).expect("key");
    session.run_frames(8).expect("frames");
    assert_eq!(last(&session), 65);

    // NO SCROLL stops a listing until it is pressed again.
    press_key(&mut session, "runstop", 3).expect("STOP");
    session.run_frames(20).expect("frames");
    line(&mut session, "FOR I=1 TO 2000:PRINT I:NEXT");
    session.run_frames(30).expect("frames");
    press_key(&mut session, "noscroll", 3).expect("key");
    session.run_frames(10).expect("frames");
    let paused = screen(&session);
    session.run_frames(60).expect("frames");
    assert_eq!(screen(&session), paused);
    press_key(&mut session, "noscroll", 3).expect("key");
    session.run_frames(60).expect("frames");
    assert_ne!(screen(&session), paused);
}

#[test]
#[ignore = "needs the real C128 ROMs"]
fn the_kernal_reads_each_extra_key_on_a_pal_machine() {
    kernal_reads_extra_keys(C128Model::C128Pal);
}

#[test]
#[ignore = "needs the real C128 ROMs"]
fn the_kernal_reads_each_extra_key_on_an_ntsc_machine() {
    kernal_reads_extra_keys(C128Model::C128Ntsc);
}

fn save_to_tape(session: &mut Session) -> Vec<u8> {
    insert(session, &[], true);
    line(session, "10 PRINT \"ROUND\"+\"TRIP\"");
    line(session, "SAVE\"RT\"");
    wait_for(session, 300, |text| text.contains("PRESS RECORD"));
    press_play(session);
    wait_for(session, 6000, |text| {
        text.split_once("SAVING RT")
            .is_some_and(|(_, after)| after.contains("READY."))
    });
    let tape = session.machine().flush_tape_image().expect("TAP");
    tape.expect("a recording")
}

/// Save a program to tape, then load and run it on another machine.
fn round_trip(model: C128Model, c64_mode: bool) {
    let start = || {
        let mut session = real_session(model);
        if c64_mode {
            // The Commodore key at power-on starts C64 mode.
            hold(&mut session, "commodore", true);
            session.run_frames(150).expect("frames");
            hold(&mut session, "commodore", false);
        }
        session
    };
    let mut session = start();
    wait_for(&mut session, 700, |text| text.ends_with("READY."));
    let tape = save_to_tape(&mut session);

    let mut session = start();
    insert(&mut session, &tape, false);
    autoload_basic_tape(
        &mut session,
        DEFAULT_TAPE_AUTOLOAD_SLOT,
        C128_TAPE_AUTOLOAD_BOOT_FRAMES,
        DEFAULT_TAPE_AUTOLOAD_WAIT_FRAMES,
    )
    .expect("autoload");
    wait_for(&mut session, 6000, |text| text.contains("ROUNDTRIP"));
    assert_eq!(session.machine().machine().c64_mode().active(), c64_mode);
}

#[test]
#[ignore = "needs the real C128 ROMs"]
fn a_pal_c128_loads_back_a_tape_it_saved() {
    round_trip(C128Model::C128Pal, false);
}

#[test]
#[ignore = "needs the real C128 ROMs"]
fn an_ntsc_c128_loads_back_a_tape_it_saved() {
    round_trip(C128Model::C128Ntsc, false);
}

#[test]
#[ignore = "needs the real C128 and C64 ROMs"]
fn a_pal_c128_in_c64_mode_loads_back_a_tape_it_saved() {
    round_trip(C128Model::C128Pal, true);
}

#[test]
#[ignore = "needs the real C128 and C64 ROMs"]
fn an_ntsc_c128_in_c64_mode_loads_back_a_tape_it_saved() {
    round_trip(C128Model::C128Ntsc, true);
}
