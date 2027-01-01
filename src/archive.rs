//! Les archives : lire un `.tar`, un `.tar.gz` ou un `.zip` (`zip`), et les déplier. Les outils de
//! compilation arrivent ainsi en un seul fichier, `Reflow/outils.tar.gz`, et les modules s'en
//! servent par `reflow.archives` (`archives`).
//!
//! Une archive vient souvent d'ailleurs : rien de ce qu'elle dit n'est cru sur parole. Aucun
//! fichier ne sort du dossier d'arrivée, les liens sont laissés de côté, la mémoire de l'appareil
//! n'est jamais remplie, et une archive abîmée donne un message, pas un arrêt de Reflow.

use crate::zip;
use crate::zlib::Gonfleur;
use std::cell::Cell;
use std::ffi::{c_char, c_int, CString, OsStr};
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufReader, ErrorKind, Read, Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const BLOC: usize = 512;
/// Le plus long qu'un nom ou un en-tête étendu puisse être.
const ENTETE: u64 = 1 << 20;
/// La place qui doit rester libre sur l'appareil.
const RESERVE: u64 = 200 << 20;
/// Tous les combien d'octets écrits on la vérifie.
const PAS: u64 = 16 << 20;

const ABIMEE: &str = "l'archive est abîmée";

// ---- Où en est un travail ----

#[derive(Clone, Copy, Default)]
pub struct Avance {
    /// De 0 à 1.
    pub part: f32,
    pub fichiers: u32,
    pub octets: u64,
}

/// Reçoit l'avancement ; rend false pour arrêter.
pub type Dire<'a> = &'a dyn Fn(Avance) -> bool;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Bilan {
    pub fichiers: u32,
    pub octets: u64,
    /// Les liens, que Reflow ne crée ni ne suit.
    pub laisses: u32,
}

pub struct Compte<'a> {
    dire: Dire<'a>,
    pub total: Cell<u64>,
    pub fait: Cell<u64>,
    pub fichiers: Cell<u32>,
    pub octets: Cell<u64>,
    /// Écrit depuis la dernière fois qu'on a regardé la place.
    depuis: Cell<u64>,
}

impl<'a> Compte<'a> {
    pub fn new(dire: Dire<'a>) -> Compte<'a> {
        Compte { dire, total: Cell::new(0), fait: Cell::new(0), fichiers: Cell::new(0), octets: Cell::new(0), depuis: Cell::new(0) }
    }

    pub fn pas(&self) -> io::Result<()> {
        let part = match self.total.get() {
            0 => 0.0,
            t => (self.fait.get() as f64 / t as f64).min(1.0) as f32,
        };
        if (self.dire)(Avance { part, fichiers: self.fichiers.get(), octets: self.octets.get() }) {
            Ok(())
        } else {
            Err(io::Error::other("arrêté"))
        }
    }

    /// À dire pour chaque écriture près de `p` : échoue avant que l'appareil ne soit plein.
    pub fn place(&self, p: &Path, ecrit: u64) -> io::Result<()> {
        self.depuis.set(self.depuis.get() + ecrit);
        if self.depuis.get() < PAS {
            return Ok(());
        }
        self.depuis.set(0);
        match place_libre(p) {
            Some(l) if l < RESERVE => Err(io::Error::other(format!("il n'y a plus assez de place : {} Mo doivent rester libres", RESERVE >> 20))),
            _ => Ok(()),
        }
    }

    pub fn bilan(&self, laisses: u32) -> Bilan {
        Bilan { fichiers: self.fichiers.get(), octets: self.octets.get(), laisses }
    }
}

/// Le fichier de l'archive, dont on compte ce qui est lu.
pub struct Compteur<'a> {
    f: File,
    compte: &'a Compte<'a>,
}

impl Read for Compteur<'_> {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        let n = self.f.read(b)?;
        self.compte.fait.set(self.compte.fait.get() + n as u64);
        self.compte.pas()?;
        Ok(n)
    }
}

impl Seek for Compteur<'_> {
    fn seek(&mut self, p: SeekFrom) -> io::Result<u64> {
        self.f.seek(p)
    }
}

extern "C" {
    fn statvfs(chemin: *const c_char, v: *mut u64) -> c_int;
}

fn place_libre(p: &Path) -> Option<u64> {
    let c = CString::new(p.as_os_str().as_encoded_bytes()).ok()?;
    // struct statvfs : f_bsize, f_frsize, f_blocks, f_bfree, f_bavail… en 64 bits
    let mut v = [0u64; 32];
    (unsafe { statvfs(c.as_ptr(), v.as_mut_ptr()) } == 0).then(|| v[4].saturating_mul(v[1]))
}

/// Échoue s'il n'y a pas la place d'écrire tant d'octets là.
fn verifier_place(p: &Path, besoin: u64) -> Result<(), String> {
    let besoin = besoin.saturating_add(RESERVE);
    match place_libre(p).filter(|l| *l < besoin) {
        Some(l) => Err(format!("il n'y a pas assez de place : {} Mo libres, {} Mo nécessaires", l >> 20, besoin >> 20)),
        None => Ok(()),
    }
}

/// Une erreur du système, en français.
pub fn expliquer(e: io::Error) -> String {
    match e.kind() {
        ErrorKind::UnexpectedEof => "l'archive est incomplète".into(),
        ErrorKind::NotFound => "il n'existe pas".into(),
        ErrorKind::PermissionDenied => "Android refuse l'accès".into(),
        ErrorKind::AlreadyExists => "ce nom est déjà pris".into(),
        ErrorKind::StorageFull => "il n'y a plus de place".into(),
        _ => e.to_string(),
    }
}

// ---- Ce que contient une archive ----

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Genre {
    Fichier,
    Dossier,
    /// Un lien ou un fichier spécial.
    Autre,
}

pub struct Entree {
    pub nom: String,
    pub taille: u64,
    pub genre: Genre,
    pub date: Option<SystemTime>,
}

/// Un nom en UTF-8 ; sinon, chaque octet pour un caractère, comme autrefois.
fn texte(b: &[u8]) -> String {
    String::from_utf8(b.to_vec()).unwrap_or_else(|_| b.iter().map(|c| *c as char).collect())
}

fn champ(b: &[u8]) -> &[u8] {
    &b[..b.iter().position(|c| *c == 0).unwrap_or(b.len())]
}

/// Un nombre écrit en octal, ou en binaire quand il est trop grand pour son champ.
fn nombre(b: &[u8]) -> Option<u64> {
    if b[0] == 0x80 {
        return Some(b[1..].iter().fold(0u64, |n, c| n << 8 | *c as u64));
    }
    let s = std::str::from_utf8(champ(b)).ok()?.trim();
    if s.is_empty() { Some(0) } else { u64::from_str_radix(s, 8).ok() }
}

fn instant(secondes: f64) -> Option<SystemTime> {
    Duration::try_from_secs_f64(secondes).ok().and_then(|d| UNIX_EPOCH.checked_add(d))
}

/// Ce qu'un en-tête étendu (pax) dit du fichier suivant.
#[derive(Default)]
struct Pax {
    nom: Option<String>,
    taille: Option<u64>,
    date: Option<SystemTime>,
    creux: bool,
}

impl Pax {
    /// Des lignes `longueur clé=valeur`, où la longueur compte toute la ligne.
    fn lire(mut v: &[u8]) -> Pax {
        let mut p = Pax::default();
        while let Some(e) = v.iter().position(|c| *c == b' ') {
            let n: usize = std::str::from_utf8(&v[..e]).ok().and_then(|n| n.parse().ok()).unwrap_or(0);
            if n < e + 2 || n > v.len() {
                break;
            }
            let ligne = &v[e + 1..n - 1];
            v = &v[n..];
            let Some(i) = ligne.iter().position(|c| *c == b'=') else { continue };
            let (cle, valeur) = (&ligne[..i], texte(&ligne[i + 1..]));
            if cle == b"path" {
                p.nom = Some(valeur);
            } else if cle == b"size" {
                p.taille = valeur.parse().ok();
            } else if cle == b"mtime" {
                p.date = valeur.parse().ok().and_then(instant);
            } else if cle.starts_with(b"GNU.sparse") {
                p.creux = true;
            }
        }
        p
    }
}

fn remplissage(taille: u64) -> u64 {
    (BLOC as u64 - taille % BLOC as u64) % BLOC as u64
}

/// Saute `n` octets, qui doivent y être.
fn passer(f: &mut dyn Read, n: u64) -> io::Result<()> {
    if io::copy(&mut (&mut *f).take(n), &mut io::sink())? < n {
        return Err(ErrorKind::UnexpectedEof.into());
    }
    Ok(())
}

/// L'entrée suivante d'un tar, ou rien à la fin. Son contenu reste à lire.
fn entree(f: &mut dyn Read, premiere: bool) -> Result<Option<Entree>, String> {
    let faux = || if premiere { "ce n'est pas une archive zip, tar ou tar.gz" } else { ABIMEE }.to_string();
    let (mut long, mut pax) = (None, Pax::default());
    loop {
        let mut b = [0u8; BLOC];
        f.read_exact(&mut b).map_err(|e| if premiere && e.kind() == ErrorKind::UnexpectedEof { faux() } else { expliquer(e) })?;
        if b.iter().all(|c| *c == 0) {
            return Ok(None);
        }
        // La somme de contrôle, calculée avec son propre champ rempli d'espaces
        let somme: u64 = b.iter().enumerate().map(|(i, c)| if (148..156).contains(&i) { 32 } else { *c as u64 }).sum();
        if nombre(&b[148..156]) != Some(somme) {
            return Err(faux());
        }
        let (taille, genre) = (nombre(&b[124..136]), b[156]);
        // Un nom trop long pour son champ, ou un en-tête étendu : ils parlent du fichier suivant
        if matches!(genre, b'L' | b'K' | b'x' | b'g') {
            let n = taille.filter(|n| *n <= ENTETE).ok_or(ABIMEE)?;
            let mut v = vec![0; n as usize];
            f.read_exact(&mut v).map_err(expliquer)?;
            passer(f, remplissage(n)).map_err(expliquer)?;
            match genre {
                b'L' => long = Some(texte(champ(&v))),
                b'x' => pax = Pax::lire(&v),
                _ => {}
            }
            continue;
        }
        let court = || {
            let (nom, prefixe) = (texte(champ(&b[..100])), texte(champ(&b[345..500])));
            // Les tar de GNU rangent autre chose à cette place
            if prefixe.is_empty() || &b[257..263] != b"ustar\0" { nom } else { format!("{prefixe}/{nom}") }
        };
        let nom = pax.nom.or(long).unwrap_or_else(court);
        if genre == b'S' || pax.creux {
            return Err(format!("« {nom} » est un fichier à trous, que Reflow ne sait pas lire"));
        }
        let genre = match genre {
            b'0' | b'7' | 0 if nom.ends_with('/') => Genre::Dossier,
            b'0' | b'7' | 0 => Genre::Fichier,
            b'5' => Genre::Dossier,
            b'1' | b'2' | b'3' | b'4' | b'6' => Genre::Autre,
            t => return Err(format!("« {nom} » est d'un type inconnu, « {} »", t.escape_ascii())),
        };
        let taille = if genre == Genre::Fichier { pax.taille.or(taille).ok_or(ABIMEE)? } else { 0 };
        let date = pax.date.or_else(|| nombre(&b[136..148]).and_then(|s| instant(s as f64)));
        return Ok(Some(Entree { nom, taille, genre, date }));
    }
}

type Voir<'a> = &'a mut dyn FnMut(&Entree, &mut dyn Read) -> Result<(), String>;

/// Montre chaque entrée d'un tar et son contenu, que l'on peut ne pas lire.
fn parcourir(f: &mut dyn Read, voir: Voir) -> Result<(), String> {
    let mut premiere = true;
    while let Some(e) = entree(f, premiere)? {
        premiere = false;
        let mut contenu = (&mut *f).take(e.taille);
        voir(&e, &mut contenu)?;
        let reste = contenu.limit();
        passer(f, reste).and_then(|_| passer(f, remplissage(e.taille))).map_err(expliquer)?;
    }
    // Du remplissage : le lire fait vérifier la somme de contrôle d'une archive compressée
    io::copy(f, &mut io::sink()).map_err(expliquer)?;
    Ok(())
}

enum Ouverte<'a> {
    Tar(Box<dyn Read + 'a>),
    Zip(BufReader<Compteur<'a>>),
}

/// Reconnaît l'archive à son début, pas à son nom.
fn ouvrir<'a>(archive: &Path, compte: &'a Compte<'a>) -> Result<(Ouverte<'a>, u64), String> {
    let mut f = File::open(archive).map_err(expliquer)?;
    let taille = f.metadata().map_err(expliquer)?.len();
    compte.total.set(taille);
    let mut debut = Vec::new();
    (&mut f).take(4).read_to_end(&mut debut).map_err(expliquer)?;
    f.rewind().map_err(expliquer)?;
    let f = Compteur { f, compte };
    let ouverte = if debut.starts_with(&[0x1f, 0x8b]) {
        Ouverte::Tar(Box::new(BufReader::new(Gonfleur::new(f, true).map_err(expliquer)?)))
    } else if debut == b"PK\x03\x04" || debut == b"PK\x05\x06" {
        Ouverte::Zip(BufReader::with_capacity(1 << 15, f))
    } else {
        Ouverte::Tar(Box::new(BufReader::with_capacity(1 << 20, f)))
    };
    Ok((ouverte, taille))
}

/// Le contenu du premier fichier d'un tar, s'il s'appelle `nom` (sa version).
pub fn premier(archive: &Path, nom: &str) -> Result<String, String> {
    let continuer = |_: Avance| true;
    let compte = Compte::new(&continuer);
    if let (Ouverte::Tar(mut f), _) = ouvrir(archive, &compte)? {
        if let Some(e) = entree(&mut *f, true)?.filter(|e| e.nom == nom && e.taille < 65536) {
            let mut v = vec![0; e.taille as usize];
            f.read_exact(&mut v).map_err(expliquer)?;
            return Ok(texte(&v));
        }
    }
    Err(format!("elle ne commence pas par {nom}"))
}

/// Donne à `voir` la taille et le nom de tout ce que contient l'archive ; le nom d'un dossier
/// finit par `/`.
pub fn lister(archive: &Path, voir: &mut dyn FnMut(u64, &str), dire: Dire) -> Result<Bilan, String> {
    let compte = Compte::new(dire);
    let mut laisses = 0;
    let mut noter = |e: &Entree| match e.genre {
        Genre::Autre => laisses += 1,
        Genre::Dossier => voir(0, &format!("{}/", e.nom.trim_end_matches('/'))),
        Genre::Fichier => {
            compte.fichiers.set(compte.fichiers.get() + 1);
            compte.octets.set(compte.octets.get().saturating_add(e.taille));
            voir(e.taille, &e.nom)
        }
    };
    match ouvrir(archive, &compte)? {
        (Ouverte::Tar(mut f), _) => parcourir(&mut *f, &mut |e, _| {
            noter(e);
            Ok(())
        })?,
        (Ouverte::Zip(mut f), taille) => zip::annuaire(&mut f, taille)?.iter().for_each(|c| noter(&c.entree)),
    }
    Ok(compte.bilan(laisses))
}

/// Le chemin que dit une archive, s'il reste dans le dossier où on la déplie.
fn chemin(nom: &str) -> Result<PathBuf, String> {
    let mut r = PathBuf::new();
    for c in Path::new(nom).components() {
        match c {
            Component::Normal(n) => r.push(n),
            Component::CurDir => {}
            _ => return Err(format!("« {nom} » sortirait du dossier : l'archive est refusée")),
        }
    }
    Ok(r)
}

/// Un fichier neuf. Deux noms peuvent se confondre sur l'appareil, qui ne distingue pas toujours
/// les majuscules : le second prend un numéro, aucun n'est perdu.
fn neuf(p: &Path) -> io::Result<File> {
    let mut n = 1;
    loop {
        let ici = if n == 1 {
            p.to_path_buf()
        } else {
            let fin = p.extension().map_or(String::new(), |e| format!(".{}", e.to_string_lossy()));
            p.with_file_name(format!("{} ({n}){fin}", p.file_stem().unwrap_or_default().to_string_lossy()))
        };
        match OpenOptions::new().write(true).create_new(true).open(ici) {
            Err(e) if e.kind() == ErrorKind::AlreadyExists && n < 1000 => n += 1,
            r => return r,
        }
    }
}

/// Écrit une entrée dans `vers`.
fn poser(e: &Entree, contenu: &mut dyn Read, vers: &Path, compte: &Compte, tampon: &mut [u8]) -> Result<(), String> {
    let rate = |x: io::Error| format!("« {} » : {}", e.nom, expliquer(x));
    compte.pas().map_err(rate)?;
    let relatif = chemin(&e.nom)?;
    let but = vers.join(&relatif);
    // Un fichier vide prend de la place lui aussi
    compte.place(vers, 1 << 16).map_err(rate)?;
    if e.genre == Genre::Dossier {
        return fs::create_dir_all(&but).map_err(rate);
    }
    if relatif.as_os_str().is_empty() {
        return Err(ABIMEE.into());
    }
    if let Some(p) = but.parent() {
        fs::create_dir_all(p).map_err(rate)?;
    }
    let mut f = neuf(&but).map_err(rate)?;
    let mut ecrits = 0;
    loop {
        let n = contenu.read(tampon).map_err(rate)?;
        if n == 0 {
            break;
        }
        f.write_all(&tampon[..n]).map_err(rate)?;
        ecrits += n as u64;
        compte.octets.set(compte.octets.get() + n as u64);
        compte.place(vers, n as u64).and_then(|_| compte.pas()).map_err(rate)?;
    }
    if ecrits != e.taille {
        return Err(rate(ErrorKind::UnexpectedEof.into()));
    }
    if let Some(d) = e.date {
        let _ = f.set_modified(d);
    }
    compte.fichiers.set(compte.fichiers.get() + 1);
    Ok(())
}

/// Déplie `archive` dans le dossier `vers`, créé au besoin. Une erreur y laisse ce qui était déjà
/// écrit : à l'appelant de l'effacer.
pub fn deplier(archive: &Path, vers: &Path, dire: Dire) -> Result<Bilan, String> {
    let compte = Compte::new(dire);
    let mut tampon = vec![0u8; 1 << 18];
    let mut laisses = 0;
    fs::create_dir_all(vers).map_err(expliquer)?;
    match ouvrir(archive, &compte)? {
        (Ouverte::Tar(mut f), _) => parcourir(&mut *f, &mut |e, contenu| {
            if e.genre == Genre::Autre {
                laisses += 1;
                return Ok(());
            }
            poser(e, contenu, vers, &compte, &mut tampon)
        })?,
        (Ouverte::Zip(mut f), taille) => {
            let fiches = zip::annuaire(&mut f, taille)?;
            verifier_place(vers, fiches.iter().fold(0, |n, c| n.saturating_add(c.entree.taille)))?;
            for c in &fiches {
                match c.entree.genre {
                    Genre::Autre => laisses += 1,
                    Genre::Dossier => poser(&c.entree, &mut io::empty(), vers, &compte, &mut tampon)?,
                    Genre::Fichier => poser(&c.entree, &mut zip::contenu(&mut f, c)?, vers, &compte, &mut tampon)?,
                }
            }
        }
    }
    Ok(compte.bilan(laisses))
}

/// Le nom d'une archive sans sa fin : `photos` pour `photos.tar.gz`.
fn base(archive: &Path) -> String {
    let nom = archive.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let fin = [".tar.gz", ".tgz", ".tar", ".zip"].iter().find(|f| nom.to_ascii_lowercase().ends_with(*f)).map_or(0, |f| f.len());
    nom[..nom.len() - fin].to_string()
}

/// Met le dossier déplié à sa place. Si l'archive ne contient qu'un dossier de son propre nom, c'est
/// lui qui y va : pas de dossier `photos` dans un dossier `photos`.
fn placer(partiel: &Path, dossier: &Path, base: &str) -> io::Result<()> {
    let mut l = fs::read_dir(partiel)?;
    let seul = match (l.next(), l.next()) {
        (Some(Ok(e)), None) if e.file_name() == OsStr::new(base) && e.file_type()?.is_dir() => Some(e.path()),
        _ => None,
    };
    if fs::symlink_metadata(dossier).is_ok() {
        return Err(ErrorKind::AlreadyExists.into());
    }
    match seul {
        Some(p) => {
            fs::rename(p, dossier)?;
            let _ = fs::remove_dir(partiel);
            Ok(())
        }
        None => fs::rename(partiel, dossier),
    }
}

/// Déplie `archive` dans un dossier neuf. Il ne prend son nom qu'à la fin : avant, il s'appelle
/// `….partiel`, et il est effacé si le travail échoue ou s'arrête.
pub fn extraire(archive: &Path, dossier: &Path, dire: Dire) -> Result<Bilan, String> {
    if fs::symlink_metadata(dossier).is_ok() {
        return Err(expliquer(ErrorKind::AlreadyExists.into()));
    }
    let nom = dossier.file_name().ok_or("ce n'est pas le chemin d'un dossier")?.to_string_lossy();
    let mut n = 1;
    let partiel = loop {
        let p = dossier.with_file_name(if n == 1 { format!("{nom}.partiel") } else { format!("{nom}.partiel {n}") });
        match fs::create_dir(&p) {
            Ok(()) => break p,
            Err(e) if e.kind() == ErrorKind::AlreadyExists && n < 1000 => n += 1,
            Err(e) => return Err(expliquer(e)),
        }
    };
    let r = deplier(archive, &partiel, dire).and_then(|b| placer(&partiel, dossier, &base(archive)).map(|_| b).map_err(expliquer));
    if r.is_err() {
        let _ = fs::remove_dir_all(&partiel);
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOUT: Dire = &|_| true;

    fn bloc(nom: &str, genre: u8, contenu: &[u8]) -> Vec<u8> {
        let mut b = vec![0u8; BLOC];
        b[..nom.len()].copy_from_slice(nom.as_bytes());
        b[124..135].copy_from_slice(format!("{:011o}", contenu.len()).as_bytes());
        b[156] = genre;
        b[148..156].fill(b' ');
        let somme: u32 = b.iter().map(|c| *c as u32).sum();
        b[148..155].copy_from_slice(format!("{somme:06o}\0").as_bytes());
        b.extend_from_slice(contenu);
        b.resize(b.len().next_multiple_of(BLOC), 0);
        b
    }

    fn essai(nom: &str, blocs: &[Vec<u8>]) -> (PathBuf, PathBuf) {
        let d = std::env::temp_dir().join(format!("reflow-archive-{nom}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        let mut t = blocs.concat();
        t.resize(t.len() + 2 * BLOC, 0);
        fs::write(d.join("a.tar"), t).unwrap();
        (d.join("a.tar"), d.join("vers"))
    }

    #[test]
    fn une_archive_se_deplie() {
        let long = vec![7u8; 1300];
        let (a, v) = essai("bonne", &[bloc("version.txt", b'0', b"1"), bloc("lib/", b'5', b""), bloc("lib/x/long.so", b'0', &long), bloc("lien", b'2', b"")]);
        assert_eq!(premier(&a, "version.txt").unwrap(), "1");
        assert_eq!(deplier(&a, &v, TOUT).unwrap(), Bilan { fichiers: 2, octets: 1301, laisses: 1 });
        assert_eq!(fs::read(v.join("lib/x/long.so")).unwrap(), long);
        fs::remove_dir_all(a.parent().unwrap()).unwrap();
    }

    #[test]
    fn un_nom_long_et_un_en_tete_etendu() {
        let nom = format!("{}/é.txt", "d".repeat(150));
        let ligne = |cle: &str, v: &str| (1..).map(|n| format!("{n} {cle}={v}\n")).find(|l| l.split(' ').next().unwrap().parse() == Ok(l.len())).unwrap();
        let (a, v) = essai("longs", &[bloc("././@LongLink", b'L', format!("{nom}\0").as_bytes()), bloc("court", b'0', b"un"), bloc("pax", b'x', ligne("path", "vrai nom.txt").as_bytes()), bloc("faux", b'0', b"deux")]);
        deplier(&a, &v, TOUT).unwrap();
        assert_eq!(fs::read(v.join(nom)).unwrap(), b"un");
        assert_eq!(fs::read(v.join("vrai nom.txt")).unwrap(), b"deux");
        fs::remove_dir_all(a.parent().unwrap()).unwrap();
    }

    #[test]
    fn une_archive_ne_sort_pas_de_son_dossier() {
        for nom in ["../dehors", "/absolu", "a/../../b"] {
            let (a, v) = essai("mauvaise", &[bloc(nom, b'0', b"")]);
            assert!(extraire(&a, &v, TOUT).unwrap_err().contains("refusée"), "{nom}");
            assert_eq!(fs::read_dir(a.parent().unwrap()).unwrap().count(), 1, "rien ne reste");
            fs::remove_dir_all(a.parent().unwrap()).unwrap();
        }
    }

    #[test]
    fn une_archive_coupee_est_refusee() {
        let (a, v) = essai("coupee", &[bloc("gros", b'0', &[1u8; 5000])]);
        let t = fs::read(&a).unwrap();
        fs::write(&a, &t[..2000]).unwrap();
        assert!(deplier(&a, &v, TOUT).unwrap_err().contains("incomplète"));
        fs::remove_dir_all(a.parent().unwrap()).unwrap();
    }

    #[test]
    fn un_zip_revient_comme_il_etait() {
        let (a, v) = essai("zip", &[]);
        let d = a.parent().unwrap();
        let p = d.join("été");
        fs::create_dir_all(p.join("vide")).unwrap();
        let gros: Vec<u8> = (0..700_000u32).map(|i| (i / 7) as u8).collect();
        fs::write(p.join("gros.txt"), &gros).unwrap();
        fs::write(p.join("rien.txt"), "").unwrap();
        let z = d.join("été.zip");
        assert_eq!(zip::creer(&p, &z, TOUT).unwrap().fichiers, 2);
        assert!(fs::metadata(&z).unwrap().len() < 100_000);
        assert!(zip::creer(&p, &z, TOUT).is_err(), "rien n'est écrasé");
        let mut noms = Vec::new();
        lister(&z, &mut |t, n| noms.push((t, n.to_string())), TOUT).unwrap();
        assert_eq!(noms, [(0, "été/".to_string()), (700_000, "été/gros.txt".into()), (0, "été/rien.txt".into()), (0, "été/vide/".into())]);
        // Le dossier de même nom ne se répète pas
        extraire(&z, &v, TOUT).unwrap();
        assert_eq!(fs::read(v.join("gros.txt")).unwrap(), gros);
        assert!(v.join("vide").is_dir() && v.join("rien.txt").is_file());
        // Un seul octet changé se voit
        let mut t = fs::read(&z).unwrap();
        t[200] ^= 1;
        fs::write(&z, t).unwrap();
        assert!(extraire(&z, &d.join("autre"), TOUT).is_err() && !d.join("autre.partiel").exists());
        fs::remove_dir_all(d).unwrap();
    }
}
