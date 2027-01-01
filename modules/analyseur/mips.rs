//! Les instructions du processeur de la PlayStation, un MIPS R3000A, et de son coprocesseur de
//! calcul 3D, le GTE. Ce fichier ne dépend de rien : un traducteur peut le reprendre tel quel.
#![allow(dead_code)]

pub const REGISTRES: [&str; 32] = [
    "zero", "at", "v0", "v1", "a0", "a1", "a2", "a3", "t0", "t1", "t2", "t3", "t4", "t5", "t6", "t7", "s0", "s1", "s2", "s3", "s4", "s5", "s6", "s7", "t8", "t9", "k0", "k1", "gp", "sp", "fp", "ra",
];
/// Les données du GTE, puis ses réglages.
const GTE_DONNEES: [&str; 32] = [
    "VXY0", "VZ0", "VXY1", "VZ1", "VXY2", "VZ2", "RGBC", "OTZ", "IR0", "IR1", "IR2", "IR3", "SXY0", "SXY1", "SXY2", "SXYP", "SZ0", "SZ1", "SZ2", "SZ3", "RGB0", "RGB1", "RGB2", "RES1", "MAC0", "MAC1", "MAC2", "MAC3", "IRGB", "ORGB", "LZCS", "LZCR",
];
const GTE_REGLAGES: [&str; 32] = [
    "R11R12", "R13R21", "R22R23", "R31R32", "R33", "TRX", "TRY", "TRZ", "L11L12", "L13L21", "L22L23", "L31L32", "L33", "RBK", "GBK", "BBK", "LR1LR2", "LR3LG1", "LG2LG3", "LB1LB2", "LB3", "RFC", "GFC", "BFC", "OFX", "OFY", "H", "DQA", "DQB", "ZSF3", "ZSF4", "FLAG",
];

pub const NOP: u32 = 0;
pub const JR_RA: u32 = 0x03e0_0008;
pub const V0: u8 = 2;
pub const A0: u8 = 4;
pub const T1: u8 = 9;
pub const SP: u8 = 29;
pub const RA: u8 = 31;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Op {
    // Décalages
    Sll, Srl, Sra, Sllv, Srlv, Srav,
    // Sauts
    J, Jal, Jr, Jalr, Beq, Bne, Blez, Bgtz, Bltz, Bgez, Bltzal, Bgezal,
    Syscall, Break,
    // Multiplier et diviser
    Mfhi, Mthi, Mflo, Mtlo, Mult, Multu, Div, Divu,
    // Calculer
    Add, Addu, Sub, Subu, And, Or, Xor, Nor, Slt, Sltu,
    Addi, Addiu, Slti, Sltiu, Andi, Ori, Xori, Lui,
    // Lire et écrire la mémoire
    Lb, Lh, Lwl, Lw, Lbu, Lhu, Lwr, Sb, Sh, Swl, Sw, Swr,
    // Le système, puis le GTE
    Mfc0, Mtc0, Rfe,
    Mfc2, Cfc2, Mtc2, Ctc2, Lwc2, Swc2, Gte,
    Inconnue,
}

/// Où va le programme après une instruction. L'instruction qui suit un saut, son « créneau »,
/// s'exécute toujours avant qu'il n'ait lieu.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Suite {
    Suivante,
    /// Peut-être là, sinon tout droit.
    Branche(u32),
    Saut(u32),
    Appel(u32),
    /// À l'adresse que contient ce registre.
    SautRegistre(u8),
    AppelRegistre(u8),
}

#[derive(Clone, Copy)]
pub struct Instruction {
    pub op: Op,
    pub mot: u32,
}

impl Instruction {
    pub fn rs(self) -> u8 {
        (self.mot >> 21 & 31) as u8
    }
    pub fn rt(self) -> u8 {
        (self.mot >> 16 & 31) as u8
    }
    pub fn rd(self) -> u8 {
        (self.mot >> 11 & 31) as u8
    }
    pub fn decalage(self) -> u32 {
        self.mot >> 6 & 31
    }
    /// Le nombre de 16 bits, avec son signe.
    pub fn nombre(self) -> i32 {
        self.mot as u16 as i16 as i32
    }

    pub fn decoder(mot: u32) -> Instruction {
        use Op::*;
        let (rs, rt) = (mot >> 21 & 31, mot >> 16 & 31);
        let op = match mot >> 26 {
            0 => match mot & 63 {
                0 => Sll, 2 => Srl, 3 => Sra, 4 => Sllv, 6 => Srlv, 7 => Srav,
                8 => Jr, 9 => Jalr, 12 => Syscall, 13 => Break,
                16 => Mfhi, 17 => Mthi, 18 => Mflo, 19 => Mtlo,
                24 => Mult, 25 => Multu, 26 => Div, 27 => Divu,
                32 => Add, 33 => Addu, 34 => Sub, 35 => Subu, 36 => And, 37 => Or, 38 => Xor, 39 => Nor, 42 => Slt, 43 => Sltu,
                _ => Inconnue,
            },
            1 => match rt {
                0 => Bltz, 1 => Bgez, 16 => Bltzal, 17 => Bgezal,
                _ => Inconnue,
            },
            2 => J, 3 => Jal, 4 => Beq, 5 => Bne, 6 => Blez, 7 => Bgtz,
            8 => Addi, 9 => Addiu, 10 => Slti, 11 => Sltiu, 12 => Andi, 13 => Ori, 14 => Xori, 15 => Lui,
            16 => match rs {
                0 => Mfc0, 4 => Mtc0,
                16 if mot & 63 == 16 => Rfe,
                _ => Inconnue,
            },
            18 => match rs {
                0 => Mfc2, 2 => Cfc2, 4 => Mtc2, 6 => Ctc2,
                16.. => Gte,
                _ => Inconnue,
            },
            32 => Lb, 33 => Lh, 34 => Lwl, 35 => Lw, 36 => Lbu, 37 => Lhu, 38 => Lwr,
            40 => Sb, 41 => Sh, 42 => Swl, 43 => Sw, 46 => Swr,
            50 => Lwc2, 58 => Swc2,
            _ => Inconnue,
        };
        // Un vrai compilateur laisse à zéro les champs inutiles : sinon, ce sont des données
        let inutile = match op {
            Sll | Srl | Sra | Mfc0 | Mtc0 | Mfc2 | Cfc2 | Mtc2 | Ctc2 if mot >> 26 != 0 => 0x7ff,
            Sll | Srl | Sra => 31 << 21,
            Sllv | Srlv | Srav | Add | Addu | Sub | Subu | And | Or | Xor | Nor | Slt | Sltu => 31 << 6,
            Jr | Mthi | Mtlo => 0x7fff << 6,
            Jalr => 31 << 16 | 31 << 6,
            Mfhi | Mflo => 0x3ff << 16 | 31 << 6,
            Mult | Multu | Div | Divu => 0x3ff << 6,
            Blez | Bgtz => 31 << 16,
            Lui => 31 << 21,
            _ => 0,
        };
        let op = if mot & inutile != 0 { Inconnue } else { op };
        Instruction { op, mot }
    }

    pub fn suite(self, adresse: u32) -> Suite {
        use Op::*;
        let proche = adresse.wrapping_add(4).wrapping_add((self.nombre() << 2) as u32);
        let loin = adresse.wrapping_add(4) & 0xf000_0000 | (self.mot & 0x03ff_ffff) << 2;
        match self.op {
            J => Suite::Saut(loin),
            Jal => Suite::Appel(loin),
            Jr => Suite::SautRegistre(self.rs()),
            Jalr => Suite::AppelRegistre(self.rs()),
            Bltzal | Bgezal => Suite::Appel(proche),
            // Toujours vrai
            Beq if self.rs() == self.rt() => Suite::Saut(proche),
            Blez | Bgez if self.rs() == 0 => Suite::Saut(proche),
            Beq | Bne | Blez | Bgtz | Bltz | Bgez => Suite::Branche(proche),
            _ => Suite::Suivante,
        }
    }

    /// Lit-elle ou écrit-elle la mémoire, à l'adresse `rs` + `nombre` ?
    pub fn memoire(self) -> bool {
        use Op::*;
        matches!(self.op, Lb | Lh | Lwl | Lw | Lbu | Lhu | Lwr | Sb | Sh | Swl | Sw | Swr | Lwc2 | Swc2)
    }

    /// Le registre qu'elle change, s'il y en a un.
    pub fn ecrit(self) -> Option<u8> {
        use Op::*;
        let r = match self.op {
            Sll | Srl | Sra | Sllv | Srlv | Srav | Mfhi | Mflo | Add | Addu | Sub | Subu | And | Or | Xor | Nor | Slt | Sltu | Jalr => self.rd(),
            Addi | Addiu | Slti | Sltiu | Andi | Ori | Xori | Lui | Lb | Lh | Lwl | Lw | Lbu | Lhu | Lwr | Mfc0 | Mfc2 | Cfc2 => self.rt(),
            Jal | Bltzal | Bgezal => RA,
            _ => 0,
        };
        Some(r).filter(|r| *r != 0)
    }

    /// A-t-elle besoin de ce registre ?
    pub fn lit(self, r: u8) -> bool {
        use Op::*;
        let (s, t) = match self.op {
            Sll | Srl | Sra | Mtc0 | Mtc2 | Ctc2 => (false, true),
            Lui | J | Jal | Syscall | Break | Mfhi | Mflo | Mfc0 | Rfe | Mfc2 | Cfc2 | Gte | Inconnue => (false, false),
            Sllv | Srlv | Srav | Mult | Multu | Div | Divu | Add | Addu | Sub | Subu | And | Or | Xor | Nor | Slt | Sltu | Beq | Bne => (true, true),
            Lwl | Lwr | Sb | Sh | Swl | Sw | Swr => (true, true),
            _ => (true, false),
        };
        r != 0 && (s && self.rs() == r || t && self.rt() == r)
    }

    /// Son résultat n'arrive-t-il dans le registre qu'après l'instruction suivante, qui voit encore
    /// l'ancienne valeur ?
    pub fn tardive(self) -> bool {
        use Op::*;
        self.rt() != 0 && matches!(self.op, Lb | Lh | Lw | Lbu | Lhu | Mfc0 | Mfc2 | Cfc2)
    }

    /// Porte-t-elle un nombre : une valeur, ou un décalage d'adresse ?
    pub fn a_nombre(self) -> bool {
        use Op::*;
        matches!(self.op, Addi | Addiu | Slti | Sltiu | Andi | Ori | Xori | Lui | Lb | Lh | Lw | Lbu | Lhu | Lwl | Lwr | Sb | Sh | Sw | Swl | Swr | Lwc2 | Swc2)
    }

    /// Réserve-t-elle de la place sur la pile, comme au début de la plupart des fonctions ?
    pub fn prologue(self) -> bool {
        matches!(self.op, Op::Addiu | Op::Addi) && self.rs() == SP && self.rt() == SP && self.nombre() < 0
    }

    /// L'instruction en toutes lettres, avec les raccourcis habituels : `li`, `move`, `b`.
    pub fn texte(self, adresse: u32) -> String {
        use Op::*;
        let nom = format!("{:?}", self.op).to_lowercase();
        let (s, t, d) = (REGISTRES[self.rs() as usize], REGISTRES[self.rt() as usize], REGISTRES[self.rd() as usize]);
        let n = hexa(self.nombre());
        let u = self.mot as u16;
        let (nom, reste) = match self.op {
            Sll if self.mot == NOP => return "nop".into(),
            Sll | Srl | Sra => (nom, format!("{d}, {t}, {}", self.decalage())),
            Sllv | Srlv | Srav => (nom, format!("{d}, {t}, {s}")),
            J | Jal | Beq | Bne | Blez | Bgtz | Bltz | Bgez | Bltzal | Bgezal => {
                let (Suite::Saut(c) | Suite::Appel(c) | Suite::Branche(c)) = self.suite(adresse) else { unreachable!() };
                match self.op {
                    J | Jal => (nom, format!("{c:08x}")),
                    Beq | Blez | Bgez if matches!(self.suite(adresse), Suite::Saut(_)) => ("b".into(), format!("{c:08x}")),
                    Beq | Bne => (nom, format!("{s}, {t}, {c:08x}")),
                    _ => (nom, format!("{s}, {c:08x}")),
                }
            }
            Jr | Mthi | Mtlo => (nom, s.into()),
            Jalr if self.rd() == RA => (nom, s.into()),
            Jalr => (nom, format!("{d}, {s}")),
            Syscall | Break => (nom, String::new()),
            Mfhi | Mflo => (nom, d.into()),
            Mult | Multu | Div | Divu => (nom, format!("{s}, {t}")),
            Addu | Or if self.rt() == 0 => ("move".into(), format!("{d}, {s}")),
            Add | Addu | Sub | Subu | And | Or | Xor | Nor | Slt | Sltu => (nom, format!("{d}, {s}, {t}")),
            Addiu if self.rs() == 0 => ("li".into(), format!("{t}, {n}")),
            Ori if self.rs() == 0 => ("li".into(), format!("{t}, 0x{u:x}")),
            Addi | Addiu | Slti | Sltiu => (nom, format!("{t}, {s}, {n}")),
            Andi | Ori | Xori => (nom, format!("{t}, {s}, 0x{u:x}")),
            Lui => (nom, format!("{t}, 0x{u:x}")),
            Lwc2 | Swc2 => (nom, format!("{}, {n}({s})", GTE_DONNEES[self.rt() as usize])),
            _ if self.memoire() => (nom, format!("{t}, {n}({s})")),
            Mfc0 | Mtc0 => (nom, format!("{t}, c0r{}", self.rd())),
            Mfc2 | Mtc2 => (nom, format!("{t}, {}", GTE_DONNEES[self.rd() as usize])),
            Cfc2 | Ctc2 => (nom, format!("{t}, {}", GTE_REGLAGES[self.rd() as usize])),
            Gte => (calcul(self.mot & 63).into(), format!("0x{:x}", self.mot & 0x01ff_ffff)),
            _ => (nom, String::new()),
        };
        if self.op == Inconnue {
            return format!(".word  0x{:08x}", self.mot);
        }
        format!("{nom:<6} {reste}").trim_end().to_string()
    }
}

fn hexa(n: i32) -> String {
    match n {
        -9..=9 => n.to_string(),
        n if n < 0 => format!("-0x{:x}", -n),
        n => format!("0x{n:x}"),
    }
}

/// Le nom d'un calcul du GTE.
fn calcul(n: u32) -> &'static str {
    match n {
        0x01 => "RTPS", 0x06 => "NCLIP", 0x0c => "OP", 0x10 => "DPCS", 0x11 => "INTPL", 0x12 => "MVMVA",
        0x13 => "NCDS", 0x14 => "CDP", 0x16 => "NCDT", 0x1b => "NCCS", 0x1c => "CC", 0x1e => "NCS",
        0x20 => "NCT", 0x28 => "SQR", 0x29 => "DCPL", 0x2a => "DPCT", 0x2d => "AVSZ3", 0x2e => "AVSZ4",
        0x30 => "RTPT", 0x3d => "GPF", 0x3e => "GPL", 0x3f => "NCCT",
        _ => "gte?",
    }
}
