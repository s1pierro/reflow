//! Les gestes, à essayer du doigt : la moitié du haut est une zone TnT, celle du bas dit ce
//! qu'elle reçoit. Une carte suit les doigts : elle se déplace, s'agrandit et tourne.
//!
//! À essayer : un tap, un appui tenu, glisser, puis pincer et tourner à deux doigts. Tirez
//! aussi la limite entre les deux moitiés ; deux touches rapides la remettent en place.
#[path = "../contrat.rs"]
mod contrat;
use contrat::*;

struct Gestes {
    noyau: Noyau,
    x: f64,
    y: f64,
    echelle: f64,
    angle: f64,
    deporte: bool,
    bruts: bool,
    dernier: String,
    /// Les numéros donnés par le processeur graphique : un carré, et l'image de la carte.
    carre: u32,
    carte: u32,
}

/// Un carré d'un dp de côté, centré.
const CARRE: [Point; 4] = [
    Point { coord: [0., 0.], ..Point::en(-0.5, -0.5, 0.) },
    Point { coord: [1., 0.], ..Point::en(0.5, -0.5, 0.) },
    Point { coord: [0., 1.], ..Point::en(-0.5, 0.5, 0.) },
    Point { coord: [1., 1.], ..Point::en(0.5, 0.5, 0.) },
];

/// Un damier de huit cases, plus clair vers le haut pour voir dans quel sens il est.
fn damier() -> Vec<u8> {
    let pixel = |i: u32| {
        let (x, y) = (i % 128, i / 128);
        let (v, haut) = (if (x / 16 + y / 16) % 2 == 0 { 70 } else { 110 }, (128 - y) / 2);
        [v as u8, (v + haut) as u8, (v + 90) as u8, 255]
    };
    (0..128 * 128).flat_map(pixel).collect()
}

impl Gestes {
    /// `l`, `h` : la taille de la surface.
    fn recevoir(&mut self, g: &Geste, (l, h): (f32, f32)) {
        let duree = (g.duree * 1000.0).round();
        self.dernier = match (g.nature, g.phase) {
            (Nature::Tap, _) => format!("Tap de {duree} ms"),
            (Nature::Appui, _) => format!("Appui de {duree} ms"),
            (Nature::AppuiLong, _) => format!("Appui long de {duree} ms"),
            (Nature::Saisie, Phase::Fin) => format!("Saisie finie, lancée à {:.0} dp/s", g.vx.hypot(g.vy)),
            (Nature::Saisie, _) => format!("Saisie en {:.0}, {:.0}", g.x, g.y),
            (Nature::Pincement, Phase::Fin) => "Pincement fini".into(),
            (Nature::Pincement, _) => format!("Pincement autour de {:.0}, {:.0}", g.x, g.y),
            (Nature::Annulation, _) => "Geste annulé".into(),
        };
        // Chaque geste dit ce qui a changé depuis le précédent. La carte s'agrandit et tourne
        // autour des doigts : le point qu'ils tiennent reste sous eux
        let avant = self.echelle;
        self.echelle = (self.echelle * g.echelle as f64).clamp(0.01, 100.0);
        self.angle += g.angle as f64;
        let (k, (s, c)) = (self.echelle / avant, (g.angle as f64).to_radians().sin_cos());
        let (mx, my) = ((g.x - l / 2.0) as f64, (g.y - h / 2.0) as f64);
        let (x, y) = (self.x - (mx - g.dx as f64), self.y - (my - g.dy as f64));
        (self.x, self.y) = (mx + k * (c * x - s * y), my + k * (s * x + c * y));
    }
}

impl Module for Gestes {
    const NOM: &'static str = "gestes";
    const TITRE: &'static str = "Gestes";
    const VERSION: &'static str = "2";

    fn creer(noyau: Noyau, etat: &Etat) -> Option<Gestes> {
        noyau.decouper("lignes(toucher graphique 1, lecture interface 1)");
        let g = noyau.graphique();
        Some(Gestes {
            noyau,
            carre: g.maillage(0, &CARRE, &[0, 1, 2, 2, 1, 3]),
            carte: g.image(0, 128, 128, &damier(), 0),
            x: etat.lire("x", 0.0),
            y: etat.lire("y", 0.0),
            echelle: etat.lire("echelle", 1.0),
            angle: etat.lire("angle", 0.0),
            deporte: etat.lire("deporte", false),
            bruts: etat.lire("bruts", false),
            dernier: "Aucun geste".into(),
        })
    }

    fn sauver(&self, etat: &mut Etat) {
        etat.ecrire("x", self.x);
        etat.ecrire("y", self.y);
        etat.ecrire("echelle", self.echelle);
        etat.ecrire("angle", self.angle);
        etat.ecrire("deporte", self.deporte);
        etat.ecrire("bruts", self.bruts);
    }

    fn dessiner(&mut self, s: &Surface) {
        if s.nom() == "toucher" {
            let (tnt, (l, h)) = (s.tnt(), s.taille());
            let options = if self.bruts {
                BRUTS
            } else if self.deporte {
                DEPORTE
            } else {
                0
            };
            tnt.zone(0, 0.0, 0.0, l, h, options);
            while let Some(g) = tnt.suivant(0) {
                self.recevoir(&g, (l, h));
            }
            if self.bruts {
                let d: Vec<String> = tnt.doigts(0).iter().map(|d| format!("{:.0}, {:.0}", d.x, d.y)).collect();
                self.dernier = if d.is_empty() { "Aucun doigt".into() } else { format!("Doigts : {}", d.join(" ; ")) };
            }
            self.noyau.ligne(&self.dernier);
            // L'image, à plat, dans les mesures de la surface. Rien n'est recalculé tant que
            // rien ne bouge
            use matrice::*;
            let r = s.rendu();
            r.commencer(&camera_plate(l, h), Some([0.08, 0.08, 0.11, 1.0]), 1.0);
            let taille = 160.0 * self.echelle as f32;
            let place = produit(&[deplacer(l / 2.0 + self.x as f32, h / 2.0 + self.y as f32, 0.0), tourner([0., 0., 1.], self.angle as f32), agrandir(taille, taille, 1.0)]);
            r.dessiner(self.carre, NUANCEUR_TEXTURE, &place, [1.0; 4], self.carte, [0.0; 4]);
            if self.bruts {
                for d in tnt.doigts(0) {
                    r.dessiner(self.carre, NUANCEUR_UNI, &produit(&[deplacer(d.x, d.y, 1.0), agrandir(56.0, 56.0, 1.0)]), [1.0, 0.8, 0.3, 0.8], 0, [0.0; 4]);
                }
            }
            return;
        }
        let ui = s.interface();
        ui.section("Dernier geste");
        ui.paragraphe(&self.dernier);
        ui.section("La carte");
        ui.paragraphe(&format!("Déplacée de {:.0}, {:.0}", self.x, self.y));
        ui.potentiometre("Échelle", &mut self.echelle, 0.01, 4, 0.01, 100.0);
        ui.potentiometre("Angle", &mut self.angle, 0.1, 4, f64::NEG_INFINITY, f64::INFINITY);
        if ui.bouton("Remettre la carte en place") {
            (self.x, self.y, self.echelle, self.angle) = (0.0, 0.0, 1.0, 0.0);
        }
        ui.section("La zone");
        ui.interrupteur("Curseur déporté", &mut self.deporte);
        ui.interrupteur("Doigts bruts", &mut self.bruts);
    }
}

module!(Gestes);
