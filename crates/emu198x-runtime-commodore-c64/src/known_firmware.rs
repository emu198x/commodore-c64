//! The published dumps of the C64, C128 and disk drive firmware, by chip, size
//! and SHA-1.
//!
//! The names and checksums are those of MAME's ROM sets `c64`, `c128`, `c1541`,
//! `c1571` and `c1581`. `emu198x-shell` finds a chip by them whatever its file
//! is called, on its own or in a set's zip.

use emu198x_shell::{DumpPart, KnownFirmware};

/// The C64's own ROMs, newest revision first, then the drives'.
pub(crate) const C64: &[KnownFirmware] = &with_drives::<5, { 5 + DRIVES.len() }>([
    KnownFirmware::new(
        "commodore-c64-kernal-rom",
        &[DumpPart::whole(
            "901227-03.u4",
            0x2000,
            "1d503e56df85a62fee696e7618dc5b4e781df1bb",
        )],
    ),
    KnownFirmware::new(
        "commodore-c64-kernal-rom",
        &[DumpPart::whole(
            "901227-02.u4",
            0x2000,
            "0e2e4ee3f2d41f00bed72f9ab588b83e306fdb13",
        )],
    ),
    KnownFirmware::new(
        "commodore-c64-kernal-rom",
        &[DumpPart::whole(
            "901227-01.u4",
            0x2000,
            "87cc04d61fc748b82df09856847bb5c2754a2033",
        )],
    ),
    KnownFirmware::new(
        "commodore-c64-basic-rom",
        &[DumpPart::whole(
            "901226-01.u3",
            0x2000,
            "79015323128650c742a3694c9429aa91f355905e",
        )],
    ),
    KnownFirmware::new(
        "commodore-c64-character-rom",
        &[DumpPart::whole(
            "901225-01.u5",
            0x1000,
            "adc7c31e18c7c7413d54802ef2f4193da14711aa",
        )],
    ),
]);

/// The C128's own ROMs, revision 4 then revision 2, then the drives'. C64
/// mode's are the C64's, or the halves of the one chip a C128 has them in.
pub(crate) const C128: &[KnownFirmware] = &with_drives::<11, { 11 + DRIVES.len() }>([
    KnownFirmware::new(
        "commodore-c64-basic-rom",
        &[DumpPart::whole("251913-01.u32", 0x4000, C64_MODE_CHIP).slice(0, 0x2000)],
    ),
    KnownFirmware::new(
        "commodore-c64-kernal-rom",
        &[DumpPart::whole("251913-01.u32", 0x4000, C64_MODE_CHIP).slice(0x2000, 0x2000)],
    ),
    C64[3],
    C64[0],
    KnownFirmware::new(
        "commodore-c128-kernal-rom",
        &[DumpPart::whole(
            "318020-05.u35",
            0x4000,
            "ceb6e1a1bf7e08eb9cbc651afa29e26adccf38ab",
        )],
    ),
    KnownFirmware::new(
        "commodore-c128-basic-lo-rom",
        &[DumpPart::whole(
            "318018-04.u33",
            0x4000,
            "d53a7884404f7d18ebd60dd3080c8f8d71067441",
        )],
    ),
    KnownFirmware::new(
        "commodore-c128-basic-hi-rom",
        &[DumpPart::whole(
            "318019-04.u34",
            0x4000,
            "c4fb4a714e48a7bf6c28659de0302183a0e0d6c0",
        )],
    ),
    KnownFirmware::new(
        "commodore-c128-kernal-rom",
        &[DumpPart::whole(
            "318020-03.u35",
            0x4000,
            "e80ffbafae068cc0e42698ec5c5c39af46ac612a",
        )],
    ),
    KnownFirmware::new(
        "commodore-c128-basic-lo-rom",
        &[DumpPart::whole(
            "318018-02.u33",
            0x4000,
            "60e1491e1d5782e3cf109f518eb73427609badc6",
        )],
    ),
    KnownFirmware::new(
        "commodore-c128-basic-hi-rom",
        &[DumpPart::whole(
            "318019-02.u34",
            0x4000,
            "4d223883e866645328f86a904b221464682edc4f",
        )],
    ),
    KnownFirmware::new(
        "commodore-c128-character-rom",
        &[DumpPart::whole(
            "390059-01.u18",
            0x2000,
            "29ed066d513f2d5c09ff26d9166ba23c2afb2b3f",
        )],
    ),
]);

/// The C128's 16 KB ROM of C64 BASIC (901226-01) and KERNAL (901227-03).
const C64_MODE_CHIP: &str = "765372a0e16cbb0adf23a07b80f6b682b39fbf88";

/// The drives' DOS ROMs, newest revision first for each drive.
const DRIVES: [KnownFirmware; 11] = [
    KnownFirmware::new(
        "commodore-1541-dos-rom",
        &[DumpPart::whole(
            "251968-03.u4",
            0x4000,
            "d3b78c3dbac55f5199f33f3fe0036439811f7fb3",
        )],
    ),
    KnownFirmware::new(
        "commodore-1541-dos-rom",
        &[DumpPart::whole(
            "251968-02.ua2",
            0x4000,
            "38a7a489c7bbc8661cf63476bf1eb07b38b1c704",
        )],
    ),
    KnownFirmware::new(
        "commodore-1541-dos-rom",
        &[DumpPart::whole(
            "251968-01.ua2",
            0x4000,
            "8e893932de8cce244117fcea4c46b7c39c6a7765",
        )],
    ),
    KnownFirmware::new(
        "commodore-1541-dos-rom",
        &[
            DumpPart::whole(
                "325302-01.uab4",
                0x2000,
                "8e0547430135ba462525c224e76356bd3d430f11",
            ),
            DumpPart::whole(
                "901229-05 ae.uab5",
                0x2000,
                "f5d60777440829e46dc91285e662ba072acd2d8b",
            ),
        ],
    ),
    KnownFirmware::new(
        "commodore-1541-dos-rom",
        &[
            DumpPart::whole(
                "325302-01.uab4",
                0x2000,
                "8e0547430135ba462525c224e76356bd3d430f11",
            ),
            DumpPart::whole(
                "901229-03.uab5",
                0x2000,
                "03d17bd745066f1ead801c5183ac1d3af7809744",
            ),
        ],
    ),
    KnownFirmware::new(
        "commodore-1541-dos-rom",
        &[
            DumpPart::whole(
                "325302-01.uab4",
                0x2000,
                "8e0547430135ba462525c224e76356bd3d430f11",
            ),
            DumpPart::whole(
                "901229-02.uab5",
                0x2000,
                "91321142e226168b1139c30c83896933f317d000",
            ),
        ],
    ),
    KnownFirmware::new(
        "commodore-1541-dos-rom",
        &[
            DumpPart::whole(
                "325302-01.uab4",
                0x2000,
                "8e0547430135ba462525c224e76356bd3d430f11",
            ),
            DumpPart::whole(
                "901229-01.uab5",
                0x2000,
                "7a1054c6156b51c25410caec0f609efb079d3a77",
            ),
        ],
    ),
    KnownFirmware::new(
        "commodore-1571-dos-rom",
        &[DumpPart::whole(
            "310654-05.u2",
            0x8000,
            "f1be619c106641a685f6609e4d43d6fc9eac1e70",
        )],
    ),
    KnownFirmware::new(
        "commodore-1571-dos-rom",
        &[DumpPart::whole(
            "310654-03.u2",
            0x8000,
            "e649ef4419d65829d2afd65e07d31f3ce147d6eb",
        )],
    ),
    KnownFirmware::new(
        "commodore-1581-dos-rom",
        &[DumpPart::whole(
            "318045-02.u2",
            0x8000,
            "01228eae6f066bd9b7b2b6a7fa3f667e41dad393",
        )],
    ),
    KnownFirmware::new(
        "commodore-1581-dos-rom",
        &[DumpPart::whole(
            "318045-01.u2",
            0x8000,
            "3fc088349ab83e8f5948b7670c866a3c954e6164",
        )],
    ),
];

/// `own` followed by [`DRIVES`].
const fn with_drives<const OWN: usize, const ALL: usize>(
    own: [KnownFirmware; OWN],
) -> [KnownFirmware; ALL] {
    let mut all = [DRIVES[0]; ALL];
    let mut at = 0;
    while at < ALL {
        all[at] = if at < OWN { own[at] } else { DRIVES[at - OWN] };
        at += 1;
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{C64Variant, C128Model, Model};

    #[test]
    fn every_dump_is_for_an_image_its_model_takes() {
        for (variant, known) in [
            (C64Variant::C64(Model::C64PalBreadbin), C64),
            (C64Variant::C128(C128Model::C128Pal), C128),
        ] {
            let sources = variant.firmware_sources();
            for entry in known {
                assert!(
                    sources.iter().any(|source| source.id == entry.id),
                    "{}",
                    entry.id
                );
                let size = match entry.id {
                    "commodore-c64-character-rom" => 0x1000,
                    "commodore-c64-kernal-rom"
                    | "commodore-c64-basic-rom"
                    | "commodore-c128-character-rom" => 0x2000,
                    "commodore-1571-dos-rom" | "commodore-1581-dos-rom" => 0x8000,
                    _ => 0x4000,
                };
                assert_eq!(entry.image_size(), size, "{}", entry.id);
                for part in entry.parts {
                    assert_eq!(part.sha1.len(), 40, "{}", part.chip);
                }
            }
        }
    }
}
