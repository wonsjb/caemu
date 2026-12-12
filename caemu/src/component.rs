use crate::delay::Delay;
use crate::bus::{Bus, Signal};

use std::rc::Rc;
use std::cell::RefCell;

pub trait Component {
    fn eval(&mut self) -> Delay;
    fn is_source(&self) -> bool {
        false
    }
}

pub trait Connect {
    fn connect(&mut self, bus: Rc<RefCell<Bus>>);
    fn get_name(&self, id: usize) -> String;
}


pub struct In {
    id: usize,
    bus: Option<Rc<RefCell<Bus>>>
}

pub struct InBus {
    inputs: Vec<In>,
    pin_ids: Vec<usize>,
    bus: Option<Rc<RefCell<Bus>>>,
}

pub struct Out {
    id: usize,
    bus: Option<Rc<RefCell<Bus>>>
}

pub struct OutBus {
    outputs: Vec<Out>,
    pin_ids: Vec<usize>,
    bus: Option<Rc<RefCell<Bus>>>,
}

pub struct InOut {
    id: usize,
    bus: Option<Rc<RefCell<Bus>>>
}

pub struct InOutBus {
    ios: Vec<InOut>,
    pin_ids: Vec<usize>,
    bus: Option<Rc<RefCell<Bus>>>,
}

impl In {
    pub fn new(id: usize) -> Self {
        Self {id: id - 1, bus: None}
    }

    #[inline]
    pub fn get(&self) -> Signal {
        match &self.bus {
            Some(bus) => bus.borrow().get(self.id),
            None => Signal::HIGH
        }      
    }

    #[inline]
    pub fn raised(&self) -> bool {
        match &self.bus {
            Some(bus) => bus.borrow().raised(self.id),
            None => false
        }
    }

    #[inline]
    pub fn fell(&self) -> bool {
        match &self.bus {
            Some(bus) => bus.borrow().fell(self.id),
            None => false
        }
    }

    pub fn connect(&mut self, bus: Rc<RefCell<Bus>>) {
        self.bus = Some(bus)
    }
}

impl InBus {
    pub fn new(ids: &[usize]) -> Self {
        let mut inputs = Vec::with_capacity(ids.len());
        let mut pin_ids = Vec::with_capacity(ids.len());
        for id in ids {
            inputs.push(In::new(*id));
            pin_ids.push(*id - 1);
        }
        Self {inputs, pin_ids, bus: None}
    }

    #[inline]
    pub fn get(&self, id: usize) -> Signal {
        self.inputs[id].get()
    }

    #[inline]
    pub fn get_u8(&self) -> u8 {
        match &self.bus {
            Some(bus) => bus.borrow().get_u8(&self.pin_ids),
            None => 0,
        }
    }

    #[inline]
    pub fn get_u16(&self) -> u16 {
        match &self.bus {
            Some(bus) => bus.borrow().get_u16(&self.pin_ids),
            None => 0,
        }
    }

    pub fn connect(&mut self, bus:Rc<RefCell<Bus>>) {
        self.bus = Some(bus.clone());
        for input in self.inputs.iter_mut() {
            input.connect(bus.clone());
        }
    }
}

impl Out {
    pub fn new(id: usize) -> Self {
        Self {id: id - 1, bus: None}
    }
    #[inline]
    pub fn set(&mut self, signal: Signal) {
        if let Some(bus) = &self.bus {
            bus.borrow_mut().set(self.id, signal);
        }
    }

    pub fn connect(&mut self, bus: Rc<RefCell<Bus>>) {
        self.bus = Some(bus)
    }
}

impl InOut {
    pub fn new(id: usize) -> Self {
        Self {id : id - 1, bus: None}
    }

    #[inline]
    pub fn get(&self) -> Signal {
        match &self.bus {
            Some(bus) => bus.borrow().get(self.id),
            None => Signal::HIGH
        }      
    }

    #[inline]
    pub fn raised(&self) -> bool {
        match &self.bus {
            Some(bus) => bus.borrow().raised(self.id),
            None => false
        }
    }

    #[inline]
    pub fn fell(&self) -> bool {
        match &self.bus {
            Some(bus) => bus.borrow().fell(self.id),
            None => false
        }
    }

    pub fn connect(&mut self, bus: Rc<RefCell<Bus>>) {
        self.bus = Some(bus)
    }

    #[inline]
    pub fn set(&mut self, signal: Signal) {
        if let Some(bus) = &self.bus {
            bus.borrow_mut().set(self.id, signal);
        }
    }
}

impl InOutBus {
    pub fn new(ids: &[usize]) -> Self {
        let mut ios = Vec::with_capacity(ids.len());
        let mut pin_ids = Vec::with_capacity(ids.len());
        for id in ids {
            ios.push(InOut::new(*id));
            pin_ids.push(*id - 1);
        }
        Self {ios, pin_ids, bus: None}
    }

    #[inline]
    pub fn get(&self, id: usize) -> Signal {
        self.ios[id].get()
    }

    #[inline]
    pub fn set(&mut self, id: usize, signal: Signal) {
        self.ios[id].set(signal);
    }

    #[inline]
    pub fn set_high(&mut self) {
        if let Some(bus) = &self.bus {
            bus.borrow_mut().set_high_pins(&self.pin_ids);
        }
    }

    #[inline]
    pub fn set_u8(&mut self, data: u8) {
        if let Some(bus) = &self.bus {
            bus.borrow_mut().set_u8(&self.pin_ids, data);
        }
    }

    #[inline]
    pub fn get_u8(&self) -> u8 {
        match &self.bus {
            Some(bus) => bus.borrow().get_u8(&self.pin_ids),
            None => 0,
        }
    }

    pub fn connect(&mut self, bus:Rc<RefCell<Bus>>) {
        self.bus = Some(bus.clone());
        for io in self.ios.iter_mut() {
            io.connect(bus.clone());
        }
    }
}

impl OutBus {
    pub fn new(ids: &[usize]) -> Self {
        let mut outputs = Vec::with_capacity(ids.len());
        let mut pin_ids = Vec::with_capacity(ids.len());
        for id in ids {
            outputs.push(Out::new(*id));
            pin_ids.push(*id - 1);
        }
        Self {outputs, pin_ids, bus: None}
    }

    #[inline]
    pub fn set(&mut self, id: usize, signal: Signal) {
        self.outputs[id].set(signal);
    }

    #[inline]
    pub fn set_high(&mut self) {
        if let Some(bus) = &self.bus {
            bus.borrow_mut().set_high_pins(&self.pin_ids);
        }
    }

    #[inline]
    pub fn set_u8(&mut self, data: u8) {
        if let Some(bus) = &self.bus {
            bus.borrow_mut().set_u8(&self.pin_ids, data);
        }
    }

    #[inline]
    pub fn set_u16(&mut self, data: u16) {
        if let Some(bus) = &self.bus {
            bus.borrow_mut().set_u16(&self.pin_ids, data);
        }
    }

    pub fn connect(&mut self, bus:Rc<RefCell<Bus>>) {
        self.bus = Some(bus.clone());
        for output in self.outputs.iter_mut() {
            output.connect(bus.clone());
        }
    }
}