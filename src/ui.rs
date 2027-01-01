//! Tactile : à qui appartient chaque doigt.
//!
//! Chaque doigt reste à ce qu'il a touché en premier, jusqu'à ce qu'il se lève.
//! Les zones touchables sont celles déclarées à l'image précédente, dernière
//! déclarée au-dessus. Un doigt qui ne touche aucune zone part vers l'espace de
//! travail, où il devient un geste : un doigt tourne, deux doigts zooment et déplacent.
//! Une zone à gestes (`zone`) les reçoit élaborés : tap, saisie, pincement (voir `gestes`).

use crate::clavier::Frappe;
use crate::contrat::Geste;
use crate::draw::Rect;
use crate::gestes::{Apercu, Mode, Moteur, ReglagesGestes, SEUIL};
use crate::potentiometre::{Anneaux, Tour};
use std::collections::{HashMap, VecDeque};

pub type Id = u64;

/// Identifiant stable tiré d'un texte (FNV-1a).
pub const fn id(s: &str) -> Id {
    let b = s.as_bytes();
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut i = 0;
    while i < b.len() {
        h = (h ^ b[i] as u64).wrapping_mul(0x0000_0100_0000_01B3);
        i += 1;
    }
    h
}

pub fn sub_id(parent: Id, i: usize) -> Id {
    (parent ^ i as u64).wrapping_mul(0x0000_0100_0000_01B3)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    Down { id: i32, x: f32, y: f32 },
    Move { id: i32, x: f32, y: f32 },
    Up { id: i32 },
    Cancel,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Sense {
    /// Appui bref. Si `scroll` est donné, un glissement passe à cette zone défilante.
    Click { scroll: Option<Id> },
    /// Un texte : appui bref ou long, ou glissement vers la zone `scroll`. Après l'appui long, le
    /// doigt pilote la zone `tenir`, sans se lever.
    Texte { scroll: Id, tenir: Id },
    /// Le doigt pilote directement la zone (poignée, ascenseur).
    Drag,
    /// Un curseur : un toucher le place, un glissement de côté le tire ; vers le haut ou le bas, il
    /// passe à la zone `scroll`, et le curseur ne bouge pas.
    Curseur { scroll: Id },
    Scroll,
    /// Absorbe le doigt sans rien faire : le fond d'un panneau.
    Sink,
    /// Une zone à gestes : ses doigts vont à son moteur.
    Gestes(Mode),
}

/// Une zone touchable déclarée à une image.
#[derive(Clone, Copy)]
pub struct Region {
    id: Id,
    rect: Rect,
    clip: Option<Rect>,
    sense: Sense,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Owner {
    Widget(Id),
    Scroll(Id),
    Gestes(Id),
    Workspace,
    Nobody,
}

#[derive(Clone, Copy)]
struct Pointer {
    id: i32,
    x: f32,
    y: f32,
    start: (f32, f32),
    /// Quand il s'est posé.
    debut: f64,
    owner: Owner,
    slid: bool,
}

#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Drag {
    pub x: f32,
    pub y: f32,
    pub moved: bool,
}

/// Geste accumulé sur l'espace de travail depuis la dernière image.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gesture {
    pub orbit: (f32, f32),
    pub pan: (f32, f32),
    pub zoom: f32,
    /// Où le geste a commencé (le premier doigt posé), pour savoir quelle vue il pilote.
    pub at: Option<(f32, f32)>,
}

impl Default for Gesture {
    fn default() -> Gesture {
        Gesture { orbit: (0.0, 0.0), pan: (0.0, 0.0), zoom: 1.0, at: None }
    }
}

const DOUBLE_TAP_S: f64 = 0.35;
/// L'appui long sur un texte.
const APPUI_LONG_S: f64 = 0.4;

/// Le clavier, prêté au champ de texte d'un module. L'application dit qui l'a et ce qui s'est
/// tapé ; le champ le demande, le suit ou le rend.
#[derive(Default)]
pub struct Saisie {
    /// Le champ qui a le clavier.
    pub cible: Option<Id>,
    pub frappes: Vec<Frappe>,
    /// Où en est son curseur, en caractères.
    pub curseur: usize,
    /// La hauteur de sa zone la dernière fois qu'on l'y a amené.
    pub hauteur: f32,
    /// Un champ vient d'être touché.
    pub demande: Option<Id>,
    /// Sa place à l'écran : le clavier flottant se pose à côté.
    pub ancre: Option<Rect>,
    /// Autour de lui, la place à laisser libre si l'écran le permet.
    pub aise: Option<Rect>,
    /// Il a été dessiné à cette image : sinon, il n'existe plus.
    pub vu: bool,
    /// Entrée : il rend le clavier.
    pub fini: bool,
    /// Où est le clavier flottant : le texte long garde son curseur à côté. Vide s'il ne flotte
    /// pas.
    pub clavier: Rect,
    /// Le texte long qui a une sélection ; celui qui vient de la perdre, et ne le sait pas encore.
    pub selection: Option<Id>,
    pub lache: Option<Id>,
}

impl Saisie {
    /// Une seule sélection à la fois : `k` prend la sienne.
    pub fn selectionner(&mut self, k: Id) {
        if self.selection != Some(k) {
            self.lacher();
            self.selection = Some(k);
        }
    }

    pub fn lacher(&mut self) {
        if let Some(k) = self.selection.take() {
            self.lache = Some(k);
            crate::android::reveiller();
        }
    }
}

pub struct Ui {
    pub dp: f32,
    regions: Vec<Region>,
    next: Vec<Region>,
    clip: Option<Rect>,
    pointers: Vec<Pointer>,
    clicks: Vec<Id>,
    /// Où chaque clic de l'image s'est levé, et chaque curseur tiré.
    clic_pos: Vec<(Id, f32, f32)>,
    double_taps: Vec<Id>,
    appuis_longs: Vec<(Id, f32, f32)>,
    last_tap: Option<(Id, f64)>,
    drags: HashMap<Id, Drag>,
    scrolls: HashMap<Id, f32>,
    gesture: Gesture,
    /// Un événement vient d'être traité : voir `a_redessiner`.
    agite: bool,
    /// Le clavier des champs de module, et ce que leurs éléments ouvrent par-dessus tout.
    pub saisie: Saisie,
    /// Les textes longs : leur curseur, leur défilement, leur découpage.
    pub longs: HashMap<Id, crate::texte_long::Etat>,
    /// Les surfaces déjà dessinées, et l'exemplaire de chacune.
    pub surfaces: HashMap<Id, Id>,
    pub dessus: crate::dessus::Etat,
    /// Le module qui se dessine : ses icônes sont à lui.
    pub module: String,
    /// Le cadre de la fenêtre qui se dessine, en Free flow : rien n'en sort (`Cx::clip`).
    pub socle: Option<Rect>,
    /// Où des doigts se sont posés depuis la dernière image.
    appuis: Vec<(f32, f32)>,
    pub reglages_gestes: ReglagesGestes,
    /// Un moteur par zone à gestes, et ses gestes en attente d'être lus.
    moteurs: HashMap<Id, Moteur>,
    recus: HashMap<Id, VecDeque<Geste>>,
    /// Les potentiomètres tenus, et leurs anneaux à dessiner par-dessus l'image.
    pub tours: HashMap<Id, Tour>,
    pub anneaux: Vec<Anneaux>,
}

impl Ui {
    pub fn new(dp: f32) -> Ui {
        Ui {
            dp,
            regions: Vec::new(),
            next: Vec::new(),
            clip: None,
            pointers: Vec::new(),
            clicks: Vec::new(),
            clic_pos: Vec::new(),
            double_taps: Vec::new(),
            appuis_longs: Vec::new(),
            last_tap: None,
            drags: HashMap::new(),
            scrolls: HashMap::new(),
            gesture: Gesture::default(),
            agite: false,
            saisie: Saisie::default(),
            longs: HashMap::new(),
            surfaces: HashMap::new(),
            dessus: Default::default(),
            module: String::new(),
            socle: None,
            appuis: Vec::new(),
            reglages_gestes: ReglagesGestes::default(),
            moteurs: HashMap::new(),
            recus: HashMap::new(),
            tours: HashMap::new(),
            anneaux: Vec::new(),
        }
    }

    fn slop(&self) -> f32 {
        8.0 * self.dp
    }

    fn hit(&self, x: f32, y: f32) -> Option<Region> {
        self.regions.iter().rev().find(|r| r.rect.contains(x, y) && r.clip.is_none_or(|c| c.contains(x, y))).copied()
    }

    fn region(&self, id: Id) -> Option<Region> {
        self.regions.iter().rev().find(|r| r.id == id).copied()
    }

    /// `t` : instant de l'événement, en secondes.
    pub fn event(&mut self, ev: Event, t: f64) {
        self.agite = true;
        match ev {
            Event::Down { id, x, y } => {
                self.appuis.push((x, y));
                let owner = match self.hit(x, y) {
                    None => Owner::Workspace,
                    Some(r) => match r.sense {
                        Sense::Click { .. } | Sense::Texte { .. } | Sense::Curseur { .. } => Owner::Widget(r.id),
                        Sense::Drag => {
                            self.drags.insert(r.id, Drag { x, y, moved: false });
                            Owner::Widget(r.id)
                        }
                        Sense::Scroll => Owner::Scroll(r.id),
                        Sense::Sink => Owner::Nobody,
                        Sense::Gestes(mode) => {
                            if mode != Mode::Brut {
                                self.moteurs.entry(r.id).or_default().poser(id, (x, y), t, &self.reglages_gestes);
                            }
                            Owner::Gestes(r.id)
                        }
                    },
                };
                self.pointers.retain(|p| p.id != id);
                self.pointers.push(Pointer { id, x, y, start: (x, y), debut: t, owner, slid: false });
            }
            Event::Move { id, x, y } => self.moved(id, x, y, t),
            Event::Up { id } => {
                if let Some(i) = self.pointers.iter().position(|p| p.id == id) {
                    let p = self.pointers.remove(i);
                    self.released(&p, t);
                }
            }
            Event::Cancel => {
                self.pointers.clear();
                self.drags.clear();
                self.moteurs.values_mut().for_each(Moteur::annuler);
            }
        }
        self.recueillir();
    }

    /// Range les gestes des moteurs, pour les zones qui les liront.
    fn recueillir(&mut self) {
        for (id, m) in self.moteurs.iter_mut() {
            let g = m.prendre();
            if !g.is_empty() {
                self.recus.entry(*id).or_default().extend(g);
            }
        }
    }

    /// Le temps passe, à chaque image : un tap tenu devient un appui, puis un appui long, sans
    /// attendre un mouvement du doigt.
    pub fn horloge(&mut self, t: f64) {
        self.moteurs.values_mut().for_each(|m| m.temps(t, &self.reglages_gestes));
        for i in 0..self.pointers.len() {
            let p = self.pointers[i];
            let Some((k, tenir)) = self.sur_texte(&p).filter(|_| t - p.debut >= APPUI_LONG_S) else { continue };
            self.appuis_longs.push((k, p.x, p.y));
            self.drags.insert(tenir, Drag { x: p.x, y: p.y, moved: false });
            self.pointers[i].owner = Owner::Widget(tenir);
        }
    }

    /// Le texte sur lequel ce doigt est posé sans avoir glissé, et ce qu'un appui long y tient.
    fn sur_texte(&self, p: &Pointer) -> Option<(Id, Id)> {
        let Owner::Widget(k) = p.owner else { return None };
        match self.region(k)?.sense {
            Sense::Texte { tenir, .. } if !p.slid => Some((k, tenir)),
            _ => None,
        }
    }

    /// Vrai si un geste en cours change avec le temps : il faut redessiner.
    pub fn gestes_en_attente(&self) -> bool {
        self.moteurs.values().any(Moteur::en_attente) || self.pointers.iter().any(|p| self.sur_texte(p).is_some())
    }

    pub fn gestes_actifs(&self) -> Vec<Apercu> {
        self.moteurs.values().filter_map(Moteur::apercu).collect()
    }

    /// Combien de zones touchables sont déjà déclarées à cette image.
    pub fn rang(&self) -> usize {
        self.next.len()
    }

    /// Les zones déclarées à cette image depuis `rang`.
    pub fn depuis(&self, rang: usize) -> Vec<Region> {
        self.next[rang..].to_vec()
    }

    /// Déclare de nouveau les zones d'une image précédente : ce qu'elles couvrent n'a pas changé.
    pub fn redeclarer(&mut self, zones: &[Region]) {
        self.next.extend_from_slice(zones);
    }

    /// Un doigt, un geste, le clavier ou une réponse attend l'une de ces zones : ce qui les a
    /// déclarées doit se redessiner.
    pub fn concerne(&self, zones: &[Region]) -> bool {
        let (s, tient) = (&self.saisie, |p: &Pointer, k: Id| matches!(p.owner, Owner::Widget(w) | Owner::Scroll(w) | Owner::Gestes(w) if w == k));
        zones.iter().map(|z| z.id).any(|k| {
            self.pointers.iter().any(|p| tient(p, k))
                || self.clicks.contains(&k)
                || self.clic_pos.iter().any(|c| c.0 == k)
                || self.double_taps.contains(&k)
                || self.appuis_longs.iter().any(|a| a.0 == k)
                || self.drags.contains_key(&k)
                || self.scrolls.contains_key(&k)
                || self.recus.contains_key(&k)
                || self.moteurs.get(&k).is_some_and(Moteur::en_attente)
                || s.cible == Some(k)
                || s.demande == Some(k)
                || s.lache == Some(k)
                || self.dessus.attend(k)
        })
    }

    /// Déclare une zone à gestes, au `rang` donné : les éléments déclarés depuis restent
    /// au-dessus d'elle.
    pub fn zone(&mut self, rang: usize, id: Id, rect: Rect, mode: Mode) {
        let n = self.next.len();
        self.region_add(id, rect, Sense::Gestes(mode));
        self.next[rang.min(n)..].rotate_right(1);
    }

    /// Le geste suivant reçu par la zone `id` depuis l'image précédente.
    pub fn geste(&mut self, id: Id) -> Option<Geste> {
        self.recus.get_mut(&id)?.pop_front()
    }

    /// Les doigts posés sur la zone `id` : leur numéro et leur place.
    pub fn doigts_de(&self, id: Id) -> Vec<(i32, f32, f32)> {
        self.pointers.iter().filter(|p| p.owner == Owner::Gestes(id)).map(|p| (p.id, p.x, p.y)).collect()
    }

    /// Annule le geste en cours dans la zone `id`.
    pub fn annuler_gestes(&mut self, id: Id) {
        if let Some(m) = self.moteurs.get_mut(&id) {
            m.annuler();
        }
        self.recueillir();
    }

    fn moved(&mut self, id: i32, x: f32, y: f32, t: f64) {
        let Some(i) = self.pointers.iter().position(|p| p.id == id) else { return };
        let (ox, oy) = (self.pointers[i].x, self.pointers[i].y);
        let (sx, sy) = self.pointers[i].start;
        self.pointers[i].x = x;
        self.pointers[i].y = y;
        // Le premier glissement dit la direction
        let part = !self.pointers[i].slid && (x - sx).hypot(y - sy) > self.slop();
        self.pointers[i].slid |= part;
        let slid = self.pointers[i].slid;
        match self.pointers[i].owner {
            Owner::Widget(w) => match self.region(w).map(|r| r.sense) {
                Some(Sense::Click { scroll: Some(s) } | Sense::Texte { scroll: s, .. }) if slid => self.pointers[i].owner = Owner::Scroll(s),
                Some(Sense::Curseur { scroll }) if part && (y - sy).abs() > (x - sx).abs() => self.pointers[i].owner = Owner::Scroll(scroll),
                Some(Sense::Curseur { .. }) if !slid => {}
                Some(Sense::Drag | Sense::Curseur { .. }) => {
                    self.drags.insert(w, Drag { x, y, moved: slid });
                }
                _ => {}
            },
            Owner::Scroll(s) if slid => *self.scrolls.entry(s).or_insert(0.0) += y - oy,
            Owner::Gestes(g) => {
                let r = self.reglages_gestes;
                let deporte = self.region(g).is_some_and(|r| r.sense == Sense::Gestes(Mode::Deporte));
                let (barre, seuil) = if deporte { (r.dist * self.dp, r.dist * self.dp) } else { (0.0, SEUIL * self.dp) };
                if let Some(m) = self.moteurs.get_mut(&g) {
                    m.bouger(id, (x, y), t, &r, barre, seuil);
                }
            }
            Owner::Workspace => self.workspace_moved(i, ox, oy),
            _ => {}
        }
    }

    fn workspace_moved(&mut self, i: usize, ox: f32, oy: f32) {
        let me = self.pointers[i];
        let others: Vec<Pointer> = self.pointers.iter().filter(|p| p.owner == Owner::Workspace && p.id != me.id).copied().collect();
        if self.gesture.at.is_none() && (me.slid || !others.is_empty()) {
            self.gesture.at = Some(others.first().map_or(me.start, |o| o.start));
        }
        match others.first() {
            None if me.slid => {
                self.gesture.orbit.0 += me.x - ox;
                self.gesture.orbit.1 += me.y - oy;
            }
            None => {}
            Some(o) => {
                let before = (ox - o.x).hypot(oy - o.y).max(1.0);
                let after = (me.x - o.x).hypot(me.y - o.y).max(1.0);
                self.gesture.zoom *= after / before;
                self.gesture.pan.0 += (me.x - ox) / 2.0;
                self.gesture.pan.1 += (me.y - oy) / 2.0;
            }
        }
    }

    fn released(&mut self, p: &Pointer, t: f64) {
        if let Owner::Gestes(g) = p.owner {
            if let Some(m) = self.moteurs.get_mut(&g) {
                m.lever(p.id, t, &self.reglages_gestes);
            }
            return;
        }
        let Owner::Widget(w) = p.owner else { return };
        // Même si sa zone n'est pas encore déclarée : celle d'un appui long vient de naître
        self.drags.remove(&w);
        if p.slid {
            // Un curseur tiré s'arrête où le doigt s'est levé, même entre deux images
            if matches!(self.region(w).map(|r| r.sense), Some(Sense::Curseur { .. })) {
                self.clic_pos.push((w, p.x, p.y));
            }
            return;
        }
        self.clicks.push(w);
        self.clic_pos.push((w, p.x, p.y));
        match self.last_tap {
            Some((prev, at)) if prev == w && t - at < DOUBLE_TAP_S => {
                self.double_taps.push(w);
                self.last_tap = None;
            }
            _ => self.last_tap = Some((w, t)),
        }
    }

    /// Vrai une fois après une image qui a reçu un événement. Un widget apprend qu'il
    /// est touché en se dessinant : l'état change donc après son dessin, et sans une
    /// image de plus, l'écran resterait en retard jusqu'au prochain événement.
    pub fn a_redessiner(&mut self) -> bool {
        std::mem::take(&mut self.agite)
    }

    /// Vrai si l'image en cours suit un événement.
    pub fn agite(&self) -> bool {
        self.agite
    }

    pub fn set_clip(&mut self, clip: Option<Rect>) {
        self.clip = clip;
    }

    pub fn region_add(&mut self, id: Id, rect: Rect, sense: Sense) {
        self.next.push(Region { id, rect, clip: self.clip, sense });
    }

    /// Zone cliquable ; vrai à l'image qui suit l'appui.
    pub fn click(&mut self, id: Id, rect: Rect, scroll: Option<Id>) -> bool {
        self.region_add(id, rect, Sense::Click { scroll });
        self.clicked(id)
    }

    pub fn clicked(&self, id: Id) -> bool {
        self.clicks.contains(&id)
    }

    /// Où le doigt s'est levé, si `id` vient d'être cliqué.
    pub fn clic_en(&self, id: Id) -> Option<(f32, f32)> {
        self.clic_pos.iter().rev().find(|c| c.0 == id).map(|c| (c.1, c.2))
    }

    pub fn double_tapped(&self, id: Id) -> bool {
        self.double_taps.contains(&id)
    }

    /// Où est le doigt, si un appui long vient de se faire sur le texte `id`.
    pub fn appui_long(&self, id: Id) -> Option<(f32, f32)> {
        self.appuis_longs.iter().find(|a| a.0 == id).map(|a| (a.1, a.2))
    }

    /// Vrai si une sélection de texte se voit.
    pub fn selection_visible(&self) -> bool {
        self.saisie.selection.is_some_and(|k| self.region(k).is_some())
    }

    /// Zone pilotée au doigt : position courante du doigt tant qu'il est posé.
    pub fn drag(&mut self, id: Id, rect: Rect) -> Option<Drag> {
        self.region_add(id, rect, Sense::Drag);
        self.drags.get(&id).copied()
    }

    /// Curseur : où le mettre, tant qu'un doigt le tire, ou quand un toucher vient de le placer.
    pub fn curseur(&mut self, id: Id, rect: Rect, scroll: Id) -> Option<f32> {
        self.region_add(id, rect, Sense::Curseur { scroll });
        self.drags.get(&id).map(|d| d.x).or_else(|| self.clic_en(id).map(|c| c.0))
    }

    pub fn appuis(&self) -> &[(f32, f32)] {
        &self.appuis
    }

    /// Oublie ceux tombés dans `r` : ce qui s'y montre couvre le reste.
    pub fn couvrir(&mut self, r: Rect) {
        self.appuis.retain(|&(x, y)| !r.contains(x, y));
    }

    /// Le nombre de doigts posés.
    pub fn doigts(&self) -> usize {
        self.pointers.len()
    }

    pub fn pressed(&self, id: Id) -> bool {
        self.pointers.iter().any(|p| p.owner == Owner::Widget(id))
    }

    pub fn take_scroll(&mut self, id: Id) -> f32 {
        self.scrolls.remove(&id).unwrap_or(0.0)
    }

    /// Fait défiler la zone `id` à la prochaine image ; `dy` positif remonte vers le début.
    pub fn defiler(&mut self, id: Id, dy: f32) {
        *self.scrolls.entry(id).or_insert(0.0) += dy;
    }

    pub fn take_gesture(&mut self) -> Gesture {
        std::mem::take(&mut self.gesture)
    }

    /// Fin d'image : les zones déclarées deviennent celles qui reçoivent les doigts.
    pub fn end_frame(&mut self) {
        std::mem::swap(&mut self.regions, &mut self.next);
        self.next.clear();
        self.clip = None;
        self.socle = None;
        self.appuis.clear();
        self.clicks.clear();
        self.clic_pos.clear();
        self.double_taps.clear();
        self.appuis_longs.clear();
        self.anneaux.clear();
        // Les gestes que personne n'a lus sont perdus ; les moteurs des zones disparues
        // s'arrêtent au lever du doigt
        self.recus.clear();
        let zones = &self.regions;
        self.moteurs.retain(|id, m| m.apercu().is_some() || zones.iter().any(|r| r.id == *id));
        // Un texte long qui n'est plus dessiné ne garde que sa place
        self.longs.iter_mut().filter(|(id, _)| !zones.iter().any(|r| r.id == **id)).for_each(|(_, e)| e.alleger());
    }

    /// Oublie où en étaient les surfaces d'un exemplaire fermé.
    pub fn oublier(&mut self, exemplaire: Id, defilements: &mut crate::widgets::Scrolls) {
        let (surfaces, longs) = (&mut self.surfaces, &mut self.longs);
        surfaces.retain(|s, e| {
            if *e == exemplaire {
                defilements.remove(s);
                longs.retain(|_, t| t.surface != *s);
            }
            *e != exemplaire
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BTN: Id = id("btn");
    const SCROLL: Id = id("scroll");
    const SLIDER: Id = id("slider");

    fn ui() -> Ui {
        let mut u = Ui::new(1.0);
        u.region_add(id("panel"), Rect::new(0., 0., 300., 300.), Sense::Sink);
        u.region_add(SCROLL, Rect::new(0., 0., 300., 200.), Sense::Scroll);
        u.region_add(BTN, Rect::new(10., 10., 100., 40.), Sense::Click { scroll: Some(SCROLL) });
        u.region_add(SLIDER, Rect::new(10., 100., 100., 40.), Sense::Drag);
        u.end_frame();
        u
    }

    fn down(u: &mut Ui, i: i32, x: f32, y: f32) {
        u.event(Event::Down { id: i, x, y }, 0.0);
    }

    #[test]
    fn une_image_de_plus_suit_chaque_evenement() {
        let mut u = ui();
        assert!(!u.a_redessiner());
        down(&mut u, 0, 20., 20.);
        u.event(Event::Up { id: 0 }, 0.1);
        assert!(u.clicked(BTN));
        u.end_frame();
        assert!(u.a_redessiner());
        // L'image suivante n'a rien reçu : la boucle peut s'endormir
        assert!(!u.a_redessiner());
    }

    #[test]
    fn appui_bref_sur_un_bouton() {
        let mut u = ui();
        down(&mut u, 0, 20., 20.);
        assert!(u.pressed(BTN));
        u.event(Event::Up { id: 0 }, 0.1);
        assert!(u.clicked(BTN));
        assert!(!u.pressed(BTN));
    }

    #[test]
    fn glisser_depuis_un_bouton_fait_defiler_sans_cliquer() {
        let mut u = ui();
        down(&mut u, 0, 20., 20.);
        u.event(Event::Move { id: 0, x: 20., y: 40. }, 0.1);
        u.event(Event::Move { id: 0, x: 20., y: 60. }, 0.1);
        assert_eq!(u.take_scroll(SCROLL), 20.0);
        u.event(Event::Up { id: 0 }, 0.2);
        assert!(!u.clicked(BTN));
    }

    #[test]
    fn un_curseur_se_tire_de_cote_et_laisse_defiler() {
        const C: Id = id("curseur");
        let r = Rect::new(10., 100., 100., 40.);
        let mut u = Ui::new(1.0);
        let image = |u: &mut Ui| {
            u.region_add(SCROLL, Rect::new(0., 0., 300., 200.), Sense::Scroll);
            let x = u.curseur(C, r, SCROLL);
            u.end_frame();
            x
        };
        image(&mut u);
        // Vers le haut : la page défile, rien ne se règle
        down(&mut u, 0, 50., 110.);
        assert_eq!(image(&mut u), None);
        u.event(Event::Move { id: 0, x: 52., y: 90. }, 0.1);
        u.event(Event::Move { id: 0, x: 90., y: 70. }, 0.1);
        assert_eq!((image(&mut u), u.take_scroll(SCROLL)), (None, -20.0));
        u.event(Event::Up { id: 0 }, 0.2);
        assert_eq!(image(&mut u), None);
        // De côté : il suit le doigt, même sorti de sa zone, puis reste où il l'a laissé
        down(&mut u, 0, 50., 110.);
        u.event(Event::Move { id: 0, x: 70., y: 112. }, 0.3);
        assert_eq!(image(&mut u), Some(70.));
        u.event(Event::Move { id: 0, x: 80., y: 190. }, 0.3);
        u.event(Event::Up { id: 0 }, 0.4);
        assert_eq!((image(&mut u), image(&mut u), u.take_scroll(SCROLL)), (Some(80.), None, 0.0));
        // Un toucher le place quand le doigt se lève
        down(&mut u, 0, 30., 110.);
        assert_eq!(image(&mut u), None);
        u.event(Event::Up { id: 0 }, 0.5);
        assert_eq!((image(&mut u), image(&mut u)), (Some(30.), None));
    }

    #[test]
    fn une_poignee_capture_son_doigt_hors_de_la_zone() {
        let mut u = ui();
        down(&mut u, 0, 20., 110.);
        assert_eq!(u.drags.get(&SLIDER).map(|d| d.x), Some(20.));
        u.event(Event::Move { id: 0, x: 900., y: 900. }, 0.1);
        assert_eq!(u.drags.get(&SLIDER).map(|d| d.x), Some(900.));
        u.event(Event::Up { id: 0 }, 0.2);
        assert!(u.drags.is_empty());
    }

    #[test]
    fn double_appui() {
        let mut u = ui();
        for t in [0.0, 0.2] {
            down(&mut u, 0, 20., 20.);
            u.event(Event::Up { id: 0 }, t);
        }
        assert!(u.double_tapped(BTN));
    }

    #[test]
    fn un_doigt_tourne_deux_doigts_zooment() {
        let mut u = ui();
        down(&mut u, 0, 500., 500.);
        u.event(Event::Move { id: 0, x: 530., y: 500. }, 0.1);
        u.event(Event::Move { id: 0, x: 540., y: 510. }, 0.1);
        let g = u.take_gesture();
        assert_eq!(g.orbit, (40., 10.)); // le geste démarre avec le mouvement qui franchit le seuil
        assert_eq!(g.at, Some((500., 500.)));
        down(&mut u, 1, 640., 510.);
        u.event(Event::Move { id: 1, x: 740., y: 510. }, 0.2);
        let g = u.take_gesture();
        assert_eq!(g.orbit, (0., 0.));
        assert!((g.zoom - 2.0).abs() < 1e-5);
    }

    #[test]
    fn le_fond_d_un_panneau_ne_touche_pas_la_3d() {
        let mut u = ui();
        down(&mut u, 0, 250., 250.);
        u.event(Event::Move { id: 0, x: 290., y: 290. }, 0.1);
        assert_eq!(u.take_gesture(), Gesture::default());
    }

    #[test]
    fn deux_doigts_deux_boutons() {
        let mut u = ui();
        down(&mut u, 0, 20., 20.);
        down(&mut u, 1, 20., 110.);
        assert!(u.pressed(BTN) && u.pressed(SLIDER));
    }
}
