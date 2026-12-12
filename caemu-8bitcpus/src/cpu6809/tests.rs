use super::core::{BusOp, Core6809};
use super::registers::{CC_C, CC_E, CC_F, CC_H, CC_I, CC_N, CC_V, CC_Z};
use super::CPU6809E;

use caemu::board::Board;
use caemu::bus::{Bus, Signal};
use caemu::component::{Component, In, Out};
use caemu::delay::Delay;
use caemu::tester::ProbeInput;
use caemu_components::io::{Clock, LogicSource};
use caemu_components::logics::HC138;
use caemu_components::memory::{AS6C62256, AT28C256};
use caemu_macro::comp;

use std::cell::RefCell;
use std::rc::Rc;

struct CoreRunner {
    mem: [u8; 65536],
    core: Core6809,
    last_op: BusOp,
    last_lic: bool,
    pub cycles: usize,
    pub irq: bool,
    pub firq: bool,
    pub nmi: bool,
}

impl CoreRunner {
    fn new() -> Self {
        let mut mem = [0u8; 65536];
        mem[0xFFFE] = 0xF0;
        mem[0xFFFF] = 0x00;
        Self {
            mem,
            core: Core6809::new(),
            last_op: BusOp::Internal(0xFFFF),
            last_lic: false,
            cycles: 0,
            irq: false,
            firq: false,
            nmi: false,
        }
    }

    fn load(&mut self, addr: u16, bytes: &[u8]) {
        for (i, &b) in bytes.iter().enumerate() {
            self.mem[addr.wrapping_add(i as u16) as usize] = b;
        }
    }

    fn reset(&mut self) {
        let out = self.core.tick(0xFF, true, false, false, false, false);
        self.last_op = out.bus_op;
        // Release reset -> Read $FFFE, Read $FFFF, Read first opcode
        self.tick_once();
        self.tick_once();
        self.tick_once();
        self.cycles = 0;
    }

    fn tick_once(&mut self) -> super::core::CycleOutput {
        let data_in = match self.last_op {
            BusOp::Read(addr) => self.mem[addr as usize],
            BusOp::Write(addr, val) => {
                self.mem[addr as usize] = val;
                0xFF
            }
            BusOp::Internal(_) => 0xFF,
        };
        let out = self
            .core
            .tick(data_in, false, self.nmi, self.irq, self.firq, false);
        self.last_op = out.bus_op;
        self.last_lic = out.lic;
        self.cycles += 1;
        out
    }

    fn step_instruction(&mut self) -> usize {
        let start = self.cycles;
        loop {
            let out = self.tick_once();
            if out.lic {
                // Consume final cycle into next opcode fetch
                self.tick_once();
                break;
            }
            assert!(self.cycles - start < 40, "Instruction did not finish");
        }
        self.cycles - start
    }
}

#[test]
fn alu_flags_daa_mul_sex_abx_tfr_exg_test() {
    let mut r = CoreRunner::new();
    r.load(
        0xF000,
        &[
            0x86, 0x19, // LDA #$19
            0x8B, 0x28, // ADDA #$28 -> A=$41, H=1
            0x19,       // DAA -> A=$47 (BCD 19 + 28 = 47)
            0x86, 0x99, // LDA #$99
            0x8B, 0x01, // ADDA #$01 -> A=$9A, H=0
            0x19,       // DAA -> A=$00, Z=1, C=1
            0x86, 0x0A, // LDA #$0A
            0xC6, 0x14, // LDB #$14
            0x3D,       // MUL -> D=200 ($00C8), C=1 (bit7 of B)
            0x1D,       // SEX -> D=$FFC8, N=1
            0x8E, 0x10, 0x00, // LDX #$1000
            0x3A,       // ABX -> X=$10C8
            0x1F, 0x12, // TFR X,Y -> Y=$10C8
            0xCC, 0x12, 0x34, // LDD #$1234
            0x1E, 0x01, // EXG D,X -> D=$10C8, X=$1234
        ],
    );
    r.reset();

    assert_eq!(r.step_instruction(), 2); // LDA #$19
    assert_eq!(r.step_instruction(), 2); // ADDA #$28
    assert_eq!(r.core.regs.a, 0x41);
    assert!(r.core.regs.flag(CC_H));

    assert_eq!(r.step_instruction(), 2); // DAA
    assert_eq!(r.core.regs.a, 0x47);
    assert!(!r.core.regs.flag(CC_C));

    r.step_instruction(); // LDA #$99
    r.step_instruction(); // ADDA #$01
    assert_eq!(r.step_instruction(), 2); // DAA
    assert_eq!(r.core.regs.a, 0x00);
    assert!(r.core.regs.flag(CC_Z));
    assert!(r.core.regs.flag(CC_C));

    r.step_instruction(); // LDA #$0A
    r.step_instruction(); // LDB #$14
    assert_eq!(r.step_instruction(), 11); // MUL
    assert_eq!(r.core.regs.d(), 200);
    assert!(r.core.regs.flag(CC_C));

    assert_eq!(r.step_instruction(), 2); // SEX
    assert_eq!(r.core.regs.d(), 0xFFC8);
    assert!(r.core.regs.flag(CC_N));

    assert_eq!(r.step_instruction(), 3); // LDX #$1000
    assert_eq!(r.step_instruction(), 3); // ABX
    assert_eq!(r.core.regs.x, 0x10C8);

    assert_eq!(r.step_instruction(), 6); // TFR X,Y
    assert_eq!(r.core.regs.y, 0x10C8);

    assert_eq!(r.step_instruction(), 3); // LDD #$1234
    assert_eq!(r.step_instruction(), 8); // EXG D,X
    assert_eq!(r.core.regs.d(), 0x10C8);
    assert_eq!(r.core.regs.x, 0x1234);
}

#[test]
fn sub_cmp_borrow_and_overflow_test() {
    let mut r = CoreRunner::new();
    r.load(
        0xF000,
        &[
            0x86, 0x05, // LDA #$05
            0x80, 0x08, // SUBA #$08 -> $FD, C=1, N=1, V=0
            0x86, 0x80, // LDA #$80 (-128)
            0x80, 0x01, // SUBA #$01 -> $7F (+127), V=1, C=0
            0x86, 0x7F, // LDA #$7F (+127)
            0x8B, 0x01, // ADDA #$01 -> $80 (-128), V=1, N=1, C=0
        ],
    );
    r.reset();

    r.step_instruction();
    r.step_instruction();
    assert_eq!(r.core.regs.a, 0xFD);
    assert!(r.core.regs.flag(CC_C));
    assert!(r.core.regs.flag(CC_N));
    assert!(!r.core.regs.flag(CC_V));

    r.step_instruction();
    r.step_instruction();
    assert_eq!(r.core.regs.a, 0x7F);
    assert!(r.core.regs.flag(CC_V));
    assert!(!r.core.regs.flag(CC_C));

    r.step_instruction();
    r.step_instruction();
    assert_eq!(r.core.regs.a, 0x80);
    assert!(r.core.regs.flag(CC_V));
    assert!(r.core.regs.flag(CC_N));
    assert!(!r.core.regs.flag(CC_C));
}

#[test]
fn indexed_modes_and_cycles_test() {
    let mut r = CoreRunner::new();
    r.mem[0x1000] = 0x11;
    r.mem[0x1001] = 0x22;
    r.mem[0x1002] = 0x33;
    r.mem[0x1005] = 0x44;
    r.mem[0x1050] = 0x20;
    r.mem[0x1051] = 0x00;
    r.mem[0x2000] = 0x77;

    r.load(
        0xF000,
        &[
            0x8E, 0x10, 0x00, // LDX #$1000
            0xA6, 0x84,       // LDA ,X       (4 cycles) -> $11
            0xA6, 0x05,       // LDA 5,X      (5 cycles) -> $44
            0xA6, 0x80,       // LDA ,X+      (6 cycles) -> $11, X=$1001
            0xA6, 0x81,       // LDA ,X++     (7 cycles) -> $22, X=$1003
            0xA6, 0x82,       // LDA ,-X      (6 cycles) -> $33, X=$1002
            0xA6, 0x83,       // LDA ,--X     (7 cycles) -> $11, X=$1000
            0xA6, 0x88, 0x50, // LDA $50,X    (5 cycles) -> $20
            0xA6, 0x99, 0x00, 0x50, // LDA [$0050,X] (11 cycles) -> $77
            0xA6, 0x9F, 0x10, 0x50, // LDA [$1050]   (9 cycles) -> $77
            0x30, 0x88, 0x10, // LEAX $10,X   (5 cycles) -> X=$1010, Z=0
            0x30, 0x84,       // LEAX ,X      (4 cycles)
        ],
    );
    r.reset();

    r.step_instruction(); // LDX
    assert_eq!(r.step_instruction(), 4);
    assert_eq!(r.core.regs.a, 0x11);

    assert_eq!(r.step_instruction(), 5);
    assert_eq!(r.core.regs.a, 0x44);

    assert_eq!(r.step_instruction(), 6);
    assert_eq!(r.core.regs.a, 0x11);
    assert_eq!(r.core.regs.x, 0x1001);

    assert_eq!(r.step_instruction(), 7);
    assert_eq!(r.core.regs.a, 0x22);
    assert_eq!(r.core.regs.x, 0x1003);

    assert_eq!(r.step_instruction(), 6);
    assert_eq!(r.core.regs.a, 0x33);
    assert_eq!(r.core.regs.x, 0x1002);

    assert_eq!(r.step_instruction(), 7);
    assert_eq!(r.core.regs.a, 0x11);
    assert_eq!(r.core.regs.x, 0x1000);

    assert_eq!(r.step_instruction(), 5);
    assert_eq!(r.core.regs.a, 0x20);

    assert_eq!(r.step_instruction(), 11);
    assert_eq!(r.core.regs.a, 0x77);

    assert_eq!(r.step_instruction(), 9);
    assert_eq!(r.core.regs.a, 0x77);

    assert_eq!(r.step_instruction(), 5);
    assert_eq!(r.core.regs.x, 0x1010);
    assert!(!r.core.regs.flag(CC_Z));

    assert_eq!(r.step_instruction(), 4);
}

#[test]
fn page2_page3_branches_and_stack_test() {
    let mut r = CoreRunner::new();
    r.load(
        0xF000,
        &[
            0x10, 0xCE, 0x80, 0x00, // LDS #$8000 (4 cycles)
            0x10, 0x8E, 0x12, 0x34, // LDY #$1234 (4 cycles)
            0x10, 0xBF, 0x20, 0x00, // STY $2000  (7 cycles)
            0x10, 0x8C, 0x12, 0x34, // CMPY #$1234 (5 cycles) -> Z=1
            0x10, 0x27, 0x00, 0x03, // LBEQ +3    (6 cycles taken) -> $F017
            0x12, 0x12, 0x12,       // skipped NOPs
            0xCE, 0x56, 0x78,       // LDU #$5678
            0x11, 0x83, 0x56, 0x78, // CMPU #$5678 (5 cycles) -> Z=1
            0x10, 0x26, 0x00, 0x02, // LBNE +2    (5 cycles NOT taken)
            0x86, 0xAA,             // LDA #$AA
            0x34, 0x02,             // PSHS A     (6 cycles)
            0x86, 0x00,             // LDA #$00
            0x35, 0x02,             // PULS A     (6 cycles)
        ],
    );
    r.reset();

    assert_eq!(r.step_instruction(), 4); // LDS
    assert_eq!(r.core.regs.s, 0x8000);
    assert!(r.core.nmi_armed);

    assert_eq!(r.step_instruction(), 4); // LDY
    assert_eq!(r.step_instruction(), 7); // STY
    assert_eq!(r.mem[0x2000], 0x12);
    assert_eq!(r.mem[0x2001], 0x34);

    assert_eq!(r.step_instruction(), 5); // CMPY
    assert!(r.core.regs.flag(CC_Z));

    assert_eq!(r.step_instruction(), 6); // LBEQ taken
    assert_eq!(r.core.regs.pc, 0xF017);

    r.step_instruction(); // LDU
    assert_eq!(r.step_instruction(), 5); // CMPU
    assert_eq!(r.step_instruction(), 5); // LBNE not taken
    r.step_instruction(); // LDA #$AA
    assert_eq!(r.step_instruction(), 6); // PSHS A
    assert_eq!(r.core.regs.s, 0x7FFF);
    assert_eq!(r.mem[0x7FFF], 0xAA);
    r.step_instruction(); // LDA #0
    assert_eq!(r.step_instruction(), 6); // PULS A
    assert_eq!(r.core.regs.a, 0xAA);
    assert_eq!(r.core.regs.s, 0x8000);
}

#[test]
fn interrupts_swi_irq_firq_nmi_cwai_sync_test() {
    let mut r = CoreRunner::new();
    r.mem[0xFFFA] = 0xF1;
    r.mem[0xFFFB] = 0x00; // SWI -> $F100
    r.mem[0xFFF8] = 0xF2;
    r.mem[0xFFF9] = 0x00; // IRQ -> $F200
    r.mem[0xFFF6] = 0xF3;
    r.mem[0xFFF7] = 0x00; // FIRQ -> $F300
    r.mem[0xFFFC] = 0xF4;
    r.mem[0xFFFD] = 0x00; // NMI -> $F400

    r.load(
        0xF000,
        &[
            0x10, 0xCE, 0x80, 0x00, // LDS #$8000 (arms NMI)
            0x86, 0x55,             // LDA #$55
            0x3F,                   // SWI (19 cycles)
            0x1C, 0xAF,             // ANDCC #$AF (unmask IRQ & FIRQ)
            0x12,                   // NOP (IRQ fires after)
            0x12,                   // NOP (FIRQ fires after)
            0x3C, 0xEF,             // CWAI #$EF (wait for IRQ)
            0x13,                   // SYNC
            0x12,                   // NOP
        ],
    );
    // SWI handler at $F100
    r.load(
        0xF100,
        &[
            0x86, 0x99, // LDA #$99 (overwritten by RTI)
            0x3B,       // RTI (15 cycles, E=1)
        ],
    );
    // IRQ handler at $F200
    r.load(
        0xF200,
        &[
            0xC6, 0x77,       // LDB #$77
            0xF7, 0x20, 0x00, // STB $2000
            0x3B,             // RTI
        ],
    );
    // FIRQ handler at $F300
    r.load(
        0xF300,
        &[
            0x86, 0x33, // LDA #$33 (survives FIRQ RTI since E=0!)
            0x3B,       // RTI (6 cycles, E=0)
        ],
    );
    // NMI handler at $F400
    r.load(
        0xF400,
        &[
            0x8E, 0xCA, 0xFE, // LDX #$CAFE
            0xBF, 0x20, 0x02, // STX $2002
            0x3B,             // RTI
        ],
    );

    r.reset();
    r.step_instruction(); // LDS #$8000
    r.step_instruction(); // LDA #$55
    assert_eq!(r.step_instruction(), 19); // SWI
    assert_eq!(r.core.regs.pc, 0xF100);
    assert!(r.core.regs.flag(CC_E | CC_I | CC_F));

    r.step_instruction(); // LDA #$99
    assert_eq!(r.step_instruction(), 15); // RTI (E=1)
    assert_eq!(r.core.regs.a, 0x55); // Restored!
    assert_eq!(r.core.regs.pc, 0xF007);

    r.step_instruction(); // ANDCC #$AF
    r.irq = true;
    r.step_instruction(); // NOP completes, IRQ serviced on next fetch
    for _ in 0..25 {
        r.tick_once();
        if r.core.regs.pc == 0xF200 {
            break;
        }
    }
    assert_eq!(r.core.regs.pc, 0xF200);
    r.irq = false;
    r.step_instruction(); // LDB #$77
    r.step_instruction(); // STB $2000
    r.step_instruction(); // RTI
    assert_eq!(r.mem[0x2000], 0x77);
    assert_eq!(r.core.regs.b, 0x00); // Restored by RTI!

    // FIRQ test
    r.firq = true;
    r.step_instruction(); // NOP completes, FIRQ serviced on next fetch
    for _ in 0..15 {
        r.tick_once();
        if r.core.regs.pc == 0xF300 {
            break;
        }
    }
    assert_eq!(r.core.regs.pc, 0xF300);
    assert!(!r.core.regs.flag(CC_E));
    r.firq = false;
    r.step_instruction(); // LDA #$33
    assert_eq!(r.step_instruction(), 6); // RTI (E=0)
    assert_eq!(r.core.regs.a, 0x33);

    // CWAI test
    r.step_instruction(); // CWAI executes and enters CwaiWait
    for _ in 0..5 {
        let o = r.tick_once();
        assert!(o.ba && !o.bs);
    }
    r.irq = true;
    for _ in 0..10 {
        r.tick_once();
        if r.core.regs.pc == 0xF200 {
            break;
        }
    }
    assert_eq!(r.core.regs.pc, 0xF200);
    r.irq = false;
    r.step_instruction(); // LDB #$77
    r.step_instruction(); // STB $2000
    r.step_instruction(); // RTI

    // SYNC + NMI test
    r.step_instruction(); // SYNC enters SyncWait
    for _ in 0..4 {
        let o = r.tick_once();
        assert!(o.ba && !o.bs);
    }
    r.nmi = true;
    for _ in 0..25 {
        r.tick_once();
        if r.core.regs.pc == 0xF400 {
            break;
        }
    }
    assert_eq!(r.core.regs.pc, 0xF400);
    r.nmi = false;
    r.step_instruction(); // LDX #$CAFE
    r.step_instruction(); // STX $2002
    r.step_instruction(); // RTI
    assert_eq!(r.mem[0x2002], 0xCA);
    assert_eq!(r.mem[0x2003], 0xFE);
    assert_eq!(r.core.regs.x, 0x0000); // Restored by RTI!
}

#[comp]
struct EqGen {
    clk: In<1>,
    e: Out<2>,
    q: Out<3>,
    state: EqGenState,
}

struct EqGenState {
    phase: u8,
    last_clk: Signal,
}

impl EqGenState {
    fn new() -> Self {
        Self {
            phase: 0,
            last_clk: Signal::HIGH,
        }
    }
}

impl Component for EqGen {
    fn eval(&mut self) -> Delay {
        let clk = self.clk.get();
        if clk != Signal::HIGH && clk != self.state.last_clk {
            self.state.last_clk = clk;
            let p = self.state.phase;
            self.state.phase = (p + 1) & 3;
            match p {
                0 => {
                    self.q.set(Signal::ONE);
                    self.e.set(Signal::ZERO);
                }
                1 => {
                    self.q.set(Signal::ONE);
                    self.e.set(Signal::ONE);
                }
                2 => {
                    self.q.set(Signal::ZERO);
                    self.e.set(Signal::ONE);
                }
                _ => {
                    self.q.set(Signal::ZERO);
                    self.e.set(Signal::ZERO);
                }
            }
        } else if self.state.last_clk == Signal::HIGH {
            self.q.set(Signal::ZERO);
            self.e.set(Signal::ZERO);
            if clk != Signal::HIGH {
                self.state.last_clk = clk;
            }
        }
        Delay::from_nanos(10)
    }
}

#[test]
fn cpu6809e_board_ram_rom_irq_test() {
    let mut board = Board::new();

    let clk = Clock::new();
    let eq = EqGen::new();
    let cpu = CPU6809E::new();
    let rom = AT28C256::new(); // $8000-$FFFF
    let ram = AS6C62256::new(); // $0000-$7FFF
    let dec = HC138::new();
    let vcc = LogicSource::new();
    vcc.borrow_mut().set(Signal::ONE);
    let gnd = LogicSource::new();
    gnd.borrow_mut().set(Signal::ZERO);
    let rst = ProbeInput::new();
    let irq = ProbeInput::new();

    // Load small 6809 program at $8000 (ROM offset 0x0000):
    // $8000: LDS #$7F00
    // $8004: ANDCC #$EF
    // $8006: BSR sub ($800E)
    // $8008: BRA * ($8008)
    // $800E: LDA #$42
    // $8010: STA $1234
    // $8013: RTS
    // IRQ at $8020:
    // $8020: INC $1234
    // $8023: RTI
    let mut rom_img = vec![0u8; 32768];
    let prog: &[(usize, &[u8])] = &[
        (0x0000, &[0x10, 0xCE, 0x7F, 0x00, 0x1C, 0xEF, 0x8D, 0x06, 0x20, 0xFE]),
        (0x000E, &[0x86, 0x42, 0xB7, 0x12, 0x34, 0x39]),
        (0x0020, &[0x7C, 0x12, 0x34, 0x3B]),
        (0x7FF8, &[0x80, 0x20]), // IRQ vector
        (0x7FFE, &[0x80, 0x00]), // Reset vector
    ];
    for &(off, bytes) in prog {
        for (i, &b) in bytes.iter().enumerate() {
            rom_img[off + i] = b;
        }
    }
    rom.borrow_mut().state.fill(&rom_img);

    let clk_p = clk.borrow().get_pins();
    let eq_p = eq.borrow().get_pins();
    let cpu_p = cpu.borrow().get_pins();
    let rom_p = rom.borrow().get_pins();
    let ram_p = ram.borrow().get_pins();
    let dec_p = dec.borrow().get_pins();

    let s_clk = board.socket(clk_p.len());
    let s_eq = board.socket(eq_p.len());
    let s_cpu = board.socket(cpu_p.len());
    let s_rom = board.socket(rom_p.len());
    let s_ram = board.socket(ram_p.len());
    let s_dec = board.socket(dec_p.len());
    let s_vcc = board.socket(1);
    let s_gnd = board.socket(1);
    let s_rst = board.socket(1);
    let s_irq = board.socket(1);

    // Clock -> EqGen -> CPU
    s_clk.pin(clk_p.out[0]).connect(&s_eq.pin(eq_p.clk[0]));
    s_eq.pin(eq_p.e[0]).connect(&s_cpu.pin(cpu_p.e[0]));
    s_eq.pin(eq_p.q[0]).connect(&s_cpu.pin(cpu_p.q[0]));

    // Control lines on CPU
    s_vcc.pin(1).connect(&s_cpu.pin(cpu_p.vcc[0]));
    s_vcc.pin(1).connect(&s_cpu.pin(cpu_p.nmi[0]));
    s_vcc.pin(1).connect(&s_cpu.pin(cpu_p.firq[0]));
    s_vcc.pin(1).connect(&s_cpu.pin(cpu_p.halt[0]));
    s_gnd.pin(1).connect(&s_cpu.pin(cpu_p.vss[0]));
    s_gnd.pin(1).connect(&s_cpu.pin(cpu_p.tsc[0]));
    s_rst.pin(1).connect(&s_cpu.pin(cpu_p.reset[0]));
    s_irq.pin(1).connect(&s_cpu.pin(cpu_p.irq[0]));

    // Address & Data bus
    s_cpu.pins(&cpu_p.a[0..15]).connect(&s_rom.pins(&rom_p.a));
    s_cpu.pins(&cpu_p.a[0..15]).connect(&s_ram.pins(&ram_p.a));
    s_cpu.pins(&cpu_p.d).connect(&s_rom.pins(&rom_p.o));
    s_cpu.pins(&cpu_p.d).connect(&s_ram.pins(&ram_p.d));

    // HC138 decoder: A15 -> A0, E#=0? Let's decode:
    // A0 = A15 (cpu.a[15]), A1 = RW (cpu.rw), A2 = GND
    // E1# = GND, E2# = GND, E3 = E (eq.e)
    // Y0# (A15=0, RW=0) -> RAM WE#? Better: use Y0# (A15=0, RW=1..):
    // Actually with A0=A15, A1=GND, A2=GND, E3=E:
    // Y0# active when E=1 & A15=0 (RAM CE#!)
    // Y1# active when E=1 & A15=1 (ROM CE#!)
    s_cpu.pin(cpu_p.a[15]).connect(&s_dec.pin(dec_p.a[0]));
    s_gnd.pin(1).connect(&s_dec.pin(dec_p.a[1]));
    s_gnd.pin(1).connect(&s_dec.pin(dec_p.a[2]));
    s_gnd.pin(1).connect(&s_dec.pin(dec_p.e[0]));
    s_gnd.pin(1).connect(&s_dec.pin(dec_p.e[1]));
    s_eq.pin(eq_p.e[0]).connect(&s_dec.pin(dec_p.e[2]));

    // ROM CE# = Y1#, OE# = GND, WE# = VCC
    s_dec.pin(dec_p.y[1]).connect(&s_rom.pin(rom_p.ce[0]));
    s_gnd.pin(1).connect(&s_rom.pin(rom_p.oe[0]));
    s_vcc.pin(1).connect(&s_rom.pin(rom_p.we[0]));
    s_vcc.pin(1).connect(&s_rom.pin(rom_p.vcc[0]));
    s_gnd.pin(1).connect(&s_rom.pin(rom_p.gnd[0]));

    // RAM CE# = Y0#, WE# = RW, OE# = GND (since WE# overrides OE# on AS6C62256!)
    s_dec.pin(dec_p.y[0]).connect(&s_ram.pin(ram_p.ce[0]));
    s_cpu.pin(cpu_p.rw[0]).connect(&s_ram.pin(ram_p.we[0]));
    s_gnd.pin(1).connect(&s_ram.pin(ram_p.oe[0]));
    s_vcc.pin(1).connect(&s_ram.pin(ram_p.vcc[0]));
    s_gnd.pin(1).connect(&s_ram.pin(ram_p.vss[0]));

    let mut wb = board.wire();
    wb.plug(clk.clone()).into(s_clk);
    wb.plug(eq).into(s_eq);
    wb.plug(cpu).into(s_cpu);
    wb.plug(rom).into(s_rom);
    wb.plug(ram.clone()).into(s_ram);
    wb.plug(dec).into(s_dec);
    wb.plug(vcc).into(s_vcc);
    wb.plug(gnd).into(s_gnd);
    wb.plug(rst.clone()).into(s_rst);
    wb.plug(irq.clone()).into(s_irq);

    let mut cb = wb.complete();

    rst.borrow_mut().set(Signal::ZERO);
    irq.borrow_mut().set(Signal::ONE);

    let mut time_ns = 0u64;
    let mut run_e_cycles = |n: usize| {
        for _ in 0..(n * 4) {
            clk.borrow_mut().toggle();
            cb.move_time(Delay::from_nanos(time_ns));
            cb.eval();
            time_ns += 250;
        }
    };

    run_e_cycles(4);
    rst.borrow_mut().set(Signal::ONE);
    run_e_cycles(40);
    assert_eq!(ram.borrow().state.mem[0x1234], 0x42);

    // Pulse IRQ# low for 1 E-cycle
    irq.borrow_mut().set(Signal::ZERO);
    run_e_cycles(2);
    irq.borrow_mut().set(Signal::ONE);
    run_e_cycles(40);
    assert_eq!(ram.borrow().state.mem[0x1234], 0x43);
}

#[test]
fn undocumented_6809_opcode_aliases_test() {
    let mut r = CoreRunner::new();
    r.mem[0x2080] = 0x05;
    r.load(
        0xF000,
        &[
            0x01, 0x80, // Undocumented NEG <$80 (2 bytes, DP=$20 -> $2080)
            0x86, 0x05, // LDA #$05
            0x41,       // Undocumented NEGA
        ],
    );
    r.reset();
    r.core.regs.dp = 0x20;
    assert_eq!(r.step_instruction(), 6);
    assert_eq!(r.core.regs.pc, 0xF002);
    assert_eq!(r.mem[0x2080], 0xFB);

    assert_eq!(r.step_instruction(), 2);
    assert_eq!(r.step_instruction(), 2);
    assert_eq!(r.core.regs.a, 0xFB);
}
