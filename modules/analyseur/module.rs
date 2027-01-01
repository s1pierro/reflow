//! Regarder dans un disque de PlayStation : ses fichiers, ses morceaux de code, leurs fonctions,
//! et les instructions de chacune.
//!
//! Tout est en lecture seule. `disque.rs` lit l'image, `mips.rs` décode les instructions,
//! `analyse.rs` retrouve les fonctions ; ici, la fenêtre.
#[path = "../contrat.rs"]
mod contrat;
mod analyse;
mod disque;
mod mips;
use analyse::{Analyse, Bilan, Fonction};
use contrat::*;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;

/// Où l'on pose ses disques.
const JEUX: &str = "/storage/emulated/0/Reflow/jeux";
/// Combien de lignes à la fois.
const PAGE: usize = 200;
/// Combien d'appels un menu montre.
const MENU: usize = 60;
/// En dp : plus large, le code se met à côté de la liste.
const LARGE: f32 = 640.0;
const ONGLETS: [&str; 3] = ["Code", "Fonctions", "Fichiers"];
const TRIS: [&str; 3] = ["Par adresse", "Par taille", "Par appels"];

fn verrou<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

fn taille(n: u64) -> String {
    match n {
        0..=999 => format!("{n} o"),
        1000..=9_949 => format!("{:.1} Ko", n as f64 / 1e3).replace('.', ","),
        9_950..=999_499 => format!("{:.0} Ko", n as f64 / 1e3),
        _ => format!("{:.1} Mo", n as f64 / 1e6).replace('.', ","),
    }
}

/// « 3 fonctions », « 2 pistes de musique » : seul le premier mot s'accorde.
fn compte(n: usize, quoi: &str) -> String {
    let (mot, suite) = quoi.split_at(quoi.find(' ').unwrap_or(quoi.len()));
    let s = if n < 2 { "" } else if mot.ends_with("eau") { "x" } else { "s" };
    format!("{n} {mot}{s}{suite}")
}

/// Un nom connu garde son adresse à côté : deux fonctions peuvent porter le même.
fn libelle(f: &Fonction) -> String {
    if f.nom.starts_with("f_") {
        f.nom.clone()
    } else {
        format!("{} · {:08x}", f.nom, f.debut)
    }
}

/// Les disques et les exécutables d'un dossier. Un `.bin` ne se montre que sans `.cue`.
fn chercher(d: &Path, fond: usize, r: &mut Vec<PathBuf>) {
    let l: Vec<PathBuf> = std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()).collect();
    let finit = |p: &Path, e: &str| p.extension().is_some_and(|x| x.eq_ignore_ascii_case(e));
    let cue = l.iter().any(|p| finit(p, "cue"));
    for p in &l {
        if p.is_dir() {
            if fond < 3 {
                chercher(p, fond + 1, r);
            }
        } else if ["cue", "iso", "img", "exe", "psexe"].iter().any(|e| finit(p, e)) || !cue && finit(p, "bin") {
            r.push(p.clone());
        }
    }
}

#[derive(Default)]
struct Suivi {
    dit: Mutex<String>,
    fini: Mutex<Option<Result<Analyse, String>>>,
    arret: AtomicBool,
}

struct Analyseur {
    noyau: Noyau,
    chemin: Option<PathBuf>,
    analyse: Option<Analyse>,
    bilan: Bilan,
    message: String,
    onglet: usize,
    morceau: usize,
    tri: usize,
    filtre: String,
    montrees: usize,
    /// La fonction montrée, son code, et celles d'où l'on vient.
    fonction: Option<u32>,
    listing: String,
    passees: Vec<(usize, u32)>,
    en_haut: bool,
    arbre: String,
    large: bool,
    suivi: Arc<Suivi>,
    fil: Option<JoinHandle<()>>,
}

impl Analyseur {
    fn occupe(&self) -> bool {
        self.fil.is_some()
    }

    /// Arrête l'analyse en cours, et attend sa fin.
    fn cesser(&mut self) {
        self.suivi.arret.store(true, Relaxed);
        if let Some(f) = self.fil.take() {
            let _ = f.join();
        }
        *verrou(&self.suivi.fini) = None;
        self.suivi.arret.store(false, Relaxed);
    }

    fn ouvrir(&mut self, p: PathBuf) {
        self.cesser();
        (self.analyse, self.fonction) = (None, None);
        (self.onglet, self.morceau, self.montrees) = (0, 0, PAGE);
        self.passees.clear();
        self.filtre.clear();
        self.message.clear();
        self.lancer(p);
    }

    fn lancer(&mut self, p: PathBuf) {
        self.noyau.fichier_montre(&p.to_string_lossy());
        self.chemin = Some(p.clone());
        *verrou(&self.suivi.dit) = "Lecture du disque…".into();
        let (noyau, suivi) = (self.noyau, self.suivi.clone());
        self.fil = Some(std::thread::spawn(move || {
            let echec = || Err("l'analyse est tombée en panne".to_string());
            let r = garder(noyau, echec, || {
                let dire = |s: &str| {
                    *verrou(&suivi.dit) = s.into();
                    noyau.ligne(s);
                    noyau.reveiller();
                };
                Analyse::faire(&p, &dire, &suivi.arret)
            });
            *verrou(&suivi.fini) = Some(r);
            noyau.reveiller();
        }));
        self.disposer();
    }

    /// Prend le résultat de l'analyse, s'il est là.
    fn recevoir(&mut self) {
        let Some(r) = verrou(&self.suivi.fini).take() else { return };
        if let Some(f) = self.fil.take() {
            let _ = f.join();
        }
        match r {
            Err(e) => {
                self.message = format!("« {} » ne s'analyse pas : {e}.", self.nom());
                self.fermer();
            }
            Ok(a) => {
                self.morceau = self.morceau.min(a.morceaux.len() - 1);
                self.bilan = a.bilan();
                self.noyau.ligne(&format!("{}, {}", compte(a.morceaux.len(), "morceau de code"), compte(self.bilan.fonctions, "fonction")));
                self.analyse = Some(a);
                // Après un remplacement, la même fonction
                let f = self.fonction.take();
                self.montrer(f);
            }
        }
    }

    fn fermer(&mut self) {
        (self.chemin, self.analyse, self.fonction) = (None, None, None);
        self.noyau.fichier_montre("");
        self.noyau.ligne("");
        self.disposer();
    }

    fn nom(&self) -> String {
        self.chemin.as_deref().and_then(Path::file_stem).unwrap_or_default().to_string_lossy().into_owned()
    }

    /// Montre le code d'une fonction du morceau choisi, ou le referme.
    fn montrer(&mut self, f: Option<u32>) {
        self.fonction = None;
        if let (Some(a), Some(d)) = (&self.analyse, f) {
            if let Some(x) = a.morceaux[self.morceau].fonction(d) {
                self.listing = a.vue(self.morceau).listing(x);
                (self.fonction, self.en_haut) = (Some(d), true);
            }
        }
        self.disposer();
    }

    /// Va à une fonction d'un autre morceau, et garde le chemin du retour.
    fn aller(&mut self, m: usize, f: u32) {
        if let Some(d) = self.fonction {
            self.passees.push((self.morceau, d));
        }
        self.morceau = m;
        self.montrer(Some(f));
    }

    /// Chaque liste a sa surface : elle retrouve son défilement.
    fn disposer(&mut self) {
        let liste = match (&self.chemin, self.onglet) {
            (None, _) => "accueil".into(),
            (_, 1) => format!("fonctions{}", self.morceau),
            (_, n) => format!("liste{n}"),
        };
        let corps = match (self.fonction.is_some(), self.large) {
            (false, _) => format!("{liste} interface 1"),
            (true, false) => format!("{liste} interface 1, code interface 2"),
            (true, true) => format!("colonnes({liste} interface 2, code interface 3) 1"),
        };
        let barre = if self.chemin.is_some() { "barre interface 64dp, " } else { "" };
        let arbre = format!("lignes({barre}{corps})");
        if arbre != self.arbre {
            self.noyau.decouper(&arbre);
            self.arbre = arbre;
        }
    }

    // ---- Ce que montre chaque surface ----

    fn accueil(&mut self, ui: Interface) {
        if !self.message.is_empty() {
            ui.paragraphe(&self.message);
        }
        let mut l = Vec::new();
        chercher(Path::new(JEUX), 0, &mut l);
        l.sort();
        if l.is_empty() {
            ui.paragraphe("Posez l'image d'un disque de PlayStation, un .cue et ses .bin, dans le dossier Reflow/jeux. Ou ouvrez-la depuis l'Explorateur.");
            return;
        }
        ui.section("Disques");
        let mut choisi = None;
        for p in &l {
            let nom = p.file_stem().unwrap_or_default().to_string_lossy();
            if ui.ligne_icone(&self.noyau.icone_de(&p.to_string_lossy(), false), &nom, "", false) {
                choisi = Some(p.clone());
            }
        }
        if let Some(p) = choisi {
            self.ouvrir(p);
        }
    }

    fn barre(&mut self, ui: Interface) {
        ui.rangee(&[1.0, 6.0]);
        let haut = ui.bouton_icone("haut", "");
        let mut o = self.onglet;
        if ui.onglets(&ONGLETS, &mut o) {
            self.onglet = o;
            self.montrees = PAGE;
            self.filtre.clear();
            self.disposer();
        }
        if haut {
            self.cesser();
            self.fermer();
        }
    }

    fn code(&mut self, ui: Interface) {
        let Some(a) = &self.analyse else { return };
        ui.section(&self.nom());
        if let Some(d) = &a.disque {
            let octets: u64 = d.fichiers.iter().map(|f| f.taille as u64).sum();
            let pistes = if d.musiques > 0 { format!(", {}", compte(d.musiques, "piste de musique")) } else { String::new() };
            ui.paragraphe(&format!("{} · {}, {}{pistes}", d.volume, compte(d.fichiers.len(), "fichier"), taille(octets)));
        }
        let mut choisi = None;
        for (i, m) in a.morceaux.iter().enumerate() {
            match i {
                0 => ui.section("Exécutable"),
                1 => ui.section("Chargés en cours de route"),
                _ => {}
            }
            let ou = m.base.map_or("adresse inconnue".into(), |b| format!("{b:08x}"));
            if ui.ligne_icone("", &m.nom, &format!("{ou} · {}", compte(m.fonctions.len(), "fonction")), i == self.morceau) {
                choisi = Some(i);
            }
        }
        ui.section("En tout");
        let b = &self.bilan;
        let mut t = format!("{}, {} de code.", compte(b.fonctions, "fonction"), taille(b.octets));
        t.push_str(&format!("\n{} à une adresse calculée en cours de route.", compte(b.indirects, "appel")));
        t.push_str(&format!("\n{} dont la destination n'est pas retrouvée.", compte(b.perdus, "saut")));
        t.push_str(&format!("\n{} du coprocesseur 3D.", compte(b.gte, "calcul")));
        t.push_str(&format!("\n{} dont on ne sait pas qui les appelle.", compte(b.sans_appelant, "fonction")));
        ui.paragraphe(&t);
        let sony: Vec<&str> = a.morceaux.iter().flat_map(|m| m.sony.iter().map(String::as_str)).collect();
        if !sony.is_empty() {
            ui.paragraphe(&format!("Bibliothèques de Sony reconnues à leur marque : {}.", sony.join(", ")));
        }
        if let Some(i) = choisi {
            (self.morceau, self.onglet, self.montrees) = (i, 1, PAGE);
            self.filtre.clear();
            self.passees.clear();
            self.montrer(None);
        }
    }

    fn fonctions(&mut self, ui: Interface) {
        let Some(a) = &self.analyse else { return };
        let noms: Vec<&str> = a.morceaux.iter().map(|m| m.nom.as_str()).collect();
        let mut m = self.morceau;
        ui.rangee(&[3.0, 2.0]);
        let autre = ui.menu("Morceau", &noms, &mut m);
        ui.menu("Trier", &TRIS, &mut self.tri);
        ui.champ("Chercher : adresse, nom, GPU, CD, GTE…", &mut self.filtre);
        let cherche = self.filtre.trim().to_lowercase();
        let mut l: Vec<&Fonction> = a.morceaux[self.morceau].fonctions.iter().filter(|f| cherche.is_empty() || libelle(f).to_lowercase().contains(&cherche) || f.circuits().to_lowercase().contains(&cherche)).collect();
        match self.tri {
            1 => l.sort_by_key(|f| std::cmp::Reverse(f.corps.len())),
            2 => l.sort_by_key(|f| std::cmp::Reverse(f.appels.len() + f.indirects.len())),
            _ => {}
        }
        if l.is_empty() {
            ui.paragraphe(match (a.morceaux[self.morceau].base, cherche.is_empty()) {
                (None, _) => "Ce fichier contient du code, mais on n'a pas retrouvé l'adresse où il se place.",
                (_, true) => "Aucune fonction ici.",
                _ => "Rien de ce nom ici.",
            });
        }
        let mut touchee = None;
        for f in l.iter().take(self.montrees) {
            let c = f.circuits();
            let detail = if c.is_empty() { taille(f.octets()) } else { format!("{c} · {}", taille(f.octets())) };
            if ui.ligne_icone("", &libelle(f), &detail, self.fonction == Some(f.debut)) {
                touchee = Some(f.debut);
            }
        }
        if l.len() > self.montrees && ui.bouton("Montrer la suite") {
            self.montrees += PAGE;
        }
        if autre {
            (self.morceau, self.montrees) = (m, PAGE);
            self.passees.clear();
            self.montrer(None);
        } else if let Some(d) = touchee {
            self.passees.clear();
            // La toucher encore referme son code
            self.montrer(Some(d).filter(|d| self.fonction != Some(*d)));
        }
    }

    fn fichiers(&mut self, ui: Interface) {
        let Some(a) = &self.analyse else { return };
        let Some(d) = &a.disque else {
            ui.paragraphe("C'est un exécutable seul, sans disque.");
            return;
        };
        ui.champ("Chercher un fichier", &mut self.filtre);
        let cherche = self.filtre.trim().to_lowercase();
        let l: Vec<_> = d.fichiers.iter().filter(|f| cherche.is_empty() || f.nom.to_lowercase().contains(&cherche)).collect();
        if l.is_empty() {
            ui.paragraphe("Rien de ce nom ici.");
        }
        let mut choisi = None;
        for f in l.iter().take(self.montrees) {
            // Ceux qui portent du code mènent à leurs fonctions
            let m = a.morceaux.iter().position(|m| m.nom == f.nom);
            let detail = format!("{}{}", if m.is_some() { "code · " } else { "" }, taille(f.taille as u64));
            if ui.ligne_icone("", &f.nom, &detail, false) {
                choisi = m;
            }
        }
        if l.len() > self.montrees && ui.bouton("Montrer la suite") {
            self.montrees += PAGE;
        }
        if let Some(i) = choisi {
            (self.morceau, self.onglet, self.montrees) = (i, 1, PAGE);
            self.filtre.clear();
            self.passees.clear();
            self.montrer(None);
        }
    }

    fn fiche(&mut self, ui: Interface) {
        let (Some(a), Some(d)) = (&self.analyse, self.fonction) else { return };
        let vue = a.vue(self.morceau);
        let Some(f) = vue.ici.fonction(d) else { return };
        let c = f.circuits();
        ui.rangee(&[5.0, 1.0]);
        ui.paragraphe(&format!("{} · {}{}{}", libelle(f), compte(f.corps.len(), "instruction"), if c.is_empty() { "" } else { " · " }, c));
        let fermer = ui.bouton_icone("fermer", "");
        // Le morceau d'une fonction appelée : celui-ci, ou l'exécutable
        let ou = |x: u32| if vue.ici.fonction(x).is_some() { self.morceau } else { 0 };
        let appelees: Vec<&Fonction> = f.appels.iter().filter_map(|x| vue.fonction(*x)).take(MENU).collect();
        let appelants: Vec<(usize, &Fonction)> = a.appelants(self.morceau, d).into_iter().filter_map(|(m, x)| Some((m, a.morceaux[m].fonction(x)?))).take(MENU).collect();
        let parts = vec![1.0; (!appelees.is_empty()) as usize + (!appelants.is_empty()) as usize + (!self.passees.is_empty()) as usize];
        if !parts.is_empty() {
            ui.rangee(&parts);
        }
        let mut vers = None;
        if !appelees.is_empty() {
            let n: Vec<String> = appelees.iter().map(|f| libelle(f)).collect();
            let n: Vec<&str> = n.iter().map(String::as_str).collect();
            vers = ui.menu_actions("Elle appelle", &n).map(|i| (ou(appelees[i].debut), appelees[i].debut));
        }
        if !appelants.is_empty() {
            let n: Vec<String> = appelants.iter().map(|(m, f)| if *m == self.morceau { libelle(f) } else { format!("{} · {}", libelle(f), a.morceaux[*m].nom) }).collect();
            let n: Vec<&str> = n.iter().map(String::as_str).collect();
            vers = ui.menu_actions("Appelée par", &n).map(|i| (appelants[i].0, appelants[i].1.debut)).or(vers);
        }
        let retour = !self.passees.is_empty() && ui.bouton("Retour");
        if std::mem::take(&mut self.en_haut) {
            ui.texte_aller(0, 0);
        }
        // Une copie : ce qu'on y taperait ne change rien
        let mut t = self.listing.clone();
        ui.texte_long("Code", &mut t, 0, CHASSE_FIXE);
        if fermer {
            self.passees.clear();
            self.montrer(None);
        } else if retour {
            if let Some((m, x)) = self.passees.pop() {
                self.morceau = m;
                self.montrer(Some(x));
            }
        } else if let Some((m, x)) = vers {
            self.aller(m, x);
        }
    }
}

impl Module for Analyseur {
    fn creer(noyau: Noyau, etat: &Etat) -> Option<Analyseur> {
        let mut a = Analyseur {
            noyau,
            chemin: None,
            analyse: None,
            bilan: Bilan::default(),
            message: String::new(),
            onglet: etat.lire("onglet", 0).min(ONGLETS.len() - 1),
            morceau: etat.lire("morceau", 0),
            tri: etat.lire("tri", 0).min(TRIS.len() - 1),
            filtre: String::new(),
            montrees: PAGE,
            fonction: None,
            listing: String::new(),
            passees: Vec::new(),
            en_haut: false,
            arbre: String::new(),
            large: false,
            suivi: Arc::default(),
            fil: None,
        };
        noyau.minimum(300.0, 300.0);
        let chemin: String = etat.lire("disque", String::new());
        if Path::new(&chemin).is_file() {
            a.fonction = Some(etat.lire("fonction", 0)).filter(|f| *f != 0);
            a.lancer(chemin.into());
        } else {
            a.disposer();
        }
        Some(a)
    }

    fn sauver(&self, etat: &mut Etat) {
        etat.ecrire("onglet", self.onglet);
        etat.ecrire("morceau", self.morceau);
        etat.ecrire("tri", self.tri);
        if let Some(p) = &self.chemin {
            etat.ecrire("disque", p.display());
        }
        if let Some(f) = self.fonction {
            etat.ecrire("fonction", f);
        }
    }

    fn dessiner(&mut self, s: &Surface) {
        let ui = s.interface();
        self.recevoir();
        if let Some(c) = self.noyau.fichier_recu() {
            self.ouvrir(c.into());
        }
        let nom = s.nom();
        if nom != "barre" && nom != "code" {
            // La largeur de la fenêtre, et non celle de la liste quand le code est à côté
            let largeur = s.taille().0 * if self.large && self.fonction.is_some() { 2.5 } else { 1.0 };
            if (largeur > LARGE) != self.large {
                self.large = largeur > LARGE;
                self.disposer();
            }
        }
        if nom == "barre" {
            self.barre(ui);
        } else if nom == "code" {
            self.fiche(ui);
        } else if self.occupe() {
            ui.paragraphe(&verrou(&self.suivi.dit).clone());
        } else if nom == "accueil" {
            self.accueil(ui);
        } else {
            match self.onglet {
                0 => self.code(ui),
                1 => self.fonctions(ui),
                _ => self.fichiers(ui),
            }
        }
    }
}

/// Le fil s'arrête avant que la mémoire ne soit rendue.
impl Drop for Analyseur {
    fn drop(&mut self) {
        self.cesser();
    }
}

module!(Analyseur);
