//! Les fichiers `.zip` : en lire le sommaire et le contenu, en créer. Au-delà de 4 Go ou de 65 535
//! fichiers, le format dit « zip64 ». Les archives chiffrées ne se lisent pas.

use crate::archive::{expliquer, Bilan, Compte, Dire, Entree, Genre};
use crate::zlib::{somme, Degonfleur, Gonfleur};
use std::ffi::c_char;
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufReader, ErrorKind, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const ABIME: &str = "l'archive est abîmée";
/// Le plus gros sommaire accepté.
const SOMMAIRE: u64 = 256 << 20;
/// Les noms sont en UTF-8.
const UTF8: u16 = 0x0800;
/// Une valeur écrite ailleurs, en 64 bits.
const PLEIN: u32 = u32::MAX;
/// À partir de cette taille, un fichier est écrit en zip64 : compressé, il peut un peu grossir.
const GRAND: u64 = 0xf000_0000;
/// Déjà compressés : les reprendre coûterait du temps sans rien gagner.
const SERRES: [&str; 28] = [
    "jpg", "jpeg", "png", "gif", "webp", "heic", "avif", "mp4", "mkv", "webm", "mov", "mp3", "m4a", "aac", "ogg", "opus", "flac", "zip", "gz", "tgz", "xz", "zst", "bz2", "7z", "rar", "apk", "jar", "epub",
];
/// Les caractères 128 à 255 des anciens zip.
const CP437: &str = "ÇüéâäàåçêëèïîìÄÅÉæÆôöòûùÿÖÜ¢£¥₧ƒáíóúñÑªº¿⌐¬½¼¡«»░▒▓│┤╡╢╖╕╣║╗╝╜╛┐└┴┬├─┼╞╟╚╔╩╦╠═╬╧╨╤╥╙╘╒╓╫╪┘┌█▄▌▐▀αßΓπΣσµτΦΘΩδ∞φε∩≡±≥≤⌠⌡÷≈°∙·√ⁿ²■\u{a0}";

// ---- L'heure, que les zip écrivent en heure locale ----

#[repr(C)]
struct Tm {
    sec: i32,
    min: i32,
    heure: i32,
    jour: i32,
    mois: i32,
    annee: i32,
    semaine: i32,
    an: i32,
    ete: i32,
    decalage: i64,
    zone: *const c_char,
}

extern "C" {
    fn localtime_r(t: *const i64, tm: *mut Tm) -> *mut Tm;
    fn mktime(tm: *mut Tm) -> i64;
}

fn tm() -> Tm {
    Tm { sec: 0, min: 0, heure: 0, jour: 1, mois: 0, annee: 0, semaine: 0, an: 0, ete: -1, decalage: 0, zone: std::ptr::null() }
}

fn instant(secondes: i64) -> Option<SystemTime> {
    u64::try_from(secondes).ok().and_then(|s| UNIX_EPOCH.checked_add(Duration::from_secs(s)))
}

fn lire_date(jour: u32, heure: u32) -> Option<SystemTime> {
    let (sec, min, h) = (heure % 32 * 2, heure >> 5 & 63, heure >> 11);
    let mut t = Tm { sec: sec as i32, min: min as i32, heure: h as i32, jour: (jour & 31) as i32, mois: (jour >> 5 & 15) as i32 - 1, annee: (jour >> 9) as i32 + 80, ..tm() };
    instant(unsafe { mktime(&mut t) })
}

fn secondes(t: Option<SystemTime>) -> Option<i64> {
    t?.duration_since(UNIX_EPOCH).ok().map(|d| d.as_secs() as i64)
}

/// Le jour et l'heure, sur 16 bits chacun ; le format ne commence qu'en 1980.
fn ecrire_date(t: Option<SystemTime>) -> (u16, u16) {
    let mut m = tm();
    let lu = secondes(t).is_some_and(|s| !unsafe { localtime_r(&s, &mut m) }.is_null());
    if !lu || !(80..208).contains(&m.annee) {
        return (0x21, 0);
    }
    (((m.annee - 80) << 9 | (m.mois + 1) << 5 | m.jour) as u16, (m.heure << 11 | m.min << 5 | m.sec / 2) as u16)
}

// ---- Lire ----

/// Un nombre du fichier, petit bout d'abord ; 0 s'il n'y est pas.
fn lire(b: &[u8], ou: usize, octets: usize) -> u64 {
    b.get(ou..ou + octets).map_or(0, |b| b.iter().rev().fold(0, |n, c| n << 8 | *c as u64))
}

/// Une ligne du sommaire.
pub struct Fiche {
    pub entree: Entree,
    chiffre: bool,
    methode: u64,
    crc: u32,
    comprime: u64,
    /// Où est le fichier dans l'archive.
    ou: u64,
}

fn nommer(b: &[u8], utf8: bool) -> String {
    let nom = match String::from_utf8(b.to_vec()) {
        Ok(n) => n,
        Err(_) if utf8 => String::from_utf8_lossy(b).into_owned(),
        Err(_) => b.iter().map(|c| if *c < 128 { *c as char } else { CP437.chars().nth(*c as usize - 128).unwrap_or('_') }).collect(),
    };
    // D'anciens programmes de Windows séparent les dossiers à leur façon
    if nom.contains('/') { nom } else { nom.replace('\\', "/") }
}

fn lire_a(f: &mut BufReader<impl Read + Seek>, ou: u64, combien: u64) -> io::Result<Vec<u8>> {
    f.seek(SeekFrom::Start(ou))?;
    let mut v = vec![0; combien as usize];
    f.read_exact(&mut v)?;
    Ok(v)
}

/// Le sommaire, rangé à la fin de l'archive. `longueur` : la taille du fichier.
pub fn annuaire(f: &mut BufReader<impl Read + Seek>, longueur: u64) -> Result<Vec<Fiche>, String> {
    // La fin : 22 octets, puis un commentaire de 65 535 au plus
    let n = longueur.min(22 + 65535);
    let fin = lire_a(f, longueur - n, n).map_err(expliquer)?;
    let i = (0..(fin.len() + 1).saturating_sub(22)).rev().find(|i| fin[*i..].starts_with(b"PK\x05\x06") && i + 22 + lire(&fin, i + 20, 2) as usize <= fin.len());
    let i = i.ok_or("l'archive est incomplète")?;
    let (mut taille, mut ou) = (lire(&fin, i + 12, 4), lire(&fin, i + 16, 4));
    if lire(&fin, i + 10, 2) == 0xffff || taille == PLEIN as u64 || ou == PLEIN as u64 {
        if let Some(j) = i.checked_sub(20).filter(|j| fin[*j..].starts_with(b"PK\x06\x07")) {
            let ici = lire(&fin, j + 8, 8);
            if ici.checked_add(56).is_none_or(|e| e > longueur) {
                return Err(ABIME.into());
            }
            let b = lire_a(f, ici, 56).map_err(expliquer)?;
            if !b.starts_with(b"PK\x06\x06") {
                return Err(ABIME.into());
            }
            (taille, ou) = (lire(&b, 40, 8), lire(&b, 48, 8));
        }
    }
    if taille > SOMMAIRE || ou.checked_add(taille).is_none_or(|e| e > longueur) {
        return Err(ABIME.into());
    }
    let b = lire_a(f, ou, taille).map_err(expliquer)?;
    let (mut r, mut i) = (Vec::new(), 0);
    while i < b.len() {
        let c = &b[i..];
        let (nom, plus, mot) = (lire(c, 28, 2) as usize, lire(c, 30, 2) as usize, lire(c, 32, 2) as usize);
        let n = 46 + nom + plus + mot;
        if !c.starts_with(b"PK\x01\x02") || n > c.len() {
            return Err(ABIME.into());
        }
        i += n;
        let (createur, drapeaux) = (lire(c, 4, 2) >> 8, lire(c, 8, 2) as u16);
        let (mut comprime, mut taille, mut ou) = (lire(c, 20, 4), lire(c, 24, 4), lire(c, 42, 4));
        let mut date = None;
        let mut x = &c[46 + nom..46 + nom + plus];
        while x.len() >= 4 {
            let (genre, n) = (lire(x, 0, 2), (lire(x, 2, 2) as usize).min(x.len() - 4));
            let d = &x[4..4 + n];
            x = &x[4 + n..];
            if genre == 1 {
                // Seulement ce qui ne tenait pas, dans cet ordre
                let mut k = 0;
                for v in [&mut taille, &mut comprime, &mut ou].into_iter().filter(|v| **v == PLEIN as u64) {
                    *v = lire(d, k, 8);
                    k += 8;
                }
            } else if genre == 0x5455 && d.len() >= 5 && d[0] & 1 == 1 {
                date = instant(lire(d, 1, 4) as u32 as i32 as i64);
            }
        }
        let nom = nommer(&c[46..46 + nom], drapeaux & UTF8 != 0);
        // Sous Unix, le genre du fichier est dans ses droits
        let droits = if createur == 3 { lire(c, 38, 4) >> 28 } else { 0 };
        let genre = match droits {
            _ if nom.ends_with('/') => Genre::Dossier,
            0 | 8 => Genre::Fichier,
            4 => Genre::Dossier,
            _ => Genre::Autre,
        };
        let date = date.or_else(|| lire_date(lire(c, 14, 2) as u32, lire(c, 12, 2) as u32));
        r.push(Fiche { entree: Entree { nom, taille, genre, date }, chiffre: drapeaux & 1 != 0, methode: lire(c, 10, 2), crc: lire(c, 16, 4) as u32, comprime, ou });
    }
    Ok(r)
}

/// Le contenu d'un fichier : pas un octet de plus que promis, et la somme de contrôle à la fin.
pub struct Contenu<'a> {
    r: Box<dyn Read + 'a>,
    reste: u64,
    crc: u32,
    attendu: u32,
}

impl Read for Contenu<'_> {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        let k = (b.len() as u64).min(self.reste) as usize;
        let n = if k == 0 { 0 } else { self.r.read(&mut b[..k])? };
        if n == 0 && !b.is_empty() {
            if self.reste > 0 {
                return Err(ErrorKind::UnexpectedEof.into());
            }
            if self.crc != self.attendu {
                return Err(io::Error::other(ABIME));
            }
        }
        self.crc = somme(self.crc, &b[..n])?;
        self.reste -= n as u64;
        Ok(n)
    }
}

pub fn contenu<'a>(f: &'a mut BufReader<impl Read + Seek>, c: &Fiche) -> Result<Contenu<'a>, String> {
    let nom = &c.entree.nom;
    if c.chiffre {
        return Err("l'archive est protégée par un mot de passe".into());
    }
    let mut b = [0u8; 30];
    // Les fichiers se suivent : avancer de peu garde ce qui est déjà lu
    let ici = f.stream_position().map_err(expliquer)?;
    f.seek_relative((c.ou as i64).wrapping_sub(ici as i64)).and_then(|_| f.read_exact(&mut b)).map_err(expliquer)?;
    if !b.starts_with(b"PK\x03\x04") {
        return Err(ABIME.into());
    }
    f.seek_relative((lire(&b, 26, 2) + lire(&b, 28, 2)) as i64).map_err(expliquer)?;
    let brut = f.take(c.comprime);
    let r: Box<dyn Read + 'a> = match c.methode {
        0 => Box::new(brut),
        8 => Box::new(Gonfleur::new(brut, false).map_err(expliquer)?),
        m => return Err(format!("« {nom} » est compressé d'une façon que Reflow ne connaît pas (n° {m})")),
    };
    Ok(Contenu { r, reste: c.entree.taille, crc: 0, attendu: c.crc })
}

// ---- Écrire ----

struct Piece {
    chemin: PathBuf,
    nom: String,
    taille: u64,
    date: Option<SystemTime>,
    dossier: bool,
}

/// Tout ce qu'il y a à prendre, les dossiers avant ce qu'ils contiennent.
fn inventaire(p: &Path, nom: String, l: &mut Vec<Piece>, laisses: &mut u32, compte: &Compte) -> Result<(), String> {
    let rate = |e: io::Error| format!("« {nom} » : {}", expliquer(e));
    compte.pas().map_err(rate)?;
    let m = fs::symlink_metadata(p).map_err(rate)?;
    let date = m.modified().ok();
    if m.is_dir() {
        l.push(Piece { chemin: p.into(), nom: format!("{nom}/"), taille: 0, date, dossier: true });
        let mut dedans = fs::read_dir(p).and_then(|d| d.collect::<io::Result<Vec<_>>>()).map_err(rate)?;
        dedans.sort_by_key(|e| e.file_name());
        for e in dedans {
            inventaire(&e.path(), format!("{nom}/{}", e.file_name().to_string_lossy()), l, laisses, compte)?;
        }
    } else if m.is_file() {
        l.push(Piece { chemin: p.into(), nom, taille: m.len(), date, dossier: false });
    } else {
        *laisses += 1;
    }
    Ok(())
}

fn ajouter(v: &mut Vec<u8>, nombres: &[(u64, usize)]) {
    nombres.iter().for_each(|(n, octets)| v.extend_from_slice(&n.to_le_bytes()[..*octets]));
}

/// La date en temps universel, que l'heure locale ne dit pas.
fn universel(date: Option<SystemTime>) -> Vec<u8> {
    let mut v = Vec::new();
    if let Some(s) = secondes(date).and_then(|s| i32::try_from(s).ok()) {
        ajouter(&mut v, &[(0x5455, 2), (5, 2), (1, 1), (s as u64, 4)]);
    }
    v
}

struct Sortie<'a> {
    f: File,
    chemin: &'a Path,
    ecrit: u64,
    compte: &'a Compte<'a>,
}

impl Sortie<'_> {
    fn ecrire(&mut self, b: &[u8]) -> io::Result<()> {
        self.f.write_all(b)?;
        self.ecrit += b.len() as u64;
        self.compte.place(self.chemin, b.len() as u64)
    }

    /// Complète un en-tête déjà écrit.
    fn corriger(&mut self, ou: u64, nombres: &[(u64, usize)]) -> io::Result<()> {
        let mut v = Vec::new();
        ajouter(&mut v, nombres);
        self.f.seek(SeekFrom::Start(ou))?;
        self.f.write_all(&v)?;
        self.f.seek(SeekFrom::Start(self.ecrit)).map(|_| ())
    }
}

/// Écrit une pièce, et ajoute sa ligne au sommaire.
fn ranger(s: &mut Sortie, p: &Piece, d: &mut Degonfleur, tampon: &mut [u8], sommaire: &mut Vec<u8>) -> io::Result<()> {
    let debut = s.ecrit;
    let fin = p.chemin.extension().map_or(String::new(), |e| e.to_string_lossy().to_ascii_lowercase());
    let methode = if p.dossier || p.taille == 0 || SERRES.contains(&fin.as_str()) { 0 } else { 8 };
    let (grand, nom) = (p.taille >= GRAND, p.nom.as_bytes());
    let taille_nom = u16::try_from(nom.len()).map_err(|_| io::Error::other("son chemin est trop long"))? as u64;
    let ((jour, heure), utc) = (ecrire_date(p.date), universel(p.date));
    let (version, vide) = if grand { (45, PLEIN as u64) } else { (20, 0) };
    let mut b = b"PK\x03\x04".to_vec();
    let plus = utc.len() + if grand { 20 } else { 0 };
    ajouter(&mut b, &[(version, 2), (UTF8 as u64, 2), (methode, 2), (heure as u64, 2), (jour as u64, 2), (0, 4), (vide, 4), (vide, 4), (taille_nom, 2), (plus as u64, 2)]);
    b.extend_from_slice(nom);
    if grand {
        ajouter(&mut b, &[(1, 2), (16, 2), (0, 8), (0, 8)]);
    }
    b.extend_from_slice(&utc);
    s.ecrire(&b)?;
    let donnees = s.ecrit;
    let (mut crc, mut lus) = (0, 0u64);
    if !p.dossier {
        let mut f = File::open(&p.chemin)?;
        d.recommencer()?;
        loop {
            let n = f.read(tampon)?;
            crc = somme(crc, &tampon[..n])?;
            lus += n as u64;
            s.compte.fait.set(s.compte.fait.get() + n as u64);
            s.compte.octets.set(s.compte.octets.get() + n as u64);
            s.compte.pas()?;
            if methode == 8 {
                d.donner(&tampon[..n], n == 0, &mut |b| s.ecrire(b))?;
            } else {
                s.ecrire(&tampon[..n])?;
            }
            if n == 0 {
                break;
            }
        }
        s.compte.fichiers.set(s.compte.fichiers.get() + 1);
    }
    let comprime = s.ecrit - donnees;
    if !grand && lus.max(comprime) >= PLEIN as u64 {
        return Err(io::Error::other("il a trop grossi pendant le travail"));
    }
    if grand {
        s.corriger(debut + 14, &[(crc as u64, 4)])?;
        s.corriger(debut + 30 + taille_nom + 4, &[(lus, 8), (comprime, 8)])?;
    } else if !p.dossier {
        s.corriger(debut + 14, &[(crc as u64, 4), (comprime, 4), (lus, 4)])?;
    }
    let loin = grand || debut >= PLEIN as u64;
    let ecrits = if loin { [PLEIN as u64; 3] } else { [comprime, lus, debut] };
    let droits: u64 = if p.dossier { 0o40755 << 16 | 0x10 } else { 0o100644 << 16 };
    sommaire.extend_from_slice(b"PK\x01\x02");
    let plus = utc.len() + if loin { 28 } else { 0 };
    ajouter(sommaire, &[(3 << 8 | 45, 2), (if loin { 45 } else { version }, 2), (UTF8 as u64, 2), (methode, 2), (heure as u64, 2), (jour as u64, 2), (crc as u64, 4), (ecrits[0], 4), (ecrits[1], 4)]);
    ajouter(sommaire, &[(taille_nom, 2), (plus as u64, 2), (0, 2), (0, 2), (0, 2), (droits, 4), (ecrits[2], 4)]);
    sommaire.extend_from_slice(nom);
    if loin {
        ajouter(sommaire, &[(1, 2), (24, 2), (lus, 8), (comprime, 8), (debut, 8)]);
    }
    sommaire.extend_from_slice(&utc);
    Ok(())
}

fn terminer(s: &mut Sortie, sommaire: &[u8], combien: u64) -> io::Result<()> {
    let (ou, taille) = (s.ecrit, sommaire.len() as u64);
    s.ecrire(sommaire)?;
    let mut b = Vec::new();
    if combien >= 0xffff || ou >= PLEIN as u64 || taille >= PLEIN as u64 {
        let ici = s.ecrit;
        b.extend_from_slice(b"PK\x06\x06");
        ajouter(&mut b, &[(44, 8), (3 << 8 | 45, 2), (45, 2), (0, 4), (0, 4), (combien, 8), (combien, 8), (taille, 8), (ou, 8)]);
        b.extend_from_slice(b"PK\x06\x07");
        ajouter(&mut b, &[(0, 4), (ici, 8), (1, 4)]);
    }
    let (combien, court) = (combien.min(0xffff), |n: u64| n.min(PLEIN as u64));
    b.extend_from_slice(b"PK\x05\x06");
    ajouter(&mut b, &[(0, 2), (0, 2), (combien, 2), (combien, 2), (court(taille), 4), (court(ou), 4), (0, 2)]);
    s.ecrire(&b)?;
    s.f.sync_all()
}

/// Met un fichier ou un dossier dans une archive neuve, effacée si le travail échoue ou s'arrête.
pub fn creer(quoi: &Path, archive: &Path, dire: Dire) -> Result<Bilan, String> {
    if archive.starts_with(quoi) {
        return Err("l'archive serait dans ce qu'elle doit contenir".into());
    }
    let compte = Compte::new(dire);
    let (mut pieces, mut laisses) = (Vec::new(), 0);
    let nom = quoi.file_name().ok_or("ce n'est pas le chemin d'un fichier")?.to_string_lossy().into_owned();
    inventaire(quoi, nom, &mut pieces, &mut laisses, &compte)?;
    if pieces.is_empty() {
        return Err("ce n'est ni un fichier ni un dossier".into());
    }
    compte.total.set(pieces.iter().map(|p| p.taille).sum());
    let f = OpenOptions::new().write(true).create_new(true).open(archive).map_err(expliquer)?;
    let mut s = Sortie { f, chemin: archive, ecrit: 0, compte: &compte };
    let mut faire = || {
        let (mut d, mut tampon, mut sommaire) = (Degonfleur::new().map_err(expliquer)?, vec![0u8; 1 << 18], Vec::new());
        for p in &pieces {
            ranger(&mut s, p, &mut d, &mut tampon, &mut sommaire).map_err(|e| format!("« {} » : {}", p.nom, expliquer(e)))?;
        }
        terminer(&mut s, &sommaire, pieces.len() as u64).map_err(expliquer)
    };
    if let Err(e) = faire() {
        let _ = fs::remove_file(archive);
        return Err(e);
    }
    Ok(compte.bilan(laisses))
}
