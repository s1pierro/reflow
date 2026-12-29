//! Lecture d'une archive tar (format ustar) : la trousse d'outils de compilation arrive
//! en un seul fichier, `Reflow/outils.tar`, fait par `passerelle/reflow-outils`.
//! Seuls les fichiers et les dossiers sont acceptés, et aucun ne peut sortir du dossier
//! d'arrivée.

use std::fs::File;
use std::io::{Read, Write};
use std::path::{Component, Path};

const BLOC: usize = 512;

struct Entree {
    nom: String,
    taille: u64,
    dossier: bool,
}

fn champ(b: &[u8]) -> String {
    let fin = b.iter().position(|c| *c == 0).unwrap_or(b.len());
    String::from_utf8_lossy(&b[..fin]).into_owned()
}

fn octal(b: &[u8]) -> Result<u64, String> {
    let s = champ(b);
    let s = s.trim();
    if s.is_empty() {
        return Ok(0);
    }
    u64::from_str_radix(s, 8).map_err(|_| format!("archive abîmée : « {s} » n'est pas un nombre"))
}

/// L'entrée suivante, ou rien à la fin de l'archive.
fn entree(f: &mut impl Read) -> Result<Option<Entree>, String> {
    let mut b = [0u8; BLOC];
    f.read_exact(&mut b).map_err(|e| format!("archive incomplète : {e}"))?;
    if b.iter().all(|c| *c == 0) {
        return Ok(None);
    }
    // La somme de contrôle, calculée avec son propre champ rempli d'espaces
    let somme: u64 = b.iter().enumerate().map(|(i, c)| if (148..156).contains(&i) { 32 } else { *c as u64 }).sum();
    if somme != octal(&b[148..156])? {
        return Err("archive abîmée : somme de contrôle fausse".into());
    }
    let (nom, prefixe) = (champ(&b[..100]), champ(&b[345..500]));
    let nom = if prefixe.is_empty() { nom } else { format!("{prefixe}/{nom}") };
    let dossier = match b[156] {
        b'0' | 0 => false,
        b'5' => true,
        t => return Err(format!("{nom} : type d'entrée « {} » refusé", t as char)),
    };
    if !Path::new(&nom).components().all(|c| matches!(c, Component::Normal(_) | Component::CurDir)) {
        return Err(format!("{nom} : chemin refusé"));
    }
    Ok(Some(Entree { nom, taille: octal(&b[124..136])?, dossier }))
}

fn remplissage(taille: u64) -> usize {
    (BLOC - (taille % BLOC as u64) as usize) % BLOC
}

/// Le contenu du premier fichier de l'archive, s'il s'appelle `nom` (sa version).
pub fn premier(archive: &Path, nom: &str) -> Result<String, String> {
    let mut f = File::open(archive).map_err(|e| format!("{} : {e}", archive.display()))?;
    match entree(&mut f)? {
        Some(e) if e.nom == nom && e.taille < 65536 => {
            let mut v = vec![0; e.taille as usize];
            f.read_exact(&mut v).map_err(|e| e.to_string())?;
            Ok(String::from_utf8_lossy(&v).into_owned())
        }
        _ => Err(format!("{} ne commence pas par {nom}", archive.display())),
    }
}

/// Déplie `archive` dans `vers` ; `avance` reçoit le nombre d'octets écrits. Rend le
/// nombre de fichiers et d'octets.
pub fn deplier(archive: &Path, vers: &Path, mut avance: impl FnMut(u64)) -> Result<(usize, u64), String> {
    let f = File::open(archive).map_err(|e| format!("{} : {e}", archive.display()))?;
    let mut f = std::io::BufReader::with_capacity(1 << 20, f);
    let mut tampon = vec![0u8; 1 << 18];
    let (mut fichiers, mut octets) = (0, 0u64);
    while let Some(e) = entree(&mut f)? {
        let but = vers.join(&e.nom);
        let rate = |x: std::io::Error| format!("{} : {x}", but.display());
        if e.dossier {
            std::fs::create_dir_all(&but).map_err(rate)?;
            continue;
        }
        if let Some(p) = but.parent() {
            std::fs::create_dir_all(p).map_err(rate)?;
        }
        let mut s = File::create(&but).map_err(rate)?;
        let mut reste = e.taille;
        while reste > 0 {
            let n = (reste as usize).min(tampon.len());
            f.read_exact(&mut tampon[..n]).map_err(|x| format!("archive incomplète : {x}"))?;
            s.write_all(&tampon[..n]).map_err(rate)?;
            reste -= n as u64;
            octets += n as u64;
            avance(octets);
        }
        f.read_exact(&mut tampon[..remplissage(e.taille)]).map_err(|x| format!("archive incomplète : {x}"))?;
        fichiers += 1;
    }
    Ok((fichiers, octets))
}

#[cfg(test)]
mod tests {
    use super::*;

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

    fn essai(nom: &str, blocs: &[Vec<u8>]) -> (std::path::PathBuf, std::path::PathBuf) {
        let d = std::env::temp_dir().join(format!("reflow-archive-{nom}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let mut t = blocs.concat();
        t.resize(t.len() + 2 * BLOC, 0);
        std::fs::write(d.join("a.tar"), t).unwrap();
        (d.join("a.tar"), d.join("vers"))
    }

    #[test]
    fn une_archive_se_deplie() {
        let long = vec![7u8; 1300];
        let (a, v) = essai("bonne", &[bloc("version.txt", b'0', b"1"), bloc("lib/", b'5', b""), bloc("lib/x/long.so", b'0', &long)]);
        assert_eq!(premier(&a, "version.txt").unwrap(), "1");
        assert_eq!(deplier(&a, &v, |_| ()).unwrap(), (2, 1301));
        assert_eq!(std::fs::read(v.join("lib/x/long.so")).unwrap(), long);
        std::fs::remove_dir_all(a.parent().unwrap()).unwrap();
    }

    #[test]
    fn une_archive_ne_sort_pas_de_son_dossier() {
        for (nom, genre) in [("../dehors", b'0'), ("/absolu", b'0'), ("lien", b'2')] {
            let (a, v) = essai("mauvaise", &[bloc(nom, genre, b"")]);
            assert!(deplier(&a, &v, |_| ()).unwrap_err().contains("refusé"), "{nom}");
            std::fs::remove_dir_all(a.parent().unwrap()).unwrap();
        }
    }

    #[test]
    fn une_archive_coupee_est_refusee() {
        let (a, v) = essai("coupee", &[bloc("gros", b'0', &[1u8; 5000])]);
        let t = std::fs::read(&a).unwrap();
        std::fs::write(&a, &t[..2000]).unwrap();
        assert!(deplier(&a, &v, |_| ()).unwrap_err().contains("incomplète"));
        std::fs::remove_dir_all(a.parent().unwrap()).unwrap();
    }
}
