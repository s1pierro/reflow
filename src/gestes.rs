//! Les gestes TnT (docs/contrat.md, point 5) : une machine à états par zone, qui transforme
//! les doigts en gestes. Portée de Flow, elle-même tirée de tnt.js
//! (github.com/s1pierro/tnt.js).
//!
//! ```text
//! Repos ─(1 doigt)─► Tap ─(durée)─► Appui ─(durée)─► AppuiLong
//!                     │                 └──(glisse)──► annulation, Repos
//!                     ├─(glisse)─► Saisie ─(lever)─► Repos
//!                     └─(2e doigt)─► Pincement ─(lever)─► Repos
//! 5 doigts : tout geste est annulé.
//! ```
//!
//! Le curseur déporté, si la zone le demande : il apparaît au départ du doigt, puis le suit
//! au bout d'une barre rigide. Le doigt ne cache plus le point de travail.
//!
//! Ici, tout est en pixels de l'écran. `Ui` tient un `Moteur` par zone ; `tnt` traduit les
//! gestes dans les mesures de la surface et les donne au module.

use crate::contrat::{Geste, Nature, Phase};
use crate::draw::Rect;
use crate::widgets::Cx;

/// Les réglages des gestes, communs à toutes les fenêtres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReglagesGestes {
    /// La longueur de la barre du curseur déporté, en dp ; glisser d'autant le fait sortir.
    pub dist: f32,
    /// La durée qui sépare le tap de l'appui, puis l'appui de l'appui long, en s.
    pub appui: f32,
    pub appui_long: f32,
    /// Montrer le geste en cours : contact, durée, barre et curseur.
    pub retour: bool,
}

impl Default for ReglagesGestes {
    fn default() -> ReglagesGestes {
        ReglagesGestes { dist: 60.0, appui: 0.5, appui_long: 1.5, retour: true }
    }
}

/// Sans curseur déporté, le glissement qui engage la saisie (ou annule un appui), en dp.
pub const SEUIL: f32 = 10.0;

impl ReglagesGestes {
    /// Ramène les réglages dans leurs bornes, l'appui long après l'appui.
    pub fn borner(mut self) -> ReglagesGestes {
        self.dist = self.dist.clamp(24.0, 160.0);
        self.appui = self.appui.clamp(0.15, 1.5);
        self.appui_long = self.appui_long.clamp(self.appui + 0.2, 4.0);
        self
    }
}

/// Ce qu'une zone fait des doigts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mode {
    Direct,
    /// Avec le curseur déporté.
    Deporte,
    /// Pas de gestes : la place de chaque doigt, telle quelle.
    Brut,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Etat {
    Repos,
    Tap,
    Appui,
    AppuiLong,
    Saisie,
    Pincement,
}

type P = (f32, f32);

/// Ce qu'il faut pour montrer le geste en cours d'une zone.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Apercu {
    pub etat: Etat,
    pub doigt: P,
    pub second: Option<P>,
    /// Le curseur déporté.
    pub curseur: Option<P>,
    /// Le temps écoulé depuis le contact, en s.
    pub duree: f32,
}

/// La machine à états d'une zone.
#[derive(Clone, Debug)]
pub struct Moteur {
    etat: Etat,
    /// Les doigts suivis par le geste en cours : le premier, puis le second.
    doigts: Vec<(i32, P)>,
    /// Tous les doigts posés sur la zone, suivis ou non.
    poses: usize,
    debut: f64,
    maintenant: f64,
    depart: P,
    /// Le plus grand écart du doigt à son départ.
    ecart: f32,
    /// Le point que tient la saisie : le doigt, ou le curseur déporté.
    point: P,
    barre: f32,
    vitesse: P,
    /// Le dernier point, et son instant, d'où la vitesse a été mesurée.
    repere: (P, f64),
    /// L'écart des deux doigts, leur angle et leur centre, à l'événement précédent.
    paire: (f32, f32, P),
    sortie: Vec<Geste>,
}

fn dist(a: P, b: P) -> f32 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

/// Le point à `d` de `p`, dans la direction de `vers`.
fn au_bout(p: P, vers: P, d: f32) -> P {
    let n = dist(p, vers).max(1e-4);
    (p.0 + (vers.0 - p.0) / n * d, p.1 + (vers.1 - p.1) / n * d)
}

/// L'écart, l'angle et le centre de deux doigts.
fn paire(a: P, b: P) -> (f32, f32, P) {
    (dist(a, b).max(1.0), (b.1 - a.1).atan2(b.0 - a.0), ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0))
}

/// Un angle ramené au demi-tour le plus proche, en radians.
pub fn demi_tour(a: f32) -> f32 {
    use std::f32::consts::{PI, TAU};
    (a + PI).rem_euclid(TAU) - PI
}

impl Default for Moteur {
    fn default() -> Moteur {
        let o = (0.0, 0.0);
        Moteur { etat: Etat::Repos, doigts: Vec::new(), poses: 0, debut: 0.0, maintenant: 0.0, depart: o, ecart: 0.0, point: o, barre: 0.0, vitesse: o, repere: (o, 0.0), paire: (1.0, 0.0, o), sortie: Vec::new() }
    }
}

impl Moteur {
    fn passer(&mut self, e: Etat) {
        self.etat = e;
        if e == Etat::Repos {
            // Les doigts encore posés ne comptent plus pour ce geste
            self.doigts.clear();
        }
    }

    /// Un geste au point `p`, sans mouvement.
    fn geste(&self, nature: Nature, phase: Phase, p: P) -> Geste {
        Geste {
            nature,
            phase,
            x: p.0,
            y: p.1,
            dx: 0.0,
            dy: 0.0,
            vx: 0.0,
            vy: 0.0,
            x0: self.depart.0,
            y0: self.depart.1,
            duree: (self.maintenant - self.debut) as f32,
            intensite: 0.0,
            precision: self.ecart,
            echelle: 1.0,
            angle: 0.0,
        }
    }

    /// Les gestes depuis le dernier appel.
    pub fn prendre(&mut self) -> Vec<Geste> {
        std::mem::take(&mut self.sortie)
    }

    pub fn apercu(&self) -> Option<Apercu> {
        let doigt = self.doigts.first().filter(|_| self.etat != Etat::Repos)?.1;
        Some(Apercu {
            etat: self.etat,
            doigt,
            second: self.doigts.get(1).map(|d| d.1),
            curseur: (self.etat == Etat::Saisie && self.barre > 0.0).then_some(self.point),
            duree: (self.maintenant - self.debut) as f32,
        })
    }

    /// Vrai tant qu'un changement d'état dépend du temps qui passe.
    pub fn en_attente(&self) -> bool {
        matches!(self.etat, Etat::Tap | Etat::Appui)
    }

    pub fn poser(&mut self, id: i32, p: P, t: f64, r: &ReglagesGestes) {
        self.poses += 1;
        self.temps(t, r);
        if self.poses >= 5 {
            return self.interrompre();
        }
        match self.etat {
            Etat::Repos => {
                self.doigts = vec![(id, p)];
                (self.debut, self.depart, self.ecart, self.point) = (t, p, 0.0, p);
                self.passer(Etat::Tap);
            }
            Etat::Tap => {
                self.doigts.push((id, p));
                self.paire = paire(self.doigts[0].1, p);
                let centre = self.paire.2;
                (self.debut, self.depart, self.ecart, self.point) = (t, centre, 0.0, centre);
                self.passer(Etat::Pincement);
                self.sortie.push(self.geste(Nature::Pincement, Phase::Debut, centre));
            }
            _ => {}
        }
    }

    /// `barre` : la longueur de celle du curseur déporté, 0 sans lui ; `seuil` : le glissement
    /// qui engage la saisie ; en pixels.
    pub fn bouger(&mut self, id: i32, p: P, t: f64, r: &ReglagesGestes, barre: f32, seuil: f32) {
        self.temps(t, r);
        let Some(i) = self.doigts.iter().position(|f| f.0 == id) else { return };
        self.doigts[i].1 = p;
        match self.etat {
            Etat::Tap | Etat::Appui | Etat::AppuiLong => {
                self.ecart = self.ecart.max(dist(p, self.depart));
                if self.ecart < seuil {
                    return;
                }
                if self.etat != Etat::Tap {
                    self.point = p;
                    return self.interrompre();
                }
                self.barre = barre;
                self.point = au_bout(p, self.depart, barre);
                self.depart = self.point;
                (self.vitesse, self.repere) = ((0.0, 0.0), (self.point, t));
                self.passer(Etat::Saisie);
                self.sortie.push(self.geste(Nature::Saisie, Phase::Debut, self.point));
            }
            Etat::Saisie => {
                let avant = self.point;
                self.point = au_bout(p, avant, self.barre);
                self.ecart = self.ecart.max(dist(self.point, self.depart));
                self.elan(t);
                let g = self.geste(Nature::Saisie, Phase::Suite, self.point);
                self.sortie.push(Geste { dx: self.point.0 - avant.0, dy: self.point.1 - avant.1, vx: self.vitesse.0, vy: self.vitesse.1, ..g });
            }
            Etat::Pincement if self.doigts.len() == 2 => {
                let (ecart, angle, avant) = self.paire;
                self.paire = paire(self.doigts[0].1, self.doigts[1].1);
                let centre = self.paire.2;
                self.point = centre;
                self.ecart = self.ecart.max(dist(centre, self.depart));
                let g = self.geste(Nature::Pincement, Phase::Suite, centre);
                self.sortie.push(Geste { dx: centre.0 - avant.0, dy: centre.1 - avant.1, echelle: self.paire.0 / ecart, angle: demi_tour(self.paire.1 - angle).to_degrees(), ..g });
            }
            _ => {}
        }
    }

    /// La vitesse du point, lissée sur quelques centièmes de seconde.
    fn elan(&mut self, t: f64) {
        let (p, avant) = self.repere;
        let dt = (t - avant) as f32;
        // Plusieurs positions du même instant n'en font qu'une
        if dt < 0.004 {
            return;
        }
        let k = (dt / 0.04).min(1.0);
        self.vitesse.0 += ((self.point.0 - p.0) / dt - self.vitesse.0) * k;
        self.vitesse.1 += ((self.point.1 - p.1) / dt - self.vitesse.1) * k;
        self.repere = (self.point, t);
    }

    pub fn lever(&mut self, id: i32, t: f64, r: &ReglagesGestes) {
        self.poses = self.poses.saturating_sub(1);
        self.temps(t, r);
        let Some(i) = self.doigts.iter().position(|f| f.0 == id) else { return };
        let p = self.doigts[i].1;
        let dt = (t - self.debut) as f32;
        let g = match self.etat {
            // Classé par la durée : aucun relâché ne se perd
            Etat::Tap | Etat::Appui | Etat::AppuiLong => {
                let (nature, intensite) = if dt < r.appui {
                    (Nature::Tap, dt / r.appui)
                } else if dt < r.appui_long {
                    (Nature::Appui, (dt - r.appui) / (r.appui_long - r.appui))
                } else {
                    (Nature::AppuiLong, 1.0)
                };
                Geste { intensite: intensite.clamp(0.0, 1.0), ..self.geste(nature, Phase::Fin, p) }
            }
            Etat::Saisie => {
                // Arrêté avant d'être levé, le doigt ne lance rien
                let (vx, vy) = if t - self.repere.1 > 0.1 { (0.0, 0.0) } else { self.vitesse };
                Geste { vx, vy, ..self.geste(Nature::Saisie, Phase::Fin, self.point) }
            }
            Etat::Pincement => self.geste(Nature::Pincement, Phase::Fin, self.point),
            Etat::Repos => return,
        };
        self.sortie.push(g);
        self.passer(Etat::Repos);
    }

    /// Le temps passe : tap, puis appui, puis appui long.
    pub fn temps(&mut self, t: f64, r: &ReglagesGestes) {
        self.maintenant = t;
        let dt = (t - self.debut) as f32;
        if self.etat == Etat::Tap && dt >= r.appui {
            self.passer(Etat::Appui);
        }
        if self.etat == Etat::Appui && dt >= r.appui_long {
            self.passer(Etat::AppuiLong);
        }
    }

    /// Le geste en cours ne compte pas.
    fn interrompre(&mut self) {
        if self.etat != Etat::Repos {
            self.sortie.push(self.geste(Nature::Annulation, Phase::Fin, self.point));
        }
        self.passer(Etat::Repos);
    }

    /// Le système a repris les doigts, ou le module vient d'être remplacé : tout s'arrête.
    pub fn annuler(&mut self) {
        self.poses = 0;
        self.interrompre();
    }
}

/// Le retour visuel des gestes en cours, par-dessus tout : sous le doigt, un anneau qui se
/// remplit du tap à l'appui long ; pendant une saisie, le contact, et le curseur déporté au
/// bout de sa barre ; pendant un pincement, le trait entre les doigts.
pub fn dessiner_retour(cx: &mut Cx) {
    let r = cx.ui.reglages_gestes;
    if !r.retour {
        return;
    }
    let (d, col) = (cx.dp, cx.couleurs());
    let (q, tau) = (std::f32::consts::FRAC_PI_2, std::f32::consts::TAU);
    let voile = |c: [u8; 4], a: u8| [c[0], c[1], c[2], a];
    let rond = |cx: &mut Cx, p: P, rayon: f32, c: [u8; 4]| cx.dl.rrect(Rect::new(p.0 - rayon, p.1 - rayon, 2.0 * rayon, 2.0 * rayon), rayon, c);
    for a in cx.ui.gestes_actifs() {
        let (x, y) = a.doigt;
        match a.etat {
            Etat::Tap | Etat::Appui | Etat::AppuiLong => {
                // Le premier tour jusqu'à l'appui, le second jusqu'à l'appui long
                let rayon = 38.0 * d;
                cx.dl.secteur([x, y], rayon - 3.0 * d, rayon, -q, tau - q, 0.0, voile(col.texte, 50));
                let (k, teinte) = match a.etat {
                    Etat::Tap => (a.duree / r.appui, voile(col.texte, 160)),
                    Etat::Appui => ((a.duree - r.appui) / (r.appui_long - r.appui), col.accent),
                    _ => (1.0, [0xE0, 0x3A, 0x3A, 255]),
                };
                let k = k.clamp(0.0, 1.0);
                if k > 0.0 {
                    cx.dl.secteur([x, y], rayon - 3.0 * d, rayon, -q, tau * k - q, 0.0, teinte);
                }
                rond(cx, a.doigt, 5.0 * d, voile(teinte, 200));
            }
            Etat::Saisie => {
                rond(cx, a.doigt, 12.0 * d, voile(col.accent, 80));
                if let Some(c) = a.curseur {
                    cx.dl.line([x, y], [c.0, c.1], 2.0 * d, voile(col.accent, 180));
                    rond(cx, c, 8.0 * d, col.surface);
                    cx.dl.secteur([c.0, c.1], 5.0 * d, 8.0 * d, -q, tau - q, 0.0, col.accent);
                    rond(cx, c, 1.5 * d, col.accent);
                }
            }
            Etat::Pincement => {
                let Some(b) = a.second else { continue };
                cx.dl.line([x, y], [b.0, b.1], 2.0 * d, voile(col.accent, 140));
                rond(cx, a.doigt, 12.0 * d, voile(col.accent, 70));
                rond(cx, b, 12.0 * d, voile(col.accent, 70));
                rond(cx, paire(a.doigt, b).2, 4.0 * d, col.accent);
            }
            Etat::Repos => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const R: ReglagesGestes = ReglagesGestes { dist: 60.0, appui: 0.5, appui_long: 1.5, retour: true };

    fn natures(m: &mut Moteur) -> Vec<(Nature, Phase)> {
        m.prendre().iter().map(|g| (g.nature, g.phase)).collect()
    }

    #[test]
    fn le_lever_classe_l_appui_par_sa_duree() {
        for (t, n) in [(0.1, Nature::Tap), (0.8, Nature::Appui), (2.0, Nature::AppuiLong)] {
            let mut m = Moteur::default();
            m.poser(0, (10., 10.), 0.0, &R);
            m.lever(0, t, &R);
            assert_eq!(natures(&mut m), [(n, Phase::Fin)]);
        }
    }

    #[test]
    fn une_saisie_suit_le_doigt_et_garde_son_elan() {
        let mut m = Moteur::default();
        m.poser(0, (0., 0.), 0.0, &R);
        for i in 1..=10 {
            m.bouger(0, (20. * i as f32, 0.), 0.01 * i as f64, &R, 0.0, 10.0);
        }
        m.lever(0, 0.11, &R);
        let g = m.prendre();
        assert_eq!((g[0].phase, g[1].dx, g[10].nature), (Phase::Debut, 20.0, Nature::Saisie));
        assert!(g[10].vx > 1500.0, "{:?}", g[10]);
        // Le curseur déporté part du point de contact et reste à 60 du doigt
        m.poser(0, (0., 0.), 1.0, &R);
        m.bouger(0, (60., 0.), 1.1, &R, 60.0, 60.0);
        m.bouger(0, (100., 0.), 1.2, &R, 60.0, 60.0);
        let g = m.prendre();
        assert_eq!(((g[0].x, g[0].y), g[1].x), ((0., 0.), 40.));
    }

    #[test]
    fn deux_doigts_grandissent_et_tournent() {
        let mut m = Moteur::default();
        m.poser(0, (0., 0.), 0.0, &R);
        m.poser(1, (100., 0.), 0.1, &R);
        m.bouger(1, (0., 200.), 0.2, &R, 0.0, 10.0);
        let g = m.prendre()[1];
        assert!((g.echelle - 2.0).abs() < 1e-4 && (g.angle - 90.0).abs() < 1e-3);
        // Cinq doigts : le geste ne compte pas
        for i in 2..5 {
            m.poser(i, (0., 0.), 0.3, &R);
        }
        assert_eq!(natures(&mut m), [(Nature::Annulation, Phase::Fin)]);
    }
}
