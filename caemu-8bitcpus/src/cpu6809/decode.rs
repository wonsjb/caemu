#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddrMode {
    Inherent,
    Immediate8,
    Immediate16,
    Direct,
    Indexed,
    Extended,
    Relative8,
    Relative16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    // 8-bit ALU on memory (Direct/Indexed/Extended)
    NegM,
    ComM,
    LsrM,
    RorM,
    AsrM,
    AslM,
    RolM,
    DecM,
    IncM,
    TstM,
    ClrM,

    // 8-bit ALU on A / B
    NegA,
    ComA,
    LsrA,
    RorA,
    AsrA,
    AslA,
    RolA,
    DecA,
    IncA,
    TstA,
    ClrA,

    NegB,
    ComB,
    LsrB,
    RorB,
    AsrB,
    AslB,
    RolB,
    DecB,
    IncB,
    TstB,
    ClrB,

    // A register ops
    SubA,
    CmpA,
    SbcA,
    AndA,
    BitA,
    LdA,
    StA,
    EorA,
    AdcA,
    OrA,
    AddA,

    // B register ops
    SubB,
    CmpB,
    SbcB,
    AndB,
    BitB,
    LdB,
    StB,
    EorB,
    AdcB,
    OrB,
    AddB,

    // 16-bit register ops
    SubD,
    AddD,
    CmpD,
    LdD,
    StD,
    CmpX,
    LdX,
    StX,
    CmpY,
    LdY,
    StY,
    CmpU,
    LdU,
    StU,
    CmpS,
    LdS,
    StS,

    // LEA
    LeaX,
    LeaY,
    LeaS,
    LeaU,

    // Stack
    PshS,
    PulS,
    PshU,
    PulU,

    // Branches & Jumps
    Bcc(u8),
    LBcc(u8),
    Jmp,
    Jsr,
    Bsr,
    LBsr,
    Rts,
    Rti,

    // Misc
    Nop,
    Sync,
    Daa,
    Orcc,
    Andcc,
    Sex,
    Exg,
    Tfr,
    Abx,
    Cwai,
    Mul,
    Swi,
    Swi2,
    Swi3,

    Illegal,
}

#[derive(Debug, Clone, Copy)]
pub struct DecodedOp {
    pub op: Op,
    pub mode: AddrMode,
}

pub fn decode_page1(opcode: u8) -> DecodedOp {
    use AddrMode::*;
    use Op::*;

    let (op, mode) = match opcode {
        // 0x00 - 0x0F: Direct RMW / JMP
        0x00 | 0x01 => (NegM, Direct),
        0x03 => (ComM, Direct),
        0x04 | 0x05 => (LsrM, Direct),
        0x06 => (RorM, Direct),
        0x07 => (AsrM, Direct),
        0x08 => (AslM, Direct),
        0x09 => (RolM, Direct),
        0x0A | 0x0B => (DecM, Direct),
        0x0C => (IncM, Direct),
        0x0D => (TstM, Direct),
        0x0E => (Jmp, Direct),
        0x0F => (ClrM, Direct),

        // 0x10 - 0x1F: Misc
        0x12 => (Nop, Inherent),
        0x13 => (Sync, Inherent),
        0x16 => (LBcc(0x0), Relative16),
        0x17 => (LBsr, Relative16),
        0x19 => (Daa, Inherent),
        0x1A => (Orcc, Immediate8),
        0x1C => (Andcc, Immediate8),
        0x1D => (Sex, Inherent),
        0x1E => (Exg, Immediate8),
        0x1F => (Tfr, Immediate8),

        // 0x20 - 0x2F: 8-bit branches
        0x20..=0x2F => (Bcc(opcode & 0x0F), Relative8),

        // 0x30 - 0x3F: LEA, Stack, Misc
        0x30 => (LeaX, Indexed),
        0x31 => (LeaY, Indexed),
        0x32 => (LeaS, Indexed),
        0x33 => (LeaU, Indexed),
        0x34 => (PshS, Immediate8),
        0x35 => (PulS, Immediate8),
        0x36 => (PshU, Immediate8),
        0x37 => (PulU, Immediate8),
        0x39 => (Rts, Inherent),
        0x3A => (Abx, Inherent),
        0x3B => (Rti, Inherent),
        0x3C => (Cwai, Immediate8),
        0x3D => (Mul, Inherent),
        0x3F => (Swi, Inherent),

        // 0x40 - 0x4F: A inherent
        0x40 | 0x41 => (NegA, Inherent),
        0x43 => (ComA, Inherent),
        0x44 | 0x45 => (LsrA, Inherent),
        0x46 => (RorA, Inherent),
        0x47 => (AsrA, Inherent),
        0x48 => (AslA, Inherent),
        0x49 => (RolA, Inherent),
        0x4A | 0x4B => (DecA, Inherent),
        0x4C => (IncA, Inherent),
        0x4D => (TstA, Inherent),
        0x4F => (ClrA, Inherent),

        // 0x50 - 0x5F: B inherent
        0x50 | 0x51 => (NegB, Inherent),
        0x53 => (ComB, Inherent),
        0x54 | 0x55 => (LsrB, Inherent),
        0x56 => (RorB, Inherent),
        0x57 => (AsrB, Inherent),
        0x58 => (AslB, Inherent),
        0x59 => (RolB, Inherent),
        0x5A | 0x5B => (DecB, Inherent),
        0x5C => (IncB, Inherent),
        0x5D => (TstB, Inherent),
        0x5F => (ClrB, Inherent),

        // 0x60 - 0x6F: Indexed RMW / JMP
        0x60 | 0x61 => (NegM, Indexed),
        0x63 => (ComM, Indexed),
        0x64 | 0x65 => (LsrM, Indexed),
        0x66 => (RorM, Indexed),
        0x67 => (AsrM, Indexed),
        0x68 => (AslM, Indexed),
        0x69 => (RolM, Indexed),
        0x6A | 0x6B => (DecM, Indexed),
        0x6C => (IncM, Indexed),
        0x6D => (TstM, Indexed),
        0x6E => (Jmp, Indexed),
        0x6F => (ClrM, Indexed),

        // 0x70 - 0x7F: Extended RMW / JMP
        0x70 | 0x71 => (NegM, Extended),
        0x73 => (ComM, Extended),
        0x74 | 0x75 => (LsrM, Extended),
        0x76 => (RorM, Extended),
        0x77 => (AsrM, Extended),
        0x78 => (AslM, Extended),
        0x79 => (RolM, Extended),
        0x7A | 0x7B => (DecM, Extended),
        0x7C => (IncM, Extended),
        0x7D => (TstM, Extended),
        0x7E => (Jmp, Extended),
        0x7F => (ClrM, Extended),

        // 0x80 - 0xBF: A / D / X
        0x80 => (SubA, Immediate8),
        0x81 => (CmpA, Immediate8),
        0x82 => (SbcA, Immediate8),
        0x83 => (SubD, Immediate16),
        0x84 => (AndA, Immediate8),
        0x85 => (BitA, Immediate8),
        0x86 => (LdA, Immediate8),
        0x88 => (EorA, Immediate8),
        0x89 => (AdcA, Immediate8),
        0x8A => (OrA, Immediate8),
        0x8B => (AddA, Immediate8),
        0x8C => (CmpX, Immediate16),
        0x8D => (Bsr, Relative8),
        0x8E => (LdX, Immediate16),

        0x90..=0xBF => {
            let mode = match (opcode >> 4) & 0x0F {
                0x9 => Direct,
                0xA => Indexed,
                _ => Extended,
            };
            let op = match opcode & 0x0F {
                0x0 => SubA,
                0x1 => CmpA,
                0x2 => SbcA,
                0x3 => SubD,
                0x4 => AndA,
                0x5 => BitA,
                0x6 => LdA,
                0x7 => StA,
                0x8 => EorA,
                0x9 => AdcA,
                0xA => OrA,
                0xB => AddA,
                0xC => CmpX,
                0xD => Jsr,
                0xE => LdX,
                0xF => StX,
                _ => Illegal,
            };
            (op, mode)
        }

        // 0xC0 - 0xFF: B / D / U
        0xC0 => (SubB, Immediate8),
        0xC1 => (CmpB, Immediate8),
        0xC2 => (SbcB, Immediate8),
        0xC3 => (AddD, Immediate16),
        0xC4 => (AndB, Immediate8),
        0xC5 => (BitB, Immediate8),
        0xC6 => (LdB, Immediate8),
        0xC8 => (EorB, Immediate8),
        0xC9 => (AdcB, Immediate8),
        0xCA => (OrB, Immediate8),
        0xCB => (AddB, Immediate8),
        0xCC => (LdD, Immediate16),
        0xCE => (LdU, Immediate16),

        0xD0..=0xFF => {
            let mode = match (opcode >> 4) & 0x0F {
                0xD => Direct,
                0xE => Indexed,
                _ => Extended,
            };
            let op = match opcode & 0x0F {
                0x0 => SubB,
                0x1 => CmpB,
                0x2 => SbcB,
                0x3 => AddD,
                0x4 => AndB,
                0x5 => BitB,
                0x6 => LdB,
                0x7 => StB,
                0x8 => EorB,
                0x9 => AdcB,
                0xA => OrB,
                0xB => AddB,
                0xC => LdD,
                0xD => StD,
                0xE => LdU,
                0xF => StU,
                _ => Illegal,
            };
            (op, mode)
        }

        _ => (Illegal, Inherent),
    };

    DecodedOp { op, mode }
}

pub fn decode_page2(opcode: u8) -> DecodedOp {
    use AddrMode::*;
    use Op::*;

    let (op, mode) = match opcode {
        0x21..=0x2F => (LBcc(opcode & 0x0F), Relative16),
        0x3F => (Swi2, Inherent),
        0x83 => (CmpD, Immediate16),
        0x8C => (CmpY, Immediate16),
        0x8E => (LdY, Immediate16),
        0x93 => (CmpD, Direct),
        0x9C => (CmpY, Direct),
        0x9E => (LdY, Direct),
        0x9F => (StY, Direct),
        0xA3 => (CmpD, Indexed),
        0xAC => (CmpY, Indexed),
        0xAE => (LdY, Indexed),
        0xAF => (StY, Indexed),
        0xB3 => (CmpD, Extended),
        0xBC => (CmpY, Extended),
        0xBE => (LdY, Extended),
        0xBF => (StY, Extended),
        0xCE => (LdS, Immediate16),
        0xDE => (LdS, Direct),
        0xDF => (StS, Direct),
        0xEE => (LdS, Indexed),
        0xEF => (StS, Indexed),
        0xFE => (LdS, Extended),
        0xFF => (StS, Extended),
        _ => (Illegal, Inherent),
    };

    DecodedOp { op, mode }
}

pub fn decode_page3(opcode: u8) -> DecodedOp {
    use AddrMode::*;
    use Op::*;

    let (op, mode) = match opcode {
        0x3F => (Swi3, Inherent),
        0x83 => (CmpU, Immediate16),
        0x8C => (CmpS, Immediate16),
        0x93 => (CmpU, Direct),
        0x9C => (CmpS, Direct),
        0xA3 => (CmpU, Indexed),
        0xAC => (CmpS, Indexed),
        0xB3 => (CmpU, Extended),
        0xBC => (CmpS, Extended),
        _ => (Illegal, Inherent),
    };

    DecodedOp { op, mode }
}
