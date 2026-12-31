//! Un clavier de notes : un son continu, calculé pendant qu'on joue. Un fil verse au mixeur un
//! peu d'avance ; les touches, plusieurs à la fois, viennent des doigts bruts. Le timbre et
//! l'octave sont retenus : ils reviennent à la prochaine ouverture.
//!
//! À essayer : un accord, glisser d'une touche à l'autre, réduire la fenêtre. Changez AVANCE :
//! plus petite, la note répond plus vite, mais le son peut se trouer.
#[path = "../contrat.rs"]
mod contrat;
use contrat::*;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering::Relaxed};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

/// Deux octaves et le do suivant.
const TOUCHES: usize = 25;
/// Ce qui attend dans la réserve, et ce qui se calcule d'un coup, en trames : 20 et 10 ms.
const AVANCE: usize = 960;
const MORCEAU: usize = 480;

/// Les timbres : leur nom, et la force de chaque harmonique.
const TIMBRES: [(&str, [f32; 6]); 4] = [
    ("Flûte", [1.0, 0.12, 0.05, 0.0, 0.0, 0.0]),
    ("Orgue", [1.0, 0.7, 0.0, 0.5, 0.0, 0.3]),
    ("Clarinette", [1.0, 0.0, 0.6, 0.0, 0.35, 0.0]),
    ("Corde", [1.0, 0.6, 0.4, 0.3, 0.2, 0.15]),
];

/// Ce que la fenêtre dit au fil du son.
#[derive(Default)]
struct Jeu {
    /// Un bit par touche enfoncée.
    enfoncees: AtomicU32,
    timbre: AtomicUsize,
    octave: AtomicU32,
    quitter: AtomicBool,
}

struct Notes {
    noyau: Noyau,
    jeu: Arc<Jeu>,
    fil: Option<JoinHandle<()>>,
    /// Un carré d'un dp, son coin en haut à gauche.
    carre: u32,
}

const NOIRES: u32 = 0b0101_0100_1010;

fn noire(t: usize) -> bool {
    NOIRES >> (t % 12) & 1 == 1
}

/// Verse le son tant que l'exemplaire vit.
fn sonner(noyau: Noyau, jeu: &Jeu) {
    let (son, mut forces, mut phases) = (noyau.son(), [0f32; TOUCHES], [0f32; TOUCHES]);
    let entree = son.entree("Notes");
    son.regler(entree, 0.8, 0.0);
    while !jeu.quitter.load(Relaxed) {
        // Une fenêtre cachée ne reçoit plus de doigts : ses touches se relâchent
        let bits = if noyau.vue() == Vue::Cachee { 0 } else { jeu.enfoncees.load(Relaxed) };
        // Rien à jouer : ne rien verser, la sortie pourra se fermer
        if (bits == 0 && forces.iter().all(|f| *f < 1e-4)) || son.reste(entree) >= AVANCE {
            std::thread::sleep(Duration::from_millis(3));
            continue;
        }
        let harmoniques = TIMBRES[jeu.timbre.load(Relaxed).min(TIMBRES.len() - 1)].1;
        // Le la de la quatrième octave : 440 Hz
        let grave = 440.0 * 2f32.powf(jeu.octave.load(Relaxed) as f32 - 4.0 - 9.0 / 12.0);
        let mut trames = [[0f32; 2]; MORCEAU];
        for t in 0..TOUCHES {
            let but = (bits >> t & 1) as f32;
            if but == 0.0 && forces[t] < 1e-4 {
                (forces[t], phases[t]) = (0.0, 0.0);
                continue;
            }
            // Vite enfoncée, plus lente à s'éteindre ; les notes graves un peu à gauche
            let glisse = if but > 0.0 { 0.004 } else { 0.0006 };
            let (pas, cote) = (grave * 2f32.powf(t as f32 / 12.0) / FREQUENCE as f32, t as f32 / (TOUCHES - 1) as f32);
            // Une harmonique trop aiguë pour la sortie sonnerait faux
            let audible = |k: usize, h: f32| h > 0.0 && pas * (k + 1) as f32 <= 0.4;
            for v in &mut trames {
                forces[t] += (but - forces[t]) * glisse;
                phases[t] = (phases[t] + pas).fract();
                let onde: f32 = harmoniques.iter().enumerate().filter(|(k, h)| audible(*k, **h)).map(|(k, h)| h * (std::f32::consts::TAU * phases[t] * (k + 1) as f32).sin()).sum();
                let x = 0.16 * forces[t] * onde;
                *v = [v[0] + x * (1.2 - 0.4 * cote), v[1] + x * (0.8 + 0.4 * cote)];
            }
        }
        son.verser(entree, &trames);
    }
}

/// Où est chaque touche, dans un clavier de cette taille : gauche, haut, largeur, hauteur.
fn touche(t: usize, l: f32, h: f32) -> [f32; 4] {
    let blanches = (0..TOUCHES).filter(|t| !noire(*t)).count() as f32;
    let (w, avant) = (l / blanches, (0..t).filter(|t| !noire(*t)).count() as f32);
    if noire(t) {
        [(avant - 0.3) * w, 0.0, 0.6 * w, 0.6 * h]
    } else {
        [avant * w, 0.0, w, h]
    }
}

/// La touche sous le doigt : les noires passent devant.
fn sous(x: f32, y: f32, l: f32, h: f32) -> Option<usize> {
    let dedans = |t: &usize| {
        let [a, b, w, k] = touche(*t, l, h);
        x >= a && x < a + w && y >= b && y < b + k
    };
    (0..TOUCHES).filter(|t| noire(*t)).find(dedans).or_else(|| (0..TOUCHES).filter(|t| !noire(*t)).find(dedans))
}

impl Module for Notes {
    const NOM: &'static str = "notes";
    const TITRE: &'static str = "Clavier de notes";
    const VERSION: &'static str = "2";

    fn creer(noyau: Noyau, etat: &Etat) -> Option<Notes> {
        noyau.decouper("lignes(reglages interface 150dp, clavier graphique 1)");
        noyau.minimum(320.0, 280.0);
        let jeu = Arc::new(Jeu::default());
        jeu.timbre.store(etat.lire("timbre", 1), Relaxed);
        jeu.octave.store(etat.lire("octave", 4u32).clamp(1, 6), Relaxed);
        let coin = |u: f32, v: f32| Point::en(u, v, 0.0);
        let carre = noyau.graphique().maillage(0, &[coin(0.0, 0.0), coin(1.0, 0.0), coin(0.0, 1.0), coin(1.0, 1.0)], &[0, 1, 2, 2, 1, 3]);
        let j = jeu.clone();
        let fil = std::thread::spawn(move || garder(noyau, || (), || sonner(noyau, &j)));
        Some(Notes { noyau, jeu, fil: Some(fil), carre })
    }

    fn sauver(&self, etat: &mut Etat) {
        etat.ecrire("timbre", self.jeu.timbre.load(Relaxed));
        etat.ecrire("octave", self.jeu.octave.load(Relaxed));
    }

    fn dessiner(&mut self, s: &Surface) {
        if s.nom() == "reglages" {
            let ui = s.interface();
            let (mut timbre, mut octave) = (self.jeu.timbre.load(Relaxed), self.jeu.octave.load(Relaxed) as i64);
            let change = ui.onglets(&TIMBRES.map(|t| t.0), &mut timbre) | ui.curseur_entier("Octave", &mut octave, 1, 6);
            if change {
                self.jeu.timbre.store(timbre, Relaxed);
                self.jeu.octave.store(octave as u32, Relaxed);
                // L'état n'a que ces deux réglages : le suivant commencera par eux
                self.noyau.retenir(|r| self.sauver(r));
            }
            return;
        }
        let (tnt, (l, h)) = (s.tnt(), s.taille());
        tnt.zone(0, 0.0, 0.0, l, h, BRUTS);
        let bits = tnt.doigts(0).iter().filter_map(|d| sous(d.x, d.y, l, h)).fold(0, |b, t| b | 1 << t);
        self.jeu.enfoncees.store(bits, Relaxed);
        use matrice::*;
        let r = s.rendu();
        r.commencer(&camera_plate(l, h), Some([0.08, 0.08, 0.11, 1.0]), 1.0);
        for t in 0..TOUCHES {
            let [x, y, w, k] = touche(t, l, h);
            let (couleur, z) = match (bits >> t & 1 == 1, noire(t)) {
                (true, noire) => ([0.55, 0.52, 1.0, 1.0], if noire { 1.0 } else { 0.0 }),
                (_, true) => ([0.13, 0.13, 0.17, 1.0], 1.0),
                _ => ([0.93, 0.93, 0.96, 1.0], 0.0),
            };
            let place = produit(&[deplacer(x + 1.0, y, z), agrandir((w - 2.0).max(1.0), k - 1.0, 1.0)]);
            r.dessiner(self.carre, NUANCEUR_UNI, &place, couleur, 0, [0.0; 4]);
        }
    }
}

/// Le fil s'arrête avant que la mémoire ne soit rendue.
impl Drop for Notes {
    fn drop(&mut self) {
        self.jeu.quitter.store(true, Relaxed);
        if let Some(f) = self.fil.take() {
            let _ = f.join();
        }
    }
}

module!(Notes);
