//! Lire l'image d'un disque de PlayStation : les pistes d'un `.cue`, les secteurs, les fichiers.
//! Rien n'est jamais écrit.
use std::fs::{self, File};
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};

/// Ce qu'un secteur porte de données, quelle que soit sa taille sur l'image.
pub const SECTEUR: usize = 2048;
/// Au-delà, la table des fichiers est abîmée.
const FICHIERS_MAX: usize = 20_000;

/// Où l'on pose ses disques.
const JEUX: &str = "/storage/emulated/0/Reflow/jeux";

pub struct Fichier {
    /// Son chemin sur le disque : `CMR2/GAME.OVR`.
    pub nom: String,
    pub secteur: u32,
    pub taille: u32,
}

pub struct Disque {
    image: File,
    /// Le fichier qui contient les données.
    pub piste: PathBuf,
    /// Combien d'octets par secteur, et où commencent les données dans chacun.
    pub pas: u64,
    saut: u64,
    /// Le nom que le disque se donne.
    pub volume: String,
    pub musiques: usize,
    /// Le premier secteur de chaque piste, puis la fin du disque.
    pub debuts: Vec<u32>,
    pub fichiers: Vec<Fichier>,
}

fn u32le(d: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_le_bytes(d.get(o..o + 4)?.try_into().ok()?))
}

/// La piste de données que nomme un `.cue`, combien il y a de pistes de musique, et le début de
/// chaque piste.
fn lire_cue(cue: &Path) -> Result<(PathBuf, usize, Vec<u32>), String> {
    let t = fs::read(cue).map_err(|e| format!("le .cue ne se lit pas : {e}"))?;
    let t = String::from_utf8_lossy(&t);
    let (mut fichier, mut donnees, mut musiques) = (None::<PathBuf>, None, 0);
    // Les fichiers se suivent sur le disque
    let (mut debuts, mut avant) = (Vec::new(), 0);
    let secteurs = |f: &Option<PathBuf>| f.as_ref().and_then(|f| fs::metadata(f).ok()).map_or(0, |m| (m.len() / 2352) as u32);
    for l in t.lines().map(str::trim) {
        if let Some(r) = l.strip_prefix("FILE ") {
            let nom = match r.split('"').nth(1) {
                Some(n) => n,
                None => r.rsplit_once(' ').map_or(r, |x| x.0),
            };
            avant += secteurs(&fichier);
            fichier = Some(cue.with_file_name(nom));
        } else if let Some(r) = l.strip_prefix("INDEX 01 ") {
            let t: Vec<u32> = r.trim().split(':').filter_map(|x| x.parse().ok()).collect();
            if let [m, s, n] = t[..] {
                debuts.push(avant + (m * 60 + s) * 75 + n);
            }
        } else if l.starts_with("TRACK ") {
            if l.ends_with("AUDIO") {
                musiques += 1;
            } else if donnees.is_none() {
                donnees = fichier.clone();
            }
        }
    }
    let d = donnees.ok_or("ce .cue ne nomme aucune piste de données")?;
    if !d.is_file() {
        return Err(format!("il manque « {} », que nomme le .cue", d.file_name().unwrap_or_default().to_string_lossy()));
    }
    debuts.push(avant + secteurs(&fichier));
    Ok((d, musiques, debuts))
}

impl Disque {
    pub fn ouvrir(chemin: &Path) -> Result<Disque, String> {
        let cue = chemin.extension().is_some_and(|e| e.eq_ignore_ascii_case("cue"));
        let (piste, musiques, mut debuts) = if cue { lire_cue(chemin)? } else { (chemin.to_path_buf(), 0, Vec::new()) };
        let image = File::open(&piste).map_err(|e| format!("l'image ne s'ouvre pas : {e}"))?;
        // Un secteur brut commence par 00 FF…FF 00, puis son adresse et son mode
        let mut t = [0u8; 16];
        image.read_exact_at(&mut t, 16 * 2352).map_err(|_| "cette image est trop courte pour un disque")?;
        let brut = t[0] == 0 && t[11] == 0 && t[1..11].iter().all(|o| *o == 0xff);
        let (pas, saut) = match (brut, t[15]) {
            (true, 1) => (2352, 16),
            (true, _) => (2352, 24),
            _ => (SECTEUR as u64, 0),
        };
        if debuts.len() < 2 {
            debuts = vec![0, image.metadata().map_or(0, |m| (m.len() / pas) as u32)];
        }
        let mut d = Disque { image, piste, pas, saut, volume: String::new(), musiques, debuts, fichiers: Vec::new() };
        let v = d.lire(16, SECTEUR).map_err(|_| "cette image est trop courte pour un disque")?;
        if v.get(1..6) != Some(b"CD001") {
            return Err("ce n'est pas un disque de données : choisissez le .cue, ou la première piste".into());
        }
        d.volume = String::from_utf8_lossy(&v[40..72]).trim().to_string();
        let (Some(secteur), Some(taille)) = (u32le(&v, 158), u32le(&v, 166)) else { return Err("la table des fichiers est illisible".into()) };
        d.parcourir(secteur, taille, "", 0)?;
        Ok(d)
    }

    /// Les données de secteurs qui se suivent.
    pub fn lire(&self, secteur: u32, taille: usize) -> Result<Vec<u8>, String> {
        const LOT: usize = 256;
        let mut r = Vec::with_capacity(taille.min(1 << 22));
        let mut tampon = vec![0u8; LOT * self.pas as usize];
        let (total, mut fait) = (taille.div_ceil(SECTEUR), 0);
        while fait < total {
            let n = LOT.min(total - fait);
            let b = &mut tampon[..n * self.pas as usize];
            self.image.read_exact_at(b, (secteur as u64 + fait as u64) * self.pas).map_err(|_| "l'image s'arrête avant la fin d'un fichier".to_string())?;
            for s in b.chunks_exact(self.pas as usize) {
                r.extend_from_slice(&s[self.saut as usize..self.saut as usize + SECTEUR]);
            }
            fait += n;
        }
        r.truncate(taille);
        Ok(r)
    }

    pub fn contenu(&self, f: &Fichier) -> Result<Vec<u8>, String> {
        self.lire(f.secteur, f.taille as usize)
    }

    pub fn trouver(&self, nom: &str) -> Option<&Fichier> {
        self.fichiers.iter().find(|f| f.nom.eq_ignore_ascii_case(nom))
    }

    fn parcourir(&mut self, secteur: u32, taille: u32, ou: &str, fond: usize) -> Result<(), String> {
        // Un dossier qui se contient lui-même, ou démesuré : la table est abîmée
        if fond > 8 || taille > 1 << 20 {
            return Err("la table des fichiers est abîmée".into());
        }
        let d = self.lire(secteur, taille as usize)?;
        let mut o = 0;
        while o < d.len() {
            let n = d[o] as usize;
            if n == 0 {
                // Une entrée ne chevauche pas deux secteurs : la suite est au prochain
                o = (o / SECTEUR + 1) * SECTEUR;
                continue;
            }
            let Some(e) = d.get(o..o + n).filter(|e| e.len() > 33) else { break };
            o += n;
            let Some(nom) = e.get(33..33 + e[32] as usize) else { continue };
            let (Some(s), Some(t)) = (u32le(e, 2), u32le(e, 10)) else { continue };
            // « . » et « .. »
            if nom == [0] || nom == [1] {
                continue;
            }
            let nom = String::from_utf8_lossy(nom);
            let nom = nom.split(';').next().unwrap_or_default();
            let nom = if ou.is_empty() { nom.to_string() } else { format!("{ou}/{nom}") };
            if e[25] & 2 != 0 {
                self.parcourir(s, t, &nom, fond + 1)?;
            } else if self.fichiers.len() < FICHIERS_MAX {
                self.fichiers.push(Fichier { nom, secteur: s, taille: t });
            }
        }
        Ok(())
    }
}

/// Les disques et les exécutables de `Reflow/jeux`.
pub fn images() -> Vec<PathBuf> {
    let mut l = Vec::new();
    chercher(Path::new(JEUX), 0, &mut l);
    l.sort();
    l
}

/// Un `.bin` ne se montre que sans `.cue`.
fn chercher(d: &Path, fond: usize, r: &mut Vec<PathBuf>) {
    let l: Vec<PathBuf> = fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()).collect();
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
