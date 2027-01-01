//! Dites ici ce que fait le module.
//!
//! Changez ce fichier, puis touchez la roue dentée de l'Éditeur : la fenêtre se met à jour et
//! garde son état. Tout ce qu'un module sait faire est dans `../guide.md`.
//!
//! Pour lui donner une icône, posez un dessin nommé `icone.svg` à côté de ce fichier.
#[path = "../contrat.rs"]
mod contrat;
use contrat::*;

struct MonModule {
    noyau: Noyau,
    nom: String,
    fois: i64,
}

impl Module for MonModule {
    const NOM: &'static str = "LE_DOSSIER"; // celui de son dossier
    const TITRE: &'static str = "LE_TITRE";
    const VERSION: &'static str = "1";

    /// À l'ouverture, et après chaque compilation : relire l'état, demander la fenêtre.
    fn creer(noyau: Noyau, etat: &Etat) -> Option<MonModule> {
        noyau.decouper("page interface");
        Some(MonModule { noyau, nom: etat.lire("nom", String::new()), fois: etat.lire("fois", 0) })
    }

    /// Ce qui doit survivre à une compilation ou à un redémarrage.
    fn sauver(&self, etat: &mut Etat) {
        etat.ecrire("nom", &self.nom);
        etat.ecrire("fois", self.fois);
    }

    /// La fenêtre : les éléments s'empilent de haut en bas, et chacun répond sur place.
    fn dessiner(&mut self, s: &Surface) {
        let ui = s.interface();
        ui.champ("Votre nom", &mut self.nom);
        if ui.bouton("Saluer") {
            self.fois += 1;
            // La ligne d'état, dans la barre de la fenêtre
            self.noyau.ligne(&format!("{} fois", self.fois));
        }
        ui.paragraphe(&format!("{} fois bonjour {}", self.fois, self.nom));
    }
}

module!(MonModule);
