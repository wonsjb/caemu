use crate::cassette::TransportState;
use crate::gate_array::{SCREEN_HEIGHT, SCREEN_WIDTH};
use crate::machine::{
    Mo5Machine, COMP_BUZZER, COMP_CART_ROM, COMP_CASSETTE, COMP_CLK, COMP_COULEUR_RAM, COMP_CPU,
    COMP_FORME_RAM, COMP_GATE_ARRAY, COMP_KEYBOARD, COMP_PIA, COMP_SYS_ROM, COMP_USER_RAM,
};
use crate::palette::MO5_PALETTE;
use crate::tape_ui::{draw_text, fit_aspect_rect, truncate_ascii};

use caemu::bus::Signal;
use sdl2::pixels::Color;
use sdl2::rect::{Point, Rect};
use sdl2::render::{Canvas, Texture};
use sdl2::video::Window;

pub const NUM_BOARD_COMPS: usize = 12;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BoardAction {
    ExportKicad,
    ToggleScreen,
    TogglePause,
    StepCycle,
    StepFrame,
}

#[derive(Clone, Copy)]
struct ChipMeta {
    comp_idx: usize,
    designator: &'static str,
    title: &'static str,
    norm_rect: (f32, f32, f32, f32), // x, y, w, h in 0..1 of pcb_rect
}

const CHIP_META: [ChipMeta; NUM_BOARD_COMPS] = [
    ChipMeta {
        comp_idx: COMP_CLK,
        designator: "U10",
        title: "4MHZ XTAL",
        norm_rect: (0.03, 0.04, 0.21, 0.14),
    },
    ChipMeta {
        comp_idx: COMP_GATE_ARRAY,
        designator: "U2",
        title: "EFGJ03L GA",
        norm_rect: (0.03, 0.24, 0.21, 0.30),
    },
    ChipMeta {
        comp_idx: COMP_CPU,
        designator: "U1",
        title: "MC6809E CPU",
        norm_rect: (0.03, 0.60, 0.21, 0.35),
    },
    ChipMeta {
        comp_idx: COMP_PIA,
        designator: "U3",
        title: "MC6821 PIA",
        norm_rect: (0.72, 0.42, 0.25, 0.30),
    },
    ChipMeta {
        comp_idx: COMP_KEYBOARD,
        designator: "J1",
        title: "KEYBD",
        norm_rect: (0.71, 0.78, 0.08, 0.18),
    },
    ChipMeta {
        comp_idx: COMP_BUZZER,
        designator: "SP1",
        title: "BUZZ",
        norm_rect: (0.80, 0.78, 0.08, 0.18),
    },
    ChipMeta {
        comp_idx: COMP_CASSETTE,
        designator: "J2",
        title: "LEP K7",
        norm_rect: (0.89, 0.78, 0.08, 0.18),
    },
    ChipMeta {
        comp_idx: COMP_FORME_RAM,
        designator: "U8",
        title: "8K FORME",
        norm_rect: (0.30, 0.69, 0.18, 0.26),
    },
    ChipMeta {
        comp_idx: COMP_COULEUR_RAM,
        designator: "U9",
        title: "8K COUL",
        norm_rect: (0.50, 0.69, 0.18, 0.26),
    },
    ChipMeta {
        comp_idx: COMP_USER_RAM,
        designator: "U5",
        title: "62256 32K RAM",
        norm_rect: (0.30, 0.37, 0.34, 0.27),
    },
    ChipMeta {
        comp_idx: COMP_SYS_ROM,
        designator: "U6",
        title: "27128 ROM",
        norm_rect: (0.30, 0.05, 0.18, 0.27),
    },
    ChipMeta {
        comp_idx: COMP_CART_ROM,
        designator: "U7",
        title: "27128 CART",
        norm_rect: (0.50, 0.05, 0.18, 0.27),
    },
];

#[derive(Clone, Copy, Debug)]
pub struct BoardLayout {
    pub area: Rect,
    pub toolbar_rect: Rect,
    pub pcb_rect: Rect,
    pub inspector_rect: Rect,
    pub pip_frame_rect: Rect,
    pub pip_screen_rect: Rect,
    pub chip_rects: [Rect; NUM_BOARD_COMPS],
    pub actions: [(BoardAction, Rect); 5],
}

impl BoardLayout {
    pub fn compute(area: Rect) -> Self {
        let w = area.width().max(320) as i32;
        let h = area.height().max(240) as i32;
        let toolbar_h = 28i32;
        let insp_h = (h * 29 / 100).clamp(124, 210);
        let pcb_h = (h - toolbar_h - insp_h).max(120);

        let toolbar_rect = Rect::new(area.x(), area.y(), w as u32, toolbar_h as u32);
        let pcb_rect = Rect::new(area.x(), area.y() + toolbar_h, w as u32, pcb_h as u32);
        let inspector_rect = Rect::new(
            area.x(),
            pcb_rect.bottom(),
            w as u32,
            (area.bottom() - pcb_rect.bottom()).max(40) as u32,
        );

        // Right-aligned toolbar action buttons
        let btn_specs = [
            (BoardAction::StepFrame, 60),
            (BoardAction::StepCycle, 60),
            (BoardAction::TogglePause, 50),
            (BoardAction::ToggleScreen, 72),
            (BoardAction::ExportKicad, 44),
        ];
        let mut bx = toolbar_rect.right() - 6;
        let mut actions = [
            (BoardAction::ExportKicad, Rect::new(0, 0, 0, 0)),
            (BoardAction::ToggleScreen, Rect::new(0, 0, 0, 0)),
            (BoardAction::TogglePause, Rect::new(0, 0, 0, 0)),
            (BoardAction::StepCycle, Rect::new(0, 0, 0, 0)),
            (BoardAction::StepFrame, Rect::new(0, 0, 0, 0)),
        ];
        for (idx, &(act, bw)) in btn_specs.iter().enumerate() {
            bx -= bw;
            let r = Rect::new(bx, toolbar_rect.y() + 4, bw as u32, 20);
            actions[4 - idx] = (act, r);
            bx -= 4;
        }

        // Top-right PiP MO5 display inside PCB canvas
        let pip_max_w = (w * 28 / 100).clamp(128, 224);
        let pip_max_h = (pcb_h * 34 / 100).clamp(86, 148);
        let pip_frame_rect = Rect::new(
            pcb_rect.right() - pip_max_w - 8,
            pcb_rect.y() + 6,
            pip_max_w as u32,
            pip_max_h as u32,
        );
        let pip_screen_rect = fit_aspect_rect(
            pip_frame_rect.x() + 2,
            pip_frame_rect.y() + 14,
            pip_max_w - 4,
            pip_max_h - 16,
            SCREEN_WIDTH,
            SCREEN_HEIGHT,
        );

        let mut chip_rects = [Rect::new(0, 0, 0, 0); NUM_BOARD_COMPS];
        for meta in &CHIP_META {
            let (nx, ny, nw, nh) = meta.norm_rect;
            let x = pcb_rect.x() + (nx * w as f32).round() as i32;
            let y = pcb_rect.y() + (ny * pcb_h as f32).round() as i32;
            let cw = ((nw * w as f32).round() as i32).max(24) as u32;
            let ch = ((nh * pcb_h as f32).round() as i32).max(24) as u32;
            chip_rects[meta.comp_idx] = Rect::new(x, y, cw, ch);
        }

        Self {
            area,
            toolbar_rect,
            pcb_rect,
            inspector_rect,
            pip_frame_rect,
            pip_screen_rect,
            chip_rects,
            actions,
        }
    }

    pub fn hit_action(&self, px: i32, py: i32) -> Option<BoardAction> {
        let pt = Point::new(px, py);
        for &(act, rect) in &self.actions {
            if rect.width() > 0 && rect.contains_point(pt) {
                return Some(act);
            }
        }
        None
    }

    pub fn hit_pip(&self, px: i32, py: i32) -> bool {
        self.pip_frame_rect.contains_point(Point::new(px, py))
    }

    pub fn hit_chip(&self, px: i32, py: i32) -> Option<usize> {
        let pt = Point::new(px, py);
        for (idx, rect) in self.chip_rects.iter().enumerate() {
            if rect.contains_point(pt) {
                return Some(idx);
            }
        }
        None
    }
}

pub struct BoardUi {
    pub selected_comp: usize,
    pub hover_comp: Option<usize>,
    pub hover_action: Option<BoardAction>,
    pub status_banner: Option<(String, u16)>,
    pub signals: Vec<Signal>,
    pub toggles: Vec<u32>,
    pub smooth_activity: Vec<f32>,

    comp_wires: Vec<Vec<usize>>,
    comp_pin_names: Vec<Vec<String>>,

    a_wires: [usize; 16],
    d_wires: [usize; 8],
    rw_wire: usize,
    e_wire: usize,
    q_wire: usize,
    irq_wire: usize,
    cs_rom: usize,
    cs_cart: usize,
    cs_ram: usize,
    cs_forme: usize,
    cs_couleur: usize,
    cs_pia: usize,
    we_wire: usize,
    oe_wire: usize,
    vbl_wire: usize,
    vsel_wire: usize,
    ca2_wire: usize,
    pa6_wire: usize,
    pa7_wire: usize,
    pb0_wire: usize,
    kb_wires: Vec<usize>,
}

impl BoardUi {
    pub fn new(machine: &Mo5Machine) -> Self {
        let mut comp_wires = Vec::with_capacity(NUM_BOARD_COMPS);
        let mut comp_pin_names = Vec::with_capacity(NUM_BOARD_COMPS);
        for c in 0..NUM_BOARD_COMPS {
            let wires = machine.board.component_pin_wires(c);
            let names = (1..=wires.len())
                .map(|p| machine.board.component_pin_name(c, p))
                .collect();
            comp_wires.push(wires);
            comp_pin_names.push(names);
        }

        let wire_of = |comp: usize, pin_1based: usize| -> usize {
            comp_wires
                .get(comp)
                .and_then(|w| w.get(pin_1based - 1))
                .copied()
                .unwrap_or(0)
        };

        let cpu_p = machine.cpu.borrow().get_pins();
        let ga_p = machine.gate_array.borrow().get_pins();
        let pia_p = machine.pia.borrow().get_pins();
        let kb_p = machine.keyboard.borrow().get_pins();

        let mut a_wires = [0usize; 16];
        for (i, &pin) in cpu_p.a.iter().enumerate() {
            a_wires[i] = wire_of(COMP_CPU, pin);
        }
        let mut d_wires = [0usize; 8];
        for (i, &pin) in cpu_p.d.iter().enumerate() {
            d_wires[i] = wire_of(COMP_CPU, pin);
        }

        let mut kb_wires = Vec::with_capacity(7);
        for &pin in &kb_p.addr {
            kb_wires.push(wire_of(COMP_KEYBOARD, pin));
        }
        kb_wires.push(wire_of(COMP_KEYBOARD, kb_p.key_out[0]));

        let n_wires = machine.board.wire_count();
        let mut signals = Vec::with_capacity(n_wires);
        machine.board.wire_signals(&mut signals);

        let rw_wire = wire_of(COMP_CPU, cpu_p.rw[0]);
        let e_wire = wire_of(COMP_GATE_ARRAY, ga_p.e[0]);
        let q_wire = wire_of(COMP_GATE_ARRAY, ga_p.q[0]);
        let irq_wire = wire_of(COMP_CPU, cpu_p.irq[0]);
        let cs_rom = wire_of(COMP_GATE_ARRAY, ga_p.cs_rom[0]);
        let cs_cart = wire_of(COMP_GATE_ARRAY, ga_p.cs_cart[0]);
        let cs_ram = wire_of(COMP_GATE_ARRAY, ga_p.cs_ram[0]);
        let cs_forme = wire_of(COMP_GATE_ARRAY, ga_p.cs_forme[0]);
        let cs_couleur = wire_of(COMP_GATE_ARRAY, ga_p.cs_couleur[0]);
        let cs_pia = wire_of(COMP_GATE_ARRAY, ga_p.cs_pia[0]);
        let we_wire = wire_of(COMP_GATE_ARRAY, ga_p.we_ram[0]);
        let oe_wire = wire_of(COMP_GATE_ARRAY, ga_p.oe_ram[0]);
        let vbl_wire = wire_of(COMP_GATE_ARRAY, ga_p.vbl[0]);
        let vsel_wire = wire_of(COMP_GATE_ARRAY, ga_p.vsel[0]);
        let ca2_wire = wire_of(COMP_PIA, pia_p.ca2[0]);
        let pa6_wire = wire_of(COMP_PIA, pia_p.pa[6]);
        let pa7_wire = wire_of(COMP_PIA, pia_p.pa[7]);
        let pb0_wire = wire_of(COMP_PIA, pia_p.pb[0]);

        Self {
            selected_comp: COMP_CPU,
            hover_comp: None,
            hover_action: None,
            status_banner: None,
            signals,
            toggles: vec![0; n_wires],
            smooth_activity: vec![0.0; n_wires],
            comp_wires,
            comp_pin_names,
            a_wires,
            d_wires,
            rw_wire,
            e_wire,
            q_wire,
            irq_wire,
            cs_rom,
            cs_cart,
            cs_ram,
            cs_forme,
            cs_couleur,
            cs_pia,
            we_wire,
            oe_wire,
            vbl_wire,
            vsel_wire,
            ca2_wire,
            pa6_wire,
            pa7_wire,
            pb0_wire,
            kb_wires,
        }
    }

    pub fn set_banner(&mut self, msg: impl Into<String>) {
        self.status_banner = Some((msg.into(), 220));
    }

    pub fn tick_banner(&mut self) {
        if let Some((_, ttl)) = &mut self.status_banner {
            if *ttl <= 1 {
                self.status_banner = None;
            } else {
                *ttl -= 1;
            }
        }
    }

    pub fn sample(&mut self, machine: &mut Mo5Machine, stepped: bool) {
        machine.board.wire_signals(&mut self.signals);
        if stepped {
            machine.board.take_wire_toggles(&mut self.toggles);
            for (i, sa) in self.smooth_activity.iter_mut().enumerate() {
                let tog = self.toggles.get(i).copied().unwrap_or(0);
                if tog > 0 {
                    let boost = ((tog as f32).ln_1p() / 4.0).clamp(0.45, 1.0);
                    *sa = (*sa * 0.55 + boost * 0.45).max(boost.min(1.0));
                } else {
                    *sa *= 0.82;
                }
            }
        }
    }

    fn bus_u16(&self, wires: &[usize; 16]) -> u16 {
        let mut val = 0u16;
        for (i, &w) in wires.iter().enumerate() {
            if self.sig(w) == Signal::ONE {
                val |= 1 << i;
            }
        }
        val
    }

    fn bus_u8(&self, wires: &[usize; 8]) -> u8 {
        let mut val = 0u8;
        for (i, &w) in wires.iter().enumerate() {
            if self.sig(w) == Signal::ONE {
                val |= 1 << i;
            }
        }
        val
    }

    #[inline]
    fn sig(&self, wire: usize) -> Signal {
        self.signals.get(wire).copied().unwrap_or(Signal::HIGH)
    }

    #[inline]
    fn act(&self, wire: usize) -> f32 {
        self.smooth_activity.get(wire).copied().unwrap_or(0.0)
    }

    fn max_bus_act(&self, wires: &[usize]) -> f32 {
        wires.iter().map(|&w| self.act(w)).fold(0.0f32, f32::max)
    }

    fn comp_activity(&self, comp_idx: usize) -> f32 {
        match comp_idx {
            COMP_SYS_ROM if self.sig(self.cs_rom) == Signal::ZERO => 1.0,
            COMP_CART_ROM if self.sig(self.cs_cart) == Signal::ZERO => 1.0,
            COMP_USER_RAM if self.sig(self.cs_ram) == Signal::ZERO => 1.0,
            COMP_FORME_RAM if self.sig(self.cs_forme) == Signal::ZERO => 1.0,
            COMP_COULEUR_RAM if self.sig(self.cs_couleur) == Signal::ZERO => 1.0,
            COMP_PIA if self.sig(self.cs_pia) == Signal::ZERO => 1.0,
            _ => self
                .comp_wires
                .get(comp_idx)
                .map(|ws| self.max_bus_act(ws))
                .unwrap_or(0.0),
        }
    }

    pub fn render(
        &self,
        canvas: &mut Canvas<Window>,
        layout: &BoardLayout,
        machine: &Mo5Machine,
        screen_tex: &Texture<'_>,
        sim_paused: bool,
    ) -> Result<(), String> {
        // 1. Top Toolbar
        canvas.set_draw_color(Color::RGB(20, 24, 30));
        let _ = canvas.fill_rect(layout.toolbar_rect);
        canvas.set_draw_color(Color::RGB(54, 62, 74));
        let _ = canvas.draw_line(
            Point::new(layout.toolbar_rect.x(), layout.toolbar_rect.bottom() - 1),
            Point::new(layout.toolbar_rect.right(), layout.toolbar_rect.bottom() - 1),
        );

        let a_val = self.bus_u16(&self.a_wires);
        let d_val = self.bus_u8(&self.d_wires);
        let rw_str = if self.sig(self.rw_wire) == Signal::ONE {
            "R"
        } else {
            "W"
        };
        let active_wires = self.toggles.iter().filter(|&&c| c > 0).count();
        let stats = format!(
            "MO5 PCB  A:${:04X} D:${:02X} {}  ACT:{}/{}",
            a_val,
            d_val,
            rw_str,
            active_wires,
            self.signals.len()
        );
        let left_limit = layout.actions[0].1.x() - layout.toolbar_rect.x() - 12;
        let max_chars = (left_limit.max(60) / 6) as usize;
        draw_text(
            canvas,
            layout.toolbar_rect.x() + 8,
            layout.toolbar_rect.y() + 10,
            1,
            Color::RGB(240, 212, 76),
            &truncate_ascii(&stats, max_chars),
        );

        for &(act, rect) in &layout.actions {
            let hovered = self.hover_action == Some(act);
            let (label, active) = match act {
                BoardAction::ExportKicad => ("KICAD", false),
                BoardAction::ToggleScreen => ("SCREEN:F3", false),
                BoardAction::TogglePause => (if sim_paused { "RUN" } else { "PAUSE" }, sim_paused),
                BoardAction::StepCycle => ("+1 CYC", false),
                BoardAction::StepFrame => ("+1 FRM", false),
            };
            canvas.set_draw_color(if active {
                Color::RGB(165, 82, 34)
            } else if hovered {
                Color::RGB(64, 74, 92)
            } else {
                Color::RGB(38, 44, 54)
            });
            let _ = canvas.fill_rect(rect);
            canvas.set_draw_color(if hovered {
                Color::RGB(245, 215, 80)
            } else {
                Color::RGB(90, 102, 120)
            });
            let _ = canvas.draw_rect(rect);
            draw_text(
                canvas,
                rect.x() + 5,
                rect.y() + 6,
                1,
                Color::RGB(238, 242, 246),
                label,
            );
        }

        // 2. PCB Solder-Mask Surface & Silkscreen
        let pcb = layout.pcb_rect;
        canvas.set_draw_color(Color::RGB(14, 48, 30));
        let _ = canvas.fill_rect(pcb);
        canvas.set_draw_color(Color::RGB(32, 92, 56));
        let _ = canvas.draw_rect(Rect::new(
            pcb.x() + 3,
            pcb.y() + 3,
            pcb.width().saturating_sub(6),
            pcb.height().saturating_sub(6),
        ));
        // PCB gold mounting holes
        for &(mx, my) in &[
            (pcb.x() + 10, pcb.y() + 10),
            (pcb.right() - 10, pcb.bottom() - 10),
            (pcb.x() + 10, pcb.bottom() - 10),
        ] {
            canvas.set_draw_color(Color::RGB(178, 148, 66));
            let _ = canvas.fill_rect(Rect::new(mx - 3, my - 3, 6, 6));
            canvas.set_draw_color(Color::RGB(8, 20, 14));
            let _ = canvas.fill_rect(Rect::new(mx - 1, my - 1, 2, 2));
        }

        // 3. Real-Time PCB Traces
        self.draw_traces(canvas, layout);

        // 4. PiP Mini MO5 Screen in top-right PCB corner
        canvas.set_draw_color(Color::RGB(18, 22, 26));
        let _ = canvas.fill_rect(layout.pip_frame_rect);
        canvas.set_draw_color(Color::RGB(96, 118, 106));
        let _ = canvas.draw_rect(layout.pip_frame_rect);
        draw_text(
            canvas,
            layout.pip_frame_rect.x() + 5,
            layout.pip_frame_rect.y() + 4,
            1,
            Color::RGB(235, 210, 78),
            "MO5 DISPLAY [F3]",
        );
        canvas.copy(screen_tex, None, Some(layout.pip_screen_rect))?;

        // 5. IC Packages & Live Pin Dots
        for meta in &CHIP_META {
            self.draw_chip(canvas, layout, meta, machine);
        }

        // 6. Bottom Pin & Register Inspector Drawer
        self.draw_inspector(canvas, layout, machine);

        if let Some((msg, _)) = &self.status_banner {
            let bx = pcb.x() + 14;
            let by = pcb.y() + 6;
            let max_chars = ((pcb.width() as i32 - layout.pip_frame_rect.width() as i32 - 36).max(60) / 6) as usize;
            let text = truncate_ascii(msg, max_chars);
            let bw = (text.len() as i32 * 6 + 10).max(64) as u32;
            let banner_rect = Rect::new(bx, by, bw, 18);
            canvas.set_draw_color(Color::RGB(24, 52, 34));
            let _ = canvas.fill_rect(banner_rect);
            canvas.set_draw_color(Color::RGB(120, 235, 145));
            let _ = canvas.draw_rect(banner_rect);
            draw_text(canvas, bx + 5, by + 5, 1, Color::RGB(235, 255, 240), &text);
        }

        Ok(())
    }

    fn draw_traces(&self, canvas: &mut Canvas<Window>, layout: &BoardLayout) {
        let focus = self.hover_comp.unwrap_or(self.selected_comp);
        let rc = &layout.chip_rects;

        let addr_act = self.max_bus_act(&self.a_wires);
        let data_act = self.max_bus_act(&self.d_wires);

        // Address Bus backbone (CPU -> Gate Array -> Memories)
        let bus_x = (rc[COMP_CPU].right() + rc[COMP_USER_RAM].x()) / 2 - 4;
        let addr_col = trace_color(
            Signal::ONE,
            addr_act,
            Color::RGB(155, 132, 46),
            Color::RGB(255, 224, 90),
            focus == COMP_CPU
                || focus == COMP_GATE_ARRAY
                || matches!(
                    focus,
                    COMP_SYS_ROM | COMP_CART_ROM | COMP_USER_RAM | COMP_FORME_RAM | COMP_COULEUR_RAM
                ),
        );
        let cpu_top_y = rc[COMP_CPU].y() + rc[COMP_CPU].height() as i32 / 3;
        let ga_mid_y = rc[COMP_GATE_ARRAY].y() + rc[COMP_GATE_ARRAY].height() as i32 / 2;
        draw_thick_orth(
            canvas,
            &[
                Point::new(rc[COMP_CPU].right(), cpu_top_y),
                Point::new(bus_x, cpu_top_y),
                Point::new(bus_x, rc[COMP_SYS_ROM].y() + 18),
                Point::new(rc[COMP_SYS_ROM].x(), rc[COMP_SYS_ROM].y() + 18),
            ],
            3,
            addr_col,
        );
        draw_thick_orth(
            canvas,
            &[
                Point::new(rc[COMP_GATE_ARRAY].right(), ga_mid_y),
                Point::new(bus_x, ga_mid_y),
            ],
            2,
            addr_col,
        );
        draw_thick_orth(
            canvas,
            &[
                Point::new(bus_x, rc[COMP_USER_RAM].y() + 16),
                Point::new(rc[COMP_USER_RAM].x(), rc[COMP_USER_RAM].y() + 16),
            ],
            2,
            addr_col,
        );
        draw_thick_orth(
            canvas,
            &[
                Point::new(bus_x, rc[COMP_SYS_ROM].y() + 18),
                Point::new(bus_x, rc[COMP_FORME_RAM].y() + 18),
                Point::new(rc[COMP_FORME_RAM].x(), rc[COMP_FORME_RAM].y() + 18),
            ],
            2,
            addr_col,
        );

        // Data Bus backbone (CPU <-> Memories <-> PIA)
        let db_x = bus_x + 7;
        let db_y_bot = rc[COMP_CPU].y() + rc[COMP_CPU].height() as i32 * 2 / 3;
        let data_col = trace_color(
            Signal::ONE,
            data_act,
            Color::RGB(44, 128, 138),
            Color::RGB(88, 240, 255),
            focus == COMP_CPU || focus == COMP_PIA || matches!(focus, 7..=11),
        );
        let pia_y_in = rc[COMP_PIA].y() + rc[COMP_PIA].height() as i32 / 2;
        draw_thick_orth(
            canvas,
            &[
                Point::new(rc[COMP_CPU].right(), db_y_bot),
                Point::new(db_x, db_y_bot),
                Point::new(db_x, rc[COMP_USER_RAM].y() + 34),
                Point::new(rc[COMP_USER_RAM].x(), rc[COMP_USER_RAM].y() + 34),
            ],
            3,
            data_col,
        );
        draw_thick_orth(
            canvas,
            &[
                Point::new(rc[COMP_USER_RAM].right(), pia_y_in),
                Point::new(rc[COMP_PIA].x(), pia_y_in),
            ],
            3,
            data_col,
        );
        draw_thick_orth(
            canvas,
            &[
                Point::new(rc[COMP_SYS_ROM].right(), rc[COMP_SYS_ROM].y() + 22),
                Point::new(rc[COMP_CART_ROM].x(), rc[COMP_CART_ROM].y() + 22),
            ],
            2,
            data_col,
        );
        draw_thick_orth(
            canvas,
            &[
                Point::new(rc[COMP_FORME_RAM].right(), rc[COMP_FORME_RAM].y() + 22),
                Point::new(rc[COMP_COULEUR_RAM].x(), rc[COMP_COULEUR_RAM].y() + 22),
            ],
            2,
            data_col,
        );

        // 4 MHz CLK -> Gate Array, E/Q -> CPU & PIA
        let clk_col = trace_color(
            self.sig(self.e_wire),
            self.act(self.e_wire),
            Color::RGB(56, 120, 74),
            Color::RGB(115, 255, 145),
            focus == COMP_CLK || focus == COMP_GATE_ARRAY || focus == COMP_CPU,
        );
        let clk_cx = rc[COMP_CLK].x() + rc[COMP_CLK].width() as i32 / 2;
        let ga_cx = rc[COMP_GATE_ARRAY].x() + rc[COMP_GATE_ARRAY].width() as i32 / 2;
        draw_thick_orth(
            canvas,
            &[
                Point::new(clk_cx, rc[COMP_CLK].bottom()),
                Point::new(clk_cx, rc[COMP_GATE_ARRAY].y()),
            ],
            2,
            clk_col,
        );
        draw_thick_orth(
            canvas,
            &[
                Point::new(ga_cx, rc[COMP_GATE_ARRAY].bottom()),
                Point::new(ga_cx, rc[COMP_CPU].y()),
            ],
            2,
            clk_col,
        );

        // Chip Select Traces from Gate Array (highlighted when low / selected!)
        let cs_targets = [
            (self.cs_rom, COMP_SYS_ROM, -12),
            (self.cs_cart, COMP_CART_ROM, -6),
            (self.cs_ram, COMP_USER_RAM, 0),
            (self.cs_forme, COMP_FORME_RAM, 6),
            (self.cs_couleur, COMP_COULEUR_RAM, 12),
            (self.cs_pia, COMP_PIA, 18),
        ];
        for &(wire, target_comp, dy) in &cs_targets {
            let active_low = self.sig(wire) == Signal::ZERO;
            let boost = if active_low { 1.0 } else { self.act(wire) };
            let col = trace_color(
                self.sig(wire),
                boost,
                Color::RGB(42, 84, 58),
                Color::RGB(255, 185, 65),
                focus == COMP_GATE_ARRAY || focus == target_comp,
            );
            let sy = ga_mid_y + dy;
            let ty = rc[target_comp].y() + 10;
            draw_thick_orth(
                canvas,
                &[
                    Point::new(rc[COMP_GATE_ARRAY].right(), sy),
                    Point::new(bus_x - 8, sy),
                    Point::new(bus_x - 8, ty),
                    Point::new(rc[target_comp].x(), ty),
                ],
                1,
                col,
            );
        }

        // VBL -> PIA CB1 & PIA IRQ# -> CPU IRQ#
        let irq_col = trace_color(
            self.sig(self.irq_wire),
            if self.sig(self.irq_wire) == Signal::ZERO {
                1.0
            } else {
                self.act(self.irq_wire)
            },
            Color::RGB(110, 56, 56),
            Color::RGB(255, 92, 92),
            focus == COMP_PIA || focus == COMP_CPU,
        );
        let pia_bot_y = rc[COMP_PIA].y() + rc[COMP_PIA].height() as i32 * 3 / 4;
        draw_thick_orth(
            canvas,
            &[
                Point::new(rc[COMP_PIA].x(), pia_bot_y),
                Point::new(db_x + 8, pia_bot_y),
                Point::new(db_x + 8, db_y_bot + 10),
                Point::new(rc[COMP_CPU].right(), db_y_bot + 10),
            ],
            1,
            irq_col,
        );

        let vbl_col = trace_color(
            self.sig(self.vbl_wire),
            self.act(self.vbl_wire),
            Color::RGB(82, 108, 66),
            Color::RGB(190, 255, 110),
            focus == COMP_GATE_ARRAY || focus == COMP_PIA,
        );
        draw_thick_orth(
            canvas,
            &[
                Point::new(rc[COMP_GATE_ARRAY].right(), rc[COMP_GATE_ARRAY].y() + 10),
                Point::new(rc[COMP_USER_RAM].right() + 10, rc[COMP_GATE_ARRAY].y() + 10),
                Point::new(rc[COMP_USER_RAM].right() + 10, rc[COMP_PIA].y() + 16),
                Point::new(rc[COMP_PIA].x(), rc[COMP_PIA].y() + 16),
            ],
            1,
            vbl_col,
        );

        // PIA -> Peripherals (Keyboard, Buzzer, Cassette)
        let periph_links = [
            (COMP_KEYBOARD, self.max_bus_act(&self.kb_wires)),
            (COMP_BUZZER, self.act(self.pb0_wire)),
            (
                COMP_CASSETTE,
                self.act(self.ca2_wire)
                    .max(self.act(self.pa7_wire))
                    .max(self.act(self.pa6_wire)),
            ),
        ];
        for (idx, &(comp, act)) in periph_links.iter().enumerate() {
            let px = rc[comp].x() + rc[comp].width() as i32 / 2;
            let src_x = rc[COMP_PIA].x() + (rc[COMP_PIA].width() as i32 * (idx as i32 + 1)) / 4;
            let col = trace_color(
                Signal::ONE,
                act,
                Color::RGB(56, 100, 74),
                Color::RGB(95, 255, 155),
                focus == COMP_PIA || focus == comp,
            );
            draw_thick_orth(
                canvas,
                &[
                    Point::new(src_x, rc[COMP_PIA].bottom()),
                    Point::new(src_x, (rc[COMP_PIA].bottom() + rc[comp].y()) / 2),
                    Point::new(px, (rc[COMP_PIA].bottom() + rc[comp].y()) / 2),
                    Point::new(px, rc[comp].y()),
                ],
                2,
                col,
            );
        }
    }

    fn draw_chip(
        &self,
        canvas: &mut Canvas<Window>,
        layout: &BoardLayout,
        meta: &ChipMeta,
        machine: &Mo5Machine,
    ) {
        let rect = layout.chip_rects[meta.comp_idx];
        let selected = self.selected_comp == meta.comp_idx;
        let hovered = self.hover_comp == Some(meta.comp_idx);
        let act = self.comp_activity(meta.comp_idx);

        // Subtle heat/activity glow halo behind active or selected chips
        if selected || hovered || act > 0.15 {
            let halo = Rect::new(
                rect.x() - 2,
                rect.y() - 2,
                rect.width() + 4,
                rect.height() + 4,
            );
            let glow = if selected {
                Color::RGB(245, 212, 72)
            } else if hovered {
                Color::RGB(120, 225, 255)
            } else {
                let g = (110.0 + act * 145.0).min(255.0) as u8;
                Color::RGB(45, g, 90)
            };
            canvas.set_draw_color(glow);
            let _ = canvas.draw_rect(halo);
        }

        // Package body (lighter charcoal for standard ICs, olive tint for connectors)
        let is_edge_conn = matches!(
            meta.comp_idx,
            COMP_KEYBOARD | COMP_BUZZER | COMP_CASSETTE
        );
        let body_bg = if meta.comp_idx == COMP_CART_ROM && !machine.has_cartridge {
            Color::RGB(22, 34, 28)
        } else if is_edge_conn {
            Color::RGB(30, 36, 44)
        } else {
            Color::RGB(26, 29, 34)
        };
        canvas.set_draw_color(body_bg);
        let _ = canvas.fill_rect(rect);

        // Outer border
        canvas.set_draw_color(if selected {
            Color::RGB(248, 216, 78)
        } else if hovered {
            Color::RGB(140, 228, 255)
        } else {
            Color::RGB(92, 102, 114)
        });
        let _ = canvas.draw_rect(rect);

        // Pin-1 orientation notch (top edge for DIP chips)
        if !is_edge_conn && rect.width() > 20 {
            let nx = rect.x() + rect.width() as i32 / 2 - 4;
            canvas.set_draw_color(Color::RGB(16, 18, 22));
            let _ = canvas.fill_rect(Rect::new(nx, rect.y() + 1, 8, 4));
        }

        // DIP Pin LEDs along left and right edges (or top edge for connectors)
        if let Some(wires) = self.comp_wires.get(meta.comp_idx) {
            let n = wires.len();
            if is_edge_conn {
                let step = (rect.width() as i32 - 8).max(4) as f32 / (n.max(1) as f32);
                for (i, &w) in wires.iter().enumerate() {
                    let px = rect.x() + 4 + ((i as f32 + 0.5) * step) as i32;
                    let py = rect.y() - 1;
                    canvas.set_draw_color(pin_led_color(self.sig(w), self.act(w)));
                    let _ = canvas.fill_rect(Rect::new(px - 1, py - 1, 3, 3));
                }
            } else {
                let half = (n + 1) / 2;
                let left_cnt = half.min(n);
                let right_cnt = n.saturating_sub(half);
                let usable_h = (rect.height() as i32 - 10).max(8) as f32;

                for i in 0..left_cnt {
                    let w = wires[i];
                    let py = rect.y() + 5 + (((i as f32 + 0.5) / left_cnt as f32) * usable_h) as i32;
                    canvas.set_draw_color(pin_led_color(self.sig(w), self.act(w)));
                    let _ = canvas.fill_rect(Rect::new(rect.x() - 3, py - 1, 4, 2));
                }
                for j in 0..right_cnt {
                    let w = wires[n - 1 - j];
                    let py =
                        rect.y() + 5 + (((j as f32 + 0.5) / right_cnt as f32) * usable_h) as i32;
                    canvas.set_draw_color(pin_led_color(self.sig(w), self.act(w)));
                    let _ = canvas.fill_rect(Rect::new(rect.right() - 1, py - 1, 4, 2));
                }
            }
        }

        // Chip Silkscreen Labels & Compact Live Telemetry
        let max_ch = ((rect.width() as i32 - 10).max(12) / 6) as usize;
        let header = format!("{} {}", meta.designator, meta.title);
        draw_text(
            canvas,
            rect.x() + 5,
            rect.y() + 7,
            1,
            Color::RGB(230, 236, 240),
            &truncate_ascii(&header, max_ch),
        );

        let sub = match meta.comp_idx {
            COMP_CPU => {
                let pc = machine.cpu.borrow().state.core.regs.pc;
                format!("PC:${:04X}", pc)
            }
            COMP_GATE_ARRAY => {
                let ga = &machine.gate_array.borrow().state;
                let vs = if self.sig(self.vsel_wire) == Signal::ONE {
                    "FRM"
                } else {
                    "COL"
                };
                format!("L:{:03} {}", ga.scanline, vs)
            }
            COMP_PIA => {
                let ca2 = if self.sig(self.ca2_wire) == Signal::ZERO {
                    "ON"
                } else {
                    "OFF"
                };
                format!("MOT:{}", ca2)
            }
            COMP_CLK => {
                let clk_s = self
                    .comp_wires
                    .get(COMP_CLK)
                    .and_then(|w| w.first())
                    .map(|&w| sig_char(self.sig(w)))
                    .unwrap_or('?');
                format!("4MHZ:{}", clk_s)
            }
            COMP_SYS_ROM => {
                if self.sig(self.cs_rom) == Signal::ZERO {
                    String::from("CS:ACT")
                } else {
                    String::from("$C000")
                }
            }
            COMP_CART_ROM => {
                if !machine.has_cartridge {
                    String::from("EMPTY")
                } else if self.sig(self.cs_cart) == Signal::ZERO {
                    String::from("CS:ACT")
                } else {
                    String::from("$B000")
                }
            }
            COMP_USER_RAM => {
                if self.sig(self.cs_ram) == Signal::ZERO {
                    let rw = if self.sig(self.we_wire) == Signal::ZERO {
                        "WR"
                    } else {
                        "RD"
                    };
                    format!("ACTIVE {}", rw)
                } else {
                    String::from("$2000-$9FFF")
                }
            }
            COMP_FORME_RAM => {
                if self.sig(self.cs_forme) == Signal::ZERO {
                    String::from("CS:ACT")
                } else {
                    String::from("BITPLANE")
                }
            }
            COMP_COULEUR_RAM => {
                if self.sig(self.cs_couleur) == Signal::ZERO {
                    String::from("CS:ACT")
                } else {
                    String::from("ATTR")
                }
            }
            COMP_KEYBOARD => {
                let down = machine.keyboard.borrow().state.pressed.iter().filter(|&&b| b).count();
                format!("{}K", down)
            }
            COMP_BUZZER => {
                if machine.buzzer.borrow().state.level {
                    String::from("HI")
                } else {
                    String::from("LO")
                }
            }
            COMP_CASSETTE => {
                let st = &machine.cassette.borrow().state;
                if !st.loaded {
                    String::from("NO")
                } else if st.motor_on {
                    String::from("RUN")
                } else {
                    String::from("RDY")
                }
            }
            _ => String::new(),
        };

        if rect.height() >= 28 && !sub.is_empty() {
            let sub_y = rect.y() + 18;
            let sub_col = if act > 0.5 {
                Color::RGB(120, 255, 155)
            } else {
                Color::RGB(162, 184, 200)
            };
            draw_text(
                canvas,
                rect.x() + 5,
                sub_y,
                1,
                sub_col,
                &truncate_ascii(&sub, max_ch),
            );
        }

        // Extra 2nd telemetry line on taller chips (CPU, RAM)
        if rect.height() >= 54 {
            let extra = match meta.comp_idx {
                COMP_CPU => {
                    let r = &machine.cpu.borrow().state.core.regs;
                    format!("A:{:02X} B:{:02X} X:{:04X}", r.a, r.b, r.x)
                }
                COMP_GATE_ARRAY => {
                    let ga = &machine.gate_array.borrow().state;
                    format!("F:{} C:{:02}", ga.frame_count, ga.cycle_in_line)
                }
                COMP_PIA => {
                    let p = &machine.pia.borrow().state;
                    format!("PA:{:02X} PB:{:02X}", p.ora, p.orb)
                }
                _ => String::new(),
            };
            if !extra.is_empty() {
                draw_text(
                    canvas,
                    rect.x() + 5,
                    rect.y() + 30,
                    1,
                    Color::RGB(142, 162, 178),
                    &truncate_ascii(&extra, max_ch),
                );
            }
        }
    }

    fn draw_inspector(&self, canvas: &mut Canvas<Window>, layout: &BoardLayout, machine: &Mo5Machine) {
        let insp = layout.inspector_rect;
        canvas.set_draw_color(Color::RGB(18, 21, 26));
        let _ = canvas.fill_rect(insp);
        canvas.set_draw_color(Color::RGB(60, 70, 82));
        let _ = canvas.draw_line(
            Point::new(insp.x(), insp.y()),
            Point::new(insp.right(), insp.y()),
        );

        let comp = self.selected_comp.min(NUM_BOARD_COMPS - 1);
        let meta = &CHIP_META[comp];
        let pin_count = self.comp_wires.get(comp).map(|v| v.len()).unwrap_or(0);

        let title = format!("{} {} ({} PINS)", meta.designator, meta.title, pin_count);
        draw_text(
            canvas,
            insp.x() + 8,
            insp.y() + 6,
            1,
            Color::RGB(244, 212, 76),
            &title,
        );

        // Live internal register / state summary line
        let detail = self.component_detail_line(comp, machine);
        let max_ch = ((insp.width() as i32 - 16).max(60) / 6) as usize;
        draw_text(
            canvas,
            insp.x() + 8,
            insp.y() + 18,
            1,
            Color::RGB(155, 224, 185),
            &truncate_ascii(&detail, max_ch),
        );

        // Border color swatch when Gate Array is selected
        if comp == COMP_GATE_ARRAY {
            let b_idx = ((machine.pia.borrow().state.ora >> 1) & 0x0F) as usize;
            let rgb = MO5_PALETTE[b_idx];
            let sw_x = insp.right() - 28;
            canvas.set_draw_color(Color::RGB(
                ((rgb >> 16) & 0xFF) as u8,
                ((rgb >> 8) & 0xFF) as u8,
                (rgb & 0xFF) as u8,
            ));
            let _ = canvas.fill_rect(Rect::new(sw_x, insp.y() + 5, 18, 10));
            canvas.set_draw_color(Color::RGB(180, 186, 196));
            let _ = canvas.draw_rect(Rect::new(sw_x, insp.y() + 5, 18, 10));
        }

        // Full Live Pin Grid (Pins 1..N from CompleteBoard)
        let grid_top = insp.y() + 31;
        let avail_h = insp.bottom() - grid_top - 4;
        if avail_h < 12 || pin_count == 0 {
            return;
        }
        let row_h = 11i32;
        let max_rows = (avail_h / row_h).max(1) as usize;
        let cols = ((pin_count + max_rows - 1) / max_rows).clamp(1, 6);
        let col_w = ((insp.width() as i32 - 16) / cols as i32).max(64);

        let wires = &self.comp_wires[comp];
        let names = &self.comp_pin_names[comp];

        for i in 0..pin_count {
            let col = i / max_rows;
            let row = i % max_rows;
            if col >= cols {
                break;
            }
            let px = insp.x() + 8 + col as i32 * col_w;
            let py = grid_top + row as i32 * row_h;
            let w = wires[i];
            let s = self.sig(w);
            let act = self.act(w);

            canvas.set_draw_color(pin_led_color(s, act));
            let _ = canvas.fill_rect(Rect::new(px, py + 2, 5, 5));

            let name = names.get(i).map(|s| s.as_str()).unwrap_or("?");
            let max_name = ((col_w - 42).max(18) / 6) as usize;
            let cell = format!(
                "{:02} {}:{}",
                i + 1,
                truncate_ascii(name, max_name),
                sig_char(s)
            );
            let txt_col = if act > 0.35 {
                Color::RGB(235, 250, 240)
            } else {
                Color::RGB(168, 178, 192)
            };
            draw_text(canvas, px + 8, py + 1, 1, txt_col, &cell);
        }
    }

    fn component_detail_line(&self, comp: usize, machine: &Mo5Machine) -> String {
        match comp {
            COMP_CPU => {
                let r = &machine.cpu.borrow().state.core.regs;
                let flags: String = [
                    (0x80u8, 'E'),
                    (0x40, 'F'),
                    (0x20, 'H'),
                    (0x10, 'I'),
                    (0x08, 'N'),
                    (0x04, 'Z'),
                    (0x02, 'V'),
                    (0x01, 'C'),
                ]
                .iter()
                .map(|&(bit, ch)| if (r.cc & bit) != 0 { ch } else { '.' })
                .collect();
                format!(
                    "PC:${:04X} A:${:02X} B:${:02X} X:${:04X} Y:${:04X} S:${:04X} U:${:04X} DP:${:02X} {}",
                    r.pc, r.a, r.b, r.x, r.y, r.s, r.u, r.dp, flags
                )
            }
            COMP_GATE_ARRAY => {
                let ga = &machine.gate_array.borrow().state;
                format!(
                    "LINE:{:03} CYC:{:02} FRM:{} PHASE:{} E:{} Q:{} VBL:{} VSEL:{} WE#:{} OE#:{}",
                    ga.scanline,
                    ga.cycle_in_line,
                    ga.frame_count,
                    ga.phase,
                    sig_char(self.sig(self.e_wire)),
                    sig_char(self.sig(self.q_wire)),
                    sig_char(self.sig(self.vbl_wire)),
                    if self.sig(self.vsel_wire) == Signal::ONE {
                        "FORME"
                    } else {
                        "COUL"
                    },
                    sig_char(self.sig(self.we_wire)),
                    sig_char(self.sig(self.oe_wire)),
                )
            }
            COMP_PIA => {
                let p = &machine.pia.borrow().state;
                format!(
                    "ORA:${:02X} DDRA:${:02X} CRA:${:02X}  ORB:${:02X} DDRB:${:02X} CRB:${:02X}  CA2:{} IRQ#:{}",
                    p.ora,
                    p.ddra,
                    p.cra,
                    p.orb,
                    p.ddrb,
                    p.crb,
                    sig_char(self.sig(self.ca2_wire)),
                    sig_char(self.sig(self.irq_wire)),
                )
            }
            COMP_SYS_ROM => {
                let a = (self.bus_u16(&self.a_wires) as usize) & 0x3FFF;
                let b = machine.sys_rom.borrow().state.mem[a];
                format!(
                    "RANGE:$C000-$FFFF (16KB)  CS#:{} OE#:{}  MEM[A&3FFF]=${:02X}",
                    sig_char(self.sig(self.cs_rom)),
                    sig_char(self.sig(self.oe_wire)),
                    b
                )
            }
            COMP_CART_ROM => {
                let a = (self.bus_u16(&self.a_wires) as usize) & 0x3FFF;
                let b = machine.cart_rom.borrow().state.mem[a];
                format!(
                    "MEMO5:$B000-$EFFF ({})  CS#:{} OE#:{}  MEM[A&3FFF]=${:02X}",
                    if machine.has_cartridge { "LOADED" } else { "EMPTY" },
                    sig_char(self.sig(self.cs_cart)),
                    sig_char(self.sig(self.oe_wire)),
                    b
                )
            }
            COMP_USER_RAM => {
                let a = (self.bus_u16(&self.a_wires) as usize) & 0x7FFF;
                let b = machine.user_ram.borrow().state.mem[a];
                format!(
                    "RANGE:$2000-$9FFF (32KB)  CS#:{} WE#:{} OE#:{}  MEM[A&7FFF]=${:02X}",
                    sig_char(self.sig(self.cs_ram)),
                    sig_char(self.sig(self.we_wire)),
                    sig_char(self.sig(self.oe_wire)),
                    b
                )
            }
            COMP_FORME_RAM => {
                let a = (self.bus_u16(&self.a_wires) as usize) & 0x1FFF;
                let b = machine.forme_ram.borrow().state.mem[a];
                format!(
                    "VRAM FORME:$0000-$1FFF (8KB)  CS#:{} WE#:{}  MEM[A&1FFF]=${:02X}",
                    sig_char(self.sig(self.cs_forme)),
                    sig_char(self.sig(self.we_wire)),
                    b
                )
            }
            COMP_COULEUR_RAM => {
                let a = (self.bus_u16(&self.a_wires) as usize) & 0x1FFF;
                let b = machine.couleur_ram.borrow().state.mem[a];
                format!(
                    "VRAM COULEUR:$0000-$1FFF (8KB)  CS#:{} WE#:{}  MEM[A&1FFF]=${:02X}",
                    sig_char(self.sig(self.cs_couleur)),
                    sig_char(self.sig(self.we_wire)),
                    b
                )
            }
            COMP_CLK => {
                format!("4.000 MHZ MASTER OSCILLATOR -> GATE ARRAY CLK_4M  CYCLES:{}", machine.total_cycles())
            }
            COMP_KEYBOARD => {
                let idx = (machine.pia.borrow().state.orb >> 1) & 0x3F;
                let down = machine.keyboard.borrow().state.pressed.iter().filter(|&&b| b).count();
                format!("58-KEY MATRIX  SCAN_IDX:${:02X}  PRESSED_KEYS:{}", idx, down)
            }
            COMP_BUZZER => {
                let lvl = machine.buzzer.borrow().state.level;
                format!("1-BIT INTERNAL SPEAKER ON PB0  LEVEL:{}", if lvl { "HIGH" } else { "LOW" })
            }
            COMP_CASSETTE => {
                let st = &machine.cassette.borrow().state;
                let mode = match st.transport {
                    TransportState::Stopped => "STOPPED",
                    TransportState::Playing => "PLAY",
                    TransportState::Recording => "REC",
                    TransportState::Rewinding => "REW",
                    TransportState::FastForwarding => "FF",
                };
                format!(
                    "LEP CASSETTE  STATE:{} MOTOR(CA2):{} PA6:{} PA7:{} FILE:{}",
                    mode,
                    if st.motor_on { "ON" } else { "OFF" },
                    sig_char(self.sig(self.pa6_wire)),
                    sig_char(self.sig(self.pa7_wire)),
                    truncate_ascii(&st.filename, 20),
                )
            }
            _ => String::new(),
        }
    }
}

fn sig_char(s: Signal) -> char {
    match s {
        Signal::ZERO => '0',
        Signal::ONE => '1',
        Signal::HIGH => 'Z',
    }
}

fn pin_led_color(s: Signal, act: f32) -> Color {
    match s {
        Signal::ONE => {
            if act > 0.25 {
                Color::RGB(120, 255, 145)
            } else {
                Color::RGB(44, 145, 76)
            }
        }
        Signal::ZERO => {
            if act > 0.25 {
                Color::RGB(82, 224, 255)
            } else {
                Color::RGB(44, 108, 152)
            }
        }
        Signal::HIGH => Color::RGB(72, 76, 84),
    }
}

fn trace_color(
    s: Signal,
    act: f32,
    base: Color,
    hot: Color,
    highlighted: bool,
) -> Color {
    let t = if highlighted {
        (act + 0.35).clamp(0.0, 1.0)
    } else {
        act.clamp(0.0, 1.0)
    };
    let dim = if s == Signal::HIGH { 0.55 } else { 1.0 };
    let r = ((base.r as f32 * (1.0 - t) + hot.r as f32 * t) * dim).clamp(0.0, 255.0) as u8;
    let g = ((base.g as f32 * (1.0 - t) + hot.g as f32 * t) * dim).clamp(0.0, 255.0) as u8;
    let b = ((base.b as f32 * (1.0 - t) + hot.b as f32 * t) * dim).clamp(0.0, 255.0) as u8;
    Color::RGB(r, g, b)
}

fn draw_thick_orth(canvas: &mut Canvas<Window>, pts: &[Point], thickness: i32, color: Color) {
    canvas.set_draw_color(color);
    for pair in pts.windows(2) {
        let a = pair[0];
        let b = pair[1];
        if thickness <= 1 {
            let _ = canvas.draw_line(a, b);
        } else {
            let half = thickness / 2;
            for d in -half..=half {
                if (a.y - b.y).abs() <= (a.x - b.x).abs() {
                    let _ = canvas.draw_line(Point::new(a.x, a.y + d), Point::new(b.x, b.y + d));
                } else {
                    let _ = canvas.draw_line(Point::new(a.x + d, a.y), Point::new(b.x + d, b.y));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn board_ui_layout_and_hit_test() {
        for &(w, h) in &[(1056u32, 696u32), (704u32, 464u32)] {
            let layout = BoardLayout::compute(Rect::new(0, 0, w, h));
            assert!(layout.pcb_rect.height() >= 120);
            assert!(layout.inspector_rect.height() >= 40);

            // Verify zero overlaps among all 12 chips and PiP display frame
            for i in 0..NUM_BOARD_COMPS {
                let ri = layout.chip_rects[i];
                assert!(ri.width() >= 24 && ri.height() >= 24);
                assert!(
                    !ri.has_intersection(layout.pip_frame_rect),
                    "Chip {} {:?} overlapped PiP {:?} at {}x{}",
                    i,
                    ri,
                    layout.pip_frame_rect,
                    w,
                    h
                );
                for j in (i + 1)..NUM_BOARD_COMPS {
                    let rj = layout.chip_rects[j];
                    assert!(
                        !ri.has_intersection(rj),
                        "Chip {} {:?} overlapped Chip {} {:?} at {}x{}",
                        i,
                        ri,
                        j,
                        rj,
                        w,
                        h
                    );
                }
            }

            // Center of every chip hits that chip
            for i in 0..NUM_BOARD_COMPS {
                let r = layout.chip_rects[i];
                let hit = layout.hit_chip(r.x() + r.width() as i32 / 2, r.y() + r.height() as i32 / 2);
                assert_eq!(hit, Some(i));
            }

            // Center of every toolbar button hits that action
            for &(act, rect) in &layout.actions {
                let hit = layout.hit_action(
                    rect.x() + rect.width() as i32 / 2,
                    rect.y() + rect.height() as i32 / 2,
                );
                assert_eq!(hit, Some(act));
            }
        }
    }
}
