//! Postcard-encoded snapshot envelope for the C64 runtime.
//!
//! Splits the snapshot/restore plumbing out of `runtime.rs` so the
//! versioned envelope and the encode/decode machinery have one home.
//! `MachineCore::snapshot` and `MachineCore::restore` are thin
//! delegators that call into [`encode`] and [`decode`].

use emu198x_common_commodore_iec::IecBus;
use emu198x_shell::{MachineError, MachineTime};
use serde::{Deserialize, Serialize};

use crate::drives::IecDriveSnapshot;
use crate::runtime::C64FamilyRuntime;
use crate::user_port_joysticks::Adapter;
use crate::variants::C64FamilyMachine;

/// Version 25 adds the VIC-II's Phi1 byte and refresh counter (#1713).
///
/// Version 20: the 1571's and 1581's WD1770 carries its byte pacing, the
/// cycles between data bytes and the countdown to the next.
///
/// Version 19 preserves the 1541/1571 VIA timer 2 load phase (#1677).
///
/// Version 18 preserves the keyboard's mechanical SHIFT LOCK contact,
/// independently of ordinary left Shift and its different output contention.
///
/// Version 17 adds the VIC-II's last matrix and colour entries, which the
/// graphics sequencer keeps loading outside the display window (#1661).
///
/// Version 16 replaces the VIC-II's decoded cell and its carry with the
/// graphics sequencer's shift register, matrix and colour latches and its
/// XSCROLL and mode-bit pipes (#1660). Cells in the colour stage keep their
/// g-access and sprite pixels until the sequencer draws them.
///
/// Version 15 replaces the VIC-II's once-per-line XSCROLL latch with the
/// graphics sequencer's most recent load (#1620): the cell, the shift
/// register's carry before it and the XSCROLL it was loaded at. The cell
/// also records the colour its zero bits select.
///
/// Version 14 replaces the 6526's two-underflows-per-bit shift register with
/// the serial-port pipeline, CNT/SP pins and /PC strobe for #797 (in both
/// CIAs and any 1571 or 1581 drive): the SDR and shifter, the bit counter,
/// the `sdr_delay` line, the chip's own CNT/SP drive, the board's CNT/SP
/// input levels, the CNT edge pipeline to the timers, and the pending /PC.
///
/// Version 13 adds SID waveform-generator pipeline state for #1606: each
/// voice's OSC3 value, the 8580's one-cycle triangle/sawtooth stage, the
/// pulse level from last cycle's comparator, and the noise register's
/// two-cycle shift pipeline.
///
/// Version 12 adds the VIC-II's chip revision, which selects the colour
/// stage's first-dot rule: the NMOS 6567/6569 keep the old colour, the
/// HMOS-II 8562/8565 show the grey dot (stage 3a-D, #796).
///
/// Version 11 adds the VIC-II's two-tick colour stage: the two rendered cells
/// awaiting colour-register and border resolution, the colour-register write
/// since the last tick, and VICE's main border flip-flop with its two-tick
/// history (stage 3a-C).
///
/// Version 10 drops the VIC-II's geometric sprite-DMA flags, now derived from the
/// fetch chain, and adds the light-pen input level (stage 3a-B).
///
/// Version 9 adds SID state for #777: each voice's TEST-held noise-register
/// drift timer and latched (possibly floating) waveform DAC input, and the
/// decaying data-bus value that write-only reads return.
///
/// Version 8 replaces the fixture-specific forced-badline saved entry with the
/// live 12-bit C-data carry age and value. The carry can change the next
/// graphics fetch and therefore must survive arbitrary-cycle restore.
///
/// Version 7 adds the VIC-II's forced-badline C/V/G output-delay and bounded
/// C-data carry state so an arbitrary-cycle restore retains the two
/// already-pipelined idle cells and the displaced line-buffer entry.
///
/// Version 6 adds source-resolved VIC-II badline BA, sprite BA and c-access
/// state, plus the pending `$D011` write phase and far-edge badline DMA-window
/// marker. These make an arbitrary-cycle restore retain the exact externally
/// inspectable bus phase rather than recomputing it from the following cycle.
///
/// Version 5 adds the VIC-II's live BA-to-AEC delay counter. Without it, a
/// restore during the three-cycle bus handover could make the next matrix or
/// sprite access valid at the wrong Phi2 phase.
///
/// Version 24 adds each SID voice's envelope pipelines: the rate-counter
/// match, exponential step, level step and gate change on their way, and the
/// level ENV3 reads.
///
/// Version 23 adds each SID voice's envelope hold at zero: an attack step
/// from $FF wraps the counter to $00, where it stays until the gate falls
/// and rises again.
///
/// Version 22 adds each 1351 mouse's motion waiting for the next frame and
/// the counts it has let through this frame, and its counts become the
/// mouse's own, two pot steps each.
///
/// Version 21 adds the CMD SuperCPU: the machine carries the live board, and
/// the envelope its firmware and SuperRAM size, so a reset after a restore
/// fits it again.
///
/// Version 4 makes arbitrary mid-frame snapshots lossless by including the
/// live VIC-II sprite fetch/draw pipeline and SID samples queued since the last
/// frame boundary. Those fields were omitted from earlier machine snapshots.
///
/// Version 3 adds the runtime-level expansion bookkeeping — the inserted
/// cartridge image and the GeoRAM/REU sizes and 1351-mouse port — so a restored
/// snapshot re-attaches them on the next reset (previously those fields
/// defaulted to `None`, so a reset dropped the cartridge and expansions).
///
/// Version 2 moved from the fixed 1541-plus-1581 pair to a per-port array of
/// model-tagged drive snapshots (IEC devices 8–11), so a snapshot records
/// whichever drive the user chose on each port.
const SNAPSHOT_VERSION: u32 = 25;

/// Version 26 is version 25 followed by the user-port joystick adapter. C64
/// saves made up to 31 December 2026 use it while one is plugged in.
const ADAPTER_VERSION: u32 = 26;

/// Version 27 is version 25 followed by the adapter, if any, and the state the
/// machine keeps beside its own snapshot: for a C64, the paddle conversion in
/// progress (#2526).
///
/// An earlier C64 save loads with a conversion that assumes the port switch
/// and the paddles had not moved since it began, at most 512 cycles before.
const PADDLE_VERSION: u32 = 27;

/// Version 28 adds the REU transfer in progress to that state (#2526). Every
/// C64 save uses it.
///
/// Before it a transfer finished as soon as it started, so an earlier save
/// loads with none in progress.
///
/// A C128 had no such state, and its saves used version 28 because it could
/// now have disk drives. Its saves before that use version 25 and hold none.
pub(crate) const EXTRAS_VERSION: u32 = 28;

/// Version 29 is version 28 with a C128's C64 mode as that state (#2527):
/// whether it is in it, and the C64's ROMs. An earlier C128 save is in C128
/// mode.
///
/// Version 30 adds its control ports and the paddle conversion in progress. An
/// earlier one has nothing plugged in.
///
/// Version 31 adds its cartridge port. An earlier one has no cartridge.
///
/// Version 32 adds a C128 cartridge, with what is in its RAM, flash and EEPROM.
/// An earlier one has none.
///
/// Version 33 adds the ROM in its internal socket. An earlier one has the socket
/// empty.
///
/// Version 34 adds its tape deck and CAPS LOCK key. An earlier one has no tape
/// and the key up.
///
/// Version 35 adds the half of a 2 MHz cycle that a step can stop after. Every
/// C128 save uses it. Before it the 8502 always ran at 1 MHz, so an earlier one
/// is between cycles, and speeds up as it loads if `$D030` asks for 2 MHz.
pub(crate) const C128_FAST_VERSION: u32 = 35;

/// Version 36 is a C64's version 28 or a C128's version 35 with a 1571 on the
/// serial bus, whose time is now counted in 2 MHz clocks. A machine without one
/// is still saved as before. An earlier 1571 always ran at 1 MHz, so its counts
/// are doubled as it loads.
const DRIVE_1571_VERSION: u32 = 36;

/// Version 37 is a C128's version 36 followed by the GeoRAM or REU in its
/// cartridge port, with its RAM and any transfer in progress (#2527). A C128
/// without one is still saved as before. An earlier C128 had none.
pub(crate) const C128_EXPANSION_VERSION: u32 = 37;

/// How version 28 encodes having no transfer in progress.
const NO_TRANSFER: [u8; 3] = [0; 3];

/// Persistable C64 runtime envelope. Wraps the machine's chip snapshot with the
/// surrounding runtime context (model identifier, time, the live IEC bus state,
/// the per-port drive snapshots, when each drive was switched on, and the
/// expansion bookkeeping a reset rebuilds from).
///
/// Generic over the machine's own snapshot type, so a C64's envelope encodes
/// exactly as it did before the runtime hosted a second machine. Its profile id
/// keeps a C128's from being restored into a C64, and the C64's from a C128.
#[derive(Serialize, Deserialize)]
struct SnapshotEnvelopeV13<S> {
    version: u32,
    profile_id: String,
    time: MachineTime,
    machine: S,
    drives: [Option<IecDriveSnapshot>; 4],
    drive_cycle_accum: [u64; 4],
    iec_bus: IecBus,
    cartridge_image: Option<Vec<u8>>,
    georam_kb: Option<usize>,
    reu_kb: Option<usize>,
    mouse_1351_port: Option<u8>,
    supercpu: Option<(Vec<u8>, usize)>,
}

/// Encode a runtime as postcard bytes. Caller-side error type is
/// [`MachineError::InvalidSnapshot`] with the postcard reason.
pub(crate) fn encode<M: C64FamilyMachine>(
    runtime: &C64FamilyRuntime<M>,
) -> Result<Vec<u8>, MachineError> {
    let adapter = runtime.user_port_joysticks.as_ref();
    let extras = runtime.machine().snapshot_extras();
    let drives = runtime.drives_snapshot();
    let mut bytes = postcard::to_allocvec(&SnapshotEnvelopeV13 {
        version: if extras.is_some() {
            if let Some(version) = runtime.machine().newer_extras_version() {
                version
            } else if drives.iter().flatten().any(IecDriveSnapshot::is_1571) {
                DRIVE_1571_VERSION
            } else {
                M::extras_version()
            }
        } else if adapter.is_some() {
            ADAPTER_VERSION
        } else {
            SNAPSHOT_VERSION
        },
        profile_id: runtime.profile().profile_id.as_str().to_owned(),
        time: runtime.time(),
        machine: runtime.machine().snapshot_state(),
        drives,
        drive_cycle_accum: runtime.drive_cycle_accum_all(),
        iec_bus: runtime.iec_bus().clone(),
        cartridge_image: runtime.cartridge_image_bytes().map(<[u8]>::to_vec),
        georam_kb: runtime.georam_kb(),
        reu_kb: runtime.reu_kb(),
        mouse_1351_port: runtime.mouse_1351_port(),
        supercpu: runtime
            .supercpu_fitting()
            .map(|(rom, superram)| (rom.to_vec(), superram)),
    })
    .map_err(encode_failed)?;
    if let Some(extras) = extras {
        bytes = postcard::to_extend(&adapter, bytes).map_err(encode_failed)?;
        bytes.extend(extras);
    } else if let Some(adapter) = adapter {
        bytes = postcard::to_extend(adapter, bytes).map_err(encode_failed)?;
    }
    Ok(bytes)
}

fn encode_failed(reason: postcard::Error) -> MachineError {
    MachineError::InvalidSnapshot {
        reason: format!("encode failed: {reason}"),
    }
}

fn decode_failed(reason: postcard::Error) -> MachineError {
    MachineError::InvalidSnapshot {
        reason: format!("decode failed: {reason}"),
    }
}

/// Decode postcard bytes into a runtime. Validates the version and
/// the profile identifier; restores the machine state, the per-port
/// drives, the IEC bus, and the time stamp atomically.
pub(crate) fn decode<M: C64FamilyMachine>(
    runtime: &mut C64FamilyRuntime<M>,
    bytes: &[u8],
) -> Result<(), MachineError> {
    // Read the leading version varint before deserialising the versioned
    // payload. Nested VIC/SID schema changes can otherwise fail inside
    // postcard before the explicit version check explains the incompatibility.
    let (version, _) = postcard::take_from_bytes::<u32>(bytes).map_err(|reason| {
        MachineError::InvalidSnapshot {
            reason: format!("decode failed: {reason}"),
        }
    })?;
    let newest = M::extras_version();
    if !(SNAPSHOT_VERSION..=newest).contains(&version)
        && !(DRIVE_1571_VERSION..=C128_EXPANSION_VERSION).contains(&version)
    {
        return Err(MachineError::InvalidSnapshot {
            reason: format!(
                "unsupported snapshot version {version}; expected {SNAPSHOT_VERSION} to {newest}"
            ),
        });
    }

    let (mut snapshot, rest) = postcard::take_from_bytes::<SnapshotEnvelopeV13<M::Snapshot>>(bytes)
        .map_err(decode_failed)?;
    debug_assert_eq!(snapshot.version, version);
    let (adapter, extras) = match version {
        EXTRAS_VERSION..=C128_EXPANSION_VERSION => {
            postcard::take_from_bytes::<Option<Adapter>>(rest)
                .map(|(adapter, extras)| (adapter, Some(extras.to_vec())))
        }
        PADDLE_VERSION => postcard::take_from_bytes::<Option<Adapter>>(rest)
            .map(|(adapter, extras)| (adapter, Some([extras, &NO_TRANSFER].concat()))),
        ADAPTER_VERSION => postcard::from_bytes(rest).map(|adapter| (Some(adapter), None)),
        _ => Ok((None, None)),
    }
    .map_err(decode_failed)?;

    if snapshot.profile_id != runtime.profile().profile_id.as_str() {
        return Err(MachineError::InvalidSnapshot {
            reason: format!(
                "snapshot profile {} does not match runtime profile {}",
                snapshot.profile_id,
                runtime.profile().profile_id.as_str()
            ),
        });
    }

    if version < DRIVE_1571_VERSION {
        for (drive, since) in snapshot
            .drives
            .iter_mut()
            .zip(&mut snapshot.drive_cycle_accum)
        {
            if drive.as_ref().is_some_and(IecDriveSnapshot::is_1571) {
                *drive = drive.take().map(IecDriveSnapshot::with_2mhz_clocks);
                *since *= 2;
            }
        }
    }

    let had_no_drives = M::had_no_drives(extras.as_deref());
    let machine = runtime.machine_mut();
    match extras {
        Some(extras) => machine.restore_snapshot_with_extras(snapshot.machine, &extras),
        None => machine.restore_snapshot_state(snapshot.machine),
    }
    .map_err(|reason| MachineError::InvalidSnapshot { reason })?;
    if had_no_drives {
        runtime.restart_drives();
    } else {
        runtime
            .restore_drives(snapshot.drives)
            .map_err(|reason| MachineError::InvalidSnapshot { reason })?;
        runtime.set_iec_bus(snapshot.iec_bus);
        runtime.set_drive_cycle_accum_all(snapshot.drive_cycle_accum);
    }
    runtime.restore_expansions(
        snapshot.cartridge_image,
        snapshot.georam_kb,
        snapshot.reu_kb,
        snapshot.mouse_1351_port,
        snapshot.supercpu,
    );
    // The CIAs were saved with the levels it was driving.
    runtime.user_port_joysticks = adapter;
    runtime.set_time(snapshot.time);
    Ok(())
}

#[cfg(test)]
mod board_payload_tests {
    use super::*;
    use crate::{C64Runtime, C128Model, C128Runtime, Model};
    use emu198x_shell::MachineCore;
    #[test]
    fn matching_c64_header_cannot_hide_foreign_hardware_or_mutate_the_runtime() {
        for selected in Model::ALL {
            let mut runtime = C64Runtime::blank(selected);
            let before = runtime.snapshot().expect("before");
            for foreign in Model::ALL {
                if foreign == selected {
                    continue;
                }
                let other = C64Runtime::blank(foreign);
                let mut envelope: SnapshotEnvelopeV13<emu198x_common_commodore_c64::C64Snapshot> =
                    postcard::from_bytes(&before).expect("envelope");
                envelope.machine = other.machine().snapshot_state();
                envelope.time = MachineTime::new(1234);
                let forged = postcard::to_allocvec(&envelope).expect("forged");
                assert!(runtime.restore(&forged).is_err());
                assert!(runtime.snapshot().expect("unchanged") == before);
            }
        }
    }
    #[test]
    fn matching_c128_header_cannot_hide_foreign_hardware_or_mutate_the_runtime() {
        for selected in C128Model::ALL {
            let mut runtime = C128Runtime::blank(selected);
            let before = runtime.snapshot().expect("before");
            for foreign in C128Model::ALL {
                if foreign == selected {
                    continue;
                }
                let other = C128Runtime::blank(foreign);
                let mut envelope: SnapshotEnvelopeV13<emu198x_common_commodore_c128::C128> =
                    postcard::from_bytes(&before).expect("envelope");
                envelope.machine = other.machine().snapshot_state();
                envelope.time = MachineTime::new(1234);
                let forged = postcard::to_allocvec(&envelope).expect("forged");
                assert!(runtime.restore(&forged).is_err());
                assert!(runtime.snapshot().expect("unchanged") == before);
            }
        }
    }
}
