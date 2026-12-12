use std::cell::RefCell;
use std::collections::HashMap;
use std::io::Write;
use std::rc::Rc;

use crate::bus::{Bus, IOAction, Signal, Wire};
use crate::component::{Component, Connect};
use crate::delay::Delay;
use crate::logger::Logger;

use petgraph::algo::tarjan_scc;
use petgraph::prelude::*;
use petgraph::Graph;

struct Connection {
    from: usize,
    to: usize,
}

struct InternalSocket {
    size: usize,
}

pub struct Board {
    sockets: Vec<Rc<InternalSocket>>,
    connections: Rc<RefCell<Vec<Connection>>>,
    current_count: usize,
    names: Rc<RefCell<HashMap<usize, String>>>,
}

pub struct Socket {
    internal: Rc<InternalSocket>,
    component: Option<Rc<RefCell<dyn Component>>>,
    location: usize,
    connections: Rc<RefCell<Vec<Connection>>>,
    names: Rc<RefCell<HashMap<usize, String>>>,
}

pub struct Pin {
    id: usize,
    connections: Rc<RefCell<Vec<Connection>>>,
    names: Rc<RefCell<HashMap<usize, String>>>,
}

pub struct Pins {
    ids: Vec<usize>,
    connections: Rc<RefCell<Vec<Connection>>>,
}

struct WiredComponent {
    component: Rc<RefCell<dyn Component>>,
    bus: Rc<RefCell<Bus>>,
    type_name: String,
    pin_names: Vec<String>,
}

pub struct WiredBoard {
    components: Vec<WiredComponent>,
    id_to_wire: Vec<usize>,
    wires: Rc<RefCell<Vec<Wire>>>,
    names: Rc<RefCell<HashMap<usize, String>>>,
}

impl Board {
    pub fn new() -> Self {
        Board {
            sockets: Vec::new(),
            connections: Rc::from(RefCell::from(Vec::new())),
            names: Rc::from(RefCell::from(HashMap::new())),
            current_count: 0,
        }
    }

    pub fn socket(&mut self, size: usize) -> Socket {
        let internal = Rc::new(InternalSocket { size });
        self.sockets.push(internal.clone());
        let res = Socket {
            internal,
            component: Option::None,
            location: self.current_count,
            names: self.names.clone(),
            connections: self.connections.clone(),
        };
        self.current_count += size;
        res
    }

    pub fn wire(self) -> WiredBoard {
        let mut graph: Graph<usize, (), Undirected> =
            Graph::with_capacity(self.current_count, self.connections.borrow().len());
        let mut all_nodes = Vec::with_capacity(self.current_count);
        let mut names = HashMap::new();
        for i in 0..self.current_count {
            all_nodes.push(graph.add_node(i));
        }

        graph.extend_with_edges(
            self.connections
                .borrow()
                .iter()
                .map(|x| (all_nodes[x.from], all_nodes[x.to])),
        );

        let connected = tarjan_scc(&graph);

        let mut id_to_wire = vec![usize::MAX; self.current_count];
        for (i, g) in connected.iter().enumerate() {
            for node in g {
                let id = *graph.node_weight(*node).unwrap();
                id_to_wire[id] = i;
                if let Some(name) = self.names.borrow().get(&id) {
                    names.insert(i, name.clone());
                }
            }
        }

        let wire_count = connected.len();
        WiredBoard {
            components: Vec::new(),
            id_to_wire,
            names: Rc::from(RefCell::from(names)),
            wires: Rc::from(RefCell::from(vec![Wire::new(); wire_count])),
        }
    }
}

fn short_type_name<T>() -> String {
    let full = std::any::type_name::<T>();
    let base = full.split('<').next().unwrap_or(full);
    base.rsplit("::").next().unwrap_or(base).to_string()
}

pub struct BoardComponent<'a, T: Component + Connect + 'static> {
    component: Rc<RefCell<T>>,
    board: &'a mut WiredBoard,
}

impl<'a, T: Component + Connect> BoardComponent<'a, T> {
    pub fn into(self, mut socket: Socket) {
        socket.component = Some(self.component.clone());
        let size = socket.internal.size;
        let mut inputs = Vec::with_capacity(size);
        let mut output = Vec::with_capacity(size);
        let mut last_applied = Vec::with_capacity(size);
        let mut pin_names = Vec::with_capacity(size);
        {
            let comp_ref = self.component.borrow();
            let mut names_ref = self.board.names.borrow_mut();
            for i in 0..size {
                let wire = self.board.id_to_wire[socket.location + i];
                let pname = comp_ref.get_name(i + 1);
                inputs.push(wire);
                output.push(IOAction::None);
                last_applied.push(Signal::HIGH);
                names_ref.entry(wire).or_insert_with(|| pname.clone());
                pin_names.push(pname);
            }
        }
        let bus = Rc::from(RefCell::from(Bus {
            ids: inputs,
            read_pins: RefCell::from(Vec::with_capacity(size)),
            output,
            dirty_outputs: Vec::with_capacity(size),
            wrote_output: false,
            last_applied,
            wires: self.board.wires.clone(),
        }));
        self.component.borrow_mut().connect(bus.clone());
        self.board.components.push(WiredComponent {
            component: self.component,
            bus,
            type_name: short_type_name::<T>(),
            pin_names,
        })
    }
}

pub struct CompleteBoard {
    components: Vec<WiredComponent>,
    wires: Rc<RefCell<Vec<Wire>>>,
    wire_names: Vec<String>,
    wire_toggles: Vec<u32>,
    track_activity: bool,
    wire_to_comps: Vec<Vec<usize>>,
    source_comps: Vec<usize>,
    initialized: bool,
    schedule: Vec<(Delay, usize, u64)>,
    comp_seq: Vec<u64>,
    comp_dirty: Vec<bool>,
    dirty_list: Vec<usize>,
    changed_wires: Vec<usize>,
    step_comps: Vec<usize>,
    time: Delay,
    logger: Option<Logger>,
}

#[inline]
fn schedule_push(schedule: &mut Vec<(Delay, usize, u64)>, item: (Delay, usize, u64)) {
    let mut idx = schedule.len();
    while idx > 0 && schedule[idx - 1].0 < item.0 {
        idx -= 1;
    }
    schedule.insert(idx, item);
}

impl CompleteBoard {
    pub fn move_time(&mut self, time: Delay) {
        self.time = time;
    }

    pub fn time(&self) -> Delay {
        self.time
    }

    pub fn set_track_activity(&mut self, enabled: bool) {
        if self.track_activity != enabled {
            self.track_activity = enabled;
            self.wire_toggles.fill(0);
        }
    }

    pub fn wire_count(&self) -> usize {
        self.wires.borrow().len()
    }

    pub fn component_count(&self) -> usize {
        self.components.len()
    }

    pub fn wire_signal(&self, wire: usize) -> Signal {
        self.wires
            .borrow()
            .get(wire)
            .map(|w| w.signal)
            .unwrap_or(Signal::HIGH)
    }

    pub fn wire_signals(&self, out: &mut Vec<Signal>) {
        let wires = self.wires.borrow();
        out.clear();
        out.extend(wires.iter().map(|w| w.signal));
    }

    pub fn wire_name(&self, wire: usize) -> &str {
        self.wire_names
            .get(wire)
            .map(|s| s.as_str())
            .unwrap_or("")
    }

    pub fn take_wire_toggles(&mut self, out: &mut Vec<u32>) {
        out.clear();
        out.extend_from_slice(&self.wire_toggles);
        self.wire_toggles.fill(0);
    }

    pub fn component_pin_count(&self, comp_idx: usize) -> usize {
        self.components
            .get(comp_idx)
            .map(|c| c.bus.borrow().ids.len())
            .unwrap_or(0)
    }

    pub fn component_pin_wires(&self, comp_idx: usize) -> Vec<usize> {
        self.components
            .get(comp_idx)
            .map(|c| c.bus.borrow().ids.clone())
            .unwrap_or_default()
    }

    pub fn component_pin_name(&self, comp_idx: usize, pin_1based: usize) -> String {
        self.components
            .get(comp_idx)
            .and_then(|c| c.pin_names.get(pin_1based.saturating_sub(1)))
            .cloned()
            .unwrap_or_default()
    }

    pub fn component_type_name(&self, comp_idx: usize) -> &str {
        self.components
            .get(comp_idx)
            .map(|c| c.type_name.as_str())
            .unwrap_or("")
    }

    pub fn component_pin_names(&self, comp_idx: usize) -> &[String] {
        self.components
            .get(comp_idx)
            .map(|c| c.pin_names.as_slice())
            .unwrap_or(&[])
    }

    pub fn eval(&mut self) {
        let mut current_time = self.time;

        if !self.initialized {
            for (i, c) in self.components.iter_mut().enumerate() {
                c.bus.borrow_mut().clear_io();
                let delay = c.component.borrow_mut().eval();
                if c.bus.borrow().wrote_output {
                    let output_time = current_time.plus(&delay);
                    self.comp_seq[i] += 1;
                    schedule_push(&mut self.schedule, (output_time, i, self.comp_seq[i]));
                }
            }
            self.initialized = true;
        } else {
            for &i in &self.source_comps {
                let c = &mut self.components[i];
                c.bus.borrow_mut().clear_read();
                let delay = c.component.borrow_mut().eval();
                if c.bus.borrow().wrote_output {
                    let output_time = current_time.plus(&delay);
                    self.comp_seq[i] += 1;
                    schedule_push(&mut self.schedule, (output_time, i, self.comp_seq[i]));
                }
            }
        }

        while let Some(&(t, _, _)) = self.schedule.last() {
            self.step_comps.clear();
            while let Some(&(et, idx, seq)) = self.schedule.last() {
                if et != t {
                    break;
                }
                self.schedule.pop();
                if seq == self.comp_seq[idx] {
                    self.step_comps.push(idx);
                }
            }
            if self.step_comps.is_empty() {
                continue;
            }
            current_time = t;

            self.changed_wires.clear();
            for &idx in &self.step_comps {
                let component = &mut self.components[idx];
                component.bus.borrow_mut().apply(&mut self.changed_wires);
            }

            if let Some(logger) = &mut self.logger {
                logger.log(&self.wires.borrow(), &current_time);
            }

            if !self.changed_wires.is_empty() {
                if self.track_activity {
                    for &wire in &self.changed_wires {
                        self.wire_toggles[wire] = self.wire_toggles[wire].saturating_add(1);
                    }
                }
                self.dirty_list.clear();
                for &wire in &self.changed_wires {
                    for &comp_idx in &self.wire_to_comps[wire] {
                        if !self.comp_dirty[comp_idx] {
                            self.comp_dirty[comp_idx] = true;
                            self.dirty_list.push(comp_idx);
                        }
                    }
                }

                for &comp_idx in &self.dirty_list {
                    self.comp_dirty[comp_idx] = false;
                    let c = &mut self.components[comp_idx];
                    if c.bus.borrow().is_dirty() {
                        c.bus.borrow_mut().clear_read();
                        let delay = c.component.borrow_mut().eval();
                        if c.bus.borrow().wrote_output {
                            let output_time = current_time.plus(&delay);
                            self.comp_seq[comp_idx] += 1;
                            schedule_push(
                                &mut self.schedule,
                                (output_time, comp_idx, self.comp_seq[comp_idx]),
                            );
                        }
                    }
                }

                {
                    let mut wires = self.wires.borrow_mut();
                    for &wire in &self.changed_wires {
                        wires[wire].raised = false;
                        wires[wire].fell = false;
                    }
                }
            }
        }
        self.time = current_time;
    }
}

impl WiredBoard {
    pub fn plug<'a, T: Component + Connect>(
        &'a mut self,
        component: Rc<RefCell<T>>,
    ) -> BoardComponent<'a, T> {
        BoardComponent {
            component,
            board: self,
        }
    }

    fn build_complete(self, logger: Option<Logger>) -> CompleteBoard {
        let num_wires = self.wires.borrow().len();
        let num_comps = self.components.len();

        let wire_names = {
            let names_map = self.names.borrow();
            (0..num_wires)
                .map(|i| {
                    names_map
                        .get(&i)
                        .cloned()
                        .unwrap_or_else(|| format!("W{}", i))
                })
                .collect()
        };

        let mut wire_to_comps = vec![Vec::new(); num_wires];
        let mut source_comps = Vec::new();
        for (comp_idx, wc) in self.components.iter().enumerate() {
            for &wire in &wc.bus.borrow().ids {
                if !wire_to_comps[wire].contains(&comp_idx) {
                    wire_to_comps[wire].push(comp_idx);
                }
            }
            if wc.component.borrow().is_source() {
                source_comps.push(comp_idx);
            }
        }

        CompleteBoard {
            components: self.components,
            wires: self.wires,
            wire_names,
            wire_toggles: vec![0; num_wires],
            track_activity: false,
            wire_to_comps,
            source_comps,
            initialized: false,
            schedule: Vec::with_capacity(num_comps * 2),
            comp_seq: vec![0; num_comps],
            comp_dirty: vec![false; num_comps],
            dirty_list: Vec::with_capacity(num_comps),
            changed_wires: Vec::with_capacity(num_wires),
            step_comps: Vec::with_capacity(num_comps),
            time: Delay::no_delay(),
            logger,
        }
    }

    pub fn complete(self) -> CompleteBoard {
        self.build_complete(None)
    }

    pub fn complete_with_vcd<W: Write + 'static>(self, writer: W) -> CompleteBoard {
        let len = self.wires.borrow().len();
        let logger = Logger::new_writer(len, self.names.borrow(), writer);
        self.build_complete(Some(logger))
    }
}

impl Socket {
    pub fn pin(&self, pin: usize) -> Pin {
        Pin {
            id: self.location + pin - 1,
            names: self.names.clone(),
            connections: self.connections.clone(),
        }
    }

    pub fn pins(&self, pins: &[usize]) -> Pins {
        let mut pins_vec = Vec::with_capacity(pins.len());
        for i in pins {
            pins_vec.push(self.location + i - 1);
        }
        Pins {
            ids: pins_vec,
            connections: self.connections.clone(),
        }
    }
}

impl Pin {
    pub fn connect(&self, other: &Pin) {
        self.connections.borrow_mut().push(Connection {
            from: self.id,
            to: other.id,
        });
    }

    pub fn name(&self, name: &str) {
        self.names.borrow_mut().insert(self.id, String::from(name));
    }
}

impl Pins {
    pub fn connect(&self, other: &Pins) -> &Self {
        for (from, to) in self.ids.iter().zip(&other.ids) {
            self.connections.borrow_mut().push(Connection {
                from: *from,
                to: *to,
            });
        }
        self
    }
}