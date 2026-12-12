pub const CC_C: u8 = 0x01;
pub const CC_V: u8 = 0x02;
pub const CC_Z: u8 = 0x04;
pub const CC_N: u8 = 0x08;
pub const CC_I: u8 = 0x10;
pub const CC_H: u8 = 0x20;
pub const CC_F: u8 = 0x40;
pub const CC_E: u8 = 0x80;

#[derive(Debug, Clone, Default)]
pub struct Regs {
    pub a: u8,
    pub b: u8,
    pub x: u16,
    pub y: u16,
    pub u: u16,
    pub s: u16,
    pub pc: u16,
    pub dp: u8,
    pub cc: u8,
}

impl Regs {
    #[inline]
    pub fn d(&self) -> u16 {
        ((self.a as u16) << 8) | (self.b as u16)
    }

    #[inline]
    pub fn set_d(&mut self, v: u16) {
        self.a = (v >> 8) as u8;
        self.b = v as u8;
    }

    #[inline]
    pub fn set_flag(&mut self, flag: u8, on: bool) {
        if on {
            self.cc |= flag;
        } else {
            self.cc &= !flag;
        }
    }

    #[inline]
    pub fn flag(&self, flag: u8) -> bool {
        (self.cc & flag) != 0
    }

    #[inline]
    pub fn set_nz8(&mut self, v: u8) {
        self.set_flag(CC_N, (v & 0x80) != 0);
        self.set_flag(CC_Z, v == 0);
    }

    #[inline]
    pub fn set_nz16(&mut self, v: u16) {
        self.set_flag(CC_N, (v & 0x8000) != 0);
        self.set_flag(CC_Z, v == 0);
    }

    pub fn add8(&mut self, a: u8, b: u8) -> u8 {
        let r16 = (a as u16) + (b as u16);
        let r = r16 as u8;
        self.set_flag(CC_H, ((a ^ b ^ r) & 0x10) != 0);
        self.set_nz8(r);
        self.set_flag(CC_V, ((a ^ r) & (b ^ r) & 0x80) != 0);
        self.set_flag(CC_C, r16 > 0xFF);
        r
    }

    pub fn adc8(&mut self, a: u8, b: u8) -> u8 {
        let c = if self.flag(CC_C) { 1u16 } else { 0 };
        let r16 = (a as u16) + (b as u16) + c;
        let r = r16 as u8;
        self.set_flag(CC_H, ((a ^ b ^ r) & 0x10) != 0);
        self.set_nz8(r);
        self.set_flag(CC_V, ((a ^ r) & (b ^ r) & 0x80) != 0);
        self.set_flag(CC_C, r16 > 0xFF);
        r
    }

    pub fn sub8(&mut self, a: u8, b: u8) -> u8 {
        let r16 = (a as u16).wrapping_sub(b as u16);
        let r = r16 as u8;
        self.set_nz8(r);
        self.set_flag(CC_V, ((a ^ b) & (a ^ r) & 0x80) != 0);
        self.set_flag(CC_C, (r16 & 0x100) != 0);
        r
    }

    pub fn sbc8(&mut self, a: u8, b: u8) -> u8 {
        let c = if self.flag(CC_C) { 1u16 } else { 0 };
        let r16 = (a as u16).wrapping_sub(b as u16).wrapping_sub(c);
        let r = r16 as u8;
        self.set_nz8(r);
        self.set_flag(CC_V, ((a ^ b) & (a ^ r) & 0x80) != 0);
        self.set_flag(CC_C, (r16 & 0x100) != 0);
        r
    }

    pub fn add16(&mut self, a: u16, b: u16) -> u16 {
        let r32 = (a as u32) + (b as u32);
        let r = r32 as u16;
        self.set_nz16(r);
        self.set_flag(CC_V, ((a ^ r) & (b ^ r) & 0x8000) != 0);
        self.set_flag(CC_C, r32 > 0xFFFF);
        r
    }

    pub fn sub16(&mut self, a: u16, b: u16) -> u16 {
        let r32 = (a as u32).wrapping_sub(b as u32);
        let r = r32 as u16;
        self.set_nz16(r);
        self.set_flag(CC_V, ((a ^ b) & (a ^ r) & 0x8000) != 0);
        self.set_flag(CC_C, (r32 & 0x10000) != 0);
        r
    }

    pub fn neg8(&mut self, a: u8) -> u8 {
        let r = 0u8.wrapping_sub(a);
        self.set_nz8(r);
        self.set_flag(CC_V, a == 0x80);
        self.set_flag(CC_C, a != 0);
        r
    }

    pub fn com8(&mut self, a: u8) -> u8 {
        let r = !a;
        self.set_nz8(r);
        self.set_flag(CC_V, false);
        self.set_flag(CC_C, true);
        r
    }

    pub fn inc8(&mut self, a: u8) -> u8 {
        let r = a.wrapping_add(1);
        self.set_nz8(r);
        self.set_flag(CC_V, a == 0x7F);
        r
    }

    pub fn dec8(&mut self, a: u8) -> u8 {
        let r = a.wrapping_sub(1);
        self.set_nz8(r);
        self.set_flag(CC_V, a == 0x80);
        r
    }

    pub fn logic8(&mut self, v: u8) -> u8 {
        self.set_nz8(v);
        self.set_flag(CC_V, false);
        v
    }

    pub fn clr8(&mut self) -> u8 {
        self.set_flag(CC_N, false);
        self.set_flag(CC_Z, true);
        self.set_flag(CC_V, false);
        self.set_flag(CC_C, false);
        0
    }

    pub fn asl8(&mut self, a: u8) -> u8 {
        let r = a << 1;
        self.set_nz8(r);
        self.set_flag(CC_V, ((a ^ r) & 0x80) != 0);
        self.set_flag(CC_C, (a & 0x80) != 0);
        r
    }

    pub fn asr8(&mut self, a: u8) -> u8 {
        let r = ((a as i8) >> 1) as u8;
        self.set_nz8(r);
        self.set_flag(CC_C, (a & 0x01) != 0);
        r
    }

    pub fn lsr8(&mut self, a: u8) -> u8 {
        let r = a >> 1;
        self.set_flag(CC_N, false);
        self.set_flag(CC_Z, r == 0);
        self.set_flag(CC_C, (a & 0x01) != 0);
        r
    }

    pub fn rol8(&mut self, a: u8) -> u8 {
        let c_in = if self.flag(CC_C) { 1 } else { 0 };
        let r = (a << 1) | c_in;
        self.set_nz8(r);
        self.set_flag(CC_V, ((a ^ r) & 0x80) != 0);
        self.set_flag(CC_C, (a & 0x80) != 0);
        r
    }

    pub fn ror8(&mut self, a: u8) -> u8 {
        let c_in = if self.flag(CC_C) { 0x80 } else { 0 };
        let r = (a >> 1) | c_in;
        self.set_nz8(r);
        self.set_flag(CC_C, (a & 0x01) != 0);
        r
    }

    pub fn daa(&mut self) {
        let a = self.a;
        let lo = a & 0x0F;
        let hi = a >> 4;
        let mut corr = 0u8;
        if lo > 9 || self.flag(CC_H) {
            corr |= 0x06;
        }
        let carry_out = if self.flag(CC_C) || hi > 9 || (hi > 8 && lo > 9) {
            corr |= 0x60;
            true
        } else {
            false
        };
        let r = a.wrapping_add(corr);
        self.a = r;
        self.set_nz8(r);
        self.set_flag(CC_C, carry_out);
    }

    pub fn mul(&mut self) {
        let r = (self.a as u16) * (self.b as u16);
        self.set_d(r);
        self.set_flag(CC_Z, r == 0);
        self.set_flag(CC_C, (self.b & 0x80) != 0);
    }

    pub fn sex(&mut self) {
        self.a = if (self.b & 0x80) != 0 { 0xFF } else { 0x00 };
        self.set_nz16(self.d());
    }

    pub fn abx(&mut self) {
        self.x = self.x.wrapping_add(self.b as u16);
    }

    pub fn read_tfr_reg(&self, code: u8) -> (bool, u16) {
        match code & 0x0F {
            0x0 => (true, self.d()),
            0x1 => (true, self.x),
            0x2 => (true, self.y),
            0x3 => (true, self.u),
            0x4 => (true, self.s),
            0x5 => (true, self.pc),
            0x8 => (false, self.a as u16),
            0x9 => (false, self.b as u16),
            0xA => (false, self.cc as u16),
            0xB => (false, self.dp as u16),
            c if (c & 0x08) == 0 => (true, 0xFFFF),
            _ => (false, 0x00FF),
        }
    }

    pub fn write_tfr_reg(&mut self, code: u8, is_16: bool, val: u16, nmi_armed: &mut bool) {
        let dst = code & 0x0F;
        let v16 = if is_16 { val } else { 0xFF00 | (val & 0xFF) };
        let v8 = val as u8;
        match dst {
            0x0 => self.set_d(v16),
            0x1 => self.x = v16,
            0x2 => self.y = v16,
            0x3 => self.u = v16,
            0x4 => {
                self.s = v16;
                *nmi_armed = true;
            }
            0x5 => self.pc = v16,
            0x8 => self.a = v8,
            0x9 => self.b = v8,
            0xA => self.cc = v8,
            0xB => self.dp = v8,
            _ => {}
        }
    }

    pub fn tfr(&mut self, postbyte: u8, nmi_armed: &mut bool) {
        let src = (postbyte >> 4) & 0x0F;
        let dst = postbyte & 0x0F;
        let (is_16, val) = self.read_tfr_reg(src);
        self.write_tfr_reg(dst, is_16, val, nmi_armed);
    }

    pub fn exg(&mut self, postbyte: u8, nmi_armed: &mut bool) {
        let r1 = (postbyte >> 4) & 0x0F;
        let r2 = postbyte & 0x0F;
        let (is16_1, v1) = self.read_tfr_reg(r1);
        let (is16_2, v2) = self.read_tfr_reg(r2);
        self.write_tfr_reg(r1, is16_2, v2, nmi_armed);
        self.write_tfr_reg(r2, is16_1, v1, nmi_armed);
    }

    pub fn branch_cond(&self, cond: u8) -> bool {
        let c = self.flag(CC_C);
        let v = self.flag(CC_V);
        let z = self.flag(CC_Z);
        let n = self.flag(CC_N);
        match cond & 0x0F {
            0x0 => true,              // BRA
            0x1 => false,             // BRN
            0x2 => !c && !z,          // BHI
            0x3 => c || z,            // BLS
            0x4 => !c,                // BCC/BHS
            0x5 => c,                 // BCS/BLO
            0x6 => !z,                // BNE
            0x7 => z,                 // BEQ
            0x8 => !v,                // BVC
            0x9 => v,                 // BVS
            0xA => !n,                // BPL
            0xB => n,                 // BMI
            0xC => n == v,            // BGE
            0xD => n != v,            // BLT
            0xE => !z && (n == v),    // BGT
            0xF => z || (n != v),     // BLE
            _ => false,
        }
    }
}
