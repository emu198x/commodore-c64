//! A program typed in one go arrives whole, through the real ROM
//! (emu198x/emu198x#3211).

use emu198x_runtime_commodore_c64::{AsC64Runtime, C64RuntimeKind};
use emu198x_shell::{
    FamilyRuntime, FirmwareOverrides, HeadlessSession, ScriptObservation, ScriptStep, build_variant,
};

/// Lines of program already in memory, for BASIC to move. Each takes 86 bytes.
const LINES: u16 = 420;

/// `REM` lines numbered from 1000, as BASIC keeps them at `start`.
fn large_program(start: u16) -> Vec<u8> {
    let mut bytes = Vec::new();
    for number in 1000..1000 + LINES {
        let next = start + u16::try_from(bytes.len()).expect("fits") + 86;
        bytes.extend(next.to_le_bytes());
        bytes.extend(number.to_le_bytes());
        bytes.push(0x8F);
        bytes.extend([b'X'; 80]);
        bytes.push(0);
    }
    bytes.extend([0, 0]);
    bytes
}

#[test]
#[ignore = "FIXTURE: needs the C64 ROMs in ~/.emu198x/roms — run with --ignored"]
fn lines_typed_into_a_large_program_arrive_whole() {
    let model = C64RuntimeKind::model_from_id("pal").expect("model");
    let runtime =
        build_variant::<C64RuntimeKind>(model, &FirmwareOverrides::none()).expect("system ROM");
    let ticks = runtime.native_frame_ticks();
    let mut session = HeadlessSession::new(runtime, ticks);
    session.run_frames(300).expect("boots");

    let start = 0x0801_u16;
    let program = large_program(start);
    let end = start + u16::try_from(program.len()).expect("fits");
    let machine = session
        .machine_mut()
        .as_c64_mut()
        .expect("C64")
        .machine_mut();
    for (address, byte) in (start..).zip(program) {
        machine.poke(address, byte);
    }
    // BASIC keeps three pointers to the end of the program.
    for (address, byte) in (0x2D..).zip(end.to_le_bytes().repeat(3)) {
        machine.poke(address, byte);
    }

    // Two slow lines, then one that replaces another, each followed by a line
    // that used to lose its first characters.
    let slow = "+C-D*E".repeat(10);
    ScriptStep::TypeString {
        text: format!("5 A=B{slow}\n7 REM ZQFIRST\n5 B=A{slow}\n6 REM ZQSECOND\n"),
        hold_frames: None,
        settle_frames: Some(300),
    }
    .execute_collect(&mut session)
    .expect("types");

    let memory = (ScriptStep::MemoryRead {
        addr: 0,
        len: 0x1_0000,
    })
    .execute_collect(&mut session)
    .expect("reads");
    let Some(ScriptObservation::MemoryRead { bytes, .. }) = memory else {
        panic!("no memory came back");
    };
    for line in [b"\x07\0\x8F ZQFIRST\0", &b"\x06\0\x8F ZQSECOND\0"[..]] {
        assert!(
            bytes.windows(line.len()).any(|window| window == line),
            "lost or damaged: {line:?}"
        );
    }
}
