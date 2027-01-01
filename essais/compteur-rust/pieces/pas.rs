//! La pièce `pas` : de combien le compteur avance à chaque touche.
//!
//! À essayer : changez PAS, puis « Compiler et charger ». Seule cette pièce est recompilée,
//! et le compteur garde sa valeur.
#[path = "../../contrat.rs"]
mod contrat;
#[path = "../commun.rs"]
mod commun;
use commun::*;
use contrat::*;

const PAS: i64 = 1;

fn avancer(_noyau: Noyau, compte: &mut Compte) {
    // Pour essayer une panne, ôtez les deux barres de la ligne suivante :
    // panic!("panne essayée à la valeur {}", compte.valeur);
    let combien = PAS * compte.fois;
    compte.valeur += if compte.recule { -combien } else { combien };
}

piece!(Pas { avancer(compte: &mut Compte) });
