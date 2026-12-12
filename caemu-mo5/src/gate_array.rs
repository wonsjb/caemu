use crate::palette::MO5_PALETTE;
use caemu::bus::{Bus, Signal};
use caemu::component::{Component, In, InBus, Out};
use caemu::delay::Delay;
use caemu_components::memory::SRAM8K;
use caemu_macro::comp;

use std::cell::RefCell;
use std::rc::Rc;

pub const SCREEN_WIDTH: usize = 352;
pub const SCREEN_HEIGHT: usize = 232;
pub const ACTIVE_WIDTH: usize = 320;
pub const ACTIVE_HEIGHT: usize = 200;
pub const BORDER_X: usize = 16;
pub const BORDER_Y: usize = 16;

pub struct GateArrayState {
    pub phase: u8,
    pub cycle_in_line: u16,
    pub scanline: u16,
    pub frame_count: u64,
    pub framebuffer: Vec<u32>,
    last_clk: Signal,
    current_e: Signal,
    current_q: Signal,
    initialized: bool,
    forme_ram: Option<Rc<RefCell<SRAM8K>>>,
    couleur_ram: Option<Rc<RefCell<SRAM8K>>>,
}

impl GateArrayState {
    fn new() -> Self {
        Self {
            phase: 0,
            cycle_in_line: 0,
            scanline: 0,
            frame_count: 0,
            framebuffer: vec![0; SCREEN_WIDTH * SCREEN_HEIGHT],
            last_clk: Signal::HIGH,
            current_e: Signal::ZERO,
            current_q: Signal::ZERO,
            initialized: false,
            forme_ram: None,
            couleur_ram: None,
        }
    }

    pub fn attach_vram(&mut self, forme: Rc<RefCell<SRAM8K>>, couleur: Rc<RefCell<SRAM8K>>) {
        self.forme_ram = Some(forme);
        self.couleur_ram = Some(couleur);
    }

    fn render_scanline(&mut self, scanline: usize, border_idx: usize) {
        const VIS_START: usize = 40;
        const ACT_START: usize = VIS_START + BORDER_Y;
        const ACT_END: usize = ACT_START + ACTIVE_HEIGHT;
        const VIS_END: usize = ACT_END + BORDER_Y;

        if !(VIS_START..VIS_END).contains(&scanline) {
            return;
        }
        let vis_y = scanline - VIS_START;
        let row_start = vis_y * SCREEN_WIDTH;
        let border_rgb = MO5_PALETTE[border_idx & 0x0F];

        if !(ACT_START..ACT_END).contains(&scanline) {
            for px in &mut self.framebuffer[row_start..row_start + SCREEN_WIDTH] {
                *px = border_rgb;
            }
            return;
        }

        for x in 0..BORDER_X {
            self.framebuffer[row_start + x] = border_rgb;
            self.framebuffer[row_start + BORDER_X + ACTIVE_WIDTH + x] = border_rgb;
        }

        let active_y = scanline - ACT_START;
        if let (Some(forme_rc), Some(couleur_rc)) = (&self.forme_ram, &self.couleur_ram) {
            let forme = forme_rc.borrow();
            let couleur = couleur_rc.borrow();
            let base = active_y * 40;
            for col in 0..40 {
                let offset = base + col;
                let pixels = forme.state.mem[offset];
                let attr = couleur.state.mem[offset];
                let fg = MO5_PALETTE[((attr >> 4) & 0x0F) as usize];
                let bg = MO5_PALETTE[(attr & 0x0F) as usize];
                let dst = row_start + BORDER_X + col * 8;
                for b in 0..8 {
                    self.framebuffer[dst + b] = if (pixels & (0x80 >> b)) != 0 { fg } else { bg };
                }
            }
        }
    }
}

/// Thomson MO5 Gate Array (EFGJ03L / MA4Q-1200): E/Q clock, PAL video, and address decoding
#[comp]
pub struct MO5GateArray {
    clk_4m: In<1>,
    a: In<2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17>,
    rw: In<18>,
    vsel: In<19>,
    border: In<20, 21, 22, 23>,
    reset: In<24>,
    cart_en: In<25>,
    e: Out<26>,
    q: Out<27>,
    cs_forme: Out<28>,
    cs_couleur: Out<29>,
    cs_ram: Out<30>,
    cs_pia: Out<31>,
    cs_rom: Out<32>,
    cs_cart: Out<33>,
    we_ram: Out<34>,
    oe_ram: Out<35>,
    vbl: Out<36>,

    pub state: GateArrayState,
}

impl Component for MO5GateArray {
    fn eval(&mut self) -> Delay {
        let clk = self.clk_4m.get();
        let reset_active = self.reset.get() == Signal::ZERO;

        if !self.state.initialized {
            self.state.initialized = true;
            self.state.current_e = Signal::ZERO;
            self.state.current_q = Signal::ZERO;
            if clk != Signal::HIGH {
                self.state.last_clk = clk;
            }
        } else if clk != Signal::HIGH && clk != self.state.last_clk {
            self.state.last_clk = clk;
            let phase = self.state.phase;
            self.state.phase = (phase + 1) & 3;
            match phase {
                0 => {
                    self.state.current_q = Signal::ONE;
                    self.state.current_e = Signal::ZERO;
                }
                1 => {
                    self.state.current_q = Signal::ONE;
                    self.state.current_e = Signal::ONE;
                }
                2 => {
                    self.state.current_q = Signal::ZERO;
                    self.state.current_e = Signal::ONE;
                }
                _ => {
                    self.state.current_q = Signal::ZERO;
                    self.state.current_e = Signal::ZERO;
                    if self.state.cycle_in_line == 0 {
                        let sl = self.state.scanline as usize;
                        if (40..272).contains(&sl) {
                            let border_idx = (self.border.get_u8() as usize) & 0x0F;
                            self.state.render_scanline(sl, border_idx);
                        }
                    }
                    self.state.cycle_in_line += 1;
                    if self.state.cycle_in_line >= 64 {
                        self.state.cycle_in_line = 0;
                        self.state.scanline += 1;
                        if self.state.scanline >= 312 {
                            self.state.scanline = 0;
                            self.state.frame_count += 1;
                        }
                    }
                }
            }
        }

        self.e.set(self.state.current_e);
        self.q.set(self.state.current_q);

        let vbl_sig = if self.state.scanline == 256 && self.state.cycle_in_line < 4 {
            Signal::ONE
        } else {
            Signal::ZERO
        };
        self.vbl.set(vbl_sig);

        let mut cs_forme = Signal::ONE;
        let mut cs_couleur = Signal::ONE;
        let mut cs_ram = Signal::ONE;
        let mut cs_pia = Signal::ONE;
        let mut cs_rom = Signal::ONE;
        let mut cs_cart = Signal::ONE;
        let mut we_ram = Signal::ONE;
        let mut oe_ram = Signal::ONE;

        if !reset_active {
            let addr = self.a.get_u16();
            if (addr & 0xFFFC) == 0xA7C0 {
                cs_pia = Signal::ZERO;
            }

            if self.state.current_e == Signal::ONE {
                let rw = self.rw.get();
                match addr {
                    0x0000..=0x1FFF => {
                        if self.vsel.get() == Signal::ONE {
                            cs_forme = Signal::ZERO;
                        } else {
                            cs_couleur = Signal::ZERO;
                        }
                    }
                    0x2000..=0x9FFF => {
                        cs_ram = Signal::ZERO;
                    }
                    0xB000..=0xEFFF => {
                        if self.cart_en.get() == Signal::ONE {
                            cs_cart = Signal::ZERO;
                        } else if addr >= 0xC000 {
                            cs_rom = Signal::ZERO;
                        }
                    }
                    0xF000..=0xFFFF => {
                        cs_rom = Signal::ZERO;
                    }
                    _ => {}
                }

                if rw == Signal::ZERO {
                    we_ram = Signal::ZERO;
                } else if rw == Signal::ONE {
                    oe_ram = Signal::ZERO;
                }
            }
        }

        self.cs_forme.set(cs_forme);
        self.cs_couleur.set(cs_couleur);
        self.cs_ram.set(cs_ram);
        self.cs_pia.set(cs_pia);
        self.cs_rom.set(cs_rom);
        self.cs_cart.set(cs_cart);
        self.we_ram.set(we_ram);
        self.oe_ram.set(oe_ram);

        Delay::from_nanos(15)
    }
}
