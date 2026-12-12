use crate::builtin_rom;
use crate::buzzer::MO5Buzzer;
use crate::cassette::{MO5Cassette, TransportState};
use crate::gate_array::{MO5GateArray, SCREEN_HEIGHT, SCREEN_WIDTH};
use crate::keyboard::MO5Keyboard;
use caemu::board::{Board, CompleteBoard};
use caemu::bus::Signal;
use caemu::delay::Delay;
use caemu::kicad::{KicadComponentMeta, KicadExportOptions, KicadExportPaths};
use caemu_8bitcpus::cpu6809::CPU6809E;
use caemu_components::io::{Clock, LogicSource};
use caemu_components::memory::{AS6C62256, EPROM27128, SRAM8K};
use caemu_components::pia6821::MC6821;

use std::cell::RefCell;
use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::Path;
use std::rc::Rc;

pub const CYCLES_PER_LINE: usize = 64;
pub const LINES_PER_FRAME: usize = 312;
pub const CYCLES_PER_FRAME: usize = CYCLES_PER_LINE * LINES_PER_FRAME; // 19,968 E-cycles

// Component indices matching exact wb.plug(...) registration order in Mo5Machine::new
pub const COMP_CLK: usize = 0;
pub const COMP_GATE_ARRAY: usize = 1;
pub const COMP_CPU: usize = 2;
pub const COMP_PIA: usize = 3;
pub const COMP_KEYBOARD: usize = 4;
pub const COMP_BUZZER: usize = 5;
pub const COMP_CASSETTE: usize = 6;
pub const COMP_FORME_RAM: usize = 7;
pub const COMP_COULEUR_RAM: usize = 8;
pub const COMP_USER_RAM: usize = 9;
pub const COMP_SYS_ROM: usize = 10;
pub const COMP_CART_ROM: usize = 11;

pub struct Mo5Machine {
    pub board: CompleteBoard,
    pub clk_4m: Rc<RefCell<Clock>>,
    pub gate_array: Rc<RefCell<MO5GateArray>>,
    #[allow(dead_code)]
    pub cpu: Rc<RefCell<CPU6809E>>,
    #[allow(dead_code)]
    pub pia: Rc<RefCell<MC6821>>,
    pub keyboard: Rc<RefCell<MO5Keyboard>>,
    pub buzzer: Rc<RefCell<MO5Buzzer>>,
    pub cassette: Rc<RefCell<MO5Cassette>>,
    #[allow(dead_code)]
    pub forme_ram: Rc<RefCell<SRAM8K>>,
    #[allow(dead_code)]
    pub couleur_ram: Rc<RefCell<SRAM8K>>,
    #[allow(dead_code)]
    pub user_ram: Rc<RefCell<AS6C62256>>,
    #[allow(dead_code)]
    pub sys_rom: Rc<RefCell<EPROM27128>>,
    #[allow(dead_code)]
    pub cart_rom: Rc<RefCell<EPROM27128>>,
    reset_btn: Rc<RefCell<LogicSource>>,
    _cart_detect: Rc<RefCell<LogicSource>>,
    pub has_cartridge: bool,
    time_ns: u64,
    total_cycles: u64,
    audio_phase: u32,
    audio_buf: Vec<i16>,
    audio_dc_prev_in: f32,
    audio_dc_prev_out: f32,
    pub audio_scope: [i16; 512],
    pub audio_scope_head: usize,
}

impl Mo5Machine {
    pub fn new(
        external_rom: Option<&[u8]>,
        cartridge_rom: Option<&[u8]>,
        vcd_path: Option<&Path>,
    ) -> io::Result<Self> {
        let mut board = Board::new();

        let clk_4m = Clock::new();
        let gate_array = MO5GateArray::new();
        let cpu = CPU6809E::new();
        let pia = MC6821::new();
        let keyboard = MO5Keyboard::new();
        let buzzer = MO5Buzzer::new();
        let cassette = MO5Cassette::new();
        let forme_ram = SRAM8K::new();
        let couleur_ram = SRAM8K::new();
        let user_ram = AS6C62256::new();
        let sys_rom = EPROM27128::new();
        let cart_rom = EPROM27128::new();

        let vcc = LogicSource::new();
        vcc.borrow_mut().set_static(Signal::ONE);
        let gnd = LogicSource::new();
        gnd.borrow_mut().set_static(Signal::ZERO);
        let reset_btn = LogicSource::new();
        reset_btn.borrow_mut().set(Signal::ZERO);
        let cart_detect = LogicSource::new();
        cart_detect.borrow_mut().set_static(if cartridge_rom.is_some() {
            Signal::ONE
        } else {
            Signal::ZERO
        });

        gate_array
            .borrow_mut()
            .state
            .attach_vram(forme_ram.clone(), couleur_ram.clone());

        // Load System ROM ($C000..=$FFFF, 16 KB)
        if let Some(rom_bytes) = external_rom {
            if rom_bytes.len() == 4096 {
                let mut padded = vec![0xFFu8; 16384];
                padded[0x3000..0x4000].copy_from_slice(rom_bytes);
                sys_rom.borrow_mut().state.fill(&padded);
            } else {
                sys_rom.borrow_mut().state.fill(rom_bytes);
            }
        } else {
            let demo = builtin_rom::build_demo_rom();
            sys_rom.borrow_mut().state.fill(&demo);
        }

        // Load optional MEMO5 Cartridge ROM ($B000..=$EFFF)
        if let Some(cart_bytes) = cartridge_rom {
            let mut cart_mem = [0xFFu8; 16384];
            for (i, &b) in cart_bytes.iter().take(16384).enumerate() {
                cart_mem[(i + 0x3000) & 0x3FFF] = b;
            }
            cart_rom.borrow_mut().state.fill(&cart_mem);
        }

        let clk_p = clk_4m.borrow().get_pins();
        let ga_p = gate_array.borrow().get_pins();
        let cpu_p = cpu.borrow().get_pins();
        let pia_p = pia.borrow().get_pins();
        let kb_p = keyboard.borrow().get_pins();
        let buz_p = buzzer.borrow().get_pins();
        let cas_p = cassette.borrow().get_pins();
        let frm_p = forme_ram.borrow().get_pins();
        let col_p = couleur_ram.borrow().get_pins();
        let ram_p = user_ram.borrow().get_pins();
        let rom_p = sys_rom.borrow().get_pins();
        let crt_p = cart_rom.borrow().get_pins();

        let s_clk = board.socket(clk_p.len());
        let s_ga = board.socket(ga_p.len());
        let s_cpu = board.socket(cpu_p.len());
        let s_pia = board.socket(pia_p.len());
        let s_kb = board.socket(kb_p.len());
        let s_buz = board.socket(buz_p.len());
        let s_cas = board.socket(cas_p.len());
        let s_frm = board.socket(frm_p.len());
        let s_col = board.socket(col_p.len());
        let s_ram = board.socket(ram_p.len());
        let s_rom = board.socket(rom_p.len());
        let s_crt = board.socket(crt_p.len());
        let s_vcc = board.socket(1);
        let s_gnd = board.socket(1);
        let s_rst = board.socket(1);
        let s_cdet = board.socket(1);

        // Power, Reset, Clock & Control Net Names (for VCD and KiCad export)
        s_vcc.pin(1).name("VCC");
        s_gnd.pin(1).name("GND");
        s_rst.pin(1).name("RESET_N");
        s_cdet.pin(1).name("CART_EN");
        s_clk.pin(clk_p.out[0]).name("CLK_4M");
        s_ga.pin(ga_p.e[0]).name("E");
        s_ga.pin(ga_p.q[0]).name("Q");
        s_ga.pin(ga_p.vbl[0]).name("VBL");
        s_cpu.pin(cpu_p.irq[0]).name("IRQ_N");
        s_cpu.pin(cpu_p.rw[0]).name("RW");
        for (i, &pin) in cpu_p.a.iter().enumerate() {
            s_cpu.pin(pin).name(&format!("A{}", i));
        }
        for (i, &pin) in cpu_p.d.iter().enumerate() {
            s_cpu.pin(pin).name(&format!("D{}", i));
        }
        s_ga.pin(ga_p.cs_forme[0]).name("CS_FORME_N");
        s_ga.pin(ga_p.cs_couleur[0]).name("CS_COULEUR_N");
        s_ga.pin(ga_p.cs_ram[0]).name("CS_RAM_N");
        s_ga.pin(ga_p.cs_pia[0]).name("CS_PIA_N");
        s_ga.pin(ga_p.cs_rom[0]).name("CS_ROM_N");
        s_ga.pin(ga_p.cs_cart[0]).name("CS_CART_N");
        s_ga.pin(ga_p.we_ram[0]).name("WE_RAM_N");
        s_ga.pin(ga_p.oe_ram[0]).name("OE_RAM_N");
        s_ga.pin(ga_p.vsel[0]).name("VSEL");
        for (i, &pin) in ga_p.border.iter().enumerate() {
            s_ga.pin(pin).name(&format!("BORDER{}", i));
        }
        s_buz.pin(buz_p.input[0]).name("PB0_BUZZER");
        for (i, &pin) in kb_p.addr.iter().enumerate() {
            s_kb.pin(pin).name(&format!("KB_A{}", i));
        }
        s_kb.pin(kb_p.key_out[0]).name("KB_KEY_OUT");
        s_cas.pin(cas_p.motor[0]).name("CA2_K7_MOTOR");
        s_cas.pin(cas_p.data_in[0]).name("PA6_K7_OUT");
        s_cas.pin(cas_p.data_out[0]).name("PA7_K7_IN");

        // Clock & E/Q
        s_clk.pin(clk_p.out[0]).connect(&s_ga.pin(ga_p.clk_4m[0]));
        s_ga.pin(ga_p.e[0]).connect(&s_cpu.pin(cpu_p.e[0]));
        s_ga.pin(ga_p.e[0]).connect(&s_pia.pin(pia_p.e[0]));
        s_ga.pin(ga_p.q[0]).connect(&s_cpu.pin(cpu_p.q[0]));

        // VBL -> PIA CB1
        s_ga.pin(ga_p.vbl[0]).connect(&s_pia.pin(pia_p.cb1[0]));

        // Reset & Cartridge Detect
        s_rst.pin(1).connect(&s_cpu.pin(cpu_p.reset[0]));
        s_rst.pin(1).connect(&s_pia.pin(pia_p.reset[0]));
        s_rst.pin(1).connect(&s_ga.pin(ga_p.reset[0]));
        s_cdet.pin(1).connect(&s_ga.pin(ga_p.cart_en[0]));

        // Power & unused control lines
        s_vcc.pin(1).connect(&s_cpu.pin(cpu_p.vcc[0]));
        s_vcc.pin(1).connect(&s_cpu.pin(cpu_p.nmi[0]));
        s_vcc.pin(1).connect(&s_cpu.pin(cpu_p.firq[0]));
        s_vcc.pin(1).connect(&s_cpu.pin(cpu_p.halt[0]));
        s_vcc.pin(1).connect(&s_pia.pin(pia_p.vcc[0]));
        s_vcc.pin(1).connect(&s_pia.pin(pia_p.cs0[0]));
        s_vcc.pin(1).connect(&s_pia.pin(pia_p.cs1[0]));
        s_vcc.pin(1).connect(&s_pia.pin(pia_p.ca1[0]));
        s_vcc.pin(1).connect(&s_pia.pin(pia_p.cb2[0]));
        s_vcc.pin(1).connect(&s_frm.pin(frm_p.vcc[0]));
        s_vcc.pin(1).connect(&s_frm.pin(frm_p.cs2[0]));
        s_vcc.pin(1).connect(&s_col.pin(col_p.vcc[0]));
        s_vcc.pin(1).connect(&s_col.pin(col_p.cs2[0]));
        s_vcc.pin(1).connect(&s_ram.pin(ram_p.vcc[0]));
        s_vcc.pin(1).connect(&s_rom.pin(rom_p.vcc[0]));
        s_vcc.pin(1).connect(&s_rom.pin(rom_p.vpp[0]));
        s_vcc.pin(1).connect(&s_rom.pin(rom_p.pgm[0]));
        s_vcc.pin(1).connect(&s_crt.pin(crt_p.vcc[0]));
        s_vcc.pin(1).connect(&s_crt.pin(crt_p.vpp[0]));
        s_vcc.pin(1).connect(&s_crt.pin(crt_p.pgm[0]));

        s_gnd.pin(1).connect(&s_cpu.pin(cpu_p.vss[0]));
        s_gnd.pin(1).connect(&s_cpu.pin(cpu_p.tsc[0]));
        s_gnd.pin(1).connect(&s_pia.pin(pia_p.vss[0]));
        s_gnd.pin(1).connect(&s_frm.pin(frm_p.vss[0]));
        s_gnd.pin(1).connect(&s_frm.pin(frm_p.nc[0]));
        s_gnd.pin(1).connect(&s_col.pin(col_p.vss[0]));
        s_gnd.pin(1).connect(&s_col.pin(col_p.nc[0]));
        s_gnd.pin(1).connect(&s_ram.pin(ram_p.vss[0]));
        s_gnd.pin(1).connect(&s_rom.pin(rom_p.gnd[0]));
        s_gnd.pin(1).connect(&s_crt.pin(crt_p.gnd[0]));

        // Address bus
        s_cpu.pins(&cpu_p.a).connect(&s_ga.pins(&ga_p.a));
        s_cpu.pins(&cpu_p.a[0..13]).connect(&s_frm.pins(&frm_p.a));
        s_cpu.pins(&cpu_p.a[0..13]).connect(&s_col.pins(&col_p.a));
        s_cpu.pins(&cpu_p.a[0..15]).connect(&s_ram.pins(&ram_p.a));
        s_cpu.pins(&cpu_p.a[0..14]).connect(&s_rom.pins(&rom_p.a));
        s_cpu.pins(&cpu_p.a[0..14]).connect(&s_crt.pins(&crt_p.a));

        // MO5 PIA register select swap: CPU A0 -> PIA RS1, CPU A1 -> PIA RS0
        s_cpu.pin(cpu_p.a[0]).connect(&s_pia.pin(pia_p.rs1[0]));
        s_cpu.pin(cpu_p.a[1]).connect(&s_pia.pin(pia_p.rs0[0]));

        // R/W#
        s_cpu.pin(cpu_p.rw[0]).connect(&s_ga.pin(ga_p.rw[0]));
        s_cpu.pin(cpu_p.rw[0]).connect(&s_pia.pin(pia_p.rw[0]));

        // Data bus
        s_cpu
            .pins(&cpu_p.d)
            .connect(&s_frm.pins(&frm_p.d))
            .connect(&s_col.pins(&col_p.d))
            .connect(&s_ram.pins(&ram_p.d))
            .connect(&s_rom.pins(&rom_p.o))
            .connect(&s_crt.pins(&crt_p.o))
            .connect(&s_pia.pins(&pia_p.d));

        // Gate Array chip selects & WE#/OE#
        s_ga.pin(ga_p.cs_forme[0]).connect(&s_frm.pin(frm_p.cs1[0]));
        s_ga.pin(ga_p.cs_couleur[0]).connect(&s_col.pin(col_p.cs1[0]));
        s_ga.pin(ga_p.cs_ram[0]).connect(&s_ram.pin(ram_p.ce[0]));
        s_ga.pin(ga_p.cs_pia[0]).connect(&s_pia.pin(pia_p.cs2[0]));
        s_ga.pin(ga_p.cs_rom[0]).connect(&s_rom.pin(rom_p.ce[0]));
        s_ga.pin(ga_p.cs_cart[0]).connect(&s_crt.pin(crt_p.ce[0]));

        s_ga.pin(ga_p.we_ram[0]).connect(&s_frm.pin(frm_p.we[0]));
        s_ga.pin(ga_p.we_ram[0]).connect(&s_col.pin(col_p.we[0]));
        s_ga.pin(ga_p.we_ram[0]).connect(&s_ram.pin(ram_p.we[0]));

        s_ga.pin(ga_p.oe_ram[0]).connect(&s_frm.pin(frm_p.oe[0]));
        s_ga.pin(ga_p.oe_ram[0]).connect(&s_col.pin(col_p.oe[0]));
        s_ga.pin(ga_p.oe_ram[0]).connect(&s_ram.pin(ram_p.oe[0]));
        s_ga.pin(ga_p.oe_ram[0]).connect(&s_rom.pin(rom_p.oe[0]));
        s_ga.pin(ga_p.oe_ram[0]).connect(&s_crt.pin(crt_p.oe[0]));

        // PIA Port A -> Gate Array VSEL & Border
        s_pia.pin(pia_p.pa[0]).connect(&s_ga.pin(ga_p.vsel[0]));
        s_pia.pins(&pia_p.pa[1..5]).connect(&s_ga.pins(&ga_p.border));

        // PIA Port B -> Buzzer (PB0) & Keyboard Matrix (PB1..PB6 -> addr, PB7 <- key_out)
        s_pia.pin(pia_p.pb[0]).connect(&s_buz.pin(buz_p.input[0]));
        s_pia.pins(&pia_p.pb[1..7]).connect(&s_kb.pins(&kb_p.addr));
        s_pia.pin(pia_p.pb[7]).connect(&s_kb.pin(kb_p.key_out[0]));

        // PIA Cassette Port -> CA2 motor (active low), PA6 data out, PA7 data in
        s_ga.pin(ga_p.e[0]).connect(&s_cas.pin(cas_p.clk[0]));
        s_pia.pin(pia_p.ca2[0]).connect(&s_cas.pin(cas_p.motor[0]));
        s_pia.pin(pia_p.pa[6]).connect(&s_cas.pin(cas_p.data_in[0]));
        s_cas.pin(cas_p.data_out[0]).connect(&s_pia.pin(pia_p.pa[7]));

        // Open-drain IRQA# & IRQB# wired-AND to CPU IRQ#
        s_pia.pin(pia_p.irqa[0]).connect(&s_cpu.pin(cpu_p.irq[0]));
        s_pia.pin(pia_p.irqb[0]).connect(&s_cpu.pin(cpu_p.irq[0]));

        let mut wb = board.wire();
        wb.plug(clk_4m.clone()).into(s_clk);
        wb.plug(gate_array.clone()).into(s_ga);
        wb.plug(cpu.clone()).into(s_cpu);
        wb.plug(pia.clone()).into(s_pia);
        wb.plug(keyboard.clone()).into(s_kb);
        wb.plug(buzzer.clone()).into(s_buz);
        wb.plug(cassette.clone()).into(s_cas);
        wb.plug(forme_ram.clone()).into(s_frm);
        wb.plug(couleur_ram.clone()).into(s_col);
        wb.plug(user_ram.clone()).into(s_ram);
        wb.plug(sys_rom.clone()).into(s_rom);
        wb.plug(cart_rom.clone()).into(s_crt);
        wb.plug(vcc).into(s_vcc);
        wb.plug(gnd).into(s_gnd);
        wb.plug(reset_btn.clone()).into(s_rst);
        wb.plug(cart_detect.clone()).into(s_cdet);

        let complete_board = if let Some(path) = vcd_path {
            let file = File::create(path)?;
            wb.complete_with_vcd(BufWriter::new(file))
        } else {
            wb.complete()
        };

        let mut machine = Self {
            board: complete_board,
            clk_4m,
            gate_array,
            cpu,
            pia,
            keyboard,
            buzzer,
            cassette,
            forme_ram,
            couleur_ram,
            user_ram,
            sys_rom,
            cart_rom,
            reset_btn,
            _cart_detect: cart_detect,
            has_cartridge: cartridge_rom.is_some(),
            time_ns: 0,
            total_cycles: 0,
            audio_phase: 0,
            audio_buf: Vec::with_capacity(1024),
            audio_dc_prev_in: 0.0,
            audio_dc_prev_out: 0.0,
            audio_scope: [0i16; 512],
            audio_scope_head: 0,
        };
        machine.reset();
        Ok(machine)
    }

    pub fn reset(&mut self) {
        self.reset_btn.borrow_mut().set(Signal::ZERO);
        for _ in 0..8 {
            self.step_cycle();
        }
        self.reset_btn.borrow_mut().set(Signal::ONE);
    }

    pub fn step_cycle(&mut self) {
        for _ in 0..4 {
            self.clk_4m.borrow_mut().toggle();
            self.board.move_time(Delay::from_nanos(self.time_ns));
            self.board.eval();
            self.time_ns += 250;
        }
        self.total_cycles += 1;

        self.audio_phase += 44_100;
        if self.audio_phase >= 1_000_000 {
            self.audio_phase -= 1_000_000;
            let buz_sample: f32 = if self.buzzer.borrow().state.level {
                16_000.0
            } else {
                -16_000.0
            };
            let tape_sample: f32 = {
                let cas = &self.cassette.borrow().state;
                if cas.tape_audio && cas.motor_on && cas.transport == TransportState::Playing {
                    if cas.audio_level {
                        8_000.0
                    } else {
                        -8_000.0
                    }
                } else {
                    0.0
                }
            };
            let raw = buz_sample + tape_sample;
            let dc_out = raw - self.audio_dc_prev_in + 0.995 * self.audio_dc_prev_out;
            self.audio_dc_prev_in = raw;
            self.audio_dc_prev_out = dc_out;
            let mixed = dc_out.round().clamp(i16::MIN as f32, i16::MAX as f32) as i16;
            self.audio_buf.push(mixed);
            self.audio_scope[self.audio_scope_head] = mixed;
            self.audio_scope_head = (self.audio_scope_head + 1) & 511;
        }
    }

    pub fn step_frame(&mut self) {
        for _ in 0..CYCLES_PER_FRAME {
            self.step_cycle();
        }
    }

    pub fn framebuffer(&self) -> Vec<u32> {
        self.gate_array.borrow().state.framebuffer.clone()
    }

    pub fn set_key(&mut self, scancode: usize, down: bool) {
        self.keyboard.borrow_mut().state.set_scancode(scancode, down);
    }

    pub fn load_tape(&mut self, data: &[u8], filename: String) -> Result<(), String> {
        self.cassette
            .borrow_mut()
            .state
            .load_tape_auto(data, filename)
    }

    pub fn cassette_turbo_active(&self) -> bool {
        let cas = &self.cassette.borrow().state;
        cas.turbo_mode
            && cas.motor_on
            && !cas.paused
            && matches!(
                cas.transport,
                TransportState::Playing | TransportState::Recording
            )
    }

    pub fn take_audio_samples(&mut self) -> Vec<i16> {
        std::mem::take(&mut self.audio_buf)
    }

    pub fn audio_scope_snapshot(&self, out: &mut [i16; 512]) {
        let head = self.audio_scope_head;
        let tail_len = 512 - head;
        out[..tail_len].copy_from_slice(&self.audio_scope[head..]);
        out[tail_len..].copy_from_slice(&self.audio_scope[..head]);
    }

    pub fn total_cycles(&self) -> u64 {
        self.total_cycles
    }

    pub fn write_ppm(&self, path: &Path) -> io::Result<()> {
        let ga = self.gate_array.borrow();
        let fb = &ga.state.framebuffer;
        let mut out = BufWriter::new(File::create(path)?);
        writeln!(out, "P6\n{} {}\n255", SCREEN_WIDTH, SCREEN_HEIGHT)?;
        let mut rgb = Vec::with_capacity(fb.len() * 3);
        for &px in fb {
            rgb.push(((px >> 16) & 0xFF) as u8);
            rgb.push(((px >> 8) & 0xFF) as u8);
            rgb.push((px & 0xFF) as u8);
        }
        out.write_all(&rgb)?;
        out.flush()
    }

    pub fn export_kicad(&self, dir: &Path) -> io::Result<KicadExportPaths> {
        let meta = |reference: &str, value: &str, footprint: &str| {
            Some(KicadComponentMeta {
                reference: String::from(reference),
                value: String::from(value),
                footprint: String::from(footprint),
            })
        };
        // Component order matches exact wb.plug(...) registration in Mo5Machine::new
        let component_meta = vec![
            meta(
                "U10",
                "4MHz_XTAL",
                "Connector_PinHeader_2.54mm:PinHeader_1x01_P2.54mm_Vertical",
            ),
            meta("U2", "EFGJ03L_GateArray", "caemu:DIP-36_W15.24mm"),
            meta("U1", "MC6809E", "Package_DIP:DIP-40_W15.24mm"),
            meta("U3", "MC6821P", "Package_DIP:DIP-40_W15.24mm"),
            meta(
                "J1",
                "MO5_Keyboard",
                "Connector_PinHeader_2.54mm:PinHeader_1x07_P2.54mm_Vertical",
            ),
            meta(
                "SP1",
                "MO5_Buzzer",
                "Connector_PinHeader_2.54mm:PinHeader_1x01_P2.54mm_Vertical",
            ),
            meta(
                "J2",
                "MO5_Cassette",
                "Connector_PinHeader_2.54mm:PinHeader_1x04_P2.54mm_Vertical",
            ),
            meta("U8", "HM6264_Forme", "Package_DIP:DIP-28_W15.24mm"),
            meta("U9", "HM6264_Couleur", "Package_DIP:DIP-28_W15.24mm"),
            meta("U5", "AS6C62256_32K", "Package_DIP:DIP-28_W15.24mm"),
            meta("U6", "27128_SysROM", "Package_DIP:DIP-28_W15.24mm"),
            meta("U7", "27128_MEMO5", "Package_DIP:DIP-28_W15.24mm"),
            meta(
                "PWR1",
                "+5V",
                "Connector_PinHeader_2.54mm:PinHeader_1x01_P2.54mm_Vertical",
            ),
            meta(
                "PWR2",
                "GND",
                "Connector_PinHeader_2.54mm:PinHeader_1x01_P2.54mm_Vertical",
            ),
            meta(
                "SW1",
                "RESET_BTN",
                "Connector_PinHeader_2.54mm:PinHeader_1x01_P2.54mm_Vertical",
            ),
            meta(
                "JP1",
                "CART_DETECT",
                "Connector_PinHeader_2.54mm:PinHeader_1x01_P2.54mm_Vertical",
            ),
        ];

        let opts = KicadExportOptions {
            title: String::from("Thomson MO5 Mainboard (caemu)"),
            company: String::from("caemu"),
            revision: String::from("1.0"),
            component_meta,
        };
        self.board.export_kicad_project(dir, "thomson_mo5", &opts)
    }
}
