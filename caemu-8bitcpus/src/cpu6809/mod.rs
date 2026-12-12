pub mod core;
pub mod decode;
pub mod registers;

#[cfg(test)]
mod tests;

use caemu::bus::{Bus, Signal};
use caemu::component::{Component, In, InOutBus, Out, OutBus};
use caemu::delay::Delay;
use caemu_macro::comp;

use std::cell::RefCell;
use std::rc::Rc;

use self::core::{BusOp, Core6809, CycleOutput};

pub struct Cpu6809EState {
    pub core: Core6809,
    pub current_out: CycleOutput,
    last_e: Signal,
    last_q: Signal,
    initialized: bool,
}

impl Cpu6809EState {
    fn new() -> Self {
        Self {
            core: Core6809::new(),
            current_out: CycleOutput {
                bus_op: BusOp::Internal(0xFFFF),
                bs: false,
                ba: false,
                avma: false,
                lic: false,
                busy: false,
            },
            last_e: Signal::HIGH,
            last_q: Signal::HIGH,
            initialized: false,
        }
    }
}

/// Motorola MC6809E (external-clock 40-pin DIP)
#[comp]
pub struct CPU6809E {
    vss: In<1>,
    nmi: In<2>,
    irq: In<3>,
    firq: In<4>,
    bs: Out<5>,
    ba: Out<6>,
    vcc: In<7>,
    a: Out<8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23>,
    d: InOut<31, 30, 29, 28, 27, 26, 25, 24>,
    rw: Out<32>,
    busy: Out<33>,
    e: In<34>,
    q: In<35>,
    avma: Out<36>,
    reset: In<37>,
    lic: Out<38>,
    tsc: In<39>,
    halt: In<40>,

    pub state: Cpu6809EState,
}

#[inline]
fn sig(b: bool) -> Signal {
    if b {
        Signal::ONE
    } else {
        Signal::ZERO
    }
}

impl CPU6809E {
    fn drive_bus_outputs(&mut self, tsc: bool) {
        let out = self.state.current_out;
        self.bs.set(sig(out.bs));
        self.ba.set(sig(out.ba));
        self.avma.set(sig(out.avma));
        self.lic.set(sig(out.lic));
        self.busy.set(sig(out.busy));

        if tsc {
            self.a.set_high();
            self.rw.set(Signal::HIGH);
            self.d.set_high();
            return;
        }

        match out.bus_op {
            BusOp::Read(addr) => {
                self.a.set_u16(addr);
                self.rw.set(Signal::ONE);
            }
            BusOp::Write(addr, _) => {
                self.a.set_u16(addr);
                self.rw.set(Signal::ZERO);
            }
            BusOp::Internal(addr) => {
                self.a.set_u16(addr);
                self.rw.set(Signal::ONE);
            }
        }
    }
}

impl Component for CPU6809E {
    fn eval(&mut self) -> Delay {
        let e = self.e.get();
        let q = self.q.get();
        let tsc = self.tsc.get() == Signal::ONE;
        let reset = self.reset.get() == Signal::ZERO;
        let nmi = self.nmi.get() == Signal::ZERO;
        let irq = self.irq.get() == Signal::ZERO;
        let firq = self.firq.get() == Signal::ZERO;
        let halt = self.halt.get() == Signal::ZERO;

        if !self.state.initialized {
            self.state.initialized = true;
            self.d.set_high();
            self.drive_bus_outputs(tsc);
            if e != Signal::HIGH {
                self.state.last_e = e;
            }
            if q != Signal::HIGH {
                self.state.last_q = q;
            }
            return Delay::from_nanos(20);
        }

        let mut delay = Delay::from_nanos(20);

        if self.state.last_q == Signal::ZERO && q == Signal::ONE {
            if !tsc {
                if let BusOp::Write(_, data) = self.state.current_out.bus_op {
                    self.d.set_u8(data);
                    delay = Delay::from_nanos(30);
                } else {
                    self.d.set_high();
                }
            } else {
                self.d.set_high();
            }
        }

        if self.state.last_e == Signal::ONE && e == Signal::ZERO {
            let data_in = match self.state.current_out.bus_op {
                BusOp::Read(_) => self.d.get_u8(),
                _ => 0xFF,
            };
            self.d.set_high();
            self.state.current_out = self.state.core.tick(data_in, reset, nmi, irq, firq, halt);
            self.drive_bus_outputs(tsc);
            delay = Delay::from_nanos(40);
        } else if tsc {
            self.drive_bus_outputs(true);
        }

        if e != Signal::HIGH {
            self.state.last_e = e;
        }
        if q != Signal::HIGH {
            self.state.last_q = q;
        }
        delay
    }
}

pub struct Cpu6809State {
    pub core: Core6809,
    pub current_out: CycleOutput,
    phase: u8,
    last_extal: Signal,
    initialized: bool,
}

impl Cpu6809State {
    fn new() -> Self {
        Self {
            core: Core6809::new(),
            current_out: CycleOutput {
                bus_op: BusOp::Internal(0xFFFF),
                bs: false,
                ba: false,
                avma: false,
                lic: false,
                busy: false,
            },
            phase: 0,
            last_extal: Signal::HIGH,
            initialized: false,
        }
    }
}

/// Motorola MC6809 (internal-clock 40-pin DIP)
#[comp]
pub struct CPU6809 {
    vss: In<1>,
    nmi: In<2>,
    irq: In<3>,
    firq: In<4>,
    bs: Out<5>,
    ba: Out<6>,
    vcc: In<7>,
    a: Out<8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23>,
    d: InOut<31, 30, 29, 28, 27, 26, 25, 24>,
    rw: Out<32>,
    dma: In<33>,
    e: Out<34>,
    q: Out<35>,
    mrdy: In<36>,
    reset: In<37>,
    extal: In<38>,
    xtal: In<39>,
    halt: In<40>,

    pub state: Cpu6809State,
}

impl CPU6809 {
    fn drive_outputs(&mut self) {
        let out = self.state.current_out;
        self.bs.set(sig(out.bs));
        self.ba.set(sig(out.ba));
        match out.bus_op {
            BusOp::Read(addr) | BusOp::Internal(addr) => {
                self.a.set_u16(addr);
                self.rw.set(Signal::ONE);
            }
            BusOp::Write(addr, _) => {
                self.a.set_u16(addr);
                self.rw.set(Signal::ZERO);
            }
        }
    }
}

impl Component for CPU6809 {
    fn eval(&mut self) -> Delay {
        let extal = self.extal.get();
        let reset = self.reset.get() == Signal::ZERO;
        let nmi = self.nmi.get() == Signal::ZERO;
        let irq = self.irq.get() == Signal::ZERO;
        let firq = self.firq.get() == Signal::ZERO;
        let halt = self.halt.get() == Signal::ZERO;
        let _mrdy = self.mrdy.get();
        let _dma = self.dma.get();

        if !self.state.initialized {
            self.state.initialized = true;
            self.e.set(Signal::ZERO);
            self.q.set(Signal::ZERO);
            self.d.set_high();
            self.drive_outputs();
            if extal != Signal::HIGH {
                self.state.last_extal = extal;
            }
            return Delay::from_nanos(20);
        }

        if extal != Signal::HIGH && extal != self.state.last_extal {
            self.state.last_extal = extal;
            let phase = self.state.phase;
            self.state.phase = (phase + 1) & 3;
            match phase {
                0 => {
                    // Q↑, E=0
                    self.q.set(Signal::ONE);
                    self.e.set(Signal::ZERO);
                    if let BusOp::Write(_, data) = self.state.current_out.bus_op {
                        self.d.set_u8(data);
                        return Delay::from_nanos(30);
                    }
                    self.d.set_high();
                }
                1 => {
                    // Q=1, E↑
                    self.q.set(Signal::ONE);
                    self.e.set(Signal::ONE);
                }
                2 => {
                    // Q↓, E=1
                    self.q.set(Signal::ZERO);
                    self.e.set(Signal::ONE);
                }
                _ => {
                    // Q=0, E↓
                    let data_in = match self.state.current_out.bus_op {
                        BusOp::Read(_) => self.d.get_u8(),
                        _ => 0xFF,
                    };
                    self.q.set(Signal::ZERO);
                    self.e.set(Signal::ZERO);
                    self.d.set_high();
                    self.state.current_out =
                        self.state.core.tick(data_in, reset, nmi, irq, firq, halt);
                    self.drive_outputs();
                    return Delay::from_nanos(40);
                }
            }
        }
        Delay::from_nanos(20)
    }
}
