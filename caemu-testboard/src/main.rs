use caemu::board::Board;
use caemu::bus::Signal;
use caemu::delay::Delay;
use caemu::kicad::KicadExportOptions;
use caemu_8bitcpus::cpu6809::CPU6809;
use caemu_components::io::{Clock, LogicSource, Terminal};
use caemu_components::logics::HC138;
use caemu_components::memory::{AS6C62256, AT28C256};

use std::path::Path;

// Test board: Motorola 6809 CPU, 32K RAM, 32K ROM, two 74HC138 decoders, and an output Terminal.

fn main() {
    let mut board = Board::new();

    let clk = Clock::new();
    let cpu = CPU6809::new();
    let rom = AT28C256::new();
    let ram = AS6C62256::new();
    let dec_mem = HC138::new();
    let dec_io = HC138::new();
    let terminal = Terminal::new();
    let vcc = LogicSource::new();
    vcc.borrow_mut().set(Signal::ONE);
    let gnd = LogicSource::new();
    gnd.borrow_mut().set(Signal::ZERO);
    let reset = LogicSource::new();
    reset.borrow_mut().set(Signal::ZERO);

    // 6809 program at $8000 (ROM offset 0x0000) that prints "Hello from 6809 on caemu!\n"
    // to the Terminal mapped at $4000, then loops forever.
    // $8000: 10 CE 3F 00    LDS #$3F00
    // $8004: 8E 80 13       LDX #$8013
    // $8007: A6 80          LDA ,X+
    // $8009: 27 05          BEQ $8010
    // $800B: B7 40 00       STA $4000
    // $800E: 20 F7          BRA $8007
    // $8010: 20 FE          BRA $8010
    // $8012: 00             (pad)
    // $8013: "Hello from 6809 on caemu!\n\0"
    let mut rom_img = vec![0u8; 32768];
    let code: &[u8] = &[
        0x10, 0xCE, 0x3F, 0x00, // LDS #$3F00
        0x8E, 0x80, 0x13, // LDX #$8013
        0xA6, 0x80, // LDA ,X+
        0x27, 0x05, // BEQ done
        0xB7, 0x40, 0x00, // STA $4000
        0x20, 0xF7, // BRA loop
        0x20, 0xFE, // BRA *
        0x00,
    ];
    for (i, &b) in code.iter().enumerate() {
        rom_img[i] = b;
    }
    let msg = b"Hello from 6809 on caemu!\n\0";
    for (i, &b) in msg.iter().enumerate() {
        rom_img[0x0013 + i] = b;
    }
    rom_img[0x7FFE] = 0x80;
    rom_img[0x7FFF] = 0x00;
    rom.borrow_mut().state.fill(&rom_img);

    let clk_p = clk.borrow().get_pins();
    let cpu_p = cpu.borrow().get_pins();
    let rom_p = rom.borrow().get_pins();
    let ram_p = ram.borrow().get_pins();
    let dm_p = dec_mem.borrow().get_pins();
    let di_p = dec_io.borrow().get_pins();
    let term_p = terminal.borrow().get_pins();

    let s_clk = board.socket(clk_p.len());
    let s_cpu = board.socket(cpu_p.len());
    let s_rom = board.socket(rom_p.len());
    let s_ram = board.socket(ram_p.len());
    let s_dm = board.socket(dm_p.len());
    let s_di = board.socket(di_p.len());
    let s_term = board.socket(term_p.len());
    let s_vcc = board.socket(1);
    let s_gnd = board.socket(1);
    let s_rst = board.socket(1);

    // Clock and control lines
    s_clk.pin(clk_p.out[0]).connect(&s_cpu.pin(cpu_p.extal[0]));
    s_vcc.pin(1).connect(&s_cpu.pin(cpu_p.vcc[0]));
    s_vcc.pin(1).connect(&s_cpu.pin(cpu_p.nmi[0]));
    s_vcc.pin(1).connect(&s_cpu.pin(cpu_p.irq[0]));
    s_vcc.pin(1).connect(&s_cpu.pin(cpu_p.firq[0]));
    s_vcc.pin(1).connect(&s_cpu.pin(cpu_p.halt[0]));
    s_vcc.pin(1).connect(&s_cpu.pin(cpu_p.dma[0]));
    s_vcc.pin(1).connect(&s_cpu.pin(cpu_p.mrdy[0]));
    s_gnd.pin(1).connect(&s_cpu.pin(cpu_p.vss[0]));
    s_gnd.pin(1).connect(&s_cpu.pin(cpu_p.xtal[0]));
    s_rst.pin(1).connect(&s_cpu.pin(cpu_p.reset[0]));

    // Address & Data buses
    s_cpu.pins(&cpu_p.a[0..15]).connect(&s_rom.pins(&rom_p.a));
    s_cpu.pins(&cpu_p.a[0..15]).connect(&s_ram.pins(&ram_p.a));
    s_cpu.pins(&cpu_p.d).connect(&s_rom.pins(&rom_p.o));
    s_cpu.pins(&cpu_p.d).connect(&s_ram.pins(&ram_p.d));
    s_cpu.pins(&cpu_p.d).connect(&s_term.pins(&term_p.d));

    // Memory decoder (gated by E): A0=A14, A1=A15, A2=GND
    // Y0# = $0000-$3FFF (RAM), Y2#/Y3# = $8000-$FFFF? Let's use A0=A15, A1=A14, A2=GND:
    // A=0 (A14=0, A15=0): Y0# = RAM ($0000-$3FFF)
    // A=1 (A14=0, A15=1): Y1# = ROM ($8000-$BFFF)
    // A=3 (A14=1, A15=1): Y3# = ROM ($C000-$FFFF), or simpler: A0=A15, A1=GND, A2=GND for ROM?
    // Actually with A0=A14, A1=A15, A2=GND:
    // $0000-$3FFF -> Y0# (RAM)
    // $8000-$FFFF -> if A0=A15, A1=GND, A2=GND on dec_mem, Y1# covers ALL of $8000-$FFFF!
    // Wait: then Y0# covers $0000-$7FFF (and RAM CS doesn't collide with Terminal if Terminal is write-only at $4000,
    // or use dec_io for Terminal: A0=A14, A1=A15, A2=RW, E3=VCC -> Y1# is RW=0, A15=0, A14=1 = write to $4000-$7FFF).
    s_cpu.pin(cpu_p.a[15]).connect(&s_dm.pin(dm_p.a[0]));
    s_gnd.pin(1).connect(&s_dm.pin(dm_p.a[1]));
    s_gnd.pin(1).connect(&s_dm.pin(dm_p.a[2]));
    s_gnd.pin(1).connect(&s_dm.pin(dm_p.e[0]));
    s_gnd.pin(1).connect(&s_dm.pin(dm_p.e[1]));
    s_cpu.pin(cpu_p.e[0]).connect(&s_dm.pin(dm_p.e[2]));

    // ROM
    s_dm.pin(dm_p.y[1]).connect(&s_rom.pin(rom_p.ce[0]));
    s_gnd.pin(1).connect(&s_rom.pin(rom_p.oe[0]));
    s_vcc.pin(1).connect(&s_rom.pin(rom_p.we[0]));
    s_vcc.pin(1).connect(&s_rom.pin(rom_p.vcc[0]));
    s_gnd.pin(1).connect(&s_rom.pin(rom_p.gnd[0]));

    // RAM
    s_dm.pin(dm_p.y[0]).connect(&s_ram.pin(ram_p.ce[0]));
    s_cpu.pin(cpu_p.rw[0]).connect(&s_ram.pin(ram_p.we[0]));
    s_gnd.pin(1).connect(&s_ram.pin(ram_p.oe[0]));
    s_vcc.pin(1).connect(&s_ram.pin(ram_p.vcc[0]));
    s_gnd.pin(1).connect(&s_ram.pin(ram_p.vss[0]));

    // Terminal IO decoder (E3=VCC): A0=A14, A1=A15, A2=RW -> Y1# is write to $4000-$7FFF
    s_cpu.pin(cpu_p.a[14]).connect(&s_di.pin(di_p.a[0]));
    s_cpu.pin(cpu_p.a[15]).connect(&s_di.pin(di_p.a[1]));
    s_cpu.pin(cpu_p.rw[0]).connect(&s_di.pin(di_p.a[2]));
    s_gnd.pin(1).connect(&s_di.pin(di_p.e[0]));
    s_gnd.pin(1).connect(&s_di.pin(di_p.e[1]));
    s_vcc.pin(1).connect(&s_di.pin(di_p.e[2]));

    s_di.pin(di_p.y[1]).connect(&s_term.pin(term_p.ce[0]));
    s_cpu.pin(cpu_p.e[0]).connect(&s_term.pin(term_p.we[0]));

    let mut wb = board.wire();
    wb.plug(clk.clone()).into(s_clk);
    wb.plug(cpu).into(s_cpu);
    wb.plug(rom).into(s_rom);
    wb.plug(ram).into(s_ram);
    wb.plug(dec_mem).into(s_dm);
    wb.plug(dec_io).into(s_di);
    wb.plug(terminal).into(s_term);
    wb.plug(vcc).into(s_vcc);
    wb.plug(gnd).into(s_gnd);
    wb.plug(reset.clone()).into(s_rst);

    let mut cb = wb.complete();

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--export-kicad" {
            let dir = args.next().unwrap_or_else(|| {
                eprintln!("--export-kicad requires a directory path");
                std::process::exit(2);
            });
            let opts = KicadExportOptions {
                title: String::from("caemu 6809 Test Board"),
                ..Default::default()
            };
            match cb.export_kicad_project(Path::new(&dir), "caemu_testboard", &opts) {
                Ok(paths) => {
                    println!(
                        "Exported KiCad 8 project ({} components, {} nets): {}, {}, {}",
                        paths.component_count,
                        paths.net_count,
                        paths.project_file.display(),
                        paths.schematic_file.display(),
                        paths.netlist_file.display()
                    );
                }
                Err(e) => {
                    eprintln!("KiCad export failed: {}", e);
                    std::process::exit(1);
                }
            }
        }
    }

    let mut time_ns = 0u64;

    // Hold RESET low for 4 E-cycles (16 half-cycles)
    for _ in 0..16 {
        clk.borrow_mut().toggle();
        cb.move_time(Delay::from_nanos(time_ns));
        cb.eval();
        time_ns += 250;
    }

    reset.borrow_mut().set(Signal::ONE);

    // Run 550 E-cycles
    for _ in 0..(550 * 4) {
        clk.borrow_mut().toggle();
        cb.move_time(Delay::from_nanos(time_ns));
        cb.eval();
        time_ns += 250;
    }
}
