//! Un compteur en Rust. Le module tient les données et sa fenêtre ; la pièce `pas` dit de
//! combien avancer.
//!
//! À essayer, puis « Compiler et charger » : changez un texte de `dessiner`, ou les parts de
//! l'arbre dans `creer`. Le compteur reprend où il en était, grâce à son état sauvé.
#[path = "../contrat.rs"]
mod contrat;
mod commun;
use commun::*;
use contrat::*;

struct Compteur {
    noyau: Noyau,
    compte: Compte,
    /// Demander avant de fermer la fenêtre, comme pour un travail non enregistré.
    prevenir: bool,
}

impl Compteur {
    /// La ligne d'état, dans la barre de la fenêtre.
    fn dire(&self) {
        self.noyau.ligne(&format!("Valeur {} après {} touches", self.compte.valeur, self.compte.touches));
    }
}

impl Module for Compteur {
    const NOM: &'static str = "compteur-rust";
    const TITRE: &'static str = "Compteur en Rust";
    const VERSION: &'static str = "3";

    fn creer(noyau: Noyau, etat: &Etat) -> Option<Compteur> {
        let compte = Compte {
            valeur: etat.lire("valeur", 0),
            touches: etat.lire("touches", 0),
            fois: etat.lire("fois", 1),
            recule: etat.lire("recule", false),
        };
        // Deux surfaces l'une sur l'autre : le nombre est leur part de la hauteur
        noyau.decouper("lignes(compte interface 1, reglages interface 1)");
        let prevenir = etat.lire("prevenir", false);
        noyau.non_enregistre(prevenir);
        let c = Compteur { noyau, compte, prevenir };
        c.dire();
        Some(c)
    }

    fn sauver(&self, etat: &mut Etat) {
        etat.ecrire("valeur", self.compte.valeur);
        etat.ecrire("touches", self.compte.touches);
        etat.ecrire("fois", self.compte.fois);
        etat.ecrire("recule", self.compte.recule);
        etat.ecrire("prevenir", self.prevenir);
    }

    fn dessiner(&mut self, s: &Surface) {
        let ui = s.interface();
        if s.nom() == "compte" {
            ui.section("Compte");
            ui.paragraphe(&format!("Valeur : {}", self.compte.valeur));
            if ui.bouton("Avancer") {
                self.compte.touches += 1;
                if let Some(pas) = self.noyau.piece::<Pas>() {
                    (pas.avancer)(self.noyau, &mut self.compte);
                }
                self.dire();
            }
            if ui.bouton("Remettre à zéro") {
                (self.compte.valeur, self.compte.touches) = (0, 0);
                self.dire();
            }
        } else {
            ui.section("Réglages");
            ui.curseur_entier("Pas à chaque touche", &mut self.compte.fois, 1, 10);
            ui.interrupteur("Reculer", &mut self.compte.recule);
            if ui.interrupteur("Demander avant de fermer", &mut self.prevenir) {
                self.noyau.non_enregistre(self.prevenir);
            }
        }
    }
}

module!(Compteur);
