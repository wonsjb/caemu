use std::collections::HashMap;

/// Minimal 6809 assembler targeting a 16 KB ROM image mapped at $C000..=$FFFF.
struct Asm6809 {
    rom: [u8; 16384],
    org: u16,
    pc: u16,
    labels: HashMap<&'static str, u16>,
    fixups_rel8: Vec<(u16, &'static str)>,
    fixups_abs16: Vec<(u16, &'static str)>,
}

#[allow(dead_code)]
impl Asm6809 {
    fn new(org: u16) -> Self {
        Self {
            rom: [0xFF; 16384],
            org,
            pc: org,
            labels: HashMap::new(),
            fixups_rel8: Vec::new(),
            fixups_abs16: Vec::new(),
        }
    }

    fn set_org(&mut self, addr: u16) {
        self.pc = addr;
    }

    fn label(&mut self, name: &'static str) {
        self.labels.insert(name, self.pc);
    }

    fn emit8(&mut self, b: u8) {
        let off = (self.pc - self.org) as usize;
        self.rom[off] = b;
        self.pc = self.pc.wrapping_add(1);
    }

    fn emit16(&mut self, w: u16) {
        self.emit8((w >> 8) as u8);
        self.emit8(w as u8);
    }

    fn emit_bytes(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.emit8(b);
        }
    }

    fn lds_imm(&mut self, v: u16) {
        self.emit8(0x10);
        self.emit8(0xCE);
        self.emit16(v);
    }

    fn ldx_imm(&mut self, v: u16) {
        self.emit8(0x8E);
        self.emit16(v);
    }

    fn ldx_label(&mut self, lbl: &'static str) {
        self.emit8(0x8E);
        self.fixups_abs16.push((self.pc, lbl));
        self.emit16(0);
    }

    fn ldy_imm(&mut self, v: u16) {
        self.emit8(0x10);
        self.emit8(0x8E);
        self.emit16(v);
    }

    fn ldy_label(&mut self, lbl: &'static str) {
        self.emit8(0x10);
        self.emit8(0x8E);
        self.fixups_abs16.push((self.pc, lbl));
        self.emit16(0);
    }

    fn ldy_dir(&mut self, dp_off: u8) {
        self.emit8(0x10);
        self.emit8(0x9E);
        self.emit8(dp_off);
    }

    fn sty_dir(&mut self, dp_off: u8) {
        self.emit8(0x10);
        self.emit8(0x9F);
        self.emit8(dp_off);
    }

    fn ldu_imm(&mut self, v: u16) {
        self.emit8(0xCE);
        self.emit16(v);
    }

    fn lda_imm(&mut self, v: u8) {
        self.emit8(0x86);
        self.emit8(v);
    }

    fn ldb_imm(&mut self, v: u8) {
        self.emit8(0xC6);
        self.emit8(v);
    }

    fn ldd_imm(&mut self, v: u16) {
        self.emit8(0xCC);
        self.emit16(v);
    }

    fn lda_dir(&mut self, off: u8) {
        self.emit8(0x96);
        self.emit8(off);
    }

    fn sta_dir(&mut self, off: u8) {
        self.emit8(0x97);
        self.emit8(off);
    }

    fn ldb_dir(&mut self, off: u8) {
        self.emit8(0xD6);
        self.emit8(off);
    }

    fn stb_dir(&mut self, off: u8) {
        self.emit8(0xD7);
        self.emit8(off);
    }

    fn ldd_dir(&mut self, off: u8) {
        self.emit8(0xDC);
        self.emit8(off);
    }

    fn std_dir(&mut self, off: u8) {
        self.emit8(0xDD);
        self.emit8(off);
    }

    fn clr_dir(&mut self, off: u8) {
        self.emit8(0x0F);
        self.emit8(off);
    }

    fn inc_dir(&mut self, off: u8) {
        self.emit8(0x0C);
        self.emit8(off);
    }

    fn lda_ext(&mut self, addr: u16) {
        self.emit8(0xB6);
        self.emit16(addr);
    }

    fn sta_ext(&mut self, addr: u16) {
        self.emit8(0xB7);
        self.emit16(addr);
    }

    fn clr_ext(&mut self, addr: u16) {
        self.emit8(0x7F);
        self.emit16(addr);
    }

    fn lda_x_post(&mut self) {
        self.emit8(0xA6);
        self.emit8(0x80);
    }

    fn sta_x_post(&mut self) {
        self.emit8(0xA7);
        self.emit8(0x80);
    }

    fn lda_y_post(&mut self) {
        self.emit8(0xA6);
        self.emit8(0xA0);
    }

    fn sta_y_post(&mut self) {
        self.emit8(0xA7);
        self.emit8(0xA0);
    }

    fn sta_x(&mut self) {
        self.emit8(0xA7);
        self.emit8(0x84);
    }

    fn lda_b_x(&mut self) {
        self.emit8(0xA6);
        self.emit8(0x85);
    }

    fn lda_a_y(&mut self) {
        self.emit8(0xA6);
        self.emit8(0xA6);
    }

    fn sta_a_x(&mut self) {
        self.emit8(0xA7);
        self.emit8(0x86);
    }

    fn sta_b_x(&mut self) {
        self.emit8(0xA7);
        self.emit8(0x85);
    }

    fn leax_off(&mut self, off: i8) {
        self.emit8(0x30);
        self.emit8(0x88);
        self.emit8(off as u8);
    }

    fn leay_off(&mut self, off: i8) {
        self.emit8(0x31);
        self.emit8(0xA8);
        self.emit8(off as u8);
    }

    fn adda_imm(&mut self, v: u8) {
        self.emit8(0x8B);
        self.emit8(v);
    }

    fn adda_dir(&mut self, off: u8) {
        self.emit8(0x9B);
        self.emit8(off);
    }

    fn suba_imm(&mut self, v: u8) {
        self.emit8(0x80);
        self.emit8(v);
    }

    fn anda_imm(&mut self, v: u8) {
        self.emit8(0x84);
        self.emit8(v);
    }

    fn ora_imm(&mut self, v: u8) {
        self.emit8(0x8A);
        self.emit8(v);
    }

    fn ora_dir(&mut self, off: u8) {
        self.emit8(0x9A);
        self.emit8(off);
    }

    fn eora_imm(&mut self, v: u8) {
        self.emit8(0x88);
        self.emit8(v);
    }

    fn cmpa_imm(&mut self, v: u8) {
        self.emit8(0x81);
        self.emit8(v);
    }

    fn cmpa_dir(&mut self, off: u8) {
        self.emit8(0x91);
        self.emit8(off);
    }

    fn addb_imm(&mut self, v: u8) {
        self.emit8(0xCB);
        self.emit8(v);
    }

    fn cmpb_imm(&mut self, v: u8) {
        self.emit8(0xC1);
        self.emit8(v);
    }

    fn addd_imm(&mut self, v: u16) {
        self.emit8(0xC3);
        self.emit16(v);
    }

    fn cmpx_imm(&mut self, v: u16) {
        self.emit8(0x8C);
        self.emit16(v);
    }

    fn cmpu_imm(&mut self, v: u16) {
        self.emit8(0x11);
        self.emit8(0x83);
        self.emit16(v);
    }

    fn inca(&mut self) {
        self.emit8(0x4C);
    }

    fn incb(&mut self) {
        self.emit8(0x5C);
    }

    fn decb(&mut self) {
        self.emit8(0x5A);
    }

    fn lsla(&mut self) {
        self.emit8(0x48);
    }

    fn lsra(&mut self) {
        self.emit8(0x44);
    }

    fn clra(&mut self) {
        self.emit8(0x4F);
    }

    fn tsta(&mut self) {
        self.emit8(0x4D);
    }

    fn mul(&mut self) {
        self.emit8(0x3D);
    }

    fn abx(&mut self) {
        self.emit8(0x3A);
    }

    fn tfr(&mut self, pb: u8) {
        self.emit8(0x1F);
        self.emit8(pb);
    }

    fn andcc(&mut self, v: u8) {
        self.emit8(0x1C);
        self.emit8(v);
    }

    fn pshs(&mut self, mask: u8) {
        self.emit8(0x34);
        self.emit8(mask);
    }

    fn puls(&mut self, mask: u8) {
        self.emit8(0x35);
        self.emit8(mask);
    }

    fn pshu(&mut self, mask: u8) {
        self.emit8(0x36);
        self.emit8(mask);
    }

    fn rts(&mut self) {
        self.emit8(0x39);
    }

    fn rti(&mut self) {
        self.emit8(0x3B);
    }

    fn branch8(&mut self, opcode: u8, lbl: &'static str) {
        self.emit8(opcode);
        self.fixups_rel8.push((self.pc, lbl));
        self.emit8(0);
    }

    fn bra(&mut self, lbl: &'static str) {
        self.branch8(0x20, lbl);
    }
    fn bcs(&mut self, lbl: &'static str) {
        self.branch8(0x25, lbl);
    }
    fn bcc(&mut self, lbl: &'static str) {
        self.branch8(0x24, lbl);
    }
    fn bne(&mut self, lbl: &'static str) {
        self.branch8(0x26, lbl);
    }
    fn beq(&mut self, lbl: &'static str) {
        self.branch8(0x27, lbl);
    }
    fn bpl(&mut self, lbl: &'static str) {
        self.branch8(0x2A, lbl);
    }
    fn bmi(&mut self, lbl: &'static str) {
        self.branch8(0x2B, lbl);
    }
    fn bsr(&mut self, lbl: &'static str) {
        self.branch8(0x8D, lbl);
    }
    fn jsr(&mut self, lbl: &'static str) {
        self.emit8(0xBD);
        self.fixups_abs16.push((self.pc, lbl));
        self.emit16(0);
    }

    fn jmp(&mut self, lbl: &'static str) {
        self.emit8(0x7E);
        self.fixups_abs16.push((self.pc, lbl));
        self.emit16(0);
    }

    fn finish(mut self) -> [u8; 16384] {
        for (pc, lbl) in self.fixups_rel8 {
            let target = *self.labels.get(lbl).unwrap_or_else(|| panic!("Unknown label {}", lbl));
            let diff = (target as i32) - ((pc as i32) + 1);
            assert!(
                (-128..=127).contains(&diff),
                "Branch out of range to {}: {}",
                lbl,
                diff
            );
            self.rom[(pc - self.org) as usize] = diff as i8 as u8;
        }
        for (pc, lbl) in self.fixups_abs16 {
            let target = *self.labels.get(lbl).unwrap_or_else(|| panic!("Unknown label {}", lbl));
            let off = (pc - self.org) as usize;
            self.rom[off] = (target >> 8) as u8;
            self.rom[off + 1] = target as u8;
        }
        self.rom
    }
}

/// 8x8 bitmap font for ASCII 0x20..=0x5F (64 chars * 8 bytes = 512 bytes).
fn build_font_table() -> Vec<u8> {
    let glyphs: &[(u8, [u8; 8])] = &[
        (b' ', [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00]),
        (b'!', [0x18, 0x18, 0x18, 0x18, 0x18, 0x00, 0x18, 0x00]),
        (b'$', [0x18, 0x3E, 0x60, 0x3C, 0x06, 0x7C, 0x18, 0x00]),
        (b'*', [0x00, 0x66, 0x3C, 0xFF, 0x3C, 0x66, 0x00, 0x00]),
        (b'+', [0x00, 0x18, 0x18, 0x7E, 0x18, 0x18, 0x00, 0x00]),
        (b',', [0x00, 0x00, 0x00, 0x00, 0x00, 0x18, 0x18, 0x30]),
        (b'-', [0x00, 0x00, 0x00, 0x7E, 0x00, 0x00, 0x00, 0x00]),
        (b'.', [0x00, 0x00, 0x00, 0x00, 0x00, 0x18, 0x18, 0x00]),
        (b'/', [0x06, 0x0C, 0x18, 0x30, 0x60, 0xC0, 0x00, 0x00]),
        (b'0', [0x3C, 0x66, 0x6E, 0x76, 0x66, 0x66, 0x3C, 0x00]),
        (b'1', [0x18, 0x38, 0x18, 0x18, 0x18, 0x18, 0x7E, 0x00]),
        (b'2', [0x3C, 0x66, 0x06, 0x1C, 0x30, 0x60, 0x7E, 0x00]),
        (b'3', [0x3C, 0x66, 0x06, 0x1C, 0x06, 0x66, 0x3C, 0x00]),
        (b'4', [0x0C, 0x1C, 0x3C, 0x6C, 0x7E, 0x0C, 0x0C, 0x00]),
        (b'5', [0x7E, 0x60, 0x7C, 0x06, 0x06, 0x66, 0x3C, 0x00]),
        (b'6', [0x3C, 0x60, 0x60, 0x7C, 0x66, 0x66, 0x3C, 0x00]),
        (b'7', [0x7E, 0x66, 0x0C, 0x18, 0x18, 0x18, 0x18, 0x00]),
        (b'8', [0x3C, 0x66, 0x66, 0x3C, 0x66, 0x66, 0x3C, 0x00]),
        (b'9', [0x3C, 0x66, 0x66, 0x3E, 0x06, 0x06, 0x3C, 0x00]),
        (b':', [0x00, 0x18, 0x18, 0x00, 0x18, 0x18, 0x00, 0x00]),
        (b'@', [0x3C, 0x66, 0x6E, 0x6A, 0x6E, 0x60, 0x3C, 0x00]),
        (b'A', [0x18, 0x3C, 0x66, 0x66, 0x7E, 0x66, 0x66, 0x00]),
        (b'B', [0x7C, 0x66, 0x66, 0x7C, 0x66, 0x66, 0x7C, 0x00]),
        (b'C', [0x3C, 0x66, 0x60, 0x60, 0x60, 0x66, 0x3C, 0x00]),
        (b'D', [0x78, 0x6C, 0x66, 0x66, 0x66, 0x6C, 0x78, 0x00]),
        (b'E', [0x7E, 0x60, 0x60, 0x78, 0x60, 0x60, 0x7E, 0x00]),
        (b'F', [0x7E, 0x60, 0x60, 0x78, 0x60, 0x60, 0x60, 0x00]),
        (b'G', [0x3C, 0x66, 0x60, 0x6E, 0x66, 0x66, 0x3E, 0x00]),
        (b'H', [0x66, 0x66, 0x66, 0x7E, 0x66, 0x66, 0x66, 0x00]),
        (b'I', [0x3C, 0x18, 0x18, 0x18, 0x18, 0x18, 0x3C, 0x00]),
        (b'J', [0x1E, 0x0C, 0x0C, 0x0C, 0x6C, 0x6C, 0x38, 0x00]),
        (b'K', [0x66, 0x6C, 0x78, 0x70, 0x78, 0x6C, 0x66, 0x00]),
        (b'L', [0x60, 0x60, 0x60, 0x60, 0x60, 0x60, 0x7E, 0x00]),
        (b'M', [0x63, 0x77, 0x7F, 0x6B, 0x63, 0x63, 0x63, 0x00]),
        (b'N', [0x66, 0x76, 0x7E, 0x7E, 0x6E, 0x66, 0x66, 0x00]),
        (b'O', [0x3C, 0x66, 0x66, 0x66, 0x66, 0x66, 0x3C, 0x00]),
        (b'P', [0x7C, 0x66, 0x66, 0x7C, 0x60, 0x60, 0x60, 0x00]),
        (b'Q', [0x3C, 0x66, 0x66, 0x66, 0x6A, 0x6C, 0x36, 0x00]),
        (b'R', [0x7C, 0x66, 0x66, 0x7C, 0x6C, 0x66, 0x66, 0x00]),
        (b'S', [0x3C, 0x66, 0x60, 0x3C, 0x06, 0x66, 0x3C, 0x00]),
        (b'T', [0x7E, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x00]),
        (b'U', [0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x3C, 0x00]),
        (b'V', [0x66, 0x66, 0x66, 0x66, 0x66, 0x3C, 0x18, 0x00]),
        (b'W', [0x63, 0x63, 0x63, 0x6B, 0x7F, 0x77, 0x63, 0x00]),
        (b'X', [0x66, 0x66, 0x3C, 0x18, 0x3C, 0x66, 0x66, 0x00]),
        (b'Y', [0x66, 0x66, 0x66, 0x3C, 0x18, 0x18, 0x18, 0x00]),
        (b'Z', [0x7E, 0x06, 0x0C, 0x18, 0x30, 0x60, 0x7E, 0x00]),
        (b'_', [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x7E, 0x00]),
    ];

    let mut table = vec![0x00u8; 64 * 8];
    for &(ch, rows) in glyphs {
        let idx = (ch - 0x20) as usize;
        table[idx * 8..idx * 8 + 8].copy_from_slice(&rows);
    }
    table
}

/// Builds a 16 KB open-source Thomson MO5 diagnostic/demo ROM mapped at $C000..=$FFFF.
pub fn build_demo_rom() -> [u8; 16384] {
    let mut a = Asm6809::new(0xC000);

    // Zero-page / DP = $20 variables:
    // $2000..$2001: 16-bit 50Hz IRQ frame counter
    // $2002: last observed frame low byte
    // $2003: buzzer toggle bit (0 or 1)
    // $2004: input buffer cursor (0..23)
    // $2005: last pressed scancode ($FF = none)
    // $2006: border color bits (shifted <<1, e.g. $08 = Blue)
    // $2010..$2027: 24-char live key input buffer

    // Data tables at $E800
    a.set_org(0xE800);
    a.label("FONT");
    a.emit_bytes(&build_font_table());

    // Scancode (idx = scancode >> 1, 0..57) -> ASCII table
    a.label("KEYMAP");
    let mut keymap = [0u8; 64];
    let entries: &[(usize, u8)] = &[
        (0x00, b'N'),
        (0x04, b'J'),
        (0x06, b'H'),
        (0x08, b'U'),
        (0x0A, b'Y'),
        (0x0C, b'7'),
        (0x0E, b'6'),
        (0x10, b','),
        (0x14, b'K'),
        (0x16, b'G'),
        (0x18, b'I'),
        (0x1A, b'T'),
        (0x1C, b'8'),
        (0x1E, b'5'),
        (0x20, b'.'),
        (0x24, b'L'),
        (0x26, b'F'),
        (0x28, b'O'),
        (0x2A, b'R'),
        (0x2C, b'9'),
        (0x2E, b'4'),
        (0x30, b'@'),
        (0x34, b'M'),
        (0x36, b'D'),
        (0x38, b'P'),
        (0x3A, b'E'),
        (0x3C, b'0'),
        (0x3E, b'3'),
        (0x40, b' '),
        (0x44, b'B'),
        (0x46, b'S'),
        (0x48, b'/'),
        (0x4A, b'Z'),
        (0x4C, b'-'),
        (0x4E, b'2'),
        (0x50, b'X'),
        (0x54, b'V'),
        (0x56, b'Q'),
        (0x58, b'*'),
        (0x5A, b'A'),
        (0x5C, b'+'),
        (0x5E, b'1'),
        (0x60, b'W'),
        (0x64, b'C'),
    ];
    for &(sc, ch) in entries {
        keymap[sc >> 1] = ch;
    }
    a.emit_bytes(&keymap);

    a.label("HEXDIGITS");
    a.emit_bytes(b"0123456789ABCDEF");

    a.label("STR_TITLE");
    a.emit_bytes(b"  THOMSON MO5 - CAEMU 6809E\0");

    a.label("STR_PAL");
    a.emit_bytes(b"16-COLOR PALETTE:\0");

    a.label("STR_IRQ");
    a.emit_bytes(b"50HZ IRQ FRAME: $0000\0");

    a.label("STR_HELP");
    a.emit_bytes(b"KEYS 0-7: BORDER   SPACE: BEEP\0");

    a.label("STR_INPUT");
    a.emit_bytes(b"KEY INPUT: \0");

    // Reset entry at $F000
    a.set_org(0xF000);
    a.label("RESET");
    a.lds_imm(0x9FFF);
    a.lda_imm(0x20);
    a.tfr(0x8B); // TFR A,DP -> DP = $20

    // Configure System PIA ($A7C0-$A7C3)
    a.clr_ext(0xA7C2); // CRA = 0 -> DDRA
    a.lda_imm(0x5F);
    a.sta_ext(0xA7C0); // DDRA: PA0..PA4 & PA6 outputs
    a.lda_imm(0x04);
    a.sta_ext(0xA7C2); // CRA = 4 -> PRA
    a.lda_imm(0x08);   // border = 4 (Blue), PA0 = 0 (Couleur)
    a.sta_ext(0xA7C0);

    a.clr_ext(0xA7C3); // CRB = 0 -> DDRB
    a.lda_imm(0x7F);
    a.sta_ext(0xA7C1); // DDRB: PB0..PB6 outputs, PB7 input
    a.lda_imm(0x07);
    a.sta_ext(0xA7C3); // CRB = 7 -> PRB, CB1 rising edge, IRQB1 enabled

    // Clear $2000..$202F
    a.ldx_imm(0x2000);
    a.clra();
    a.label("CLR_ZP");
    a.sta_x_post();
    a.cmpx_imm(0x2030);
    a.bne("CLR_ZP");

    a.lda_imm(0xFF);
    a.sta_dir(0x05); // prev scancode = $FF
    a.lda_imm(0x08);
    a.sta_dir(0x06); // border = Blue ($08)

    // Initialize input buffer $2010..$2027 with spaces
    a.ldx_imm(0x2010);
    a.lda_imm(b' ');
    a.label("INIT_INBUF");
    a.sta_x_post();
    a.cmpx_imm(0x2028);
    a.bne("INIT_INBUF");
    a.clra();
    a.sta_x(); // NUL terminator at $2028

    // Enable 50Hz IRQ early (IRQ_HANDLER preserves all registers and only updates $2000-$2001)
    a.andcc(0xEF);

    // Fast-clear Couleur VRAM ($0000..$1F3F) with $74 (White on Blue) using PSHU (40 bytes/iter)
    a.lda_dir(0x06);
    a.sta_ext(0xA7C0); // PA0 = 0 (Couleur)
    a.ldu_imm(0x1F40);
    a.ldd_imm(0x7474);
    a.ldx_imm(0x7474);
    a.ldy_imm(0x7474);
    a.label("CLR_COUL");
    for _ in 0..6 {
        a.pshu(0x36); // Y, X, B, A (6 bytes)
    }
    a.pshu(0x16); // X, B, A (4 bytes) -> 40 bytes/iter
    a.cmpu_imm(0x0000);
    a.bne("CLR_COUL");

    // Fast-clear Forme VRAM ($0000..$1F3F) with $00 using PSHU
    a.lda_dir(0x06);
    a.ora_imm(0x01);
    a.sta_ext(0xA7C0); // PA0 = 1 (Forme)
    a.ldu_imm(0x1F40);
    a.ldd_imm(0x0000);
    a.ldx_imm(0x0000);
    a.ldy_imm(0x0000);
    a.label("CLR_FORM");
    for _ in 0..6 {
        a.pshu(0x36);
    }
    a.pshu(0x16);
    a.cmpu_imm(0x0000);
    a.bne("CLR_FORM");

    // Draw 16-color palette swatches on rows 5..6 (lines 40..55, cols 4..35)
    // First set Forme = $FF for lines 40..55, cols 4..35
    a.ldx_imm(40 * 40);
    a.label("PAL_FORM_ROW");
    a.ldb_imm(4);
    a.lda_imm(0xFF);
    a.label("PAL_FORM_COL");
    a.sta_b_x();
    a.incb();
    a.cmpb_imm(36);
    a.bne("PAL_FORM_COL");
    a.leax_off(40);
    a.cmpx_imm(56 * 40);
    a.bne("PAL_FORM_ROW");

    // Set Couleur = (c << 4) | c for each 2-col swatch
    a.lda_dir(0x06);
    a.sta_ext(0xA7C0); // PA0 = 0 (Couleur)
    a.ldx_imm(40 * 40);
    a.label("PAL_COUL_ROW");
    a.ldb_imm(4);
    a.label("PAL_COUL_COL");
    a.tfr(0x98); // TFR B,A -> col 4..35
    a.suba_imm(4);
    a.lsra(); // color = (col - 4) / 2
    a.pshs(0x04); // PSHS B (save col)
    a.tfr(0x89); // B = color
    a.lsla();
    a.lsla();
    a.lsla();
    a.lsla(); // A = color << 4
    a.stb_dir(0x07);
    a.ora_dir(0x07); // A = (color << 4) | color
    a.puls(0x04); // PULS B (col)
    a.sta_b_x();
    a.incb();
    a.cmpb_imm(36);
    a.bne("PAL_COUL_COL");
    a.leax_off(40);
    a.cmpx_imm(56 * 40);
    a.bne("PAL_COUL_ROW");

    // Draw static text strings
    // Row 1 (y=8): STR_TITLE in Yellow on Blue ($34)
    a.ldy_label("STR_TITLE");
    a.ldx_imm(8 * 40 + 2);
    a.ldb_imm(0x34);
    a.jsr("DRAW_STR");

    // Row 3 (y=24): STR_PAL in White on Blue ($74)
    a.ldy_label("STR_PAL");
    a.ldx_imm(24 * 40 + 2);
    a.ldb_imm(0x74);
    a.jsr("DRAW_STR");

    // Row 8 (y=64): STR_IRQ in White on Blue ($74)
    a.ldy_label("STR_IRQ");
    a.ldx_imm(64 * 40 + 2);
    a.ldb_imm(0x74);
    a.jsr("DRAW_STR");

    // Row 10 (y=80): STR_HELP in Light Cyan on Blue ($E4)
    a.ldy_label("STR_HELP");
    a.ldx_imm(80 * 40 + 2);
    a.ldb_imm(0xE4);
    a.jsr("DRAW_STR");

    // Row 12 (y=96): STR_INPUT in White on Blue ($74)
    a.ldy_label("STR_INPUT");
    a.ldx_imm(96 * 40 + 2);
    a.ldb_imm(0x74);
    a.jsr("DRAW_STR");

    // Fill Forme = $FF on animated bar row (lines 124..132, cols 2..38)
    a.lda_dir(0x06);
    a.ora_imm(0x01);
    a.sta_ext(0xA7C0); // Forme
    a.ldx_imm(124 * 40);
    a.label("BAR_FORM_ROW");
    a.ldb_imm(2);
    a.lda_imm(0xFF);
    a.label("BAR_FORM_COL");
    a.sta_b_x();
    a.incb();
    a.cmpb_imm(38);
    a.bne("BAR_FORM_COL");
    a.leax_off(40);
    a.cmpx_imm(132 * 40);
    a.bne("BAR_FORM_ROW");

    // Main loop: wait for 50Hz IRQ frame increment, update display, scan keyboard
    a.label("MAIN_LOOP");
    a.lda_dir(0x01);
    a.cmpa_dir(0x02);
    a.beq("MAIN_LOOP");
    a.sta_dir(0x02);

    // Update 4-digit hex frame counter at (y=64, col=19)
    a.lda_dir(0x00);
    a.ldx_imm(64 * 40 + 19);
    a.jsr("DRAW_HEX_BYTE");
    a.lda_dir(0x01);
    a.ldx_imm(64 * 40 + 21);
    a.jsr("DRAW_HEX_BYTE");

    // Update animated color bar (lines 124..132, cols 2..38)
    a.lda_dir(0x06);
    a.sta_ext(0xA7C0); // Couleur
    a.ldx_imm(124 * 40);
    a.label("BAR_COUL_ROW");
    a.ldb_imm(2);
    a.label("BAR_COUL_COL");
    a.pshs(0x04); // save col
    a.lda_dir(0x01); // frame_lo
    a.lsra();
    a.lsra();
    a.stb_dir(0x07);
    a.adda_dir(0x07); // A = col + (frame_lo >> 2)
    a.anda_imm(0x0F);
    a.tfr(0x89); // B = color
    a.lsla();
    a.lsla();
    a.lsla();
    a.lsla();
    a.stb_dir(0x07);
    a.ora_dir(0x07); // A = (color << 4) | color
    a.puls(0x04); // restore col
    a.sta_b_x();
    a.incb();
    a.cmpb_imm(38);
    a.bne("BAR_COUL_COL");
    a.leax_off(40);
    a.cmpx_imm(132 * 40);
    a.bne("BAR_COUL_ROW");

    // Scan MO5 keyboard matrix ($00, $02, ..., $72)
    a.ldb_imm(0x00);
    a.lda_imm(0xFF);
    a.sta_dir(0x08); // $2008 = first detected pressed scancode ($FF = none)
    a.label("SCAN_LOOP");
    a.tfr(0x98); // A = scancode (bits 6..1)
    a.ora_dir(0x03); // preserve buzzer bit 0
    a.sta_ext(0xA7C1);
    a.lda_ext(0xA7C1);
    a.bmi("SCAN_NEXT"); // bit 7 == 1 -> not pressed
    // Pressed!
    a.lda_dir(0x08);
    a.cmpa_imm(0xFF);
    a.bne("SCAN_NEXT");
    a.stb_dir(0x08); // record scancode
    a.label("SCAN_NEXT");
    a.addb_imm(0x02);
    a.cmpb_imm(0x74);
    a.bne("SCAN_LOOP");

    // Check SPACE ($40) for buzzer tone
    a.lda_dir(0x08);
    a.cmpa_imm(0x40);
    a.bne("NO_BEEP");
    a.lda_dir(0x03);
    a.eora_imm(0x01);
    a.sta_dir(0x03);
    a.bra("CHK_NEW_KEY");
    a.label("NO_BEEP");
    a.clr_dir(0x03);

    a.label("CHK_NEW_KEY");
    a.lda_dir(0x08);
    a.cmpa_imm(0xFF);
    a.bne("KEY_DOWN");
    a.sta_dir(0x05); // prev = $FF
    a.bra("MAIN_LOOP_JMP");

    a.label("KEY_DOWN");
    a.cmpa_dir(0x05);
    a.beq("MAIN_LOOP_JMP"); // still holding same key
    a.sta_dir(0x05);        // prev = new scancode

    // Lookup ASCII in KEYMAP[scancode >> 1]
    a.lsra();
    a.ldx_label("KEYMAP");
    a.tfr(0x89); // B = index
    a.lda_b_x();
    a.beq("MAIN_LOOP_JMP"); // unmapped / modifier

    // If '0'..='7', update border color ($2006)
    a.cmpa_imm(b'0');
    a.bcs("APPEND_CHAR");
    a.cmpa_imm(b'8');
    a.bcc("APPEND_CHAR");
    a.pshs(0x02); // save A
    a.suba_imm(b'0');
    a.lsla();
    a.sta_dir(0x06);
    a.sta_ext(0xA7C0);
    a.puls(0x02);

    a.label("APPEND_CHAR");
    a.ldx_imm(0x2010);
    a.ldb_dir(0x04); // cursor 0..23
    a.abx();
    a.sta_x();
    a.incb();
    a.cmpb_imm(24);
    a.bcs("SAVE_CUR");
    a.ldb_imm(0);
    a.label("SAVE_CUR");
    a.stb_dir(0x04);

    // Redraw input buffer on Row 12 (y=96, col=13)
    a.ldy_imm(0x2010);
    a.ldx_imm(96 * 40 + 13);
    a.ldb_imm(0xB4); // Light Yellow on Blue
    a.jsr("DRAW_STR");

    a.label("MAIN_LOOP_JMP");
    a.jmp("MAIN_LOOP");

    // --- Subroutine DRAW_STR ---
    // Input: Y = NUL-terminated string, X = VRAM offset (col + row*40), B = Couleur attr
    a.label("DRAW_STR");
    a.pshs(0x36); // PSHS Y,X,B,A
    a.label("DRAW_STR_LOOP");
    a.lda_y_post();
    a.beq("DRAW_STR_DONE");
    a.jsr("DRAW_CHAR");
    a.leax_off(1);
    a.bra("DRAW_STR_LOOP");
    a.label("DRAW_STR_DONE");
    a.puls(0x36); // PULS A,B,X,Y
    a.rts();

    // --- Subroutine DRAW_HEX_BYTE ---
    // Input: A = byte, X = VRAM offset
    a.label("DRAW_HEX_BYTE");
    a.pshs(0x36); // PSHS Y,X,B,A
    a.pshs(0x02); // save A
    a.lsra();
    a.lsra();
    a.lsra();
    a.lsra();
    a.ldy_label("HEXDIGITS");
    a.lda_a_y();
    a.ldb_imm(0xF4); // Orange on Blue
    a.jsr("DRAW_CHAR");
    a.puls(0x02); // restore A
    a.anda_imm(0x0F);
    a.lda_a_y();
    a.leax_off(1);
    a.jsr("DRAW_CHAR");
    a.puls(0x36);
    a.rts();

    // --- Subroutine DRAW_CHAR ---
    // Input: A = ASCII char, X = VRAM offset, B = Couleur attr
    a.label("DRAW_CHAR");
    a.pshs(0x36); // PSHS Y,X,B,A
    a.suba_imm(0x20);
    a.cmpa_imm(64);
    a.bcs("DC_OK");
    a.clra();
    a.label("DC_OK");
    // Save attr B at $2009
    a.stb_dir(0x09);
    // Y = FONT + (A * 8)
    a.ldb_imm(8);
    a.mul(); // D = char_idx * 8
    a.addd_imm(0xE800); // FONT base
    a.tfr(0x02); // TFR D,Y

    // First write 8 attribute bytes in Couleur bank
    a.lda_dir(0x06);
    a.sta_ext(0xA7C0); // PA0 = 0 (Couleur)
    a.pshs(0x10); // save X
    a.lda_dir(0x09); // attr
    a.ldb_imm(8);
    a.label("DC_COUL");
    a.sta_x();
    a.leax_off(40);
    a.decb();
    a.bne("DC_COUL");
    a.puls(0x10); // restore X

    // Then write 8 glyph rows in Forme bank
    a.lda_dir(0x06);
    a.ora_imm(0x01);
    a.sta_ext(0xA7C0); // PA0 = 1 (Forme)
    a.ldb_imm(8);
    a.label("DC_FORM");
    a.lda_y_post();
    a.sta_x();
    a.leax_off(40);
    a.decb();
    a.bne("DC_FORM");

    a.puls(0x36);
    a.rts();

    // --- IRQ Handler at $F400 ---
    a.set_org(0xF400);
    a.label("IRQ_HANDLER");
    a.lda_ext(0xA7C1); // Read PRB to clear PIA IRQB1 flag
    a.ldd_dir(0x00);
    a.addd_imm(1);
    a.std_dir(0x00); // Increment 16-bit frame counter at $2000-$2001
    a.rti();

    // Interrupt Vectors ($FFF2..=$FFFF)
    a.set_org(0xFFF8);
    a.emit16(0xF400); // IRQ
    a.set_org(0xFFFE);
    a.emit16(0xF000); // RESET

    a.finish()
}
