//! Ce que le module et ses pièces partagent : la forme des données, et les fonctions de
//! chaque pièce. Changer ce fichier recompile tout, et le compteur repart de son état sauvé.
use crate::contrat::*;

#[repr(C)]
pub struct Compte {
    pub valeur: i64,
    pub touches: i64,
    /// Combien de pas à chaque touche, et dans quel sens.
    pub fois: i64,
    pub recule: bool,
}

/// La pièce `pieces/pas.rs`.
#[repr(C)]
pub struct Pas {
    pub avancer: extern "C" fn(Noyau, &mut Compte),
}

impl Piece for Pas {
    const NOM: &'static str = "pas";
}
