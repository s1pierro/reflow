//! La pièce du système `reflow.archives` : lister, extraire et créer des archives pour les modules.
//!
//! Chaque travail a son fil, dans Reflow : il ne touche à rien du module, qui peut donc se fermer
//! ou être remplacé à tout moment. Abandonné, un travail s'arrête et efface ce qu'il avait
//! commencé. Lire et écrire les formats : `archive`, `zip`.

use crate::archive::{self, Avance, Bilan};
use crate::contrat::{Ecrire, TableArchives, TableNoyau, Texte, CONTRAT};
use crate::{reveils, zip};
use std::collections::BTreeMap;
use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// Les travaux d'un exemplaire à la fois.
const TRAVAUX: usize = 4;
/// Les noms gardés d'une archive ; les suivants sont seulement comptés.
const NOMS: usize = 100_000;
/// Entre deux images qui montrent l'avancement.
const RYTHME: Duration = Duration::from_millis(250);

/// Où en est un travail (`contrat::Avancement`).
const EN_COURS: u32 = 0;
const FINI: u32 = 1;
const ECHEC: u32 = 2;

#[derive(Default)]
struct Dedans {
    etat: u32,
    avance: Avance,
    message: String,
    contenu: String,
    montre: Option<Instant>,
}

struct Travail {
    /// L'exemplaire qui l'a demandé, et où se comptent ses réveils.
    chantier: u32,
    place: usize,
    arret: AtomicBool,
    dedans: Mutex<Dedans>,
}

/// Tous ceux que les modules n'ont pas fermés.
static OUVERTS: Mutex<BTreeMap<u32, Arc<Travail>>> = Mutex::new(BTreeMap::new());
static NUMERO: AtomicU32 = AtomicU32::new(1);
/// Les fils qui travaillent, même pour un module déjà parti.
static OCCUPES: AtomicU32 = AtomicU32::new(0);

fn verrou<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// Un travail est en cours.
pub fn actif() -> bool {
    OCCUPES.load(Relaxed) > 0
}

impl Travail {
    fn montrer(&self) {
        reveils::marquer(self.place);
        crate::android::reveiller();
    }

    /// Note l'avancement ; false s'il faut arrêter.
    fn avancer(&self, a: Avance) -> bool {
        let mut d = verrou(&self.dedans);
        d.avance = a;
        let voir = d.montre.is_none_or(|t| t.elapsed() > RYTHME);
        if voir {
            d.montre = Some(Instant::now());
        }
        drop(d);
        if voir {
            self.montrer();
        }
        !self.arret.load(Relaxed)
    }

    fn finir(&self, r: Result<Bilan, String>) {
        let mut d = verrou(&self.dedans);
        match r {
            Ok(b) => {
                let liens = match b.laisses {
                    0 => String::new(),
                    1 => "un lien est laissé de côté".into(),
                    n => format!("{n} liens sont laissés de côté"),
                };
                (d.etat, d.message) = (FINI, liens);
                d.avance = Avance { part: 1.0, fichiers: b.fichiers, octets: b.octets };
            }
            Err(e) => (d.etat, d.message) = (ECHEC, e),
        }
        drop(d);
        self.montrer();
    }
}

/// Les travaux d'un exemplaire.
pub struct Chantier {
    numero: u32,
    place: usize,
    ferme: Mutex<bool>,
}

impl Chantier {
    pub fn new(place: usize) -> Chantier {
        Chantier { numero: NUMERO.fetch_add(1, Relaxed), place, ferme: Mutex::new(false) }
    }

    /// Abandonne tout, et n'accepte plus rien.
    pub fn fermer(&self) {
        *verrou(&self.ferme) = true;
        verrou(&OUVERTS).retain(|_, t| {
            let mien = t.chantier == self.numero;
            if mien {
                t.arret.store(true, Relaxed);
            }
            !mien
        });
    }

    fn lancer(&self, faire: impl FnOnce(&Travail) -> Result<Bilan, String> + Send + 'static) -> u32 {
        let ferme = verrou(&self.ferme);
        let mut tous = verrou(&OUVERTS);
        if *ferme || tous.values().filter(|t| t.chantier == self.numero).count() >= TRAVAUX {
            return 0;
        }
        let numero = NUMERO.fetch_add(1, Relaxed);
        let t = Arc::new(Travail { chantier: self.numero, place: self.place, arret: AtomicBool::new(false), dedans: Mutex::default() });
        tous.insert(numero, t.clone());
        drop(tous);
        OCCUPES.fetch_add(1, Relaxed);
        let sien = t.clone();
        let fil = move || {
            let r = faire(&sien);
            OCCUPES.fetch_sub(1, Relaxed);
            sien.finir(r);
        };
        if let Err(e) = std::thread::Builder::new().name("archives".into()).spawn(fil) {
            OCCUPES.fetch_sub(1, Relaxed);
            t.finir(Err(e.to_string()));
        }
        numero
    }

    fn travail(&self, numero: u32) -> Option<Arc<Travail>> {
        verrou(&OUVERTS).get(&numero).filter(|t| t.chantier == self.numero).cloned()
    }
}

/// Des chemins entiers : un module n'a pas de dossier à lui.
fn entier(p: &str) -> Result<PathBuf, String> {
    let p = PathBuf::from(p);
    if p.is_absolute() { Ok(p) } else { Err(format!("« {} » n'est pas un chemin entier", p.display())) }
}

// ---- Ce qu'un exemplaire en voit ----

unsafe fn chantier<'a>(n: *const TableNoyau) -> &'a Chantier {
    crate::noyau::chantier(n)
}

extern "C" fn lister(n: *const TableNoyau, archive: Texte) -> u32 {
    let (c, a) = unsafe { (chantier(n), archive.lire()) };
    c.lancer(move |t| {
        let mut gardes = 0;
        let mut noter = |taille: u64, nom: &str| {
            gardes += 1;
            if gardes <= NOMS {
                // Une ligne par nom : un retour dans un nom la couperait
                let nom = nom.replace(|c: char| c.is_control(), " ");
                verrou(&t.dedans).contenu.push_str(&format!("{taille} {nom}\n"));
            }
        };
        archive::lister(&entier(&a)?, &mut noter, &|a| t.avancer(a))
    })
}

extern "C" fn extraire(n: *const TableNoyau, archive: Texte, dossier: Texte) -> u32 {
    let (c, a, d) = unsafe { (chantier(n), archive.lire(), dossier.lire()) };
    c.lancer(move |t| archive::extraire(&entier(&a)?, &entier(&d)?, &|a| t.avancer(a)))
}

extern "C" fn compresser(n: *const TableNoyau, quoi: Texte, archive: Texte) -> u32 {
    let (c, q, a) = unsafe { (chantier(n), quoi.lire(), archive.lire()) };
    c.lancer(move |t| zip::creer(&entier(&q)?, &entier(&a)?, &|a| t.avancer(a)))
}

extern "C" fn etat(n: *const TableNoyau, travail: u32) -> u32 {
    unsafe { chantier(n) }.travail(travail).map_or(ECHEC, |t| verrou(&t.dedans).etat)
}

extern "C" fn avance(n: *const TableNoyau, travail: u32, fichiers: *mut u32, octets: *mut u64) -> f32 {
    let a = unsafe { chantier(n) }.travail(travail).map_or(Avance::default(), |t| verrou(&t.dedans).avance);
    unsafe {
        if !fichiers.is_null() {
            *fichiers = a.fichiers;
        }
        if !octets.is_null() {
            *octets = a.octets;
        }
    }
    a.part
}

extern "C" fn message(n: *const TableNoyau, travail: u32, ecrire: Ecrire, sortie: *mut c_void) {
    let m = unsafe { chantier(n) }.travail(travail).map_or("ce travail n'existe pas".into(), |t| verrou(&t.dedans).message.clone());
    ecrire(sortie, Texte::de(&m));
}

extern "C" fn contenu(n: *const TableNoyau, travail: u32, ecrire: Ecrire, sortie: *mut c_void) {
    let c = unsafe { chantier(n) }.travail(travail).map_or(String::new(), |t| verrou(&t.dedans).contenu.clone());
    ecrire(sortie, Texte::de(&c));
}

extern "C" fn fermer(n: *const TableNoyau, travail: u32) {
    if let Some(t) = unsafe { chantier(n) }.travail(travail) {
        verrou(&OUVERTS).remove(&travail);
        t.arret.store(true, Relaxed);
    }
}

pub static TABLE: TableArchives = TableArchives { contrat: CONTRAT, taille: std::mem::size_of::<TableArchives>() as u32, lister, extraire, compresser, etat, avance, message, contenu, fermer };
const _: () = assert!(EN_COURS == 0, "l'état de départ d'un travail");
