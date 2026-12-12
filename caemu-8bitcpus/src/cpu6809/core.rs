use super::decode::{decode_page1, decode_page2, decode_page3, AddrMode, Op};
use super::registers::{Regs, CC_E, CC_F, CC_I, CC_Z};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BusOp {
    Read(u16),
    Write(u16, u8),
    Internal(u16),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CycleOutput {
    pub bus_op: BusOp,
    pub bs: bool,
    pub ba: bool,
    pub avma: bool,
    pub lic: bool,
    pub busy: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum IntKind {
    Nmi,
    Firq,
    Irq,
    Swi,
    Swi2,
    Swi3,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PendingAction {
    None,
    FetchPage1,
    FetchPage2,
    FetchPage3,
    ResetHi,
    ResetLo,
    ReadImm8(Op),
    ReadImm16Hi,
    ReadImm16Lo(Op),
    ReadRel8(Op),
    ReadRel16Hi,
    ReadRel16Lo(Op),
    ReadDirOffset(Op),
    ReadExtHi,
    ReadExtLo(Op),
    ReadIdxPostbyte(Op),
    ReadIdxOffset8(u8, bool, Op),
    ReadIdxOffset16Hi,
    ReadIdxOffset16Lo(u8, bool, Op),
    ReadIdxPtrHi,
    ReadIdxPtrLo(Op),
    ReadMem8(Op),
    ReadMem16Hi,
    ReadMem16Lo(Op),
    ReadRmw8,
    WriteMem8,
    WriteMem16Hi,
    WriteMem16Lo,
    PushSByte,
    PushUByte,
    PullSByte(u8),
    PullUByte(u8),
    RtiPullCc,
    RtiPullSByte(u8),
    IntVectorHi(IntKind),
    IntVectorLo(IntKind),
    InternalOnly,
    ExecInherent(Op),
    ExecRmw(Op),
    ExecLea(Op),
    ExecJsr,
    ExecCwai(u8),
    ExecSync,
}

#[derive(Debug, Clone, Copy)]
struct MicroStep {
    bus_op: BusOp,
    action: PendingAction,
    bs: bool,
    ba: bool,
    busy: bool,
}

impl MicroStep {
    fn read(addr: u16, action: PendingAction) -> Self {
        Self {
            bus_op: BusOp::Read(addr),
            action,
            bs: false,
            ba: false,
            busy: false,
        }
    }

    fn write(addr: u16, val: u8, action: PendingAction) -> Self {
        Self {
            bus_op: BusOp::Write(addr, val),
            action,
            bs: false,
            ba: false,
            busy: false,
        }
    }

    fn internal(addr: u16, action: PendingAction) -> Self {
        Self {
            bus_op: BusOp::Internal(addr),
            action,
            bs: false,
            ba: false,
            busy: false,
        }
    }
}

struct MicroQueue {
    buf: [MicroStep; 32],
    head: usize,
    len: usize,
}

impl MicroQueue {
    fn new() -> Self {
        let dummy = MicroStep::internal(0xFFFF, PendingAction::None);
        Self {
            buf: [dummy; 32],
            head: 0,
            len: 0,
        }
    }

    #[inline]
    fn clear(&mut self) {
        self.head = 0;
        self.len = 0;
    }

    #[inline]
    fn is_empty(&self) -> bool {
        self.len == 0
    }

    #[inline]
    fn push(&mut self, step: MicroStep) {
        debug_assert!(self.len < self.buf.len(), "MicroQueue overflow");
        let idx = (self.head + self.len) & 31;
        self.buf[idx] = step;
        self.len += 1;
    }

    #[inline]
    fn pop(&mut self) -> MicroStep {
        debug_assert!(self.len > 0);
        let step = self.buf[self.head];
        self.head = (self.head + 1) & 31;
        self.len -= 1;
        step
    }

    fn push_internal(&mut self, count: usize) {
        for _ in 0..count {
            self.push(MicroStep::internal(0xFFFF, PendingAction::InternalOnly));
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WaitMode {
    None,
    Sync,
    Cwai,
}

pub struct Core6809 {
    pub regs: Regs,
    pub nmi_armed: bool,
    nmi_latched: bool,
    last_nmi_line: bool,
    in_reset: bool,
    wait_mode: WaitMode,

    queue: MicroQueue,
    current_action: PendingAction,
    tmp_hi: u8,
    ea: u16,
    rmw_val: u8,
}

impl Core6809 {
    pub fn new() -> Self {
        Self {
            regs: Regs {
                cc: CC_I | CC_F,
                ..Regs::default()
            },
            nmi_armed: false,
            nmi_latched: false,
            last_nmi_line: false,
            in_reset: true,
            wait_mode: WaitMode::None,
            queue: MicroQueue::new(),
            current_action: PendingAction::None,
            tmp_hi: 0,
            ea: 0,
            rmw_val: 0,
        }
    }

    fn begin_reset_sequence(&mut self) {
        self.regs.dp = 0;
        self.regs.cc = CC_I | CC_F;
        self.nmi_armed = false;
        self.nmi_latched = false;
        self.wait_mode = WaitMode::None;
        self.queue.clear();
        self.current_action = PendingAction::None;
        self.queue
            .push(MicroStep::read(0xFFFE, PendingAction::ResetHi));
        self.queue
            .push(MicroStep::read(0xFFFF, PendingAction::ResetLo));
    }

    fn emit_next_from_queue(&mut self) -> CycleOutput {
        let step = self.queue.pop();
        self.current_action = step.action;
        let lic = self.queue.is_empty()
            && !matches!(
                step.action,
                PendingAction::FetchPage1
                    | PendingAction::FetchPage2
                    | PendingAction::FetchPage3
                    | PendingAction::ReadImm8(
                        Op::Orcc
                            | Op::Andcc
                            | Op::Tfr
                            | Op::Exg
                            | Op::Cwai
                            | Op::PshS
                            | Op::PshU
                            | Op::PulS
                            | Op::PulU
                    )
                    | PendingAction::ReadDirOffset(_)
                    | PendingAction::ReadExtHi
                    | PendingAction::ReadExtLo(_)
                    | PendingAction::ReadIdxPostbyte(_)
                    | PendingAction::ReadIdxOffset8(_, _, _)
                    | PendingAction::ReadIdxOffset16Hi
                    | PendingAction::ReadIdxOffset16Lo(_, _, _)
                    | PendingAction::ReadIdxPtrHi
                    | PendingAction::ReadIdxPtrLo(_)
                    | PendingAction::ReadImm16Lo(
                        Op::SubD | Op::AddD | Op::CmpD | Op::CmpX | Op::CmpY | Op::CmpU | Op::CmpS
                    )
                    | PendingAction::ReadMem16Lo(
                        Op::SubD | Op::AddD | Op::CmpD | Op::CmpX | Op::CmpY | Op::CmpU | Op::CmpS
                    )
                    | PendingAction::ReadRel8(_)
                    | PendingAction::ReadRel16Lo(_)
                    | PendingAction::ExecRmw(_)
                    | PendingAction::ExecJsr
                    | PendingAction::RtiPullCc
                    | PendingAction::ExecCwai(_)
            );
        CycleOutput {
            bus_op: step.bus_op,
            bs: step.bs,
            ba: step.ba,
            avma: !matches!(step.bus_op, BusOp::Internal(_)),
            lic,
            busy: step.busy,
        }
    }

    pub fn tick(
        &mut self,
        data_in: u8,
        reset: bool,
        nmi_line: bool,
        irq_line: bool,
        firq_line: bool,
        halt_line: bool,
    ) -> CycleOutput {
        if nmi_line && !self.last_nmi_line && self.nmi_armed {
            self.nmi_latched = true;
        }
        self.last_nmi_line = nmi_line;

        if reset {
            self.in_reset = true;
            self.regs.dp = 0;
            self.regs.cc = CC_I | CC_F;
            self.nmi_armed = false;
            self.nmi_latched = false;
            self.wait_mode = WaitMode::None;
            self.queue.clear();
            self.current_action = PendingAction::None;
            return CycleOutput {
                bus_op: BusOp::Internal(0xFFFF),
                bs: false,
                ba: false,
                avma: false,
                lic: false,
                busy: false,
            };
        }

        if self.in_reset {
            self.in_reset = false;
            self.begin_reset_sequence();
            return self.emit_next_from_queue();
        }

        self.complete_step(data_in);

        if !self.queue.is_empty() {
            return self.emit_next_from_queue();
        }

        match self.wait_mode {
            WaitMode::Sync => {
                if self.nmi_latched || firq_line || irq_line {
                    self.wait_mode = WaitMode::None;
                    if let Some(int) = self.pending_interrupt(irq_line, firq_line) {
                        self.enqueue_interrupt(int, true);
                        return self.emit_next_from_queue();
                    }
                    // Interrupt was masked: resume at next instruction
                } else {
                    self.current_action = PendingAction::None;
                    return CycleOutput {
                        bus_op: BusOp::Internal(0xFFFF),
                        bs: false,
                        ba: true,
                        avma: false,
                        lic: false,
                        busy: false,
                    };
                }
            }
            WaitMode::Cwai => {
                if let Some(int) = self.pending_interrupt(irq_line, firq_line) {
                    self.wait_mode = WaitMode::None;
                    self.enqueue_interrupt(int, false);
                    return self.emit_next_from_queue();
                } else {
                    self.current_action = PendingAction::None;
                    return CycleOutput {
                        bus_op: BusOp::Internal(0xFFFF),
                        bs: false,
                        ba: true,
                        avma: false,
                        lic: false,
                        busy: false,
                    };
                }
            }
            WaitMode::None => {}
        }

        if halt_line {
            self.current_action = PendingAction::None;
            return CycleOutput {
                bus_op: BusOp::Internal(0xFFFF),
                bs: true,
                ba: true,
                avma: false,
                lic: false,
                busy: false,
            };
        }

        if let Some(int) = self.pending_interrupt(irq_line, firq_line) {
            self.enqueue_interrupt(int, true);
            return self.emit_next_from_queue();
        }

        // Fetch next instruction opcode
        let pc = self.regs.pc;
        self.queue
            .push(MicroStep::read(pc, PendingAction::FetchPage1));
        self.emit_next_from_queue()
    }

    fn pending_interrupt(&mut self, irq_line: bool, firq_line: bool) -> Option<IntKind> {
        if self.nmi_latched {
            self.nmi_latched = false;
            Some(IntKind::Nmi)
        } else if firq_line && !self.regs.flag(CC_F) {
            Some(IntKind::Firq)
        } else if irq_line && !self.regs.flag(CC_I) {
            Some(IntKind::Irq)
        } else {
            None
        }
    }

    fn enqueue_push_s(&mut self, mask: u8) {
        // Push order: PC(lo, hi), U(lo, hi), Y(lo, hi), X(lo, hi), DP, B, A, CC
        let mut s = self.regs.s;
        let mut push_byte = |val: u8, queue: &mut MicroQueue| {
            s = s.wrapping_sub(1);
            queue.push(MicroStep::write(s, val, PendingAction::PushSByte));
        };
        if (mask & 0x80) != 0 {
            push_byte(self.regs.pc as u8, &mut self.queue);
            push_byte((self.regs.pc >> 8) as u8, &mut self.queue);
        }
        if (mask & 0x40) != 0 {
            push_byte(self.regs.u as u8, &mut self.queue);
            push_byte((self.regs.u >> 8) as u8, &mut self.queue);
        }
        if (mask & 0x20) != 0 {
            push_byte(self.regs.y as u8, &mut self.queue);
            push_byte((self.regs.y >> 8) as u8, &mut self.queue);
        }
        if (mask & 0x10) != 0 {
            push_byte(self.regs.x as u8, &mut self.queue);
            push_byte((self.regs.x >> 8) as u8, &mut self.queue);
        }
        if (mask & 0x08) != 0 {
            push_byte(self.regs.dp, &mut self.queue);
        }
        if (mask & 0x04) != 0 {
            push_byte(self.regs.b, &mut self.queue);
        }
        if (mask & 0x02) != 0 {
            push_byte(self.regs.a, &mut self.queue);
        }
        if (mask & 0x01) != 0 {
            push_byte(self.regs.cc, &mut self.queue);
        }
        self.regs.s = s;
        self.nmi_armed = true;
    }

    fn enqueue_push_u(&mut self, mask: u8) {
        let mut u = self.regs.u;
        let mut push_byte = |val: u8, queue: &mut MicroQueue| {
            u = u.wrapping_sub(1);
            queue.push(MicroStep::write(u, val, PendingAction::PushUByte));
        };
        if (mask & 0x80) != 0 {
            push_byte(self.regs.pc as u8, &mut self.queue);
            push_byte((self.regs.pc >> 8) as u8, &mut self.queue);
        }
        if (mask & 0x40) != 0 {
            push_byte(self.regs.s as u8, &mut self.queue);
            push_byte((self.regs.s >> 8) as u8, &mut self.queue);
        }
        if (mask & 0x20) != 0 {
            push_byte(self.regs.y as u8, &mut self.queue);
            push_byte((self.regs.y >> 8) as u8, &mut self.queue);
        }
        if (mask & 0x10) != 0 {
            push_byte(self.regs.x as u8, &mut self.queue);
            push_byte((self.regs.x >> 8) as u8, &mut self.queue);
        }
        if (mask & 0x08) != 0 {
            push_byte(self.regs.dp, &mut self.queue);
        }
        if (mask & 0x04) != 0 {
            push_byte(self.regs.b, &mut self.queue);
        }
        if (mask & 0x02) != 0 {
            push_byte(self.regs.a, &mut self.queue);
        }
        if (mask & 0x01) != 0 {
            push_byte(self.regs.cc, &mut self.queue);
        }
        self.regs.u = u;
    }

    fn enqueue_interrupt(&mut self, kind: IntKind, push_regs: bool) {
        let vec_addr: u16 = match kind {
            IntKind::Nmi => 0xFFFC,
            IntKind::Swi => 0xFFFA,
            IntKind::Irq => 0xFFF8,
            IntKind::Firq => 0xFFF6,
            IntKind::Swi2 => 0xFFF4,
            IntKind::Swi3 => 0xFFF2,
        };

        if push_regs {
            match kind {
                IntKind::Firq => {
                    self.regs.set_flag(CC_E, false);
                    self.queue.push_internal(3);
                    self.enqueue_push_s(0x81); // PC + CC
                }
                _ => {
                    self.regs.set_flag(CC_E, true);
                    self.queue.push_internal(2);
                    self.enqueue_push_s(0xFF); // Entire state
                }
            }
        }

        match kind {
            IntKind::Nmi | IntKind::Swi => {
                self.regs.set_flag(CC_I, true);
                self.regs.set_flag(CC_F, true);
            }
            IntKind::Firq => {
                self.regs.set_flag(CC_I, true);
                self.regs.set_flag(CC_F, true);
            }
            IntKind::Irq => {
                self.regs.set_flag(CC_I, true);
            }
            IntKind::Swi2 | IntKind::Swi3 => {}
        }

        self.queue.push_internal(1);
        let mut s_hi = MicroStep::read(vec_addr, PendingAction::IntVectorHi(kind));
        s_hi.bs = true;
        self.queue.push(s_hi);
        let mut s_lo = MicroStep::read(vec_addr + 1, PendingAction::IntVectorLo(kind));
        s_lo.bs = true;
        self.queue.push(s_lo);
        self.queue.push_internal(1);
    }

    fn complete_step(&mut self, data_in: u8) {
        match self.current_action {
            PendingAction::None | PendingAction::InternalOnly => {}
            PendingAction::ResetHi => {
                self.tmp_hi = data_in;
            }
            PendingAction::ResetLo => {
                self.regs.pc = ((self.tmp_hi as u16) << 8) | (data_in as u16);
            }
            PendingAction::FetchPage1 => {
                self.regs.pc = self.regs.pc.wrapping_add(1);
                if data_in == 0x10 {
                    self.queue
                        .push(MicroStep::read(self.regs.pc, PendingAction::FetchPage2));
                } else if data_in == 0x11 {
                    self.queue
                        .push(MicroStep::read(self.regs.pc, PendingAction::FetchPage3));
                } else {
                    let dec = decode_page1(data_in);
                    self.schedule_instruction(dec.op, dec.mode);
                }
            }
            PendingAction::FetchPage2 => {
                self.regs.pc = self.regs.pc.wrapping_add(1);
                let dec = decode_page2(data_in);
                self.schedule_instruction(dec.op, dec.mode);
            }
            PendingAction::FetchPage3 => {
                self.regs.pc = self.regs.pc.wrapping_add(1);
                let dec = decode_page3(data_in);
                self.schedule_instruction(dec.op, dec.mode);
            }
            PendingAction::ReadImm8(op) => {
                self.regs.pc = self.regs.pc.wrapping_add(1);
                self.exec_imm8(op, data_in);
            }
            PendingAction::ReadImm16Hi => {
                self.regs.pc = self.regs.pc.wrapping_add(1);
                self.tmp_hi = data_in;
            }
            PendingAction::ReadImm16Lo(op) => {
                self.regs.pc = self.regs.pc.wrapping_add(1);
                let val = ((self.tmp_hi as u16) << 8) | (data_in as u16);
                self.exec_16bit_read(op, val);
            }
            PendingAction::ReadRel8(op) => {
                self.regs.pc = self.regs.pc.wrapping_add(1);
                let offset = (data_in as i8) as i16 as u16;
                let target = self.regs.pc.wrapping_add(offset);
                match op {
                    Op::Bcc(cond) => {
                        if self.regs.branch_cond(cond) {
                            self.regs.pc = target;
                        }
                        self.queue.push_internal(1);
                    }
                    Op::Bsr => {
                        self.queue.push_internal(3);
                        let ret = self.regs.pc;
                        self.regs.s = self.regs.s.wrapping_sub(1);
                        self.queue.push(MicroStep::write(
                            self.regs.s,
                            ret as u8,
                            PendingAction::PushSByte,
                        ));
                        self.regs.s = self.regs.s.wrapping_sub(1);
                        self.queue.push(MicroStep::write(
                            self.regs.s,
                            (ret >> 8) as u8,
                            PendingAction::PushSByte,
                        ));
                        self.nmi_armed = true;
                        self.regs.pc = target;
                    }
                    _ => {}
                }
            }
            PendingAction::ReadRel16Hi => {
                self.regs.pc = self.regs.pc.wrapping_add(1);
                self.tmp_hi = data_in;
            }
            PendingAction::ReadRel16Lo(op) => {
                self.regs.pc = self.regs.pc.wrapping_add(1);
                let offset = ((self.tmp_hi as u16) << 8) | (data_in as u16);
                let target = self.regs.pc.wrapping_add(offset);
                match op {
                    Op::LBcc(cond) => {
                        if cond == 0 {
                            // LBRA: always 5 cycles total
                            self.regs.pc = target;
                            self.queue.push_internal(2);
                        } else if self.regs.branch_cond(cond) {
                            // Taken conditional LBcc: 6 cycles total
                            self.regs.pc = target;
                            self.queue.push_internal(2);
                        } else {
                            // Not taken LBcc: 5 cycles total
                            self.queue.push_internal(1);
                        }
                    }
                    Op::LBsr => {
                        self.queue.push_internal(4);
                        let ret = self.regs.pc;
                        self.regs.s = self.regs.s.wrapping_sub(1);
                        self.queue.push(MicroStep::write(
                            self.regs.s,
                            ret as u8,
                            PendingAction::PushSByte,
                        ));
                        self.regs.s = self.regs.s.wrapping_sub(1);
                        self.queue.push(MicroStep::write(
                            self.regs.s,
                            (ret >> 8) as u8,
                            PendingAction::PushSByte,
                        ));
                        self.nmi_armed = true;
                        self.regs.pc = target;
                    }
                    _ => {}
                }
            }
            PendingAction::ReadDirOffset(op) => {
                self.regs.pc = self.regs.pc.wrapping_add(1);
                self.ea = ((self.regs.dp as u16) << 8) | (data_in as u16);
                self.queue
                    .push(MicroStep::internal(self.ea, PendingAction::InternalOnly));
                self.schedule_ea_access(op);
            }
            PendingAction::ReadExtHi => {
                self.regs.pc = self.regs.pc.wrapping_add(1);
                self.tmp_hi = data_in;
            }
            PendingAction::ReadExtLo(op) => {
                self.regs.pc = self.regs.pc.wrapping_add(1);
                self.ea = ((self.tmp_hi as u16) << 8) | (data_in as u16);
                self.queue
                    .push(MicroStep::internal(self.ea, PendingAction::InternalOnly));
                self.schedule_ea_access(op);
            }
            PendingAction::ReadIdxPostbyte(op) => {
                self.regs.pc = self.regs.pc.wrapping_add(1);
                self.decode_indexed_postbyte(data_in, op);
            }
            PendingAction::ReadIdxOffset8(reg_code, indirect, op) => {
                self.regs.pc = self.regs.pc.wrapping_add(1);
                let offset = (data_in as i8) as i16 as u16;
                let base = if reg_code == 0xFF {
                    self.regs.pc
                } else {
                    self.get_idx_reg(reg_code)
                };
                self.ea = base.wrapping_add(offset);
                self.finish_indexed_ea(indirect, op);
            }
            PendingAction::ReadIdxOffset16Hi => {
                self.regs.pc = self.regs.pc.wrapping_add(1);
                self.tmp_hi = data_in;
            }
            PendingAction::ReadIdxOffset16Lo(reg_code, indirect, op) => {
                self.regs.pc = self.regs.pc.wrapping_add(1);
                let offset = ((self.tmp_hi as u16) << 8) | (data_in as u16);
                if reg_code == 0xFF {
                    // n16,PCR
                    self.ea = self.regs.pc.wrapping_add(offset);
                    self.queue.push_internal(3);
                } else if reg_code == 0xFE {
                    // [n16] extended indirect
                    self.ea = offset;
                } else {
                    self.ea = self.get_idx_reg(reg_code).wrapping_add(offset);
                    self.queue.push_internal(2);
                }
                self.finish_indexed_ea(indirect, op);
            }
            PendingAction::ReadIdxPtrHi => {
                self.tmp_hi = data_in;
            }
            PendingAction::ReadIdxPtrLo(op) => {
                self.ea = ((self.tmp_hi as u16) << 8) | (data_in as u16);
                self.queue.push_internal(1);
                self.schedule_ea_access(op);
            }
            PendingAction::ReadMem8(op) => {
                self.exec_8bit_read(op, data_in);
            }
            PendingAction::ReadMem16Hi => {
                self.tmp_hi = data_in;
            }
            PendingAction::ReadMem16Lo(op) => {
                let val = ((self.tmp_hi as u16) << 8) | (data_in as u16);
                self.exec_16bit_read(op, val);
            }
            PendingAction::ReadRmw8 => {
                self.rmw_val = data_in;
            }
            PendingAction::ExecRmw(op) => {
                let res = match op {
                    Op::NegM => self.regs.neg8(self.rmw_val),
                    Op::ComM => self.regs.com8(self.rmw_val),
                    Op::LsrM => self.regs.lsr8(self.rmw_val),
                    Op::RorM => self.regs.ror8(self.rmw_val),
                    Op::AsrM => self.regs.asr8(self.rmw_val),
                    Op::AslM => self.regs.asl8(self.rmw_val),
                    Op::RolM => self.regs.rol8(self.rmw_val),
                    Op::DecM => self.regs.dec8(self.rmw_val),
                    Op::IncM => self.regs.inc8(self.rmw_val),
                    Op::ClrM => self.regs.clr8(),
                    _ => self.rmw_val,
                };
                self.queue
                    .push(MicroStep::write(self.ea, res, PendingAction::WriteMem8));
            }
            PendingAction::ExecLea(op) => match op {
                Op::LeaX => {
                    self.regs.x = self.ea;
                    self.regs.set_flag(CC_Z, self.ea == 0);
                }
                Op::LeaY => {
                    self.regs.y = self.ea;
                    self.regs.set_flag(CC_Z, self.ea == 0);
                }
                Op::LeaS => {
                    self.regs.s = self.ea;
                    self.nmi_armed = true;
                }
                Op::LeaU => {
                    self.regs.u = self.ea;
                }
                _ => {}
            },
            PendingAction::ExecJsr => {
                let ret = self.regs.pc;
                self.regs.s = self.regs.s.wrapping_sub(1);
                self.queue.push(MicroStep::write(
                    self.regs.s,
                    ret as u8,
                    PendingAction::PushSByte,
                ));
                self.regs.s = self.regs.s.wrapping_sub(1);
                self.queue.push(MicroStep::write(
                    self.regs.s,
                    (ret >> 8) as u8,
                    PendingAction::PushSByte,
                ));
                self.nmi_armed = true;
                self.regs.pc = self.ea;
            }
            PendingAction::WriteMem8
            | PendingAction::WriteMem16Hi
            | PendingAction::WriteMem16Lo
            | PendingAction::PushSByte
            | PendingAction::PushUByte => {}
            PendingAction::PullSByte(slot) => {
                self.store_pulled_byte(slot, data_in, false);
            }
            PendingAction::PullUByte(slot) => {
                self.store_pulled_byte(slot, data_in, true);
            }
            PendingAction::RtiPullCc => {
                self.regs.cc = data_in;
                if (data_in & CC_E) != 0 {
                    let slots: [u8; 11] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11];
                    for &slot in &slots {
                        let addr = self.regs.s;
                        self.regs.s = self.regs.s.wrapping_add(1);
                        self.queue.push(MicroStep::read(
                            addr,
                            PendingAction::RtiPullSByte(slot),
                        ));
                    }
                } else {
                    for &slot in &[10u8, 11u8] {
                        let addr = self.regs.s;
                        self.regs.s = self.regs.s.wrapping_add(1);
                        self.queue.push(MicroStep::read(
                            addr,
                            PendingAction::RtiPullSByte(slot),
                        ));
                    }
                }
                self.nmi_armed = true;
            }
            PendingAction::RtiPullSByte(slot) => {
                self.store_pulled_byte(slot, data_in, false);
            }
            PendingAction::IntVectorHi(_) => {
                self.tmp_hi = data_in;
            }
            PendingAction::IntVectorLo(_) => {
                self.regs.pc = ((self.tmp_hi as u16) << 8) | (data_in as u16);
            }
            PendingAction::ExecInherent(op) => {
                self.exec_inherent(op);
            }
            PendingAction::ExecCwai(imm) => {
                self.regs.cc &= imm;
                self.regs.set_flag(CC_E, true);
                self.enqueue_push_s(0xFF);
                self.wait_mode = WaitMode::Cwai;
            }
            PendingAction::ExecSync => {
                self.wait_mode = WaitMode::Sync;
            }
        }
    }

    fn store_pulled_byte(&mut self, slot: u8, val: u8, is_u: bool) {
        match slot {
            0 => self.regs.cc = val,
            1 => self.regs.a = val,
            2 => self.regs.b = val,
            3 => self.regs.dp = val,
            4 => self.regs.x = (self.regs.x & 0x00FF) | ((val as u16) << 8),
            5 => self.regs.x = (self.regs.x & 0xFF00) | (val as u16),
            6 => self.regs.y = (self.regs.y & 0x00FF) | ((val as u16) << 8),
            7 => self.regs.y = (self.regs.y & 0xFF00) | (val as u16),
            8 => {
                if is_u {
                    self.regs.s = (self.regs.s & 0x00FF) | ((val as u16) << 8);
                    self.nmi_armed = true;
                } else {
                    self.regs.u = (self.regs.u & 0x00FF) | ((val as u16) << 8);
                }
            }
            9 => {
                if is_u {
                    self.regs.s = (self.regs.s & 0xFF00) | (val as u16);
                    self.nmi_armed = true;
                } else {
                    self.regs.u = (self.regs.u & 0xFF00) | (val as u16);
                }
            }
            10 => self.regs.pc = (self.regs.pc & 0x00FF) | ((val as u16) << 8),
            11 => self.regs.pc = (self.regs.pc & 0xFF00) | (val as u16),
            _ => {}
        }
    }

    fn schedule_instruction(&mut self, op: Op, mode: AddrMode) {
        match mode {
            AddrMode::Inherent => match op {
                Op::Nop => self.queue.push_internal(1),
                Op::Sync => {
                    self.queue
                        .push(MicroStep::internal(0xFFFF, PendingAction::ExecSync));
                }
                Op::Rts => {
                    self.queue.push_internal(2);
                    let s0 = self.regs.s;
                    self.regs.s = self.regs.s.wrapping_add(1);
                    self.queue
                        .push(MicroStep::read(s0, PendingAction::PullSByte(10)));
                    let s1 = self.regs.s;
                    self.regs.s = self.regs.s.wrapping_add(1);
                    self.queue
                        .push(MicroStep::read(s1, PendingAction::PullSByte(11)));
                }
                Op::Rti => {
                    self.queue.push_internal(2);
                    let s0 = self.regs.s;
                    self.regs.s = self.regs.s.wrapping_add(1);
                    self.queue
                        .push(MicroStep::read(s0, PendingAction::RtiPullCc));
                }
                Op::Abx => {
                    self.queue.push_internal(1);
                    self.queue
                        .push(MicroStep::internal(0xFFFF, PendingAction::ExecInherent(op)));
                }
                Op::Mul => {
                    self.queue.push_internal(9);
                    self.queue
                        .push(MicroStep::internal(0xFFFF, PendingAction::ExecInherent(op)));
                }
                Op::Swi => {
                    self.enqueue_interrupt(IntKind::Swi, true);
                }
                Op::Swi2 => {
                    self.enqueue_interrupt(IntKind::Swi2, true);
                }
                Op::Swi3 => {
                    self.enqueue_interrupt(IntKind::Swi3, true);
                }
                Op::Illegal => {
                    self.queue.push_internal(1);
                }
                _ => {
                    self.queue
                        .push(MicroStep::internal(0xFFFF, PendingAction::ExecInherent(op)));
                }
            },
            AddrMode::Immediate8 => {
                self.queue
                    .push(MicroStep::read(self.regs.pc, PendingAction::ReadImm8(op)));
            }
            AddrMode::Immediate16 => {
                self.queue
                    .push(MicroStep::read(self.regs.pc, PendingAction::ReadImm16Hi));
                self.queue.push(MicroStep::read(
                    self.regs.pc.wrapping_add(1),
                    PendingAction::ReadImm16Lo(op),
                ));
            }
            AddrMode::Relative8 => {
                self.queue
                    .push(MicroStep::read(self.regs.pc, PendingAction::ReadRel8(op)));
            }
            AddrMode::Relative16 => {
                self.queue
                    .push(MicroStep::read(self.regs.pc, PendingAction::ReadRel16Hi));
                self.queue.push(MicroStep::read(
                    self.regs.pc.wrapping_add(1),
                    PendingAction::ReadRel16Lo(op),
                ));
            }
            AddrMode::Direct => {
                self.queue.push(MicroStep::read(
                    self.regs.pc,
                    PendingAction::ReadDirOffset(op),
                ));
            }
            AddrMode::Extended => {
                self.queue
                    .push(MicroStep::read(self.regs.pc, PendingAction::ReadExtHi));
                self.queue.push(MicroStep::read(
                    self.regs.pc.wrapping_add(1),
                    PendingAction::ReadExtLo(op),
                ));
            }
            AddrMode::Indexed => {
                self.queue.push(MicroStep::read(
                    self.regs.pc,
                    PendingAction::ReadIdxPostbyte(op),
                ));
            }
        }
    }

    fn get_idx_reg(&self, code: u8) -> u16 {
        match code & 0x03 {
            0 => self.regs.x,
            1 => self.regs.y,
            2 => self.regs.u,
            _ => self.regs.s,
        }
    }

    fn set_idx_reg(&mut self, code: u8, val: u16) {
        match code & 0x03 {
            0 => self.regs.x = val,
            1 => self.regs.y = val,
            2 => self.regs.u = val,
            _ => {
                self.regs.s = val;
                self.nmi_armed = true;
            }
        }
    }

    fn decode_indexed_postbyte(&mut self, pb: u8, op: Op) {
        let reg = (pb >> 5) & 0x03;
        if (pb & 0x80) == 0 {
            let off5 = (((pb & 0x1F) as i8) << 3) >> 3;
            self.ea = self.get_idx_reg(reg).wrapping_add(off5 as i16 as u16);
            self.queue.push_internal(1);
            self.finish_indexed_ea(false, op);
            return;
        }

        let indirect = (pb & 0x10) != 0;
        let mode = pb & 0x0F;
        match mode {
            0x00 => {
                // ,R+
                let r = self.get_idx_reg(reg);
                self.ea = r;
                self.set_idx_reg(reg, r.wrapping_add(1));
                self.queue.push_internal(2);
                self.finish_indexed_ea(indirect, op);
            }
            0x01 => {
                // ,R++
                let r = self.get_idx_reg(reg);
                self.ea = r;
                self.set_idx_reg(reg, r.wrapping_add(2));
                self.queue.push_internal(3);
                self.finish_indexed_ea(indirect, op);
            }
            0x02 => {
                // ,-R
                let r = self.get_idx_reg(reg).wrapping_sub(1);
                self.set_idx_reg(reg, r);
                self.ea = r;
                self.queue.push_internal(2);
                self.finish_indexed_ea(indirect, op);
            }
            0x03 => {
                // ,--R
                let r = self.get_idx_reg(reg).wrapping_sub(2);
                self.set_idx_reg(reg, r);
                self.ea = r;
                self.queue.push_internal(3);
                self.finish_indexed_ea(indirect, op);
            }
            0x04 => {
                // ,R
                self.ea = self.get_idx_reg(reg);
                self.finish_indexed_ea(indirect, op);
            }
            0x05 => {
                // B,R
                let off = (self.regs.b as i8) as i16 as u16;
                self.ea = self.get_idx_reg(reg).wrapping_add(off);
                self.queue.push_internal(1);
                self.finish_indexed_ea(indirect, op);
            }
            0x06 => {
                // A,R
                let off = (self.regs.a as i8) as i16 as u16;
                self.ea = self.get_idx_reg(reg).wrapping_add(off);
                self.queue.push_internal(1);
                self.finish_indexed_ea(indirect, op);
            }
            0x08 => {
                // n8,R
                self.queue.push(MicroStep::read(
                    self.regs.pc,
                    PendingAction::ReadIdxOffset8(reg, indirect, op),
                ));
            }
            0x09 => {
                // n16,R
                self.queue
                    .push(MicroStep::read(self.regs.pc, PendingAction::ReadIdxOffset16Hi));
                self.queue.push(MicroStep::read(
                    self.regs.pc.wrapping_add(1),
                    PendingAction::ReadIdxOffset16Lo(reg, indirect, op),
                ));
            }
            0x0B => {
                // D,R
                let off = self.regs.d();
                self.ea = self.get_idx_reg(reg).wrapping_add(off);
                self.queue.push_internal(4);
                self.finish_indexed_ea(indirect, op);
            }
            0x0C => {
                // n8,PCR
                self.queue.push(MicroStep::read(
                    self.regs.pc,
                    PendingAction::ReadIdxOffset8(0xFF, indirect, op),
                ));
            }
            0x0D => {
                // n16,PCR
                self.queue
                    .push(MicroStep::read(self.regs.pc, PendingAction::ReadIdxOffset16Hi));
                self.queue.push(MicroStep::read(
                    self.regs.pc.wrapping_add(1),
                    PendingAction::ReadIdxOffset16Lo(0xFF, indirect, op),
                ));
            }
            0x0F => {
                // [n16]
                self.queue
                    .push(MicroStep::read(self.regs.pc, PendingAction::ReadIdxOffset16Hi));
                self.queue.push(MicroStep::read(
                    self.regs.pc.wrapping_add(1),
                    PendingAction::ReadIdxOffset16Lo(0xFE, true, op),
                ));
            }
            _ => {
                self.ea = self.get_idx_reg(reg);
                self.finish_indexed_ea(indirect, op);
            }
        }
    }

    fn finish_indexed_ea(&mut self, indirect: bool, op: Op) {
        if indirect {
            self.queue
                .push(MicroStep::internal(self.ea, PendingAction::InternalOnly));
            self.queue
                .push(MicroStep::read(self.ea, PendingAction::ReadIdxPtrHi));
            self.queue.push(MicroStep::read(
                self.ea.wrapping_add(1),
                PendingAction::ReadIdxPtrLo(op),
            ));
        } else {
            self.queue
                .push(MicroStep::internal(self.ea, PendingAction::InternalOnly));
            self.schedule_ea_access(op);
        }
    }

    fn schedule_ea_access(&mut self, op: Op) {
        match op {
            Op::LeaX | Op::LeaY | Op::LeaS | Op::LeaU => {
                self.queue
                    .push(MicroStep::internal(self.ea, PendingAction::ExecLea(op)));
            }
            Op::Jmp => {
                // Replace the base internal cycle if needed? Wait: for Direct/Ext/Idx,
                // schedule_ea_access is already preceded by 1 internal cycle!
                // On 6809: JMP dir=3 (1 op + 1 off + 1 int), JMP ext=4 (1 op + 2 addr + 1 int), JMP ind=3 (1 op + 1 pb + 1 int).
                // So we execute JMP directly here without adding another cycle!
                self.regs.pc = self.ea;
            }
            Op::Jsr => {
                self.queue.push_internal(1);
                self.queue
                    .push(MicroStep::internal(self.ea, PendingAction::ExecJsr));
            }
            Op::NegM
            | Op::ComM
            | Op::LsrM
            | Op::RorM
            | Op::AsrM
            | Op::AslM
            | Op::RolM
            | Op::DecM
            | Op::IncM
            | Op::ClrM => {
                let mut r = MicroStep::read(self.ea, PendingAction::ReadRmw8);
                r.busy = true;
                self.queue.push(r);
                let mut ex = MicroStep::internal(0xFFFF, PendingAction::ExecRmw(op));
                ex.busy = true;
                self.queue.push(ex);
            }
            Op::TstM => {
                self.queue
                    .push(MicroStep::read(self.ea, PendingAction::ReadMem8(Op::TstM)));
                self.queue.push_internal(2);
            }
            Op::StA => {
                self.queue.push(MicroStep::write(
                    self.ea,
                    self.regs.a,
                    PendingAction::WriteMem8,
                ));
            }
            Op::StB => {
                self.queue.push(MicroStep::write(
                    self.ea,
                    self.regs.b,
                    PendingAction::WriteMem8,
                ));
            }
            Op::StD => {
                let d = self.regs.d();
                self.regs.set_nz16(d);
                self.regs.set_flag(super::registers::CC_V, false);
                self.queue.push(MicroStep::write(
                    self.ea,
                    (d >> 8) as u8,
                    PendingAction::WriteMem16Hi,
                ));
                self.queue.push(MicroStep::write(
                    self.ea.wrapping_add(1),
                    d as u8,
                    PendingAction::WriteMem16Lo,
                ));
            }
            Op::StX => {
                let v = self.regs.x;
                self.regs.set_nz16(v);
                self.regs.set_flag(super::registers::CC_V, false);
                self.queue.push(MicroStep::write(
                    self.ea,
                    (v >> 8) as u8,
                    PendingAction::WriteMem16Hi,
                ));
                self.queue.push(MicroStep::write(
                    self.ea.wrapping_add(1),
                    v as u8,
                    PendingAction::WriteMem16Lo,
                ));
            }
            Op::StY => {
                let v = self.regs.y;
                self.regs.set_nz16(v);
                self.regs.set_flag(super::registers::CC_V, false);
                self.queue.push(MicroStep::write(
                    self.ea,
                    (v >> 8) as u8,
                    PendingAction::WriteMem16Hi,
                ));
                self.queue.push(MicroStep::write(
                    self.ea.wrapping_add(1),
                    v as u8,
                    PendingAction::WriteMem16Lo,
                ));
            }
            Op::StU => {
                let v = self.regs.u;
                self.regs.set_nz16(v);
                self.regs.set_flag(super::registers::CC_V, false);
                self.queue.push(MicroStep::write(
                    self.ea,
                    (v >> 8) as u8,
                    PendingAction::WriteMem16Hi,
                ));
                self.queue.push(MicroStep::write(
                    self.ea.wrapping_add(1),
                    v as u8,
                    PendingAction::WriteMem16Lo,
                ));
            }
            Op::StS => {
                let v = self.regs.s;
                self.regs.set_nz16(v);
                self.regs.set_flag(super::registers::CC_V, false);
                self.queue.push(MicroStep::write(
                    self.ea,
                    (v >> 8) as u8,
                    PendingAction::WriteMem16Hi,
                ));
                self.queue.push(MicroStep::write(
                    self.ea.wrapping_add(1),
                    v as u8,
                    PendingAction::WriteMem16Lo,
                ));
            }
            Op::SubD | Op::AddD | Op::CmpD | Op::CmpX | Op::CmpY | Op::CmpU | Op::CmpS => {
                self.queue
                    .push(MicroStep::read(self.ea, PendingAction::ReadMem16Hi));
                self.queue.push(MicroStep::read(
                    self.ea.wrapping_add(1),
                    PendingAction::ReadMem16Lo(op),
                ));
                self.queue.push_internal(1);
            }
            Op::LdD | Op::LdX | Op::LdY | Op::LdU | Op::LdS => {
                self.queue
                    .push(MicroStep::read(self.ea, PendingAction::ReadMem16Hi));
                self.queue.push(MicroStep::read(
                    self.ea.wrapping_add(1),
                    PendingAction::ReadMem16Lo(op),
                ));
            }
            _ => {
                self.queue
                    .push(MicroStep::read(self.ea, PendingAction::ReadMem8(op)));
            }
        }

        if matches!(op, Op::StA) {
            self.regs.logic8(self.regs.a);
        } else if matches!(op, Op::StB) {
            self.regs.logic8(self.regs.b);
        }
    }

    fn exec_inherent(&mut self, op: Op) {
        match op {
            Op::NegA => self.regs.a = self.regs.neg8(self.regs.a),
            Op::ComA => self.regs.a = self.regs.com8(self.regs.a),
            Op::LsrA => self.regs.a = self.regs.lsr8(self.regs.a),
            Op::RorA => self.regs.a = self.regs.ror8(self.regs.a),
            Op::AsrA => self.regs.a = self.regs.asr8(self.regs.a),
            Op::AslA => self.regs.a = self.regs.asl8(self.regs.a),
            Op::RolA => self.regs.a = self.regs.rol8(self.regs.a),
            Op::DecA => self.regs.a = self.regs.dec8(self.regs.a),
            Op::IncA => self.regs.a = self.regs.inc8(self.regs.a),
            Op::TstA => {
                self.regs.logic8(self.regs.a);
            }
            Op::ClrA => self.regs.a = self.regs.clr8(),

            Op::NegB => self.regs.b = self.regs.neg8(self.regs.b),
            Op::ComB => self.regs.b = self.regs.com8(self.regs.b),
            Op::LsrB => self.regs.b = self.regs.lsr8(self.regs.b),
            Op::RorB => self.regs.b = self.regs.ror8(self.regs.b),
            Op::AsrB => self.regs.b = self.regs.asr8(self.regs.b),
            Op::AslB => self.regs.b = self.regs.asl8(self.regs.b),
            Op::RolB => self.regs.b = self.regs.rol8(self.regs.b),
            Op::DecB => self.regs.b = self.regs.dec8(self.regs.b),
            Op::IncB => self.regs.b = self.regs.inc8(self.regs.b),
            Op::TstB => {
                self.regs.logic8(self.regs.b);
            }
            Op::ClrB => self.regs.b = self.regs.clr8(),

            Op::Daa => self.regs.daa(),
            Op::Sex => self.regs.sex(),
            Op::Abx => self.regs.abx(),
            Op::Mul => self.regs.mul(),
            _ => {}
        }
    }

    fn exec_imm8(&mut self, op: Op, imm: u8) {
        match op {
            Op::Orcc => {
                self.regs.cc |= imm;
                self.queue.push_internal(1);
            }
            Op::Andcc => {
                self.regs.cc &= imm;
                self.queue.push_internal(1);
            }
            Op::Tfr => {
                self.regs.tfr(imm, &mut self.nmi_armed);
                self.queue.push_internal(4);
            }
            Op::Exg => {
                self.regs.exg(imm, &mut self.nmi_armed);
                self.queue.push_internal(6);
            }
            Op::Cwai => {
                self.queue.push_internal(3);
                self.queue
                    .push(MicroStep::internal(0xFFFF, PendingAction::ExecCwai(imm)));
            }
            Op::PshS => {
                self.queue.push_internal(3);
                self.enqueue_push_s(imm);
            }
            Op::PshU => {
                self.queue.push_internal(3);
                self.enqueue_push_u(imm);
            }
            Op::PulS => {
                self.enqueue_pull(imm, false);
            }
            Op::PulU => {
                self.enqueue_pull(imm, true);
            }
            _ => self.exec_8bit_read(op, imm),
        }
    }

    fn enqueue_pull(&mut self, mask: u8, is_u: bool) {
        let mut count = 0usize;
        let bits: [(u8, u8); 12] = [
            (0x01, 0),
            (0x02, 1),
            (0x04, 2),
            (0x08, 3),
            (0x10, 4),
            (0x10, 5),
            (0x20, 6),
            (0x20, 7),
            (0x40, 8),
            (0x40, 9),
            (0x80, 10),
            (0x80, 11),
        ];
        for &(bit, _) in &bits {
            if (mask & bit) != 0 {
                count += 1;
            }
        }
        if count == 0 {
            self.queue.push_internal(3);
            return;
        }

        self.queue.push_internal(2);
        for &(bit, slot) in &bits {
            if (mask & bit) != 0 {
                let addr = if is_u {
                    let a = self.regs.u;
                    self.regs.u = self.regs.u.wrapping_add(1);
                    a
                } else {
                    let a = self.regs.s;
                    self.regs.s = self.regs.s.wrapping_add(1);
                    a
                };
                let act = if is_u {
                    PendingAction::PullUByte(slot)
                } else {
                    PendingAction::PullSByte(slot)
                };
                self.queue.push(MicroStep::read(addr, act));
            }
        }
        self.queue.push_internal(1);
    }

    fn exec_8bit_read(&mut self, op: Op, val: u8) {
        match op {
            Op::SubA => self.regs.a = self.regs.sub8(self.regs.a, val),
            Op::CmpA => {
                self.regs.sub8(self.regs.a, val);
            }
            Op::SbcA => self.regs.a = self.regs.sbc8(self.regs.a, val),
            Op::AndA => self.regs.a = self.regs.logic8(self.regs.a & val),
            Op::BitA => {
                self.regs.logic8(self.regs.a & val);
            }
            Op::LdA => self.regs.a = self.regs.logic8(val),
            Op::EorA => self.regs.a = self.regs.logic8(self.regs.a ^ val),
            Op::AdcA => self.regs.a = self.regs.adc8(self.regs.a, val),
            Op::OrA => self.regs.a = self.regs.logic8(self.regs.a | val),
            Op::AddA => self.regs.a = self.regs.add8(self.regs.a, val),

            Op::SubB => self.regs.b = self.regs.sub8(self.regs.b, val),
            Op::CmpB => {
                self.regs.sub8(self.regs.b, val);
            }
            Op::SbcB => self.regs.b = self.regs.sbc8(self.regs.b, val),
            Op::AndB => self.regs.b = self.regs.logic8(self.regs.b & val),
            Op::BitB => {
                self.regs.logic8(self.regs.b & val);
            }
            Op::LdB => self.regs.b = self.regs.logic8(val),
            Op::EorB => self.regs.b = self.regs.logic8(self.regs.b ^ val),
            Op::AdcB => self.regs.b = self.regs.adc8(self.regs.b, val),
            Op::OrB => self.regs.b = self.regs.logic8(self.regs.b | val),
            Op::AddB => self.regs.b = self.regs.add8(self.regs.b, val),

            Op::TstM => {
                self.regs.logic8(val);
            }
            _ => {}
        }
    }

    fn exec_16bit_read(&mut self, op: Op, val: u16) {
        let is_imm_alu = self.queue.is_empty()
            && matches!(
                self.current_action,
                PendingAction::ReadImm16Lo(
                    Op::SubD | Op::AddD | Op::CmpD | Op::CmpX | Op::CmpY | Op::CmpU | Op::CmpS
                )
            );
        if is_imm_alu {
            self.queue.push_internal(1);
        }

        match op {
            Op::SubD => {
                let r = self.regs.sub16(self.regs.d(), val);
                self.regs.set_d(r);
            }
            Op::AddD => {
                let r = self.regs.add16(self.regs.d(), val);
                self.regs.set_d(r);
            }
            Op::CmpD => {
                self.regs.sub16(self.regs.d(), val);
            }
            Op::LdD => {
                self.regs.set_d(val);
                self.regs.set_nz16(val);
                self.regs.set_flag(super::registers::CC_V, false);
            }
            Op::CmpX => {
                self.regs.sub16(self.regs.x, val);
            }
            Op::LdX => {
                self.regs.x = val;
                self.regs.set_nz16(val);
                self.regs.set_flag(super::registers::CC_V, false);
            }
            Op::CmpY => {
                self.regs.sub16(self.regs.y, val);
            }
            Op::LdY => {
                self.regs.y = val;
                self.regs.set_nz16(val);
                self.regs.set_flag(super::registers::CC_V, false);
            }
            Op::CmpU => {
                self.regs.sub16(self.regs.u, val);
            }
            Op::LdU => {
                self.regs.u = val;
                self.regs.set_nz16(val);
                self.regs.set_flag(super::registers::CC_V, false);
            }
            Op::CmpS => {
                self.regs.sub16(self.regs.s, val);
            }
            Op::LdS => {
                self.regs.s = val;
                self.regs.set_nz16(val);
                self.regs.set_flag(super::registers::CC_V, false);
                self.nmi_armed = true;
            }
            _ => {}
        }
    }
}
