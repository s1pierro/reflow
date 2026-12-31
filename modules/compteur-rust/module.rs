//! Un compteur en Rust. Le module tient les données ; la pièce `pas` dit de combien avancer.
//!
//! À essayer : changez la phrase de `montrer`, puis « Compiler et charger ». Le compteur
//! reprend où il en était, grâce à son état sauvé.
#[path = "../contrat.rs"]
mod contrat;
mod commun;
use commun::*;
use contrat::*;

struct Compteur {
    noyau: Noyau,
    compte: Compte,
}

impl Compteur {
    fn montrer(&self) {
        self.noyau.ligne(&format!("Valeur {} après {} touches", self.compte.valeur, self.compte.touches));
    }
}

impl Module for Compteur {
    const NOM: &'static str = "compteur-rust";
    const TITRE: &'static str = "Compteur en Rust";
    const VERSION: &'static str = "1";

    fn creer(noyau: Noyau, etat: &Etat) -> Option<Compteur> {
        let c = Compteur { noyau, compte: Compte { valeur: etat.lire("valeur", 0), touches: etat.lire("touches", 0) } };
        c.montrer();
        Some(c)
    }

    fn sauver(&self, etat: &mut Etat) {
        etat.ecrire("valeur", self.compte.valeur);
        etat.ecrire("touches", self.compte.touches);
    }

    /// Le bouton « Essai » du panneau Modules.
    fn essai(&mut self) {
        self.compte.touches += 1;
        if let Some(pas) = self.noyau.piece::<Pas>() {
            (pas.avancer)(self.noyau, &mut self.compte);
        }
        self.montrer();
    }
}

module!(Compteur);
