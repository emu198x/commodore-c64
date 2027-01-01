//! Helpers for the C128's integration tests.

use std::path::PathBuf;

use emu198x_runtime_commodore_c64::{C64SessionQueryProvider, C128Runtime};
use emu198x_shell::{
    FirmwareImage, FirmwareSet, HostIo, MachineCore, MachineError, MediaImage, MediaKind, MediaSet,
    NullAudioSink, NullFrameSink, NullTraceSink, SessionQueryProvider,
};

use super::local_rom_dir;

pub fn firmware(images: &[(&'static str, Vec<u8>)]) -> FirmwareSet<'static> {
    let mut firmware = FirmwareSet::new();
    for (id, bytes) in images {
        firmware.push(FirmwareImage::new(
            *id,
            Box::leak(bytes.clone().into_boxed_slice()),
        ));
    }
    firmware
}

pub fn insert(
    runtime: &mut C128Runtime,
    slot: &'static str,
    disk: &[u8],
) -> Result<(), MachineError> {
    let mut media = MediaSet::new();
    media.push(MediaImage::new(slot, MediaKind::Disk, disk).writable(true));
    runtime.load_media(&media)
}

pub fn run_frames(runtime: &mut C128Runtime, frames: u32) {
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

pub fn query(runtime: &C128Runtime, path: &str) -> Option<serde_json::Value> {
    C64SessionQueryProvider
        .query(runtime, path)
        .expect("query")
        .map(|result| result.value)
}

/// The C128's ROMs, the C64's and every drive's.
pub fn real_firmware() -> FirmwareSet<'static> {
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
        ("commodore-c64-basic-rom", "basic.rom"),
        ("commodore-c64-kernal-rom", "kernal.rom"),
        ("commodore-1541-dos-rom", "1541.rom"),
        ("commodore-1571-dos-rom", "1571.rom"),
        ("commodore-1581-dos-rom", "1581.rom"),
    ] {
        images.push((id, read(local_rom_dir().join(file))));
    }
    firmware(&images)
}
