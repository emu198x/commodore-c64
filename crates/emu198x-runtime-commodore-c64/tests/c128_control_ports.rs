//! The C128's control ports and RESTORE, from host input to what a program
//! sees, in C128 and C64 mode.
//!
//! The real-ROM tests are gated `#[ignore]` and read the same folders as
//! `c128_c64_mode.rs`.

mod common;

use common::c128::{firmware, real_firmware};
use emu198x_runtime_commodore_c64::{
    C64SessionQueryProvider, C128Model, C128Runtime, press_key, type_string,
};
use emu198x_shell::{
    FamilyRuntime, HeadlessSession, HostIo, InputEvent, MachineCore, NullAudioSink, NullFrameSink,
    NullTraceSink, ResetKind,
};

type Session = HeadlessSession<C128Runtime, C64SessionQueryProvider>;

/// Made-up ROMs whose 8502 selects control port 2's paddles, then copies
/// `$DC00`, `$DC01`, `$D419` and `$D41A` to `$0400-$0403` for ever.
fn stub_runtime() -> C128Runtime {
    let mut kernal = vec![0xEA; 0x4000];
    kernal[0x1000..0x1009].copy_from_slice(&[0x01, 0x05, 0xD5, 0x3E, 0x01, 0xED, 0x79, 0x18, 0xFE]);
    let mut program = vec![0xA9, 0xC0, 0x8D, 0x02, 0xDC, 0xA9, 0x80, 0x8D, 0x00, 0xDC];
    let again = 0xE000 + program.len() as u16;
    for (to, from) in [0xDC00u16, 0xDC01, 0xD419, 0xD41A].into_iter().enumerate() {
        let [lo, hi] = from.to_le_bytes();
        program.extend([0xAD, lo, hi, 0x8D, to as u8, 0x04]);
    }
    program.extend([0x4C, again as u8, (again >> 8) as u8]);
    kernal[0x2000..0x2000 + program.len()].copy_from_slice(&program);
    kernal[0x3FFC..0x3FFE].copy_from_slice(&[0x00, 0xE0]);
    let images = [
        ("commodore-c128-kernal-rom", kernal),
        ("commodore-c128-basic-lo-rom", vec![0; 0x4000]),
        ("commodore-c128-basic-hi-rom", vec![0; 0x4000]),
        ("commodore-c128-character-rom", vec![0; 0x2000]),
    ];
    C128Runtime::from_firmware(C128Model::C128Pal, &firmware(&images)).expect("made-up ROMs")
}

/// Run three frames with `events` at the start, and return what the program saw.
fn seen(runtime: &mut C128Runtime, events: &[InputEvent]) -> [u8; 4] {
    for frame in 0..3 {
        runtime
            .run_frame(&mut HostIo {
                input_events: if frame == 0 { events } else { &[] },
                frame_sink: &mut NullFrameSink,
                audio_sink: &mut NullAudioSink,
                trace_sink: &mut NullTraceSink,
            })
            .expect("frame");
    }
    std::array::from_fn(|at| runtime.machine().ram(0x0400 + at as u32))
}

fn button(port: u8, name: &'static str, pressed: bool) -> InputEvent {
    InputEvent::Button {
        port,
        name: name.into(),
        pressed,
    }
}

fn key(name: &'static str, pressed: bool) -> InputEvent {
    InputEvent::Key {
        name: name.into(),
        pressed,
    }
}

fn axis(name: &'static str, value: i16) -> InputEvent {
    InputEvent::Axis {
        port: 2,
        name: name.into(),
        value,
    }
}

#[test]
fn joysticks_and_paddles_reach_the_program() {
    let mut runtime = stub_runtime();
    assert_eq!(seen(&mut runtime, &[]), [0xBF, 0xFF, 0xFF, 0xFF]);
    let held = [button(0, "left", true), button(1, "south", true)];
    assert_eq!(seen(&mut runtime, &held), [0xBB, 0xEF, 0xFF, 0xFF]);
    let moved = [
        button(2, "left", false),
        button(1, "fire", false),
        axis("x", i16::MAX),
        axis("y", 0),
    ];
    assert_eq!(seen(&mut runtime, &moved), [0xBF, 0xFF, 0x00, 0x7F]);
    let aimed = InputEvent::Aim {
        port: 2,
        at: Some((i16::MIN, 0)),
    };
    assert_eq!(seen(&mut runtime, &[aimed]), [0xBF, 0xFF, 0xFF, 0x7F]);
}

#[test]
fn a_1351_moves_and_stays_plugged_in_through_a_reset_and_a_save() {
    let mut runtime = stub_runtime();
    runtime.set_mouse_1351(Some(2));
    let motion = InputEvent::PointerMotion {
        device: "mouse-1".into(),
        dx: 5,
        dy: -3,
    };
    let click = InputEvent::PointerButton {
        device: "mouse-1".into(),
        button: "left".into(),
        pressed: true,
    };
    let expected = [0xAF, 0xFF, 0x40 + 10, 0x40 + 6];
    assert_eq!(seen(&mut runtime, &[motion, click]), expected);

    let saved = runtime.snapshot().expect("save");
    let mut restored = stub_runtime();
    restored.restore(&saved).expect("restore");
    assert_eq!(restored.mouse_1351_port(), Some(2));
    assert!(restored.snapshot().expect("save") == saved);
    for runtime in [&mut runtime, &mut restored] {
        assert_eq!(seen(runtime, &[]), expected);
        runtime.reset(ResetKind::Hard);
        assert_eq!(seen(runtime, &[]), expected);
    }
    assert!(restored.snapshot().expect("save") == runtime.snapshot().expect("save"));
    runtime.set_mouse_1351(None);
    assert_eq!(seen(&mut runtime, &[]), [0xBF, 0xFF, 0xFF, 0xFF]);
}

/// Version 29 is version 35 without the ports and all that follows them.
#[test]
fn a_save_from_before_the_ports_has_nothing_plugged_in() {
    let mut runtime = stub_runtime();
    seen(&mut runtime, &[button(2, "up", true)]);
    let mut saved = runtime.snapshot().expect("save");
    assert_eq!(saved[0], 35);
    let machine = runtime.machine();
    let ports = postcard::to_allocvec(&(
        machine.port_state(),
        machine.cartridge_state(),
        machine.c128_cartridge(),
        machine.internal_rom(),
        machine.datasette(),
        machine.caps_lock(),
        machine.first_half(),
    ))
    .expect("ports");
    assert!(saved.ends_with(&ports));
    saved.truncate(saved.len() - ports.len());
    saved[0] = 29;
    runtime.restore(&saved).expect("restore");
    assert_eq!(seen(&mut runtime, &[]), [0xBF, 0xFF, 0xFF, 0xFF]);
}

fn real_session(model: C128Model) -> Session {
    let runtime = C128Runtime::from_firmware(model, &real_firmware()).expect("firmware");
    let ticks = runtime.machine().timing().cycles_per_frame.into();
    HeadlessSession::new_with_query_provider(runtime, ticks, C64SessionQueryProvider)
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

fn input(session: &mut Session, event: InputEvent) {
    session.queue_input(event);
}

/// Hold a stick and expect `program` to print `expected`, then press RESTORE
/// by itself, which a running program survives, and with RUN/STOP, which stops
/// it and puts the border back.
fn stick_then_restore(session: &mut Session, read: &str, expected: &str, border: u8) {
    // The stick shares lines with the keyboard, so nothing can be typed while
    // it is held.
    line(
        session,
        &format!("10 FOR I=1 TO 500:NEXT:PRINT \"STICK\";{read}"),
    );
    line(session, "RUN");
    input(session, button(2, "fire", true));
    input(session, button(2, "right", true));
    wait_for(session, 200, |text| {
        text.contains(&format!("STICK {expected}"))
    });
    input(session, button(2, "fire", false));
    input(session, button(2, "right", false));
    line(session, "POKE 53280,7");
    line(session, "10 GOTO 10");
    line(session, "RUN");
    session.run_frames(20).expect("frames");
    let colour = |session: &Session| session.machine().machine().vic_register(0x20) & 0x0F;
    assert_eq!(colour(session), 7);

    press_key(session, "restore", 3).expect("RESTORE");
    session.run_frames(20).expect("frames");
    assert_eq!(colour(session), 7, "RESTORE by itself");

    input(session, key("runstop", true));
    session.run_frames(3).expect("frames");
    press_key(session, "restore", 3).expect("RESTORE");
    input(session, key("runstop", false));
    session.run_frames(60).expect("frames");
    assert_eq!(colour(session), border, "RUN/STOP and RESTORE");
    assert_eq!(screen(session), "READY.");
    line(session, "PRINT 6*7");
    wait_for(session, 60, |text| text.contains("42"));
}

#[test]
#[ignore = "needs the real C128 and C64 ROMs"]
fn a_stick_and_restore_work_in_both_modes() {
    for model in C128Model::ALL {
        let mut session = real_session(model);
        wait_for(&mut session, 700, |text| text.ends_with("READY."));
        // BASIC 7.0: 3 is right, and fire adds 128.
        stick_then_restore(&mut session, "JOY(2)", "131", 13);
        line(&mut session, "GO64");
        wait_for(&mut session, 60, |text| text.ends_with("ARE YOU SURE?"));
        line(&mut session, "Y");
        wait_for(&mut session, 400, |text| {
            text.contains("COMMODORE 64 BASIC V2") && text.ends_with("READY.")
        });
        // $7F with bits 3 (right) and 4 (fire) low.
        stick_then_restore(&mut session, "PEEK(56320)", "103", 14);
    }
}
