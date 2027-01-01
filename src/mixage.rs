//! La table de mixage : le volume de l'ensemble, puis de chaque module, chacun avec son niveau en
//! direct et son bouton muet. Les entrées d'un module se déplient dessous.

use crate::draw::Rect;
use crate::son::{self, Voie, VueVoie};
use crate::ui::{id, sub_id, Id};
use crate::widgets::{Cx, Icon, Scrolls};
use std::collections::BTreeSet;

const ZONE: Id = id("mixage");
/// Le plus faible niveau montré, en décibels.
const FOND: f32 = -48.0;

#[derive(Default)]
pub struct Table {
    /// Les modules dont on voit les entrées.
    depliees: BTreeSet<String>,
    /// Où toucher, pour le pilote.
    pub places: Vec<(String, Rect)>,
}

impl Table {
    /// Rend la hauteur de ce qu'elle montre.
    pub fn montrer(&mut self, cx: &mut Cx, scrolls: &mut Scrolls, r: Rect) -> Option<f32> {
        self.places.clear();
        let mut b = cx.body(ZONE, r, scrolls);
        let (general, modules) = son::vues();
        self.voie(cx, &mut b, &general, None);
        if modules.is_empty() {
            cx.paragraph(&mut b, "Aucun module ouvert n'a de son.");
        }
        for m in &modules {
            // Une entrée seule, laissée telle quelle, ne dirait rien de plus que son module
            let seule = m.entrees.len() == 1 && m.entrees[0].voie == Voie::default();
            let ouverte = self.depliees.contains(&m.cle) && !seule;
            if self.voie(cx, &mut b, m, (!seule).then_some(ouverte)) && !self.depliees.remove(&m.cle) {
                self.depliees.insert(m.cle.clone());
            }
            if ouverte {
                let retrait = 20.0 * cx.dp;
                (b.x, b.w) = (b.x + retrait, b.w - retrait);
                for e in &m.entrees {
                    self.voie(cx, &mut b, e, None);
                }
                (b.x, b.w) = (b.x - retrait, b.w + retrait);
            }
        }
        if let Some(e) = son::erreur() {
            cx.paragraph(&mut b, &format!("Android refuse la sortie du son : {e}."));
        }
        cx.body_end(b, scrolls);
        scrolls.get(&ZONE).map(|s| s.1)
    }

    /// Une voie : muet, volume, niveau. `ouverte` : ses entrées sont dépliées, ou non ; rien, elle
    /// n'en montre pas. Vrai si on vient de toucher son nom, qui les déplie et les replie.
    fn voie(&mut self, cx: &mut Cx, b: &mut crate::widgets::Body, v: &VueVoie, ouverte: Option<bool>) -> bool {
        let (d, c, k, y) = (cx.dp, cx.couleurs(), sub_id(ZONE, id(&v.cle) as usize), b.y);
        let mut neuve = v.voie;
        let shown = if v.voie.muet { "muet".to_string() } else { format!("{:.0} %", v.voie.volume * 100.0) };
        // À gauche du curseur, la place du bouton muet
        let marge = (cx.commande() + cx.ecart()).min(b.w * 0.4);
        (b.x, b.w) = (b.x + marge, b.w - marge);
        cx.slider(b, sub_id(k, 0), &v.nom, &shown, &mut neuve.volume, 0.0, 1.0);
        (b.x, b.w) = (b.x - marge, b.w + marge);
        neuve.volume = (neuve.volume * 100.0).round() / 100.0;
        // Bouger le curseur rend le son
        neuve.muet &= neuve.volume == v.voie.volume;
        let case = Rect::new(b.x - b.bord, y, b.bord + marge, b.y - y);
        if cx.ui.click(sub_id(k, 1), case, Some(b.id())) {
            neuve.muet = !neuve.muet;
        }
        let cote = 24.0 * d;
        let (icone, teinte) = if neuve.muet { (Icon::Muet, c.pale) } else { (Icon::Son, c.accent) };
        cx.icon(Rect::new(b.x, case.cy() - cote / 2.0, cote, cote), icone, teinte);
        if neuve != v.voie {
            son::regler_voie(&v.cle, neuve);
        }
        // Le niveau, sous le curseur
        let (x0, x1, h) = (b.x + marge + 11.0 * d, b.x + b.w - 11.0 * d, 3.0 * d);
        let part = (1.0 - 20.0 * v.niveau.max(1e-6).log10() / FOND).clamp(0.0, 1.0);
        cx.dl.rrect(Rect::new(x0, b.y - 6.0 * d, x1 - x0, h), h / 2.0, c.puce);
        cx.dl.rrect(Rect::new(x0, b.y - 6.0 * d, (x1 - x0) * part, h), h / 2.0, c.accent);
        self.places.push((format!("muet « {} »", v.cle), case));
        self.places.push((format!("volume « {} »", v.cle), Rect::new(x0, b.y - 32.0 * d, x1 - x0, 24.0 * d)));
        let Some(ouverte) = ouverte else { return false };
        // Un chevron après le nom, vers le bas quand les entrées sont dépliées
        let (x, h) = (b.x + marge + cx.measure(&v.nom, 16.0) + 16.0 * d, 32.0 * d * cx.theme.texte);
        let bouton = Rect::new(b.x + marge, y, x + 16.0 * d - b.x - marge, h);
        let touche = cx.ui.click(sub_id(k, 2), bouton, Some(b.id()));
        let cy = y + 16.0 * d * cx.theme.texte;
        let s = if ouverte { [[-5.0, -2.5], [0.0, 2.5], [5.0, -2.5]] } else { [[-2.5, -5.0], [2.5, 0.0], [-2.5, 5.0]] }.map(|p| [x + p[0] * d, cy + p[1] * d]);
        cx.dl.line(s[0], s[1], 2.0 * d, c.pale);
        cx.dl.line(s[1], s[2], 2.0 * d, c.pale);
        self.places.push((format!("entrées « {} »", v.cle), bouton));
        touche
    }
}
