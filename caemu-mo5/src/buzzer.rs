use caemu::bus::{Bus, Signal};
use caemu::component::{Component, In};
use caemu::delay::Delay;
use caemu_macro::comp;

use std::cell::RefCell;
use std::rc::Rc;

pub struct BuzzerState {
    pub level: bool,
}

impl BuzzerState {
    fn new() -> Self {
        Self { level: false }
    }
}

/// Thomson MO5 1-bit internal speaker wired to System PIA PB0 ($A7C1 bit 0)
#[comp]
pub struct MO5Buzzer {
    input: In<1>,
    pub state: BuzzerState,
}

impl Component for MO5Buzzer {
    fn eval(&mut self) -> Delay {
        self.state.level = self.input.get() == Signal::ONE;
        Delay::from_nanos(10)
    }
}
