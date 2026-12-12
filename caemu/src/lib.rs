pub mod board;
pub mod tester;
pub mod component;
pub mod delay;
pub mod bus;
pub mod logger;
pub mod kicad;

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::io::{self, Write};
    use std::rc::Rc;

    use crate::board::Board;
    use crate::bus::{Bus, Signal};
    use crate::component::{Component, Connect, In, Out};
    use crate::delay::Delay;
    use crate::tester::ProbeInput;

    #[test]
    fn delays_test() {
        assert_eq!(Delay::from_picos(1000), Delay::from_nanos(1));
        assert_eq!(Delay::from_nanos(1000), Delay::from_micros(1));
        assert_eq!(Delay::from_micros(1000), Delay::from_millis(1));
        assert_eq!(Delay::from_millis(1000), Delay::from_seconds(1));
    }

    struct TwoPinOut {
        pins: [Out; 2],
        vals: [Signal; 2],
    }

    impl TwoPinOut {
        fn new() -> Rc<RefCell<Self>> {
            Rc::new(RefCell::new(Self {
                pins: [Out::new(1), Out::new(2)],
                vals: [Signal::HIGH, Signal::HIGH],
            }))
        }
    }

    impl Connect for TwoPinOut {
        fn connect(&mut self, bus: Rc<RefCell<Bus>>) {
            self.pins[0].connect(bus.clone());
            self.pins[1].connect(bus);
        }
        fn get_name(&self, id: usize) -> String {
            format!("tp{}", id)
        }
    }

    impl Component for TwoPinOut {
        fn eval(&mut self) -> Delay {
            self.pins[0].set(self.vals[0]);
            self.pins[1].set(self.vals[1]);
            Delay::no_delay()
        }
        fn is_source(&self) -> bool {
            true
        }
    }

    struct TwoPinIn {
        pins: [In; 2],
        vals: [Signal; 2],
    }

    impl TwoPinIn {
        fn new() -> Rc<RefCell<Self>> {
            Rc::new(RefCell::new(Self {
                pins: [In::new(1), In::new(2)],
                vals: [Signal::HIGH, Signal::HIGH],
            }))
        }
    }

    impl Connect for TwoPinIn {
        fn connect(&mut self, bus: Rc<RefCell<Bus>>) {
            self.pins[0].connect(bus.clone());
            self.pins[1].connect(bus);
        }
        fn get_name(&self, id: usize) -> String {
            format!("tpi{}", id)
        }
    }

    impl Component for TwoPinIn {
        fn eval(&mut self) -> Delay {
            self.vals[0] = self.pins[0].get();
            self.vals[1] = self.pins[1].get();
            Delay::no_delay()
        }
    }

    #[test]
    fn socket_pins_one_based_test() {
        let mut board = Board::new();
        let src = TwoPinOut::new();
        let dst = TwoPinIn::new();
        let s_src = board.socket(2);
        let s_dst = board.socket(2);
        s_src.pins(&[1, 2]).connect(&s_dst.pins(&[1, 2]));

        let mut wb = board.wire();
        wb.plug(src.clone()).into(s_src);
        wb.plug(dst.clone()).into(s_dst);
        let mut cb = wb.complete();

        src.borrow_mut().vals = [Signal::ONE, Signal::ZERO];
        cb.eval();
        assert_eq!(dst.borrow().vals, [Signal::ONE, Signal::ZERO]);
    }

    struct EdgeWatcher {
        inp: In,
        val: Signal,
        saw_rise: bool,
        saw_fall: bool,
    }

    impl EdgeWatcher {
        fn new() -> Rc<RefCell<Self>> {
            Rc::new(RefCell::new(Self {
                inp: In::new(1),
                val: Signal::HIGH,
                saw_rise: false,
                saw_fall: false,
            }))
        }
    }

    impl Connect for EdgeWatcher {
        fn connect(&mut self, bus: Rc<RefCell<Bus>>) {
            self.inp.connect(bus);
        }
        fn get_name(&self, id: usize) -> String {
            format!("ew{}", id)
        }
    }

    impl Component for EdgeWatcher {
        fn eval(&mut self) -> Delay {
            self.val = self.inp.get();
            if self.inp.raised() {
                self.saw_rise = true;
            }
            if self.inp.fell() {
                self.saw_fall = true;
            }
            Delay::from_nanos(10)
        }
    }

    #[test]
    fn tristate_wired_and_and_edges_test() {
        let mut board = Board::new();
        let d1 = ProbeInput::new();
        let d2 = ProbeInput::new();
        let watcher = EdgeWatcher::new();

        let s1 = board.socket(1);
        let s2 = board.socket(1);
        let sw = board.socket(1);
        s1.pin(1).name("shared_bus");
        s1.pin(1).connect(&sw.pin(1));
        s2.pin(1).connect(&sw.pin(1));

        let mut wb = board.wire();
        wb.plug(d1.clone()).into(s1);
        wb.plug(d2.clone()).into(s2);
        wb.plug(watcher.clone()).into(sw);
        let mut cb = wb.complete();

        // Driver 1 drives ONE, Driver 2 is Hi-Z -> wire should be ONE
        d1.borrow_mut().set(Signal::ONE);
        d2.borrow_mut().set(Signal::HIGH);
        cb.eval();
        assert_eq!(watcher.borrow().val, Signal::ONE);

        // Driver 2 pulls ZERO while Driver 1 still drives ONE -> wired-AND ZERO & fell()
        d2.borrow_mut().set(Signal::ZERO);
        cb.eval();
        assert_eq!(watcher.borrow().val, Signal::ZERO);
        assert!(watcher.borrow().saw_fall);
        assert!(!watcher.borrow().saw_rise);

        // Driver 2 releases back to Hi-Z while Driver 1 drives ONE -> rises back to ONE & raised()
        d2.borrow_mut().set(Signal::HIGH);
        cb.eval();
        assert_eq!(watcher.borrow().val, Signal::ONE);
        assert!(watcher.borrow().saw_rise);

        // Both Hi-Z -> wire becomes HIGH
        d1.borrow_mut().set(Signal::HIGH);
        cb.eval();
        assert_eq!(watcher.borrow().val, Signal::HIGH);
    }

    struct SharedWriter(Rc<RefCell<Vec<u8>>>);
    impl Write for SharedWriter {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.0.borrow_mut().extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn vcd_writer_test() {
        let mut board = Board::new();
        let d = ProbeInput::new();
        let w = EdgeWatcher::new();
        let sd = board.socket(1);
        let sw = board.socket(1);
        sd.pin(1).name("clk_sig");
        sd.pin(1).connect(&sw.pin(1));

        let mut wb = board.wire();
        wb.plug(d.clone()).into(sd);
        wb.plug(w).into(sw);

        let buf = Rc::new(RefCell::new(Vec::new()));
        let mut cb = wb.complete_with_vcd(SharedWriter(buf.clone()));

        d.borrow_mut().set(Signal::ZERO);
        cb.eval();
        cb.move_time(Delay::from_nanos(100));
        d.borrow_mut().set(Signal::ONE);
        cb.eval();

        let vcd = String::from_utf8(buf.borrow().clone()).unwrap();
        assert!(vcd.contains("$var wire 1 B0 clk_sig $end"));
        assert!(vcd.contains("#0 0B0"));
        assert!(vcd.contains("#100000 1B0"));
    }

    #[test]
    fn board_introspection_and_wire_toggles_test() {
        let mut board = Board::new();
        let src = TwoPinOut::new();
        let dst = TwoPinIn::new();
        let s_src = board.socket(2);
        let s_dst = board.socket(2);
        s_src.pin(1).name("sig_a");
        s_src.pins(&[1, 2]).connect(&s_dst.pins(&[1, 2]));

        let mut wb = board.wire();
        wb.plug(src.clone()).into(s_src);
        wb.plug(dst.clone()).into(s_dst);
        let mut cb = wb.complete();

        assert_eq!(cb.component_count(), 2);
        assert_eq!(cb.component_type_name(0), "TwoPinOut");
        assert_eq!(cb.component_type_name(1), "TwoPinIn");
        assert_eq!(cb.component_pin_names(0), &["tp1", "tp2"]);
        assert_eq!(cb.wire_count(), 2);
        assert_eq!(cb.component_pin_count(0), 2);
        assert_eq!(cb.component_pin_name(0, 1), "tp1");
        assert_eq!(cb.component_pin_name(1, 2), "tpi2");

        let src_wires = cb.component_pin_wires(0);
        let dst_wires = cb.component_pin_wires(1);
        assert_eq!(src_wires, dst_wires);
        assert_eq!(cb.wire_name(src_wires[0]), "sig_a");

        cb.set_track_activity(true);
        src.borrow_mut().vals = [Signal::ZERO, Signal::ONE];
        cb.eval();
        src.borrow_mut().vals = [Signal::ONE, Signal::ONE];
        cb.move_time(Delay::from_nanos(10));
        cb.eval();

        assert_eq!(cb.wire_signal(src_wires[0]), Signal::ONE);
        assert_eq!(cb.wire_signal(src_wires[1]), Signal::ONE);

        let mut sigs = Vec::new();
        cb.wire_signals(&mut sigs);
        assert_eq!(sigs.len(), 2);

        let mut toggles = Vec::new();
        cb.take_wire_toggles(&mut toggles);
        assert_eq!(toggles[src_wires[0]], 2);
        assert_eq!(toggles[src_wires[1]], 1);

        // Cleared after take_wire_toggles
        cb.take_wire_toggles(&mut toggles);
        assert_eq!(toggles, vec![0, 0]);
    }
}