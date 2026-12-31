//! Les pannes graves (docs/contrat.md, point 7) : la faute qui arrête Reflow, et le module qui
//! ne rend plus la main.
//!
//! - **L'appel en cours** : avant d'entrer dans un module, le noyau dit lequel, et pour quoi
//!   faire (`pendant`). C'est ce qu'on lit quand il n'en ressort pas.
//! - **Au moment d'une faute** (`faute`), Android appelle Reflow une dernière fois. Presque rien
//!   n'est permis à cet endroit : ni mémoire neuve, ni verrou, ni Java. On écrit une note, dans
//!   un fichier du dossier privé, avec l'adresse du code en cause ; rien d'autre.
//! - **Le surveillant**, dans son fil, dort tant qu'aucun module ne travaille. Il propose de
//!   relancer Reflow quand un appel dure trop, et la relance après la faute d'un module.
//! - **Au lancement suivant** (`constat`), la note devient un texte lisible, et le noyau retient
//!   le module en cause.

use crate::atelier::lire_nom;
use std::ffi::{c_char, c_int, c_long, c_void, CString};
use std::path::Path;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicPtr, AtomicU32, AtomicU64, AtomicU8, AtomicUsize, Ordering::SeqCst};
use std::sync::{Once, OnceLock};

/// La note, dans le dossier privé.
const NOTE: &str = "panne.txt";
/// Ce que le noyau fait en ouvrant une bibliothèque ; aucun exemplaire n'est alors en cause.
pub const OUVERTURE: &str = "son ouverture";
/// Au bout de combien de secondes un appel est jugé trop long, puis combien on patiente quand
/// l'utilisateur a choisi d'attendre.
const TROP_LONG: u32 = 5;
const PATIENCE: u32 = 15;
/// Reflow ne se relance d'elle-même que si elle tournait depuis ce temps, en millisecondes :
/// une faute au démarrage ne doit pas la relancer sans fin.
const RODAGE: u64 = 10_000;

/// Les signaux d'une faute : ILL, TRAP, ABRT, BUS, FPE, SEGV.
const SIGNAUX: [c_int; 6] = [4, 5, 6, 7, 8, 11];
const ABANDON: c_int = 6;

#[repr(C)]
#[derive(Clone, Copy)]
struct Sigaction {
    // L'ordre d'Android en 64 bits, qui n'est pas celui de Linux
    drapeaux: c_int,
    fonction: usize,
    masque: u64,
    retour: usize,
}
const SA_SIGINFO: c_int = 4;
const SA_ONSTACK: c_int = 0x0800_0000;

#[repr(C)]
struct Temps {
    s: i64,
    ns: c_long,
}

#[repr(C)]
struct Attente {
    fd: c_int,
    voulu: i16,
    recu: i16,
}

#[repr(C)]
struct DlInfo {
    fichier: *const c_char,
    base: *mut c_void,
    symbole: *const c_char,
    adresse: *mut c_void,
}

extern "C" {
    fn sigaction(signal: c_int, neuf: *const Sigaction, ancien: *mut Sigaction) -> c_int;
    fn tgkill(programme: c_int, fil: c_int, signal: c_int) -> c_int;
    fn getpid() -> c_int;
    fn gettid() -> c_int;
    fn clock_gettime(horloge: c_int, t: *mut Temps) -> c_int;
    fn nanosleep(t: *const Temps, reste: *mut Temps) -> c_int;
    fn pipe2(fd: *mut c_int, drapeaux: c_int) -> c_int;
    fn poll(fd: *mut Attente, n: usize, ms: c_int) -> c_int;
    fn open(chemin: *const c_char, drapeaux: c_int, ...) -> c_int;
    fn read(fd: c_int, p: *mut c_void, n: usize) -> isize;
    fn write(fd: c_int, p: *const c_void, n: usize) -> isize;
    fn fsync(fd: c_int) -> c_int;
    fn close(fd: c_int) -> c_int;
    fn dladdr(adresse: *const c_void, info: *mut DlInfo) -> c_int;
}
const O_NONBLOCK: c_int = 0o4000;
const O_CLOEXEC: c_int = 0o2000000;
/// Écrire, en créant le fichier ou en le vidant.
const O_NEUF: c_int = 0o1 | 0o100 | 0o1000 | O_CLOEXEC;

/// Un temps qui ne recule jamais, en millisecondes.
fn maintenant() -> u64 {
    let mut t = Temps { s: 0, ns: 0 };
    unsafe { clock_gettime(1, &mut t) };
    t.s as u64 * 1000 + t.ns as u64 / 1_000_000
}

fn dormir(ms: u64) {
    unsafe { nanosleep(&Temps { s: (ms / 1000) as i64, ns: (ms % 1000 * 1_000_000) as c_long }, null_mut()) };
}

// ---------------------------------------------------------------------------
// L'appel en cours
// ---------------------------------------------------------------------------

/// Son texte : module, numéro, quoi, surface, empreinte, séparés par des tabulations. Des
/// octets atomiques : le surveillant et une faute le lisent sans prendre de verrou.
static TEXTE: [AtomicU8; 256] = [const { AtomicU8::new(0) }; 256];
/// Sa longueur ; zéro entre deux appels.
static LONGUEUR: AtomicUsize = AtomicUsize::new(0);
/// Combien d'appels ont commencé, et le fil qui les fait.
static APPELS: AtomicU64 = AtomicU64::new(0);
static FIL: AtomicI32 = AtomicI32::new(0);

/// Le surveillant dort sans limite de temps : le prochain appel doit le réveiller.
static DORT: AtomicBool = AtomicBool::new(false);
/// Le tuyau qui le réveille, et celui qui sert à lire la mémoire sans risque.
static REVEIL: [AtomicI32; 2] = [AtomicI32::new(-1), AtomicI32::new(-1)];
static SONDE: [AtomicI32; 2] = [AtomicI32::new(-1), AtomicI32::new(-1)];

fn reveiller() {
    unsafe { write(REVEIL[1].load(SeqCst), c"r".as_ptr() as *const c_void, 1) };
}

/// Entre dans le module `qui` (nom et numéro de l'exemplaire, 0 s'il n'y en a pas), pour y
/// faire `quoi`. Tant que `f` n'a pas rendu la main, ce module répond de tout.
pub fn pendant<R>((module, numero): (&str, u32), quoi: &str, surface: &str, empreinte: u64, f: impl FnOnce() -> R) -> R {
    struct Fin;
    impl Drop for Fin {
        fn drop(&mut self) {
            LONGUEUR.store(0, SeqCst);
        }
    }
    let t = format!("{module}\t{numero}\t{quoi}\t{empreinte:x}\t{surface}");
    let n = t.len().min(TEXTE.len());
    for (place, o) in TEXTE.iter().zip(t.bytes().map(|o| if o == b'\n' { b' ' } else { o })) {
        place.store(o, SeqCst);
    }
    FIL.store(unsafe { gettid() }, SeqCst);
    LONGUEUR.store(n, SeqCst);
    APPELS.fetch_add(1, SeqCst);
    if DORT.swap(false, SeqCst) {
        reveiller();
    }
    let _fin = Fin;
    f()
}

/// L'appel en cours, avec son rang ; rien s'il a fini entre-temps.
fn en_cours() -> Option<(u64, String)> {
    let rang = APPELS.load(SeqCst);
    let n = LONGUEUR.load(SeqCst);
    let t: Vec<u8> = TEXTE[..n].iter().map(|o| o.load(SeqCst)).collect();
    (n > 0 && APPELS.load(SeqCst) == rang && LONGUEUR.load(SeqCst) == n).then(|| (rang, String::from_utf8_lossy(&t).into_owned()))
}

// ---------------------------------------------------------------------------
// Les bibliothèques des modules, et où elles sont en mémoire
// ---------------------------------------------------------------------------

struct Biblio {
    debut: usize,
    fin: usize,
    /// Le nom de son fichier : il dit le module, la pièce et l'empreinte.
    nom: String,
}
/// Les plus anciennes laissent leur place : au-delà, une faute n'y serait plus reconnue.
static BIBLIOS: [AtomicPtr<Biblio>; 1024] = [const { AtomicPtr::new(null_mut()) }; 1024];
static NOMBRE: AtomicUsize = AtomicUsize::new(0);

/// Retient où vient d'être ouverte la bibliothèque `so`, dont `adresse` fait partie.
pub fn retenir(so: &Path, adresse: *const c_void) {
    let mut i = DlInfo { fichier: null(), base: null_mut(), symbole: null(), adresse: null_mut() };
    if unsafe { dladdr(adresse, &mut i) } == 0 || i.base.is_null() {
        return;
    }
    let debut = i.base as usize;
    let connue = |p: &AtomicPtr<Biblio>| unsafe { p.load(SeqCst).as_ref() }.is_some_and(|b| b.debut == debut);
    if BIBLIOS.iter().any(connue) {
        return;
    }
    // Sa taille, d'après son en-tête ELF : la fin du plus haut morceau chargé
    let lire = |o: usize| unsafe { ((debut + o) as *const u64).read_unaligned() };
    let (table, pas, n) = (lire(32) as usize, (lire(54) & 0xFFFF) as usize, (lire(56) & 0xFFFF) as usize);
    let taille = (0..n).map(|i| table + i * pas).filter(|p| lire(*p) as u32 == 1).map(|p| lire(p + 16) + lire(p + 40)).max().unwrap_or(0);
    let b = Biblio { debut, fin: debut + taille as usize, nom: so.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned()) };
    // Jamais rendue : la bibliothèque non plus n'est jamais refermée
    BIBLIOS[NOMBRE.fetch_add(1, SeqCst) % BIBLIOS.len()].store(Box::into_raw(Box::new(b)), SeqCst);
}

/// La bibliothèque où tombe cette adresse, et de combien. Une adresse de retour peut porter une
/// signature dans ses bits hauts.
fn trouver(adresse: u64) -> Option<(&'static Biblio, usize)> {
    [47, 39].iter().find_map(|bits| {
        let a = (adresse & ((1u64 << bits) - 1)) as usize;
        BIBLIOS.iter().filter_map(|p| unsafe { p.load(SeqCst).as_ref() }).find(|b| (b.debut..b.fin).contains(&a)).map(|b| (b, a - b.debut))
    })
}

// ---------------------------------------------------------------------------
// La faute
// ---------------------------------------------------------------------------

static CHEMIN: OnceLock<CString> = OnceLock::new();
static ANCIENS: OnceLock<[Sigaction; 6]> = OnceLock::new();
static NAISSANCE: AtomicU64 = AtomicU64::new(0);
/// Un fil écrit déjà la note ; elle est écrite.
static PRIS: AtomicBool = AtomicBool::new(false);
static ECRITE: AtomicBool = AtomicBool::new(false);
/// Ce que la faute demande au surveillant, et ce qu'il répond s'il n'y arrive pas.
static RELANCER: AtomicBool = AtomicBool::new(false);
static RATE: AtomicBool = AtomicBool::new(false);
/// Depuis combien de secondes le module ne rendait plus la main, quand c'est pour cela qu'on
/// arrête tout.
static FIGE: AtomicU32 = AtomicU32::new(0);
/// Le message d'un `panic` de Reflow elle-même.
static MESSAGE: [AtomicU8; 400] = [const { AtomicU8::new(0) }; 400];

/// Un texte qui se compose sans mémoire neuve ; ce qui dépasse est perdu.
struct Tampon {
    t: [u8; 1024],
    n: usize,
}

impl Tampon {
    fn octet(&mut self, o: u8) {
        if let Some(p) = self.t.get_mut(self.n) {
            *p = o;
            self.n += 1;
        }
    }
    fn texte(&mut self, s: &str) -> &mut Tampon {
        s.bytes().for_each(|o| self.octet(o));
        self
    }
    fn hexa(&mut self, v: u64) -> &mut Tampon {
        let chiffres = (64 - v.leading_zeros()).div_ceil(4).max(1);
        (0..chiffres).rev().for_each(|i| self.octet(b"0123456789abcdef"[(v >> (4 * i) & 15) as usize]));
        self
    }
    fn valeur(&mut self, cle: &str, v: u64) {
        self.texte(cle).texte(" = ").hexa(v).texte("\n");
    }
    fn atomes(&mut self, cle: &str, t: &[AtomicU8]) {
        self.texte(cle).texte(" = ");
        t.iter().map(|o| o.load(SeqCst)).take_while(|o| *o != 0).for_each(|o| self.octet(o));
        self.octet(b'\n');
    }
    fn endroit(&mut self, (b, ecart): (&Biblio, usize)) {
        self.texte("dans = ").texte(&b.nom).texte(" ").hexa(ecart as u64).texte("\n");
    }
    /// L'ajoute à la note et se vide.
    fn ecrire(&mut self, fd: c_int) {
        unsafe {
            write(fd, self.t.as_ptr() as *const c_void, self.n);
            fsync(fd);
        }
        self.n = 0;
    }
}

/// Deux mots de la mémoire, ou rien si l'adresse est fausse : c'est le système qui les lit, et
/// il refuse sans provoquer de faute.
fn sonder(adresse: u64) -> Option<[u64; 2]> {
    let mut v = [0u64; 2];
    unsafe {
        let ok = write(SONDE[1].load(SeqCst), adresse as *const c_void, 16) == 16 && read(SONDE[0].load(SeqCst), v.as_mut_ptr() as *mut c_void, 16) == 16;
        ok.then_some(v)
    }
}

/// Écrit la note. `contexte` : les registres du fil en faute, s'il y en a un. Rend vrai si un
/// module est en cause.
fn noter(signal: c_int, code: c_int, adresse: u64, contexte: *const c_void) -> bool {
    // Les registres d'un ARM 64 bits, à leur place dans `ucontext_t`
    let registre = |n: usize| if contexte.is_null() { 0 } else { unsafe { ((contexte as *const u8).add(184 + 8 * n) as *const u64).read_unaligned() } };
    let (mut cadre, retour, pile, pc) = (registre(29), registre(30), registre(31), registre(32));
    let n = LONGUEUR.load(SeqCst);
    let fil = contexte.is_null() || FIL.load(SeqCst) == unsafe { gettid() };
    let mut t = Tampon { t: [0; 1024], n: 0 };
    t.valeur("signal", signal as u64);
    // Les registres ne disent une adresse que si la faute vient du code lui-même
    if code > 0 {
        t.valeur("adresse", adresse);
        t.valeur("pile", pile);
    }
    t.valeur("age", maintenant().saturating_sub(NAISSANCE.load(SeqCst)));
    t.valeur("fige", FIGE.load(SeqCst) as u64);
    if n > 0 && fil {
        t.texte("appel = ");
        TEXTE[..n].iter().for_each(|o| t.octet(o.load(SeqCst)));
        t.octet(b'\n');
    }
    t.atomes("message", &MESSAGE);
    // Une adresse de retour suit l'appel : un octet avant, on est encore dans la fonction qui l'a
    // fait. Après un appel sans retour, ce serait déjà la suivante
    let appelant = |retour: u64| trouver(retour.wrapping_sub(1));
    let mut ou = trouver(pc).or_else(|| appelant(retour));
    if let Some(o) = ou {
        t.endroit(o);
    }
    let Some(chemin) = CHEMIN.get() else { return false };
    let fd = unsafe { open(chemin.as_ptr(), O_NEUF, 0o600 as c_int) };
    if fd < 0 {
        return false;
    }
    t.ecrire(fd);
    // La faute est ailleurs (dans la bibliothèque du système, par exemple) : remonter les
    // appels jusqu'au premier module
    for _ in 0..64 {
        if ou.is_some() {
            break;
        }
        let Some([precedent, retour]) = sonder(cadre) else { break };
        ou = appelant(retour);
        if precedent <= cadre {
            break;
        }
        cadre = precedent;
    }
    if let Some(o) = ou {
        t.endroit(o);
        t.ecrire(fd);
    }
    unsafe { close(fd) };
    ECRITE.store(true, SeqCst);
    ou.is_some() || (n > 0 && fil)
}

/// Rend à Android ses propres fonctions : la prochaine faute arrête Reflow comme d'habitude.
fn remettre() {
    for (s, a) in SIGNAUX.iter().zip(ANCIENS.get().into_iter().flatten()) {
        unsafe { sigaction(*s, a, null_mut()) };
    }
}

unsafe extern "C" fn faute(signal: c_int, info: *mut c_void, contexte: *mut c_void) {
    // siginfo_t : le numéro, une erreur, le code, puis l'adresse
    let (code, adresse) = ((info as *const c_int).add(2).read(), (info as *const u64).add(2).read());
    if !PRIS.swap(true, SeqCst) {
        let module = noter(signal, code, adresse, contexte);
        let fige = FIGE.load(SeqCst) > 0;
        if fige || (module && maintenant() > NAISSANCE.load(SeqCst) + RODAGE) {
            // Le surveillant ouvre l'écran qui relance Reflow ; c'est lui qui nous arrête
            if !fige {
                RELANCER.store(true, SeqCst);
                reveiller();
            }
            for _ in 0..40 {
                if RATE.load(SeqCst) {
                    break;
                }
                dormir(100);
            }
        }
    } else {
        // Un autre fil écrit la note : le laisser finir
        dormir(4500);
    }
    remettre();
    // Une vraie faute se reproduit au retour ; un signal envoyé, non
    if code <= 0 {
        tgkill(getpid(), gettid(), signal);
    }
}

// ---------------------------------------------------------------------------
// Le surveillant
// ---------------------------------------------------------------------------

static VM: AtomicPtr<c_void> = AtomicPtr::new(null_mut());
static ACTIVITE: AtomicPtr<c_void> = AtomicPtr::new(null_mut());
/// Le message « ne répond plus » est à l'écran, et ce que l'utilisateur y a choisi.
static MONTRE: AtomicBool = AtomicBool::new(false);
static CHOIX: AtomicU32 = AtomicU32::new(0);
const ATTENDRE: u32 = 1;
const SANS_LUI: u32 = 2;

/// Au lancement : guette les fautes et surveille les modules. `vm`, `activite` : ceux que donne
/// Android ; l'activité peut changer ensuite.
pub fn armer(interne: &Path, vm: *mut c_void, activite: *mut c_void) {
    ACTIVITE.store(activite, SeqCst);
    static UNE_FOIS: Once = Once::new();
    UNE_FOIS.call_once(|| {
        VM.store(vm, SeqCst);
        NAISSANCE.store(maintenant(), SeqCst);
        if let Ok(c) = CString::new(interne.join(NOTE).to_string_lossy().as_bytes()) {
            let _ = CHEMIN.set(c);
        }
        for tuyau in [&REVEIL, &SONDE] {
            let mut fd = [-1; 2];
            unsafe { pipe2(fd.as_mut_ptr(), O_CLOEXEC | O_NONBLOCK) };
            tuyau.iter().zip(fd).for_each(|(a, f)| a.store(f, SeqCst));
        }
        let avant = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |i| {
            let t = i.to_string().replace('\n', " ");
            MESSAGE.iter().zip(t.bytes()).for_each(|(a, o)| a.store(o, SeqCst));
            crate::android::log(&t);
            avant(i);
        }));
        let _ = std::thread::Builder::new().name("surveillant".into()).spawn(surveiller);
        let notre = Sigaction { drapeaux: SA_SIGINFO | SA_ONSTACK, fonction: faute as *const () as usize, masque: !0, retour: 0 };
        let mut anciens = [notre; 6];
        for (s, a) in SIGNAUX.iter().zip(&mut anciens) {
            unsafe { sigaction(*s, null(), a) };
        }
        let _ = ANCIENS.set(anciens);
        for s in SIGNAUX {
            unsafe { sigaction(s, &notre, null_mut()) };
        }
    });
}

/// Android détruit cette activité : elle ne peut plus rien montrer.
pub fn oublier_activite(a: *mut c_void) {
    let _ = ACTIVITE.compare_exchange(a, null_mut(), SeqCst, SeqCst);
}

/// L'activité en cours, s'il y en a une : Android peut en changer pendant que Reflow tourne.
pub fn activite() -> Option<*mut c_void> {
    Some(ACTIVITE.load(SeqCst)).filter(|a| !a.is_null())
}

/// La machine virtuelle de Java, pour y attacher un fil.
pub fn vm() -> *mut c_void {
    VM.load(SeqCst)
}

/// Appelle une fonction de `Pannes.java` ; faux si Java a refusé.
fn java(env: Option<*mut c_void>, fonction: &str, texte: &str) -> bool {
    let a = ACTIVITE.load(SeqCst);
    env.is_some_and(|e| !a.is_null() && unsafe { crate::acces::appeler(e, a, "fr.s1pierro.reflow.Pannes", fonction, texte) })
}

fn surveiller() {
    let env = unsafe { crate::acces::attacher(VM.load(SeqCst)) };
    // L'appel suivi, combien de secondes il dure, et à partir de quand le dire
    let (mut suivi, mut tenues, mut seuil) = (0u64, 0u32, TROP_LONG);
    loop {
        let appel = en_cours();
        // Rien à surveiller : dormir jusqu'au prochain appel. Il a pu commencer entre-temps
        let mut attente = 1000;
        if appel.is_none() && !MONTRE.load(SeqCst) {
            let rang = APPELS.load(SeqCst);
            DORT.store(true, SeqCst);
            if rang == suivi && APPELS.load(SeqCst) == rang && LONGUEUR.load(SeqCst) == 0 {
                attente = -1;
            } else {
                DORT.store(false, SeqCst);
                suivi = rang;
            }
        }
        let mut p = Attente { fd: REVEIL[0].load(SeqCst), voulu: 1, recu: 0 };
        let reveille = unsafe { poll(&mut p, 1, attente) } > 0;
        let mut vide = [0u8; 64];
        while reveille && unsafe { read(p.fd, vide.as_mut_ptr() as *mut c_void, vide.len()) } == vide.len() as isize {}

        // La faute d'un module : Reflow repart d'un programme neuf
        if RELANCER.swap(false, SeqCst) && !java(env, "relancer", "") {
            RATE.store(true, SeqCst);
        }
        let maintenant = en_cours();
        // Des secondes comptées une à une : si Android endort Reflow, elles ne passent pas
        match &maintenant {
            Some((rang, _)) if *rang == suivi => tenues += !reveille as u32,
            Some((rang, _)) => (suivi, tenues, seuil) = (*rang, 0, TROP_LONG),
            None => (tenues, seuil) = (0, TROP_LONG),
        }
        if MONTRE.load(SeqCst) && tenues == 0 {
            // Il a fini par rendre la main
            MONTRE.store(false, SeqCst);
            java(env, "cacher", "");
        }
        match CHOIX.swap(0, SeqCst) {
            ATTENDRE => {
                seuil = tenues + PATIENCE;
                MONTRE.store(false, SeqCst);
            }
            SANS_LUI if maintenant.is_some() => {
                // Le fil figé dit lui-même où il en est, comme pour une faute
                FIGE.store(tenues.max(1), SeqCst);
                unsafe { tgkill(getpid(), FIL.load(SeqCst), ABANDON) };
                (0..20).take_while(|_| !ECRITE.load(SeqCst)).for_each(|_| dormir(50));
                if !ECRITE.load(SeqCst) && !PRIS.swap(true, SeqCst) {
                    noter(ABANDON, 0, 0, null());
                }
                if !java(env, "relancer", "") {
                    RATE.store(true, SeqCst);
                }
            }
            _ => {}
        }
        if let Some((_, t)) = maintenant.filter(|_| tenues >= seuil && !MONTRE.load(SeqCst) && FIGE.load(SeqCst) == 0) {
            let a = Appel::lire(&t);
            let texte = format!("Le module « {} » ne rend plus la main depuis {tenues} secondes ({}). Toutes les fenêtres attendent.\n\nRelancer Reflow sans lui garde les états déjà enregistrés.", a.module, a.quoi());
            // Avant l'appel : la réponse peut arriver pendant qu'il se fait
            MONTRE.store(true, SeqCst);
            if !java(env, "montrer", &texte) {
                MONTRE.store(false, SeqCst);
            }
            // Refusé (Reflow n'est pas à l'écran) : redemander plus tard
            seuil = tenues + PATIENCE;
        }
    }
}

/// Le choix fait dans le message ; faux s'il n'y en a pas à l'écran.
pub fn choisir(sans_lui: bool) -> bool {
    let montre = MONTRE.load(SeqCst);
    if montre {
        CHOIX.store(if sans_lui { SANS_LUI } else { ATTENDRE }, SeqCst);
        reveiller();
    }
    montre
}

/// Le bouton touché dans le message (`Pannes.choix`).
#[no_mangle]
pub extern "C" fn Java_fr_s1pierro_reflow_Pannes_choix(_env: *mut c_void, _classe: *mut c_void, sans_lui: u8) {
    choisir(sans_lui != 0);
}

// ---------------------------------------------------------------------------
// Au lancement suivant
// ---------------------------------------------------------------------------

/// L'appel en cours, relu.
#[derive(Default)]
struct Appel {
    module: String,
    numero: u32,
    action: String,
    empreinte: u64,
    surface: String,
}

impl Appel {
    fn lire(t: &str) -> Appel {
        let mut v = t.split('\t');
        let mut mot = || v.next().unwrap_or_default().to_string();
        let (module, numero, action, empreinte, surface) = (mot(), mot(), mot(), mot(), mot());
        Appel { module, numero: numero.parse().unwrap_or(0), action, empreinte: u64::from_str_radix(&empreinte, 16).unwrap_or(0), surface }
    }
    fn quoi(&self) -> String {
        if self.surface.is_empty() {
            self.action.clone()
        } else {
            format!("{} de « {} »", self.action, self.surface)
        }
    }
}

/// Ce qui a arrêté Reflow la dernière fois.
#[derive(Debug, PartialEq)]
pub struct Constat {
    /// Le module en cause ; aucun si la faute vient de Reflow.
    pub module: Option<String>,
    /// Son exemplaire ; 0 si on ne sait pas lequel.
    pub numero: u32,
    /// L'empreinte du code en cause ; 0 si on ne la connaît pas.
    pub empreinte: u64,
    /// La faute est venue en ouvrant la bibliothèque : elle ne doit plus l'être.
    pub ouverture: bool,
    /// Reflow venait d'être lancée.
    pub tot: bool,
    pub texte: String,
}

/// Lit la note laissée par la dernière faute ; à effacer (`oublier`) une fois retenue.
pub fn constat(interne: &Path) -> Option<Constat> {
    let t = String::from_utf8_lossy(&std::fs::read(interne.join(NOTE)).ok()?).into_owned();
    Some(raconter(&t, |so, ecart| symbole(&std::fs::read(interne.join("modules").join(so)).ok()?, ecart)))
}

pub fn oublier(interne: &Path) {
    let _ = std::fs::remove_file(interne.join(NOTE));
}

/// La note en clair. `fonction` : le nom de celle qui est à cette place d'une bibliothèque.
fn raconter(note: &str, fonction: impl Fn(&str, u64) -> Option<String>) -> Constat {
    let texte = |c: &str| note.lines().filter_map(|l| l.split_once(" = ")).find(|(k, _)| *k == c).map(|(_, v)| v.trim_end());
    let nombre = |c: &str| texte(c).and_then(|v| u64::from_str_radix(v, 16).ok());
    let appel = texte("appel").map(Appel::lire);
    let dans = texte("dans").and_then(|v| v.split_once(' ')).and_then(|(so, e)| Some((so, lire_nom(so)?, u64::from_str_radix(e, 16).ok()?)));

    let mut c = Constat { module: None, numero: 0, empreinte: 0, ouverture: false, tot: nombre("age").is_some_and(|a| a < RODAGE), texte: String::new() };
    let mut ou = None;
    if let Some((so, (fichier, empreinte), ecart)) = dans {
        let (module, piece) = fichier.split_once('.').map_or((fichier, None), |(m, p)| (m, Some(p)));
        let place = piece.map_or("Dans le module".to_string(), |p| format!("Dans la pièce « {p} »"));
        ou = Some(match fonction(so, ecart) {
            Some(f) => format!("{place}, fonction {f}."),
            None => format!("{place}, à 0x{ecart:x}."),
        });
        (c.module, c.empreinte) = (Some(module.to_string()), empreinte);
    }
    let mut quand = None;
    if let Some(a) = appel.filter(|a| c.module.as_ref().is_none_or(|m| *m == a.module)) {
        c.ouverture = a.action == OUVERTURE;
        if c.empreinte == 0 || c.ouverture {
            c.empreinte = a.empreinte;
        }
        c.numero = a.numero;
        quand = Some(format!("Pendant {}.", a.quoi()));
        c.module = Some(a.module);
    }

    let adresse = nombre("adresse");
    let debord = adresse.zip(nombre("pile")).is_some_and(|(a, p)| a.abs_diff(p) < 1 << 16);
    let cause = match (nombre("signal"), adresse) {
        (Some(7 | 11), Some(_)) if debord => "La pile a débordé : une fonction s'appelle sans fin, ou ses variables prennent trop de place".to_string(),
        (Some(7 | 11), Some(a)) if a < 4096 => format!("Faute de mémoire : adresse vide (0x{a:x})"),
        (Some(7 | 11), Some(a)) => format!("Faute de mémoire à l'adresse 0x{a:x}"),
        (Some(8), _) => "Calcul impossible".into(),
        (Some(4 | 5), _) => "Le code s'est arrêté sur une instruction interdite".into(),
        _ => "Le code a demandé l'arrêt du programme".into(),
    };
    let fige = nombre("fige").unwrap_or(0);
    let mut l = vec![if fige > 0 { format!("Il ne rendait plus la main depuis {fige} secondes : Reflow a été relancée sans lui.") } else { format!("{cause}. Reflow s'est arrêtée.") }];
    if c.module.is_none() {
        l.push("Aucun module n'est en cause.".into());
    }
    l.extend(ou);
    l.extend(quand);
    l.extend(texte("message").filter(|m| !m.is_empty()).map(|m| m.to_string()));
    c.texte = l.join("\n");
    c
}

/// Le nom de la fonction placée à `ecart` dans une bibliothèque, d'après ses tables de symboles.
fn symbole(elf: &[u8], ecart: u64) -> Option<String> {
    let lire = |o: usize, n: usize| elf.get(o..o.checked_add(n)?).map(|b| b.iter().rev().fold(0u64, |v, o| v << 8 | *o as u64));
    let (table, pas, n) = (lire(40, 8)? as usize, lire(58, 2)? as usize, lire(60, 2)? as usize);
    // Une section : sa nature, sa place, sa taille, et la section de ses noms
    let section = |i: usize| {
        let s = table.checked_add(i.checked_mul(pas)?)?;
        Some((lire(s + 4, 4)?, lire(s + 24, 8)? as usize, lire(s + 32, 8)? as usize, lire(s + 40, 4)? as usize))
    };
    for (_, debut, taille, noms) in (0..n).filter_map(section).filter(|s| s.0 == 2 || s.0 == 11) {
        let noms = section(noms)?.1;
        for s in (0..taille / 24).map(|i| debut + i * 24) {
            let (nom, genre, place, longueur) = (lire(s, 4)? as usize, lire(s + 4, 1)? & 15, lire(s + 8, 8)?, lire(s + 16, 8)?);
            if genre == 2 && place <= ecart && ecart - place < longueur {
                let t = elf.get(noms + nom..)?;
                let t = &t[..t.iter().position(|o| *o == 0)?];
                return Some(nom_lisible(&String::from_utf8_lossy(t)));
            }
        }
    }
    None
}

/// Un nom de C++ ou de Rust, sans ce que le compilateur y ajoute : ses deux derniers mots, sans
/// les types des arguments, que le C++ écrit à la suite.
fn nom_lisible(s: &str) -> String {
    if !s.starts_with("_Z") && !s.starts_with("_R") {
        return s.to_string();
    }
    let (o, mut i, mut mots) = (s.as_bytes(), 2, Vec::new());
    // « _ZN » annonce plusieurs mots qui se suivent ; sinon, il n'y en a qu'un
    let (cpp, plusieurs) = (s.starts_with("_Z"), s.starts_with("_ZN"));
    while i < o.len() {
        // Rust écrit « s…_ » devant certains mots, pour distinguer deux homonymes
        if s.starts_with("_R") && o[i] == b's' {
            if let Some(f) = o[i..].iter().take(16).position(|c| *c == b'_').filter(|f| o.get(i + f + 1).is_some_and(|c| c.is_ascii_digit())) {
                i += f + 1;
                continue;
            }
        }
        let chiffres = o[i..].iter().take_while(|c| c.is_ascii_digit()).count();
        let n: usize = s.get(i..i + chiffres).and_then(|c| c.parse().ok()).unwrap_or(0);
        i += chiffres;
        if cpp && !mots.is_empty() && (n == 0 || !plusieurs) {
            break;
        }
        if n == 0 {
            i += (chiffres == 0) as usize;
            continue;
        }
        i += (s.starts_with("_R") && o.get(i) == Some(&b'_')) as usize;
        let Some(m) = s.get(i..i + n) else { break };
        // L'ancienne écriture de Rust finit par une empreinte : h et seize chiffres
        if !(n == 17 && m.starts_with('h') && m[1..].bytes().all(|c| c.is_ascii_hexdigit())) {
            mots.push(m);
        }
        i += n;
    }
    if mots.is_empty() {
        return s.to_string();
    }
    mots[mots.len().saturating_sub(2)..].join("::")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_note_designe_la_piece() {
        let note = "signal = b\nadresse = 0\npile = 7ff0001000\nfige = 0\nappel = jeu\t2\tle dessin\t0\tmonde\nmessage = \ndans = jeu.affichage-00000000000000ff-123.so 1a4\n";
        let c = raconter(note, |so, e| (so.starts_with("jeu.affichage") && e == 0x1a4).then(|| "sol".into()));
        assert_eq!((c.module.as_deref(), c.numero, c.empreinte, c.ouverture), (Some("jeu"), 2, 0xff, false));
        assert_eq!(c.texte, "Faute de mémoire : adresse vide (0x0). Reflow s'est arrêtée.\nDans la pièce « affichage », fonction sol.\nPendant le dessin de « monde ».");
    }

    #[test]
    fn un_fil_d_un_autre_module_repond_de_lui_meme() {
        let c = raconter("signal = 6\nfige = 0\nappel = jeu\t1\tle dessin\t0\tmonde\ndans = gestes-0000000000000001-1.so 10\n", |_, _| None);
        assert_eq!((c.module.as_deref(), c.numero, c.empreinte), (Some("gestes"), 0, 1));
        assert!(!c.texte.contains("Pendant"));
    }

    #[test]
    fn sans_module_la_faute_est_a_reflow() {
        let c = raconter("signal = 6\nfige = 0\nmessage = panicked at src/ui.rs\n", |_, _| None);
        assert!(c.module.is_none() && c.texte.ends_with("Aucun module n'est en cause.\npanicked at src/ui.rs"));
    }

    #[test]
    fn une_ouverture_retient_la_bibliotheque() {
        let t = format!("signal = b\nadresse = 10\npile = 9000000\nfige = 0\nappel = jeu\t0\t{OUVERTURE}\tab\t\n");
        let c = raconter(&t, |_, _| None);
        assert_eq!((c.ouverture, c.numero, c.empreinte), (true, 0, 0xab));
        assert!(raconter("fige = 7\nsignal = 6\nappel = jeu\t1\tle dessin\t0\t\n", |_, _| None).texte.contains("depuis 7 secondes"));
    }

    #[test]
    fn les_noms_se_lisent() {
        assert_eq!(nom_lisible("poser_case"), "poser_case");
        assert_eq!(nom_lisible("_Z7avancerPKvRl"), "avancer");
        assert_eq!(nom_lisible("_ZL7avancerPK11ReflowNoyauP6Compte"), "avancer");
        assert_eq!(nom_lisible("_ZNK3jeu5Monde5poserEP6Compte"), "Monde::poser");
        assert_eq!(nom_lisible("_ZN8compteur3Pas7avancer17h0123456789abcdefE"), "Pas::avancer");
        assert_eq!(nom_lisible("_RNvCs1234_7m_essai6tomber"), "m_essai::tomber");
    }

    #[test]
    fn l_appel_en_cours_se_lit_pendant_lui_seulement() {
        let lu = pendant(("jeu", 3), "le dessin", "monde", 0, || en_cours().unwrap().1);
        let a = Appel::lire(&lu);
        assert_eq!((a.module.as_str(), a.numero, a.quoi().as_str()), ("jeu", 3, "le dessin de « monde »"));
    }
}
