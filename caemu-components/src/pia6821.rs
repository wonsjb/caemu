use caemu::bus::{Bus, Signal};
use caemu::component::{Component, In, InOut, InOutBus, Out};
use caemu::delay::Delay;
use caemu_macro::comp;

use std::cell::RefCell;
use std::rc::Rc;

pub struct PiaState {
    pub ora: u8,
    pub orb: u8,
    pub ddra: u8,
    pub ddrb: u8,
    pub cra: u8,
    pub crb: u8,
    last_e: Signal,
    last_ca1: Signal,
    last_ca2: Signal,
    last_cb1: Signal,
    last_cb2: Signal,
    ports_dirty: bool,
}

impl PiaState {
    fn new() -> Self {
        Self {
            ora: 0,
            orb: 0,
            ddra: 0,
            ddrb: 0,
            cra: 0,
            crb: 0,
            last_e: Signal::ZERO,
            last_ca1: Signal::HIGH,
            last_ca2: Signal::HIGH,
            last_cb1: Signal::HIGH,
            last_cb2: Signal::HIGH,
            ports_dirty: true,
        }
    }
}

/// Motorola MC6821 Peripheral Interface Adapter (40-pin DIP)
#[comp]
pub struct MC6821 {
    vss: In<1>,
    pa: InOut<2, 3, 4, 5, 6, 7, 8, 9>,
    pb: InOut<10, 11, 12, 13, 14, 15, 16, 17>,
    cb1: In<18>,
    cb2: InOut<19>,
    vcc: In<20>,
    rw: In<21>,
    cs0: In<22>,
    cs2: In<23>,
    cs1: In<24>,
    e: In<25>,
    d: InOut<33, 32, 31, 30, 29, 28, 27, 26>,
    reset: In<34>,
    rs1: In<35>,
    rs0: In<36>,
    irqb: Out<37>,
    irqa: Out<38>,
    ca2: InOut<39>,
    ca1: In<40>,

    pub state: PiaState,
}

impl MC6821 {
    fn drive_ports(&mut self) {
        for i in 0..8 {
            if (self.state.ddra & (1 << i)) != 0 {
                let sig = if (self.state.ora & (1 << i)) != 0 {
                    Signal::ONE
                } else {
                    Signal::ZERO
                };
                self.pa.set(i, sig);
            } else {
                self.pa.set(i, Signal::HIGH);
            }

            if (self.state.ddrb & (1 << i)) != 0 {
                let sig = if (self.state.orb & (1 << i)) != 0 {
                    Signal::ONE
                } else {
                    Signal::ZERO
                };
                self.pb.set(i, sig);
            } else {
                self.pb.set(i, Signal::HIGH);
            }
        }

        if (self.state.cra & 0x20) != 0 {
            if (self.state.cra & 0x10) != 0 {
                self.ca2.set(if (self.state.cra & 0x08) != 0 {
                    Signal::ONE
                } else {
                    Signal::ZERO
                });
            } else {
                self.ca2.set(Signal::ONE);
            }
        } else {
            self.ca2.set(Signal::HIGH);
        }

        if (self.state.crb & 0x20) != 0 {
            if (self.state.crb & 0x10) != 0 {
                self.cb2.set(if (self.state.crb & 0x08) != 0 {
                    Signal::ONE
                } else {
                    Signal::ZERO
                });
            } else {
                self.cb2.set(Signal::ONE);
            }
        } else {
            self.cb2.set(Signal::HIGH);
        }

        let irqa_active = ((self.state.cra & 0x80) != 0 && (self.state.cra & 0x01) != 0)
            || ((self.state.cra & 0x40) != 0
                && (self.state.cra & 0x20) == 0
                && (self.state.cra & 0x08) != 0);
        self.irqa.set(if irqa_active {
            Signal::ZERO
        } else {
            Signal::HIGH
        });

        let irqb_active = ((self.state.crb & 0x80) != 0 && (self.state.crb & 0x01) != 0)
            || ((self.state.crb & 0x40) != 0
                && (self.state.crb & 0x20) == 0
                && (self.state.crb & 0x08) != 0);
        self.irqb.set(if irqb_active {
            Signal::ZERO
        } else {
            Signal::HIGH
        });
    }

    fn read_register(&self, rs1: bool, rs0: bool) -> u8 {
        match (rs1, rs0) {
            (false, false) => {
                if (self.state.cra & 0x04) != 0 {
                    let pins = self.pa.get_u8();
                    (self.state.ora & self.state.ddra) | (pins & !self.state.ddra)
                } else {
                    self.state.ddra
                }
            }
            (false, true) => self.state.cra,
            (true, false) => {
                if (self.state.crb & 0x04) != 0 {
                    let pins = self.pb.get_u8();
                    (self.state.orb & self.state.ddrb) | (pins & !self.state.ddrb)
                } else {
                    self.state.ddrb
                }
            }
            (true, true) => self.state.crb,
        }
    }
}

fn edge_triggered(prev: Signal, curr: Signal, rising: bool) -> bool {
    if rising {
        prev == Signal::ZERO && curr == Signal::ONE
    } else {
        prev == Signal::ONE && curr == Signal::ZERO
    }
}

impl Component for MC6821 {
    fn eval(&mut self) -> Delay {
        if self.reset.get() == Signal::ZERO {
            self.state.ora = 0;
            self.state.orb = 0;
            self.state.ddra = 0;
            self.state.ddrb = 0;
            self.state.cra = 0;
            self.state.crb = 0;
            self.state.last_e = self.e.get();
            self.state.last_ca1 = self.ca1.get();
            self.state.last_ca2 = self.ca2.get();
            self.state.last_cb1 = self.cb1.get();
            self.state.last_cb2 = self.cb2.get();
            self.d.set_high();
            self.drive_ports();
            return Delay::from_nanos(25);
        }

        // Edge detection on control inputs (CA1, CA2, CB1, CB2)
        let prev_cra = self.state.cra;
        let prev_crb = self.state.crb;

        let ca1 = self.ca1.get();
        if edge_triggered(self.state.last_ca1, ca1, (self.state.cra & 0x02) != 0) {
            self.state.cra |= 0x80;
        }
        if ca1 != Signal::HIGH {
            self.state.last_ca1 = ca1;
        }

        let ca2 = self.ca2.get();
        if (self.state.cra & 0x20) == 0
            && edge_triggered(self.state.last_ca2, ca2, (self.state.cra & 0x10) != 0)
        {
            self.state.cra |= 0x40;
        }
        if ca2 != Signal::HIGH {
            self.state.last_ca2 = ca2;
        }

        let cb1 = self.cb1.get();
        if edge_triggered(self.state.last_cb1, cb1, (self.state.crb & 0x02) != 0) {
            self.state.crb |= 0x80;
        }
        if cb1 != Signal::HIGH {
            self.state.last_cb1 = cb1;
        }

        let cb2 = self.cb2.get();
        if (self.state.crb & 0x20) == 0
            && edge_triggered(self.state.last_cb2, cb2, (self.state.crb & 0x10) != 0)
        {
            self.state.crb |= 0x40;
        }
        if cb2 != Signal::HIGH {
            self.state.last_cb2 = cb2;
        }

        if self.state.cra != prev_cra || self.state.crb != prev_crb {
            self.state.ports_dirty = true;
        }

        let e = self.e.get();
        let cs0 = self.cs0.get();
        let cs1 = self.cs1.get();
        let cs2 = self.cs2.get();
        let rw = self.rw.get();
        let rs1 = self.rs1.get() == Signal::ONE;
        let rs0 = self.rs0.get() == Signal::ONE;
        let selected = cs0 == Signal::ONE && cs1 == Signal::ONE && cs2 == Signal::ZERO;

        if self.state.last_e == Signal::ONE && e == Signal::ZERO && selected {
            if rw == Signal::ZERO {
                let data = self.d.get_u8();
                match (rs1, rs0) {
                    (false, false) => {
                        if (self.state.cra & 0x04) != 0 {
                            self.state.ora = data;
                        } else {
                            self.state.ddra = data;
                        }
                    }
                    (false, true) => {
                        self.state.cra = (self.state.cra & 0xC0) | (data & 0x3F);
                    }
                    (true, false) => {
                        if (self.state.crb & 0x04) != 0 {
                            self.state.orb = data;
                        } else {
                            self.state.ddrb = data;
                        }
                    }
                    (true, true) => {
                        self.state.crb = (self.state.crb & 0xC0) | (data & 0x3F);
                    }
                }
                self.state.ports_dirty = true;
            } else if rw == Signal::ONE {
                match (rs1, rs0) {
                    (false, false) if (self.state.cra & 0x04) != 0 => {
                        if (self.state.cra & 0xC0) != 0 {
                            self.state.cra &= 0x3F;
                            self.state.ports_dirty = true;
                        }
                    }
                    (true, false) if (self.state.crb & 0x04) != 0 => {
                        if (self.state.crb & 0xC0) != 0 {
                            self.state.crb &= 0x3F;
                            self.state.ports_dirty = true;
                        }
                    }
                    _ => {}
                }
            }
        }

        if e == Signal::ONE && selected {
            if rw == Signal::ONE {
                let val = self.read_register(rs1, rs0);
                self.d.set_u8(val);
            } else {
                self.d.set_high();
                let _ = self.d.get_u8();
            }
        } else {
            self.d.set_high();
        }

        if e != Signal::HIGH {
            self.state.last_e = e;
        }
        if self.state.ports_dirty {
            self.drive_ports();
            self.state.ports_dirty = false;
        }
        Delay::from_nanos(25)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::io::LogicSource;
    use caemu::board::Board;
    use caemu::delay::Delay;
    use caemu::tester::ProbeInput;

    fn set_byte(pins: &[Rc<RefCell<ProbeInput>>], val: u8) {
        for (i, p) in pins.iter().enumerate() {
            p.borrow_mut().set(if (val & (1 << i)) != 0 {
                Signal::ONE
            } else {
                Signal::ZERO
            });
        }
    }

    #[test]
    fn pia6821_registers_and_irq_test() {
        let mut board = Board::new();
        let pia = MC6821::new();
        let pp = pia.borrow().get_pins();

        let vcc = LogicSource::new();
        vcc.borrow_mut().set(Signal::ONE);
        let gnd = LogicSource::new();
        gnd.borrow_mut().set(Signal::ZERO);

        let e_in = ProbeInput::new();
        let rw_in = ProbeInput::new();
        let rs0_in = ProbeInput::new();
        let rs1_in = ProbeInput::new();
        let reset_in = ProbeInput::new();
        let cb1_in = ProbeInput::new();
        let pb7_in = ProbeInput::new();

        let mut d_in = Vec::new();
        for _ in 0..8 {
            d_in.push(ProbeInput::new());
        }

        let s_pia = board.socket(pp.len());
        let s_vcc = board.socket(1);
        let s_gnd = board.socket(1);
        let s_e = board.socket(1);
        let s_rw = board.socket(1);
        let s_rs0 = board.socket(1);
        let s_rs1 = board.socket(1);
        let s_rst = board.socket(1);
        let s_cb1 = board.socket(1);
        let s_pb7 = board.socket(1);
        let mut s_d = Vec::new();
        for _ in 0..8 {
            s_d.push(board.socket(1));
        }

        s_vcc.pin(1).connect(&s_pia.pin(pp.vcc[0]));
        s_vcc.pin(1).connect(&s_pia.pin(pp.cs0[0]));
        s_vcc.pin(1).connect(&s_pia.pin(pp.cs1[0]));
        s_vcc.pin(1).connect(&s_pia.pin(pp.ca1[0]));
        s_vcc.pin(1).connect(&s_pia.pin(pp.ca2[0]));
        s_vcc.pin(1).connect(&s_pia.pin(pp.cb2[0]));
        s_gnd.pin(1).connect(&s_pia.pin(pp.vss[0]));
        s_gnd.pin(1).connect(&s_pia.pin(pp.cs2[0]));
        s_e.pin(1).connect(&s_pia.pin(pp.e[0]));
        s_rw.pin(1).connect(&s_pia.pin(pp.rw[0]));
        s_rs0.pin(1).connect(&s_pia.pin(pp.rs0[0]));
        s_rs1.pin(1).connect(&s_pia.pin(pp.rs1[0]));
        s_rst.pin(1).connect(&s_pia.pin(pp.reset[0]));
        s_cb1.pin(1).connect(&s_pia.pin(pp.cb1[0]));
        s_pb7.pin(1).connect(&s_pia.pin(pp.pb[7]));
        for i in 0..8 {
            s_d[i].pin(1).connect(&s_pia.pin(pp.d[i]));
        }

        let mut wb = board.wire();
        wb.plug(pia.clone()).into(s_pia);
        wb.plug(vcc).into(s_vcc);
        wb.plug(gnd).into(s_gnd);
        wb.plug(e_in.clone()).into(s_e);
        wb.plug(rw_in.clone()).into(s_rw);
        wb.plug(rs0_in.clone()).into(s_rs0);
        wb.plug(rs1_in.clone()).into(s_rs1);
        wb.plug(reset_in.clone()).into(s_rst);
        wb.plug(cb1_in.clone()).into(s_cb1);
        wb.plug(pb7_in.clone()).into(s_pb7);
        for i in 0..8 {
            wb.plug(d_in[i].clone()).into(s_d.remove(0));
        }

        let mut cb = wb.complete();

        let mut step = |t: &mut u64| {
            cb.move_time(Delay::from_micros(*t));
            cb.eval();
            *t += 1;
        };

        let mut t = 0;
        reset_in.borrow_mut().set(Signal::ZERO);
        e_in.borrow_mut().set(Signal::ZERO);
        rw_in.borrow_mut().set(Signal::ONE);
        cb1_in.borrow_mut().set(Signal::ZERO);
        pb7_in.borrow_mut().set(Signal::ONE);
        step(&mut t);

        reset_in.borrow_mut().set(Signal::ONE);
        step(&mut t);

        // Write DDRB = 0x7F (RS1=1, RS0=0, CRB.bit2=0)
        rs1_in.borrow_mut().set(Signal::ONE);
        rs0_in.borrow_mut().set(Signal::ZERO);
        rw_in.borrow_mut().set(Signal::ZERO);
        set_byte(&d_in, 0x7F);
        e_in.borrow_mut().set(Signal::ONE);
        step(&mut t);
        e_in.borrow_mut().set(Signal::ZERO);
        step(&mut t);
        assert_eq!(pia.borrow().state.ddrb, 0x7F);

        // Write CRB = 0x07 (select PRB, CB1 rising edge, IRQB1 enabled)
        rs1_in.borrow_mut().set(Signal::ONE);
        rs0_in.borrow_mut().set(Signal::ONE);
        set_byte(&d_in, 0x07);
        e_in.borrow_mut().set(Signal::ONE);
        step(&mut t);
        e_in.borrow_mut().set(Signal::ZERO);
        step(&mut t);
        assert_eq!(pia.borrow().state.crb, 0x07);

        // Trigger CB1 rising edge -> IRQB1 bit 7 becomes set
        cb1_in.borrow_mut().set(Signal::ONE);
        step(&mut t);
        assert_eq!(pia.borrow().state.crb & 0x80, 0x80);

        // Read PRB with PB7 = 0 (key pressed) -> clears IRQB1 flag
        for p in &d_in {
            p.borrow_mut().set(Signal::HIGH);
        }
        pb7_in.borrow_mut().set(Signal::ZERO);
        rs1_in.borrow_mut().set(Signal::ONE);
        rs0_in.borrow_mut().set(Signal::ZERO);
        rw_in.borrow_mut().set(Signal::ONE);
        e_in.borrow_mut().set(Signal::ONE);
        step(&mut t);
        assert_eq!(pia.borrow().d.get_u8() & 0x80, 0x00);
        e_in.borrow_mut().set(Signal::ZERO);
        step(&mut t);
        assert_eq!(pia.borrow().state.crb & 0x80, 0x00);
    }
}
