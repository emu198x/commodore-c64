//! The C128's ROMs are found in each folder they may be kept in.

use std::path::Path;

use emu198x_runtime_commodore_c64::{C64RuntimeKind, C128Model};
use emu198x_shell::variants::{FirmwareOverrides, resolve_firmware};

const ROMS: [&str; 4] = [
    "kernal-318020-05.bin",
    "basiclo-318018-04.bin",
    "basichi-318019-04.bin",
    "chargen-390059-01.bin",
];

#[test]
fn a_c128_finds_its_roms_beside_inside_or_next_to_the_c64s() {
    let root = std::env::temp_dir().join(format!("emu198x-c128-roms-{}", std::process::id()));
    for kept_in in [".", "c128", "../commodore-c128"] {
        let c64 = root
            .join(kept_in.replace(['/', '.'], "_"))
            .join("commodore-c64");
        std::fs::create_dir_all(&c64).expect("a C64 folder");
        let roms = c64.join(kept_in);
        std::fs::create_dir_all(&roms).expect("a C128 folder");
        for rom in ROMS {
            std::fs::write(roms.join(rom), []).expect("a ROM file");
        }

        let overrides = FirmwareOverrides {
            dir: Some(c64),
            ..FirmwareOverrides::default()
        };
        let found = resolve_firmware::<C64RuntimeKind>(C128Model::C128Pal.into(), &overrides)
            .unwrap_or_else(|err| panic!("{kept_in}: {err}"));
        for rom in ROMS {
            assert!(
                found.iter().any(|(_, path)| path.ends_with(Path::new(rom))),
                "{kept_in}: {rom}"
            );
        }
    }
    std::fs::remove_dir_all(&root).expect("remove the test folders");
}
