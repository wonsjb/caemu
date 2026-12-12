use caemu::bus::{Bus, Signal};
use caemu::component::{Component, In, InBus, Out};
use caemu::delay::Delay;
use caemu_macro::comp;

use std::cell::RefCell;
use std::rc::Rc;

#[comp]
pub struct Terminal {
    d: In<1, 2, 3, 4, 5, 6, 7, 8>,
    we: In<9>,
    ce: In<10>,
}

impl Component for Terminal {
    fn eval(&mut self) -> Delay {
        if self.ce.get() == Signal::ZERO && self.we.raised() {
            let data = self.d.get_u8() as char;
            print!("{}", data);
        }
        Delay::from_nanos(40)
    }
}

pub struct ClockState {
    pub level: Signal,
}

impl ClockState {
    fn new() -> Self {
        Self {
            level: Signal::ZERO,
        }
    }
}

#[comp]
pub struct Clock {
    out: Out<1>,
    pub state: ClockState,
}

impl Clock {
    pub fn toggle(&mut self) {
        self.state.level = match self.state.level {
            Signal::ZERO => Signal::ONE,
            _ => Signal::ZERO,
        };
    }

    pub fn set(&mut self, level: Signal) {
        self.state.level = level;
    }
}

impl Component for Clock {
    fn eval(&mut self) -> Delay {
        self.out.set(self.state.level);
        Delay::no_delay()
    }

    fn is_source(&self) -> bool {
        true
    }
}

pub struct LogicSourceState {
    pub level: Signal,
    pub dynamic: bool,
}

impl LogicSourceState {
    fn new() -> Self {
        Self {
            level: Signal::ONE,
            dynamic: true,
        }
    }
}

#[comp]
pub struct LogicSource {
    out: Out<1>,
    pub state: LogicSourceState,
}

impl LogicSource {
    pub fn set(&mut self, level: Signal) {
        self.state.level = level;
    }

    pub fn set_static(&mut self, level: Signal) {
        self.state.level = level;
        self.state.dynamic = false;
    }
}

impl Component for LogicSource {
    fn eval(&mut self) -> Delay {
        self.out.set(self.state.level);
        Delay::no_delay()
    }

    fn is_source(&self) -> bool {
        self.state.dynamic
    }
}
