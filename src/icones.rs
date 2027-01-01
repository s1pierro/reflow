//! Les icônes : des fichiers SVG dans `Reflow/icones`, et `usages.txt`, qui dit laquelle sert à
//! quoi (docs/contrat.md, point 12).
//!
//! Un module peut aussi apporter les siennes, dans son dossier : `icone.svg`, et celles de ses
//! boutons dans `icones`. Celles de `Reflow/icones` passent avant.
//!
//! Le jeu de départ est posé au premier lancement ; ensuite, un fichier changé ou effacé à la main
//! le reste. Un changement se voit sans rien relancer : le dossier est surveillé dans un fil,
//! pendant qu'on se sert de Reflow. Ce qui n'a pas de fichier garde le dessin du noyau
//! (`Cx::icon`).

use crate::contrat::{Ecrire, TableIcones, TableNoyau, Texte, CONTRAT};
use crate::svg::Dessin;
use crate::ui::{id, Id};
use std::collections::HashMap;
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant, SystemTime};

macro_rules! jeu {
    ($($n:literal)*) => { [$(($n, include_str!(concat!("../icones/", $n)))),*] };
}

/// Le jeu de départ.
const DEPART: [(&str, &str); 37] = jeu!(
    "usages.txt"
    "actions/actualiser.svg" "actions/annuler.svg" "actions/arret.svg" "actions/avancer.svg" "actions/capter.svg" "actions/chercher.svg"
    "actions/coller.svg" "actions/compiler.svg" "actions/copier.svg" "actions/couleurs.svg" "actions/couper.svg" "actions/deplacer.svg"
    "actions/enregistrer.svg" "actions/exporter.svg" "actions/importer.svg" "actions/lecture.svg" "actions/moins.svg" "actions/pause.svg"
    "actions/plus.svg" "actions/precedent.svg" "actions/reculer.svg" "actions/suivant.svg" "actions/supprimer.svg" "actions/voir.svg"
    "etats/deverrouille.svg" "etats/micro.svg" "etats/micro-coupe.svg" "etats/verrouille.svg"
    "lieux/dossier.svg" "lieux/internet.svg" "lieux/arborescence.svg"
    "types/code.svg" "types/fichier.svg" "types/modele-3d.svg" "types/son.svg" "types/video.svg"
);

const USAGES: &str = "usages.txt";
/// Où chercher un usage que `usages.txt` ne dit pas. Pas dans `types` : « son » est un
/// haut-parleur, pas un fichier de musique.
const SOUS_DOSSIERS: [&str; 3] = ["actions", "lieux", "etats"];
/// Entre deux regards sur le dossier.
const REGARD: Duration = Duration::from_secs(3);
/// Un fichier plus gros n'est pas une icône ; et combien on en retient.
const GROS: u64 = 256 * 1024;
const NOMBRE: usize = 4000;

/// Ce qui change quand on touche à un fichier. Ceux d'un module s'appellent `@radio/icone.svg`.
type Vu = (String, u64, Option<SystemTime>);

struct Fichier {
    chemin: PathBuf,
    /// Lu la première fois qu'il sert.
    dessin: OnceLock<Option<Dessin>>,
}

/// Les icônes d'un dossier, et leurs usages.
#[derive(Default)]
struct Jeu {
    vu: Vec<Vu>,
    fichiers: Vec<Fichier>,
    /// `actions/copier` : son rang.
    noms: HashMap<String, u32>,
    /// Par rubrique de `usages.txt` : l'usage, l'icône.
    usages: HashMap<String, HashMap<String, String>>,
    /// Les icônes d'un module, par l'empreinte de son nom : la première qui se lit est la bonne.
    modules: HashMap<Id, Vec<u32>>,
}

static JEU: Mutex<Option<Arc<Jeu>>> = Mutex::new(None);
/// Relu dans un fil, à mettre en place au début d'une image.
static PROCHAIN: Mutex<Option<Arc<Jeu>>> = Mutex::new(None);
static REGARDE: AtomicBool = AtomicBool::new(false);
static VERSION: AtomicU32 = AtomicU32::new(0);

fn verrou<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

fn jeu() -> Option<Arc<Jeu>> {
    verrou(&JEU).clone()
}

/// Change avec chaque jeu mis en place : les images d'avant ne valent plus.
pub fn version() -> u32 {
    VERSION.load(Relaxed)
}

/// À chaque image, avant de dessiner. La première fois, pose le jeu de départ et le lit ; ensuite,
/// regarde de temps en temps si un fichier a changé.
pub fn suivre(partage: &Path, interne: &Path, regard: &mut Option<Instant>) {
    let (dossier, modules) = (partage.join("icones"), partage.join("modules"));
    if regard.is_none() {
        if let Err(e) = poser(&dossier, &interne.join("icones.txt")) {
            crate::android::log(&format!("icônes : {e}"));
        }
        installer(Arc::new(Jeu::lire(&dossier, &modules)));
        *regard = Some(Instant::now());
    }
    if let Some(j) = verrou(&PROCHAIN).take() {
        installer(j);
    }
    if regard.is_some_and(|r| r.elapsed() > REGARD) && !REGARDE.swap(true, Relaxed) {
        *regard = Some(Instant::now());
        let lance = std::thread::Builder::new().name("icones".into()).spawn(move || {
            if jeu().is_none_or(|j| j.vu != parcourir(&dossier, &modules)) {
                *verrou(&PROCHAIN) = Some(Arc::new(Jeu::lire(&dossier, &modules)));
                crate::android::reveiller();
            }
            REGARDE.store(false, Relaxed);
        });
        if lance.is_err() {
            REGARDE.store(false, Relaxed);
        }
    }
}

fn installer(j: Arc<Jeu>) {
    *verrou(&JEU) = Some(j);
    VERSION.fetch_add(1, Relaxed);
}

/// Le rang de l'icône de cet usage, `copier`, ou de ce nom, `actions/copier` ; rien si aucun
/// fichier ne la donne.
pub fn nommee(usage: &str) -> Option<u32> {
    jeu()?.nommee(usage)
}

/// La même, demandée par ce module : à défaut, c'est une des siennes.
pub fn demandee(module: &str, usage: &str) -> Option<u32> {
    let j = jeu()?;
    j.nommee(usage).or_else(|| j.du_module(module, usage))
}

/// L'icône d'un module, par l'empreinte de son nom.
pub fn module(m: Id) -> Option<u32> {
    let j = jeu()?;
    j.modules.get(&m)?.iter().copied().find(|i| j.dessin(*i).is_some())
}

/// L'image de cette icône, de `n` pixels de côté.
pub fn image(rang: u32, n: usize) -> Option<Vec<u8>> {
    jeu()?.dessin(rang).map(|d| d.image(n))
}

pub static TABLE: TableIcones = TableIcones { contrat: CONTRAT, taille: std::mem::size_of::<TableIcones>() as u32, fichier: donner_fichier };

extern "C" fn donner_fichier(_: *const TableNoyau, chemin: Texte, dossier: bool, ecrire: Ecrire, sortie: *mut c_void) {
    let chemin = unsafe { chemin.lire() };
    let nom = jeu().map_or_else(|| general(dossier).to_string(), |j| j.de_fichier(&chemin, dossier));
    ecrire(sortie, Texte::de(&nom));
}

fn general(dossier: bool) -> &'static str {
    if dossier {
        "dossier"
    } else {
        "fichier"
    }
}

/// Le nom d'une icône tel qu'on l'écrit : sans majuscules ni `.svg`.
fn propre(s: &str) -> String {
    let s = s.trim().to_lowercase();
    s.strip_suffix(".svg").unwrap_or(&s).to_string()
}

impl Jeu {
    /// `d` : le dossier des icônes ; `modules` : celui des modules.
    fn lire(d: &Path, modules: &Path) -> Jeu {
        let mut j = Jeu { vu: parcourir(d, modules), ..Jeu::default() };
        for (nom, _, _) in j.vu.iter().filter(|v| v.0.to_lowercase().ends_with(".svg")) {
            j.noms.insert(propre(nom), j.fichiers.len() as u32);
            let chemin = nom.strip_prefix('@').map_or_else(|| d.join(nom), |n| modules.join(n));
            j.fichiers.push(Fichier { chemin, dessin: OnceLock::new() });
        }
        j.usages = usages(&std::fs::read_to_string(d.join(USAGES)).unwrap_or_default());
        // Du choix de l'utilisateur à celui du module
        for (m, n) in j.usages.get("modules").into_iter().flatten() {
            if let Some(i) = j.noms.get(n) {
                j.modules.entry(id(m)).or_default().push(*i);
            }
        }
        for (n, i) in &j.noms {
            if let Some(m) = n.strip_prefix("modules/") {
                j.modules.entry(id(m)).or_default().push(*i);
            }
        }
        for (n, _, _) in &j.vu {
            if let Some(m) = n.strip_prefix('@').and_then(|n| n.strip_suffix("/icone.svg")) {
                j.modules.entry(id(m)).or_default().extend(j.noms.get(&propre(n)));
            }
        }
        j
    }

    fn dessin(&self, rang: u32) -> Option<&Dessin> {
        let f = self.fichiers.get(rang as usize)?;
        let lire = || {
            let d = std::fs::read_to_string(&f.chemin).ok().and_then(|t| Dessin::lire(&t));
            if d.is_none() {
                crate::android::log(&format!("icône illisible : {}", f.chemin.display()));
            }
            d
        };
        f.dessin.get_or_init(lire).as_ref()
    }

    fn usage(&self, rubrique: &str, usage: &str) -> Option<&String> {
        self.usages.get(rubrique)?.get(usage).filter(|n| self.noms.contains_key(*n))
    }

    fn nommee(&self, usage: &str) -> Option<u32> {
        let mut usage = propre(usage);
        // Celles d'un module ne se demandent que par `demandee`
        if usage.starts_with('@') {
            return None;
        }
        if usage == "fichier" {
            usage = self.usage("types", "*").map_or("types/fichier", |n| n.as_str()).to_string();
        }
        let dit = SOUS_DOSSIERS.iter().find_map(|r| self.usage(r, &usage)).and_then(|n| self.noms.get(n));
        let direct = || if usage.contains('/') { self.noms.get(&usage) } else { SOUS_DOSSIERS.iter().find_map(|d| self.noms.get(&format!("{d}/{usage}"))) };
        dit.or_else(direct).copied().filter(|i| self.dessin(*i).is_some())
    }

    /// L'icône de ce nom dans le dossier du module.
    fn du_module(&self, module: &str, usage: &str) -> Option<u32> {
        self.noms.get(&propre(&format!("@{module}/icones/{}", usage.trim()))).copied().filter(|i| self.dessin(*i).is_some())
    }

    /// Le nom de l'icône d'un fichier, ou d'un dossier : du plus précis au plus général.
    fn de_fichier(&self, chemin: &str, dossier: bool) -> String {
        let chemin = chemin.to_lowercase();
        if dossier {
            let relatif = ["/storage/emulated/0", "/sdcard"].iter().find_map(|r| chemin.strip_prefix(r)).unwrap_or(&chemin);
            return self.usage("lieux", relatif.trim_end_matches('/')).map_or_else(|| general(true).into(), |n| n.clone());
        }
        let nom = chemin.rsplit('/').next().unwrap_or_default();
        let extensions = self.usages.get("extensions");
        // `archive.tar.gz` : le nom entier, puis `tar.gz`, puis `gz`
        let bouts = std::iter::once(nom).chain(nom.match_indices('.').map(|(i, _)| &nom[i + 1..]));
        let genre = bouts.filter_map(|b| extensions?.get(b)).next();
        let large = genre.and_then(|g| g.split_once('/')).map(|(g, _)| format!("{g}/*"));
        let choix = [genre.map(|g| g.as_str()), large.as_deref(), Some("*")];
        let nom = choix.into_iter().flatten().find_map(|g| self.usage("types", g));
        nom.map_or_else(|| general(false).into(), |n| n.clone())
    }
}

/// Les rubriques de `usages.txt`. Un usage écrit deux fois garde sa dernière icône.
fn usages(texte: &str) -> HashMap<String, HashMap<String, String>> {
    let (mut r, mut rubrique): (HashMap<String, HashMap<String, String>>, String) = Default::default();
    for l in texte.lines() {
        let l = l.split('#').next().unwrap_or("").trim();
        if let Some(t) = l.strip_prefix('[') {
            rubrique = t.trim_end_matches(']').trim().to_lowercase();
        } else if let Some((k, v)) = l.split_once('=') {
            r.entry(rubrique.clone()).or_default().insert(k.trim().to_lowercase(), propre(v));
        }
    }
    r
}

/// Les fichiers du dossier et de ses sous-dossiers, puis ceux des modules, par ordre de nom.
fn parcourir(d: &Path, modules: &Path) -> Vec<Vu> {
    fn suivre(d: &Path, prefixe: &str, reste: usize, r: &mut Vec<Vu>) {
        for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
            let Ok(nom) = e.file_name().into_string() else { continue };
            // L'arobase est aux modules
            if nom.starts_with(['.', '@']) {
                continue;
            }
            let nom = format!("{prefixe}{nom}");
            let Ok(m) = std::fs::metadata(e.path()) else { continue };
            if m.is_dir() && reste > 0 {
                suivre(&e.path(), &format!("{nom}/"), reste - 1, r);
            } else if m.is_file() && m.len() <= GROS && r.len() < NOMBRE && (nom == USAGES || nom.to_lowercase().ends_with(".svg")) {
                r.push((nom, m.len(), m.modified().ok()));
            }
        }
    }
    let mut r = Vec::new();
    suivre(d, "", 3, &mut r);
    for e in std::fs::read_dir(modules).into_iter().flatten().flatten() {
        let Ok(nom) = e.file_name().into_string() else { continue };
        if nom.starts_with('.') || !e.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        if let Some(m) = std::fs::metadata(e.path().join("icone.svg")).ok().filter(|m| m.is_file() && m.len() <= GROS) {
            r.push((format!("@{nom}/icone.svg"), m.len(), m.modified().ok()));
        }
        suivre(&e.path().join("icones"), &format!("@{nom}/icones/"), 0, &mut r);
    }
    r.sort();
    r
}

fn empreinte(t: &[u8]) -> u64 {
    t.iter().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ *b as u64).wrapping_mul(0x0100_0000_01b3))
}

/// Pose le jeu de départ dans `d`. `notes` retient ce qui l'a été : à la version suivante, un
/// fichier resté tel quel la suit ; changé ou effacé à la main, il le reste.
fn poser(d: &Path, notes: &Path) -> Result<(), String> {
    let dit = |p: &Path, e: std::io::Error| format!("{} : {e}", p.display());
    let connus: HashMap<String, u64> = std::fs::read_to_string(notes).unwrap_or_default().lines().filter_map(|l| l.split_once(" = ")).filter_map(|(n, e)| Some((n.to_string(), u64::from_str_radix(e, 16).ok()?))).collect();
    let neuf = !d.exists();
    if !neuf && DEPART.iter().all(|(n, t)| connus.get(*n) == Some(&empreinte(t.as_bytes()))) {
        return Ok(());
    }
    std::fs::create_dir_all(d.join("modules")).map_err(|e| dit(d, e))?;
    let mut lignes = String::new();
    for (n, t) in DEPART {
        let (p, connu) = (d.join(n), connus.get(n));
        let a_poser = match std::fs::read(&p) {
            Ok(ici) => connu == Some(&empreinte(&ici)),
            Err(e) => e.kind() == std::io::ErrorKind::NotFound && (neuf || connu.is_none()),
        };
        if a_poser {
            p.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|_| std::fs::write(&p, t)).map_err(|e| dit(&p, e))?;
        }
        lignes += &format!("{n} = {:016x}\n", empreinte(t.as_bytes()));
    }
    std::fs::write(notes, lignes).map_err(|e| dit(notes, e))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dossier(nom: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("reflow-icones-{nom}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn le_jeu_de_depart_se_lit_et_repond() {
        assert!(DEPART.iter().filter(|d| d.0 != USAGES).all(|d| Dessin::lire(d.1).is_some()));
        let d = dossier("depart");
        poser(&d.join("icones"), &d.join("notes")).unwrap();
        let j = Jeu::lire(&d.join("icones"), &d.join("modules"));
        for u in ["copier", "dossier", "fichier", "Lecture", "actions/plus", "types/code.svg"] {
            assert!(j.nommee(u).is_some(), "{u}");
        }
        // Ceux-là gardent le dessin du noyau, malgré types/son.svg
        assert!(["inconnue", "son", "modules", "maison"].iter().all(|u| j.nommee(u).is_none()));
        let f = |c: &str| j.de_fichier(c, false);
        assert_eq!((f("/a/M.RS"), f("/a/chant.flac"), f("/a/x.zip"), f("/a/sans")), ("types/code".into(), "types/son".into(), "types/fichier".into(), "types/fichier".into()));
        assert_eq!(j.de_fichier("/storage/emulated/0/Reflow/modules", true), "lieux/arborescence");
        assert_eq!(j.de_fichier("/storage/emulated/0/Download", true), "dossier");
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn un_module_apporte_ses_icones() {
        let d = dossier("modules");
        let (i, m) = (d.join("icones"), d.join("modules"));
        poser(&i, &d.join("notes")).unwrap();
        std::fs::create_dir_all(m.join("radio/icones")).unwrap();
        let svg = "<svg viewBox='0 0 9 9'><path d='M0 0h5v5z'/></svg>";
        for f in ["radio/icone.svg", "radio/icones/antenne.svg", "radio/icones/copier.svg"] {
            std::fs::write(m.join(f), svg).unwrap();
        }
        let chemin = |j: &Jeu, r: Option<u32>| r.map(|r| j.fichiers[r as usize].chemin.strip_prefix(&d).unwrap().display().to_string());
        let sienne = |j: &Jeu| j.modules.get(&id("radio")).and_then(|v| v.iter().copied().find(|r| j.dessin(*r).is_some()));
        let j = Jeu::lire(&i, &m);
        assert_eq!(chemin(&j, sienne(&j)).as_deref(), Some("modules/radio/icone.svg"));
        assert_eq!(chemin(&j, j.du_module("radio", "antenne")).as_deref(), Some("modules/radio/icones/antenne.svg"));
        assert!(j.du_module("carnet", "antenne").is_none() && j.nommee("antenne").is_none());
        // Le choix de l'utilisateur passe devant, tant que son fichier se lit
        std::fs::write(i.join("modules/radio.svg"), svg).unwrap();
        let j = Jeu::lire(&i, &m);
        assert_eq!(chemin(&j, sienne(&j)).as_deref(), Some("icones/modules/radio.svg"));
        std::fs::write(i.join("modules/radio.svg"), "abîmé").unwrap();
        let j = Jeu::lire(&i, &m);
        assert_eq!(chemin(&j, sienne(&j)).as_deref(), Some("modules/radio/icone.svg"));
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn ce_qui_a_ete_change_a_la_main_le_reste() {
        let d = dossier("main");
        let (i, notes) = (d.join("icones"), d.join("notes"));
        poser(&i, &notes).unwrap();
        std::fs::write(i.join("actions/copier.svg"), "à moi").unwrap();
        std::fs::remove_file(i.join("actions/couper.svg")).unwrap();
        // Une version plus ancienne avait posé d'autres fichiers
        std::fs::write(i.join("actions/plus.svg"), "vieux").unwrap();
        let t = std::fs::read_to_string(&notes).unwrap();
        let l = t.lines().map(|l| if l.starts_with("actions/plus.svg") { format!("actions/plus.svg = {:016x}\n", empreinte(b"vieux")) } else { format!("{l}\n") });
        std::fs::write(&notes, l.collect::<String>()).unwrap();
        poser(&i, &notes).unwrap();
        assert_eq!(std::fs::read_to_string(i.join("actions/copier.svg")).unwrap(), "à moi");
        assert!(!i.join("actions/couper.svg").exists());
        assert!(std::fs::read_to_string(i.join("actions/plus.svg")).unwrap().contains("<svg"));
        std::fs::remove_dir_all(d).unwrap();
    }
}
