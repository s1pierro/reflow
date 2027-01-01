//! La pièce du système `reflow.entrees` : les manettes (docs/contrat.md, point 15).
//!
//! Android envoie les boutons et les sticks avec les doigts (`android::on_input`), et dit à part
//! quelles manettes sont branchées (`Manettes.java`). Tout se range ici, par numéro de joueur.
//! Au début de chaque image, `image` en fait une copie, que les modules lisent : deux lectures
//! dans la même image disent la même chose, et un appui trop bref pour durer une image y est noté.
//!
//! Seule la fenêtre active reçoit les manettes ; les autres les voient branchées, au repos. Tant
//! que son module n'en lit aucune, le bouton droit fait « Retour », comme ailleurs dans Android.
//!
//! Un clavier physique pourra plus tard prendre une place ici, comme une manette de plus.

use crate::contrat::{bouton, Ecrire, Manette, TableEntrees, TableNoyau, Texte, CONTRAT};
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard};

/// Autant de joueurs au plus.
const PLACES: usize = 8;
/// Un stick au repos n'est jamais tout à fait au centre : en deçà, il y est.
const MORT: f32 = 0.12;
/// Une gâchette compte comme un bouton à partir de là.
const MOITIE: f32 = 0.5;
/// La manette simulée du pilote : Android ne donne jamais ce numéro.
const ESSAI: i32 = -2;

/// Chaque bouton par son nom, pour le pilote ; dans l'ordre de ses bits.
const NOMS: [&str; 17] = [
    "croix-haut", "croix-bas", "croix-gauche", "croix-droite", "bas", "droite", "gauche", "haut", "epaule-gauche", "epaule-droite",
    "gachette-gauche", "gachette-droite", "stick-gauche", "stick-droit", "select", "start", "accueil",
];

#[derive(Default)]
struct Place {
    /// Le numéro que lui donne Android ; rien tant qu'elle est débranchée.
    appareil: Option<i32>,
    /// Ce qui la fait reconnaître quand elle revient.
    cle: String,
    nom: String,
    /// Son stick droit est sur RX et RY, et non sur Z et RZ.
    droit_r: bool,
    /// Ses gâchettes sont progressives.
    progressives: bool,
    /// Les boutons tenus ; la croix de certaines arrive comme un stick.
    touches: u32,
    croix: u32,
    /// Ses sticks et ses gâchettes.
    axes: Manette,
    /// Les boutons enfoncés depuis la dernière image.
    appuis: u32,
    /// Ce que lisent les modules.
    image: Manette,
    /// Pour la manette simulée : à qui était la place (sa clé et son nom), si elle existait déjà.
    avant: Option<(String, String)>,
}

impl Place {
    fn boutons(&self) -> u32 {
        let g = |v: f32, b: u32| if v > MOITIE { b } else { 0 };
        self.touches | self.croix | g(self.axes.gachette_gauche, bouton::GACHETTE_GAUCHE) | g(self.axes.gachette_droite, bouton::GACHETTE_DROITE)
    }
    fn changer(&mut self, f: impl FnOnce(&mut Place)) {
        let avant = self.boutons();
        f(self);
        self.appuis |= self.boutons() & !avant;
    }
    fn relacher(&mut self) {
        (self.touches, self.croix, self.appuis, self.axes) = (0, 0, 0, Manette::default());
    }
    fn etat(&self) -> Manette {
        // Une gâchette qui n'est qu'un bouton est tout enfoncée, ou pas du tout
        let g = |v: f32, b: u32| if !self.progressives && self.touches & b != 0 { 1.0 } else { v };
        Manette {
            boutons: self.boutons(),
            appuis: self.appuis,
            gachette_gauche: g(self.axes.gachette_gauche, bouton::GACHETTE_GAUCHE),
            gachette_droite: g(self.axes.gachette_droite, bouton::GACHETTE_DROITE),
            ..self.axes
        }
    }
}

static MANETTES: Mutex<Vec<Place>> = Mutex::new(Vec::new());
/// L'exemplaire de la fenêtre active, par l'adresse de sa table ; et s'il lit les manettes.
static ACTIVE: AtomicUsize = AtomicUsize::new(0);
static ECOUTE: AtomicBool = AtomicBool::new(false);
/// Une manette est arrivée ou partie depuis la dernière image.
static BRANCHEES: AtomicBool = AtomicBool::new(false);

fn manettes() -> MutexGuard<'static, Vec<Place>> {
    MANETTES.lock().unwrap_or_else(|p| p.into_inner())
}

/// La place de cet appareil. Un bouton peut arriver avant que Java n'ait dit à qui il est.
fn place_de(l: &mut Vec<Place>, appareil: i32) -> Option<&mut Place> {
    let i = match l.iter().position(|p| p.appareil == Some(appareil)) {
        Some(i) => i,
        None => brancher(l, appareil, "", "Manette", "zg")?,
    };
    l.get_mut(i)
}

/// Donne une place à cet appareil : la sienne s'il revient, sinon la première libre.
fn brancher(l: &mut Vec<Place>, appareil: i32, cle: &str, nom: &str, traits: &str) -> Option<usize> {
    let libre = |p: &Place| p.appareil.is_none();
    let i = l.iter().position(|p| p.appareil == Some(appareil));
    let i = i.or_else(|| l.iter().position(|p| libre(p) && !cle.is_empty() && p.cle == cle)).or_else(|| l.iter().position(libre));
    let i = match i {
        Some(i) => i,
        None if l.len() < PLACES => {
            l.push(Place::default());
            l.len() - 1
        }
        None => return None,
    };
    let p = &mut l[i];
    if p.appareil != Some(appareil) {
        p.relacher();
        BRANCHEES.store(true, Relaxed);
    }
    (p.appareil, p.droit_r, p.progressives) = (Some(appareil), !traits.contains('z'), traits.contains('g'));
    if p.nom != nom {
        BRANCHEES.store(true, Relaxed);
    }
    (p.cle, p.nom) = (cle.to_string(), nom.to_string());
    Some(i)
}

fn debrancher(p: &mut Place) {
    p.relacher();
    p.appareil = None;
    BRANCHEES.store(true, Relaxed);
}

/// La manette simulée prend une place comme une autre, mais retient à qui elle était.
fn brancher_essai(l: &mut Vec<Place>) -> Option<usize> {
    if let Some(i) = l.iter().position(|p| p.appareil == Some(ESSAI)) {
        return Some(i);
    }
    let avant: Vec<_> = l.iter().map(|p| (p.cle.clone(), p.nom.clone())).collect();
    let i = brancher(l, ESSAI, "pilote", "Manette d'essai", "zg")?;
    l[i].avant = avant.into_iter().nth(i);
    Some(i)
}

/// Elle s'en va sans laisser de trace : chaque joueur a le numéro qu'il aurait eu sans elle.
fn retirer_essai(l: &mut Vec<Place>) {
    let Some(i) = l.iter().position(|p| p.appareil == Some(ESSAI)) else { return };
    BRANCHEES.store(true, Relaxed);
    match l[i].avant.take() {
        // Elle avait ouvert cette place : ceux d'après avancent
        None => {
            l.remove(i);
        }
        // Celle qui était là est revenue entre-temps, plus loin : elle reprend sa place
        Some((cle, nom)) => match l.iter().position(|p| !cle.is_empty() && p.cle == cle) {
            Some(j) => {
                l.swap(i, j);
                l.remove(j);
            }
            None => l[i] = Place { cle, nom, ..Place::default() },
        },
    }
}

/// Les manettes que voit Android.
fn recevoir_liste(l: &mut Vec<Place>, lignes: &str) {
    let vues: Vec<(i32, &str, &str, &str)> = lignes
        .lines()
        .filter_map(|x| {
            let mut c = x.splitn(4, '\t');
            Some((c.next()?.parse().ok()?, c.next()?, c.next()?, c.next()?))
        })
        .collect();
    // D'abord celles qui partent : leur place peut servir à celles qui arrivent
    l.iter_mut().filter(|p| p.appareil.is_some_and(|a| a != ESSAI && !vues.iter().any(|v| v.0 == a))).for_each(debrancher);
    for (appareil, cle, traits, nom) in vues {
        brancher(l, appareil, cle, nom, traits);
    }
}

/// # Safety
/// Appelée par Java seulement.
#[no_mangle]
pub unsafe extern "C" fn Java_fr_s1pierro_reflow_Manettes_liste(env: *mut c_void, _classe: *mut c_void, lignes: *mut c_void) {
    if let Some(t) = crate::acces::lire_jstring(env, lignes) {
        recevoir_liste(&mut manettes(), &t);
        crate::android::demander_image();
    }
}

/// Ce que devient une touche de manette.
#[derive(PartialEq, Debug)]
pub enum Suite {
    Prise,
    /// Personne ne lit les manettes : c'est le geste Retour.
    Retour,
    /// Pas un bouton connu : Android en fait ce qu'il veut.
    Laissee,
}

/// Le bouton d'un code de touche d'Android (`AKEYCODE_…`).
fn bouton_de(code: i32) -> Option<u32> {
    Some(match code {
        19 => bouton::CROIX_HAUT,
        20 => bouton::CROIX_BAS,
        21 => bouton::CROIX_GAUCHE,
        22 => bouton::CROIX_DROITE,
        96 => bouton::BAS,
        97 => bouton::DROITE,
        99 => bouton::GAUCHE,
        100 => bouton::HAUT,
        102 => bouton::EPAULE_GAUCHE,
        103 => bouton::EPAULE_DROITE,
        104 => bouton::GACHETTE_GAUCHE,
        105 => bouton::GACHETTE_DROITE,
        106 => bouton::STICK_GAUCHE,
        107 => bouton::STICK_DROIT,
        // Le bouton Select de certaines dit « Retour » (4)
        4 | 109 => bouton::SELECT,
        108 => bouton::START,
        110 => bouton::ACCUEIL,
        _ => return None,
    })
}

fn appuyer(p: &mut Place, b: u32, retour: bool, enfonce: bool) -> Suite {
    let tenu = p.touches & b != 0;
    // Un bouton pris reste pris jusqu'à ce qu'on le lâche
    if retour && !tenu && !ECOUTE.load(Relaxed) {
        return if enfonce { Suite::Prise } else { Suite::Retour };
    }
    p.changer(|p| if enfonce { p.touches |= b } else { p.touches &= !b });
    Suite::Prise
}

/// Une touche d'une manette ; `code` est celui d'Android.
pub fn touche(appareil: i32, code: i32, enfonce: bool) -> Suite {
    let Some(b) = bouton_de(code) else { return Suite::Laissee };
    let s = match place_de(&mut manettes(), appareil) {
        Some(p) => appuyer(p, b, matches!(code, 4 | 97), enfonce),
        None => Suite::Laissee,
    };
    redessiner();
    s
}

/// Ses sticks, ses gâchettes et parfois sa croix ont bougé ; `axe` lit un `AMOTION_EVENT_AXIS_…`.
pub fn axes(appareil: i32, axe: impl Fn(i32) -> f32) {
    if let Some(p) = place_de(&mut manettes(), appareil) {
        let (gx, gy) = centrer(axe(0), axe(1));
        let (dx, dy) = if p.droit_r { centrer(axe(12), axe(13)) } else { centrer(axe(11), axe(14)) };
        let gachette = |a: i32, b: i32| Some(axe(a).max(axe(b))).filter(|v| *v > 0.03).map_or(0.0, |v| v.min(1.0));
        let (g, d) = (gachette(17, 23), gachette(18, 22));
        let (x, y) = (axe(15), axe(16));
        let croix = [(y < -0.5, bouton::CROIX_HAUT), (y > 0.5, bouton::CROIX_BAS), (x < -0.5, bouton::CROIX_GAUCHE), (x > 0.5, bouton::CROIX_DROITE)];
        p.changer(|p| {
            p.croix = croix.iter().filter(|c| c.0).map(|c| c.1).sum();
            p.axes = Manette { gx, gy, dx, dy, gachette_gauche: g, gachette_droite: d, ..Default::default() };
        });
    }
    redessiner();
}

/// Un stick : au repos, exactement au centre ; poussé à fond, sur le cercle.
fn centrer(x: f32, y: f32) -> (f32, f32) {
    let l = x.hypot(y);
    if !l.is_finite() || l <= MORT {
        return (0.0, 0.0);
    }
    let k = ((l - MORT) / (1.0 - MORT)).min(1.0) / l;
    (x * k, y * k)
}

/// Une image de plus, si quelqu'un regarde les manettes ou si l'une vient d'arriver.
fn redessiner() {
    if ECOUTE.load(Relaxed) || BRANCHEES.load(Relaxed) {
        crate::android::demander_image();
    }
}

/// Reflow n'est plus devant : Android ne dira pas quels boutons se lèvent.
pub fn relacher() {
    manettes().iter_mut().filter(|p| p.appareil != Some(ESSAI)).for_each(Place::relacher);
    redessiner();
}

/// Ce qui a changé depuis l'image précédente, pour les exemplaires qui lisent les manettes.
pub struct Change {
    /// Une manette est arrivée ou partie : tous sont concernés.
    branchees: bool,
    /// L'active reçoit autre chose.
    recu: bool,
    active: usize,
    avant: usize,
}

impl Change {
    /// La fenêtre de cet exemplaire est-elle à redessiner ?
    pub fn concerne(&self, n: usize) -> bool {
        self.branchees || (self.recu && n == self.active) || (self.avant != self.active && n == self.avant)
    }
}

/// Au début d'une image : ce que lira la fenêtre active, dont l'exemplaire est `active`.
pub fn image(active: usize, ecoute: bool) -> Change {
    let avant = ACTIVE.swap(active, Relaxed);
    ECOUTE.store(ecoute, Relaxed);
    let (mut recu, mut bref) = (avant != active, false);
    for p in manettes().iter_mut() {
        // Un appui reçu par une autre fenêtre, ou que personne ne lisait, n'est pas pour celle-ci
        if avant != active || !ecoute {
            p.appuis = 0;
        }
        let m = p.etat();
        p.appuis = 0;
        recu |= m != p.image;
        bref |= m.appuis != 0;
        p.image = m;
    }
    // Un appui ne se lit qu'une fois : l'image suivante ne l'aura plus
    if bref && ecoute {
        crate::android::demander_image();
    }
    Change { branchees: BRANCHEES.swap(false, Relaxed), recu, active, avant }
}

// ---- Ce que voit un module ----

/// Il lit les manettes : son bouton droit n'est plus « Retour ».
fn ecouter(n: *const TableNoyau) {
    unsafe { crate::noyau::ecoute(n) }.store(true, Relaxed);
    if ACTIVE.load(Relaxed) == n as usize {
        ECOUTE.store(true, Relaxed);
    }
}

extern "C" fn nombre(n: *const TableNoyau) -> u32 {
    ecouter(n);
    manettes().iter().rposition(|p| p.appareil.is_some()).map_or(0, |i| i as u32 + 1)
}

extern "C" fn lire(n: *const TableNoyau, numero: u32, sortie: *mut Manette, taille: usize) -> bool {
    ecouter(n);
    let l = manettes();
    let Some(p) = (numero as usize).checked_sub(1).and_then(|i| l.get(i)).filter(|p| p.appareil.is_some()) else { return false };
    let m = if ACTIVE.load(Relaxed) == n as usize { p.image } else { Manette::default() };
    if !sortie.is_null() {
        // Un module plus ancien ou plus récent que Reflow en connaît moins, ou plus
        let t = taille.min(std::mem::size_of::<Manette>());
        unsafe {
            std::ptr::write_bytes(sortie as *mut u8, 0, taille);
            std::ptr::copy_nonoverlapping(&raw const m as *const u8, sortie as *mut u8, t);
        }
    }
    true
}

extern "C" fn nom(_: *const TableNoyau, numero: u32, ecrire: Ecrire, sortie: *mut c_void) {
    let nom = (numero as usize).checked_sub(1).and_then(|i| manettes().get(i).filter(|p| p.appareil.is_some()).map(|p| p.nom.clone()));
    ecrire(sortie, Texte::de(&nom.unwrap_or_default()));
}

pub static TABLE: TableEntrees = TableEntrees { contrat: CONTRAT, taille: std::mem::size_of::<TableEntrees>() as u32, manettes: nombre, manette: lire, nom };

// ---- Le pilote ----

fn nommer(b: u32) -> String {
    NOMS.iter().enumerate().filter(|(i, _)| b >> i & 1 != 0).map(|(_, n)| format!(" {n}")).collect()
}

/// Les manettes, telles qu'elles sont à cet instant.
pub fn texte() -> String {
    let l = manettes();
    let ligne = |(i, p): (usize, &Place)| {
        let m = p.etat();
        let etat = if p.appareil.is_some() { "branchée" } else { "débranchée" };
        format!("manette {} {etat} « {} » :{} ; gx={:.2} gy={:.2} dx={:.2} dy={:.2} g={:.2} d={:.2}\n", i + 1, p.nom, nommer(m.boutons), m.gx, m.gy, m.dx, m.dy, m.gachette_gauche, m.gachette_droite)
    };
    let r: String = l.iter().enumerate().map(ligne).collect();
    if r.is_empty() { "aucune manette\n".into() } else { r }
}

/// `manette essai [boutons…] [gx=…] [gy=…] [dx=…] [dy=…] [g=…] [d=…] [bref]` : une manette simulée,
/// dans l'état dit, qui lâche le reste ; `bref` lâche tout aussitôt. `manette retirer` la
/// débranche et libère sa place. Rend vrai si un bouton fait « Retour ».
pub fn piloter(m: &[String]) -> Result<bool, String> {
    let mut l = manettes();
    let retour = match m.first().map(|s| s.as_str()) {
        None => false,
        Some("retirer") => {
            retirer_essai(&mut l);
            false
        }
        Some("essai") => {
            let (mut voulus, mut axes, mut bref) = (0, Manette::default(), false);
            for mot in &m[1..] {
                if let Some(i) = NOMS.iter().position(|n| n == mot) {
                    voulus |= 1 << i;
                } else if let Some((axe, v)) = mot.split_once('=') {
                    let v: f32 = v.parse().ok().filter(|v: &f32| v.is_finite()).ok_or(format!("« {mot} » : un nombre de -1 à 1"))?;
                    *match axe {
                        "gx" => &mut axes.gx,
                        "gy" => &mut axes.gy,
                        "dx" => &mut axes.dx,
                        "dy" => &mut axes.dy,
                        "g" => &mut axes.gachette_gauche,
                        "d" => &mut axes.gachette_droite,
                        _ => return Err(format!("« {axe} » : gx, gy, dx, dy, g ou d")),
                    } = v.clamp(-1.0, 1.0);
                } else if mot == "bref" {
                    bref = true;
                } else {
                    return Err(format!("« {mot} » : un de{}", nommer(u32::MAX)));
                }
            }
            let i = brancher_essai(&mut l).ok_or("toutes les places sont prises")?;
            let (p, mut retour) = (&mut l[i], false);
            let mut aller = |voulus: u32, axes: Manette| {
                let change = voulus ^ p.touches;
                for b in (0..NOMS.len()).map(|i| 1 << i).filter(|b| change & b != 0) {
                    retour |= appuyer(p, b, b == bouton::DROITE, voulus & b != 0) == Suite::Retour;
                }
                p.changer(|p| p.axes = axes);
            };
            aller(voulus, axes);
            if bref {
                aller(0, Manette::default());
            }
            // Non lu, il n'a pas été retenu comme tenu : il se lâche tout de suite
            retour | (voulus & bouton::DROITE != 0 && !ECOUTE.load(Relaxed))
        }
        Some(v) => return Err(format!("« {v} » : essai ou retirer")),
    };
    drop(l);
    redessiner();
    Ok(retour)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn une_manette_retrouve_sa_place() {
        let mut l = Vec::new();
        recevoir_liste(&mut l, "7\tx\tzg\tUne\n9\ty\tz\tDeux\n");
        assert_eq!(l.iter().map(|p| p.appareil).collect::<Vec<_>>(), [Some(7), Some(9)]);
        // La première s'en va en tenant un bouton, et revient sous un autre numéro
        appuyer(&mut l[0], bouton::BAS, false, true);
        recevoir_liste(&mut l, "9\ty\tz\tDeux\n");
        assert_eq!((l[0].appareil, l[0].etat()), (None, Manette::default()));
        recevoir_liste(&mut l, "9\ty\tz\tDeux\n12\tx\tzg\tUne\n");
        assert_eq!(l.iter().map(|p| p.appareil).collect::<Vec<_>>(), [Some(12), Some(9)]);
        // Une inconnue prend la première place libre
        recevoir_liste(&mut l, "9\ty\tz\tDeux\n");
        recevoir_liste(&mut l, "9\ty\tz\tDeux\n15\tz\t\tTrois\n");
        assert_eq!((l[0].appareil, l[0].droit_r, l[0].progressives), (Some(15), true, false));
    }

    #[test]
    fn la_manette_d_essai_rend_sa_place() {
        let qui = |l: &Vec<Place>| l.iter().map(|p| p.appareil).collect::<Vec<_>>();
        // Arrivée la première : la vraie, derrière elle, redevient le joueur 1
        let mut l = Vec::new();
        brancher_essai(&mut l);
        recevoir_liste(&mut l, "7\tx\tzg\tUne\n");
        assert_eq!((brancher_essai(&mut l), qui(&l)), (Some(0), vec![Some(ESSAI), Some(7)]));
        retirer_essai(&mut l);
        assert_eq!(qui(&l), [Some(7)]);
        // Après elle : rien ne bouge
        brancher_essai(&mut l);
        retirer_essai(&mut l);
        retirer_essai(&mut l);
        assert_eq!(qui(&l), [Some(7)]);
        // À la place d'une absente, qui la retrouve, qu'elle revienne après ou pendant l'essai
        recevoir_liste(&mut l, "7\tx\tzg\tUne\n9\ty\tz\tDeux\n");
        recevoir_liste(&mut l, "9\ty\tz\tDeux\n");
        brancher_essai(&mut l);
        assert_eq!(qui(&l), [Some(ESSAI), Some(9)]);
        retirer_essai(&mut l);
        assert_eq!(qui(&l), [None, Some(9)]);
        brancher_essai(&mut l);
        recevoir_liste(&mut l, "9\ty\tz\tDeux\n12\tx\tzg\tUne\n");
        assert_eq!(qui(&l), [Some(ESSAI), Some(9), Some(12)]);
        retirer_essai(&mut l);
        assert_eq!(qui(&l), [Some(12), Some(9)]);
    }

    #[test]
    fn un_appui_bref_se_voit() {
        let mut p = Place::default();
        appuyer(&mut p, bouton::HAUT, false, true);
        appuyer(&mut p, bouton::HAUT, false, false);
        assert_eq!((p.etat().boutons, p.etat().appuis), (0, bouton::HAUT));
        // Une gâchette simple est tout enfoncée ; une progressive dit de combien
        appuyer(&mut p, bouton::GACHETTE_DROITE, false, true);
        assert_eq!(p.etat().gachette_droite, 1.0);
        p.progressives = true;
        p.changer(|p| p.axes.gachette_droite = 0.7);
        assert_eq!(p.etat().gachette_droite, 0.7);
    }

    #[test]
    fn un_stick_au_repos_est_au_centre() {
        assert_eq!(centrer(0.08, -0.05), (0.0, 0.0));
        assert_eq!(centrer(-1.0, 0.0), (-1.0, 0.0));
        let (x, y) = centrer(1.0, 1.0);
        assert!((x.hypot(y) - 1.0).abs() < 1e-5);
    }
}
