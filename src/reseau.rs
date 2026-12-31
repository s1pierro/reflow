//! La pièce du système `reflow.reseau` : ouvrir une adresse, lire ce qui arrive, fermer.
//!
//! Android tient les connexions (`Reseau.java`) : il sait chiffrer et vérifier les adresses
//! `https`. Un fil de Java par connexion remplit ici sa réserve ; quand elle est pleine, il
//! attend. Les modules, eux, n'appellent jamais Java : leurs fils n'y sont pas attachés, et
//! s'arrêteraient mal. Un seul fil, « courrier », transmet leurs demandes.

use crate::contrat::{Ecrire, TableNoyau, TableReseau, Texte, CONTRAT};
use crate::reveils;
use std::collections::{BTreeMap, VecDeque};
use std::ffi::c_void;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::time::Duration;

/// Ce qui attend d'être lu, au plus, en octets.
const RESERVE: usize = 256 * 1024;
/// Les connexions d'un exemplaire.
const LIENS: usize = 16;
/// Le plus long que `lire` attend, en millisecondes.
const ATTENTE: u32 = 10_000;

/// Où en est une connexion (`contrat::Reception`) ; 0 : le serveur n'a pas répondu.
const RECOIT: u32 = 1;
const FINI: u32 = 2;
const ECHEC: u32 = 3;

#[derive(Default)]
struct Dedans {
    etat: u32,
    recu: VecDeque<u8>,
    entetes: Vec<(String, String)>,
    erreur: String,
    ferme: bool,
}

struct Lien {
    /// L'exemplaire qui l'a ouverte, et où se comptent ses réveils.
    prise: u32,
    place: usize,
    dedans: Mutex<Dedans>,
    signal: Condvar,
}

/// Toutes celles que les modules n'ont pas fermées.
static OUVERTS: Mutex<BTreeMap<u32, Arc<Lien>>> = Mutex::new(BTreeMap::new());
static NUMERO: AtomicU32 = AtomicU32::new(1);

fn verrou<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

impl Lien {
    /// Change d'état et redessine la fenêtre ; ne revient pas sur une fin.
    fn passer(&self, etat: u32, faire: impl FnOnce(&mut Dedans)) {
        let mut d = verrou(&self.dedans);
        if d.etat >= FINI {
            return;
        }
        d.etat = etat;
        faire(&mut d);
        drop(d);
        self.signal.notify_all();
        reveils::marquer(self.place);
        crate::android::reveiller();
    }

    fn fermer(&self, numero: u32) {
        let mut d = verrou(&self.dedans);
        d.ferme = true;
        d.recu = VecDeque::new();
        let fini = d.etat >= FINI;
        drop(d);
        self.signal.notify_all();
        if !fini {
            demander("fermer", numero, numero.to_string());
        }
    }
}

fn lien(numero: u32) -> Option<Arc<Lien>> {
    verrou(&OUVERTS).get(&numero).cloned()
}

/// Une connexion attend ou reçoit encore.
pub fn actif() -> bool {
    let tous: Vec<Arc<Lien>> = verrou(&OUVERTS).values().cloned().collect();
    tous.iter().any(|l| verrou(&l.dedans).etat < FINI)
}

/// Confie une demande au fil qui parle à Java.
fn demander(fonction: &'static str, numero: u32, texte: String) {
    static COURRIER: OnceLock<Mutex<Sender<(&'static str, u32, String)>>> = OnceLock::new();
    let c = COURRIER.get_or_init(|| {
        let (envoi, arrivee) = channel::<(&'static str, u32, String)>();
        let fil = move || {
            let env = unsafe { crate::acces::attacher(crate::pannes::vm()) };
            for (fonction, numero, texte) in arrivee {
                let fait = env.zip(crate::pannes::activite()).is_some_and(|(e, a)| unsafe { crate::acces::appeler(e, a, "fr.s1pierro.reflow.Reseau", fonction, &texte) });
                if let Some(l) = lien(numero).filter(|_| !fait) {
                    l.passer(ECHEC, |d| d.erreur = "Android a refusé la connexion".into());
                }
            }
        };
        if let Err(e) = std::thread::Builder::new().name("courrier".into()).spawn(fil) {
            crate::android::log(&format!("réseau : {e}"));
        }
        Mutex::new(envoi)
    });
    if verrou(c).send((fonction, numero, texte)).is_err() {
        if let Some(l) = lien(numero) {
            l.passer(ECHEC, |d| d.erreur = "le réseau de Reflow est arrêté".into());
        }
    }
}

/// Les connexions d'un exemplaire.
pub struct Prise {
    numero: u32,
    place: usize,
    ferme: Mutex<bool>,
}

impl Prise {
    pub fn new(place: usize) -> Prise {
        Prise { numero: NUMERO.fetch_add(1, Relaxed), place, ferme: Mutex::new(false) }
    }

    /// Ferme tout, et n'accepte plus rien.
    pub fn fermer(&self) {
        *verrou(&self.ferme) = true;
        let mut tous = verrou(&OUVERTS);
        let miens: Vec<u32> = tous.iter().filter(|(_, l)| l.prise == self.numero).map(|(n, _)| *n).collect();
        let miens: Vec<(u32, Arc<Lien>)> = miens.into_iter().filter_map(|n| Some((n, tous.remove(&n)?))).collect();
        drop(tous);
        miens.iter().for_each(|(n, l)| l.fermer(*n));
    }

    fn ouvrir(&self, adresse: &str, entetes: &str) -> u32 {
        let ferme = verrou(&self.ferme);
        let mut tous = verrou(&OUVERTS);
        if *ferme || tous.values().filter(|l| l.prise == self.numero).count() >= LIENS {
            return 0;
        }
        let numero = NUMERO.fetch_add(1, Relaxed);
        let l = Arc::new(Lien { prise: self.numero, place: self.place, dedans: Mutex::default(), signal: Condvar::new() });
        tous.insert(numero, l.clone());
        drop(tous);
        let adresse = adresse.trim();
        let debut = adresse.get(..8).unwrap_or(adresse).to_ascii_lowercase();
        if !(debut.starts_with("http://") || debut.starts_with("https://")) || adresse.contains(|c: char| c.is_control() || c == ' ') {
            l.passer(ECHEC, |d| d.erreur = "l'adresse doit commencer par http:// ou https://, sans espace".into());
        } else {
            demander("ouvrir", numero, format!("{numero}\n{adresse}\n{}", entetes.replace('\r', "")));
        }
        numero
    }

    fn lien(&self, numero: u32) -> Option<Arc<Lien>> {
        lien(numero).filter(|l| l.prise == self.numero)
    }

    fn lire(&self, numero: u32, tampon: &mut [u8], attente: u32) -> usize {
        let Some(l) = self.lien(numero) else { return 0 };
        let mut d = verrou(&l.dedans);
        if d.recu.is_empty() && d.etat < FINI && attente > 0 {
            let delai = Duration::from_millis(attente.min(ATTENTE) as u64);
            d = l.signal.wait_timeout_while(d, delai, |d| d.recu.is_empty() && d.etat < FINI && !d.ferme).unwrap_or_else(|p| p.into_inner()).0;
        }
        let n = tampon.len().min(d.recu.len());
        tampon.iter_mut().zip(d.recu.drain(..n)).for_each(|(t, o)| *t = o);
        drop(d);
        if n > 0 {
            l.signal.notify_all();
        }
        n
    }
}

// ---- Ce que Java en dit ----

/// Android a reçu la réponse du serveur.
#[no_mangle]
pub extern "C" fn Java_fr_s1pierro_reflow_Reseau_reponse(env: *mut c_void, _classe: *mut c_void, numero: i32, entetes: *mut c_void) -> u8 {
    let t = unsafe { crate::acces::lire_jstring(env, entetes) }.unwrap_or_default();
    let Some(l) = lien(numero as u32) else { return 0 };
    l.passer(RECOIT, |d| d.entetes = t.lines().filter_map(|x| x.split_once(':')).map(|(n, v)| (n.trim().to_string(), v.trim().to_string())).collect());
    1
}

/// La suite. Attend que le module ait fait de la place.
#[no_mangle]
pub extern "C" fn Java_fr_s1pierro_reflow_Reseau_recu(env: *mut c_void, _classe: *mut c_void, numero: i32, donnees: *mut c_void, combien: i32) -> u8 {
    let Some(l) = lien(numero as u32) else { return 0 };
    let o = unsafe { crate::acces::octets(env, donnees, combien) };
    let mut d = l.signal.wait_while(verrou(&l.dedans), |d| d.recu.len() >= RESERVE && !d.ferme).unwrap_or_else(|p| p.into_inner());
    if d.ferme {
        return 0;
    }
    d.recu.extend(o);
    drop(d);
    l.signal.notify_all();
    1
}

#[no_mangle]
pub extern "C" fn Java_fr_s1pierro_reflow_Reseau_fini(env: *mut c_void, _classe: *mut c_void, numero: i32, erreur: *mut c_void) {
    let e = unsafe { crate::acces::lire_jstring(env, erreur) };
    if let Some(l) = lien(numero as u32) {
        l.passer(if e.is_some() { ECHEC } else { FINI }, |d| d.erreur = e.unwrap_or_default());
    }
}

// ---- Ce qu'un exemplaire en voit ----

unsafe fn prise<'a>(n: *const TableNoyau) -> &'a Prise {
    crate::noyau::prise(n)
}

extern "C" fn ouvrir(n: *const TableNoyau, adresse: Texte, entetes: Texte) -> u32 {
    unsafe { prise(n).ouvrir(&adresse.lire(), &entetes.lire()) }
}

extern "C" fn etat(n: *const TableNoyau, numero: u32) -> u32 {
    unsafe { prise(n) }.lien(numero).map_or(ECHEC, |l| verrou(&l.dedans).etat)
}

extern "C" fn erreur(n: *const TableNoyau, numero: u32, ecrire: Ecrire, sortie: *mut c_void) {
    let e = unsafe { prise(n) }.lien(numero).map_or("la connexion n'est pas ouverte".into(), |l| verrou(&l.dedans).erreur.clone());
    ecrire(sortie, Texte::de(&e));
}

extern "C" fn entete(n: *const TableNoyau, numero: u32, nom: Texte, ecrire: Ecrire, sortie: *mut c_void) -> bool {
    let (l, nom) = unsafe { (prise(n).lien(numero), nom.lire()) };
    let v = l.and_then(|l| verrou(&l.dedans).entetes.iter().find(|(c, _)| c.eq_ignore_ascii_case(&nom)).map(|(_, v)| v.clone()));
    if let Some(v) = &v {
        ecrire(sortie, Texte::de(v));
    }
    v.is_some()
}

extern "C" fn lire(n: *const TableNoyau, numero: u32, tampon: *mut u8, capacite: usize, attente: u32) -> usize {
    if tampon.is_null() || capacite == 0 {
        return 0;
    }
    unsafe { prise(n).lire(numero, std::slice::from_raw_parts_mut(tampon, capacite), attente) }
}

extern "C" fn fermer(n: *const TableNoyau, numero: u32) {
    if let Some(l) = unsafe { prise(n) }.lien(numero) {
        verrou(&OUVERTS).remove(&numero);
        l.fermer(numero);
    }
}

pub static TABLE: TableReseau = TableReseau { contrat: CONTRAT, taille: std::mem::size_of::<TableReseau>() as u32, ouvrir, etat, erreur, entete, lire, fermer };
