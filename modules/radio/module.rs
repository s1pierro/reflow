//! Une radio d'Internet : un fil lit le flux, Android le décode, le mixeur le joue.
//!
//! Elle continue sans fenêtre, et retient ses stations. Sont lus les flux MP3 et AAC directs, et
//! les listes `.m3u` et `.pls` qui y mènent ; pas les flux découpés en morceaux (HLS).
#[path = "../contrat.rs"]
mod contrat;
use contrat::*;
use std::collections::VecDeque;
use std::ffi::{c_char, c_void, CStr};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Au premier lancement ; ensuite, c'est la liste de l'utilisateur. Une nouvelle s'ajoute à la
/// fin : elle vient alors, une seule fois, au bout de sa liste.
const STATIONS: [(&str, &str); 9] = [
    ("FIP", "https://icecast.radiofrance.fr/fip-midfi.mp3"),
    ("France Inter", "https://icecast.radiofrance.fr/franceinter-midfi.mp3"),
    ("France Culture", "https://icecast.radiofrance.fr/franceculture-midfi.mp3"),
    ("France Musique", "https://icecast.radiofrance.fr/francemusique-midfi.mp3"),
    ("France Info", "https://icecast.radiofrance.fr/franceinfo-midfi.mp3"),
    ("Radio Nova", "http://novazz.ice.infomaniak.ch/novazz-128.mp3"),
    ("TSF Jazz", "http://tsfjazz.ice.infomaniak.ch/tsfjazz-high.mp3"),
    ("Radio Paradise", "https://stream.radioparadise.com/aac-128"),
    ("Mouv'", "https://icecast.radiofrance.fr/mouv-midfi.mp3"),
];
/// Combien en proposait la version 1, qui ne le notait pas.
const PREMIERES: usize = 7;

/// En trames : ce qu'il faut d'avance pour commencer, ce qu'on garde au plus, et ce qui attend
/// dans le mixeur. L'avance couvre les hésitations du réseau.
const DEPART: usize = 48_000;
const AVANCE: usize = 4 * 48_000;
const MIXEUR: usize = 24_000;
/// L'attente avant chaque nouvel essai, en secondes.
const ESSAIS: [u64; 4] = [2, 5, 10, 30];
/// Un exemplaire remplacé reprend ce qu'il jouait ; pas une Reflow relancée le lendemain.
const REPRISE: u64 = 15;

// ---- Ce que la fenêtre et le fil se disent ----

#[derive(Clone, PartialEq)]
enum Phase {
    Arret,
    Connexion,
    Remplissage,
    Joue,
    Panne(String),
}

struct Commun {
    /// La station demandée : son nom, son adresse.
    voulue: Option<(String, String)>,
    /// Change à chaque demande : le fil sait que la sienne est passée.
    tour: u32,
    quitter: bool,
    phase: Phase,
    titre: String,
}

struct Partage {
    commun: Mutex<Commun>,
    signal: Condvar,
}

impl Partage {
    fn lire(&self) -> MutexGuard<'_, Commun> {
        self.commun.lock().unwrap_or_else(|p| p.into_inner())
    }
    /// Cette demande est-elle encore celle qu'on veut ?
    fn tient(&self, tour: u32) -> bool {
        let c = self.lire();
        c.tour == tour && !c.quitter
    }
    /// Change ce qui se montre, si la demande tient encore.
    fn noter(&self, noyau: Noyau, tour: u32, faire: impl FnOnce(&mut Commun)) {
        let mut c = self.lire();
        if c.tour != tour || c.quitter {
            return;
        }
        let avant = (c.phase.clone(), c.titre.clone());
        faire(&mut c);
        if avant != (c.phase.clone(), c.titre.clone()) {
            drop(c);
            self.montrer(noyau);
        }
    }
    /// La ligne d'état et l'applet.
    fn montrer(&self, noyau: Noyau) {
        let c = self.lire();
        let (nom, dit) = (c.voulue.as_ref().map(|v| v.0.clone()), c.dire());
        drop(c);
        match nom {
            Some(n) => {
                noyau.ligne(&dit);
                noyau.applet("", &n);
            }
            None => {
                noyau.ligne("");
                noyau.sans_applet();
            }
        }
        noyau.reveiller();
    }
}

impl Commun {
    fn dire(&self) -> String {
        match &self.phase {
            Phase::Arret => "À l'arrêt".into(),
            Phase::Connexion => "Connexion…".into(),
            Phase::Remplissage => "Remplissage…".into(),
            Phase::Joue if self.titre.is_empty() => "En direct".into(),
            Phase::Joue => self.titre.clone(),
            Phase::Panne(p) => format!("{p}. Nouvel essai dans un instant."),
        }
    }
}

// ---- Le fil : du réseau au mixeur ----

fn tourner(noyau: Noyau, p: &Partage) {
    let entree = noyau.son().entree("Radio");
    let (mut essais, mut dernier) = (0usize, 0u32);
    loop {
        let (adresse, tour) = {
            let c = p.signal.wait_while(p.lire(), |c| c.voulue.is_none() && !c.quitter).unwrap_or_else(|e| e.into_inner());
            match &c.voulue {
                Some(v) if !c.quitter => (v.1.clone(), c.tour),
                _ => return,
            }
        };
        if tour != dernier {
            (essais, dernier) = (0, tour);
        }
        p.noter(noyau, tour, |c| c.phase = Phase::Connexion);
        let r = ecouter(noyau, p, &adresse, tour, entree, &mut essais);
        if !p.tient(tour) {
            // Arrêtée, ou une autre est demandée : ce qui attend dans le mixeur se tait
            noyau.son().regler(entree, 0.0, 0.0);
            continue;
        }
        let e = r.err().unwrap_or_else(|| "La station s'est arrêtée".into());
        p.noter(noyau, tour, |c| c.phase = Phase::Panne(e));
        let delai = Duration::from_secs(ESSAIS[essais.min(ESSAIS.len() - 1)]);
        essais += 1;
        let _ = p.signal.wait_timeout_while(p.lire(), delai, |c| c.tour == tour && !c.quitter);
    }
}

/// Une connexion, fermée quand on n'en veut plus.
struct Lien(Reseau, u32);
impl Drop for Lien {
    fn drop(&mut self) {
        self.0.fermer(self.1)
    }
}

/// Joue une adresse jusqu'à ce qu'elle se coupe (`Err` : pourquoi), ou qu'on demande autre chose.
fn ecouter(noyau: Noyau, p: &Partage, adresse: &str, tour: u32, entree: u32, essais: &mut usize) -> Result<(), String> {
    let mut adresse = adresse.to_string();
    for _ in 0..4 {
        let r = noyau.reseau();
        // Le serveur glisse alors le titre du morceau dans le son
        let l = Lien(r, r.ouvrir(&adresse, "Icy-MetaData: 1"));
        while r.etat(l.1) == Reception::Attend {
            if !p.tient(tour) {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        if r.etat(l.1) == Reception::Echec {
            return Err(majuscule(&r.erreur(l.1)));
        }
        let sorte = r.entete(l.1, "Content-Type").unwrap_or_default().to_lowercase();
        let chemin = adresse.split('?').next().unwrap_or_default().to_lowercase();
        if !["mpegurl", "scpls"].iter().any(|s| sorte.contains(s)) && ![".m3u", ".m3u8", ".pls"].iter().any(|s| chemin.ends_with(s)) {
            return jouer(noyau, p, &l, tour, entree, essais);
        }
        adresse = suivre_liste(p, &l, tour)?;
    }
    Err("Trop de listes à la suite".into())
}

/// La première adresse d'une liste `.m3u` ou `.pls`.
fn suivre_liste(p: &Partage, l: &Lien, tour: u32) -> Result<String, String> {
    let (mut texte, mut morceau) = (Vec::new(), [0u8; 4096]);
    while texte.len() < 65_536 && p.tient(tour) {
        let etat = l.0.etat(l.1);
        let n = l.0.lire(l.1, &mut morceau, Duration::from_millis(100));
        texte.extend_from_slice(&morceau[..n]);
        if n == 0 && matches!(etat, Reception::Finie | Reception::Echec) {
            break;
        }
    }
    let texte = String::from_utf8_lossy(&texte);
    if texte.contains("#EXT-X-") {
        return Err("Ce flux est découpé en morceaux (HLS) : il n'est pas lu".into());
    }
    let adresse = texte.lines().filter(|l| !l.starts_with('#')).find_map(|l| l.find("http").map(|i| l[i..].trim().to_string()));
    adresse.ok_or_else(|| "Cette liste ne contient pas d'adresse".into())
}

fn jouer(noyau: Noyau, p: &Partage, l: &Lien, tour: u32, entree: u32, essais: &mut usize) -> Result<(), String> {
    let (r, son) = (l.0, noyau.son());
    let mut titres = Titres::new(r.entete(l.1, "icy-metaint").and_then(|v| v.parse().ok()).unwrap_or(0));
    let (mut brut, mut octets, mut perdus) = ([0u8; 16384], Vec::new(), 0usize);
    let mut decodeur: Option<Decodeur> = None;
    let mut trames: VecDeque<[f32; 2]> = VecDeque::new();
    // `net` : le mixeur a fini ce que la station d'avant y avait laissé
    let (mut joue, mut net) = (false, *essais > 0);
    p.noter(noyau, tour, |c| c.phase = Phase::Remplissage);
    while p.tient(tour) {
        // Lu avant les données : ce qui arrive entre les deux ne sera pas perdu
        let etat = r.etat(l.1);
        let plein = trames.len() > AVANCE;
        let n = if plein { 0 } else { r.lire(l.1, &mut brut, Duration::from_millis(20)) };
        if plein {
            std::thread::sleep(Duration::from_millis(20));
        }
        if let Some(t) = titres.separer(&brut[..n], &mut octets) {
            p.noter(noyau, tour, |c| c.titre = t);
        }
        let mut ici = 0;
        loop {
            match chercher(&octets[ici..]) {
                Trouve::Manque => break,
                Trouve::Rejette => (ici, perdus) = (ici + 1, perdus + 1),
                Trouve::Trame(t) => {
                    if decodeur.as_ref().is_none_or(|d| d.forme != t.forme) {
                        decodeur = Some(Decodeur::new(t.forme)?);
                    }
                    if let Some(d) = &mut decodeur {
                        d.donner(&octets[ici + t.entete..ici + t.longueur], &mut trames)?;
                    }
                    (ici, perdus) = (ici + t.longueur, 0);
                }
            }
        }
        octets.drain(..ici);
        if perdus > 200_000 {
            return Err("Ce n'est ni du MP3 ni de l'AAC".into());
        }
        let fini = n == 0 && !plein && matches!(etat, Reception::Finie | Reception::Echec);
        if !joue && (trames.len() >= DEPART || (fini && !trames.is_empty())) {
            (joue, *essais) = (true, 0);
            p.noter(noyau, tour, |c| c.phase = Phase::Joue);
        }
        if joue && !net && son.reste(entree) == 0 {
            net = true;
        }
        if joue && net {
            son.regler(entree, 1.0, 0.0);
            while son.reste(entree) < MIXEUR && !trames.is_empty() {
                let suite = trames.as_slices().0;
                let k = son.verser(entree, &suite[..suite.len().min(4800)]);
                if k == 0 {
                    break;
                }
                trames.drain(..k);
            }
            if trames.is_empty() && !fini && son.reste(entree) < 960 {
                joue = false;
                p.noter(noyau, tour, |c| c.phase = Phase::Remplissage);
            }
        }
        if fini && trames.is_empty() {
            return Err(if etat == Reception::Echec { majuscule(&r.erreur(l.1)) } else { "La station a coupé le flux".into() });
        }
    }
    Ok(())
}

fn majuscule(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |p| p.to_uppercase().chain(c).collect())
}

/// Sépare le son des titres que le serveur y glisse : tous les `pas` octets, une longueur (en
/// seizaines d'octets), puis `StreamTitle='…';`.
struct Titres {
    pas: usize,
    avant: usize,
    reste: usize,
    texte: Vec<u8>,
}

impl Titres {
    fn new(pas: usize) -> Titres {
        Titres { pas, avant: pas, reste: 0, texte: Vec::new() }
    }

    fn separer(&mut self, mut d: &[u8], son: &mut Vec<u8>) -> Option<String> {
        if self.pas == 0 {
            son.extend_from_slice(d);
            return None;
        }
        let mut titre = None;
        while !d.is_empty() {
            if self.reste > 0 {
                let n = self.reste.min(d.len());
                self.texte.extend_from_slice(&d[..n]);
                (self.reste, d) = (self.reste - n, &d[n..]);
                if self.reste == 0 {
                    titre = lire_titre(&self.texte).or(titre);
                    self.texte.clear();
                }
            } else if self.avant == 0 {
                (self.reste, self.avant, d) = (d[0] as usize * 16, self.pas, &d[1..]);
            } else {
                let n = self.avant.min(d.len());
                son.extend_from_slice(&d[..n]);
                (self.avant, d) = (self.avant - n, &d[n..]);
            }
        }
        titre
    }
}

fn lire_titre(t: &[u8]) -> Option<String> {
    // De l'UTF-8, sinon l'ancien codage des langues d'Europe de l'Ouest
    let t = std::str::from_utf8(t).map_or_else(|_| t.iter().map(|o| *o as char).collect(), |s| s.to_string());
    let t = t.split_once("StreamTitle='")?.1;
    let t = t.split_once("';").map_or(t, |x| x.0);
    Some(t.trim_matches(|c: char| c.is_control() || c.is_whitespace()).to_string())
}

// ---- Les trames du MP3 et de l'AAC ----

#[derive(Clone, Copy, PartialEq)]
enum Forme {
    Mp3 { frequence: u32, voies: u32 },
    /// Et les deux octets qui décrivent le flux au décodeur.
    Aac { frequence: u32, voies: u32, fiche: [u8; 2] },
}

#[derive(Clone, Copy)]
struct Trame {
    forme: Forme,
    /// Ce que le décodeur ne lit pas, au début.
    entete: usize,
    longueur: usize,
}

enum Trouve {
    Manque,
    Rejette,
    Trame(Trame),
}

/// La trame au début de `d`. Celle qui la suit doit commencer pareil : deux octets pris au
/// hasard peuvent ressembler à un début.
fn chercher(d: &[u8]) -> Trouve {
    if d.len() < 7 {
        return Trouve::Manque;
    }
    let Some(t) = decrire(d) else { return Trouve::Rejette };
    if d.len() < t.longueur + 2 {
        return Trouve::Manque;
    }
    if d[t.longueur] == 0xFF && d[t.longueur + 1] & 0xFE == d[1] & 0xFE {
        Trouve::Trame(t)
    } else {
        Trouve::Rejette
    }
}

fn decrire(d: &[u8]) -> Option<Trame> {
    if d[0] != 0xFF || d[1] & 0xE0 != 0xE0 {
        return None;
    }
    if d[1] & 0xF6 == 0xF0 {
        const FREQUENCES: [u32; 13] = [96000, 88200, 64000, 48000, 44100, 32000, 24000, 22050, 16000, 12000, 11025, 8000, 7350];
        let (profil, i, voies) = (d[2] >> 6, d[2] >> 2 & 15, (d[2] & 1) << 2 | d[3] >> 6);
        let longueur = (d[3] as usize & 3) << 11 | (d[4] as usize) << 3 | d[5] as usize >> 5;
        let entete = if d[1] & 1 == 1 { 7 } else { 9 };
        let frequence = *FREQUENCES.get(i as usize)?;
        let fiche = ((profil as u16 + 1) << 11 | (i as u16) << 7 | (voies as u16) << 3).to_be_bytes();
        return (longueur > entete && (1..=2).contains(&voies)).then_some(Trame { forme: Forme::Aac { frequence, voies: voies as u32, fiche }, entete, longueur });
    }
    const UN: [u32; 15] = [0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320];
    const DEUX: [u32; 15] = [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160];
    let (version, couche) = (d[1] >> 3 & 3, d[1] >> 1 & 3);
    let (debit, f) = ((d[2] >> 4) as usize, (d[2] >> 2 & 3) as usize);
    if version == 1 || couche != 1 || debit == 0 || debit == 15 || f == 3 {
        return None;
    }
    let frequence = [44100, 48000, 32000][f] / [4, 1, 2, 1][version as usize];
    let (table, facteur) = if version == 3 { (UN, 144_000) } else { (DEUX, 72_000) };
    let longueur = (facteur * table[debit] / frequence) as usize + (d[2] >> 1 & 1) as usize;
    Some(Trame { forme: Forme::Mp3 { frequence, voies: if d[3] >> 6 == 3 { 1 } else { 2 } }, entete: 0, longueur })
}

// ---- Le décodeur d'Android (NdkMediaCodec.h) ----

#[repr(C)]
#[derive(Default)]
struct Info {
    debut: i32,
    taille: i32,
    temps: i64,
    drapeaux: u32,
}

#[link(name = "mediandk")]
extern "C" {
    fn AMediaCodec_createDecoderByType(sorte: *const c_char) -> *mut c_void;
    fn AMediaCodec_configure(c: *mut c_void, f: *const c_void, fenetre: *mut c_void, cle: *mut c_void, drapeaux: u32) -> i32;
    fn AMediaCodec_start(c: *mut c_void) -> i32;
    fn AMediaCodec_stop(c: *mut c_void) -> i32;
    fn AMediaCodec_delete(c: *mut c_void) -> i32;
    fn AMediaCodec_dequeueInputBuffer(c: *mut c_void, micros: i64) -> isize;
    fn AMediaCodec_getInputBuffer(c: *mut c_void, i: usize, taille: *mut usize) -> *mut u8;
    fn AMediaCodec_queueInputBuffer(c: *mut c_void, i: usize, debut: i64, taille: usize, temps: u64, drapeaux: u32) -> i32;
    fn AMediaCodec_dequeueOutputBuffer(c: *mut c_void, info: *mut Info, micros: i64) -> isize;
    fn AMediaCodec_getOutputBuffer(c: *mut c_void, i: usize, taille: *mut usize) -> *mut u8;
    fn AMediaCodec_releaseOutputBuffer(c: *mut c_void, i: usize, montrer: bool) -> i32;
    fn AMediaCodec_getOutputFormat(c: *mut c_void) -> *mut c_void;
    fn AMediaFormat_new() -> *mut c_void;
    fn AMediaFormat_delete(f: *mut c_void) -> i32;
    fn AMediaFormat_setString(f: *mut c_void, cle: *const c_char, v: *const c_char);
    fn AMediaFormat_setInt32(f: *mut c_void, cle: *const c_char, v: i32);
    fn AMediaFormat_setBuffer(f: *mut c_void, cle: *const c_char, d: *const c_void, taille: usize);
    fn AMediaFormat_getInt32(f: *mut c_void, cle: *const c_char, v: *mut i32) -> bool;
}

/// Pas encore ; le format a changé ; les tampons ont changé.
const PLUS_TARD: isize = -1;
const FORMAT: isize = -2;
const TAMPONS: isize = -3;

struct Decodeur {
    forme: Forme,
    c: *mut c_void,
    temps: u64,
    /// Ce que donne le décodeur : fréquence, voies, et des nombres à virgule ou des entiers.
    frequence: u32,
    voies: usize,
    virgule: bool,
    /// Pour passer à la fréquence du mixeur : la dernière trame, et où en est la suivante.
    derniere: [f32; 2],
    place: f64,
}

impl Decodeur {
    fn new(forme: Forme) -> Result<Decodeur, String> {
        let (sorte, frequence, voies, fiche): (&CStr, u32, u32, Option<[u8; 2]>) = match forme {
            Forme::Mp3 { frequence, voies } => (c"audio/mpeg", frequence, voies, None),
            Forme::Aac { frequence, voies, fiche } => (c"audio/mp4a-latm", frequence, voies, Some(fiche)),
        };
        unsafe {
            let c = AMediaCodec_createDecoderByType(sorte.as_ptr());
            if c.is_null() {
                return Err("Android n'a pas de décodeur pour ce flux".into());
            }
            // Rendu par `Drop`, même si la suite échoue
            let d = Decodeur { forme, c, temps: 0, frequence, voies: voies as usize, virgule: false, derniere: [0.0; 2], place: 0.0 };
            let f = AMediaFormat_new();
            AMediaFormat_setString(f, c"mime".as_ptr(), sorte.as_ptr());
            AMediaFormat_setInt32(f, c"sample-rate".as_ptr(), frequence as i32);
            AMediaFormat_setInt32(f, c"channel-count".as_ptr(), voies as i32);
            if let Some(x) = &fiche {
                AMediaFormat_setBuffer(f, c"csd-0".as_ptr(), x.as_ptr() as *const c_void, x.len());
            }
            let r = AMediaCodec_configure(c, f, std::ptr::null_mut(), std::ptr::null_mut(), 0);
            AMediaFormat_delete(f);
            if r != 0 || AMediaCodec_start(c) != 0 {
                return Err(format!("Le décodeur d'Android refuse ce flux ({r})"));
            }
            Ok(d)
        }
    }

    /// Donne une trame à décoder, et reprend ce qui est prêt.
    fn donner(&mut self, trame: &[u8], sortie: &mut VecDeque<[f32; 2]>) -> Result<(), String> {
        for _ in 0..200 {
            self.reprendre(sortie)?;
            unsafe {
                let i = AMediaCodec_dequeueInputBuffer(self.c, 5000);
                if i == PLUS_TARD {
                    continue;
                }
                let mut taille = 0;
                let t = if i < 0 { std::ptr::null_mut() } else { AMediaCodec_getInputBuffer(self.c, i as usize, &mut taille) };
                if t.is_null() || taille < trame.len() {
                    return Err(format!("Le décodeur s'est arrêté ({i})"));
                }
                std::ptr::copy_nonoverlapping(trame.as_ptr(), t, trame.len());
                AMediaCodec_queueInputBuffer(self.c, i as usize, 0, trame.len(), self.temps, 0);
            }
            self.temps += 20_000;
            return self.reprendre(sortie);
        }
        Err("Le décodeur ne répond plus".into())
    }

    fn reprendre(&mut self, sortie: &mut VecDeque<[f32; 2]>) -> Result<(), String> {
        loop {
            let mut info = Info::default();
            let i = unsafe { AMediaCodec_dequeueOutputBuffer(self.c, &mut info, 0) };
            match i {
                PLUS_TARD => return Ok(()),
                TAMPONS => {}
                FORMAT => unsafe {
                    let f = AMediaCodec_getOutputFormat(self.c);
                    let lire = |cle: &CStr, defaut: i32| {
                        let mut v = defaut;
                        if AMediaFormat_getInt32(f, cle.as_ptr(), &mut v) { v } else { defaut }
                    };
                    self.frequence = lire(c"sample-rate", self.frequence as i32).clamp(4000, 192_000) as u32;
                    self.voies = lire(c"channel-count", self.voies as i32).clamp(1, 8) as usize;
                    self.virgule = lire(c"pcm-encoding", 2) == 4;
                    AMediaFormat_delete(f);
                },
                i if i >= 0 => unsafe {
                    let mut taille = 0;
                    let t = AMediaCodec_getOutputBuffer(self.c, i as usize, &mut taille);
                    if !t.is_null() {
                        // La taille juste est dans `info` : avant Android 16, l'autre peut être fausse
                        self.convertir(std::slice::from_raw_parts(t.add(info.debut.max(0) as usize), info.taille.max(0) as usize), sortie);
                    }
                    AMediaCodec_releaseOutputBuffer(self.c, i as usize, false);
                },
                e => return Err(format!("Le décodeur s'est arrêté ({e})")),
            }
        }
    }

    /// Vers des trames de deux nombres, à la fréquence du mixeur.
    fn convertir(&mut self, d: &[u8], sortie: &mut VecDeque<[f32; 2]>) {
        let large = if self.virgule { 4 } else { 2 };
        let nombre = |o: &[u8]| if self.virgule { f32::from_le_bytes([o[0], o[1], o[2], o[3]]) } else { i16::from_le_bytes([o[0], o[1]]) as f32 / 32768.0 };
        let pas = self.frequence as f64 / FREQUENCE as f64;
        let (mut derniere, mut place) = (self.derniere, self.place);
        for t in d.chunks_exact(large * self.voies) {
            let gauche = nombre(t);
            let x = [gauche, if self.voies > 1 { nombre(&t[large..]) } else { gauche }];
            while place < 1.0 {
                let k = place as f32;
                sortie.push_back([derniere[0] + (x[0] - derniere[0]) * k, derniere[1] + (x[1] - derniere[1]) * k]);
                place += pas;
            }
            (place, derniere) = (place - 1.0, x);
        }
        (self.derniere, self.place) = (derniere, place);
    }
}

impl Drop for Decodeur {
    fn drop(&mut self) {
        unsafe {
            AMediaCodec_stop(self.c);
            AMediaCodec_delete(self.c);
        }
    }
}

// ---- La fenêtre ----

struct Radio {
    noyau: Noyau,
    stations: Vec<(String, String)>,
    choisie: usize,
    /// Ce qu'on écrit pour en ajouter une.
    nom: String,
    adresse: String,
    ajout: bool,
    retirer: bool,
    refus: String,
    partage: Arc<Partage>,
    fil: Option<JoinHandle<()>>,
}

fn maintenant() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

impl Radio {
    fn joue(&self) -> bool {
        self.partage.lire().voulue.is_some()
    }

    /// Demande la station choisie, ou l'arrêt.
    fn demander(&self, jouer: bool) {
        let voulue = self.stations.get(self.choisie).filter(|_| jouer).cloned();
        let marche = voulue.is_some();
        let mut c = self.partage.lire();
        c.tour += 1;
        c.phase = if marche { Phase::Connexion } else { Phase::Arret };
        (c.voulue, c.titre) = (voulue, String::new());
        drop(c);
        self.partage.signal.notify_all();
        self.noyau.arriere_plan(marche);
        self.partage.montrer(self.noyau);
    }

    fn choisir(&mut self, i: usize) {
        self.choisie = i;
        self.demander(true);
        self.retenir();
    }

    /// La liste et le choix reviennent à la prochaine ouverture.
    fn retenir(&self) {
        self.noyau.retenir(|r| self.ecrire_liste(r));
    }

    fn ecrire_liste(&self, etat: &mut Etat) {
        etat.ecrire("choisie", self.choisie);
        etat.ecrire("connues", STATIONS.len());
        etat.ecrire("stations", self.stations.len());
        for (i, (nom, adresse)) in self.stations.iter().enumerate() {
            etat.ecrire(&format!("nom{i}"), nom);
            etat.ecrire(&format!("adresse{i}"), adresse);
        }
    }

    /// Ce qui joue, et de quoi l'arrêter ; dans la fenêtre comme dans le volet.
    fn tete(&mut self, ui: Interface) {
        let Some((nom, _)) = self.stations.get(self.choisie) else {
            ui.paragraphe("Aucune station.");
            return;
        };
        ui.grand_texte(nom, Alignement::Gauche);
        let dit = self.partage.lire().dire();
        ui.paragraphe(&dit);
        let joue = self.joue();
        if if joue { ui.bouton_icone("pause", "Arrêter") } else { ui.bouton_icone("lecture", "Écouter") } {
            self.demander(!joue);
        }
    }

    fn page(&mut self, ui: Interface) {
        self.tete(ui);
        ui.section("STATIONS");
        let mut choix = None;
        for (i, (nom, _)) in self.stations.iter().enumerate() {
            if ui.ligne(nom, i == self.choisie) {
                choix = Some(i);
            }
        }
        if let Some(i) = choix {
            self.choisir(i);
        }
        if ui.rubrique("Changer la liste", &mut self.ajout) {
            let mut valide = ui.champ("Nom de la station", &mut self.nom) == Champ::Valide;
            valide |= ui.champ("Adresse du flux", &mut self.adresse) == Champ::Valide;
            if ui.bouton("Ajouter") || valide {
                self.ajouter();
            }
            if !self.refus.is_empty() {
                ui.paragraphe(&self.refus);
            }
            if let Some((nom, _)) = self.stations.get(self.choisie) {
                if ui.bouton("Retirer la station choisie") {
                    self.retirer = true;
                }
                if ui.confirmer(&format!("Retirer « {nom} » de la liste ?"), "Retirer", &mut self.retirer) {
                    self.demander(false);
                    self.stations.remove(self.choisie);
                    self.choisie = self.choisie.min(self.stations.len().saturating_sub(1));
                    self.retenir();
                }
            }
        }
    }

    /// Une station du même nom change d'adresse : une ligne se reconnaît à son nom.
    fn ajouter(&mut self) {
        let mut adresse = self.adresse.trim().to_string();
        if !adresse.is_empty() && !adresse.contains("://") {
            adresse = format!("https://{adresse}");
        }
        let serveur = adresse.split("://").nth(1).and_then(|a| a.split('/').next()).unwrap_or_default().to_string();
        if !adresse.to_lowercase().starts_with("http") || !serveur.contains('.') || adresse.contains(' ') {
            self.refus = "Il faut l'adresse d'un flux, par exemple https://exemple.org/radio.mp3".into();
            return;
        }
        let nom = Some(self.nom.trim()).filter(|n| !n.is_empty()).unwrap_or(&serveur).to_string();
        let i = self.stations.iter().position(|s| s.0 == nom).unwrap_or(self.stations.len());
        if i < self.stations.len() {
            self.stations[i].1 = adresse;
        } else {
            self.stations.push((nom, adresse));
        }
        (self.nom, self.adresse, self.refus) = Default::default();
        self.choisir(i);
    }
}

impl Module for Radio {
    const NOM: &'static str = "radio";
    const TITRE: &'static str = "Radio";
    const VERSION: &'static str = "2";
    const UNIQUE: bool = true;

    fn creer(noyau: Noyau, etat: &Etat) -> Option<Radio> {
        let nombre: usize = etat.lire("stations", usize::MAX);
        let (mut stations, connues): (Vec<(String, String)>, usize) = if nombre == usize::MAX {
            (Vec::new(), 0)
        } else {
            let lue = |i: usize| (etat.lire(&format!("nom{i}"), String::new()), etat.lire(&format!("adresse{i}"), String::new()));
            ((0..nombre.min(500)).map(lue).filter(|s| !s.0.is_empty() && !s.1.is_empty()).collect(), etat.lire("connues", PREMIERES))
        };
        for (n, a) in STATIONS.iter().skip(connues) {
            if !stations.iter().any(|s| s.0 == *n) {
                stations.push((n.to_string(), a.to_string()));
            }
        }
        let partage = Arc::new(Partage { commun: Mutex::new(Commun { voulue: None, tour: 0, quitter: false, phase: Phase::Arret, titre: String::new() }), signal: Condvar::new() });
        let p = partage.clone();
        let fil = std::thread::spawn(move || garder(noyau, || (), || tourner(noyau, &p)));
        let choisie = etat.lire("choisie", 0usize).min(stations.len().saturating_sub(1));
        let r = Radio { noyau, stations, choisie, nom: etat.lire("nom", String::new()), adresse: etat.lire("adresse", String::new()), ajout: false, retirer: false, refus: String::new(), partage, fil: Some(fil) };
        noyau.minimum(260.0, 240.0);
        noyau.decouper("page interface");
        r.demander(maintenant().abs_diff(etat.lire("joue", 0)) <= REPRISE);
        Some(r)
    }

    fn sauver(&self, etat: &mut Etat) {
        self.ecrire_liste(etat);
        etat.ecrire("nom", &self.nom);
        etat.ecrire("adresse", &self.adresse);
        if self.joue() {
            etat.ecrire("joue", maintenant());
        }
    }

    fn dessiner(&mut self, s: &Surface) {
        let ui = s.interface();
        if s.nom() != APPLET {
            return self.page(ui);
        }
        self.tete(ui);
        let noms: Vec<&str> = self.stations.iter().map(|s| s.0.as_str()).collect();
        let mut i = self.choisie;
        if ui.menu("Station", &noms, &mut i) {
            self.choisir(i);
        }
    }
}

/// Le fil s'arrête avant que la mémoire ne soit rendue.
impl Drop for Radio {
    fn drop(&mut self) {
        self.partage.lire().quitter = true;
        self.partage.signal.notify_all();
        if let Some(f) = self.fil.take() {
            let _ = f.join();
        }
    }
}

module!(Radio);
