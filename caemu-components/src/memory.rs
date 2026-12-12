use caemu::bus::{Bus, Signal};
use caemu::component::{Component, In, InBus, InOutBus, OutBus};
use caemu::delay::Delay;
use caemu_macro::comp;

use std::cell::RefCell;
use std::rc::Rc;

pub struct StateRom {
    pub mem: [u8; 1 << 15],
}

impl StateRom {
    fn new() -> Self {
        StateRom {
            mem: [0; 1 << 15],
        }
    }

    pub fn fill(&mut self, content: &[u8]) {
        for (i, byte) in content.iter().enumerate() {
            if i >= self.mem.len() {
                break;
            }
            self.mem[i] = *byte;
        }
    }
}

// EEPROM 32k
#[comp]
pub struct AT28C256 {
    a: In<10, 9, 8, 7, 6, 5, 4, 3, 25, 24, 21, 23, 2, 26, 1>,
    o: Out<11, 12, 13, 15, 16, 17, 18, 19>,
    gnd: In<14>,
    ce: In<20>,
    oe: In<22>,
    we: In<27>,
    vcc: In<28>,

    pub state: StateRom,
}

impl Component for AT28C256 {
    fn eval(&mut self) -> Delay {
        if self.ce.get() == Signal::ONE || self.oe.get() == Signal::ONE {
            self.o.set_high();
            Delay::from_nanos(20)
        } else {
            let addr = self.a.get_u16() as usize;
            self.o.set_u8(self.state.mem[addr]);
            Delay::from_nanos(150)
        }
    }
}

pub struct StateRom16k {
    pub mem: [u8; 1 << 14],
}

impl StateRom16k {
    fn new() -> Self {
        Self {
            mem: [0; 1 << 14],
        }
    }

    pub fn fill(&mut self, content: &[u8]) {
        for (i, byte) in content.iter().enumerate() {
            if i >= self.mem.len() {
                break;
            }
            self.mem[i] = *byte;
        }
    }
}

// EPROM 16k (27128)
#[comp]
pub struct EPROM27128 {
    a: In<10, 9, 8, 7, 6, 5, 4, 3, 25, 24, 21, 23, 2, 26>,
    o: Out<11, 12, 13, 15, 16, 17, 18, 19>,
    gnd: In<14>,
    ce: In<20>,
    oe: In<22>,
    pgm: In<27>,
    vpp: In<1>,
    vcc: In<28>,

    pub state: StateRom16k,
}

impl Component for EPROM27128 {
    fn eval(&mut self) -> Delay {
        if self.ce.get() == Signal::ZERO && self.oe.get() == Signal::ZERO {
            let addr = self.a.get_u16() as usize & 0x3FFF;
            self.o.set_u8(self.state.mem[addr]);
            Delay::from_nanos(150)
        } else {
            self.o.set_high();
            Delay::from_nanos(20)
        }
    }
}

pub struct StateRam32k {
    pub mem: [u8; 1 << 15],
}

impl StateRam32k {
    fn new() -> Self {
        Self {
            mem: [0; 1 << 15],
        }
    }
}

// Static RAM 32k
#[comp]
pub struct AS6C62256 {
    a: In<10, 9, 8, 7, 6, 5, 4, 3, 25, 24, 21, 23, 2, 26, 1>,
    d: InOut<11, 12, 13, 15, 16, 17, 18, 19>,
    ce: In<20>,
    oe: In<22>,
    we: In<27>,
    vss: In<14>,
    vcc: In<28>,
    pub state: StateRam32k,
}

impl Component for AS6C62256 {
    fn eval(&mut self) -> Delay {
        if self.ce.get() != Signal::ZERO {
            self.d.set_high();
            return Delay::from_nanos(20);
        }

        if self.we.get() == Signal::ZERO {
            self.d.set_high();
            let addr = self.a.get_u16() as usize & 0x7FFF;
            let data = self.d.get_u8();
            self.state.mem[addr] = data;
            return Delay::from_nanos(25);
        }

        if self.oe.get() == Signal::ZERO {
            let addr = self.a.get_u16() as usize & 0x7FFF;
            self.d.set_u8(self.state.mem[addr]);
            Delay::from_nanos(55)
        } else {
            self.d.set_high();
            Delay::from_nanos(20)
        }
    }
}

pub struct StateRam8k {
    pub mem: [u8; 1 << 13],
}

impl StateRam8k {
    fn new() -> Self {
        Self {
            mem: [0; 1 << 13],
        }
    }
}

// Static RAM 8k (HM6264 pinout)
#[comp]
pub struct SRAM8K {
    a: In<10, 9, 8, 7, 6, 5, 4, 3, 25, 24, 21, 23, 2>,
    d: InOut<11, 12, 13, 15, 16, 17, 18, 19>,
    cs1: In<20>,
    cs2: In<26>,
    oe: In<22>,
    we: In<27>,
    nc: In<1>,
    vss: In<14>,
    vcc: In<28>,
    pub state: StateRam8k,
}

impl Component for SRAM8K {
    fn eval(&mut self) -> Delay {
        if self.cs1.get() != Signal::ZERO || self.cs2.get() != Signal::ONE {
            self.d.set_high();
            return Delay::from_nanos(20);
        }

        if self.we.get() == Signal::ZERO {
            self.d.set_high();
            let addr = self.a.get_u16() as usize & 0x1FFF;
            let data = self.d.get_u8();
            self.state.mem[addr] = data;
            return Delay::from_nanos(25);
        }

        if self.oe.get() == Signal::ZERO {
            let addr = self.a.get_u16() as usize & 0x1FFF;
            self.d.set_u8(self.state.mem[addr]);
            Delay::from_nanos(55)
        } else {
            self.d.set_high();
            Delay::from_nanos(20)
        }
    }
}