//! La pièce du système `reflow.son` : le mixeur (docs/contrat.md, point 8).
//!
//! Un module n'a pas la sortie : il ouvre des entrées. Il y joue des sons préparés, ou y verse
//! un son continu, qui attend dans une réserve. Un fil à part prend dix millisecondes de chaque
//! entrée à la fois, les additionne, et donne la somme à Android. Il n'appelle jamais un module :
//! un module en retard ne fait taire que sa propre entrée.
//!
//! Trois volumes se multiplient : celui que le module donne à l'entrée, puis ceux de
//! l'utilisateur, pour l'entrée, pour le module et pour l'ensemble (`mixage`). Un volume change
//! en dix millisecondes, sans claquer. Au bout, un limiteur baisse l'ensemble plutôt que de le
//! laisser saturer. Après quelques secondes de silence, la sortie se ferme.

#![allow(non_snake_case)]

use crate::contrat::{TableNoyau, TableSon, Texte, CONTRAT};
use crate::gles::{api, dlsym, open};
use crate::noyau::poste;
use crate::reveils;
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::ffi::{c_char, c_void};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, RwLock};
use std::time::{Duration, Instant};

/// Trames par seconde, à la sortie et dans les réserves. Une trame : un échantillon à gauche, un
/// à droite.
pub const FREQUENCE: u32 = 48000;
/// Ce qui se mixe d'un coup : dix millisecondes.
const BLOC: usize = 480;
/// Une seconde d'avance au plus pour un son continu.
const RESERVE: usize = FREQUENCE as usize;
/// La durée d'un son préparé, en secondes, et sa fréquence.
const DUREE: usize = 60;
const FREQUENCES: std::ops::RangeInclusive<u32> = 1000..=192_000;
/// Ce qu'un exemplaire peut ouvrir d'entrées, et jouer à la fois sur chacune.
const ENTREES: usize = 16;
const LECTURES: usize = 32;
/// Après ce silence, la sortie se ferme ; refusée, elle est redemandée après ce délai.
const REPOS: Duration = Duration::from_secs(3);
const ESSAI: Duration = Duration::from_secs(2);
/// Rien ne sort au-dessus.
const PLAFOND: f32 = 0.98;
/// Ce que gardent d'un échantillon au suivant le limiteur, d'un bloc au suivant un niveau montré.
const RELACHE: f32 = 0.9998;
const CHUTE: f32 = 0.93;

type Trame = [f32; 2];
type Bloc = [Trame; BLOC];
const SILENCE: Bloc = [[0.0; 2]; BLOC];

/// Les fichiers `sons/*.wav` d'un module, partagés par ses exemplaires.
pub type Fichiers = Arc<RwLock<Vec<(String, Arc<Vec<u8>>)>>>;

/// Les entrées, les sons et les lectures se partagent ces numéros ; 0 n'est à personne.
static NUMERO: AtomicU32 = AtomicU32::new(1);

// ---- Les réglages de l'utilisateur ----

/// Le réglage d'une voie de la table de mixage.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Voie {
    /// De 0 à 1.
    pub volume: f32,
    pub muet: bool,
}

const PLEINE: Voie = Voie { volume: 1.0, muet: false };

impl Default for Voie {
    fn default() -> Voie {
        PLEINE
    }
}

impl Voie {
    /// L'oreille entend des rapports : le carré suit mieux le doigt.
    fn gain(&self) -> f32 {
        if self.muet {
            0.0
        } else {
            self.volume * self.volume
        }
    }
}

/// La table de mixage : l'ensemble, puis chaque module (« jeu ») et chaque entrée
/// (« jeu/Effets ») qui ne sont pas à leur valeur de départ.
#[derive(Clone, PartialEq, Debug)]
pub struct ReglagesSon {
    pub general: Voie,
    pub voies: BTreeMap<String, Voie>,
}

impl Default for ReglagesSon {
    fn default() -> ReglagesSon {
        ReglagesSon { general: PLEINE, voies: BTreeMap::new() }
    }
}

impl ReglagesSon {
    fn voie(&self, cle: &str) -> Voie {
        self.voies.get(cle).copied().unwrap_or(PLEINE)
    }

    /// « jeu 80; jeu/Effets 50 muet »
    pub fn ecrire_voies(&self) -> String {
        let v: Vec<String> = self.voies.iter().map(|(c, v)| format!("{c} {}", ReglagesSon::ecrire_voie(v))).collect();
        v.join("; ")
    }

    /// « 50 muet »
    pub fn ecrire_voie(v: &Voie) -> String {
        format!("{:.0}{}", v.volume * 100.0, if v.muet { " muet" } else { "" })
    }

    pub fn lire_voies(texte: &str) -> BTreeMap<String, Voie> {
        let une = |t: &str| {
            let t = t.trim();
            let (t, muet) = t.strip_suffix(" muet").map_or((t, false), |t| (t, true));
            let (cle, volume) = t.trim_end().rsplit_once(' ')?;
            let volume: f32 = volume.parse().ok().filter(|v: &f32| v.is_finite())?;
            Some((cle.trim().to_string(), Voie { volume: (volume / 100.0).clamp(0.0, 1.0), muet }))
        };
        texte.split(';').filter_map(une).collect()
    }
}

// ---- Les sons préparés ----

/// Un son préparé, toujours à deux côtés.
#[derive(Debug)]
struct Echantillons {
    trames: Vec<Trame>,
    frequence: u32,
}

/// Une valeur qui n'est pas un nombre, ou absurde, ne doit pas atteindre la somme.
fn propre(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(-4.0, 4.0)
    } else {
        0.0
    }
}

impl Echantillons {
    fn de(trames: Vec<Trame>, frequence: u32) -> Result<Echantillons, String> {
        if !FREQUENCES.contains(&frequence) {
            return Err(format!("{frequence} trames par seconde, il en faut de {} à {}", FREQUENCES.start(), FREQUENCES.end()));
        }
        if trames.is_empty() || trames.len() > DUREE * frequence as usize {
            return Err(format!("{:.1} s : un son préparé dure {DUREE} s au plus, et n'est pas vide", trames.len() as f32 / frequence as f32));
        }
        Ok(Echantillons { trames, frequence })
    }

    /// Un fichier `.wav` : des entiers de 8 à 32 bits, ou des nombres à virgule. Au-delà de deux
    /// voies, les autres sont laissées.
    fn wav(o: &[u8]) -> Result<Echantillons, String> {
        let deux = |i: usize| o.get(i..i + 2).map(|b| u16::from_le_bytes([b[0], b[1]]));
        let quatre = |i: usize| o.get(i..i + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
        if o.get(..4) != Some(&b"RIFF"[..]) || o.get(8..12) != Some(&b"WAVE"[..]) {
            return Err("ce n'est pas un fichier WAV".into());
        }
        let (mut i, mut forme) = (12, None);
        while let (Some(nom), Some(taille)) = (o.get(i..i + 4), quatre(i + 4)) {
            let (debut, taille) = (i + 8, taille as usize);
            if nom == b"fmt " {
                let lire = || {
                    let sorte = deux(debut)?;
                    // La forme étendue dit la vraie plus loin
                    let sorte = if sorte == 0xFFFE { deux(debut + 24)? } else { sorte };
                    Some((sorte, deux(debut + 2)? as usize, quatre(debut + 4)?, deux(debut + 14)? as usize))
                };
                forme = Some(lire().ok_or("fichier WAV coupé")?);
            } else if nom == b"data" {
                let (sorte, voies, frequence, bits) = forme.ok_or("fichier WAV sans description")?;
                let valeur: fn(&[u8]) -> f32 = match (sorte, bits) {
                    (1, 8) => |b| (b[0] as f32 - 128.0) / 128.0,
                    (1, 16) => |b| i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0,
                    (1, 24) => |b| (i32::from_le_bytes([0, b[0], b[1], b[2]]) >> 8) as f32 / 8_388_608.0,
                    (1, 32) => |b| i32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f32 / 2_147_483_648.0,
                    (3, 32) => |b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]),
                    _ => return Err(format!("format WAV {sorte} en {bits} bits : il faut du PCM de 8 à 32 bits, ou du 32 bits à virgule")),
                };
                if voies == 0 {
                    return Err("fichier WAV sans voie".into());
                }
                let n = bits / 8;
                let donnees = &o[debut..debut.saturating_add(taille).min(o.len())];
                let trame = |t: &[u8]| {
                    let g = propre(valeur(&t[..n]));
                    [g, if voies > 1 { propre(valeur(&t[n..2 * n])) } else { g }]
                };
                return Echantillons::de(donnees.chunks_exact(n * voies).map(trame).collect(), frequence);
            }
            // Un morceau de taille impaire est suivi d'un octet vide
            i = debut.saturating_add(taille).saturating_add(taille % 2);
        }
        Err("fichier WAV sans son".into())
    }
}

// ---- Le mixeur ----

/// Un son préparé en train de se jouer.
struct Lecture {
    numero: u32,
    son: Arc<Echantillons>,
    /// Où il en est, et de combien il avance à chaque trame de la sortie.
    place: f64,
    pas: f64,
    volume: f32,
    boucle: bool,
    /// À éteindre pendant le prochain bloc.
    fin: bool,
}

impl Lecture {
    /// S'ajoute à `vers` ; faux une fois finie.
    fn mixer(&mut self, vers: &mut Bloc) -> bool {
        let t = &self.son.trames;
        let n = t.len() as f64;
        for (i, v) in vers.iter_mut().enumerate() {
            if self.place >= n {
                if !self.boucle {
                    return false;
                }
                self.place %= n;
            }
            let k = (self.place as usize).min(t.len() - 1);
            let part = (self.place - k as f64) as f32;
            let (a, b) = (t[k], t.get(k + 1).copied().unwrap_or(if self.boucle { t[0] } else { [0.0; 2] }));
            let g = self.volume * if self.fin { 1.0 - i as f32 / BLOC as f32 } else { 1.0 };
            for c in 0..2 {
                v[c] += (a[c] + (b[c] - a[c]) * part) * g;
            }
            self.place += self.pas;
        }
        !self.fin && (self.boucle || self.place < n)
    }
}

struct Entree {
    numero: u32,
    nom: String,
    /// « jeu/Effets » : son nom dans les réglages.
    cle: String,
    /// Ce que le module lui donne : de 0 à 1, et de -1 (à gauche) à 1 (à droite).
    volume: f32,
    equilibre: f32,
    lectures: Vec<Lecture>,
    /// Le son continu versé d'avance.
    reserve: VecDeque<Trame>,
    /// Le volume de chaque côté à la fin du dernier bloc ; rien avant le premier.
    gain: Option<Trame>,
    niveau: f32,
}

impl Entree {
    fn joue(&self) -> bool {
        !self.lectures.is_empty() || !self.reserve.is_empty()
    }
}

/// Un exemplaire qui a ouvert des entrées.
struct Source {
    poste: u32,
    module: String,
    titre: String,
    entrees: Vec<Entree>,
    /// Il s'est arrêté : le prochain bloc l'éteint, puis elle s'en va.
    ferme: bool,
    niveau: f32,
}

struct Mixeur {
    sources: Vec<Source>,
    reglages: ReglagesSon,
    /// Le volume de l'ensemble à la fin du dernier bloc.
    gain: f32,
    /// La plus haute crête récente, que le limiteur ramène sous le plafond.
    enveloppe: f32,
    niveau: f32,
    /// Le fil de la sortie existe.
    lance: bool,
    /// La sortie, ouverte : ce que la tablette prend d'un coup, et les coupures jusqu'ici.
    ouverte: Option<(i32, i32)>,
    erreur: Option<String>,
}

fn crete(b: &Bloc) -> f32 {
    b.iter().flatten().fold(0.0, |m, v| m.max(v.abs()))
}

fn ajouter(a: &mut Bloc, b: &Bloc) {
    for (a, b) in a.iter_mut().flatten().zip(b.iter().flatten()) {
        *a += b;
    }
}

/// Passe du volume `de` au volume `a` le long du bloc.
fn glisser(b: &mut Bloc, de: Trame, a: Trame) {
    for (i, t) in b.iter_mut().enumerate() {
        let k = (i + 1) as f32 / BLOC as f32;
        for c in 0..2 {
            t[c] *= de[c] + (a[c] - de[c]) * k;
        }
    }
}

impl Mixeur {
    const fn neuf() -> Mixeur {
        let reglages = ReglagesSon { general: PLEINE, voies: BTreeMap::new() };
        Mixeur { sources: Vec::new(), reglages, gain: 1.0, enveloppe: 0.0, niveau: 0.0, lance: false, ouverte: None, erreur: None }
    }

    /// Il y a quelque chose à faire entendre, ou à éteindre.
    fn actif(&self) -> bool {
        self.sources.iter().any(|s| s.ferme || s.entrees.iter().any(Entree::joue))
    }

    fn entree(&mut self, poste: u32, numero: u32) -> Option<&mut Entree> {
        self.sources.iter_mut().find(|s| s.poste == poste)?.entrees.iter_mut().find(|e| e.numero == numero)
    }

    /// Les dix millisecondes suivantes.
    fn mixer(&mut self, sortie: &mut Bloc) {
        *sortie = SILENCE;
        for s in &mut self.sources {
            let module = if s.ferme { 0.0 } else { self.reglages.voie(&s.module).gain() };
            let mut somme = SILENCE;
            for e in &mut s.entrees {
                let mut b = SILENCE;
                e.lectures.retain_mut(|l| l.mixer(&mut b));
                let n = e.reserve.len().min(BLOC);
                for (v, t) in b.iter_mut().zip(e.reserve.drain(..n)) {
                    (v[0], v[1]) = (v[0] + t[0], v[1] + t[1]);
                }
                let g = module * self.reglages.voie(&e.cle).gain() * e.volume;
                let but = [g * (1.0 - e.equilibre).min(1.0), g * (1.0 + e.equilibre).min(1.0)];
                glisser(&mut b, e.gain.unwrap_or(but), but);
                e.gain = Some(but);
                e.niveau = crete(&b).max(e.niveau * CHUTE);
                ajouter(&mut somme, &b);
            }
            s.niveau = crete(&somme).max(s.niveau * CHUTE);
            ajouter(sortie, &somme);
        }
        self.sources.retain(|s| !s.ferme);
        let but = self.reglages.general.gain();
        glisser(sortie, [self.gain; 2], [but; 2]);
        self.gain = but;
        for t in sortie.iter_mut() {
            self.enveloppe = t[0].abs().max(t[1].abs()).max(self.enveloppe * RELACHE);
            if self.enveloppe > PLAFOND {
                let g = PLAFOND / self.enveloppe;
                *t = [t[0] * g, t[1] * g];
            }
        }
        self.niveau = crete(sortie).max(self.niveau * CHUTE);
    }

    /// De quoi entendre ce qui vient d'arriver : le fil de la sortie, créé au premier son.
    fn reveiller(&mut self) {
        if !self.lance {
            self.lance = std::thread::Builder::new().name("son".into()).spawn(tourner).is_ok();
        }
        REVEIL.notify_one();
    }
}

static MIXEUR: Mutex<Mixeur> = Mutex::new(Mixeur::neuf());
static REVEIL: Condvar = Condvar::new();

fn verrou<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

// ---- La sortie ----

type P = *mut c_void;

api!(Aaudio {
    AAudio_createStreamBuilder: fn(*mut P) -> i32;
    AAudioStreamBuilder_setSampleRate: fn(P, i32);
    AAudioStreamBuilder_setChannelCount: fn(P, i32);
    AAudioStreamBuilder_setFormat: fn(P, i32);
    AAudioStreamBuilder_setPerformanceMode: fn(P, i32);
    AAudioStreamBuilder_setBufferCapacityInFrames: fn(P, i32);
    AAudioStreamBuilder_openStream: fn(P, *mut P) -> i32;
    AAudioStreamBuilder_delete: fn(P) -> i32;
    AAudioStream_requestStart: fn(P) -> i32;
    AAudioStream_requestStop: fn(P) -> i32;
    AAudioStream_close: fn(P) -> i32;
    AAudioStream_write: fn(P, *const c_void, i32, i64) -> i32;
    AAudioStream_setBufferSizeInFrames: fn(P, i32) -> i32;
    AAudioStream_getFramesPerBurst: fn(P) -> i32;
    AAudioStream_getXRunCount: fn(P) -> i32;
});

/// La sortie d'Android (AAudio), chargée à l'exécution comme OpenGL.
struct Sortie {
    a: Aaudio,
    flux: P,
    rafale: i32,
}

impl Sortie {
    fn ouvrir() -> Result<Sortie, String> {
        let bon = |quoi: &str, r: i32| if r < 0 { Err(format!("{quoi} : {r}")) } else { Ok(r) };
        unsafe {
            let a = Aaudio::load(open(&["libaaudio.so"])?)?;
            let (mut b, mut flux) = (std::ptr::null_mut(), std::ptr::null_mut());
            bon("AAudio", (a.AAudio_createStreamBuilder)(&mut b))?;
            (a.AAudioStreamBuilder_setSampleRate)(b, FREQUENCE as i32);
            (a.AAudioStreamBuilder_setChannelCount)(b, 2);
            // Des nombres à virgule, et le chemin le plus court
            (a.AAudioStreamBuilder_setFormat)(b, 2);
            (a.AAudioStreamBuilder_setPerformanceMode)(b, 12);
            (a.AAudioStreamBuilder_setBufferCapacityInFrames)(b, 8 * BLOC as i32);
            let r = (a.AAudioStreamBuilder_openStream)(b, &mut flux);
            (a.AAudioStreamBuilder_delete)(b);
            bon("ouverture de la sortie", r)?;
            let rafale = (a.AAudioStream_getFramesPerBurst)(flux);
            // Quarante millisecondes d'avance : de quoi passer une compilation sans coupure
            (a.AAudioStream_setBufferSizeInFrames)(flux, (4 * BLOC as i32).max(2 * rafale));
            let s = Sortie { a, flux, rafale };
            bon("démarrage de la sortie", (s.a.AAudioStream_requestStart)(flux))?;
            Ok(s)
        }
    }

    /// Attend la place, puis rend la main.
    fn ecrire(&self, b: &Bloc) -> Result<(), String> {
        let mut fait = 0;
        while fait < BLOC {
            let n = unsafe { (self.a.AAudioStream_write)(self.flux, b[fait..].as_ptr() as *const c_void, (BLOC - fait) as i32, 1_000_000_000) };
            if n <= 0 {
                return Err(format!("sortie perdue : {n}"));
            }
            fait += n as usize;
        }
        Ok(())
    }

    fn coupures(&self) -> i32 {
        unsafe { (self.a.AAudioStream_getXRunCount)(self.flux) }
    }
}

impl Drop for Sortie {
    fn drop(&mut self) {
        unsafe {
            (self.a.AAudioStream_requestStop)(self.flux);
            (self.a.AAudioStream_close)(self.flux);
        }
    }
}

extern "C" {
    fn setpriority(sorte: i32, qui: u32, priorite: i32) -> i32;
}

/// Le fil de la sortie.
fn tourner() {
    // La priorité du son, chez Android ; refusée, il fait avec
    unsafe { setpriority(0, 0, -16) };
    let (mut sortie, mut essai): (Option<Sortie>, Option<Instant>) = (None, None);
    let (mut bloc, mut silence) = (SILENCE, Instant::now());
    loop {
        let mut m = verrou(&MIXEUR);
        if m.actif() {
            silence = Instant::now();
        } else if silence.elapsed() > REPOS {
            m.ouverte = None;
            drop(m);
            (sortie, essai) = (None, None);
            m = verrou(&MIXEUR);
            while !m.actif() {
                m = REVEIL.wait(m).unwrap_or_else(|p| p.into_inner());
            }
            silence = Instant::now();
        }
        m.mixer(&mut bloc);
        drop(m);
        // Un casque débranché ferme la sortie : la redemander, sans insister
        if sortie.is_none() && essai.is_none_or(|t| t.elapsed() > ESSAI) {
            essai = Some(Instant::now());
            let r = Sortie::ouvrir();
            if let Err(e) = &r {
                crate::android::log(&format!("son : {e}"));
            }
            verrou(&MIXEUR).erreur = r.as_ref().err().cloned();
            sortie = r.ok();
        }
        match sortie.as_ref().map(|s| s.ecrire(&bloc).map(|_| (s.rafale, s.coupures()))) {
            Some(Ok(o)) => verrou(&MIXEUR).ouverte = Some(o),
            Some(Err(e)) => {
                crate::android::log(&format!("son : {e}"));
                sortie = None;
                verrou(&MIXEUR).ouverte = None;
            }
            // Sans sortie, le temps passe quand même : les modules ne restent pas bloqués
            None => std::thread::sleep(Duration::from_millis(10)),
        }
    }
}

// ---- Ce qu'un exemplaire en voit ----

#[derive(Default)]
struct Pages {
    /// L'exemplaire est arrêté : plus rien n'est accepté.
    ferme: bool,
    sons: HashMap<u32, Arc<Echantillons>>,
    /// Ceux qui viennent d'un fichier : son nom, leur numéro, et ce qui y a été lu.
    lus: Vec<(String, u32, Arc<Vec<u8>>)>,
    /// Ce qui a été refusé, par sujet : à montrer tant que ce n'est pas corrigé.
    refus: BTreeMap<String, String>,
}

/// Les sons et les entrées d'un exemplaire.
pub struct Poste {
    numero: u32,
    module: String,
    titre: String,
    fichiers: Fichiers,
    /// Où se comptent ses réveils : un refus se montre dans sa fenêtre.
    place: usize,
    pages: Mutex<Pages>,
}

impl Poste {
    pub fn new(module: &str, titre: &str, fichiers: Fichiers, place: usize) -> Poste {
        Poste { numero: NUMERO.fetch_add(1, Relaxed), module: module.into(), titre: titre.into(), fichiers, place, pages: Mutex::default() }
    }

    /// Note le refus sous son sujet, ou efface le précédent.
    fn noter<T: Default>(&self, p: &mut Pages, sujet: &str, r: Result<T, String>) -> T {
        let change = match &r {
            Ok(_) => p.refus.remove(sujet).is_some(),
            Err(e) => p.refus.insert(sujet.into(), e.clone()).as_ref() != Some(e),
        };
        if change {
            reveils::marquer(self.place);
            crate::android::reveiller();
        }
        r.unwrap_or_default()
    }

    pub fn refus(&self) -> Vec<String> {
        verrou(&self.pages).refus.iter().map(|(sujet, r)| format!("{sujet} : {r}")).collect()
    }

    /// Arrête tout ce qu'il joue, et n'accepte plus rien.
    pub fn fermer(&self) {
        let mut p = verrou(&self.pages);
        p.ferme = true;
        p.sons.clear();
        p.lus.clear();
        let mut m = verrou(&MIXEUR);
        let Some(i) = m.sources.iter().position(|s| s.poste == self.numero) else { return };
        if m.sources[i].entrees.iter().any(Entree::joue) {
            m.sources[i].ferme = true;
            m.reveiller();
        } else {
            m.sources.remove(i);
        }
    }

    /// L'entrée de ce nom, ouverte au premier appel.
    pub fn entree(&self, nom: &str) -> u32 {
        // Ce nom va dans le fichier des réglages
        let nom: String = nom.chars().map(|c| if c.is_control() || ";#/=".contains(c) { ' ' } else { c }).take(40).collect();
        let nom = nom.trim();
        let mut p = verrou(&self.pages);
        if p.ferme {
            return 0;
        }
        let mut m = verrou(&MIXEUR);
        let i = m.sources.iter().position(|s| s.poste == self.numero).unwrap_or_else(|| {
            m.sources.push(Source { poste: self.numero, module: self.module.clone(), titre: self.titre.clone(), entrees: Vec::new(), ferme: false, niveau: 0.0 });
            m.sources.len() - 1
        });
        let entrees = &mut m.sources[i].entrees;
        let r = if nom.is_empty() {
            Err("il lui faut un nom".into())
        } else if let Some(e) = entrees.iter().find(|e| e.nom == nom) {
            Ok(e.numero)
        } else if entrees.len() >= ENTREES {
            Err(format!("« {nom} » : {ENTREES} entrées au plus"))
        } else {
            let numero = NUMERO.fetch_add(1, Relaxed);
            entrees.push(Entree { numero, nom: nom.into(), cle: format!("{}/{nom}", self.module), volume: 1.0, equilibre: 0.0, lectures: Vec::new(), reserve: VecDeque::new(), gain: None, niveau: 0.0 });
            Ok(numero)
        };
        drop(m);
        self.noter(&mut p, "Entrée", r)
    }

    fn regler(&self, entree: u32, volume: f32, equilibre: f32) {
        if let Some(e) = verrou(&MIXEUR).entree(self.numero, entree) {
            (e.volume, e.equilibre) = (propre(volume).clamp(0.0, 1.0), propre(equilibre).clamp(-1.0, 1.0));
        }
    }

    /// Le numéro à remplir : celui donné s'il est à l'exemplaire, un nouveau si c'est 0.
    fn preparer(&self, numero: u32, trames: Vec<Trame>, frequence: u32) -> u32 {
        let mut p = verrou(&self.pages);
        if p.ferme {
            return 0;
        }
        let r = if numero != 0 && !p.sons.contains_key(&numero) { Err(format!("le numéro {numero} n'est pas à lui")) } else { Echantillons::de(trames, frequence) };
        let r = r.map(|s| {
            let n = if numero == 0 { NUMERO.fetch_add(1, Relaxed) } else { numero };
            p.sons.insert(n, Arc::new(s));
            n
        });
        self.noter(&mut p, "Son", r)
    }

    /// Le son de `sons/<nom>.wav`, sous le même numéro tant que l'exemplaire vit.
    pub fn fichier(&self, nom: &str) -> u32 {
        let mut p = verrou(&self.pages);
        if let Some(l) = p.lus.iter().find(|l| l.0 == nom) {
            return l.1;
        }
        if p.ferme {
            return 0;
        }
        let octets = self.fichiers.read().unwrap_or_else(|p| p.into_inner()).iter().find(|f| f.0 == nom).map(|f| f.1.clone());
        let r = octets.ok_or(format!("il manque sons/{nom}.wav")).and_then(|o| {
            let s = Echantillons::wav(&o)?;
            let n = NUMERO.fetch_add(1, Relaxed);
            p.sons.insert(n, Arc::new(s));
            p.lus.push((nom.into(), n, o));
            Ok(n)
        });
        self.noter(&mut p, &format!("Son « {nom} »"), r)
    }

    /// L'atelier a relu les fichiers : ceux qui ont changé se remplacent, sous le même numéro ;
    /// illisible, l'ancien reste.
    pub fn actualiser(&self) {
        let mut p = verrou(&self.pages);
        let fichiers = self.fichiers.read().unwrap_or_else(|p| p.into_inner()).clone();
        for i in 0..p.lus.len() {
            let (nom, numero, avant) = p.lus[i].clone();
            let Some((_, o)) = fichiers.iter().find(|f| f.0 == nom && *f.1 != *avant) else { continue };
            p.lus[i].2 = o.clone();
            let r = Echantillons::wav(o).map(|s| drop(p.sons.insert(numero, Arc::new(s))));
            self.noter(&mut p, &format!("Son « {nom} »"), r);
        }
    }

    fn liberer(&self, son: u32) {
        let mut p = verrou(&self.pages);
        p.sons.remove(&son);
        p.lus.retain(|l| l.1 != son);
    }

    fn jouer(&self, entree: u32, son: u32, volume: f32, vitesse: f32, boucle: bool) -> u32 {
        // 0 : l'entrée ou le son a été refusé, et déjà expliqué
        if entree == 0 || son == 0 {
            return 0;
        }
        let mut p = verrou(&self.pages);
        if p.ferme {
            return 0;
        }
        let r = p.sons.get(&son).cloned().ok_or(format!("le son {son} n'est pas à lui")).and_then(|s| {
            if !(0.01..=100.0).contains(&vitesse) {
                return Err(format!("vitesse {vitesse} : de 0,01 à 100"));
            }
            let mut m = verrou(&MIXEUR);
            let e = m.entree(self.numero, entree).ok_or(format!("l'entrée {entree} n'est pas à lui"))?;
            // Trop à la fois : la plus ancienne s'éteint
            if e.lectures.iter().filter(|l| !l.fin).count() >= LECTURES {
                if let Some(l) = e.lectures.iter_mut().find(|l| !l.fin) {
                    l.fin = true;
                }
            }
            let numero = NUMERO.fetch_add(1, Relaxed);
            let pas = vitesse as f64 * s.frequence as f64 / FREQUENCE as f64;
            e.lectures.push(Lecture { numero, son: s, place: 0.0, pas, volume: propre(volume).clamp(0.0, 1.0), boucle, fin: false });
            m.reveiller();
            Ok(numero)
        });
        self.noter(&mut p, "Jouer", r)
    }

    fn arreter(&self, lecture: u32) {
        let mut m = verrou(&MIXEUR);
        let Some(s) = m.sources.iter_mut().find(|s| s.poste == self.numero) else { return };
        if let Some(l) = s.entrees.iter_mut().flat_map(|e| &mut e.lectures).find(|l| l.numero == lecture) {
            l.fin = true;
        }
    }

    /// Verse la suite d'un son continu ; rend combien de trames ont tenu. Une fois l'exemplaire
    /// arrêté, tout est pris et perdu : son fil ne tourne pas en rond.
    fn verser(&self, entree: u32, trames: &[Trame]) -> usize {
        let mut m = verrou(&MIXEUR);
        let Some(e) = m.entree(self.numero, entree) else { return trames.len() };
        let n = trames.len().min(RESERVE - e.reserve.len().min(RESERVE));
        e.reserve.extend(trames[..n].iter().map(|t| [propre(t[0]), propre(t[1])]));
        if n > 0 {
            m.reveiller();
        }
        n
    }

    /// Ce qui attend encore dans la réserve ; pleine, si l'exemplaire est arrêté.
    fn reste(&self, entree: u32) -> usize {
        verrou(&MIXEUR).entree(self.numero, entree).map_or(RESERVE, |e| e.reserve.len())
    }
}

unsafe fn tranche<'a, T>(p: *const T, n: usize) -> &'a [T] {
    if p.is_null() || n == 0 {
        &[]
    } else {
        std::slice::from_raw_parts(p, n)
    }
}

extern "C" fn entree(n: *const TableNoyau, nom: Texte) -> u32 {
    unsafe { poste(n).entree(&nom.lire()) }
}

extern "C" fn regler(n: *const TableNoyau, entree: u32, volume: f32, equilibre: f32) {
    unsafe { poste(n) }.regler(entree, volume, equilibre)
}

extern "C" fn preparer(n: *const TableNoyau, numero: u32, echantillons: *const f32, trames: usize, voies: u32, frequence: u32) -> u32 {
    let p = unsafe { poste(n) };
    // Trop long : refusé sans le lire
    let combien = trames.min(DUREE * *FREQUENCES.end() as usize + 1);
    let v: Vec<Trame> = match voies {
        1 => unsafe { tranche(echantillons, combien) }.iter().map(|v| [propre(*v); 2]).collect(),
        2 => unsafe { tranche(echantillons as *const Trame, combien) }.iter().map(|t| [propre(t[0]), propre(t[1])]).collect(),
        // Ni l'un ni l'autre : vide, donc refusé
        _ => Vec::new(),
    };
    p.preparer(numero, v, frequence)
}

extern "C" fn fichier(n: *const TableNoyau, nom: Texte) -> u32 {
    unsafe { poste(n).fichier(&nom.lire()) }
}

extern "C" fn liberer(n: *const TableNoyau, son: u32) {
    unsafe { poste(n) }.liberer(son)
}

extern "C" fn jouer(n: *const TableNoyau, entree: u32, son: u32, volume: f32, vitesse: f32, boucle: bool) -> u32 {
    unsafe { poste(n) }.jouer(entree, son, volume, vitesse, boucle)
}

extern "C" fn arreter(n: *const TableNoyau, lecture: u32) {
    unsafe { poste(n) }.arreter(lecture)
}

extern "C" fn verser(n: *const TableNoyau, entree: u32, trames: *const f32, nombre: usize) -> usize {
    unsafe { poste(n).verser(entree, tranche(trames as *const Trame, nombre)) }
}

extern "C" fn reste(n: *const TableNoyau, entree: u32) -> usize {
    unsafe { poste(n) }.reste(entree)
}

pub static TABLE: TableSon = TableSon { contrat: CONTRAT, taille: std::mem::size_of::<TableSon>() as u32, entree, regler, preparer, fichier, liberer, jouer, arreter, verser, reste };

// ---- Ce que la table de mixage en voit ----

/// Une voie à montrer : l'ensemble, un module ou une entrée.
#[derive(Clone, Debug)]
pub struct VueVoie {
    /// « jeu », « jeu/Effets » ; vide pour l'ensemble.
    pub cle: String,
    pub nom: String,
    pub voie: Voie,
    pub niveau: f32,
    pub entrees: Vec<VueVoie>,
}

/// L'ensemble, puis chaque module qui a une entrée ; ses fenêtres partagent la même voie.
pub fn vues() -> (VueVoie, Vec<VueVoie>) {
    let m = verrou(&MIXEUR);
    let mut r: Vec<VueVoie> = Vec::new();
    for s in m.sources.iter().filter(|s| !s.ferme && !s.entrees.is_empty()) {
        let i = r.iter().position(|v| v.cle == s.module).unwrap_or_else(|| {
            r.push(VueVoie { cle: s.module.clone(), nom: crate::descriptif::titre(&s.module).unwrap_or_else(|| s.titre.clone()), voie: m.reglages.voie(&s.module), niveau: 0.0, entrees: Vec::new() });
            r.len() - 1
        });
        r[i].niveau = r[i].niveau.max(s.niveau);
        for e in &s.entrees {
            match r[i].entrees.iter_mut().find(|v| v.cle == e.cle) {
                Some(v) => v.niveau = v.niveau.max(e.niveau),
                None => r[i].entrees.push(VueVoie { cle: e.cle.clone(), nom: e.nom.clone(), voie: m.reglages.voie(&e.cle), niveau: e.niveau, entrees: Vec::new() }),
            }
        }
    }
    r.sort_by(|a, b| a.cle.cmp(&b.cle));
    (VueVoie { cle: String::new(), nom: "Général".into(), voie: m.reglages.general, niveau: m.niveau, entrees: Vec::new() }, r)
}

/// Règle une voie ; `cle` vide pour l'ensemble.
pub fn regler_voie(cle: &str, v: Voie) {
    // Au centième, comme dans le fichier des réglages
    let v = Voie { volume: (v.volume.clamp(0.0, 1.0) * 100.0).round() / 100.0, ..v };
    let mut m = verrou(&MIXEUR);
    let r = &mut m.reglages;
    if cle.is_empty() {
        r.general = v;
    } else if v == PLEINE {
        r.voies.remove(cle);
    } else {
        r.voies.insert(cle.into(), v);
    }
}

pub fn reglages() -> ReglagesSon {
    verrou(&MIXEUR).reglages.clone()
}

pub fn appliquer(r: ReglagesSon) {
    verrou(&MIXEUR).reglages = r;
}

/// Un son joue, ou va jouer.
pub fn actif() -> bool {
    verrou(&MIXEUR).actif()
}

pub fn muet() -> bool {
    verrou(&MIXEUR).reglages.general.muet
}

/// Les niveaux bougent encore.
pub fn bouge() -> bool {
    let m = verrou(&MIXEUR);
    m.actif() || m.niveau.max(m.sources.iter().map(|s| s.niveau).fold(0.0, f32::max)) > 0.002
}

pub fn erreur() -> Option<String> {
    verrou(&MIXEUR).erreur.clone()
}

/// Pour le pilote : règle une voie, « général » ou celles que nomme `etat`.
pub fn commander(cle: &str, v: &str) -> Result<(), String> {
    let (cle, r) = (if matches!(cle, "general" | "général") { "" } else { cle }, reglages());
    let avant = if cle.is_empty() { r.general } else { r.voie(cle) };
    let voie = match v {
        "muet" => Voie { muet: true, ..avant },
        "sonore" => Voie { muet: false, ..avant },
        _ => Voie { volume: v.parse::<u8>().ok().filter(|v| *v <= 100).ok_or(format!("« {v} » : de 0 à 100, muet ou sonore"))? as f32 / 100.0, ..avant },
    };
    regler_voie(cle, voie);
    Ok(())
}

/// Pour le pilote.
pub fn etat() -> String {
    let ouverte = verrou(&MIXEUR).ouverte;
    let mut r = match (ouverte, erreur()) {
        (Some((rafale, coupures)), _) => format!("sortie ouverte, {FREQUENCE} Hz, {rafale} trames par rafale, {coupures} coupures\n"),
        (None, Some(e)) => format!("sortie refusée : {e}\n"),
        (None, None) => "sortie fermée\n".into(),
    };
    let ligne = |v: &VueVoie, nom: &str| format!("{nom} : {:.0} %{}, niveau {:.3}\n", v.voie.volume * 100.0, if v.voie.muet { ", muet" } else { "" }, v.niveau);
    let (general, modules) = vues();
    r += &ligne(&general, "général");
    for m in &modules {
        r += &ligne(m, &m.cle);
        for e in &m.entrees {
            r += &ligne(e, &format!("  {}", e.cle));
        }
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    fn constante(v: f32, trames: usize) -> Arc<Echantillons> {
        Arc::new(Echantillons::de(vec![[v; 2]; trames], FREQUENCE).unwrap())
    }

    /// Un mixeur où chaque module joue sans fin une valeur constante.
    fn mixeur(modules: &[(&str, f32)]) -> Mixeur {
        let mut m = Mixeur::neuf();
        for (i, (nom, v)) in modules.iter().enumerate() {
            let l = Lecture { numero: 1, son: constante(*v, 100), place: 0.0, pas: 1.0, volume: 1.0, boucle: true, fin: false };
            let e = Entree { numero: 1, nom: "Son".into(), cle: format!("{nom}/Son"), volume: 1.0, equilibre: 0.0, lectures: vec![l], reserve: VecDeque::new(), gain: None, niveau: 0.0 };
            m.sources.push(Source { poste: i as u32, module: nom.to_string(), titre: nom.to_string(), entrees: vec![e], ferme: false, niveau: 0.0 });
        }
        m
    }

    fn proche(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-3
    }

    #[test]
    fn les_entrees_s_additionnent_chacune_a_son_volume() {
        let (mut m, mut b) = (mixeur(&[("a", 0.2), ("b", 0.3)]), SILENCE);
        m.mixer(&mut b);
        assert!(proche(b[0][0], 0.5) && proche(b[BLOC - 1][1], 0.5));
        // La moitié du curseur : le quart du son. Le changement glisse sur un bloc
        m.reglages.voies.insert("b".into(), Voie { volume: 0.5, muet: false });
        m.mixer(&mut b);
        assert!(b[0][0] > 0.49 && proche(b[BLOC - 1][0], 0.275));
        // Une entrée muette, puis l'équilibre : tout à droite
        m.reglages.voies.insert("b/Son".into(), Voie { volume: 1.0, muet: true });
        m.sources[0].entrees[0].equilibre = 1.0;
        m.mixer(&mut b);
        m.mixer(&mut b);
        assert!(proche(b[9][0], 0.0) && proche(b[9][1], 0.2));
        assert!(proche(m.sources[0].niveau, 0.2) || m.sources[0].niveau > 0.17);
    }

    #[test]
    fn le_limiteur_ne_laisse_rien_saturer() {
        let (mut m, mut b) = (mixeur(&[("a", 0.9), ("b", 0.9), ("c", -0.1)]), SILENCE);
        for _ in 0..4 {
            m.mixer(&mut b);
            assert!(b.iter().flatten().all(|v| v.abs() <= PLAFOND + 1e-4));
        }
        // Il relâche quand le reste se tait
        m.sources.truncate(1);
        (0..300).for_each(|_| m.mixer(&mut b));
        assert!(proche(b[0][0], 0.9));
    }

    #[test]
    fn un_son_finit_une_boucle_continue_et_l_arret_s_eteint() {
        let (mut m, mut b) = (mixeur(&[("a", 0.5)]), SILENCE);
        m.sources[0].entrees[0].lectures[0].boucle = false;
        m.mixer(&mut b);
        assert!(proche(b[98][0], 0.5) && b[101][0] == 0.0 && !m.actif());
        let mut m = mixeur(&[("a", 0.5)]);
        m.mixer(&mut b);
        assert!(proche(b[BLOC - 1][0], 0.5) && m.actif());
        m.sources[0].ferme = true;
        m.mixer(&mut b);
        assert!(b[0][0] > 0.49 && b[BLOC - 1][0].abs() < 1e-3 && m.sources.is_empty());
    }

    #[test]
    fn une_reserve_vide_ne_fait_taire_que_son_entree() {
        let (mut m, mut b) = (mixeur(&[("a", 0.5), ("b", 0.0)]), SILENCE);
        m.sources[1].entrees[0].reserve = vec![[0.25; 2]; 100].into();
        m.mixer(&mut b);
        assert!(proche(b[99][0], 0.75) && proche(b[100][0], 0.5));
    }

    #[test]
    fn les_wav_se_lisent() {
        let wav = |sorte: u16, voies: u16, bits: u16, donnees: &[u8]| {
            let mut o = b"RIFF\0\0\0\0WAVELIST\x03\0\0\0abc\0fmt \x10\0\0\0".to_vec();
            o.extend([sorte, voies].iter().flat_map(|v| v.to_le_bytes()));
            o.extend(22050u32.to_le_bytes().into_iter().chain([0; 6]).chain(bits.to_le_bytes()));
            o.extend(b"data".iter().copied().chain((donnees.len() as u32).to_le_bytes()).chain(donnees.iter().copied()));
            o
        };
        let s = Echantillons::wav(&wav(1, 1, 16, &[0, 0x40, 0, 0xC0])).unwrap();
        assert_eq!((s.trames.as_slice(), s.frequence), ([[0.5, 0.5], [-0.5, -0.5]].as_slice(), 22050));
        assert_eq!(Echantillons::wav(&wav(1, 2, 24, &[0, 0, 0x40, 0, 0, 0x80])).unwrap().trames, [[0.5, -1.0]]);
        assert_eq!(Echantillons::wav(&wav(3, 1, 32, &0.25f32.to_le_bytes())).unwrap().trames, [[0.25; 2]]);
        assert!(Echantillons::wav(&wav(85, 2, 0, &[1, 2])).unwrap_err().contains("format WAV 85"));
        assert!(Echantillons::wav(&wav(1, 1, 16, &[])).is_err() && Echantillons::wav(b"RIFF").is_err());
    }

    #[test]
    fn un_poste_refuse_et_explique() {
        let p = Poste::new("essai", "Essai", Fichiers::default(), 0);
        assert_eq!((p.entree(" "), p.fichier("ding")), (0, 0));
        assert!(p.refus().iter().any(|r| r.contains("il manque sons/ding.wav")));
        let e = p.entree("Effets");
        assert!(e != 0 && p.entree("Effets") == e);
        assert_eq!(p.preparer(0, vec![[0.0; 2]; 10], 5), 0);
        let s = p.preparer(0, vec![[0.0; 2]; 10], 44100);
        assert!(s != 0 && p.preparer(s, vec![[0.0; 2]; 20], 48000) == s && p.preparer(s + 9999, vec![[0.0; 2]], 48000) == 0);
        assert_eq!(p.jouer(e, s + 9999, 1.0, 1.0, false), 0);
        assert!(vues().1.iter().any(|v| v.cle == "essai" && v.entrees[0].cle == "essai/Effets"));
        p.fermer();
        assert_eq!((p.entree("Effets"), p.reste(e), p.verser(e, &[[0.0; 2]; 7])), (0, RESERVE, 7));
        assert!(!vues().1.iter().any(|v| v.cle == "essai"));
    }

    #[test]
    fn les_voies_se_relisent() {
        let mut r = ReglagesSon::default();
        r.voies.insert("jeu".into(), Voie { volume: 0.8, muet: false });
        r.voies.insert("jeu/Bruits de pas".into(), Voie { volume: 0.5, muet: true });
        assert_eq!(r.ecrire_voies(), "jeu 80; jeu/Bruits de pas 50 muet");
        assert_eq!(ReglagesSon::lire_voies(&r.ecrire_voies()), r.voies);
        assert!(ReglagesSon::lire_voies(" ; jeu ; ; x beaucoup").is_empty());
    }
}
