//! Un carnet de choses à faire : un champ de texte dans une rangée, un menu, une rubrique, une
//! question, et un applet dans la barre du bas.
//!
//! À essayer : ajoutez une ligne, puis touchez l'applet. Pour en faire un autre module, copiez ce
//! dossier sous un nouveau nom, et changez NOM pour ce nom.
#[path = "../contrat.rs"]
mod contrat;
use contrat::*;

struct Carnet {
    noyau: Noyau,
    /// Le texte de chaque ligne, et si c'est fait.
    lignes: Vec<(String, bool)>,
    saisie: String,
    /// Tout, à faire, fait.
    montre: usize,
    /// La rubrique est dépliée ; l'applet se montre ; la question est posée.
    reglages: bool,
    barre: bool,
    effacer: bool,
}

impl Carnet {
    /// La ligne d'état et l'applet.
    fn dire(&self) {
        let n = self.lignes.iter().filter(|l| !l.1).count();
        let mot = if n == 0 { "Rien à faire".to_string() } else { format!("{n} à faire") };
        self.noyau.ligne(&mot);
        if self.barre {
            self.noyau.applet("liste", &mot);
        } else {
            self.noyau.sans_applet();
        }
    }

    fn page(&mut self, ui: Interface) {
        // Le champ est trois fois plus large que le bouton
        ui.rangee(&[3.0, 1.0]);
        let champ = ui.champ("Une chose à faire", &mut self.saisie);
        let bouton = ui.bouton("Ajouter");
        if (bouton || champ == Champ::Valide) && !self.saisie.trim().is_empty() {
            self.lignes.push((self.saisie.trim().to_string(), false));
            self.saisie.clear();
            self.dire();
        }
        ui.menu("Montrer", &["Tout", "À faire", "Fait"], &mut self.montre);
        self.liste(ui, self.montre);

        if ui.rubrique("Réglages", &mut self.reglages) {
            if ui.interrupteur("Montrer dans la barre du bas", &mut self.barre) {
                self.dire();
            }
            if ui.bouton("Effacer ce qui est fait") {
                self.effacer = true;
            }
        }
        if ui.confirmer("Effacer toutes les lignes déjà faites ?", "Effacer", &mut self.effacer) {
            self.lignes.retain(|l| !l.1);
            self.dire();
        }
    }

    fn liste(&mut self, ui: Interface, montre: usize) {
        let (mut change, mut vues) = (false, 0);
        for (texte, fait) in &mut self.lignes {
            if montre == 0 || (montre == 2) == *fait {
                change |= ui.interrupteur(texte, fait);
                vues += 1;
            }
        }
        if vues == 0 {
            ui.paragraphe("Rien ici.");
        }
        if change {
            self.dire();
        }
    }
}

impl Module for Carnet {
    const NOM: &'static str = "carnet";
    const TITRE: &'static str = "Carnet";
    const VERSION: &'static str = "1";

    fn creer(noyau: Noyau, etat: &Etat) -> Option<Carnet> {
        let n: usize = etat.lire("nombre", 0);
        let lignes = (0..n.min(1000)).map(|i| (etat.lire(&format!("ligne{i}"), String::new()), etat.lire(&format!("fait{i}"), false)));
        let c = Carnet {
            noyau,
            lignes: lignes.filter(|l| !l.0.is_empty()).collect(),
            saisie: etat.lire("saisie", String::new()),
            montre: etat.lire("montre", 0),
            reglages: etat.lire("reglages", false),
            barre: etat.lire("barre", true),
            effacer: false,
        };
        noyau.minimum(260.0, 200.0);
        noyau.decouper("page interface");
        c.dire();
        Some(c)
    }

    fn sauver(&self, etat: &mut Etat) {
        etat.ecrire("nombre", self.lignes.len());
        for (i, (texte, fait)) in self.lignes.iter().enumerate() {
            etat.ecrire(&format!("ligne{i}"), texte);
            etat.ecrire(&format!("fait{i}"), fait);
        }
        etat.ecrire("saisie", &self.saisie);
        etat.ecrire("montre", self.montre);
        etat.ecrire("reglages", self.reglages);
        etat.ecrire("barre", self.barre);
    }

    fn dessiner(&mut self, s: &Surface) {
        if s.nom() == APPLET {
            // Le volet : ce qui reste à faire, à cocher sans ouvrir la fenêtre
            self.liste(s.interface(), 1);
        } else {
            self.page(s.interface());
        }
    }
}

module!(Carnet);
