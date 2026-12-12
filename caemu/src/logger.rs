use crate::bus::{Signal, Wire};
use crate::delay::Delay;

use std::cell::Ref;
use std::collections::HashMap;
use std::io::{self, Write};
use std::time::Instant;

pub struct Logger {
    previous: Vec<Signal>,
    writer: Box<dyn Write>,
}

impl Logger {
    pub fn new(len: usize, names: Ref<HashMap<usize, String>>) -> Self {
        Self::new_writer(len, names, io::stdout())
    }

    pub fn new_writer<W: Write + 'static>(
        len: usize,
        names: Ref<HashMap<usize, String>>,
        writer: W,
    ) -> Self {
        let mut logger = Logger {
            previous: Vec::with_capacity(len),
            writer: Box::new(writer),
        };
        let _ = writeln!(logger.writer, "$date {:?} $end", Instant::now());
        let _ = writeln!(logger.writer, "$version caemu 0.0.1 $end");
        let _ = writeln!(logger.writer, "$comment");
        let _ = writeln!(logger.writer, "   Caemu simulation logger");
        let _ = writeln!(logger.writer, "$end");
        let _ = writeln!(logger.writer, "$timescale 1 ps $end");
        let _ = writeln!(logger.writer, "$scope module caemu $end");
        for i in 0..len {
            match names.get(&i) {
                None => {
                    let _ = writeln!(logger.writer, "$var wire 1 B{} B{} $end", i, i);
                }
                Some(name) => {
                    let _ = writeln!(logger.writer, "$var wire 1 B{} {} $end", i, name);
                }
            }
            logger.previous.push(Signal::HIGH);
        }
        let _ = writeln!(logger.writer, "$upscope $end");
        let _ = writeln!(logger.writer, "$enddefinitions $end");
        logger
    }

    pub fn log(&mut self, wires: &[Wire], current_time: &Delay) {
        let mut has_started = false;
        for (i, w) in wires.iter().enumerate() {
            if w.signal != self.previous[i] {
                let value = match w.signal {
                    Signal::ONE => "1",
                    Signal::ZERO => "0",
                    Signal::HIGH => "x",
                };
                if !has_started {
                    let _ = write!(self.writer, "#{}", current_time.picoseconds);
                    has_started = true;
                }
                let _ = write!(self.writer, " {}B{}", value, i);
                self.previous[i] = w.signal;
            }
        }
        if has_started {
            let _ = writeln!(self.writer);
        }
    }
}