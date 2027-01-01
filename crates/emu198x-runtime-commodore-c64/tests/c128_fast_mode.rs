//! The C128's 2 MHz clock, through the runtime and the real ROMs.
//!
//! The real-ROM tests are gated `#[ignore]` and read the same folders as
//! `c128_c64_mode.rs`.

mod common;

use common::c128::{firmware, real_firmware};
use emu198x_runtime_commodore_c64::{
    C64SessionQueryProvider, C128Model, C128Runtime, press_key, type_string,
};
use emu198x_shell::{DebugTarget, FamilyRuntime, HeadlessSession, InputEvent, MachineCore};

type Session = HeadlessSession<C128Runtime, C64SessionQueryProvider>;

fn session(runtime: C128Runtime) -> Session {
    let ticks = runtime.machine().timing().cycles_per_frame.into();
    HeadlessSession::new_with_query_provider(runtime, ticks, C64SessionQueryProvider)
}

/// Made-up ROMs whose 8502 goes to 2 MHz, then counts in X and Y for ever.
fn stub_runtime() -> C128Runtime {
    let mut kernal = vec![0xEA; 0x4000];
    kernal[0x1000..0x1009].copy_from_slice(&[0x01, 0x05, 0xD5, 0x3E, 0x01, 0xED, 0x79, 0x18, 0xFE]);
    // LDA #1  STA $D030  INX  INC $0400  JMP $E005.
    kernal[0x2000..0x200C].copy_from_slice(&[
        0xA9, 0x01, 0x8D, 0x30, 0xD0, 0xE8, 0xEE, 0x00, 0x04, 0x4C, 0x05, 0xE0,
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

/// A debugger can stop half-way through a cycle and save there.
#[test]
fn a_save_made_half_way_through_a_cycle_carries_on_from_there() {
    let mut session = session(stub_runtime());
    session.run_frames(2).expect("frames");
    let runtime = session.machine_mut();
    while runtime.machine().first_half().is_none() {
        runtime.step_instruction();
    }
    let saved = runtime.snapshot().expect("save");
    let mut restored = stub_runtime();
    restored.restore(&saved).expect("restore");
    assert_eq!(
        restored.machine().first_half(),
        runtime.machine().first_half()
    );
    for _ in 0..1000 {
        assert_eq!(restored.step_instruction(), runtime.step_instruction());
    }
    assert!(restored.snapshot().expect("save") == runtime.snapshot().expect("save"));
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

/// Time the same sums at both speeds by the machine's own clock, which a CIA
/// drives and the speed leaves alone. Return how many times faster 2 MHz was.
fn speed_up(model: C128Model, c64_mode: bool, fast: &str, slow: &str) -> f64 {
    let runtime = C128Runtime::from_firmware(model, &real_firmware()).expect("firmware");
    let mut session = session(runtime);
    if c64_mode {
        let hold = |session: &mut Session, pressed| {
            session.queue_input(InputEvent::Key {
                name: "commodore".into(),
                pressed,
            });
        };
        hold(&mut session, true);
        session.run_frames(150).expect("frames");
        hold(&mut session, false);
    }
    wait_for(&mut session, 700, |text| text.ends_with("READY."));
    assert_eq!(session.machine().machine().c64_mode().active(), c64_mode);
    line(&mut session, "10 T=TI:GOSUB 50:A=TI-T");
    line(&mut session, &format!("20 {fast}:T=TI:GOSUB 50:B=TI-T"));
    line(&mut session, &format!("30 {slow}:PRINT \"TOOK\"A;B;\"OK\""));
    line(&mut session, "40 END");
    line(&mut session, "50 FOR I=1 TO 150:C=SIN(I):NEXT:RETURN");
    line(&mut session, "RUN");
    wait_for(&mut session, 2000, |text| text.contains("OK\nREADY."));
    let text = screen(&session);
    let took = text.rsplit("TOOK").next().expect("TOOK");
    let mut jiffies = took.split_whitespace().map_while(|word| word.parse().ok());
    let (slow, fast): (f64, f64) = (
        jiffies.next().expect("the slow time"),
        jiffies.next().expect("the fast time"),
    );
    eprintln!("{model:?}, C64 mode {c64_mode}: {slow} then {fast} jiffies");
    slow / fast
}

/// Each line has five refresh cycles. Without badlines that is 121 accesses on
/// a PAL line against 63, and 125 on an NTSC one against 65. The badlines and
/// the clock's interrupts make the gain a little more than that.
fn check(speed_up: f64) {
    assert!((1.9..2.15).contains(&speed_up), "{speed_up}");
}

#[test]
#[ignore = "needs the real C128 ROMs"]
fn basic_runs_twice_as_fast_on_a_pal_machine() {
    check(speed_up(C128Model::C128Pal, false, "FAST", "SLOW"));
}

#[test]
#[ignore = "needs the real C128 ROMs"]
fn basic_runs_twice_as_fast_on_an_ntsc_machine() {
    check(speed_up(C128Model::C128Ntsc, false, "FAST", "SLOW"));
}

#[test]
#[ignore = "needs the real C128 and C64 ROMs"]
fn a_poke_doubles_the_speed_of_c64_mode() {
    let (fast, slow) = ("POKE 53296,1", "POKE 53296,0");
    check(speed_up(C128Model::C128Pal, true, fast, slow));
}
