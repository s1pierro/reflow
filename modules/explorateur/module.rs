//! Un explorateur de fichiers : parcourir, regarder, ouvrir avec un autre module, copier,
//! déplacer, renommer, supprimer, compresser, extraire.
//!
//! Rien n'est jamais écrasé : une copie prend un nom libre, un déplacement et une archive aussi.
//! Supprimer est définitif, donc toujours confirmé. Ce qui peut durer se fait dans un fil, et continue si l'on
//! ferme la fenêtre.
#[path = "../contrat.rs"]
mod contrat;
use contrat::*;
use std::cell::Cell;
use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind, Read, Write};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const RACINE: &str = "/storage/emulated/0";
/// Les raccourcis, s'ils existent.
const LIEUX: [(&str, &str); 7] = [
    ("Téléchargements", "Download"),
    ("Documents", "Documents"),
    ("Photos", "DCIM"),
    ("Images", "Pictures"),
    ("Musique", "Music"),
    ("Vidéos", "Movies"),
    ("Modules de Reflow", "Reflow/modules"),
];
/// Ni renommés ni supprimés : Android et Reflow en ont besoin.
const GARDES: [&str; 2] = ["Android", "Reflow"];
/// Combien de lignes à la fois.
const PAGE: usize = 200;
/// À partir de combien d'entrées un champ sert à chercher.
const BEAUCOUP: usize = 20;
/// Au-delà, on ne compte plus ce qu'un dossier contient avant de le supprimer.
const COMPTE: usize = 2000;
/// En dp : plus large, la fiche se met à côté de la liste.
const LARGE: f32 = 640.0;
/// Combien de lignes on montre du début d'un fichier, ou du contenu d'une archive.
const APERCU: usize = 60;
/// Les archives que Reflow sait extraire.
const ARCHIVES: [&str; 4] = [".zip", ".tar.gz", ".tgz", ".tar"];

const PLUS: [&str; 10] = [
    "Nouveau dossier",
    "Trier par nom",
    "Trier par date",
    "Trier par taille",
    "Fichiers cachés : montrer ou non",
    "Copier ce dossier",
    "Déplacer ce dossier",
    "Renommer ce dossier",
    "Compresser ce dossier",
    "Supprimer ce dossier",
];
const ACTIONS: [(&str, &str); 5] = [("copier", "Copier"), ("deplacer", "Déplacer"), ("", "Renommer"), ("", "Compresser"), ("supprimer", "Supprimer")];

struct Entree {
    nom: OsString,
    dossier: bool,
    /// Lue quand sa ligne se montre, ou pour trier.
    taille: Cell<Option<u64>>,
    date: Option<SystemTime>,
}

impl Entree {
    fn dit(&self) -> String {
        self.nom.to_string_lossy().into_owned()
    }

    /// Sa taille, pour un fichier. `p` : son chemin.
    fn pese(&self, p: &Path) -> String {
        if self.taille.get().is_none() && !self.dossier {
            self.taille.set(fs::metadata(p).ok().map(|m| m.len()));
        }
        self.taille.get().filter(|_| !self.dossier).map_or(String::new(), taille)
    }
}

/// Ce que demande le champ de la fiche.
enum Saisie {
    Nouveau,
    Renommer(PathBuf),
}

struct Tampon {
    quoi: PathBuf,
    deplacer: bool,
}

// ---- Les fichiers ----

fn nom_de(p: &Path) -> String {
    p.file_name().unwrap_or(p.as_os_str()).to_string_lossy().into_owned()
}

fn expliquer(e: &io::Error) -> String {
    match e.kind() {
        ErrorKind::NotFound => "il n'existe plus".into(),
        ErrorKind::PermissionDenied => "Android refuse l'accès".into(),
        ErrorKind::AlreadyExists => "ce nom est déjà pris".into(),
        ErrorKind::StorageFull => "il n'y a plus de place".into(),
        _ => e.to_string(),
    }
}

fn existe(p: &Path) -> bool {
    fs::symlink_metadata(p).is_ok()
}

/// Le même fichier, sous deux noms : le stockage d'Android ne distingue pas les majuscules.
fn meme(a: &Path, b: &Path) -> bool {
    matches!((fs::symlink_metadata(a), fs::symlink_metadata(b)), (Ok(a), Ok(b)) if (a.dev(), a.ino()) == (b.dev(), b.ino()))
}

/// Le nom d'une archive sans sa fin : « photos » pour « photos.tar.gz » ; rien si ce n'en est pas une.
fn sans_archive(nom: &str) -> Option<&str> {
    let fin = ARCHIVES.iter().find(|f| nom.to_ascii_lowercase().ends_with(*f))?;
    Some(&nom[..nom.len() - fin.len()]).filter(|n| !n.is_empty())
}

/// Un nom libre dans ce dossier, pour un autre dossier : « v1.2 », sinon « v1.2 (2) ».
fn dossier_libre(dossier: &Path, nom: &str) -> PathBuf {
    let p = dossier.join(nom);
    if !existe(&p) {
        return p;
    }
    (2..).map(|n| dossier.join(format!("{nom} ({n})"))).find(|p| !existe(p)).unwrap()
}

/// Un nom libre dans ce dossier : « photo.jpg », sinon « photo (2).jpg ».
fn libre(dossier: &Path, nom: &OsStr) -> PathBuf {
    let p = dossier.join(nom);
    if !existe(&p) {
        return p;
    }
    let (base, fin) = (p.file_stem().unwrap_or(nom).to_string_lossy().into_owned(), p.extension().map_or(String::new(), |e| format!(".{}", e.to_string_lossy())));
    (2..).map(|n| dossier.join(format!("{base} ({n}){fin}"))).find(|p| !existe(p)).unwrap()
}

/// Combien de fichiers contient un dossier, sans dépasser `COMPTE`.
fn compter(p: &Path, n: &mut usize) {
    for e in fs::read_dir(p).into_iter().flatten().flatten() {
        if *n > COMPTE {
            return;
        }
        match e.file_type() {
            Ok(t) if t.is_dir() => compter(&e.path(), n),
            _ => *n += 1,
        }
    }
}

fn taille(n: u64) -> String {
    const UNITES: [&str; 4] = ["Ko", "Mo", "Go", "To"];
    if n < 1000 {
        return format!("{n} octets");
    }
    let (mut v, mut u) = (n as f64 / 1000.0, 0);
    while v >= 999.5 && u + 1 < UNITES.len() {
        (v, u) = (v / 1000.0, u + 1);
    }
    let d = if v < 10.0 { 1 } else { 0 };
    format!("{v:.d$} {}", UNITES[u]).replace('.', ",")
}

#[repr(C)]
struct Tm {
    sec: i32,
    min: i32,
    heure: i32,
    jour: i32,
    mois: i32,
    annee: i32,
    reste: [i32; 3],
    decalage: i64,
    zone: *const u8,
}

extern "C" {
    fn localtime_r(t: *const i64, tm: *mut Tm) -> *mut Tm;
}

fn date(t: SystemTime) -> String {
    let s = t.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    let mut m = Tm { sec: 0, min: 0, heure: 0, jour: 0, mois: 0, annee: 0, reste: [0; 3], decalage: 0, zone: std::ptr::null() };
    if unsafe { localtime_r(&s, &mut m) }.is_null() {
        return String::new();
    }
    format!("{:02}/{:02}/{} à {:02}:{:02}", m.jour, m.mois + 1, m.annee + 1900, m.heure, m.min)
}

/// Le début d'un fichier de texte ; rien si ce n'en est pas un.
fn apercu(p: &Path) -> String {
    let mut d = Vec::new();
    if File::open(p).and_then(|f| f.take(8192).read_to_end(&mut d)).is_err() || d.contains(&0) {
        return String::new();
    }
    let t = match std::str::from_utf8(&d) {
        Ok(t) => t,
        // Le dernier caractère a pu être coupé
        Err(e) if e.valid_up_to() + 4 > d.len() => std::str::from_utf8(&d[..e.valid_up_to()]).unwrap_or_default(),
        Err(_) => return String::new(),
    };
    let lignes: Vec<String> = t.lines().take(APERCU).map(|l| l.chars().take(300).collect()).collect();
    lignes.join("\n")
}

// ---- Le travail : copier, déplacer, supprimer, compresser, extraire ----

enum Tache {
    Copier { quoi: PathBuf, dans: PathBuf, deplacer: bool },
    Supprimer(PathBuf),
    Compresser(PathBuf),
    Extraire(PathBuf),
}

#[derive(Default)]
struct Suivi {
    /// Où en est le travail en cours ; vide sans travail.
    dit: Mutex<String>,
    /// Ce qu'il a donné, à montrer une fois.
    bilan: Mutex<Option<String>>,
    arret: AtomicBool,
}

fn verrou<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

struct Ouvrier {
    noyau: Noyau,
    suivi: Arc<Suivi>,
    verbe: &'static str,
    /// La copie remplace un original qui va disparaître.
    deplace: bool,
    fichiers: usize,
    octets: u64,
    /// La part faite, sur cent, quand on la connaît.
    part: Option<u32>,
    dernier: Instant,
}

impl Ouvrier {
    /// Dit où il en est, sans redessiner à chaque fichier ; échoue si on lui a dit d'arrêter.
    fn avancer(&mut self) -> io::Result<()> {
        if self.suivi.arret.load(Relaxed) {
            return Err(io::Error::other("arrêté"));
        }
        if self.dernier.elapsed() > Duration::from_millis(250) {
            self.dernier = Instant::now();
            let dit = match (self.fichiers, self.octets) {
                (n, _) if self.part.is_some() => format!("{} : {} %{}", self.verbe, self.part.unwrap_or(0), if n > 1 { format!(", {n} fichiers") } else { String::new() }),
                (0 | 1, 0) => format!("{}…", self.verbe),
                (0 | 1, o) => format!("{} : {}", self.verbe, taille(o)),
                (n, 0) => format!("{} : {n} fichiers", self.verbe),
                (n, o) => format!("{} : {n} fichiers, {}", self.verbe, taille(o)),
            };
            self.noyau.ligne(&dit);
            *verrou(&self.suivi.dit) = dit;
            self.noyau.reveiller();
        }
        Ok(())
    }

    /// `cree` : quelque chose a été écrit à cet endroit, et vient donc de nous.
    fn copier(&mut self, de: &Path, vers: &Path, cree: &mut bool) -> io::Result<()> {
        self.avancer()?;
        let m = fs::symlink_metadata(de)?;
        if m.is_dir() {
            fs::create_dir(vers)?;
            *cree = true;
            for e in fs::read_dir(de)? {
                let e = e?;
                self.copier(&e.path(), &vers.join(e.file_name()), cree)?;
            }
            return Ok(());
        }
        if !m.is_file() {
            return Err(io::Error::other(format!("« {} » n'est ni un fichier ni un dossier", nom_de(de))));
        }
        let mut source = File::open(de)?;
        let mut cible = OpenOptions::new().write(true).create_new(true).open(vers)?;
        *cree = true;
        let mut tampon = vec![0u8; 1 << 20];
        loop {
            let n = source.read(&mut tampon)?;
            if n == 0 {
                break;
            }
            cible.write_all(&tampon[..n])?;
            self.octets += n as u64;
            self.avancer()?;
        }
        if let Ok(t) = m.modified() {
            let _ = cible.set_modified(t);
        }
        // Une erreur d'écriture tardive se dit ici, avant d'effacer l'original
        if self.deplace {
            cible.sync_all()?;
        }
        self.fichiers += 1;
        Ok(())
    }

    fn supprimer(&mut self, p: &Path) -> io::Result<()> {
        self.avancer()?;
        // Un lien se supprime, pas ce qu'il montre
        if fs::symlink_metadata(p)?.is_dir() {
            for e in fs::read_dir(p)? {
                self.supprimer(&e?.path())?;
            }
            return fs::remove_dir(p);
        }
        fs::remove_file(p)?;
        self.fichiers += 1;
        Ok(())
    }

    /// Suit un travail confié à Reflow. Rend ce qu'il dit à la fin.
    fn suivre(&mut self, travail: u32) -> Result<String, String> {
        let a = self.noyau.archives();
        if travail == 0 {
            return Err("trop d'archives sont en cours".into());
        }
        loop {
            let etat = a.etat(travail);
            let (part, fichiers, octets) = a.avance(travail);
            (self.part, self.fichiers, self.octets) = (Some((part * 100.0) as u32), fichiers as usize, octets);
            if etat != Avancement::EnCours {
                let dit = a.message(travail);
                a.fermer(travail);
                return if etat == Avancement::Fini { Ok(dit) } else { Err(dit) };
            }
            if self.avancer().is_err() {
                // Reflow efface lui-même ce qu'il avait commencé
                a.fermer(travail);
                return Err("arrêté".into());
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// « : 12 fichiers », et ce que Reflow a laissé de côté.
    fn compte(&self, dit: &str) -> String {
        let n = self.fichiers;
        format!(" : {n} fichier{}{}{dit}", if n > 1 { "s" } else { "" }, if dit.is_empty() { "" } else { ", " })
    }

    fn faire(&mut self, t: &Tache) -> String {
        match t {
            Tache::Compresser(p) => {
                let (nom, dans) = (nom_de(p), p.parent().unwrap_or(Path::new(RACINE)));
                let ou = if dans == Path::new(RACINE) { "Tablette".into() } else { nom_de(dans) };
                let vers = libre(dans, OsStr::new(&format!("{nom}.zip")));
                let travail = self.noyau.archives().compresser(&p.to_string_lossy(), &vers.to_string_lossy());
                match self.suivre(travail) {
                    Ok(dit) => format!("« {} » est créé dans « {} »{}.", nom_de(&vers), ou, self.compte(&dit)),
                    Err(e) => format!("« {nom} » n'est pas compressé : {e}."),
                }
            }
            Tache::Extraire(p) => {
                let nom = nom_de(p);
                let vers = dossier_libre(p.parent().unwrap_or(Path::new(RACINE)), sans_archive(&nom).unwrap_or("archive"));
                let travail = self.noyau.archives().extraire(&p.to_string_lossy(), &vers.to_string_lossy());
                match self.suivre(travail) {
                    Ok(dit) => format!("« {nom} » est extrait dans le dossier « {} »{}.", nom_de(&vers), self.compte(&dit)),
                    Err(e) => format!("« {nom} » n'est pas extrait : {e}."),
                }
            }
            Tache::Supprimer(p) => match self.supprimer(p) {
                Ok(()) => format!("« {} » est supprimé.", nom_de(p)),
                Err(e) => format!("« {} » n'est pas supprimé en entier : {}.", nom_de(p), expliquer(&e)),
            },
            Tache::Copier { quoi, dans, deplacer } => {
                let vers = libre(dans, quoi.file_name().unwrap_or_default());
                let (nom, neuf) = (nom_de(quoi), nom_de(&vers));
                let sous = if nom == neuf { String::new() } else { format!(", sous le nom « {neuf} »") };
                if *deplacer {
                    match fs::rename(quoi, &vers) {
                        Ok(()) => return format!("« {nom} » est déplacé{sous}."),
                        // Vers une autre mémoire : copier, puis effacer l'original
                        Err(e) if e.kind() == ErrorKind::CrossesDevices => {}
                        Err(e) => return format!("« {nom} » n'est pas déplacé : {}.", expliquer(&e)),
                    }
                }
                let mut cree = false;
                if let Err(e) = self.copier(quoi, &vers, &mut cree) {
                    // La copie incomplète est la nôtre ; l'original est intact
                    if cree {
                        let _ = if vers.is_dir() { fs::remove_dir_all(&vers) } else { fs::remove_file(&vers) };
                    }
                    return format!("« {nom} » n'est pas copié : {}.", expliquer(&e));
                }
                if !deplacer {
                    return format!("« {nom} » est copié{sous}.");
                }
                match self.supprimer(quoi) {
                    Ok(()) => format!("« {nom} » est déplacé{sous}."),
                    Err(e) => format!("« {nom} » est copié{sous}, mais l'original n'est pas effacé en entier : {}.", expliquer(&e)),
                }
            }
        }
    }
}

// ---- La fenêtre ----

struct Explorateur {
    noyau: Noyau,
    lieux: Vec<(String, PathBuf)>,
    dossier: PathBuf,
    entrees: Vec<Entree>,
    /// La date du dossier quand il a été lu : elle change quand on y ajoute ou retire.
    lu: Option<SystemTime>,
    message: String,
    /// 0 : par nom ; 1 : par date ; 2 : par taille.
    tri: usize,
    caches: bool,
    filtre: String,
    montrees: usize,
    /// Le fichier choisi, ce qu'on en dit, et son début.
    choisi: Option<OsString>,
    details: String,
    apercu: String,
    /// La lecture de ce que contient l'archive choisie.
    lecture: Option<u32>,
    saisie: Option<Saisie>,
    nom: String,
    tampon: Option<Tampon>,
    /// Ce qu'on demande à supprimer, et la question.
    condamne: Option<(PathBuf, String)>,
    question: bool,
    /// Chaque dossier visité a sa surface : il retrouve son défilement quand on y revient.
    surfaces: HashMap<PathBuf, usize>,
    arbre: String,
    large: bool,
    suivi: Arc<Suivi>,
    fil: Option<JoinHandle<()>>,
}

impl Explorateur {
    fn racine(&self, p: &Path) -> bool {
        p == Path::new(RACINE) || p.parent() == Some(Path::new("/storage"))
    }

    /// Ce dossier ne se renomme ni ne se supprime.
    fn garde(&self, p: &Path) -> bool {
        self.racine(p) || GARDES.iter().any(|g| p == Path::new(RACINE).join(g))
    }

    fn aller(&mut self, p: PathBuf) {
        self.dossier = p;
        (self.choisi, self.saisie) = (None, None);
        self.fin_lecture();
        self.filtre.clear();
        self.message.clear();
        self.montrees = PAGE;
        self.relire();
        let (d, t, c) = (self.dossier.display().to_string(), self.tri, self.caches);
        self.noyau.retenir(|r| {
            r.ecrire("dossier", d);
            r.ecrire("tri", t);
            r.ecrire("caches", c);
        });
    }

    fn monter(&mut self) {
        if let Some(p) = self.dossier.parent().filter(|_| !self.racine(&self.dossier)) {
            let p = p.to_path_buf();
            self.aller(p);
        }
    }

    fn relire(&mut self) {
        // Le dossier a pu disparaître : le premier parent qui existe encore
        while !self.dossier.is_dir() && !self.racine(&self.dossier) && self.dossier.pop() {}
        self.lu = fs::metadata(&self.dossier).and_then(|m| m.modified()).ok();
        self.entrees.clear();
        match fs::read_dir(&self.dossier) {
            Err(e) => self.message = format!("Ce dossier ne s'ouvre pas : {}.", expliquer(&e)),
            Ok(l) => {
                for e in l.flatten() {
                    let nom = e.file_name();
                    if !self.caches && nom.as_encoded_bytes().first() == Some(&b'.') {
                        continue;
                    }
                    let dossier = e.file_type().is_ok_and(|t| t.is_dir());
                    let m = if self.tri > 0 { e.metadata().ok() } else { None };
                    self.entrees.push(Entree { nom, dossier, taille: Cell::new(m.as_ref().map(|m| m.len())), date: m.and_then(|m| m.modified().ok()) });
                }
            }
        }
        let tri = self.tri;
        self.entrees.sort_by_cached_key(|e| e.dit().to_lowercase());
        // Stable : à date ou taille égale, l'ordre des noms reste
        self.entrees.sort_by(|a, b| {
            b.dossier.cmp(&a.dossier).then_with(|| match tri {
                1 => b.date.cmp(&a.date),
                2 if !a.dossier => b.taille.cmp(&a.taille),
                _ => std::cmp::Ordering::Equal,
            })
        });
        if self.choisi.as_ref().is_some_and(|c| !self.entrees.iter().any(|e| e.nom == *c)) {
            self.choisi = None;
            self.fin_lecture();
        }
        self.dire();
        self.disposer();
    }

    /// La ligne d'état : où l'on est, et combien il y a de choses.
    fn dire(&self) {
        if !verrou(&self.suivi.dit).is_empty() {
            return;
        }
        let d = self.entrees.iter().filter(|e| e.dossier).count();
        let s = |n: usize| if n > 1 { "s" } else { "" };
        let f = self.entrees.len() - d;
        let ici = self.dossier.strip_prefix(RACINE).unwrap_or(&self.dossier).display().to_string();
        self.noyau.ligne(&format!("{}{d} dossier{}, {f} fichier{}", if ici.is_empty() { String::new() } else { format!("{ici} · ") }, s(d), s(f)));
    }

    /// La fiche n'a de place que lorsqu'elle sert.
    fn disposer(&mut self) {
        let n = self.surfaces.len();
        let n = *self.surfaces.entry(self.dossier.clone()).or_insert(n);
        let fiche = self.choisi.is_some() || self.saisie.is_some();
        let corps = match (fiche, self.large) {
            (false, _) => format!("liste{n} interface 1"),
            (true, false) => format!("liste{n} interface 1, fiche interface 1"),
            (true, true) => format!("colonnes(liste{n} interface 1, fiche interface 1) 1"),
        };
        let arbre = format!("lignes(barre interface 64dp, {corps})");
        if arbre != self.arbre {
            self.noyau.decouper(&arbre);
            self.arbre = arbre;
        }
    }

    fn choisir(&mut self, nom: Option<OsString>) {
        self.saisie = None;
        self.choisi = nom;
        self.fin_lecture();
        if let Some(n) = &self.choisi {
            let p = self.dossier.join(n);
            self.details = match fs::metadata(&p) {
                Ok(m) => format!("{} · {}", taille(m.len()), m.modified().map_or(String::new(), date)),
                Err(e) => format!("Illisible : {}.", expliquer(&e)),
            };
            if sans_archive(&nom_de(&p)).is_some() {
                self.apercu.clear();
                self.lecture = Some(self.noyau.archives().lister(&p.to_string_lossy())).filter(|t| *t > 0);
            } else {
                self.apercu = apercu(&p);
            }
        }
        self.disposer();
    }

    fn fin_lecture(&mut self) {
        if let Some(t) = self.lecture.take() {
            self.noyau.archives().fermer(t);
        }
    }

    /// Montre les premiers noms de l'archive, sans attendre les autres.
    fn lire_archive(&mut self) {
        let Some(t) = self.lecture else { return };
        let a = self.noyau.archives();
        // L'état d'abord : ce qui arrive entre les deux n'est pas perdu
        let etat = a.etat(t);
        let l = a.contenu(t);
        let mut lignes: Vec<String> = l.iter().take(APERCU).map(|(n, nom)| if nom.ends_with('/') { nom.clone() } else { format!("{nom} · {}", taille(*n)) }).collect();
        match etat {
            Avancement::Echec => lignes.push(format!("Illisible : {}.", a.message(t))),
            Avancement::Fini if l.len() > APERCU => lignes.push(format!("et {} autres", l.len() - APERCU)),
            Avancement::EnCours if l.len() > APERCU => lignes.push("et d'autres".into()),
            Avancement::EnCours if l.is_empty() => lignes.push("Lecture…".into()),
            _ => {}
        }
        self.apercu = lignes.join("\n");
        if etat != Avancement::EnCours || l.len() > APERCU {
            self.fin_lecture();
        }
    }

    fn demander_nom(&mut self, s: Saisie) {
        self.nom = match &s {
            Saisie::Nouveau => String::new(),
            Saisie::Renommer(p) => nom_de(p),
        };
        self.saisie = Some(s);
        self.message.clear();
        self.disposer();
    }

    fn valider_nom(&mut self) {
        let Some(s) = &self.saisie else { return };
        let nom = self.nom.trim().to_string();
        if nom.is_empty() || nom.contains('/') || nom == "." || nom == ".." || nom.len() > 255 {
            self.message = "Ce nom ne convient pas : ni vide, ni barre oblique.".into();
            return;
        }
        let r = match s {
            Saisie::Nouveau => {
                let p = self.dossier.join(&nom);
                fs::create_dir(&p).map(|_| Some(p))
            }
            Saisie::Renommer(de) => {
                let vers = de.with_file_name(&nom);
                if existe(&vers) && !meme(de, &vers) {
                    Err(ErrorKind::AlreadyExists.into())
                } else {
                    fs::rename(de, &vers).map(|_| if *de == self.dossier { Some(vers) } else { None })
                }
            }
        };
        match r {
            Err(e) => self.message = format!("Impossible : {}.", expliquer(&e)),
            // Le dossier créé, ou celui qu'on vient de renommer
            Ok(Some(p)) => self.aller(p),
            Ok(None) => {
                self.saisie = None;
                self.relire();
                self.choisir(Some(nom.into()));
            }
        }
    }

    fn condamner(&mut self, p: PathBuf) {
        if self.garde(&p) {
            self.message = "Ce dossier est nécessaire à la tablette ou à Reflow : il ne se supprime pas d'ici.".into();
            return;
        }
        let nom = nom_de(&p);
        let quoi = if p.is_dir() {
            let mut n = 0;
            compter(&p, &mut n);
            match n {
                0 => format!("Supprimer le dossier « {nom} » ? Il ne contient aucun fichier."),
                1 => format!("Supprimer le dossier « {nom} » et le fichier qu'il contient ?"),
                n if n > COMPTE => format!("Supprimer le dossier « {nom} » et ses fichiers ? Il y en a plus de {COMPTE}."),
                n => format!("Supprimer le dossier « {nom} » et les {n} fichiers qu'il contient ?"),
            }
        } else {
            format!("Supprimer « {nom} » ?")
        };
        (self.condamne, self.question) = (Some((p, format!("{quoi}\nC'est définitif."))), true);
    }

    fn occupe(&self) -> bool {
        !verrou(&self.suivi.dit).is_empty()
    }

    fn lancer(&mut self, t: Tache) {
        if self.occupe() {
            self.message = "Un travail est déjà en cours : attendez qu'il finisse.".into();
            return;
        }
        if let Some(f) = self.fil.take() {
            let _ = f.join();
        }
        self.message.clear();
        let verbe = match &t {
            Tache::Supprimer(_) => "Suppression",
            Tache::Copier { deplacer: true, .. } => "Déplacement",
            Tache::Copier { .. } => "Copie",
            Tache::Compresser(_) => "Compression",
            Tache::Extraire(_) => "Extraction",
        };
        *verrou(&self.suivi.dit) = format!("{verbe}…");
        self.suivi.arret.store(false, Relaxed);
        self.noyau.ligne(&format!("{verbe}…"));
        self.noyau.arriere_plan(true);
        let (noyau, suivi) = (self.noyau, self.suivi.clone());
        self.fil = Some(std::thread::spawn(move || {
            garder(noyau, || (), || {
                let mut o = Ouvrier { noyau, suivi: suivi.clone(), verbe, deplace: matches!(t, Tache::Copier { deplacer: true, .. }), fichiers: 0, octets: 0, part: None, dernier: Instant::now() };
                let bilan = o.faire(&t);
                noyau.ligne(&bilan);
                *verrou(&suivi.bilan) = Some(bilan);
                verrou(&suivi.dit).clear();
                noyau.arriere_plan(false);
                noyau.reveiller();
            })
        }));
    }

    fn coller(&mut self) {
        let Some(t) = &self.tampon else { return };
        if self.dossier.starts_with(&t.quoi) {
            self.message = "Un dossier ne va pas dans lui-même.".into();
        } else if t.deplacer && t.quoi.parent() == Some(&self.dossier) {
            self.message = "Il est déjà dans ce dossier.".into();
        } else if self.occupe() {
            self.message = "Un travail est déjà en cours : attendez qu'il finisse.".into();
        } else {
            let t = Tache::Copier { quoi: t.quoi.clone(), dans: self.dossier.clone(), deplacer: t.deplacer };
            self.tampon = None;
            self.lancer(t);
        }
    }

    fn emporter(&mut self, quoi: PathBuf, deplacer: bool) {
        self.tampon = Some(Tampon { quoi, deplacer });
        self.message.clear();
        // La liste a besoin de la place : il faut y trouver où le mettre
        self.choisir(None);
    }

    fn agir(&mut self, action: usize, p: PathBuf) {
        match action {
            0 => self.emporter(p, false),
            1 | 2 if self.garde(&p) => self.message = "Ce dossier est nécessaire à la tablette ou à Reflow : il reste où il est.".into(),
            1 => self.emporter(p, true),
            2 => self.demander_nom(Saisie::Renommer(p)),
            3 if self.racine(&p) => self.message = "L'archive n'aurait pas de place à côté : choisissez un dossier plus petit.".into(),
            3 => self.lancer(Tache::Compresser(p)),
            _ => self.condamner(p),
        }
    }

    // ---- Ce que montre chaque surface ----

    fn barre(&mut self, ui: Interface) {
        ui.rangee(&[1.0, 3.5, 1.7]);
        if ui.bouton_icone("haut", "") {
            self.monter();
        }
        // Les raccourcis, puis le dossier où l'on est s'il n'en est pas un
        let ici = nom_de(&self.dossier);
        let mut noms: Vec<&str> = self.lieux.iter().map(|l| l.0.as_str()).collect();
        let mut i = self.lieux.iter().position(|l| l.1 == self.dossier).unwrap_or(noms.len());
        if i == noms.len() {
            noms.push(&ici);
        }
        if ui.menu("Dossier", &noms, &mut i) {
            if let Some(p) = self.lieux.get(i).map(|l| l.1.clone()) {
                self.aller(p);
            }
        }
        match ui.menu_actions("Plus", &PLUS) {
            Some(0) => self.demander_nom(Saisie::Nouveau),
            Some(t @ 1..=3) => {
                self.tri = t - 1;
                let d = self.dossier.clone();
                self.aller(d);
            }
            Some(4) => {
                self.caches = !self.caches;
                let d = self.dossier.clone();
                self.aller(d);
            }
            Some(n) => self.agir(n - 5, self.dossier.clone()),
            None => {}
        }
        if let Some((p, q)) = &self.condamne {
            if ui.confirmer(q, "Supprimer", &mut self.question) {
                let p = p.clone();
                if self.dossier.starts_with(&p) {
                    let parent = p.parent().unwrap_or(Path::new(RACINE)).to_path_buf();
                    self.aller(parent);
                }
                self.lancer(Tache::Supprimer(p));
            }
        }
        if !self.question {
            self.condamne = None;
        }
    }

    fn liste(&mut self, ui: Interface) {
        let dit = verrou(&self.suivi.dit).clone();
        if !dit.is_empty() {
            ui.rangee(&[3.0, 1.0]);
            ui.paragraphe(&dit);
            if ui.bouton("Arrêter") {
                self.suivi.arret.store(true, Relaxed);
            }
        }
        if let Some(t) = &self.tampon {
            ui.paragraphe(&format!("{} « {} » : allez dans le dossier voulu.", if t.deplacer { "Déplacer" } else { "Copier" }, nom_de(&t.quoi)));
            ui.rangee(&[1.0, 1.0]);
            let (coller, laisser) = (ui.bouton("Mettre ici"), ui.bouton("Annuler"));
            if coller {
                self.coller();
            } else if laisser {
                self.tampon = None;
                self.message.clear();
            }
        }
        // La fiche le dit déjà quand elle demande un nom
        if !self.message.is_empty() && self.saisie.is_none() {
            ui.paragraphe(&self.message);
        }
        if self.entrees.len() > BEAUCOUP {
            ui.champ("Chercher dans ce dossier", &mut self.filtre);
        }
        let cherche = self.filtre.trim().to_lowercase();
        let garde = |e: &&Entree| cherche.is_empty() || e.dit().to_lowercase().contains(&cherche);
        let (mut touche, mut vues, mut genre) = (None, 0, None);
        for e in self.entrees.iter().filter(garde) {
            if vues == self.montrees {
                break;
            }
            if genre != Some(e.dossier) {
                genre = Some(e.dossier);
                ui.section(if e.dossier { "Dossiers" } else { "Fichiers" });
            }
            let p = self.dossier.join(&e.nom);
            let icone = self.noyau.icone_de(&p.to_string_lossy(), e.dossier);
            if ui.ligne_icone(&icone, &e.dit(), &e.pese(&p), !e.dossier && self.choisi.as_ref() == Some(&e.nom)) {
                touche = Some((e.nom.clone(), e.dossier));
            }
            vues += 1;
        }
        if vues == 0 {
            ui.paragraphe(if cherche.is_empty() { "Ce dossier est vide." } else { "Rien de ce nom ici." });
        }
        if vues == self.montrees && self.entrees.iter().filter(garde).count() > vues && ui.bouton("Montrer la suite") {
            self.montrees += PAGE;
        }
        match touche {
            Some((nom, true)) => {
                let p = self.dossier.join(nom);
                self.aller(p);
            }
            // Le toucher encore referme sa fiche
            Some((nom, false)) => self.choisir(Some(nom).filter(|n| self.choisi.as_ref() != Some(n))),
            None => {}
        }
    }

    fn fiche(&mut self, ui: Interface) {
        self.lire_archive();
        if let Some(s) = &self.saisie {
            let (titre, oui) = match s {
                Saisie::Nouveau => ("Nouveau dossier", "Créer"),
                Saisie::Renommer(_) => ("Renommer", "Renommer"),
            };
            ui.section(titre);
            let entree = ui.champ("Nom", &mut self.nom) == Champ::Valide;
            if !self.message.is_empty() {
                ui.paragraphe(&self.message);
            }
            ui.rangee(&[1.0, 1.0]);
            let (valider, laisser) = (ui.bouton(oui), ui.bouton("Annuler"));
            if valider || entree {
                self.valider_nom();
            } else if laisser {
                self.saisie = None;
                self.message.clear();
                self.disposer();
            }
            return;
        }
        let Some(nom) = &self.choisi else { return };
        let p = self.dossier.join(nom);
        ui.paragraphe(&nom_de(&p));
        ui.paragraphe(&self.details);
        let archive = sans_archive(&nom_de(&p)).is_some();
        // D'autres modules savent peut-être l'ouvrir ; une archive s'extrait d'ici
        let ouvreurs = p.to_str().filter(|_| !archive).map_or(Vec::new(), |c| self.noyau.ouvreurs(c));
        ui.rangee(if ouvreurs.is_empty() && !archive { &[3.0, 1.0] } else { &[3.0, 2.0, 1.0] });
        let extraire = archive && ui.bouton("Extraire");
        let ouvrir = match ouvreurs.as_slice() {
            [] => None,
            [(_, titre)] => ui.bouton(&format!("Ouvrir : {titre}")).then_some(0),
            l => ui.menu_actions("Ouvrir avec", &l.iter().map(|o| o.1.as_str()).collect::<Vec<_>>()),
        };
        let (action, fermer) = (ui.menu_icones("Actions", &ACTIONS), ui.bouton_icone("fermer", ""));
        if !self.apercu.is_empty() {
            ui.section(if archive { "Contenu" } else { "Début du fichier" });
            ui.paragraphe(&self.apercu);
        }
        if extraire {
            self.lancer(Tache::Extraire(p));
        } else if let Some((nom, _)) = ouvrir.and_then(|i| ouvreurs.get(i)) {
            self.noyau.ouvrir(p.to_str().unwrap_or_default(), nom);
        } else if let Some(a) = action {
            self.agir(a, p);
        } else if fermer {
            self.choisir(None);
        }
    }
}

impl Module for Explorateur {
    fn creer(noyau: Noyau, etat: &Etat) -> Option<Explorateur> {
        let racine = Path::new(RACINE);
        let mut lieux = vec![("Tablette".to_string(), racine.to_path_buf())];
        lieux.extend(LIEUX.iter().map(|(n, d)| (n.to_string(), racine.join(d))).filter(|l| l.1.is_dir()));
        // Une carte mémoire ou une clé
        for e in fs::read_dir("/storage").into_iter().flatten().flatten() {
            let nom = e.file_name().to_string_lossy().into_owned();
            if nom != "emulated" && nom != "self" {
                lieux.push((format!("Carte {nom}"), e.path()));
            }
        }
        let dossier = PathBuf::from(etat.lire("dossier", RACINE.to_string()));
        let mut e = Explorateur {
            noyau,
            lieux,
            dossier: if dossier.starts_with("/storage") { dossier } else { racine.to_path_buf() },
            entrees: Vec::new(),
            lu: None,
            message: String::new(),
            tri: etat.lire("tri", 0),
            caches: etat.lire("caches", false),
            filtre: String::new(),
            montrees: PAGE,
            choisi: None,
            details: String::new(),
            apercu: String::new(),
            lecture: None,
            saisie: None,
            nom: String::new(),
            tampon: None,
            condamne: None,
            question: false,
            surfaces: HashMap::new(),
            arbre: String::new(),
            large: false,
            suivi: Arc::default(),
            fil: None,
        };
        noyau.minimum(280.0, 260.0);
        e.relire();
        let choisi: String = etat.lire("choisi", String::new());
        if e.entrees.iter().any(|x| !x.dossier && x.nom == *choisi) {
            e.choisir(Some(choisi.into()));
        }
        Some(e)
    }

    fn sauver(&self, etat: &mut Etat) {
        etat.ecrire("dossier", self.dossier.display());
        etat.ecrire("tri", self.tri);
        etat.ecrire("caches", self.caches);
        if let Some(c) = &self.choisi {
            etat.ecrire("choisi", c.to_string_lossy());
        }
    }

    fn dessiner(&mut self, s: &Surface) {
        let ui = s.interface();
        match s.nom() {
            "barre" => {
                let large = s.taille().0 > LARGE;
                // Le bilan d'un travail, ou un changement fait par une autre application
                let bilan = verrou(&self.suivi.bilan).take();
                let change = fs::metadata(&self.dossier).and_then(|m| m.modified()).ok() != self.lu;
                if bilan.is_some() || change {
                    self.relire();
                }
                if let Some(b) = bilan {
                    self.message = b;
                }
                if large != self.large {
                    self.large = large;
                    self.disposer();
                }
                self.barre(ui);
            }
            "fiche" => self.fiche(ui),
            _ => self.liste(ui),
        }
    }
}

/// Le fil s'arrête avant que la mémoire ne soit rendue.
impl Drop for Explorateur {
    fn drop(&mut self) {
        self.suivi.arret.store(true, Relaxed);
        if let Some(f) = self.fil.take() {
            let _ = f.join();
        }
    }
}

module!(Explorateur);
