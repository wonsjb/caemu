use std::cell::RefCell;
use std::rc::Rc;

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Signal {
    ZERO,
    ONE,
    HIGH,
}

#[derive(Debug, Clone, Copy)]
pub enum IOAction {
    None,
    IO(Signal),
}

#[derive(Debug, Clone, Copy)]
pub struct Wire {
    pub signal: Signal,
    pub raised: bool,
    pub fell: bool,
    pub ones: u16,
    pub zeros: u16,
}

impl Wire {
    pub fn new() -> Self {
        Self {
            signal: Signal::HIGH,
            raised: false,
            fell: false,
            ones: 0,
            zeros: 0,
        }
    }
}

pub struct Bus {
    pub ids: Vec<usize>,
    pub read_pins: RefCell<Vec<(u16, Signal)>>,
    pub output: Vec<IOAction>,
    pub dirty_outputs: Vec<u16>,
    pub wrote_output: bool,
    pub last_applied: Vec<Signal>,
    pub wires: Rc<RefCell<Vec<Wire>>>,
}

impl Bus {
    #[inline]
    pub fn get(&self, index: usize) -> Signal {
        let res = self.wires.borrow()[self.ids[index]].signal;
        self.read_pins.borrow_mut().push((index as u16, res));
        res
    }

    #[inline]
    pub fn raised(&self, index: usize) -> bool {
        let wire = self.ids[index];
        let w = self.wires.borrow()[wire];
        self.read_pins.borrow_mut().push((index as u16, w.signal));
        w.raised
    }

    #[inline]
    pub fn fell(&self, index: usize) -> bool {
        let wire = self.ids[index];
        let w = self.wires.borrow()[wire];
        self.read_pins.borrow_mut().push((index as u16, w.signal));
        w.fell
    }

    #[inline]
    pub fn get_u8(&self, pin_indices: &[usize]) -> u8 {
        let wires = self.wires.borrow();
        let mut read_pins = self.read_pins.borrow_mut();
        let mut res: u8 = 0;
        for (i, &pin) in pin_indices.iter().take(8).enumerate() {
            let sig = wires[self.ids[pin]].signal;
            read_pins.push((pin as u16, sig));
            if sig == Signal::ONE {
                res |= 1 << i;
            }
        }
        res
    }

    #[inline]
    pub fn get_u16(&self, pin_indices: &[usize]) -> u16 {
        let wires = self.wires.borrow();
        let mut read_pins = self.read_pins.borrow_mut();
        let mut res: u16 = 0;
        for (i, &pin) in pin_indices.iter().take(16).enumerate() {
            let sig = wires[self.ids[pin]].signal;
            read_pins.push((pin as u16, sig));
            if sig == Signal::ONE {
                res |= 1 << i;
            }
        }
        res
    }

    #[inline]
    pub fn set(&mut self, index: usize, signal: Signal) {
        let was_none = matches!(self.output[index], IOAction::None);
        if !was_none || signal != self.last_applied[index] {
            if was_none {
                self.dirty_outputs.push(index as u16);
            }
            self.output[index] = IOAction::IO(signal);
            self.wrote_output = true;
        }
    }

    #[inline]
    pub fn set_u8(&mut self, pin_indices: &[usize], data: u8) {
        for (i, &pin) in pin_indices.iter().take(8).enumerate() {
            let sig = if (data & (1 << i)) != 0 {
                Signal::ONE
            } else {
                Signal::ZERO
            };
            self.set(pin, sig);
        }
    }

    #[inline]
    pub fn set_u16(&mut self, pin_indices: &[usize], data: u16) {
        for (i, &pin) in pin_indices.iter().take(16).enumerate() {
            let sig = if (data & (1 << i)) != 0 {
                Signal::ONE
            } else {
                Signal::ZERO
            };
            self.set(pin, sig);
        }
    }

    #[inline]
    pub fn set_high_pins(&mut self, pin_indices: &[usize]) {
        for &pin in pin_indices {
            self.set(pin, Signal::HIGH);
        }
    }

    #[inline]
    pub fn is_dirty(&self) -> bool {
        let wires = self.wires.borrow();
        for &(pos, signal) in self.read_pins.borrow().iter() {
            let wire_idx = self.ids[pos as usize];
            if signal != wires[wire_idx].signal {
                return true;
            }
        }
        false
    }

    #[inline]
    pub fn clear_read(&mut self) {
        self.read_pins.borrow_mut().clear();
        self.wrote_output = false;
    }

    #[inline]
    pub fn clear_io(&mut self) {
        self.read_pins.borrow_mut().clear();
        for &pos in &self.dirty_outputs {
            self.output[pos as usize] = IOAction::None;
        }
        self.dirty_outputs.clear();
        self.wrote_output = false;
    }

    #[inline]
    pub fn clear(&mut self) {
        self.clear_io();
    }

    pub fn apply(&mut self, changed_wires: &mut Vec<usize>) {
        let mut wires = self.wires.borrow_mut();

        for &pos_u16 in &self.dirty_outputs {
            let pos = pos_u16 as usize;
            if let IOAction::IO(new_sig) = self.output[pos] {
                self.output[pos] = IOAction::None;
                let prev_sig = self.last_applied[pos];
                if new_sig == prev_sig {
                    continue;
                }

                let wire_id = self.ids[pos];
                let w = &mut wires[wire_id];

                match prev_sig {
                    Signal::ZERO => w.zeros -= 1,
                    Signal::ONE => w.ones -= 1,
                    Signal::HIGH => {}
                }
                match new_sig {
                    Signal::ZERO => w.zeros += 1,
                    Signal::ONE => w.ones += 1,
                    Signal::HIGH => {}
                }
                self.last_applied[pos] = new_sig;

                let resolved = if w.zeros > 0 {
                    Signal::ZERO
                } else if w.ones > 0 {
                    Signal::ONE
                } else {
                    Signal::HIGH
                };

                let old = w.signal;
                if resolved != old {
                    if old == Signal::ZERO && resolved == Signal::ONE {
                        w.raised = true;
                    } else if old == Signal::ONE && resolved == Signal::ZERO {
                        w.fell = true;
                    }
                    w.signal = resolved;
                    changed_wires.push(wire_id);
                }
            }
        }
        self.dirty_outputs.clear();
    }
}