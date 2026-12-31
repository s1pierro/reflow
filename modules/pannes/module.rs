//! Des pannes provoquées exprès, pour voir ce que Reflow en fait.
//!
//! La première n'arrête que cette fenêtre. Les trois suivantes arrêtent tout Reflow, qui repart
//! aussitôt et dit ce qui s'est passé. La dernière fige l'affichage : au bout de cinq secondes,
//! Android propose d'attendre ou de relancer.
#[path = "../contrat.rs"]
mod contrat;
use contrat::*;
use std::hint::black_box;

struct Pannes {
    noyau: Noyau,
    /// Un compte à retrouver après la panne : il est sauvé avec l'état.
    compte: i64,
    secondes: i64,
}

/// Écrit à une adresse qui n'existe pas.
#[inline(never)]
fn ecrire_nulle_part() {
    unsafe { black_box(std::ptr::null_mut::<u32>()).write_volatile(1) }
}

/// S'appelle elle-même sans fin.
#[inline(never)]
#[allow(unconditional_recursion)]
fn descendre(n: u64) -> u64 {
    // Montrée au dehors avant et après : le compilateur ne peut pas en faire une boucle
    let mut place = [n; 64];
    black_box(&mut place);
    let r = descendre(n + 1);
    black_box(&mut place);
    r + place[0]
}

/// Ne rend la main qu'au bout de tant de secondes.
#[inline(never)]
fn tourner_en_rond(secondes: i64) {
    let debut = std::time::Instant::now();
    while debut.elapsed().as_secs() < secondes as u64 {
        std::hint::spin_loop();
    }
}

impl Module for Pannes {
    const NOM: &'static str = "pannes";
    const TITRE: &'static str = "Pannes";
    const VERSION: &'static str = "1";

    fn creer(noyau: Noyau, etat: &Etat) -> Option<Self> {
        noyau.decouper("page interface");
        Some(Pannes { noyau, compte: etat.lire("compte", 0), secondes: etat.lire("secondes", 12) })
    }

    fn sauver(&self, etat: &mut Etat) {
        etat.ecrire("compte", self.compte);
        etat.ecrire("secondes", self.secondes);
    }

    fn dessiner(&mut self, s: &Surface) {
        let ui = s.interface();
        ui.section("À retrouver après la panne");
        if ui.bouton(&format!("Compter : {}", self.compte)) {
            self.compte += 1;
        }
        ui.section("Cette fenêtre seulement");
        if ui.bouton("Erreur signalée") {
            let vide: [i64; 0] = [];
            self.compte += vide[black_box(self.compte as usize)];
        }
        ui.section("Tout Reflow");
        if ui.bouton("Faute de mémoire") {
            ecrire_nulle_part();
        }
        if ui.bouton("Pile débordée") {
            self.compte += descendre(0) as i64;
        }
        if ui.bouton("Arrêt demandé") {
            std::process::abort();
        }
        ui.section("Ne plus rendre la main");
        ui.curseur_entier("Secondes", &mut self.secondes, 2, 60);
        if ui.bouton("Tourner en rond") {
            tourner_en_rond(self.secondes);
        }
        self.noyau.ligne(&format!("Compte : {}", self.compte));
    }
}

module!(Pannes);
