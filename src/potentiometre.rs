//! Le potentiomètre rond (docs/contrat.md, point 3) : une valeur réglée sur plusieurs ordres
//! de grandeur d'un seul geste. Le doigt le saisit au centre ; le rayon choisit le palier,
//! le plus grand près du centre ; tourner autour change la valeur, dix crans par tour.

use crate::draw::{Color, Rect};
use crate::gestes::demi_tour;
use crate::ui::Id;
use crate::widgets::Cx;
use std::f32::consts::TAU;

/// Le rayon du centre, où rien ne change, et la largeur d'un anneau, en dp.
const CENTRE: f32 = 38.0;
const ANNEAU: f32 = 33.0;
/// Le diamètre du bouton au repos, en dp.
pub const BOUTON: f32 = 56.0;

/// Les paliers, des puissances de dix à partir de `10^bas`, et les bornes de la valeur.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Echelle {
    bas: i32,
    nombre: i32,
    min: f64,
    max: f64,
}

impl Echelle {
    /// Rien si le palier ou les bornes n'ont pas de sens ; une borne illisible n'en est pas une.
    pub fn de(palier: f64, nombre: u32, min: f64, max: f64) -> Option<Echelle> {
        if !palier.is_finite() || palier <= 0.0 || min >= max {
            return None;
        }
        let borne = |v: f64, sinon: f64| if v.is_nan() { sinon } else { v };
        Some(Echelle {
            bas: palier.log10().round().clamp(-9.0, 9.0) as i32,
            nombre: nombre.clamp(1, 6) as i32,
            min: borne(min, f64::NEG_INFINITY),
            max: borne(max, f64::INFINITY),
        })
    }

    fn decimales(&self) -> usize {
        self.bas.min(0).unsigned_abs() as usize
    }

    /// La puissance de dix d'un anneau : la plus grande au centre.
    fn exposant(&self, anneau: usize) -> i32 {
        self.bas + self.nombre - 1 - anneau as i32
    }

    /// `crans` de plus sur cet anneau ; ce qui s'affiche est la valeur exacte.
    fn avancer(&self, v: f64, anneau: usize, crans: f64) -> f64 {
        let k = 10f64.powi(self.decimales() as i32);
        let v = if v.is_finite() { v } else { 0.0 };
        (((v + crans * 10f64.powi(self.exposant(anneau))) * k).round() / k).clamp(self.min, self.max)
    }

    /// La valeur en trois morceaux, celui du milieu étant le chiffre de l'anneau, ajouté
    /// d'un zéro s'il manque : 7 se lit « 07 » quand on règle les dizaines.
    pub fn ecrire(&self, v: f64, anneau: Option<usize>) -> [String; 3] {
        let n = self.decimales();
        let mut s = format!("{:.n$}", v.abs());
        let signe = if v < 0.0 && s.bytes().any(|c| (b'1'..=b'9').contains(&c)) { "-" } else { "" };
        let Some(e) = anneau.map(|a| self.exposant(a)) else { return [format!("{signe}{}", s.replace('.', ",")), String::new(), String::new()] };
        let entiers = |s: &str| s.find('.').unwrap_or(s.len()) as i32;
        while entiers(&s) <= e {
            s.insert(0, '0');
        }
        // Après la virgule, un signe de plus à passer
        let i = (entiers(&s) - 1 - e + (e < 0) as i32) as usize;
        let i = i.min(s.len() - 1);
        [format!("{signe}{}", s[..i].replace('.', ",")), s[i..=i].to_string(), s[i + 1..].replace('.', ",")]
    }

    fn nom(&self, anneau: usize) -> String {
        let e = self.exposant(anneau);
        format!("{:.*}", e.min(0).unsigned_abs() as usize, 10f64.powi(e)).replace('.', ",")
    }
}

/// Un potentiomètre que tient un doigt.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Tour {
    /// Son centre à l'écran, là où il était quand on l'a saisi.
    centre: (f32, f32),
    anneau: Option<usize>,
    angle: f32,
    /// L'angle d'entrée dans l'anneau, et le chemin parcouru depuis.
    entree: f32,
    chemin: f32,
    /// Ce qui manque pour faire un cran.
    reste: f32,
}

impl Tour {
    pub fn saisir(centre: (f32, f32)) -> Tour {
        Tour { centre, anneau: None, angle: 0.0, entree: 0.0, chemin: 0.0, reste: 0.0 }
    }

    /// Le doigt est en (x, y) : la nouvelle valeur.
    pub fn tourner(&mut self, e: &Echelle, v: f64, x: f32, y: f32, dp: f32) -> f64 {
        let (dx, dy) = (x - self.centre.0, y - self.centre.1);
        let place = (dx.hypot(dy) / dp - CENTRE) / ANNEAU;
        // Sur un bord, l'anneau en cours a l'avantage : le doigt tremble
        let garde = self.anneau.is_some_and(|a| place > a as f32 - 0.12 && (place < a as f32 + 1.12 || a as i32 == e.nombre - 1));
        let anneau = if garde { self.anneau } else { (place >= 0.0).then(|| (place as usize).min(e.nombre as usize - 1)) };
        let angle = dy.atan2(dx);
        if anneau != self.anneau {
            *self = Tour { centre: self.centre, anneau, angle, entree: angle, chemin: 0.0, reste: 0.0 };
            return v;
        }
        let Some(a) = anneau else { return v };
        let d = demi_tour(angle - self.angle);
        self.angle = angle;
        self.chemin += d;
        self.reste += d / TAU * 10.0;
        let crans = self.reste.trunc();
        self.reste -= crans;
        if crans == 0.0 {
            v
        } else {
            e.avancer(v, a, crans as f64)
        }
    }
}

/// Ce qui se dessine par-dessus les fenêtres tant que le doigt tient.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Anneaux {
    tour: Tour,
    echelle: Echelle,
    valeur: f64,
    doigt: (f32, f32),
}

fn rond(cx: &mut Cx, c: (f32, f32), r: f32, teinte: Color) {
    cx.dl.rrect(Rect::new(c.0 - r, c.1 - r, 2.0 * r, 2.0 * r), r, teinte);
}

/// La valeur au centre de `c`, dans `large` pixels, son chiffre réglé à l'accent.
fn valeur(cx: &mut Cx, c: (f32, f32), large: f32, morceaux: &[String; 3], taille: f32) {
    let col = cx.couleurs();
    let w = cx.measure(&morceaux.concat(), taille);
    let taille = (taille * (large / w.max(1.0)).min(1.0)).max(8.0);
    let mut x = c.0 - cx.measure(&morceaux.concat(), taille) / 2.0;
    for (m, teinte) in morceaux.iter().zip([col.texte, col.accent, col.texte]) {
        cx.text_at(x, c.1, m, taille, teinte);
        x += cx.measure(m, taille);
    }
}

/// Le bouton rond, dans le carré `r` : montre la valeur, et la rend, changée ou non. Sans
/// échelle, il ne se saisit pas.
pub fn bouton(cx: &mut Cx, k: Id, r: Rect, echelle: Option<Echelle>, v: f64) -> f64 {
    let (d, col, c) = (cx.dp, cx.couleurs(), (r.cx(), r.cy()));
    let mut neuf = v;
    if let Some(e) = echelle {
        match cx.ui.drag(k, r) {
            Some(g) => {
                let mut t = cx.ui.tours.get(&k).copied().unwrap_or_else(|| Tour::saisir(c));
                neuf = t.tourner(&e, v, g.x, g.y, d);
                cx.ui.tours.insert(k, t);
                cx.ui.anneaux.push(Anneaux { tour: t, echelle: e, valeur: neuf, doigt: (g.x, g.y) });
            }
            None => drop(cx.ui.tours.remove(&k)),
        }
    }
    rond(cx, c, r.w / 2.0, if echelle.is_some() { col.accent } else { col.ligne });
    rond(cx, c, r.w / 2.0 - 2.0 * d, col.puce);
    let texte = echelle.map_or_else(|| [v.to_string().replace('.', ","), String::new(), String::new()], |e| e.ecrire(neuf, None));
    valeur(cx, c, r.w - 12.0 * d, &texte, 16.0);
    neuf
}

/// Les anneaux des potentiomètres tenus, par-dessus tout.
pub fn dessus(cx: &mut Cx) {
    for a in std::mem::take(&mut cx.ui.anneaux) {
        let (d, col, c) = (cx.dp, cx.couleurs(), a.tour.centre);
        let n = a.echelle.nombre as usize;
        let rayon = |i: usize| (CENTRE + ANNEAU * i as f32) * d;
        let fil = d.max(1.0);
        cx.dl.shadow(Rect::new(c.0 - rayon(n), c.1 - rayon(n) + 3.0 * d, 2.0 * rayon(n), 2.0 * rayon(n)), rayon(n), 14.0 * d, col.ombre);
        // Du plus grand au plus petit : chacun recouvre le centre du précédent
        for i in (0..n).rev() {
            let actif = a.tour.anneau == Some(i);
            let r1 = rayon(i + 1);
            rond(cx, c, r1, col.ligne);
            rond(cx, c, r1 - fil, col.surface);
            if actif {
                let [r, g, b, _] = col.accent;
                rond(cx, c, r1 - fil, [r, g, b, 90]);
            }
            for j in 0..10 {
                let (s, co) = (j as f32 / 10.0 * TAU).sin_cos();
                let (p, q) = (r1 - 9.0 * d, r1 - 4.0 * d);
                cx.dl.line([c.0 + s * p, c.1 - co * p], [c.0 + s * q, c.1 - co * q], 1.6 * d, col.pale);
            }
            // Son palier, en bas à gauche, entre deux crans
            let (s, co) = (0.55 * TAU).sin_cos();
            let m = r1 - ANNEAU * 0.55 * d;
            let nom = a.echelle.nom(i);
            let w = cx.measure(&nom, 13.0);
            cx.text_at(c.0 + s * m - w / 2.0, c.1 - co * m, &nom, 13.0, if actif { col.texte } else { col.pale });
        }
        rond(cx, c, rayon(0), col.accent);
        rond(cx, c, rayon(0) - 2.5 * d, col.fond);
        if let Some(i) = a.tour.anneau {
            // Le chemin parcouru depuis l'entrée dans l'anneau, un tour au plus
            let chemin = a.tour.chemin.clamp(-TAU, TAU);
            let (debut, fin) = if chemin < 0.0 { (a.tour.entree + chemin, a.tour.entree) } else { (a.tour.entree, a.tour.entree + chemin) };
            let m = rayon(i) + ANNEAU * 0.5 * d;
            cx.dl.secteur([c.0, c.1], m - 2.5 * d, m + 2.5 * d, debut, fin, 0.0, col.accent);
        }
        let texte = a.echelle.ecrire(a.valeur, a.tour.anneau);
        valeur(cx, c, 2.0 * rayon(0) - 14.0 * d, &texte, 22.0);
        let [r, g, b, _] = col.texte;
        rond(cx, a.doigt, 14.0 * d, [r, g, b, 70]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn aller(t: &mut Tour, e: &Echelle, v: f64, rayon: f32, degres: f32) -> f64 {
        let (s, c) = degres.to_radians().sin_cos();
        t.tourner(e, v, c * rayon, s * rayon, 1.0)
    }

    #[test]
    fn le_rayon_choisit_le_palier_et_le_tour_les_crans() {
        // 10, 1 et 0,1, du centre vers le bord
        let e = Echelle::de(0.1, 3, 0.0, 100.0).unwrap();
        let mut t = Tour::saisir((0., 0.));
        let mut v = 47.3;
        v = aller(&mut t, &e, v, 10., 0.);
        v = aller(&mut t, &e, v, 10., 90.);
        assert_eq!(v, 47.3);
        for a in [0., 40., 80.] {
            v = aller(&mut t, &e, v, CENTRE + 1.5 * ANNEAU, a);
        }
        assert_eq!(v, 49.3);
        // Un autre anneau, à rebours : les chiffres déjà réglés restent
        for a in [80., 40.] {
            v = aller(&mut t, &e, v, CENTRE + 2.5 * ANNEAU, a);
        }
        assert_eq!(v, 49.2);
        for a in [40., 180., 300., 70., 200.] {
            v = aller(&mut t, &e, v, CENTRE + 0.5 * ANNEAU, a);
        }
        assert_eq!(v, 100.0);
    }

    #[test]
    fn le_chiffre_regle_se_montre() {
        let e = Echelle::de(0.1, 3, f64::NEG_INFINITY, f64::INFINITY).unwrap();
        let m = |v, a| e.ecrire(v, a).join("|");
        assert_eq!([m(47.3, Some(0)), m(47.3, Some(1)), m(47.3, Some(2)), m(7.0, Some(0)), m(-0.04, None)], ["|4|7,3", "4|7|,3", "47,|3|", "|0|7,0", "0,0||"]);
        assert_eq!((e.nom(0), e.nom(2)), ("10".into(), "0,1".into()));
        assert!(Echelle::de(0.0, 3, 0.0, 1.0).is_none() && Echelle::de(1.0, 3, 1.0, 1.0).is_none());
    }
}
