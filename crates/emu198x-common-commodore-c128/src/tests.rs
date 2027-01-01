//! Machine-level tests on made-up ROMs; the real ROMs boot in `tests/`.

use super::*;

/// A ROM set whose Z80 BIOS hands the bus to the 8502, and whose KERNAL
/// stores `$42` at `$0400` and spins.
fn handover_roms() -> (Vec<u8>, Vec<u8>, Vec<u8>, Vec<u8>) {
    let mut kernal = vec![0xEA; 0x4000];
    // Z80 BIOS, at the KERNAL ROM's second 4 KB: LD BC,$D505; LD A,1;
    // OUT (C),A; then spin.
    kernal[0x1000..0x1009].copy_from_slice(&[0x01, 0x05, 0xD5, 0x3E, 0x01, 0xED, 0x79, 0x18, 0xFE]);
    // KERNAL at $E000: LDA #$42; STA $0400; JMP $E005.
    kernal[0x2000..0x2008].copy_from_slice(&[0xA9, 0x42, 0x8D, 0x00, 0x04, 0x4C, 0x05, 0xE0]);
    kernal[0x3FFC] = 0x00;
    kernal[0x3FFD] = 0xE0;
    (kernal, vec![0; 0x4000], vec![0; 0x4000], vec![0; 0x2000])
}

fn machine(roms: &(Vec<u8>, Vec<u8>, Vec<u8>, Vec<u8>)) -> C128 {
    C128::new(&C128Roms {
        kernal: &roms.0,
        basic_lo: &roms.1,
        basic_hi: &roms.2,
        chargen: &roms.3,
    })
    .expect("ROMs")
}

#[test]
fn the_z80_boots_first_and_hands_the_bus_to_the_8502() {
    let mut c128 = machine(&handover_roms());
    assert!(!c128.running_8502(), "the Z80 has the bus at power-on");
    for _ in 0..200 {
        c128.tick();
    }
    assert!(c128.running_8502(), "the BIOS's OUT to $D505 hands it over");
    for _ in 0..200 {
        c128.tick();
    }
    assert_eq!(c128.ram(0x0400), 0x42, "the 8502 ran from its reset vector");
}

#[test]
fn a_rom_of_the_wrong_size_is_refused() {
    let mut roms = handover_roms();
    roms.0.truncate(0x2000);
    let err = C128::new(&C128Roms {
        kernal: &roms.0,
        basic_lo: &roms.1,
        basic_hi: &roms.2,
        chargen: &roms.3,
    })
    .err();
    assert_eq!(
        err,
        Some(RomError::WrongSize {
            name: "KERNAL",
            got: 0x2000,
            expected: 0x4000
        })
    );
}

#[test]
fn the_port_selects_colour_ram_banks_and_hides_the_character_rom() {
    let mut c128 = machine(&handover_roms());
    c128.memory.port_direction = 0x07;
    c128.memory.port_data = 0x00; // CPU bank 1, VIC bank 1, character ROM on
    c128.write_colour(0x10, 0x05);
    assert_eq!(c128.memory.colour[0x410], 0x05);
    assert_eq!(c128.memory.read_colour(0x10), 0x05);
    assert!(c128.memory.is_character_rom(0x1000));
    c128.memory.port_data = 0x04;
    assert!(!c128.memory.is_character_rom(0x1000));
}

#[test]
fn screen_codes_read_as_text() {
    assert_eq!(screen_code_char(0x12), 'R');
    assert_eq!(screen_code_char(0x2E), '.');
    assert_eq!(screen_code_char(0x37), '7');
}

#[test]
fn a_snapshot_mid_boot_resumes_in_lockstep() {
    let mut c128 = machine(&handover_roms());
    for _ in 0..37 {
        c128.tick(); // part-way through a Z80 instruction
    }
    let bytes = postcard::to_allocvec(&c128).expect("encode");
    let mut restored: C128 = postcard::from_bytes(&bytes).expect("decode");
    restored.finish_restore();
    for _ in 0..400 {
        c128.tick();
        restored.tick();
    }
    assert!(restored.running_8502());
    assert_eq!(restored.ram(0x0400), 0x42);
    assert_eq!(
        postcard::to_allocvec(&restored).expect("encode"),
        postcard::to_allocvec(&c128).expect("encode"),
        "the two machines ran identically"
    );
}

#[test]
fn an_ntsc_machine_runs_263_lines_of_65_cycles() {
    let roms = handover_roms();
    let mut c128 = C128::with_model(
        &C128Roms {
            kernal: &roms.0,
            basic_lo: &roms.1,
            basic_hi: &roms.2,
            chargen: &roms.3,
        },
        C128Model::Ntsc,
    )
    .expect("ROMs");
    assert_eq!(c128.model(), C128Model::Ntsc);
    assert_eq!(c128.timing(), C128Model::Ntsc.timing());
    c128.run_frame();
    assert_eq!(c128.run_frame(), 263 * 65);
    let mut pal = machine(&roms);
    pal.run_frame();
    assert_eq!(pal.run_frame(), 312 * 63);
}

#[test]
fn a_poke_lands_in_ram_under_io_without_touching_the_chips() {
    let mut c128 = machine(&handover_roms());
    let border = c128.vic_register(0x20);
    c128.poke(0xD020, border ^ 0x0F);
    assert_eq!(c128.vic_register(0x20), border, "the VIC never saw it");
    assert_eq!(c128.ram(0xD020), border ^ 0x0F, "the RAM underneath did");
    c128.poke(0x2000, 0x99);
    assert_eq!(c128.peek(0x2000), 0x99);
}

#[test]
fn a_basic_prg_moves_the_end_of_text_pointer() {
    let mut c128 = machine(&handover_roms());
    assert_eq!(c128.load_prg(&[0x01, 0x1C, 0xAA, 0xBB, 0xCC]), Ok(0x1C01));
    assert_eq!(c128.ram(0x1C01), 0xAA);
    assert_eq!(c128.ram(0x1C03), 0xCC);
    assert_eq!(
        (c128.ram(0x1210), c128.ram(0x1211)),
        (0x04, 0x1C),
        "end of text at $1C04"
    );
    assert_eq!(c128.load_prg(&[0x00, 0xC0, 0x01]), Ok(0xC000));
    assert_eq!(c128.ram(0x1210), 0x04, "not BASIC text, so untouched");
    assert!(c128.load_prg(&[0x01]).is_err());
    assert!(c128.load_prg(&[0xFF, 0xFF, 1, 2]).is_err());
}

#[test]
fn a_step_runs_one_8502_instruction() {
    let mut c128 = machine(&handover_roms());
    for _ in 0..400 {
        c128.tick();
    }
    assert!(c128.running_8502());
    let pc = c128.cpu().regs.pc;
    let cycles = c128.step_instruction();
    assert!((2..=8).contains(&cycles), "{cycles} cycles");
    assert_ne!(c128.cpu().regs.pc, pc);
    c128.cpu_mut().regs.a = 0x5A;
    assert_eq!(c128.cpu().regs.a, 0x5A);
    assert_eq!(c128.vic().raster_line(), c128.raster_line());
    assert_eq!(c128.vic().raster_cycle(), c128.cycle_in_line());
    assert_eq!(c128.audio_sample_rate(), 48_000);
    assert_eq!(c128.cia1().ddr_a(), c128.cia1().ddr_a());
    assert_eq!(c128.cia2().ddr_a(), c128.cia2().ddr_a());
}

/// A bus with a drive 8 that is holding DATA low, as one does to answer ATN.
fn bus_with_a_drive_holding_data() -> IecBus {
    let mut bus = IecBus::new();
    bus.write_drive_port_b(8, 0xF7);
    bus
}

#[test]
fn the_8502_drives_the_serial_bus_and_reads_it_back() {
    let mut roms = handover_roms();
    // KERNAL: LDA #$3F; STA $DD02; LDA #$08; STA $DD00 (ATN low);
    // LDA $DD00; STA $0400; spin.
    let program = [
        0xA9, 0x3F, 0x8D, 0x02, 0xDD, 0xA9, 0x08, 0x8D, 0x00, 0xDD, 0xAD, 0x00, 0xDD, 0x8D, 0x00,
        0x04, 0x4C, 0x10, 0xE0,
    ];
    roms.0[0x2000..0x2000 + program.len()].copy_from_slice(&program);
    for (mut bus, lines, what) in [
        (IecBus::new(), 0xC0, "CLK and DATA high"),
        (bus_with_a_drive_holding_data(), 0x40, "DATA held low"),
    ] {
        let mut c128 = machine(&roms);
        assert!(bus.drive_atn_high());
        for _ in 0..500 {
            c128.tick_with_iec_bus(&mut bus);
        }
        assert!(!bus.drive_atn_high(), "PA3 pulls ATN low");
        assert_eq!(c128.ram(0x0400) & 0xC0, lines, "{what}");
    }
}

#[test]
fn pins_that_are_still_inputs_leave_the_serial_bus_alone() {
    // The KERNAL sets the data register before the direction register, and a
    // drive would take a short pull on ATN for a command.
    let mut c128 = machine(&handover_roms());
    let mut bus = IecBus::new();
    c128.io_write(0xDD02, 0x00);
    c128.io_write(0xDD00, 0x38);
    c128.sync_iec_bus(&mut bus);
    assert!(bus.drive_atn_high());
    assert_eq!(bus.cpu_port() & 0xC0, 0xC0);
}

#[test]
fn syncing_puts_a_restored_machine_back_on_a_fresh_bus() {
    let mut c128 = machine(&handover_roms());
    c128.io_write(0xDD02, 0x3F);
    c128.io_write(0xDD00, 0x08);
    let mut bus = bus_with_a_drive_holding_data();
    c128.sync_iec_bus(&mut bus);
    assert!(!bus.drive_atn_high());
    assert_eq!(c128.cia2.pa_in & 0xC0, 0x40);
    let synced = bus.clone();
    c128.sync_iec_bus(&mut bus);
    assert_eq!(bus, synced, "syncing again changes nothing");
}

#[test]
fn only_cycles_that_can_reach_the_serial_bus_need_the_drives() {
    let mut c128 = machine(&handover_roms());
    assert!(c128.needs_serial_bus(), "the Z80 may reach it at any time");
    for _ in 0..400 {
        c128.tick();
    }
    assert!(c128.running_8502());
    c128.cpu.addr = 0xE005;
    assert!(!c128.needs_serial_bus());
    c128.cpu.addr = 0xDD00;
    assert!(c128.needs_serial_bus());
    c128.cpu.addr = 0xE005;
    while !c128.tick() {
        assert!(c128.cpu.addr < 0xDD00 || c128.cpu.addr > 0xDDFF);
    }
    let mut before = false;
    loop {
        let needed = c128.needs_serial_bus();
        if c128.tick() {
            assert!(needed, "the drives catch up before a frame is shown");
            break;
        }
        before |= needed;
    }
    assert!(!before, "and not before that");
}

#[test]
fn port_pins_without_a_pull_up_read_low_as_inputs() {
    let mut c128 = machine(&handover_roms());
    assert_eq!(c128.peek(1), 0x57, "all inputs at power-on");
    // As both KERNALs set it up. Only CAPS LOCK is an input with a pull-up.
    c128.memory.port_direction = 0x2F;
    c128.memory.port_data = 0x37;
    assert_eq!(c128.peek(1), 0x77);
}

/// Like [`handover_roms`], but the Z80 BIOS sets MCR bit 6 as well, as the
/// real one does for the Commodore key or a C64 cartridge.
fn c64_mode_machine() -> C128 {
    let mut roms = handover_roms();
    roms.0[0x1004] = 0xF1;
    roms.3[..0x1000].fill(0x64);
    roms.3[0x1000..].fill(0x28);
    let mut c128 = machine(&roms);
    let mut kernal = vec![0xEE; 0x2000];
    kernal[..3].copy_from_slice(&[0x4C, 0x00, 0xE0]);
    kernal[0x1FFC..0x1FFE].copy_from_slice(&[0x00, 0xE0]);
    c128.set_c64_mode(C64Mode::with_roms(&[0xBB; 0x2000], &kernal).expect("ROMs"))
        .expect("ROMs");
    assert!(!c128.c64_mode().active());
    assert_eq!(c128.memory.char_rom(0), 0x28, "the C128's characters");
    for _ in 0..400 {
        c128.tick();
    }
    assert!(c128.c64_mode().active());
    c128
}

fn set_port(c128: &mut C128, value: u8) {
    c128.write_8502(0, 0x2F);
    c128.write_8502(1, value);
}

#[test]
fn c64_mode_has_the_c64s_memory_map() {
    let mut c128 = c64_mode_machine();
    for addr in [0x4000, 0x8000, 0xA000, 0xC000, 0xD000, 0xE100, 0xFF00] {
        c128.ram_write(addr, 0x11);
    }
    set_port(&mut c128, 0x37);
    for (addr, value) in [
        (0x4000, 0x11),
        (0x8000, 0x11),
        (0xA000, 0xBB),
        (0xC000, 0x11),
        (0xE100, 0xEE),
        (0xFF00, 0xEE),
    ] {
        assert_eq!(c128.peek(addr), value, "${addr:04X}");
    }
    // A write to $FF00-$FF04 is an ordinary one, to the RAM under the KERNAL.
    c128.write_8502(0xFF00, 0x3F);
    assert_eq!(c128.peek(0xA000), 0xBB);
    assert_eq!(c128.ram(0xFF00), 0x3F);
    set_port(&mut c128, 0x33);
    assert_eq!(c128.peek(0xD000), 0x64, "the C64's characters");
    set_port(&mut c128, 0x30);
    for addr in [0xA000, 0xD000, 0xE100] {
        assert_eq!(c128.peek(addr), 0x11, "${addr:04X}");
    }
}

#[test]
fn only_a_reset_leaves_c64_mode() {
    let mut c128 = c64_mode_machine();
    set_port(&mut c128, 0x37);
    // The MMU is not there to be read or written.
    for reg in 0..=0xFF {
        let addr = 0xD500 + reg;
        assert_eq!(c128.read_8502(addr), c128.vic.phi1_data());
        c128.write_8502(addr, 0xB0);
    }
    assert!(c128.c64_mode().active());
    assert!(c128.running_8502(), "and the Z80 does not come back");
    assert_eq!(c128.peek(0xA000), 0xBB);
    let after = c128.c64_mode().after_reset();
    assert!(!after.active());
    assert!(after.has_roms());
}

/// Port bits 0-2 bank the colour RAM and the VIC's characters in C128 mode. In
/// C64 mode they are the C64's LORAM, HIRAM and CHAREN and do neither.
#[test]
fn c64_mode_has_one_colour_bank_and_characters_in_vic_banks_0_and_2() {
    let mut c128 = c64_mode_machine();
    c128.memory.colour[0x10] = 0x05;
    c128.memory.colour[0x410] = 0x0A;
    for port in 0x30..=0x37 {
        set_port(&mut c128, port);
        assert_eq!(c128.memory.read_colour(0x10), 0x05, "port ${port:02X}");
        for bank in 0..4u16 {
            assert_eq!(
                c128.memory.is_character_rom((bank << 14) | 0x1000),
                bank == 0 || bank == 2,
                "port ${port:02X}, bank {bank}"
            );
        }
        assert_eq!(c128.memory.read_vram(0x1000), 0x64);
    }
    set_port(&mut c128, 0x35);
    c128.write_8502(0xD811, 0x07);
    assert_eq!(c128.memory.colour[0x11], 0x07);
}

/// The configuration register's RAM bank holds in C64 mode, and nothing there
/// can change it.
#[test]
fn c64_mode_keeps_the_ram_bank_it_was_entered_with() {
    let mut c128 = machine(&handover_roms());
    c128.io_write(0xD500, 0x40);
    c128.io_write(0xD505, 0xF7);
    set_port(&mut c128, 0x37);
    c128.write_8502(0x2000, 0x99);
    assert_eq!(c128.ram(0x1_2000), 0x99);
    c128.write_8502(0xD500, 0x00);
    assert_eq!(c128.peek(0x2000), 0x99);
}

#[test]
fn a_prg_in_c64_mode_moves_basic_v2s_pointer() {
    let mut c128 = c64_mode_machine();
    let prg = [0x01, 0x08, 0x07, 0x08, 0x0A, 0x00, 0x80, 0x00, 0x00, 0x00];
    let before = c128.ram(0x1210);
    assert_eq!(c128.load_prg(&prg), Ok(0x0801));
    assert_eq!([c128.ram(0x2D), c128.ram(0x2E)], [0x09, 0x08]);
    assert_eq!(c128.ram(0x1210), before, "BASIC 7.0's is left alone");
}

/// A machine whose 8502 has the bus and spins, with CIA 1 set up as the
/// KERNAL leaves it: port A drives the keyboard, port B reads it.
fn machine_with_ports() -> C128 {
    let mut c128 = machine(&handover_roms());
    for _ in 0..400 {
        c128.tick();
    }
    assert!(c128.running_8502());
    c128.io_write(0xDC02, 0xFF);
    c128.io_write(0xDC03, 0x00);
    c128.io_write(0xDC00, 0xFF);
    c128
}

#[test]
fn both_joysticks_pull_their_own_cia_1_port() {
    let mut c128 = machine_with_ports();
    for (port, address) in [(1, 0xDC01), (2, 0xDC00)] {
        assert_eq!(c128.io_read(address), 0xFF);
        for (bit, control) in ["up", "down", "left", "right", "fire"].iter().enumerate() {
            assert!(
                c128.control_ports_mut()
                    .set_joystick_control(port, control, true)
            );
            assert_eq!(c128.io_read(address), !(1 << bit), "port {port} {control}");
            c128.control_ports_mut()
                .set_joystick_control(port, control, false);
        }
    }
}

#[test]
fn the_sid_reads_the_paddles_cia_1_selects() {
    let mut c128 = machine_with_ports();
    for (port, x, y) in [(1, 0xC8, 0x20), (2, 0x90, 0x44)] {
        c128.control_ports_mut().set_paddle(port, 0, x);
        c128.control_ports_mut().set_paddle(port, 1, y);
    }
    for (select, expected) in [
        (0x40, (0xC8, 0x20)),
        (0x80, (0x90, 0x44)),
        (0x00, (0xFF, 0xFF)),
    ] {
        c128.io_write(0xDC00, select);
        for _ in 0..1024 {
            c128.tick();
        }
        assert_eq!((c128.io_read(0xD419), c128.io_read(0xD41A)), expected);
    }
}

/// Fire on port 1 shares its line with the light pen.
#[test]
fn the_light_pen_line_latches_the_beam() {
    let mut c128 = machine_with_ports();
    while c128.raster_line() != 100 {
        c128.tick();
    }
    c128.control_ports_mut()
        .set_joystick_control(1, "fire", true);
    c128.tick();
    c128.tick();
    assert_eq!(c128.vic_register(0x14), 100);
}

/// A machine whose KERNAL spins, with an NMI handler that counts at `$0481`,
/// which powers on at 0.
fn machine_counting_nmis() -> C128 {
    let mut roms = handover_roms();
    // $E100: INC $0481; RTI.
    roms.0[0x2100..0x2104].copy_from_slice(&[0xEE, 0x81, 0x04, 0x40]);
    roms.0[0x3FFA] = 0x00;
    roms.0[0x3FFB] = 0xE1;
    machine(&roms)
}

#[test]
fn restore_interrupts_the_8502_once_a_press() {
    let mut c128 = machine_counting_nmis();
    for _ in 0..400 {
        c128.tick();
    }
    for press in 1..=3 {
        c128.set_restore(true);
        c128.run_frame();
        c128.run_frame();
        assert_eq!(c128.ram(0x0481), press, "held down it is one interrupt");
        c128.set_restore(false);
        c128.run_frame();
        c128.run_frame();
        assert_eq!(c128.ram(0x0481), press);
    }
}

#[test]
fn a_new_machine_after_a_reset_has_the_same_things_plugged_in() {
    let mut before = machine_with_ports();
    before.control_ports_mut().attach_mouse_1351(1);
    before
        .control_ports_mut()
        .set_joystick_control(2, "left", true);
    before.set_restore(true);
    let mut after = machine_counting_nmis();
    after.keep_keys(&before);
    assert_eq!(after.port_state().ports, before.port_state().ports);
    after.run_frame();
    after.run_frame();
    assert_eq!(after.ram(0x0481), 0, "RESTORE held through it does nothing");
}

/// A `.crt` image of an unbanked cartridge: its lines (0 is pulled low), and
/// 8 KB chips of one byte each at the addresses given.
fn crt(exrom: u8, game: u8, chips: &[(u16, u8)]) -> Vec<u8> {
    let mut crt = b"C64 CARTRIDGE   \0\0\0\x40\x01\0\0\0".to_vec();
    crt.extend([exrom, game]);
    crt.resize(0x40, 0);
    for &(address, fill) in chips {
        crt.extend(b"CHIP\0\0\x20\x10\0\0\0\0");
        crt.extend(address.to_be_bytes());
        crt.extend([0x20, 0x00]);
        crt.extend([fill; 0x2000]);
    }
    crt
}

#[test]
fn the_mmu_senses_the_cartridge_lines() {
    let mut c128 = machine(&handover_roms());
    assert_eq!(c128.io_read(0xD505) & 0x30, 0x30);
    for (exrom, game) in [(0, 1), (0, 0), (1, 0)] {
        c128.cartridge_port_mut()
            .insert_crt(&crt(exrom, game, &[(0x8000, 1), (0xE000, 2)]))
            .expect("cartridge");
        let sensed = exrom << 5 | game << 4;
        assert_eq!(c128.io_read(0xD505) & 0x30, sensed);
        assert_eq!(c128.peek(0xD505) & 0x30, sensed);
        assert_eq!(c128.peek(0x8000), 0, "C128 mode does not map it");
    }
    c128.cartridge_port_mut().remove();
    assert_eq!(c128.io_read(0xD505) & 0x30, 0x30);
}

#[test]
fn c64_mode_maps_a_cartridge_as_the_c64_does() {
    let mut c128 = c64_mode_machine();
    let seen = |c128: &C128| [0x8000, 0xA000, 0xE003].map(|addr| c128.peek(addr));
    let chips = [(0x8000, 0x11), (0xA000, 0x22)];
    c128.cartridge_port_mut()
        .insert_crt(&crt(0, 1, &chips[..1]))
        .expect("8K");
    set_port(&mut c128, 0x37);
    assert_eq!(seen(&c128), [0x11, 0xBB, 0xEE]);
    c128.write_8502(0x8000, 0x99);
    set_port(&mut c128, 0x36);
    assert_eq!(seen(&c128)[0], 0x99, "the RAM under it took the write");

    c128.cartridge_port_mut()
        .insert_crt(&crt(0, 0, &chips))
        .expect("16K");
    set_port(&mut c128, 0x37);
    assert_eq!(seen(&c128), [0x11, 0x22, 0xEE]);
    assert!(c128.memory.is_character_rom(0x1000));

    c128.cartridge_port_mut()
        .insert_crt(&crt(1, 0, &[(0x8000, 0x11), (0xE000, 0x33)]))
        .expect("Ultimax");
    set_port(&mut c128, 0x30);
    // Nothing answers at $A000, so the 8502 sees what the VIC last fetched.
    assert_eq!(seen(&c128), [0x11, c128.vic.phi1_data(), 0x33]);
    assert!(!c128.memory.is_character_rom(0x1000));
    assert_eq!(c128.memory.read_vram(0x3000), 0x33, "the VIC sees ROMH");
}

/// An Ultimax cartridge in C64 mode, and two sets of addresses whose RAM it
/// hides: where nothing is connected, and where its own ROM is.
fn ultimax_machine() -> C128 {
    let mut c128 = c64_mode_machine();
    c128.cartridge_port_mut()
        .insert_crt(&crt(1, 0, &[(0x8000, 0x80), (0xE000, 0x80)]))
        .expect("Ultimax");
    c128
}

const ULTIMAX_HOLES: [u16; 8] = [
    0x1000, 0x3FFF, 0x4000, 0x7FFF, 0xA000, 0xBFFF, 0xC000, 0xCFFF,
];
const ULTIMAX_ROM: [u16; 4] = [0x8000, 0x9FFF, 0xE000, 0xFFFF];

#[test]
fn ultimax_mode_reads_the_phi1_byte_where_nothing_is_connected() {
    let mut c128 = ultimax_machine();
    for addr in ULTIMAX_HOLES.into_iter().chain([0x0FFF]) {
        c128.ram_write(addr, 0x42);
    }
    // Sprite pointers, which the VIC fetches from RAM on every line.
    for addr in 0x03F8..0x0400 {
        c128.ram_write(addr, addr as u8);
    }
    let mut seen = std::collections::BTreeSet::new();
    for _ in 0..63 {
        c128.tick();
        let phi1 = c128.vic.phi1_data();
        seen.insert(phi1);
        for addr in ULTIMAX_HOLES {
            assert_eq!(c128.read_8502(addr), phi1, "${addr:04X}");
            assert_eq!(c128.peek(addr), phi1, "${addr:04X}");
            assert_eq!(c128.dma_peek(addr), phi1, "${addr:04X}");
        }
        assert_eq!(c128.read_8502(0x0FFF), 0x42);
    }
    assert!(seen.len() > 8 && !seen.contains(&0x42), "{seen:?}");
}

#[test]
fn ultimax_mode_writes_reach_only_the_first_4_kb_of_ram() {
    let mut c128 = ultimax_machine();
    let hidden = ULTIMAX_HOLES.into_iter().chain(ULTIMAX_ROM);
    for addr in hidden.chain([0x0002, 0x0FFF]) {
        c128.ram_write(addr, 0x42);
        c128.write_8502(addr, 0x99);
        let write = if addr < 0x1000 { 0x99 } else { 0x42 };
        assert_eq!(c128.ram_read(addr), write, "${addr:04X}");
        // A debugger still reaches the RAM the cartridge hides.
        c128.poke(addr, 0x77);
        assert_eq!(c128.ram_read(addr), 0x77, "${addr:04X}");
    }
    c128.cartridge_port_mut().remove();
    set_port(&mut c128, 0x37);
    c128.write_8502(0xC000, 0x99);
    assert_eq!(c128.read_8502(0xC000), 0x99);
    assert_eq!(c128.read_8502(0x1000), 0x77);
}

#[test]
fn ultimax_mode_keeps_the_io_chips_whatever_the_port_holds() {
    let mut c128 = ultimax_machine();
    for port in 0x30..=0x37 {
        set_port(&mut c128, port);
        c128.ram_write(0xD020, 0x42);
        c128.write_8502(0xD020, port & 7);
        assert_eq!(c128.read_8502(0xD020) & 0x0F, port & 7, "port ${port:02X}");
        assert_eq!(c128.ram_read(0xD020), 0x42, "port ${port:02X}");
    }
}

/// At 2 MHz as well, where most accesses are in the first half of the cycle.
#[test]
fn ultimax_mode_hides_the_ram_at_2_mhz() {
    // LDA #1  STA $D030  then LDA $C000  STA $0400,X  STA $C001  INX  and loop.
    let program = [
        0xA9, 0x01, 0x8D, 0x30, 0xD0, 0xAD, 0x00, 0xC0, 0x9D, 0x00, 0x04, 0x8D, 0x01, 0xC0, 0xE8,
        0x4C, 0x05, 0xE0,
    ];
    let mut image = crt(1, 0, &[(0xE000, 0xEA)]);
    let rom = image.len() - 0x2000;
    image[rom..rom + program.len()].copy_from_slice(&program);
    let mut c128 = c64_mode_machine();
    // The KERNAL here is a loop at $E000, where the cartridge takes over.
    c128.step_instruction();
    c128.cartridge_port_mut()
        .insert_crt(&image)
        .expect("Ultimax");
    c128.ram_write(0xC000, 0x42);
    c128.ram_write(0xC001, 0x42);
    // The screen holds the seed too, so that the loop must overwrite it.
    for addr in 0x0400..0x0500 {
        c128.ram_write(addr, 0x42);
    }
    for _ in 0..3 {
        c128.run_frame();
    }
    assert!(c128.vic.fast_mode());
    assert!((0x0400..0x0500).all(|addr| c128.ram_read(addr) != 0x42));
    assert_eq!(c128.ram_read(0xC001), 0x42);
}

/// The lines mean nothing to the 8502 in C128 mode, whose MMU maps its memory.
#[test]
fn an_ultimax_cartridge_hides_no_ram_in_c128_mode() {
    let mut c128 = machine(&handover_roms());
    c128.cartridge_port_mut()
        .insert_crt(&crt(1, 0, &[(0x8000, 0x80), (0xE000, 0x80)]))
        .expect("Ultimax");
    c128.write_8502(0x2000, 0x99);
    assert_eq!(c128.read_8502(0x2000), 0x99);
}

/// A machine whose 8502 runs `program` from `$E000` with the display on, a few
/// frames after it starts. Programs end in a loop.
fn running(program: &[u8]) -> C128 {
    let mut roms = handover_roms();
    // LDA #$1B  STA $D011 turns the display on, so that the VIC has badlines.
    let program = [&[0xA9, 0x1B, 0x8D, 0x11, 0xD0], program].concat();
    roms.0[0x2000..0x2000 + program.len()].copy_from_slice(&program);
    let mut c128 = machine(&roms);
    for _ in 0..3 {
        c128.run_frame();
    }
    assert!(c128.running_8502());
    c128
}

/// LDA #speed  STA $D030.
const fn speed(fast: bool) -> [u8; 5] {
    [0xA9, fast as u8, 0x8D, 0x30, 0xD0]
}

/// The 8502 accesses in one frame.
fn accesses(c128: &mut C128) -> u64 {
    let before = c128.cpu().total_cycles;
    c128.run_frame();
    c128.cpu().total_cycles - before
}

#[test]
fn at_2_mhz_only_memory_refresh_slows_the_8502() {
    // JMP to itself, after the ten bytes before it.
    let spin = |fast| [&speed(fast)[..], &[0x4C, 0x0A, 0xE0]].concat();
    // A badline stops the 8502 for 43 cycles at 1 MHz.
    assert_eq!(accesses(&mut running(&spin(false))), 312 * 63 - 25 * 43);
    // Two accesses a cycle, less the five refresh cycles of each line.
    assert_eq!(accesses(&mut running(&spin(true))), 312 * (2 * 63 - 5));
}

#[test]
fn an_io_access_at_2_mhz_waits_for_the_second_half_of_the_cycle() {
    // LDA $D020  JMP back to it: seven accesses, the fourth at the VIC. At
    // 2 MHz the next pass starts half a cycle later than it could, so that the
    // VIC is always read in the second half.
    let mut c128 = running(&[&speed(true)[..], &[0xAD, 0x20, 0xD0, 0x4C, 0x0A, 0xE0]].concat());
    while c128.cpu().regs.pc != 0xE00A || !(20..40).contains(&c128.cycle_in_line()) {
        c128.step_instruction();
    }
    for _ in 0..3 {
        c128.step_instruction();
        c128.step_instruction();
    }
    let (start, before) = (c128.phi2_cycles(), c128.cpu().total_cycles);
    let half = c128.first_half().is_some();
    c128.step_instruction();
    c128.step_instruction();
    assert_eq!(c128.cpu().total_cycles - before, 7);
    assert_eq!(c128.phi2_cycles() - start, 4);
    assert_eq!(c128.first_half().is_some(), half);
}

#[test]
fn stepping_at_2_mhz_stops_at_every_instruction_and_changes_nothing() {
    // INX  INY  LDA $D012  STA $0400,X  JMP $E00A.
    let program = [
        &speed(true)[..],
        &[
            0xE8, 0xC8, 0xAD, 0x12, 0xD0, 0x9D, 0x00, 0x04, 0x4C, 0x0A, 0xE0,
        ],
    ]
    .concat();
    let mut ticked = running(&program);
    let mut stepped = ticked.clone();
    while stepped.cpu().regs.pc != 0xE00A || !stepped.cpu().instruction_complete() {
        stepped.step_instruction();
    }
    let mut halves = 0;
    for _ in 0..2000 {
        for next in [0xE00B, 0xE00C, 0xE00F, 0xE012, 0xE00A] {
            assert!(stepped.step_instruction() > 0);
            assert_eq!(stepped.cpu().regs.pc, next);
            halves += u32::from(stepped.first_half().is_some());
        }
    }
    assert!(halves > 100, "{halves} instructions ended half-way");
    if stepped.first_half().is_some() {
        stepped.tick();
    }
    while ticked.phi2_cycles() < stepped.phi2_cycles() {
        ticked.tick();
    }
    assert!(
        postcard::to_allocvec(&ticked).expect("encode")
            == postcard::to_allocvec(&stepped).expect("encode")
    );
}

#[test]
fn the_vic_shows_the_8502s_bytes_at_2_mhz_unless_it_is_blanked() {
    let colours = |blank: bool, fast: bool| {
        // LDA #$0B or #$1B  STA $D011, then the speed, then spin.
        let d011 = if blank { 0x0B } else { 0x1B };
        let mut program = vec![0xA9, d011, 0x8D, 0x11, 0xD0];
        program.extend(speed(fast));
        program.extend([0x4C, 0x0F, 0xE0]);
        let c128 = running(&program);
        let mut seen = c128.framebuffer().to_vec();
        seen.sort_unstable();
        seen.dedup();
        seen.len()
    };
    let steady = colours(false, false);
    assert!(colours(false, true) > steady);
    assert_eq!(colours(true, true), colours(true, false));
}

/// Program a REU to move `length` bytes between `addr` and its own address 0,
/// then run the transfer. Bit 4 of `command` starts it at once.
fn transfer(c128: &mut C128, command: u8, addr: u16, length: u16) {
    for (register, value) in [(2, addr), (4, 0), (7, length)] {
        for (at, byte) in value.to_le_bytes().into_iter().enumerate() {
            c128.write_8502(0xDF00 + register + at as u16, byte);
        }
    }
    c128.write_8502(0xDF06, 0);
    c128.write_8502(0xDF01, command);
    while c128.expansion_ram().dma_active() {
        c128.tick();
    }
}

const STASH: u8 = 0x90;
const FETCH: u8 = 0x91;

/// RCR at `$D506`.
fn set_rcr(c128: &mut C128, value: u8) {
    c128.write_8502(0xD506, value);
}

#[test]
fn a_transfer_uses_the_vics_ram_bank_whatever_the_8502_sees() {
    let mut c128 = running(&[0x4C, 0x05, 0xE0]);
    c128.expansion_ram_mut().attach_reu(512);
    c128.memory.ram[0x0_0200] = 0x11;
    c128.memory.ram[0x1_0200] = 0x22;
    // The 8502 is in bank 0, with the bottom 1 KB common to both banks.
    set_rcr(&mut c128, 0x44);
    assert_eq!(c128.peek(0x0200), 0x11);
    transfer(&mut c128, STASH, 0x0200, 1);
    c128.memory.ram[0x1_0200] = 0;
    transfer(&mut c128, FETCH, 0x0200, 1);
    assert_eq!(c128.ram(0x1_0200), 0x22);
    assert_eq!(c128.ram(0x0_0200), 0x11);
    set_rcr(&mut c128, 0x04);
    transfer(&mut c128, FETCH, 0x0200, 1);
    assert_eq!(c128.ram(0x0_0200), 0x22);
}

#[test]
fn a_transfer_ignores_the_page_pointers_and_the_8502s_port() {
    let mut c128 = running(&[0x4C, 0x05, 0xE0]);
    c128.expansion_ram_mut().attach_reu(128);
    c128.write_8502(0xD507, 0x30); // zero page at $3000
    c128.memory.ram[..4].copy_from_slice(&[1, 2, 3, 4]);
    c128.memory.ram[0x3000..0x3004].fill(0xEE);
    let port = c128.peek(1);
    transfer(&mut c128, STASH, 0, 4);
    transfer(&mut c128, FETCH, 0x2000, 4);
    assert_eq!(c128.memory.ram[0x2000..0x2004], [1, 2, 3, 4]);
    transfer(&mut c128, FETCH, 0, 4);
    assert_eq!(c128.peek(1), port);
}

/// CR still maps the ROMs and the chips, but not the MMU's own registers.
#[test]
fn a_transfer_reaches_the_roms_and_the_chips_but_not_the_mmu() {
    let mut c128 = running(&[0x4C, 0x05, 0xE0]);
    c128.expansion_ram_mut().attach_reu(128);
    transfer(&mut c128, STASH, 0xE000, 2);
    transfer(&mut c128, FETCH, 0x2000, 2);
    assert_eq!(c128.memory.ram[0x2000..0x2002], [0xA9, 0x1B], "the KERNAL");
    transfer(&mut c128, FETCH, 0xD020, 1);
    assert_eq!(c128.peek(0xD020) & 0x0F, 0x09, "the border colour");

    c128.memory.ram[0x2000..0x2005].fill(0xFF);
    transfer(&mut c128, STASH, 0x2000, 5);
    let (rcr, cr) = (c128.peek(0xD506), c128.peek(0xFF00));
    transfer(&mut c128, FETCH, 0xD506, 1);
    transfer(&mut c128, FETCH, 0xFF00, 5);
    assert_eq!((c128.peek(0xD506), c128.peek(0xFF00)), (rcr, cr));
    assert_eq!(c128.memory.ram[0xFF00..0xFF05], [0xFF; 5]);
}

/// The KERNAL starts a transfer this way, to map the caller's bank for it: the
/// write to `$FF00` takes effect in the MMU and lets the REU go.
#[test]
fn a_write_to_ff00_sets_the_memory_map_and_starts_a_waiting_transfer() {
    for fast in [false, true] {
        let mut roms = handover_roms();
        // LDX #$3E  STX $FF00  LDA #$3F  LDY #$81  STY $DF01  STA $FF00
        // INC $0400  STX $FF00  then loop. I/O is mapped by $3E and not by $3F.
        let code = [
            &[0xA2, 0x3E, 0x8E, 0x00, 0xFF][..],
            &speed(fast),
            &[0xA9, 0x3F, 0xA0, 0x81, 0x8C, 0x01, 0xDF, 0x8D, 0x00, 0xFF],
            &[0xEE, 0x00, 0x04, 0x8E, 0x00, 0xFF, 0x4C, 0x1A, 0x10],
        ]
        .concat();
        roms.0[0x2000..0x2003].copy_from_slice(&[0x4C, 0x00, 0x10]);
        let mut c128 = machine(&roms);
        c128.expansion_ram_mut().attach_reu(128);
        c128.memory.ram[0x0400] = 0;
        c128.memory.ram[0x3000..0x3010].fill(0x77);
        transfer(&mut c128, STASH, 0x3000, 0x10);
        // Under the I/O chips, so it shows which map the transfer saw.
        for (register, value) in [
            (2, 0x00),
            (3, 0xD0),
            (4, 0),
            (5, 0),
            (6, 0),
            (7, 0x10),
            (8, 0),
        ] {
            c128.write_8502(0xDF00 + register, value);
        }
        c128.memory.ram[0x1000..0x1000 + code.len()].copy_from_slice(&code);
        c128.run_frame();
        c128.run_frame();
        assert_eq!(c128.memory.ram[0xD000..0xD010], [0x77; 0x10], "{fast}");
        assert_eq!(c128.ram(0x0400), 1, "the 8502 carries on");
        assert_eq!(c128.peek(0xFF00), 0x3E);
    }
}

#[test]
fn the_reu_moves_a_byte_a_cycle_and_interrupts_when_it_is_done() {
    let mut c128 = running(&[0x4C, 0x05, 0xE0]);
    c128.expansion_ram_mut().attach_reu(128);
    c128.write_8502(0xD011, 0); // blank, so without badlines
    while c128.raster_line() != 20 {
        c128.tick();
    }
    c128.write_8502(0xDF09, 0xC0); // interrupt at the end of the block
    let before = c128.phi2_cycles();
    transfer(&mut c128, STASH, 0x2000, 1000);
    assert_eq!(c128.phi2_cycles() - before, 1000);
    c128.tick();
    assert!(c128.cpu().irq);
    assert_eq!(c128.peek(0xDF00), 0xC0, "peeking changes nothing");
    assert_eq!(c128.read_8502(0xDF00), 0xC0);
    c128.tick();
    assert!(!c128.cpu().irq, "reading the status lets /IRQ go");
}

#[test]
fn a_step_runs_through_a_transfer() {
    // LDA #$90  STA $DF01  INX  then loop.
    let program = [0xA9, 0x90, 0x8D, 0x01, 0xDF, 0xE8, 0x4C, 0x05, 0xE0];
    let mut roms = handover_roms();
    roms.0[0x2000..0x2000 + program.len()].copy_from_slice(&program);
    let mut c128 = machine(&roms);
    c128.expansion_ram_mut().attach_reu(128);
    while c128.cpu().regs.pc != 0xE005 || !c128.cpu().instruction_complete() {
        c128.step_instruction();
    }
    // A length of 0 is 65,536 bytes.
    assert!(c128.expansion_ram().dma_active());
    assert!(c128.step_instruction() > 0x1_0000);
    assert_eq!(c128.cpu().regs.pc, 0xE006);
}

/// VICE bug 1531's readings are of `$D718`, `$DE18` and `$DF18`.
#[test]
fn an_unclaimed_io_page_reads_the_phi1_byte_in_either_mode() {
    for mut c128 in [running(&[0x4C, 0x05, 0xE0]), c64_mode_machine()] {
        set_port(&mut c128, 0x37);
        // Sprite pointers, which the VIC fetches on every line.
        for addr in 0x03F8..0x0400 {
            c128.ram_write(addr, addr as u8);
        }
        let mut seen = std::collections::BTreeSet::new();
        for _ in 0..63 {
            c128.tick();
            let phi1 = c128.vic.phi1_data();
            seen.insert(phi1);
            for addr in [0xD718, 0xDE18, 0xDF18] {
                assert_eq!(c128.read_8502(addr), phi1, "${addr:04X}");
                assert_eq!(c128.peek(addr), phi1, "${addr:04X}");
                // The Z80's IN takes the same path.
                assert_eq!(c128.io_read(addr), phi1, "${addr:04X}");
            }
        }
        assert!(seen.len() > 4, "{seen:?}");
        c128.expansion_ram_mut().attach_reu(128);
        assert_eq!(c128.peek(0xDF00) & 0xE0, 0, "a REU answers for itself");
    }
}

#[test]
fn georam_shows_a_page_of_itself_in_either_mode() {
    for mut c128 in [running(&[0x4C, 0x05, 0xE0]), c64_mode_machine()] {
        set_port(&mut c128, 0x37);
        c128.expansion_ram_mut().attach_georam(512);
        for block in [0_u8, 31] {
            c128.write_8502(0xDFFF, block);
            c128.write_8502(0xDFFE, 0x3F);
            c128.write_8502(0xDE10, 0xA0 | block);
        }
        for block in [0_u8, 31] {
            c128.write_8502(0xDFFF, block);
            assert_eq!(c128.read_8502(0xDE10), 0xA0 | block);
        }
    }
}

#[test]
fn c64_mode_transfers_as_a_c64_does() {
    let mut c128 = c64_mode_machine();
    c128.expansion_ram_mut().attach_reu(512);
    set_port(&mut c128, 0x37);
    transfer(&mut c128, STASH, 0xA000, 1);
    transfer(&mut c128, FETCH, 0xA000, 1);
    assert_eq!(
        c128.ram(0xA000),
        0xBB,
        "BASIC V2, written to the RAM under it"
    );
    // All RAM, where $FF00 is an ordinary address that starts a transfer.
    c128.write_8502(0xDF02, 0x00);
    c128.write_8502(0xDF03, 0xC0);
    c128.write_8502(0xDF04, 0);
    c128.write_8502(0xDF07, 1);
    c128.write_8502(0xDF08, 0);
    c128.write_8502(0xDF01, 0x81);
    set_port(&mut c128, 0x34);
    assert!(!c128.expansion_ram().dma_active());
    c128.write_8502(0xFF00, 0x5A);
    assert!(c128.expansion_ram().dma_active());
    while c128.expansion_ram().dma_active() {
        c128.tick();
    }
    assert_eq!((c128.ram(0xC000), c128.ram(0xFF00)), (0xBB, 0x5A));
}

#[test]
fn a_transfer_finds_no_ram_in_ultimax_mode() {
    let mut c128 = ultimax_machine();
    c128.expansion_ram_mut().attach_reu(128);
    for addr in [0x0800, 0xC000] {
        c128.ram_write(addr, 0x42);
        transfer(&mut c128, STASH, addr, 1);
        c128.ram_write(addr, 0x43);
        transfer(&mut c128, FETCH, addr, 1);
        let fetched = if addr < 0x1000 { 0x42 } else { 0x43 };
        assert_eq!(c128.ram_read(addr), fetched, "${addr:04X}");
    }
    // What the stash read at $C000 was the byte on the bus, not the RAM.
    transfer(&mut c128, FETCH, 0x0800, 1);
    assert_ne!(c128.ram_read(0x0800), 0x42);
}

#[test]
fn both_ram_banks_come_up_in_the_c64s_pattern() {
    let c128 = machine(&handover_roms());
    for bank in [0, 0x1_0000] {
        for (addr, expected) in [(0x0800, 0xFF), (0x087F, 0xFF), (0x0880, 0), (0xFEFF, 0)] {
            assert_eq!(c128.ram(bank | addr), expected, "{bank:X} {addr:X}");
        }
    }
}
