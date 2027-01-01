//! Retrouver les fonctions d'un programme de PlayStation.
//!
//! On part de l'entrée du programme et on suit tous ses chemins : branches, appels, tables de
//! sauts. Ce qui n'est appelé que par une adresse gardée en mémoire se retrouve ensuite, par ces
//! adresses, puis en cherchant les débuts de fonction restés de côté. Le résultat est donc une
//! bonne estimation, pas une certitude. Le module `traducteur` s'en sert aussi.
#![allow(dead_code)]
use crate::disque::{Disque, Fichier};
use crate::mips::*;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

/// La mémoire de la console : 2 Mo, vus à partir de 80000000.
const MEMOIRE: u32 = 0x8000_0000;
const TAILLE_MEMOIRE: u32 = 0x20_0000;
/// Ce qu'il faut de fonctions dans un fichier pour y voir du code.
const SEUIL: usize = 5;

/// Les circuits de la console à qui une fonction parle directement.
const CIRCUITS: [&str; 8] = ["manettes", "interruptions", "DMA", "minuteries", "CD", "GPU", "MDEC", "SPU"];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Origine {
    Entree,
    Appel,
    /// Trouvée par une adresse gardée en mémoire.
    Adresse,
    /// Trouvée à la suite d'une autre : personne ne l'appelle, ou on ne sait pas qui.
    Reste,
}

pub struct Fonction {
    pub debut: u32,
    pub nom: String,
    pub origine: Origine,
    /// L'adresse de ses instructions, dans l'ordre.
    pub corps: Vec<u32>,
    pub appels: Vec<u32>,
    /// Où elle appelle une adresse calculée en cours de route.
    pub indirects: BTreeSet<u32>,
    /// Ses sauts dont on n'a pas retrouvé les destinations.
    pub perdus: BTreeSet<u32>,
    /// Ses calculs confiés au GTE.
    pub gte: usize,
    /// Les adresses qu'elle prépare et où une fonction peut commencer : elle la confie à une autre.
    confiees: BTreeSet<u32>,
    circuits: u8,
    /// Où arrivent ses branches.
    pub reperes: BTreeSet<u32>,
}

impl Fonction {
    pub fn octets(&self) -> u64 {
        self.corps.len() as u64 * 4
    }

    /// Les circuits à qui elle parle : « GPU, DMA, GTE ».
    pub fn circuits(&self) -> String {
        let mut v: Vec<&str> = CIRCUITS.iter().enumerate().filter(|(i, _)| self.circuits >> i & 1 != 0).map(|(_, n)| *n).collect();
        if self.gte > 0 {
            v.push("GTE");
        }
        v.join(", ")
    }
}

/// Du code qui se charge d'un bloc : l'exécutable, ou un morceau chargé en cours de route.
pub struct Morceau {
    pub nom: String,
    /// Où il se place en mémoire ; rien, si on ne l'a pas retrouvé.
    pub base: Option<u32>,
    pub octets: Vec<u8>,
    entree: Option<u32>,
    pub fonctions: Vec<Fonction>,
    /// Les sources des bibliothèques de Sony dont il porte la marque.
    pub sony: Vec<String>,
}

impl Morceau {
    fn neuf(nom: String, base: Option<u32>, octets: Vec<u8>, entree: Option<u32>) -> Morceau {
        let sony = marques(&octets);
        Morceau { nom, base, octets, entree, fonctions: Vec::new(), sony }
    }

    pub fn contient(&self, a: u32) -> bool {
        self.base.is_some_and(|b| a >= b && a - b < self.octets.len() as u32)
    }

    fn mot(&self, a: u32) -> Option<u32> {
        if a % 4 != 0 || !self.contient(a) {
            return None;
        }
        let o = (a - self.base?) as usize;
        Some(u32::from_le_bytes(self.octets.get(o..o + 4)?.try_into().ok()?))
    }

    pub fn fonction(&self, a: u32) -> Option<&Fonction> {
        self.fonctions.binary_search_by_key(&a, |f| f.debut).ok().map(|i| &self.fonctions[i])
    }
}

/// Ce que voit un morceau : lui-même, et l'exécutable, qui est toujours là.
#[derive(Clone, Copy)]
pub struct Vue<'a> {
    pub ici: &'a Morceau,
    pub tronc: Option<&'a Morceau>,
}

impl<'a> Vue<'a> {
    fn mot(&self, a: u32) -> Option<u32> {
        self.ici.mot(a).or_else(|| self.tronc?.mot(a))
    }

    pub fn lire(&self, a: u32) -> Option<Instruction> {
        self.mot(a).map(Instruction::decoder)
    }

    pub fn fonction(&self, a: u32) -> Option<&'a Fonction> {
        self.ici.fonction(a).or_else(|| self.tronc?.fonction(a))
    }

    /// Le texte rangé à cette adresse, s'il y en a un.
    fn chaine(&self, a: u32) -> Option<String> {
        let m = if self.ici.contient(a) { self.ici } else { self.tronc.filter(|t| t.contient(a))? };
        let d = &m.octets[(a - m.base?) as usize..];
        let n = d.iter().take(60).position(|o| !(0x20..0x7f).contains(o)).unwrap_or(d.len().min(60));
        (n >= 4 && (n == 60 || d.get(n) == Some(&0) || d.get(n) == Some(&b'\n'))).then(|| String::from_utf8_lossy(&d[..n]).into_owned())
    }

    /// Une fonction peut-elle commencer là ? Elle réserve de la pile, aussitôt ou presque, ou suit la
    /// fin d'une autre.
    fn plausible(&self, a: u32) -> bool {
        if self.ici.mot(a).is_none_or(|m| m == NOP) {
            return false;
        }
        if self.lire(a).is_some_and(Instruction::prologue) || Some(a) == self.ici.base {
            return true;
        }
        self.suit_une_fin(a) || self.mene_a_la_pile(a)
    }

    /// Quelques instructions ordinaires, puis la réserve de pile ? La première fonction d'un morceau
    /// peut commencer ainsi, juste après des données.
    fn mene_a_la_pile(&self, a: u32) -> bool {
        for k in 0..8 {
            match self.lire(a + 4 * k).filter(|_| self.ici.contient(a + 4 * k)) {
                Some(i) if i.prologue() => return true,
                Some(i) if i.mot != NOP && i.op != Op::Inconnue && i.suite(a + 4 * k) == Suite::Suivante => {}
                _ => return false,
            }
        }
        false
    }

    /// Juste avant, y a-t-il un retour, son créneau, et parfois du vide ?
    fn suit_une_fin(&self, a: u32) -> bool {
        (2..6).any(|k| self.ici.mot(a.wrapping_sub(4 * k)) == Some(JR_RA) && (1..k - 1).all(|j| self.ici.mot(a - 4 * j) == Some(NOP)))
    }

    /// La valeur d'un registre juste avant cette adresse, si elle est écrite dans le programme.
    pub fn constante(&self, avant: u32, r: u8, debut: u32, fond: u8) -> Option<u32> {
        if r == 0 {
            return Some(0);
        }
        if fond > 6 {
            return None;
        }
        // Un appel peut changer ces registres-là
        let fragile = matches!(r, 1..=15 | 24 | 25 | 31);
        let mut a = avant;
        for _ in 0..48 {
            a = a.checked_sub(4).filter(|a| *a >= debut)?;
            if fragile && a > debut && self.lire(a - 4).is_some_and(|i| matches!(i.suite(a - 4), Suite::Appel(_) | Suite::AppelRegistre(_))) {
                return None;
            }
            let i = self.lire(a)?;
            if i.ecrit() != Some(r) {
                continue;
            }
            return match i.op {
                Op::Lui => Some((i.mot & 0xffff) << 16),
                Op::Addiu | Op::Addi => Some(self.constante(a, i.rs(), debut, fond + 1)?.wrapping_add(i.nombre() as u32)),
                Op::Ori => Some(self.constante(a, i.rs(), debut, fond + 1)? | i.mot & 0xffff),
                Op::Addu | Op::Or if i.rt() == 0 => self.constante(a, i.rs(), debut, fond + 1),
                _ => None,
            };
        }
        None
    }

    /// L'adresse que finit de calculer cette instruction, un `addiu` ou un `ori`. Elle est souvent
    /// dans le créneau d'un appel, qui la reçoit avant d'avoir rien changé.
    fn adresse(&self, a: u32, i: Instruction, debut: u32) -> Option<u32> {
        let haut = self.constante(a, i.rs(), debut, 0)?;
        Some(if i.op == Op::Ori { haut | i.mot & 0xffff } else { haut.wrapping_add(i.nombre() as u32) })
    }

    /// Les adresses qu'écrit cette fonction, quand elles sont connues : par elle-même, ou par une
    /// petite fonction à qui elle donne l'adresse.
    fn ecritures(&self, f: &Fonction) -> Vec<u32> {
        let range = |i: Instruction| matches!(i.op, Op::Sb | Op::Sh | Op::Sw);
        let mut v = Vec::new();
        for (a, i) in f.corps.iter().filter_map(|a| Some((*a, self.lire(*a)?))) {
            if range(i) && i.rs() != 0 {
                v.extend(self.constante(a, i.rs(), f.debut, 0).map(|b| b.wrapping_add(i.nombre() as u32)));
            } else if let Suite::Appel(g) = i.suite(a) {
                let Some(g) = self.fonction(g).filter(|g| g.corps.len() <= 32) else { continue };
                let mut ecrits = HashSet::from([SP]);
                ecrits.extend(self.lire(a + 4).and_then(|i| i.ecrit()));
                for i in g.corps.iter().filter_map(|a| self.lire(*a)) {
                    if range(i) && i.rs() != 0 && !ecrits.contains(&i.rs()) {
                        v.extend(self.constante(a, i.rs(), f.debut, 0).map(|b| b.wrapping_add(i.nombre() as u32)));
                    }
                    ecrits.extend(i.ecrit());
                }
            }
        }
        v
    }

    /// Les destinations d'un saut par une table : `lw r, table(indice)`, puis `jr r`.
    pub fn table(&self, saut: u32, r: u8, debut: u32) -> Option<Vec<u32>> {
        let avant = |de: u32, r: u8| (1..24).map(|k| de.wrapping_sub(4 * k)).take_while(|a| *a >= debut).find_map(|a| self.lire(a).filter(|i| i.ecrit() == Some(r)).map(|i| (a, i)));
        let (a, charge) = avant(saut, r).filter(|(_, i)| i.op == Op::Lw)?;
        let (b, somme) = avant(a, charge.rs()).filter(|(_, i)| i.op == Op::Addu)?;
        let base = [somme.rs(), somme.rt()].iter().filter_map(|r| self.constante(b, *r, debut, 0)).max()?.wrapping_add(charge.nombre() as u32);
        // Le programme vérifie d'habitude l'indice juste avant
        let combien = (1..32).map(|k| saut.wrapping_sub(4 * k)).take_while(|a| *a >= debut).find_map(|a| self.lire(a).filter(|i| i.op == Op::Sltiu).map(|i| i.nombre()));
        let n = combien.filter(|n| (1..=1024).contains(n)).unwrap_or(512) as u32;
        let t: Vec<u32> = (0..n).map_while(|k| self.mot(base.wrapping_add(4 * k))).take_while(|c| c % 4 == 0 && self.ici.contient(*c) && c.abs_diff(saut) < 0x1_0000).collect();
        Some(t).filter(|t| !t.is_empty())
    }

    /// Ce saut est-il un retour ? Une fonction peut garder son adresse de retour dans un autre
    /// registre que `ra`, et revenir par là.
    pub fn retour(&self, a: u32, r: u8, debut: u32) -> bool {
        let (mut garde, mut perdu) = (false, false);
        for i in (debut..a).step_by(4).filter_map(|x| self.lire(x)) {
            let copie = match i.op {
                Op::Addu | Op::Or => i.rs() == RA && i.rt() == 0 || i.rs() == 0 && i.rt() == RA,
                Op::Addiu | Op::Ori => i.rs() == RA && i.nombre() == 0,
                _ => false,
            };
            if i.ecrit() == Some(r) {
                garde = copie && !perdu;
            }
            perdu |= i.ecrit() == Some(RA) || matches!(i.op, Op::Jal | Op::Jalr | Op::Bltzal | Op::Bgezal);
        }
        garde
    }

    /// Suit tous les chemins d'une fonction.
    fn explorer(&self, debut: u32, origine: Origine, connues: &HashSet<u32>) -> Option<Fonction> {
        let (mut flux, mut corps) = (HashSet::new(), BTreeSet::new());
        let mut f = Fonction { debut, nom: String::new(), origine, corps: Vec::new(), appels: Vec::new(), indirects: BTreeSet::new(), perdus: BTreeSet::new(), gte: 0, confiees: BTreeSet::new(), circuits: 0, reperes: BTreeSet::new() };
        let (mut appels, mut bios, mut systeme) = (BTreeSet::new(), None, None);
        let mut chemins = vec![debut];
        while let Some(mut a) = chemins.pop() {
            while self.ici.contient(a) && flux.insert(a) {
                let Some(i) = self.lire(a) else { break };
                if i.op == Op::Inconnue {
                    // Des données, et non du code : ce départ ne valait rien
                    if matches!(origine, Origine::Adresse | Origine::Reste) {
                        return None;
                    }
                    break;
                }
                corps.insert(a);
                let suite = i.suite(a);
                if suite == Suite::Suivante {
                    if i.op == Op::Syscall {
                        systeme = self.constante(a, A0, debut, 0);
                    }
                    a += 4;
                    continue;
                }
                // Le créneau
                if self.ici.contient(a + 4) {
                    corps.insert(a + 4);
                }
                match suite {
                    Suite::Branche(c) => {
                        f.reperes.insert(c);
                        chemins.push(c);
                    }
                    Suite::Appel(c) => _ = appels.insert(c),
                    Suite::AppelRegistre(r) => match self.constante(a, r, debut, 0) {
                        Some(c) if c >= MEMOIRE => _ = appels.insert(c),
                        _ => _ = f.indirects.insert(a),
                    },
                    // Un saut vers une autre fonction est un appel qui ne revient pas
                    Suite::Saut(c) => {
                        if c != debut && (c < debut || connues.contains(&c) || !self.ici.contient(c)) {
                            appels.insert(c);
                        } else {
                            f.reperes.insert(c);
                            chemins.push(c);
                        }
                        break;
                    }
                    Suite::SautRegistre(RA) => break,
                    Suite::SautRegistre(r) if self.retour(a, r, debut) => break,
                    Suite::SautRegistre(r) => {
                        match self.constante(a, r, debut, 0) {
                            // Le système de la console s'appelle par trois adresses fixes
                            Some(t @ (0xa0 | 0xb0 | 0xc0)) => bios = self.constante(a + 8, T1, debut, 0).map(|n| (t, n)),
                            Some(c) if c >= MEMOIRE => _ = appels.insert(c),
                            _ => match self.table(a, r, debut) {
                                Some(t) => {
                                    f.reperes.extend(&t);
                                    chemins.extend(t);
                                }
                                None => _ = f.perdus.insert(a),
                            },
                        }
                        break;
                    }
                    Suite::Suivante => {}
                }
                a += 8;
            }
        }
        for a in &corps {
            let Some(i) = self.lire(*a) else { continue };
            f.gte += (i.op == Op::Gte) as usize;
            if matches!(i.op, Op::Addiu | Op::Ori) && i.rs() != 0 && i.rt() != SP {
                f.confiees.extend(self.adresse(*a, i, debut).filter(|c| *c >= MEMOIRE && c % 4 == 0));
            }
            if i.memoire() {
                if let Some(c) = self.constante(*a, i.rs(), debut, 0) {
                    let ou = c.wrapping_add(i.nombre() as u32);
                    // Ou bien elle lit dans une variable où se trouve le circuit
                    f.circuits |= circuit(ou) | if i.op == Op::Lw { self.mot(ou).map_or(0, circuit) } else { 0 };
                }
            }
        }
        f.nom = match (bios, systeme) {
            _ if origine == Origine::Entree => "entrée".into(),
            (Some((t, n)), _) if corps.len() <= 6 => bios_nom(t, n),
            (_, Some(1)) if corps.len() <= 6 => "EnterCriticalSection".into(),
            (_, Some(2)) if corps.len() <= 6 => "ExitCriticalSection".into(),
            _ => format!("f_{debut:08x}"),
        };
        f.corps = corps.into_iter().collect();
        f.appels = appels.into_iter().collect();
        Some(f).filter(|f| !f.corps.is_empty())
    }

    /// Le code d'une fonction, une instruction par ligne.
    pub fn listing(&self, f: &Fonction) -> String {
        /// Au-delà, la suite n'est pas montrée.
        const LIGNES: usize = 4000;
        let (mut t, mut attendue) = (String::new(), f.debut);
        for a in f.corps.iter().take(LIGNES) {
            if *a != attendue {
                t.push_str("\n…\n");
            }
            attendue = a + 4;
            let Some(i) = self.lire(*a) else { continue };
            if f.reperes.contains(a) {
                t.push_str(&format!("\n{a:08x}:\n"));
            }
            let mut l = format!("{a:08x}  {}", i.texte(*a));
            if let Some(n) = self.note(*a, i, f.debut) {
                l.push_str(&format!("   ; {n}"));
            }
            t.push_str(&l);
            t.push('\n');
        }
        if f.corps.len() > LIGNES {
            t.push_str(&format!("\n… et {} instructions.\n", f.corps.len() - LIGNES));
        }
        t
    }

    /// Ce qu'on sait dire d'une instruction : qui elle appelle, à quel circuit elle parle, quel
    /// texte elle désigne.
    fn note(&self, a: u32, i: Instruction, debut: u32) -> Option<String> {
        if let Suite::Appel(c) | Suite::Saut(c) = i.suite(a) {
            return self.fonction(c).map(|f| f.nom.clone());
        }
        let c = match i.op {
            Op::Addiu | Op::Ori if i.rs() != 0 => self.adresse(a, i, debut)?,
            _ if i.memoire() => self.constante(a, i.rs(), debut, 0)?.wrapping_add(i.nombre() as u32),
            _ => return None,
        };
        let bits = circuit(c);
        if let Some(n) = (bits != 0).then(|| CIRCUITS[bits.trailing_zeros() as usize]) {
            return Some(format!("{n}, {c:08x}"));
        }
        if c < MEMOIRE || c >= MEMOIRE + TAILLE_MEMOIRE {
            return None;
        }
        Some(match self.chaine(c).filter(|_| !i.memoire()) {
            Some(s) => format!("« {s} »"),
            None => self.fonction(c).map_or(format!("{c:08x}"), |f| f.nom.clone()),
        })
    }

    /// Toutes les fonctions du morceau. `departs` : celles que d'autres morceaux appellent ;
    /// `surs`, si ces appels sont forcément pour lui.
    fn fonctions(&self, departs: &BTreeSet<u32>, surs: bool, arret: &AtomicBool) -> Vec<Fonction> {
        let (Some(base), n) = (self.ici.base, self.ici.octets.len() / 4) else { return Vec::new() };
        let mut couvert = vec![false; n];
        let (mut connues, mut r, mut file) = (HashSet::new(), BTreeMap::new(), Vec::new());
        if let Some(e) = self.ici.entree {
            file.push((e, Origine::Entree));
        }
        file.extend(departs.iter().filter(|a| self.ici.contient(**a) && (surs || self.plausible(**a))).map(|a| (*a, Origine::Appel)));
        connues.extend(file.iter().map(|x| x.0));
        loop {
            while let Some((a, o)) = file.pop() {
                if arret.load(Relaxed) {
                    return Vec::new();
                }
                let Some(f) = self.explorer(a, o, &connues) else { continue };
                for c in &f.corps {
                    couvert[((c - base) / 4) as usize] = true;
                }
                for c in &f.appels {
                    if self.ici.contient(*c) && c % 4 == 0 && connues.insert(*c) {
                        file.push((*c, Origine::Appel));
                    }
                }
                for c in &f.confiees {
                    if self.ici.contient(*c) && !couvert[((c - base) / 4) as usize] && self.plausible(*c) && connues.insert(*c) {
                        file.push((*c, Origine::Adresse));
                    }
                }
                r.insert(a, f);
            }
            // Les adresses de fonction gardées dans les données
            for k in (0..n).filter(|k| !couvert[*k]) {
                let Some(a) = self.ici.mot(base + 4 * k as u32).filter(|a| a % 4 == 0 && self.ici.contient(*a)) else { continue };
                if !couvert[((a - base) / 4) as usize] && self.plausible(a) && connues.insert(a) {
                    file.push((a, Origine::Adresse));
                }
            }
            if !file.is_empty() {
                continue;
            }
            // Ce qui reste et suit la fin d'une fonction : personne ne l'appelle de façon lisible. Le
            // premier à la fois : il peut couvrir les suivants.
            let suivant = (0..n).filter(|k| !couvert[*k]).map(|k| base + 4 * k as u32).find(|a| self.ici.mot(*a) != Some(NOP) && self.suit_une_fin(*a) && !connues.contains(a));
            if let Some(a) = suivant {
                connues.insert(a);
                file.push((a, Origine::Reste));
                continue;
            }
            // Ce qui reste encore, et réserve de la pile
            for k in (0..n).filter(|k| !couvert[*k]) {
                let a = base + 4 * k as u32;
                if self.lire(a).is_some_and(Instruction::prologue) && connues.insert(a) {
                    file.push((a, Origine::Reste));
                }
            }
            if file.is_empty() {
                return r.into_values().collect();
            }
        }
    }
}

/// Le circuit de la console qui se trouve à cette adresse : un bit de `CIRCUITS`.
fn circuit(a: u32) -> u8 {
    match a & 0x1fff_ffff {
        0x1f80_1040..=0x1f80_105f => 1,
        0x1f80_1070..=0x1f80_1077 => 2,
        0x1f80_1080..=0x1f80_10ff => 4,
        0x1f80_1100..=0x1f80_112f => 8,
        0x1f80_1800..=0x1f80_1803 => 16,
        0x1f80_1810..=0x1f80_1817 => 32,
        0x1f80_1820..=0x1f80_1827 => 64,
        0x1f80_1c00..=0x1f80_1fff => 128,
        _ => 0,
    }
}

/// « $Id: intr.c,v 1.75… » : les bibliothèques de Sony portent le nom de leurs sources.
fn marques(d: &[u8]) -> Vec<String> {
    let mut r = Vec::new();
    for m in d.windows(5).enumerate().filter(|(_, m)| *m == b"$Id: ").map(|(i, _)| i + 5) {
        let n: String = d[m..].iter().take(30).take_while(|o| o.is_ascii_graphic() && **o != b',').map(|o| *o as char).collect();
        if n.contains('.') && !r.contains(&n) {
            r.push(n);
        }
    }
    r
}

fn mots(d: &[u8]) -> impl Iterator<Item = u32> + '_ {
    d.chunks_exact(4).map(|m| u32::from_le_bytes([m[0], m[1], m[2], m[3]]))
}

/// Un fichier qui contient du code, à en juger par ses débuts et ses fins de fonction.
fn du_code(d: &[u8]) -> bool {
    let (mut debuts, mut fins) = (0, 0);
    for m in mots(d) {
        fins += (m == JR_RA) as usize;
        debuts += Instruction::decoder(m).prologue() as usize;
    }
    debuts >= SEUIL && fins >= SEUIL
}

/// Où se place un morceau : l'adresse pour laquelle le plus de ses appels tombent sur un début de
/// fonction. Il en faut une qui se détache nettement des autres.
fn trouver_base(d: &[u8], tronc: &Morceau) -> Option<u32> {
    let (mut debuts, mut cibles) = (Vec::new(), BTreeSet::new());
    for (k, m) in mots(d).enumerate() {
        let i = Instruction::decoder(m);
        if i.prologue() {
            debuts.push(k as u32);
        }
        if i.op == Op::Jal {
            let c = MEMOIRE | (m & 0x03ff_ffff) << 2;
            if c < MEMOIRE + TAILLE_MEMOIRE && !tronc.contient(c) {
                cibles.insert((c - MEMOIRE) / 4);
            }
        }
    }
    let mut voix = vec![0u32; TAILLE_MEMOIRE as usize / 4];
    for c in &cibles {
        for k in &debuts {
            if let Some(b) = c.checked_sub(*k) {
                voix[b as usize] += 1;
            }
        }
    }
    let (b, n) = voix.iter().enumerate().max_by_key(|(_, n)| **n).map(|(b, n)| (b, *n))?;
    let autre = voix.iter().enumerate().filter(|(i, _)| *i != b).map(|(_, n)| *n).max()?;
    (n >= 4 && n >= 2 * autre).then_some(MEMOIRE + 4 * b as u32)
}

/// Un exécutable de PlayStation : 2 Ko d'en-tête, puis ce qui va en mémoire.
fn executable(nom: &str, d: &[u8]) -> Option<Morceau> {
    let n = |o: usize| d.get(o..o + 4).map(|m| u32::from_le_bytes([m[0], m[1], m[2], m[3]]));
    if d.get(..8)? != b"PS-X EXE" {
        return None;
    }
    let (entree, base, taille) = (n(16)?, n(24)?, n(28)? as usize);
    let corps = d.get(2048..)?;
    Some(Morceau::neuf(nom.into(), Some(base), corps[..taille.min(corps.len())].to_vec(), Some(entree)))
}

/// Le programme que le disque lance : celui que nomme `SYSTEM.CNF`.
fn programme(d: &Disque) -> Result<&Fichier, String> {
    let Some(c) = d.trouver("SYSTEM.CNF") else {
        return d.trouver("PSX.EXE").ok_or("ce n'est pas un disque de PlayStation : il n'a ni SYSTEM.CNF ni PSX.EXE".into());
    };
    let t = d.contenu(c)?;
    let t = String::from_utf8_lossy(&t);
    if t.contains("BOOT2") {
        return Err("c'est un disque de PlayStation 2 ; seuls ceux de la première s'analysent".into());
    }
    let l = t.lines().find_map(|l| l.trim().strip_prefix("BOOT")?.split_once('=').map(|x| x.1.trim())).ok_or("SYSTEM.CNF ne dit pas quel programme lancer")?;
    let nom = l.split(':').next_back().unwrap_or(l).split([';', ' ']).next().unwrap_or_default().trim_start_matches('\\').replace('\\', "/");
    d.trouver(&nom).ok_or(format!("le disque doit lancer « {nom} », qui n'y est pas"))
}

/// Ce qu'il y a dans tous les morceaux. Deux fonctions partagent parfois leur fin : chaque
/// instruction ne compte qu'une fois.
#[derive(Default)]
pub struct Bilan {
    pub fonctions: usize,
    pub octets: u64,
    pub indirects: usize,
    pub perdus: usize,
    pub gte: usize,
    pub sans_appelant: usize,
}

pub struct Analyse {
    /// Rien pour un exécutable seul.
    pub disque: Option<Disque>,
    /// L'exécutable, puis les morceaux chargés en cours de route.
    pub morceaux: Vec<Morceau>,
}

impl Analyse {
    pub fn vue(&self, m: usize) -> Vue<'_> {
        Vue { ici: &self.morceaux[m], tronc: self.morceaux.first().filter(|_| m > 0) }
    }

    /// Les instructions que le programme réécrit en marche, morceau par morceau : il y range une
    /// couleur ou une limite, pour ne pas avoir à la lire en mémoire à chaque passage.
    pub fn reecrites(&self) -> Vec<HashSet<u32>> {
        let corps: Vec<HashSet<u32>> = self.morceaux.iter().map(|m| m.fonctions.iter().flat_map(|f| f.corps.iter().copied()).collect()).collect();
        let mut v = vec![HashSet::new(); corps.len()];
        for (i, m) in self.morceaux.iter().enumerate() {
            for a in m.fonctions.iter().flat_map(|f| self.vue(i).ecritures(f)).map(|a| a & !3) {
                // Un morceau écrit chez lui ou dans l'exécutable, qui écrit partout
                for k in (0..corps.len()).filter(|k| (i == 0 || *k == 0 || *k == i) && corps[*k].contains(&a)) {
                    v[k].insert(a);
                }
            }
        }
        v
    }

    pub fn bilan(&self) -> Bilan {
        let mut b = Bilan::default();
        for m in &self.morceaux {
            let tout = |quoi: fn(&Fonction) -> &BTreeSet<u32>| m.fonctions.iter().flat_map(quoi).collect::<HashSet<_>>().len();
            let corps: HashSet<u32> = m.fonctions.iter().flat_map(|f| f.corps.iter().copied()).collect();
            b.fonctions += m.fonctions.len();
            b.octets += corps.len() as u64 * 4;
            b.gte += corps.iter().filter(|a| m.mot(**a).is_some_and(|x| Instruction::decoder(x).op == Op::Gte)).count();
            b.indirects += tout(|f| &f.indirects);
            b.perdus += tout(|f| &f.perdus);
            b.sans_appelant += m.fonctions.iter().filter(|f| f.origine == Origine::Reste).count();
        }
        b
    }

    /// Qui appelle cette fonction : le morceau, et la fonction.
    pub fn appelants(&self, m: usize, a: u32) -> Vec<(usize, u32)> {
        let ou = self.morceaux.iter().enumerate().filter(|(i, _)| *i == m || m == 0);
        ou.flat_map(|(i, x)| x.fonctions.iter().filter(|f| f.appels.contains(&a)).map(move |f| (i, f.debut))).collect()
    }

    pub fn faire(chemin: &std::path::Path, dire: &dyn Fn(&str), arret: &AtomicBool) -> Result<Analyse, String> {
        let nom = chemin.file_name().unwrap_or_default().to_string_lossy().into_owned();
        if chemin.extension().is_some_and(|e| ["exe", "psexe"].iter().any(|x| e.eq_ignore_ascii_case(x))) {
            let d = std::fs::read(chemin).map_err(|e| format!("ce fichier ne se lit pas : {e}"))?;
            let m = executable(&nom, &d).ok_or("ce n'est pas un exécutable de PlayStation")?;
            let mut r = Analyse { disque: None, morceaux: vec![m] };
            r.morceaux[0].fonctions = r.vue(0).fonctions(&BTreeSet::new(), true, arret);
            return Ok(r);
        }
        dire("Lecture du disque…");
        let disque = Disque::ouvrir(chemin)?;
        let p = programme(&disque)?;
        let tronc = executable(&p.nom, &disque.contenu(p)?).ok_or(format!("« {} » n'est pas un exécutable de PlayStation", p.nom))?;
        let mut morceaux = vec![tronc];
        // Du code peut se trouver dans n'importe quel fichier qui tient en mémoire
        let petits: Vec<&Fichier> = disque.fichiers.iter().filter(|f| f.nom != p.nom && (1024..=TAILLE_MEMOIRE).contains(&f.taille) && !f.nom.ends_with(".STR") && !f.nom.ends_with(".XA")).collect();
        for (i, f) in petits.iter().enumerate() {
            if arret.load(Relaxed) {
                return Err("arrêté".into());
            }
            if i % 16 == 0 {
                dire(&format!("Recherche du code : {} %", i * 100 / petits.len()));
            }
            // Un fichier illisible n'empêche pas de regarder les autres
            let Ok(d) = disque.contenu(f) else { continue };
            if let Some(m) = executable(&f.nom, &d) {
                morceaux.push(m);
            } else if du_code(&d) {
                let base = trouver_base(&d, &morceaux[0]);
                morceaux.push(Morceau::neuf(f.nom.clone(), base, d, None));
            }
        }
        let mut r = Analyse { disque: Some(disque), morceaux };
        // Ce qu'un morceau appelle hors de lui, et les fonctions qu'il y confie à une autre
        let dehors = |m: &Morceau| -> (BTreeSet<u32>, BTreeSet<u32>) {
            let hors = |a: &u32| !m.contient(*a);
            (m.fonctions.iter().flat_map(|f| f.appels.iter().copied()).filter(hors).collect(), m.fonctions.iter().flat_map(|f| f.confiees.iter().copied()).filter(hors).collect())
        };
        dire(&format!("Fonctions de {}…", r.morceaux[0].nom));
        r.morceaux[0].fonctions = r.vue(0).fonctions(&BTreeSet::new(), true, arret);
        let (mut du_tronc, confiees) = dehors(&r.morceaux[0]);
        du_tronc.extend(confiees);
        let mut vers_tronc = BTreeSet::new();
        for m in 1..r.morceaux.len() {
            dire(&format!("Fonctions de {}…", r.morceaux[m].nom));
            let f = r.vue(m).fonctions(&du_tronc, false, arret);
            r.morceaux[m].fonctions = f;
            let (appels, confiees) = dehors(&r.morceaux[m]);
            vers_tronc.extend(appels);
            vers_tronc.extend(confiees.into_iter().filter(|a| r.vue(0).plausible(*a)));
        }
        // Les morceaux appellent aussi des fonctions de l'exécutable qu'il n'appelle pas lui-même
        r.morceaux[0].fonctions = r.vue(0).fonctions(&vers_tronc, true, arret);
        if arret.load(Relaxed) {
            return Err("arrêté".into());
        }
        Ok(r)
    }
}

/// Le nom d'une fonction du système de la console.
pub fn bios_nom(table: u32, n: u32) -> String {
    const A: [&str; 0x4b] = [
        "open", "lseek", "read", "write", "close", "ioctl", "exit", "isatty", "getc", "putc", "todigit", "atof", "strtoul", "strtol", "abs", "labs",
        "atoi", "atol", "atob", "setjmp", "longjmp", "strcat", "strncat", "strcmp", "strncmp", "strcpy", "strncpy", "strlen", "index", "rindex", "strchr", "strrchr",
        "strpbrk", "strspn", "strcspn", "strtok", "strstr", "toupper", "tolower", "bcopy", "bzero", "bcmp", "memcpy", "memset", "memmove", "memcmp", "memchr", "rand",
        "srand", "qsort", "strtod", "malloc", "free", "lsearch", "bsearch", "calloc", "realloc", "InitHeap", "_exit", "getchar", "putchar", "gets", "puts", "printf",
        "SystemErrorUnresolvedException", "LoadTest", "Load", "Exec", "FlushCache", "InstallInterruptHandler", "GPU_dw", "mem2vram", "SendGPU", "GPU_cw", "GPU_cwb",
    ];
    const B: [(u32, &str); 57] = [
        (0x00, "SysMalloc"), (0x01, "SysFree"), (0x02, "SetRCnt"), (0x03, "GetRCnt"), (0x04, "StartRCnt"), (0x05, "StopRCnt"), (0x06, "ResetRCnt"), (0x07, "DeliverEvent"), (0x08, "OpenEvent"), (0x09, "CloseEvent"),
        (0x0a, "WaitEvent"), (0x0b, "TestEvent"), (0x0c, "EnableEvent"), (0x0d, "DisableEvent"), (0x0e, "OpenTh"), (0x0f, "CloseTh"), (0x10, "ChangeTh"), (0x12, "InitPAD"), (0x13, "StartPAD"),
        (0x14, "StopPAD"), (0x15, "PAD_init"), (0x16, "PAD_dr"), (0x17, "ReturnFromException"), (0x18, "ResetEntryInt"), (0x19, "HookEntryInt"), (0x20, "UnDeliverEvent"), (0x32, "open"),
        (0x33, "lseek"), (0x34, "read"), (0x35, "write"), (0x36, "close"), (0x37, "ioctl"), (0x38, "exit"), (0x3a, "getc"), (0x3b, "putc"), (0x3c, "getchar"), (0x3d, "putchar"), (0x3e, "gets"),
        (0x3f, "puts"), (0x40, "cd"), (0x41, "format"), (0x42, "firstfile"), (0x43, "nextfile"), (0x44, "rename"), (0x45, "erase"), (0x46, "undelete"), (0x47, "AddDrv"), (0x48, "DelDrv"),
        (0x4a, "InitCARD"), (0x4b, "StartCARD"), (0x4c, "StopCARD"), (0x4e, "_card_write"), (0x4f, "_card_read"), (0x50, "_new_card"), (0x56, "GetC0Table"), (0x57, "GetB0Table"), (0x5b, "ChangeClearPAD"),
    ];
    const C: [(u32, &str); 5] = [(0x02, "SysEnqIntRP"), (0x03, "SysDeqIntRP"), (0x08, "SysInitMemory"), (0x0a, "ChangeClearRCnt"), (0x0c, "InitDefInt")];
    let su = match table {
        0xa0 => A.get(n as usize).copied().or(match n {
            0x70 => Some("_bu_init"),
            0x71 => Some("_96_init"),
            0x72 => Some("_96_remove"),
            0x9f => Some("SetMem"),
            0xab => Some("_card_info"),
            0xac => Some("_card_load"),
            _ => None,
        }),
        0xb0 => B.iter().find(|x| x.0 == n).map(|x| x.1),
        _ => C.iter().find(|x| x.0 == n).map(|x| x.1),
    };
    su.map_or(format!("BIOS {table:X}:{n:02X}"), |s| s.to_string())
}
