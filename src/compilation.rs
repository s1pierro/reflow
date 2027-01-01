//! Compiler un module à la demande d'un autre (docs/contrat.md, point 11) : où en est chacun, et
//! les erreurs des compilateurs mises sous une même forme. Les modules le lisent depuis n'importe
//! quel fil.

use crate::atelier::ANCIENS;
use std::path::{Path, PathBuf};
use std::sync::{RwLock, RwLockReadGuard, RwLockWriteGuard};

pub const RIEN: u32 = 0;
pub const EN_COURS: u32 = 1;
pub const COMPILE: u32 = 2;
pub const ERREUR: u32 = 3;

/// La dernière compilation d'un module. `passage` change à chacune.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Resultat {
    pub passage: u32,
    pub etape: u32,
    pub texte: String,
}

struct Etat {
    /// Le dossier des modules, sous son vrai nom ; vide tant qu'on ne le connaît pas.
    sources: PathBuf,
    resultats: Vec<(String, Resultat)>,
}

static ETAT: RwLock<Etat> = RwLock::new(Etat { sources: PathBuf::new(), resultats: Vec::new() });

fn lire() -> RwLockReadGuard<'static, Etat> {
    ETAT.read().unwrap_or_else(|p| p.into_inner())
}

fn changer() -> RwLockWriteGuard<'static, Etat> {
    ETAT.write().unwrap_or_else(|p| p.into_inner())
}

/// Dit où sont les modules. À rappeler tant que le dossier n'existe pas.
pub fn situer(sources: &Path) {
    if lire().sources.as_os_str().is_empty() {
        if let Ok(p) = std::fs::canonicalize(sources) {
            changer().sources = p;
        }
    }
}

fn compilable(nom: &str) -> bool {
    !nom.is_empty() && !nom.starts_with('.') && !nom.contains('/') && !ANCIENS.contains(&nom)
}

/// Le module auquel appartient ce fichier.
pub fn module_de(chemin: &str) -> Option<String> {
    let sources = lire().sources.clone();
    if sources.as_os_str().is_empty() {
        return None;
    }
    // Le stockage d'Android a plusieurs noms : comparer les vrais
    let dossier = std::fs::canonicalize(Path::new(chemin).parent()?).ok()?;
    let nom = dossier.strip_prefix(&sources).ok()?.components().next()?.as_os_str().to_str()?;
    compilable(nom).then(|| nom.to_string())
}

pub fn existe(nom: &str) -> bool {
    let e = lire();
    compilable(nom) && !e.sources.as_os_str().is_empty() && e.sources.join(nom).is_dir()
}

pub fn resultat(nom: &str) -> Resultat {
    lire().resultats.iter().find(|r| r.0 == nom).map_or(Resultat::default(), |r| r.1.clone())
}

/// Plus grand que les précédents, même après une relance : un module peut le garder dans son état.
fn passage(avant: u32) -> u32 {
    let maintenant = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as u32);
    maintenant.max(avant + 1)
}

fn noter(nom: &str, etape: u32, texte: String) {
    let mut e = changer();
    let dernier = e.resultats.iter().map(|r| r.1.passage).max().unwrap_or(0);
    let i = e.resultats.iter().position(|r| r.0 == nom).unwrap_or_else(|| {
        e.resultats.push((nom.into(), Resultat::default()));
        e.resultats.len() - 1
    });
    let r = &mut e.resultats[i].1;
    // La fin d'une compilation demandée garde son numéro
    if r.etape != EN_COURS || etape == EN_COURS {
        r.passage = passage(dernier);
    }
    (r.etape, r.texte) = (etape, texte);
}

/// Sa compilation vient d'être demandée.
pub fn commencer(nom: &str) {
    noter(nom, EN_COURS, String::new());
}

/// Il est en place, ou pourquoi il ne l'est pas. `neuf` : il vient vraiment d'être compilé.
pub fn finir(nom: &str, r: Result<String, String>, neuf: bool) {
    match r {
        // « Rien n'a changé » n'efface pas ce qu'on avait dit d'utile
        Ok(_) if !neuf && resultat(nom).etape == COMPILE => {}
        Ok(t) => noter(nom, COMPILE, t),
        Err(e) => noter(nom, ERREUR, e),
    }
}

/// Ceux dont la compilation est demandée et pas finie.
pub fn en_cours() -> Vec<String> {
    lire().resultats.iter().filter(|r| r.1.etape == EN_COURS).map(|r| r.0.clone()).collect()
}

/// Une erreur sans endroit connu, sous la forme de `fautes`.
pub fn sans_lieu(texte: &str) -> String {
    let mots: Vec<&str> = texte.split_whitespace().collect();
    format!("\t0\t0\t{}", mots.join(" ").chars().take(400).collect::<String>())
}

/// Au-delà, les erreurs découlent souvent des premières.
const MAXIMUM: usize = 50;

/// Les erreurs qu'a dites un compilateur, une par ligne : le chemin du fichier, la ligne, la
/// colonne en caractères et le message, séparés par des tabulations. `rust` : c'est rustc.
pub fn fautes(dit: &str, sources: &Path, rust: bool) -> String {
    let lignes: Vec<&str> = dit.lines().collect();
    let mut r: Vec<String> = Vec::new();
    for (i, l) in lignes.iter().enumerate() {
        let faute = if let Some((_, m)) = l.split_once("lld: error: ") {
            Some(sans_lieu(m))
        } else if rust {
            de_rustc(l, &lignes[i + 1..], sources)
        } else {
            de_clang(l)
        };
        r.extend(faute.filter(|f| !r.contains(f)));
        if r.len() == MAXIMUM {
            break;
        }
    }
    r.join("\n")
}

/// `error[E0425]: le message`, puis `  --> fichier:ligne:colonne`, puis le code et ce qu'on y
/// souligne.
fn de_rustc(l: &str, suite: &[&str], sources: &Path) -> Option<String> {
    let m = l.strip_prefix("error").filter(|m| m.starts_with(':') || m.starts_with('['))?;
    let m = m.split_once(": ").map_or(m, |p| p.1);
    if m.starts_with("aborting due to") {
        return None;
    }
    let bloc = || suite.iter().take_while(|s| !s.trim().is_empty());
    let lieu = bloc().find_map(|s| s.trim_start().strip_prefix("--> ")).and_then(lieu);
    // Ce que dit le premier trait précise souvent le message
    let trait_ = bloc().filter(|s| s.trim_start().starts_with('|')).find_map(|s| s.rsplit_once('^')).map(|p| p.1.trim_start_matches([' ', '-']));
    let m = match trait_.filter(|t| !t.is_empty() && !m.contains(*t)) {
        Some(t) => format!("{m} : {t}"),
        None => m.to_string(),
    };
    // Une macro de la bibliothèque de Rust n'est pas un fichier de la tablette
    match lieu.map(|(f, l, c)| (sources.join(f), l, c)).filter(|x| x.0.is_file()) {
        Some((f, l, c)) => Some(ecrire(&f, l, c, &m)),
        None => Some(sans_lieu(&m)),
    }
}

/// `fichier:ligne:colonne: error: le message`.
fn de_clang(l: &str) -> Option<String> {
    let (ou, m) = l.split_once(": error: ").or_else(|| l.split_once(": fatal error: "))?;
    let (f, l, octet) = lieu(ou)?;
    // clang compte en octets
    let source = std::fs::read(&f).map(|v| String::from_utf8_lossy(&v).into_owned()).unwrap_or_default();
    let avant = source.lines().nth(l.saturating_sub(1)).map_or(octet, |s| s.char_indices().take_while(|(i, _)| *i + 1 < octet).count() + 1);
    Some(ecrire(Path::new(f), l, avant, m))
}

fn lieu(s: &str) -> Option<(&str, usize, usize)> {
    let mut p = s.trim().rsplitn(3, ':');
    let (colonne, ligne) = (p.next()?.parse().ok()?, p.next()?.parse().ok()?);
    Some((p.next()?, ligne, colonne))
}

fn ecrire(f: &Path, ligne: usize, colonne: usize, m: &str) -> String {
    let f = std::fs::canonicalize(f).unwrap_or_else(|_| f.to_path_buf());
    format!("{}\t{ligne}\t{colonne}\t{}", f.display(), m.replace('\t', " "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_erreurs_des_deux_compilateurs_se_ressemblent() {
        let d = std::env::temp_dir().join(format!("reflow-fautes-{}", std::process::id()));
        std::fs::create_dir_all(d.join("a")).unwrap();
        let d = std::fs::canonicalize(d).unwrap();
        std::fs::write(d.join("a/module.rs"), "").unwrap();
        std::fs::write(d.join("a/module.c"), "\n\"é\" x;\n").unwrap();
        let rust = "warning: unused\n --> a/module.rs:1:1\n\nerror[E0308]: mismatched types\n  --> a/module.rs:12:5\n   |\n12 |     \"a\"\n   |     ^^^ expected `i32`, found `&str`\n\nerror: aborting due to 1 previous error\n";
        assert_eq!(fautes(rust, &d, true), format!("{}\t12\t5\tmismatched types : expected `i32`, found `&str`", d.join("a/module.rs").display()));
        let c = format!("{}:2:6: error: expected ';'\n    2 | \"é\" x;\nld.lld: error: undefined symbol: pas\n", d.join("a/module.c").display());
        assert_eq!(fautes(&c, &d, false), format!("{}\t2\t5\texpected ';'\n\t0\t0\tundefined symbol: pas", d.join("a/module.c").display()));
        std::fs::remove_dir_all(d).unwrap();
    }
}
