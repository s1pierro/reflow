//! Le noyau : les modules chargés, leurs exemplaires et leurs pièces (docs/contrat.md,
//! points 1 et 1 bis).
//!
//! - L'atelier compile et livre (`Livraison`) ; le noyau, dans le fil de l'interface, ouvre
//!   ce qui est nouveau et le met en place entre deux images.
//! - **Une pièce changée** est échangée : les données de l'exemplaire ne bougent pas.
//! - **Un module changé** est remplacé : chaque exemplaire donne son état, un nouveau est créé
//!   avec ; si un seul refuse, l'ancienne version reste en place.
//! - **Une panne déclarée** (panic, exception) : l'exemplaire est abandonné tel quel, avec
//!   l'état qu'il avait après son dernier appel réussi.
//! - Les états sont gardés dans `Reflow/espace.txt`, en texte.
//!
//! Rien n'est jamais retiré de la mémoire : ni une bibliothèque ouverte, ni la table donnée à
//! un exemplaire abandonné, qu'un de ses fils pourrait encore lire.

use crate::atelier::{Livraison, Unite};
use crate::contrat::{TableModule, TableNoyau, TablePiece, Texte, CONTRAT};
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, RwLock};

extern "C" {
    fn dlopen(nom: *const c_char, drapeaux: c_int) -> *mut c_void;
    fn dlsym(h: *mut c_void, nom: *const c_char) -> *mut c_void;
    fn dlerror() -> *const c_char;
}
const RTLD_NOW: c_int = 2;
const RTLD_GLOBAL: c_int = 0x100;

/// Une pièce en place : son nom, son empreinte et sa table de fonctions.
#[derive(Clone)]
struct EnPlace {
    nom: String,
    empreinte: u64,
    fonctions: *const c_void,
}
// Une table de fonctions constante, dans une bibliothèque jamais refermée
unsafe impl Send for EnPlace {}
unsafe impl Sync for EnPlace {}

type Pieces = Arc<RwLock<Vec<EnPlace>>>;

/// Ce que reçoit un exemplaire : la table du contrat, en premier, puis ce qu'il faut au
/// noyau pour répondre.
#[repr(C)]
struct Service {
    table: TableNoyau,
    pieces: Pieces,
    ligne: Mutex<String>,
    panne: Mutex<Option<String>>,
}

fn verrou<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

extern "C" fn reveiller() {
    crate::android::reveiller();
}

extern "C" fn donner_piece(n: *const TableNoyau, nom: Texte) -> *const c_void {
    let (s, nom) = unsafe { (&*(n as *const Service), nom.lire()) };
    let p = s.pieces.read().unwrap_or_else(|p| p.into_inner());
    p.iter().find(|e| e.nom == nom).map_or(std::ptr::null(), |e| e.fonctions)
}

extern "C" fn dire_ligne(n: *const TableNoyau, t: Texte) {
    let (s, t) = unsafe { (&*(n as *const Service), t.lire()) };
    *verrou(&s.ligne) = t.replace('\n', " ");
}

extern "C" fn dire_panne(n: *const TableNoyau, t: Texte) {
    let (s, t) = unsafe { (&*(n as *const Service), t.lire()) };
    // La première est la cause ; les suivantes, des conséquences
    verrou(&s.panne).get_or_insert(t);
}

extern "C" fn ecrire(sortie: *mut c_void, t: Texte) {
    unsafe { (*(sortie as *mut String)).push_str(&t.lire()) }
}

/// Un exemplaire en marche. Sans `Drop` : oublié, il est abandonné.
#[derive(Clone, Copy)]
struct Vivant {
    table: &'static TableModule,
    service: *mut Service,
    corps: *mut c_void,
}

impl Vivant {
    /// Crée un exemplaire ; en cas d'échec, dit pourquoi.
    fn creer(table: &'static TableModule, pieces: &Pieces, etat: &str) -> Result<Vivant, String> {
        let noyau = TableNoyau {
            contrat: CONTRAT,
            taille: std::mem::size_of::<TableNoyau>() as u32,
            reveiller,
            piece: donner_piece,
            ligne: dire_ligne,
            panne: dire_panne,
        };
        let service = Box::into_raw(Box::new(Service { table: noyau, pieces: pieces.clone(), ligne: Mutex::default(), panne: Mutex::default() }));
        let v = Vivant { table, service, corps: (table.creer)(service as *const TableNoyau, Texte::de(etat)) };
        match v.panne() {
            Some(p) => Err(p),
            None if v.corps.is_null() => Err("le module a refusé cet état".into()),
            None => Ok(v),
        }
    }
    fn service(&self) -> &Service {
        unsafe { &*self.service }
    }
    fn panne(&self) -> Option<String> {
        verrou(&self.service().panne).clone()
    }
    fn ligne(&self) -> String {
        verrou(&self.service().ligne).clone()
    }
    fn etat(&self) -> Result<String, String> {
        let mut s = String::new();
        (self.table.sauver)(self.corps, ecrire, &mut s as *mut String as *mut c_void);
        self.panne().map_or(Ok(s), Err)
    }
    /// Après `detruire`, le module n'a plus de fil : sa table peut être rendue, sauf panne.
    fn detruire(self) {
        (self.table.detruire)(self.corps);
        if let Some(p) = self.panne() {
            crate::android::log(&format!("module, à la destruction : {p}"));
        } else {
            drop(unsafe { Box::from_raw(self.service) });
        }
    }
}

struct Exemplaire {
    numero: u32,
    vivant: Option<Vivant>,
    /// L'état après le dernier appel réussi.
    etat: String,
    panne: Option<String>,
}

impl Exemplaire {
    /// Relève la panne qu'un appel, ou un fil du module, a pu déclarer ; sinon, l'état.
    fn relever(&mut self) {
        let Some(v) = self.vivant else { return };
        match v.panne().map_or_else(|| v.etat(), Err) {
            Ok(e) => self.etat = e,
            Err(p) => {
                self.panne = Some(p);
                self.vivant = None;
            }
        }
    }
    fn lancer(&mut self, c: &Charge) {
        self.panne = None;
        match Vivant::creer(c.table, &c.pieces, &self.etat) {
            Ok(v) => self.vivant = Some(v),
            Err(p) => self.panne = Some(p),
        }
    }
}

/// Un module ouvert et ses pièces.
struct Charge {
    empreinte: u64,
    table: &'static TableModule,
    pieces: Pieces,
}

struct Module {
    nom: String,
    charge: Option<Charge>,
    exemplaires: Vec<Exemplaire>,
    /// Ce que la dernière livraison a changé, ou pourquoi elle n'a rien changé.
    dit: String,
    erreur: Option<String>,
}

/// Un module prêt à être mis en place : ses tables, avec leurs empreintes.
pub struct Ouvert {
    pub empreinte: u64,
    pub table: &'static TableModule,
    pub pieces: Vec<(String, u64, &'static TablePiece)>,
}

/// Ce qu'il y a à montrer d'un exemplaire.
pub struct VueExemplaire {
    pub numero: u32,
    pub en_marche: bool,
    pub ligne: String,
    pub panne: Option<String>,
}

/// Ce qu'il y a à montrer d'un module.
pub struct VueModule {
    pub nom: String,
    pub titre: String,
    pub charge: bool,
    pub pieces: Vec<String>,
    pub dit: String,
    pub erreur: Option<String>,
    pub exemplaires: Vec<VueExemplaire>,
}

#[derive(Default)]
pub struct Noyau {
    modules: Vec<Module>,
    /// `espace.txt`, et ce qui y est écrit.
    espace: Option<(PathBuf, String)>,
}

impl Noyau {
    /// Relit `espace.txt`, une fois ; les exemplaires attendent que leur module soit chargé.
    pub fn retrouver(&mut self, fichier: &Path) {
        if self.espace.is_some() {
            return;
        }
        let t = match std::fs::read(fichier) {
            Ok(v) => String::from_utf8_lossy(&v).into_owned(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            // Illisible n'est pas vide : ne pas l'écraser
            Err(e) => return crate::android::log(&format!("{} : {e}", fichier.display())),
        };
        for (nom, numero, etat) in lire_espace(&t) {
            let m = self.module(&nom);
            if m.exemplaires.iter().all(|e| e.numero != numero) {
                m.exemplaires.push(Exemplaire { numero, vivant: None, etat, panne: None });
            }
        }
        self.espace = Some((fichier.to_path_buf(), t));
    }

    /// Relève les états et écrit `espace.txt` s'il a changé.
    pub fn enregistrer(&mut self) {
        self.modules.iter_mut().flat_map(|m| &mut m.exemplaires).for_each(|e| e.relever());
        let t = self.ecrire_espace();
        let Some((f, ecrit)) = &mut self.espace else { return };
        if *ecrit == t {
            return;
        }
        // Écrit à côté, puis mis en place : une écriture coupée ne perd pas les états
        let neuf = f.with_extension("txt.neuf");
        match std::fs::write(&neuf, &t).and_then(|_| std::fs::rename(&neuf, &*f)) {
            Ok(()) => *ecrit = t,
            Err(e) => crate::android::log(&format!("{} : {e}", f.display())),
        }
    }

    fn ecrire_espace(&self) -> String {
        let mut r = String::new();
        for m in &self.modules {
            for e in &m.exemplaires {
                r += &format!("[{} {}]\n", m.nom, e.numero);
                for l in e.etat.lines().filter(|l| !l.is_empty()) {
                    // Une ligne d'état ne doit pas passer pour un titre
                    r += if l.starts_with(['[', '\\']) { "\\" } else { "" };
                    r += l;
                    r.push('\n');
                }
                r.push('\n');
            }
        }
        r
    }

    fn module(&mut self, nom: &str) -> &mut Module {
        let i = self.modules.iter().position(|m| m.nom == nom).unwrap_or_else(|| {
            self.modules.push(Module { nom: nom.into(), charge: None, exemplaires: Vec::new(), dit: String::new(), erreur: None });
            self.modules.len() - 1
        });
        &mut self.modules[i]
    }

    /// Met en place ce que l'atelier livre. `outils` : où est la bibliothèque du C++.
    pub fn livrer(&mut self, l: Livraison, outils: &Path) {
        let m = self.module(&l.module);
        let r = l.unites.and_then(|(module, pieces)| {
            let deja = m.charge.as_ref();
            // Ce qui n'a pas changé n'est pas rouvert
            let table = match deja.filter(|c| c.empreinte == module.empreinte) {
                Some(c) => c.table,
                None => ouvrir_module(&module, outils)?,
            };
            let mut p = Vec::new();
            for u in &pieces {
                p.push((u.nom.clone(), u.empreinte, ouvrir_piece(u, outils)?));
            }
            Ok(Ouvert { empreinte: module.empreinte, table, pieces: p })
        });
        match r.and_then(|o| self.installer(&l.module, o)) {
            Ok(quoi) => {
                let m = self.module(&l.module);
                m.dit = if l.dit.is_empty() { quoi } else { format!("{quoi} {}", l.dit) };
                m.erreur = None;
            }
            Err(e) => {
                let m = self.module(&l.module);
                m.dit.clear();
                m.erreur = Some(e);
            }
        }
    }

    /// Le cœur du remplacement à chaud ; dit ce qui a été fait, ou pourquoi rien ne change.
    pub fn installer(&mut self, nom: &str, o: Ouvert) -> Result<String, String> {
        verifier(o.table.contrat, o.table.taille as usize, std::mem::size_of::<TableModule>(), o.table.nom, nom)?;
        let mut en_place = Vec::new();
        for (n, empreinte, t) in &o.pieces {
            verifier(t.contrat, t.taille as usize, std::mem::size_of::<TablePiece>(), t.nom, n).map_err(|e| format!("pièce {n} : {e}"))?;
            if t.fonctions.is_null() {
                return Err(format!("pièce {n} : pas de fonctions"));
            }
            en_place.push(EnPlace { nom: n.clone(), empreinte: *empreinte, fonctions: t.fonctions });
        }
        let m = self.module(nom);
        m.exemplaires.iter_mut().for_each(|e| e.relever());

        // Le même module : ses pièces s'échangent, les données ne bougent pas
        if let Some(c) = m.charge.as_ref().filter(|c| c.empreinte == o.empreinte) {
            let mut place = c.pieces.write().unwrap_or_else(|p| p.into_inner());
            let change: Vec<&str> = en_place.iter().filter(|n| place.iter().all(|a| (&a.nom, a.empreinte) != (&n.nom, n.empreinte))).map(|n| n.nom.as_str()).collect();
            let r = match change.as_slice() {
                [] if place.len() == en_place.len() => "Rien n'a changé.".to_string(),
                [] => "Pièce retirée.".to_string(),
                [une] => format!("Pièce {une} échangée, données intactes."),
                n => format!("Pièces {} échangées, données intactes.", n.join(", ")),
            };
            let relancer = !change.is_empty();
            *place = en_place;
            drop(place);
            // Une version corrigée relance ce qui était en panne
            if relancer {
                m.exemplaires.iter_mut().filter(|e| e.vivant.is_none()).for_each(|e| e.lancer(c));
            }
            return Ok(r);
        }

        let neuve = Charge { empreinte: o.empreinte, table: o.table, pieces: Arc::new(RwLock::new(en_place)) };
        let premiere = m.charge.is_none();
        if premiere && m.exemplaires.is_empty() {
            m.exemplaires.push(Exemplaire { numero: 1, vivant: None, etat: String::new(), panne: None });
        }
        let mut nouveaux = Vec::new();
        for e in &m.exemplaires {
            let n = Vivant::creer(neuve.table, &neuve.pieces, &e.etat);
            if let (Err(p), true) = (&n, e.vivant.is_some()) {
                let raison = format!("remplacement abandonné, l'ancienne version reste en place : {p}");
                nouveaux.into_iter().flat_map(|n: Result<Vivant, String>| n).for_each(Vivant::detruire);
                return Err(raison);
            }
            nouveaux.push(n);
        }
        for (e, n) in m.exemplaires.iter_mut().zip(nouveaux) {
            if let Some(v) = e.vivant.take() {
                v.detruire();
            }
            match n {
                Ok(v) => (e.vivant, e.panne) = (Some(v), None),
                Err(p) => e.panne = Some(p),
            }
        }
        m.charge = Some(neuve);
        Ok(if premiere { "Module chargé." } else { "Module remplacé, état repris." }.to_string())
    }

    /// Un exemplaire de plus, à l'état vide.
    pub fn ouvrir(&mut self, nom: &str) -> Result<u32, String> {
        let m = self.modules.iter_mut().find(|m| m.nom == nom).ok_or(format!("module inconnu : {nom}"))?;
        let c = m.charge.as_ref().ok_or("ce module n'est pas chargé")?;
        let numero = m.exemplaires.iter().map(|e| e.numero).max().unwrap_or(0) + 1;
        let mut e = Exemplaire { numero, vivant: None, etat: String::new(), panne: None };
        e.lancer(c);
        m.exemplaires.push(e);
        Ok(numero)
    }

    fn exemplaire(&mut self, nom: &str, numero: u32) -> Result<(Option<&Charge>, &mut Exemplaire), String> {
        let m = self.modules.iter_mut().find(|m| m.nom == nom).ok_or(format!("module inconnu : {nom}"))?;
        let e = m.exemplaires.iter_mut().find(|e| e.numero == numero).ok_or(format!("{nom} n'a pas d'exemplaire {numero}"))?;
        Ok((m.charge.as_ref(), e))
    }

    /// Appuie sur le bouton « Essai » d'un exemplaire.
    pub fn essai(&mut self, nom: &str, numero: u32) -> Result<(), String> {
        let (_, e) = self.exemplaire(nom, numero)?;
        let v = e.vivant.ok_or("cet exemplaire n'est pas en marche")?;
        (v.table.essai)(v.corps);
        e.relever();
        Ok(())
    }

    /// Relance un exemplaire en panne, avec son dernier état ou un état vide.
    pub fn relancer(&mut self, nom: &str, numero: u32, avec_etat: bool) -> Result<(), String> {
        let (c, e) = self.exemplaire(nom, numero)?;
        let c = c.ok_or("ce module n'est pas chargé")?;
        if e.vivant.is_some() {
            return Err("cet exemplaire est en marche".into());
        }
        if !avec_etat {
            e.etat.clear();
        }
        e.lancer(c);
        Ok(())
    }

    /// Ferme un exemplaire et oublie son état.
    pub fn fermer(&mut self, nom: &str, numero: u32) -> Result<(), String> {
        let (_, e) = self.exemplaire(nom, numero)?;
        if let Some(v) = e.vivant.take() {
            v.detruire();
        }
        self.module(nom).exemplaires.retain(|e| e.numero != numero);
        Ok(())
    }

    /// Arrête tout et oublie les modules chargés, en gardant les états ; rend le nombre de
    /// modules déchargés.
    pub fn decharger(&mut self) -> usize {
        self.enregistrer();
        let mut n = 0;
        for m in &mut self.modules {
            for e in &mut m.exemplaires {
                if let Some(v) = e.vivant.take() {
                    v.detruire();
                }
                e.panne = None;
            }
            n += m.charge.take().is_some() as usize;
            m.dit.clear();
        }
        n
    }

    pub fn vues(&self) -> Vec<VueModule> {
        self.modules
            .iter()
            .map(|m| VueModule {
                nom: m.nom.clone(),
                titre: m.charge.as_ref().map_or(m.nom.clone(), |c| unsafe { format!("{}, version {}", c.table.titre.lire(), c.table.version.lire()) }),
                charge: m.charge.is_some(),
                pieces: m.charge.as_ref().map_or(Vec::new(), |c| c.pieces.read().unwrap_or_else(|p| p.into_inner()).iter().map(|p| p.nom.clone()).collect()),
                dit: m.dit.clone(),
                erreur: m.erreur.clone(),
                exemplaires: m.exemplaires.iter().map(|e| VueExemplaire { numero: e.numero, en_marche: e.vivant.is_some(), ligne: e.vivant.map(|v| v.ligne()).unwrap_or_default(), panne: e.panne.clone() }).collect(),
            })
            .collect()
    }

    /// En texte : pour le pilote, et pour le fichier `atelier.txt`.
    pub fn texte(&self) -> String {
        let mut r = String::new();
        for m in self.vues() {
            r += &format!("module {} {} ({})", m.nom, if m.charge { "chargé" } else { "déchargé" }, m.titre);
            if !m.pieces.is_empty() {
                r += &format!(", pièces : {}", m.pieces.join(", "));
            }
            r.push('\n');
            if !m.dit.is_empty() {
                r += &format!("  {}\n", m.dit);
            }
            if let Some(e) = &m.erreur {
                r += &format!("  erreur : {}\n", e.replace('\n', "\n    "));
            }
            for e in &m.exemplaires {
                r += &match &e.panne {
                    Some(p) => format!("  exemplaire {} en panne : {p}\n", e.numero),
                    None if e.en_marche => format!("  exemplaire {} : {}\n", e.numero, e.ligne),
                    None => format!("  exemplaire {} en attente\n", e.numero),
                };
            }
        }
        r
    }
}

/// Les sections `[module numéro]` et l'état écrit sous chacune.
fn lire_espace(t: &str) -> Vec<(String, u32, String)> {
    let mut r: Vec<(String, u32, String)> = Vec::new();
    let mut garde = false;
    for l in t.lines().map(|l| l.trim_end()) {
        if let Some(titre) = l.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            let s = titre.rsplit_once(' ').and_then(|(m, n)| Some((m.trim().to_string(), n.parse().ok()?, String::new())));
            garde = s.is_some();
            r.extend(s);
        } else if let Some((_, _, etat)) = r.last_mut().filter(|_| garde && !l.is_empty()) {
            *etat += l.strip_prefix('\\').unwrap_or(l);
            etat.push('\n');
        }
    }
    r
}

fn verifier(contrat: u32, taille: usize, attendue: usize, dit: Texte, nom: &str) -> Result<(), String> {
    if contrat != CONTRAT {
        return Err(format!("contrat {contrat} ; cette version de Reflow attend le {CONTRAT}"));
    }
    if taille < attendue {
        return Err(format!("table de {taille} octets au lieu de {attendue}"));
    }
    let dit = unsafe { dit.lire() };
    if dit != nom {
        return Err(format!("il se nomme « {dit} » dans son code, mais « {nom} » sur le disque"));
    }
    Ok(())
}

fn erreur_dl() -> String {
    unsafe {
        let e = dlerror();
        if e.is_null() {
            "?".into()
        } else {
            CStr::from_ptr(e).to_string_lossy().into_owned()
        }
    }
}

/// Ouvre une bibliothèque et rend la table que donne sa fonction `symbole`.
fn table_de(u: &Unite, outils: &Path, symbole: &CStr) -> Result<*const u32, String> {
    let chemin = |p: &Path| CString::new(p.to_string_lossy().as_bytes()).map_err(|e| e.to_string());
    unsafe {
        if u.cpp {
            // Ouverte d'abord par son chemin : le système la retrouve ensuite par son nom
            static CPP: Mutex<bool> = Mutex::new(false);
            let mut faite = verrou(&CPP);
            if !*faite && dlopen(chemin(&outils.join("lib/libc++_shared.so"))?.as_ptr(), RTLD_NOW | RTLD_GLOBAL).is_null() {
                return Err(format!("bibliothèque du C++ : {}", erreur_dl()));
            }
            *faite = true;
        }
        let h = dlopen(chemin(&u.so)?.as_ptr(), RTLD_NOW);
        if h.is_null() {
            return Err(format!("chargement refusé : {}", erreur_dl()));
        }
        let f = dlsym(h, symbole.as_ptr());
        if f.is_null() {
            return Err(format!("il n'a pas de fonction {}", symbole.to_string_lossy()));
        }
        let f: extern "C" fn() -> *const u32 = std::mem::transmute(f);
        let t = f();
        if t.is_null() {
            return Err(format!("{} n'a rien rendu", symbole.to_string_lossy()));
        }
        // Le numéro d'abord, seul : un autre contrat peut avoir une autre forme
        if *t != CONTRAT {
            return Err(format!("contrat {} ; cette version de Reflow attend le {CONTRAT}", *t));
        }
        Ok(t)
    }
}

fn ouvrir_module(u: &Unite, outils: &Path) -> Result<&'static TableModule, String> {
    table_de(u, outils, c"reflow_module").map(|t| unsafe { &*(t as *const TableModule) })
}

fn ouvrir_piece(u: &Unite, outils: &Path) -> Result<&'static TablePiece, String> {
    table_de(u, outils, c"reflow_piece").map(|t| unsafe { &*(t as *const TablePiece) }).map_err(|e| format!("pièce {} : {e}", u.nom))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contrat::{garder, table, Etat, Module as Contrat, Noyau as Vu, Piece};

    #[repr(C)]
    struct Pas {
        avancer: extern "C" fn(Vu, &mut i64),
    }
    impl Piece for Pas {
        const NOM: &'static str = "pas";
    }
    extern "C" fn un(_: Vu, v: &mut i64) {
        *v += 1;
    }
    extern "C" fn dix(_: Vu, v: &mut i64) {
        *v += 10;
    }
    extern "C" fn casse(n: Vu, v: &mut i64) {
        garder(n, || (), || panic!("cassé à {v}"))
    }
    const fn piece(p: &'static Pas) -> TablePiece {
        TablePiece { contrat: CONTRAT, taille: std::mem::size_of::<TablePiece>() as u32, nom: Texte::de("pas"), fonctions: p as *const Pas as *const c_void }
    }
    static UN: TablePiece = piece(&Pas { avancer: un });
    static DIX: TablePiece = piece(&Pas { avancer: dix });
    static CASSE: TablePiece = piece(&Pas { avancer: casse });

    /// Le même compteur en plusieurs versions ; il refuse un état supérieur à MAX.
    struct Compteur<const VERSION: u32, const MAX: i64>(Vu, i64);
    impl<const V: u32, const MAX: i64> Contrat for Compteur<V, MAX> {
        const NOM: &'static str = "compteur";
        const TITRE: &'static str = "Compteur";
        const VERSION: &'static str = "1";
        fn creer(n: Vu, etat: &Etat) -> Option<Self> {
            let v = etat.lire("valeur", 0);
            n.ligne(&format!("v{V} : {v}"));
            (v <= MAX).then_some(Compteur(n, v))
        }
        fn sauver(&self, etat: &mut Etat) {
            etat.ecrire("valeur", self.1);
        }
        fn essai(&mut self) {
            let p = self.0.piece::<Pas>().unwrap();
            (p.avancer)(self.0, &mut self.1);
            self.0.ligne(&format!("v{V} : {}", self.1));
        }
    }
    static V1: TableModule = table::<Compteur<1, 1000>>();
    static V2: TableModule = table::<Compteur<2, 1000>>();
    static V3: TableModule = table::<Compteur<3, 20>>();

    fn o(empreinte: u64, table: &'static TableModule, e: u64, p: &'static TablePiece) -> Ouvert {
        Ouvert { empreinte, table, pieces: vec![("pas".into(), e, p)] }
    }
    fn ligne(n: &Noyau, i: usize) -> String {
        n.vues()[0].exemplaires[i].ligne.clone()
    }

    #[test]
    fn une_piece_echangee_garde_les_donnees() {
        let mut n = Noyau::default();
        n.installer("compteur", o(1, &V1, 1, &UN)).unwrap();
        n.essai("compteur", 1).unwrap();
        // Une donnée absente de l'état survit aussi : l'exemplaire est le même
        let avant = n.modules[0].exemplaires[0].vivant.unwrap().corps;
        assert!(n.installer("compteur", o(1, &V1, 2, &DIX)).unwrap().contains("Pièce pas échangée"));
        assert_eq!(n.modules[0].exemplaires[0].vivant.unwrap().corps, avant);
        n.essai("compteur", 1).unwrap();
        assert_eq!(ligne(&n, 0), "v1 : 11");
        assert_eq!(n.installer("compteur", o(1, &V1, 2, &DIX)).unwrap(), "Rien n'a changé.");
    }

    #[test]
    fn un_module_remplace_reprend_l_etat_de_chaque_exemplaire() {
        let mut n = Noyau::default();
        n.installer("compteur", o(1, &V1, 2, &DIX)).unwrap();
        assert_eq!(n.ouvrir("compteur"), Ok(2));
        n.essai("compteur", 1).unwrap();
        n.essai("compteur", 2).unwrap();
        n.essai("compteur", 2).unwrap();
        n.installer("compteur", o(2, &V2, 2, &DIX)).unwrap();
        assert_eq!((ligne(&n, 0), ligne(&n, 1)), ("v2 : 10".into(), "v2 : 20".into()));
        // Un seul refuse (30 > 20) : aucun n'est remplacé
        n.essai("compteur", 2).unwrap();
        assert!(n.installer("compteur", o(3, &V3, 2, &DIX)).unwrap_err().contains("l'ancienne version reste"));
        n.essai("compteur", 1).unwrap();
        assert_eq!((ligne(&n, 0), ligne(&n, 1)), ("v2 : 20".into(), "v2 : 30".into()));
        // Le second fermé, le remplacement passe
        n.fermer("compteur", 2).unwrap();
        n.installer("compteur", o(3, &V3, 2, &DIX)).unwrap();
        assert_eq!(ligne(&n, 0), "v3 : 20");
    }

    #[test]
    fn une_panne_n_abat_que_son_exemplaire() {
        let mut n = Noyau::default();
        n.installer("compteur", o(1, &V1, 1, &UN)).unwrap();
        n.ouvrir("compteur").unwrap();
        n.essai("compteur", 1).unwrap();
        n.installer("compteur", o(1, &V1, 3, &CASSE)).unwrap();
        n.essai("compteur", 1).unwrap();
        let v = n.vues();
        assert!(v[0].exemplaires[0].panne.as_ref().unwrap().contains("cassé à 1") && v[0].exemplaires[1].en_marche);
        assert!(n.essai("compteur", 1).is_err());
        // La pièce corrigée relance l'exemplaire, avec l'état d'avant la panne
        n.installer("compteur", o(1, &V1, 1, &UN)).unwrap();
        n.essai("compteur", 1).unwrap();
        assert_eq!(ligne(&n, 0), "v1 : 2");
    }

    #[test]
    fn les_etats_se_retrouvent_apres_un_arret() {
        let f = std::env::temp_dir().join(format!("reflow-espace-{}.txt", std::process::id()));
        let _ = std::fs::remove_file(&f);
        let mut n = Noyau::default();
        n.retrouver(&f);
        n.installer("compteur", o(1, &V1, 2, &DIX)).unwrap();
        n.essai("compteur", 1).unwrap();
        n.enregistrer();
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "[compteur 1]\nvaleur = 10\n\n");
        assert_eq!(n.decharger(), 1);
        assert!(!n.vues()[0].exemplaires[0].en_marche);
        // Un autre lancement ; un module absent garde sa place dans le fichier
        std::fs::write(&f, "[absent 4]\n\\[clé] = 1\n\n[compteur 3]\nvaleur = 40\n").unwrap();
        let mut n = Noyau::default();
        n.retrouver(&f);
        n.installer("compteur", o(1, &V1, 2, &DIX)).unwrap();
        n.essai("compteur", 3).unwrap();
        n.enregistrer();
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "[absent 4]\n\\[clé] = 1\n\n[compteur 3]\nvaleur = 50\n\n");
        std::fs::remove_file(f).unwrap();
    }

    #[test]
    fn un_mauvais_nom_ou_contrat_est_refuse() {
        let mut n = Noyau::default();
        assert!(n.installer("copie", o(1, &V1, 1, &UN)).unwrap_err().contains("se nomme « compteur »"));
        static VIEUX: TableModule = TableModule { contrat: 1, ..table::<Compteur<1, 1>>() };
        assert!(n.installer("compteur", o(1, &VIEUX, 1, &UN)).unwrap_err().contains("contrat 1"));
    }
}
