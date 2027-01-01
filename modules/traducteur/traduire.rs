//! Traduire en C les fonctions qu'a retrouvées l'Analyseur, une instruction après l'autre.
//!
//! Chaque fonction de la console devient une fonction C qui travaille sur l'état de la console :
//! `Console`, dans `modele.h`, qui dit aussi ce que fait chaque instruction. Un appel devient un
//! appel, un saut devient un `goto`. Ce qui est propre à ce processeur est respecté :
//!
//! - l'instruction qui suit un saut s'exécute avant lui, après son test ;
//! - une valeur lue en mémoire n'arrive qu'après l'instruction suivante.
//!
//! Une instruction que le programme réécrit en marche se relit en mémoire à chaque passage.
use crate::analyse::{Fonction, Vue};
use crate::mips::*;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fmt::Write;

/// Combien d'octets de code pour une pièce : assez peu pour que clang n'y passe pas trop longtemps.
/// Elles se coupent à des adresses fixes : une fonction de plus ne change que la sienne.
const PIECE: u32 = 0x8000;
/// Ce qu'il y a en tête d'une pièce traduite : c'est à cela qu'on reconnaît les siennes.
pub const MARQUE: &str = "/* Écrit par le Traducteur PS1.";

#[derive(Default)]
pub struct Bilan {
    pub fonctions: usize,
    pub instructions: usize,
    pub lignes: usize,
    /// Les valeurs lues trop tôt, et rendues comme sur la console.
    pub retards: usize,
    /// Ce que le programme réécrit et qui ne porte pas de nombre : sans doute des données prises
    /// pour du code.
    pub reecrites: BTreeSet<u32>,
    /// Ce qui n'a pas pu l'être : où, et quoi.
    pub manques: Vec<String>,
}

/// Une pièce : son nom, et son texte.
pub struct Piece {
    pub nom: String,
    pub texte: String,
}

/// Traduit tout un morceau. `nom` : le début du nom de ses pièces. À partir de `recouvert`, un autre
/// morceau peut prendre la place de celui-ci : on n'y appelle rien directement.
pub fn morceau(v: Vue, nom: &str, recouvert: u32, reecrites: &HashSet<u32>, b: &mut Bilan) -> Vec<Piece> {
    // Du remplissage jusqu'au bout n'est pas une fonction : la place d'un morceau à venir
    let vide = |f: &Fonction| f.corps.iter().all(|a| v.lire(*a).is_some_and(|i| i.mot == NOP));
    let fonctions: Vec<&Fonction> = v.ici.fonctions.iter().filter(|f| !vide(f)).collect();
    let numero = |f: &Fonction| (f.debut - v.ici.base.unwrap_or(0)) / PIECE + 1;
    let lots = fonctions.chunk_by(|f, g| numero(f) == numero(g));
    lots.map(|lot| {
        let p = format!("{nom}_{:02}", numero(lot[0]));
        Piece { texte: piece(v, &p, recouvert, reecrites, lot, b), nom: p }
    })
    .collect()
}

fn piece(v: Vue, nom: &str, recouvert: u32, reecrites: &HashSet<u32>, lot: &[&Fonction], b: &mut Bilan) -> String {
    let ici: HashSet<u32> = lot.iter().map(|f| f.debut).filter(|a| *a < recouvert).collect();
    let mut t = format!("{MARQUE} Vient de {} */\n#include \"../commun.h\"\n\n", v.ici.nom.replace("*/", ""));
    for f in lot {
        let _ = writeln!(t, "static void f_{:08x}(Console *c);", f.debut);
    }
    for f in lot {
        t.push_str(&Ecriture::neuve(v, f, &ici, reecrites).fonction(b));
    }
    t.push_str("\nstatic const Traduite FONCTIONS[] = {\n");
    for f in lot {
        let _ = writeln!(t, "    {{ 0x{0:08x}u, f_{0:08x} }},", f.debut);
    }
    let _ = write!(t, "}};\nstatic const Code CODE = {{ FONCTIONS, {} }};\nstatic const ReflowPiece PIECE = {{ REFLOW_CONTRAT, sizeof PIECE, REFLOW_T(\"{nom}\"), &CODE }};\nconst ReflowPiece *reflow_piece(void) {{ return &PIECE; }}\n", lot.len());
    b.fonctions += lot.len();
    b.lignes += t.lines().count();
    t
}

struct Ecriture<'a> {
    v: Vue<'a>,
    f: &'a Fonction,
    /// Les fonctions de la même pièce : on les appelle directement.
    ici: &'a HashSet<u32>,
    /// Les instructions que le programme réécrit en marche.
    reecrites: &'a HashSet<u32>,
    /// Les instructions où passe le programme, sans celles qui ne sont que le créneau d'un saut.
    flux: BTreeSet<u32>,
    /// Où mène au moins un `goto`.
    buts: BTreeSet<u32>,
    /// Le texte de chaque instruction.
    lignes: BTreeMap<u32, String>,
    /// Les instructions qui voient encore l'ancienne valeur d'un registre.
    vieux: BTreeMap<u32, u8>,
    /// Les chemins qui sortent de ce qu'a suivi l'Analyseur : d'où, et vers où.
    coupes: BTreeSet<(u32, u32)>,
}

/// Le nom de la variable qui garde cette ancienne valeur. Deux de suite ne se gênent pas.
fn avant(a: u32) -> &'static str {
    if a & 4 == 0 { "avant0" } else { "avant1" }
}

impl<'a> Ecriture<'a> {
    fn neuve(v: Vue<'a>, f: &'a Fonction, ici: &'a HashSet<u32>, reecrites: &'a HashSet<u32>) -> Ecriture<'a> {
        let mut flux = BTreeSet::new();
        for a in &f.corps {
            let creneau = a.checked_sub(4).is_some_and(|p| flux.contains(&p) && v.lire(p).is_some_and(|i| i.suite(p) != Suite::Suivante));
            if !creneau || f.reperes.contains(a) || *a == f.debut {
                flux.insert(*a);
            }
        }
        Ecriture { v, f, ici, reecrites, flux, buts: BTreeSet::new(), lignes: BTreeMap::new(), vieux: BTreeMap::new(), coupes: BTreeSet::new() }
    }

    fn fonction(mut self, b: &mut Bilan) -> String {
        let flux: Vec<u32> = self.flux.iter().copied().collect();
        for (k, a) in flux.iter().enumerate() {
            let t = self.instruction(*a, flux.get(k + 1).copied(), b);
            self.lignes.insert(*a, t);
        }
        b.instructions += self.f.corps.len();
        b.manques.extend(self.coupes.iter().map(|(de, a)| format!("{de:08x} : la suite, en {a:08x}, n'est pas du code connu")));
        let mut t = format!("\n/* {} */\nstatic void f_{:08x}(Console *c) {{\n    uint32_t *const r = c->r;\n", self.f.nom.replace("*/", ""), self.f.debut);
        if !self.vieux.is_empty() {
            t.push_str("    uint32_t avant0 = 0, avant1 = 0;\n");
        }
        // Le début n'est pas toujours l'adresse la plus basse
        if flux.first() != Some(&self.f.debut) {
            self.buts.insert(self.f.debut);
            let _ = writeln!(t, "    goto L_{:08x};", self.f.debut);
        }
        for (a, l) in &self.lignes {
            if self.buts.contains(a) {
                match self.vieux.get(a) {
                    // Qui arrive d'ailleurs voit la valeur du moment
                    Some(r) => _ = writeln!(t, "    goto N_{a:08x};\nL_{a:08x}:;\n    {} = {};\nN_{a:08x}:;", avant(*a), registre(*r)),
                    None => _ = writeln!(t, "L_{a:08x}:;"),
                }
            }
            t.push_str(l);
        }
        t.push_str("}\n");
        t
    }

    /// Continue à cette adresse. `suivante` : ce qui s'écrit juste après, où il suffit de tomber.
    fn vers(&mut self, de: u32, a: u32, suivante: Option<u32>) -> String {
        if suivante == Some(a) {
            String::new()
        } else if self.flux.contains(&a) {
            self.buts.insert(a);
            let tour = if a <= de { "if (--c->tours < 0) c->pause(c); " } else { "" };
            format!("{tour}goto L_{a:08x};")
        } else {
            self.coupes.insert((de, a));
            format!("c->perdu(c, 0x{de:08x}u, 0x{a:08x}u); return;")
        }
    }

    fn appel(&self, a: u32) -> String {
        if self.ici.contains(&a) { format!("f_{a:08x}(c);") } else { format!("appeler(c, 0x{a:08x}u);") }
    }

    fn instruction(&mut self, a: u32, suivante: Option<u32>, b: &mut Bilan) -> String {
        let Some(i) = self.v.lire(a) else { return String::new() };
        let vieux = self.vieux.get(&a).copied();
        let val = |r: u8| if r != 0 && Some(r) == vieux { avant(a).to_string() } else { registre(r) };
        let suite = i.suite(a);
        let reecrites = self.reecrites;
        let vive = |a: u32, i: Instruction| reecrites.contains(&a) && i.op != Op::Inconnue;
        for (x, i) in [(a, Some(i)), (a + 4, self.v.lire(a + 4).filter(|_| suite != Suite::Suivante))] {
            if let Some(i) = i.filter(|i| vive(x, *i) && !i.a_nombre() && !matches!(i.suite(x), Suite::Branche(_))) {
                b.reecrites.insert(x);
            }
        }
        if suite == Suite::Suivante {
            let mut t = String::new();
            // La suivante lit-elle ce registre avant que la valeur n'y arrive ?
            if i.tardive() && self.flux.contains(&(a + 4)) && self.v.lire(a + 4).is_some_and(|n| n.lit(i.rt())) {
                self.vieux.insert(a + 4, i.rt());
                b.retards += 1;
                let _ = writeln!(t, "    {} = {};", avant(a + 4), registre(i.rt()));
            }
            let c = calcul(i, a, vive(a, i), &val);
            if !c.is_empty() {
                let _ = writeln!(t, "    {c}");
            }
            let s = self.vers(a, a + 4, suivante);
            if !s.is_empty() {
                let _ = writeln!(t, "    {s}");
            }
            return t;
        }
        // Le créneau, qui s'exécute de toute façon
        let creneau = match self.v.lire(a + 4).filter(|_| self.v.ici.contient(a + 4)) {
            Some(n) if n.suite(a + 4) == Suite::Suivante && n.op != Op::Inconnue => {
                let la = |x: u32| self.v.lire(x).is_some_and(|d| d.lit(n.rt()));
                if n.tardive() && matches!(suite, Suite::Branche(c) | Suite::Saut(c) if la(c)) {
                    b.manques.push(format!("{a:08x} : une valeur lue pendant un saut sert trop tôt"));
                }
                calcul(n, a + 4, vive(a + 4, n), &registre)
            }
            Some(_) => {
                b.manques.push(format!("{a:08x} : un saut dans le créneau d'un saut"));
                format!("c->perdu(c, 0x{a:08x}u, 0x{:08x}u);", a + 4)
            }
            None => String::new(),
        };
        let apres = |e: &mut Self| {
            let s = e.vers(a, a + 8, suivante);
            if s.is_empty() { s } else { format!("    {s}\n") }
        };
        let test = match i.op {
            _ if vive(a, i) && matches!(suite, Suite::Branche(_)) => format!("test_relu(c, 0x{a:08x}u, 0x{:08x}u, {}, {})", i.mot, val(i.rs()), val(i.rt())),
            Op::Beq => format!("{} == {}", val(i.rs()), val(i.rt())),
            Op::Bne => format!("{} != {}", val(i.rs()), val(i.rt())),
            Op::Blez => format!("(int32_t){} <= 0", val(i.rs())),
            Op::Bgtz => format!("(int32_t){} > 0", val(i.rs())),
            Op::Bltz | Op::Bltzal => format!("(int32_t){} < 0", val(i.rs())),
            _ => format!("(int32_t){} >= 0", val(i.rs())),
        };
        let retour = a + 8;
        match suite {
            Suite::Branche(c) => {
                let saut = self.vers(a, c, None);
                format!("    {{ const int saute = {test}; {creneau} if (saute) {{ {saut} }} }}\n{}", apres(self))
            }
            Suite::Saut(c) if self.f.reperes.contains(&c) => {
                let saut = self.vers(a, c, None);
                format!("    {creneau} {saut}\n")
            }
            Suite::Saut(c) => format!("    {creneau} {} return;\n", self.appel(c)),
            Suite::Appel(c) if i.op == Op::Jal => format!("    r[ra] = 0x{retour:08x}u; {creneau} {}\n{}", self.appel(c), apres(self)),
            Suite::Appel(c) => format!("    {{ const int saute = {test}; r[ra] = 0x{retour:08x}u; {creneau} if (saute) {} }}\n{}", self.appel(c), apres(self)),
            Suite::AppelRegistre(r) => {
                let lien = if i.rd() == 0 { String::new() } else { format!("{} = 0x{retour:08x}u; ", registre(i.rd())) };
                format!("    {{ const uint32_t vers = {}; {lien}{creneau} appeler(c, vers); }}\n{}", val(r), apres(self))
            }
            Suite::SautRegistre(RA) => format!("    {creneau} return;\n"),
            Suite::SautRegistre(r) if self.v.retour(a, r, self.f.debut) => format!("    {creneau} return;\n"),
            Suite::SautRegistre(r) => {
                let debut = format!("    {{ const uint32_t vers = {}; {creneau}", val(r));
                let connue = self.v.constante(a, r, self.f.debut, 0).is_some();
                match self.v.table(a, r, self.f.debut).filter(|_| !connue) {
                    Some(t) => {
                        let t: BTreeSet<u32> = t.into_iter().collect();
                        let mut s = format!("{debut}\n      switch (vers) {{\n");
                        for c in t {
                            let _ = writeln!(s, "      case 0x{c:08x}u: {}", self.vers(a, c, None));
                        }
                        let _ = writeln!(s, "      default: c->perdu(c, 0x{a:08x}u, vers); return;\n      }} }}");
                        s
                    }
                    None => {
                        if !connue {
                            b.manques.push(format!("{a:08x} : un saut dont la destination n'est pas retrouvée"));
                        }
                        format!("{debut} appeler(c, vers); return; }}\n")
                    }
                }
            }
            Suite::Suivante => unreachable!(),
        }
    }
}

fn registre(r: u8) -> String {
    if r == 0 { "0u".into() } else { format!("r[{}]", REGISTRES[r as usize]) }
}

/// Ce que fait une instruction qui ne saute pas. `val` donne le texte d'un registre qu'elle lit ;
/// `vive` : son nombre se relit en mémoire.
fn calcul(i: Instruction, a: u32, vive: bool, val: &dyn Fn(u8) -> String) -> String {
    use Op::*;
    let (s, t) = (val(i.rs()), val(i.rt()));
    let relu = format!("nombre_relu(c, 0x{a:08x}u, 0x{:08x}u)", i.mot);
    let n = if vive { format!("(uint32_t)(int16_t){relu}") } else { format!("0x{:x}u", i.nombre() as u32) };
    let u = if vive { relu.clone() } else { format!("0x{:x}u", i.mot & 0xffff) };
    let d = i.decalage();
    let ou = || if i.nombre() == 0 && !vive { s.clone() } else if i.rs() == 0 { n.clone() } else { format!("{s} + {n}") };
    let mettre = |v: String| i.ecrit().map_or(String::new(), |r| format!("{} = {v};", registre(r)));
    // Une lecture peut agir sur un circuit, même si son résultat est jeté
    let lire = |v: String| if i.rt() == 0 { format!("(void){v};") } else { format!("{} = {v};", registre(i.rt())) };
    match i.op {
        Sll => mettre(format!("{t} << {d}")),
        Srl => mettre(format!("{t} >> {d}")),
        Sra => mettre(format!("sra({t}, {d})")),
        Sllv => mettre(format!("{t} << ({s} & 31)")),
        Srlv => mettre(format!("{t} >> ({s} & 31)")),
        Srav => mettre(format!("sra({t}, {s} & 31)")),
        Mfhi => mettre("c->hi".into()),
        Mflo => mettre("c->lo".into()),
        Mthi => format!("c->hi = {s};"),
        Mtlo => format!("c->lo = {s};"),
        Mult => format!("mult(c, {s}, {t});"),
        Multu => format!("multu(c, {s}, {t});"),
        Div => format!("divs(c, {s}, {t});"),
        Divu => format!("divu(c, {s}, {t});"),
        // Un débordement de `add` arrêterait la console ; aucun jeu n'y compte
        Add | Addu => mettre(format!("{s} + {t}")),
        Sub | Subu => mettre(format!("{s} - {t}")),
        And => mettre(format!("{s} & {t}")),
        Or => mettre(format!("{s} | {t}")),
        Xor => mettre(format!("{s} ^ {t}")),
        Nor => mettre(format!("~({s} | {t})")),
        Slt => mettre(format!("slt({s}, {t})")),
        Sltu => mettre(format!("{s} < {t}")),
        Addi | Addiu => mettre(format!("{s} + {n}")),
        Slti => mettre(format!("slt({s}, {n})")),
        Sltiu => mettre(format!("{s} < {n}")),
        Andi => mettre(format!("{s} & {u}")),
        Ori => mettre(format!("{s} | {u}")),
        Xori => mettre(format!("{s} ^ {u}")),
        Lui if vive => mettre(format!("{relu} << 16")),
        Lui => mettre(format!("0x{:x}u", i.mot << 16)),
        Lb => lire(format!("(uint32_t)(int8_t)lire8(c, {})", ou())),
        Lh => lire(format!("(uint32_t)(int16_t)lire16(c, {})", ou())),
        Lbu => lire(format!("lire8(c, {})", ou())),
        Lhu => lire(format!("lire16(c, {})", ou())),
        Lw => lire(format!("lire32(c, {})", ou())),
        Lwl => lire(format!("lwl(c, {}, {t})", ou())),
        Lwr => lire(format!("lwr(c, {}, {t})", ou())),
        Sb => format!("ecrire8(c, {}, {t});", ou()),
        Sh => format!("ecrire16(c, {}, {t});", ou()),
        Sw => format!("ecrire32(c, {}, {t});", ou()),
        Swl => format!("swl(c, {}, {t});", ou()),
        Swr => format!("swr(c, {}, {t});", ou()),
        Syscall => "c->systeme(c);".into(),
        Break => format!("c->rupture(c, 0x{a:08x}u, 0x{:x}u);", i.mot >> 6 & 0xfffff),
        Mfc0 => mettre(format!("c->cop0[{}]", i.rd())),
        Mtc0 => format!("c->cop0[{}] = {t};", i.rd()),
        Rfe => "rfe(c);".into(),
        Mfc2 => mettre(format!("gte_lire(c, {})", i.rd())),
        Cfc2 => mettre(format!("gte_reglage(c, {})", i.rd())),
        Mtc2 => format!("gte_ecrire(c, {}, {t});", i.rd()),
        Ctc2 => format!("c->gc[{}] = {t};", i.rd()),
        Lwc2 => format!("gte_ecrire(c, {}, lire32(c, {}));", i.rt(), ou()),
        Swc2 => format!("ecrire32(c, {}, gte_lire(c, {}));", ou(), i.rt()),
        Gte => format!("c->gte(c, 0x{:08x}u);", i.mot),
        _ => format!("c->perdu(c, 0x{a:08x}u, 0x{a:08x}u);"),
    }
}
