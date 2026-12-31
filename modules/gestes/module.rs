//! Les gestes, à essayer du doigt : la moitié du haut est une zone TnT, celle du bas dit ce
//! qu'elle reçoit. Une carte imaginaire s'y déplace, s'agrandit et tourne.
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
}

impl Gestes {
    fn recevoir(&mut self, g: &Geste) {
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
        // Chaque geste dit ce qui a changé depuis le précédent : il suffit de l'ajouter
        self.x += g.dx as f64;
        self.y += g.dy as f64;
        self.echelle = (self.echelle * g.echelle as f64).clamp(0.01, 100.0);
        self.angle += g.angle as f64;
    }
}

impl Module for Gestes {
    const NOM: &'static str = "gestes";
    const TITRE: &'static str = "Gestes";
    const VERSION: &'static str = "1";

    fn creer(noyau: Noyau, etat: &Etat) -> Option<Gestes> {
        noyau.decouper("lignes(toucher graphique 1, lecture interface 1)");
        Some(Gestes {
            noyau,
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
                self.recevoir(&g);
            }
            if self.bruts {
                let d: Vec<String> = tnt.doigts(0).iter().map(|d| format!("{:.0}, {:.0}", d.x, d.y)).collect();
                self.dernier = if d.is_empty() { "Aucun doigt".into() } else { format!("Doigts : {}", d.join(" ; ")) };
            }
            self.noyau.ligne(&self.dernier);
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
