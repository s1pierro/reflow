//! Les manettes branchées, en direct : ce qui est tenu s'allume, les sticks et les gâchettes
//! suivent la main. Le dessin nomme les boutons par leur place, comme le contrat.
#[path = "../contrat.rs"]
mod contrat;
use contrat::*;

/// Chaque bouton : son nom, et sa place sur le dessin, qui fait 320 sur 200.
const BOUTONS: [(u32, &str, f32, f32, f32); 15] = [
    (bouton::CROIX_HAUT, "Croix, haut", 110.0, 106.0, 18.0),
    (bouton::CROIX_BAS, "Croix, bas", 110.0, 142.0, 18.0),
    (bouton::CROIX_GAUCHE, "Croix, gauche", 92.0, 124.0, 18.0),
    (bouton::CROIX_DROITE, "Croix, droite", 128.0, 124.0, 18.0),
    (bouton::BAS, "Bas", 252.0, 104.0, 22.0),
    (bouton::DROITE, "Droite", 274.0, 82.0, 22.0),
    (bouton::GAUCHE, "Gauche", 230.0, 82.0, 22.0),
    (bouton::HAUT, "Haut", 252.0, 60.0, 22.0),
    (bouton::EPAULE_GAUCHE, "L1", 68.0, 36.0, 0.0),
    (bouton::EPAULE_DROITE, "R1", 252.0, 36.0, 0.0),
    (bouton::STICK_GAUCHE, "Stick gauche", 68.0, 82.0, 46.0),
    (bouton::STICK_DROIT, "Stick droit", 210.0, 124.0, 46.0),
    (bouton::SELECT, "Select", 136.0, 82.0, 14.0),
    (bouton::START, "Start", 184.0, 82.0, 14.0),
    (bouton::ACCUEIL, "Accueil", 160.0, 62.0, 18.0),
];
const GACHETTES: [(u32, &str); 2] = [(bouton::GACHETTE_GAUCHE, "L2"), (bouton::GACHETTE_DROITE, "R2")];

const ETEINT: [f32; 4] = [0.24, 0.24, 0.31, 1.0];
const ALLUME: [f32; 4] = [1.0, 0.6, 0.2, 1.0];
const CREUX: [f32; 4] = [0.15, 0.15, 0.2, 1.0];

struct Manettes {
    noyau: Noyau,
    /// Le joueur montré.
    joueur: u32,
    /// Les derniers boutons enfoncés, le plus récent d'abord.
    derniers: Vec<&'static str>,
    /// Un disque et un carré d'un dp, confiés au processeur graphique.
    disque: u32,
    carre: u32,
}

impl Manettes {
    /// Montre la manette dont on se sert, et note ses appuis.
    fn suivre(&mut self) {
        // Celle qu'on montrait est partie : la première qui reste
        if self.noyau.manette(self.joueur).is_none() {
            self.joueur = (1..=self.noyau.manettes()).find(|j| self.noyau.manette(*j).is_some()).unwrap_or(1);
        }
        for j in 1..=self.noyau.manettes() {
            let Some(m) = self.noyau.manette(j).filter(|m| m.appuis != 0) else { continue };
            self.joueur = j;
            for (b, nom) in BOUTONS.iter().map(|b| (b.0, b.1)).chain(GACHETTES) {
                if m.appuye(b) {
                    self.derniers.insert(0, nom);
                }
            }
            self.derniers.truncate(8);
        }
    }

    fn dessin(&self, s: &Surface) {
        use matrice::*;
        let ((l, h), r) = (s.taille(), s.rendu());
        r.commencer(&camera_plate(l, h), Some([0.08, 0.08, 0.11, 1.0]), 1.0);
        let Some(m) = self.noyau.manette(self.joueur) else { return };
        // Le dessin entier tient dans la surface, au milieu
        let k = (l / 320.0).min(h / 200.0) * 0.94;
        let (x0, y0) = (l / 2.0 - 160.0 * k, h / 2.0 - 100.0 * k);
        // `z` : ce qui est dessiné après passe devant
        let mut z = 0.0;
        let mut poser = |forme: u32, x: f32, y: f32, (w, h): (f32, f32), teinte: [f32; 4]| {
            z += 1.0;
            r.dessiner(forme, NUANCEUR_UNI, &produit(&[deplacer(x0 + x * k, y0 + y * k, z), agrandir(w * k, h * k, 1.0)]), teinte, 0, [0.0; 4]);
        };
        let teinte = |b: u32| if m.tenu(b) { ALLUME } else { ETEINT };
        for (x, v) in [(68.0, m.gachette_gauche), (252.0, m.gachette_droite)] {
            poser(self.carre, x, 16.0, (56.0, 14.0), CREUX);
            poser(self.carre, x - 28.0 * (1.0 - v), 16.0, (56.0 * v, 14.0), ALLUME);
        }
        for (b, _, x, y, d) in BOUTONS {
            match b {
                bouton::EPAULE_GAUCHE | bouton::EPAULE_DROITE => poser(self.carre, x, y, (56.0, 12.0), teinte(b)),
                bouton::CROIX_HAUT | bouton::CROIX_BAS | bouton::CROIX_GAUCHE | bouton::CROIX_DROITE => poser(self.carre, x, y, (d - 1.0, d - 1.0), teinte(b)),
                bouton::STICK_GAUCHE | bouton::STICK_DROIT => {
                    let (dx, dy) = if b == bouton::STICK_GAUCHE { (m.gx, m.gy) } else { (m.dx, m.dy) };
                    poser(self.disque, x, y, (d, d), CREUX);
                    poser(self.disque, x + dx * 12.0, y + dy * 12.0, (d * 0.55, d * 0.55), teinte(b));
                }
                _ => poser(self.disque, x, y, (d, d), teinte(b)),
            }
        }
    }
}

/// Un disque d'un dp de diamètre, en éventail.
fn disque() -> (Vec<Point>, Vec<u32>) {
    const N: u32 = 48;
    let bord = (0..N).map(|i| {
        let (s, c) = (i as f32 / N as f32 * std::f32::consts::TAU).sin_cos();
        Point::en(c / 2.0, s / 2.0, 0.0)
    });
    let points = std::iter::once(Point::en(0.0, 0.0, 0.0)).chain(bord).collect();
    (points, (0..N).flat_map(|i| [0, 1 + i, 1 + (i + 1) % N]).collect())
}

impl Module for Manettes {
    fn creer(noyau: Noyau, _etat: &Etat) -> Option<Manettes> {
        noyau.decouper("lignes(dessin graphique 3, lecture interface 2)");
        let (g, (points, indices)) = (noyau.graphique(), disque());
        let coin = |x, y| Point::en(x, y, 0.0);
        let carre = g.maillage(0, &[coin(-0.5, -0.5), coin(0.5, -0.5), coin(-0.5, 0.5), coin(0.5, 0.5)], &[0, 1, 2, 2, 1, 3]);
        Some(Manettes { noyau, joueur: 1, derniers: Vec::new(), disque: g.maillage(0, &points, &indices), carre })
    }

    fn sauver(&self, _etat: &mut Etat) {}

    fn dessiner(&mut self, s: &Surface) {
        if s.nom() == "dessin" {
            self.suivre();
            self.dessin(s);
            return;
        }
        let ui = s.interface();
        let combien = self.noyau.manettes();
        if combien == 0 {
            self.noyau.ligne("Aucune manette");
            ui.paragraphe("Aucune manette n'est branchée. Une manette Bluetooth s'associe dans les réglages d'Android.");
            return;
        }
        for j in 1..=combien {
            let detail = if self.noyau.manette(j).is_some() { self.noyau.nom_manette(j) } else { "débranchée".into() };
            if ui.ligne_icone("", &format!("Joueur {j}"), &detail, j == self.joueur) {
                self.joueur = j;
                self.noyau.reveiller();
            }
        }
        let Some(m) = self.noyau.manette(self.joueur) else { return };
        let noms = BOUTONS.iter().map(|b| (b.0, b.1)).chain(GACHETTES);
        let tenus: Vec<&str> = noms.filter(|b| m.tenu(b.0)).map(|b| b.1).collect();
        let tenus = if tenus.is_empty() { "Aucun bouton tenu".to_string() } else { tenus.join(", ") };
        self.noyau.ligne(&tenus);
        ui.paragraphe(&tenus);
        let v = |x: f32| format!("{x:.2}").replace('.', ",");
        ui.paragraphe(&format!("Stick gauche : {} ; {}\nStick droit : {} ; {}\nGâchettes : {} et {}", v(m.gx), v(m.gy), v(m.dx), v(m.dy), v(m.gachette_gauche), v(m.gachette_droite)));
        if !self.derniers.is_empty() {
            ui.section("Derniers appuis");
            ui.paragraphe(&self.derniers.join(", "));
        }
    }
}

module!(Manettes);
