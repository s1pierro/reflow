//! L'atelier : Reflow compile elle-même ses modules, sans Termux.
//!
//! - **Les outils** (rustc, clang, lld, bibliothèque standard, en-têtes) arrivent dans
//!   une archive, `Reflow/outils.tar`, dépliée une fois dans le dossier privé.
//! - **Android interdit d'exécuter un fichier du dossier privé** : les programmes sont
//!   ouverts par le chargeur du système, `/system/bin/linker64`. `rustc` lance lui-même
//!   l'éditeur de liens : il passe par le relais livré dans l'APK (`src/bin/relais.rs`).
//! - **Les sources** sont dans `Reflow/modules/<module>/` : `module.rs`, `.c` ou `.cpp`, les
//!   pièces dans `pieces/`, ce qu'elles partagent dans `commun.*`. Le résultat est écrit
//!   directement dans le dossier privé, d'où il peut être ouvert.
//! - **Rien n'est compilé deux fois** : le nom d'une bibliothèque porte l'empreinte de tout
//!   ce dont elle dépend. Il porte aussi l'heure : le système garde en mémoire une
//!   bibliothèque déjà ouverte sous le même nom.
//! - Un module est livré au noyau entier, ou pas du tout (`Livraison`).
//!
//! Tout se fait dans un fil à part ; l'interface lit l'avancement (`Atelier::suivi`).

use crate::archive;
use crate::descriptif::{self, FICHIER};
use crate::versions::{signature, Registre};
use std::ffi::{c_char, c_int, c_void, CStr, CString, OsStr};
use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

extern "C" {
    fn dladdr(adresse: *const c_void, info: *mut DlInfo) -> c_int;
    fn statvfs(chemin: *const c_char, v: *mut u64) -> c_int;
}

#[repr(C)]
struct DlInfo {
    fichier: *const c_char,
    base: *mut c_void,
    symbole: *const c_char,
    adresse: *mut c_void,
}

/// Le chargeur de programmes d'Android.
const CHARGEUR: &str = "/system/bin/linker64";
/// Au-delà, une compilation est arrêtée.
const LIMITE: Duration = Duration::from_secs(180);
/// Ce qu'il faut faire quand les outils manquent, suivi du dossier où les mettre.
const OU_PRENDRE: &str = "téléchargez outils.tar sur github.com/s1pierro/reflow, rubrique Releases, puis déposez-le dans";
/// La place à garder libre en plus des outils dépliés.
const RESERVE: u64 = 200 << 20;

/// Le guide pour écrire un module, posé à côté du contrat.
const GUIDE: (&str, &str) = ("guide.md", include_str!("../modules/guide.md"));

/// Le contrat, dans chaque langage : ces fichiers suivent la version de Reflow.
const CONTRATS: [(&str, &str); 3] = [
    ("contrat.h", include_str!("../modules/contrat.h")),
    ("contrat.hpp", include_str!("../modules/contrat.hpp")),
    ("contrat.rs", include_str!("../modules/contrat.rs")),
];

/// Les modules d'exemple, posés s'ils manquent : leur dossier, et leurs fichiers.
const EXEMPLES: [(&str, &[(&str, &str)]); 9] = [
    ("calculatrice", &[("module.json", include_str!("../modules/calculatrice/module.json")), ("icone.svg", include_str!("../modules/calculatrice/icone.svg")), ("module.rs", include_str!("../modules/calculatrice/module.rs"))]),
    ("minuteur", &[("module.json", include_str!("../modules/minuteur/module.json")), ("icone.svg", include_str!("../modules/minuteur/icone.svg")), ("module.c", include_str!("../modules/minuteur/module.c"))]),
    ("editeur", &[("module.json", include_str!("../modules/editeur/module.json")), ("icone.svg", include_str!("../modules/editeur/icone.svg")), ("icones/retablir.svg", include_str!("../modules/editeur/icones/retablir.svg")), ("modele.json", include_str!("../modules/editeur/modele.json")), ("modele.rs", include_str!("../modules/editeur/modele.rs")), ("modele.c", include_str!("../modules/editeur/modele.c")), ("modele.cpp", include_str!("../modules/editeur/modele.cpp")), ("module.rs", include_str!("../modules/editeur/module.rs"))]),
    ("explorateur", &[("module.json", include_str!("../modules/explorateur/module.json")), ("icone.svg", include_str!("../modules/explorateur/icone.svg")), ("module.rs", include_str!("../modules/explorateur/module.rs"))]),
    ("gestes", &[("module.json", include_str!("../modules/gestes/module.json")), ("icone.svg", include_str!("../modules/gestes/icone.svg")), ("module.rs", include_str!("../modules/gestes/module.rs"))]),
    ("notes", &[("module.json", include_str!("../modules/notes/module.json")), ("icone.svg", include_str!("../modules/notes/icone.svg")), ("module.rs", include_str!("../modules/notes/module.rs"))]),
    ("pannes", &[("module.json", include_str!("../modules/pannes/module.json")), ("icone.svg", include_str!("../modules/pannes/icone.svg")), ("module.rs", include_str!("../modules/pannes/module.rs"))]),
    ("radio", &[("module.json", include_str!("../modules/radio/module.json")), ("icone.svg", include_str!("../modules/radio/icone.svg")), ("module.rs", include_str!("../modules/radio/module.rs"))]),
    (
        "jeu",
        &[
            ("module.json", include_str!("../modules/jeu/module.json")),
            ("icone.svg", include_str!("../modules/jeu/icone.svg")),
            ("commun.h", include_str!("../modules/jeu/commun.h")),
            ("module.c", include_str!("../modules/jeu/module.c")),
            ("pieces/affichage.c", include_str!("../modules/jeu/pieces/affichage.c")),
            ("pieces/deplacement.c", include_str!("../modules/jeu/pieces/deplacement.c")),
            ("pieces/monde.c", include_str!("../modules/jeu/pieces/monde.c")),
            ("pieces/niveaux.c", include_str!("../modules/jeu/pieces/niveaux.c")),
            ("niveaux/1-ile.txt", include_str!("../modules/jeu/niveaux/1-ile.txt")),
            ("niveaux/2-montagne.txt", include_str!("../modules/jeu/niveaux/2-montagne.txt")),
            ("niveaux/3-archipel.txt", include_str!("../modules/jeu/niveaux/3-archipel.txt")),
            ("nuanceurs/eau.glsl", include_str!("../modules/jeu/nuanceurs/eau.glsl")),
        ],
    ),
];

/// Les exemples des versions passées, par leur empreinte (`empreinte_dossier`) : un dossier
/// resté exactement tel que Reflow l'avait posé suit la nouvelle version.
const EXEMPLES_PASSES: [(&str, u64); 39] = [("editeur", 0x73a5001bed1abb8b), ("calculatrice", 0xbe39e001cab85604), ("minuteur", 0x853ba01913d974fd), ("editeur", 0xdeaae6db40e7ba98), ("explorateur", 0x7e73435bbb9259d7), ("gestes", 0x98cdcc3018af0ca5), ("notes", 0x74a92f46ea9a6d68), ("pannes", 0x08e14b2e23c04cc4), ("radio", 0x4eb52f5be7f223e0), ("jeu", 0x8da3df1dedd398f6), ("editeur", 0xfa8d6c38e4d78e86), ("explorateur", 0xa9c3b05c3794c3b1), ("editeur", 0x61bcb90ee86b6191), ("calculatrice", 0x91f22af229420c41), ("gestes", 0x97a29c9545e3286c), ("notes", 0x1ad3d7d6f56a69ec), ("pannes", 0x2d6f475781c366de), ("editeur", 0xdffe6ad914fa4bc3), ("explorateur", 0xd4bb38ccf132c645), ("editeur", 0x4ba5d17f3ac04b8f), ("radio", 0x974b0516bc39fcf1), ("explorateur", 0x6fb533e357d1c535), ("explorateur", 0xf2823c160ce2744e), ("editeur", 0xb8f854758f3857fe), ("editeur", 0xb5a3be39a19a58a3), ("radio", 0xabea37eeafa974dc), ("jeu", 0xdd75602f9c8eb1ef), ("jeu", 0xac458f2216c54631), ("minuteur", 0x58842f9cc451b177), ("minuteur", 0x38175ba2791c66b7), ("minuteur", 0x7a7f0fccf9957d64), ("minuteur", 0xf9e9b945aae34208), ("notes", 0x665b5f818d1eef3c), ("gestes", 0x6a3c4ba0422090cc), ("minuteur", 0xad02461d395f0d16), ("jeu", 0x44565263ca030471), ("minuteur", 0x0c3d28ef9761264b), ("radio", 0xef46cabb21f5f24a), ("calculatrice", 0x5f373b4fffdc97ad)];

/// De même leurs descriptifs, chacun à part : on peut changer l'un sans l'autre.
const DESCRIPTIFS_PASSES: [(&str, u64); 12] = [("calculatrice", 0x4ab616629b629d43), ("minuteur", 0x0fac6bf7223333a3), ("editeur", 0xe3c26b083b7b4e38), ("explorateur", 0x7bd6940554830ba3), ("gestes", 0xdba13bacf3481fdf), ("notes", 0x7eee4a7596a68e29), ("pannes", 0x0227bd1c2f1b6188), ("radio", 0x18008a9529567f0d), ("jeu", 0x5183e697373df200), ("minuteur", 0xf748e135190545c9), ("radio", 0xc10a8906bc881cba), ("jeu", 0xf3bba7474a903e97)];

/// Le dossier des données d'un module, comme les niveaux d'un jeu : on y ajoute et on y change des
/// fichiers sans toucher au code, qui continue de suivre la version de Reflow.
const DONNEES: &str = "niveaux/";

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Langage {
    Rust,
    C,
    Cpp,
}

impl Langage {
    fn de(p: &Path) -> Option<Langage> {
        match p.extension()?.to_str()? {
            "rs" => Some(Langage::Rust),
            "c" => Some(Langage::C),
            "cpp" => Some(Langage::Cpp),
            _ => None,
        }
    }
}

/// Un morceau à compiler : le module lui-même, ou une de ses pièces.
#[derive(Debug)]
struct Source {
    /// `module` ou `module.piece`, sans l'empreinte ni l'heure.
    fichier: String,
    /// Le nom de la pièce ; vide pour le module lui-même.
    piece: String,
    langage: Langage,
    chemin: PathBuf,
    empreinte: u64,
}

/// Un morceau compilé.
#[derive(Clone, Debug)]
pub struct Unite {
    pub nom: String,
    pub empreinte: u64,
    pub so: PathBuf,
    pub cpp: bool,
}

/// Un module compilé : lui-même et ses pièces, ou l'erreur qui l'en a empêché.
#[derive(Debug)]
pub struct Livraison {
    pub module: String,
    pub unites: Result<(Unite, Vec<Unite>), String>,
    /// Ce qui a été compilé, et en combien de temps ; vide si tout l'était déjà.
    pub dit: String,
    /// Combien de temps cela a pris, et les erreurs du compilateur (`compilation::fautes`).
    pub secondes: f32,
    pub fautes: String,
    /// Celle que dit son descriptif ; vide s'il ne dit rien.
    pub version: String,
    /// Ses nuanceurs, `nuanceurs/*.glsl` : leur nom et leur texte.
    pub nuanceurs: Vec<(String, String)>,
    /// Ses sons, `sons/*.wav` : leur nom et leur fichier.
    pub sons: Vec<(String, Arc<Vec<u8>>)>,
}

impl Livraison {
    fn de(module: &str, unites: Result<(Unite, Vec<Unite>), String>, dit: String) -> Livraison {
        Livraison { module: module.into(), unites, dit, secondes: 0.0, fautes: String::new(), version: String::new(), nuanceurs: Vec::new(), sons: Vec::new() }
    }
}

/// Pourquoi un morceau n'a pas compilé : en bref, et tout ce qu'a dit le compilateur.
struct Echec {
    dit: String,
    journal: String,
}

impl From<String> for Echec {
    fn from(dit: String) -> Echec {
        Echec { dit, journal: String::new() }
    }
}

/// Où l'atelier travaille.
#[derive(Clone, Debug)]
pub struct Lieux {
    /// Le dossier privé de l'application.
    pub interne: PathBuf,
    /// Le dossier des bibliothèques natives de l'APK, où est le relais.
    pub programmes: PathBuf,
    /// Le dossier de Reflow dans le stockage partagé.
    pub partage: PathBuf,
}

impl Lieux {
    pub fn outils(&self) -> PathBuf {
        self.interne.join("outils")
    }
    fn travail(&self) -> PathBuf {
        self.interne.join("travail")
    }
    pub fn modules(&self) -> PathBuf {
        self.interne.join("modules")
    }
    pub fn archive(&self) -> PathBuf {
        self.partage.join("outils.tar")
    }
    pub fn sources(&self) -> PathBuf {
        self.partage.join("modules")
    }
    /// La version en place de chaque module, et la précédente.
    pub fn versions(&self) -> PathBuf {
        self.interne.join("versions.txt")
    }
    /// Les exemplaires ouverts et leur état.
    pub fn espace(&self) -> PathBuf {
        self.partage.join("espace.txt")
    }
}

/// Le dossier d'où cette bibliothèque a été chargée : celui des programmes de l'APK.
pub fn dossier_programmes() -> Option<PathBuf> {
    let mut i = DlInfo { fichier: std::ptr::null(), base: std::ptr::null_mut(), symbole: std::ptr::null(), adresse: std::ptr::null_mut() };
    unsafe {
        if dladdr(dossier_programmes as *const c_void, &mut i) == 0 || i.fichier.is_null() {
            return None;
        }
        Path::new(&*CStr::from_ptr(i.fichier).to_string_lossy()).parent().map(|p| p.to_path_buf())
    }
}

#[derive(Clone, Debug, Default)]
pub struct Suivi {
    /// L'étape en cours ; rien si l'atelier est libre.
    pub etape: Option<String>,
    /// La version des outils installés.
    pub outils: Option<String>,
    pub erreur: Option<String>,
}

impl Suivi {
    /// En texte ; le noyau dit la suite.
    pub fn texte(&self) -> String {
        let mut r = format!("atelier {}\noutils {}\n", self.etape.as_deref().unwrap_or("libre"), self.outils.as_deref().unwrap_or("non installés"));
        if let Some(e) = &self.erreur {
            r += &format!("erreur {e}\n");
        }
        r
    }
}

#[derive(Default)]
struct Etat {
    suivi: Suivi,
    /// Les modules que ce passage va livrer, dits avant le premier.
    attendus: Option<Vec<String>>,
    livraisons: Vec<Livraison>,
    /// L'atelier vient de finir : le noyau peut écrire `atelier.txt`.
    fini: bool,
}

#[derive(Default)]
pub struct Atelier {
    etat: Arc<Mutex<Etat>>,
}

fn verrou(e: &Mutex<Etat>) -> MutexGuard<'_, Etat> {
    e.lock().unwrap_or_else(|p| p.into_inner())
}

impl Atelier {
    pub fn suivi(&self) -> Suivi {
        verrou(&self.etat).suivi.clone()
    }

    /// Relit la version des outils installés.
    pub fn relever(&self, l: &Lieux) {
        let v = version(l);
        verrou(&self.etat).suivi.outils = v;
    }

    /// Installe les outils s'il le faut, compile les modules, dans un fil à part.
    /// Ils se prennent avec `prendre`. `montrer` est appelé quand il y a du nouveau à dessiner.
    /// `seul` : ne s'occuper que de ce module.
    pub fn lancer(&self, l: Lieux, seul: Option<String>, montrer: fn()) -> Result<(), String> {
        {
            let mut e = verrou(&self.etat);
            if e.suivi.etape.is_some() {
                return Err("l'atelier travaille déjà".into());
            }
            e.suivi.etape = Some("préparation".into());
            e.suivi.erreur = None;
        }
        let etat = self.etat.clone();
        let fil = std::thread::Builder::new().name("atelier".into()).spawn(move || {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| tout_faire(&etat, &l, seul.as_deref(), montrer))).unwrap_or_else(|_| Err("l'atelier s'est arrêté sur une erreur interne".into()));
            {
                let mut e = verrou(&etat);
                e.suivi.erreur = r.err();
                e.suivi.etape = None;
                e.fini = true;
            }
            montrer();
        });
        fil.map(|_| ()).map_err(|e| {
            verrou(&self.etat).suivi.etape = None;
            format!("fil de l'atelier : {e}")
        })
    }

    /// Vrai s'il ne fait rien, et que tout ce qu'il a fait est pris.
    pub fn libre(&self) -> bool {
        let e = verrou(&self.etat);
        e.suivi.etape.is_none() && e.livraisons.is_empty() && !e.fini
    }

    /// Les modules compilés depuis la dernière fois ; et vrai, une fois, quand l'atelier a fini.
    pub fn prendre(&self) -> (Vec<Livraison>, bool) {
        let mut e = verrou(&self.etat);
        (std::mem::take(&mut e.livraisons), std::mem::take(&mut e.fini))
    }

    /// Les modules du passage en cours, une fois. À demander après `prendre` : ils sont connus
    /// avant la première livraison.
    pub fn attendus(&self) -> Option<Vec<String>> {
        verrou(&self.etat).attendus.take()
    }
}

fn version(l: &Lieux) -> Option<String> {
    std::fs::read_to_string(l.outils().join("version.txt")).ok().map(|s| s.trim().to_string())
}

fn etape(etat: &Mutex<Etat>, montrer: fn(), s: String) {
    verrou(etat).suivi.etape = Some(s);
    montrer();
}

fn dossier(p: &Path) -> Result<(), String> {
    std::fs::create_dir_all(p).map_err(|e| format!("{} : {e}", p.display()))
}

fn tout_faire(etat: &Mutex<Etat>, l: &Lieux, seul: Option<&str>, montrer: fn()) -> Result<(), String> {
    installer(etat, l, montrer)?;
    poser_sources(l)?;
    dossier(&l.modules())?;
    let _ = std::fs::remove_dir_all(l.travail());
    dossier(&l.travail())?;
    let outils = version(l).unwrap_or_default();
    let projets = chercher(&l.sources(), &outils)?;
    let registre = Registre::lire(&l.versions(), &l.modules());
    let choisis: Vec<_> = projets.iter().filter(|p| seul.is_none_or(|s| p.0 == s)).collect();
    verrou(etat).attendus = Some(choisis.iter().map(|p| p.0.clone()).collect());
    for (nom, sources) in choisis {
        // Une erreur dans un module n'arrête pas les autres
        let d = descriptif::relire(&l.sources(), nom);
        let convient = d.exige().map_or(Ok(()), Err);
        let mut version = d.version;
        let mut livraison = match convient.and(sources.as_ref().map_err(String::clone)) {
            Ok(s) => match registre.gardee(nom, signature(s.iter().map(|s| s.empreinte))) {
                Some(mut pieces) => {
                    version = registre.numero(nom);
                    Livraison::de(nom, Ok((pieces.remove(0), pieces)), "Version précédente, gardée jusqu'à ce que ses sources changent.".into())
                }
                None => livrer(etat, l, montrer, nom, s),
            },
            Err(e) => Livraison::de(nom, Err(e), String::new()),
        };
        livraison.version = version;
        livraison.nuanceurs = nuanceurs(&l.sources().join(nom));
        livraison.sons = sons(&l.sources().join(nom));
        verrou(etat).livraisons.push(livraison);
        montrer();
    }
    // Relu : le noyau a pu y retenir une version pendant ce temps
    nettoyer(&l.modules(), &projets, &Registre::lire(&l.versions(), &l.modules()));
    Ok(())
}

/// Les modules déjà compilés, tels qu'ils étaient en place : de quoi les relancer sans l'atelier.
/// Un module dont le dossier n'existe plus ne revient pas.
pub fn deja_en_place(l: &Lieux, registre: &Registre) -> Vec<Livraison> {
    let la = registre.en_place().filter(|(nom, _)| l.sources().join(nom).is_dir());
    la.map(|(nom, mut jeu)| Livraison { version: registre.numero(&nom), nuanceurs: nuanceurs(&l.sources().join(&nom)), sons: sons(&l.sources().join(&nom)), ..Livraison::de(&nom, Ok((jeu.remove(0), jeu)), String::new()) }).collect()
}

/// Compile ce qui doit l'être d'un module. Tous ses morceaux, ou aucun.
fn livrer(etat: &Mutex<Etat>, l: &Lieux, montrer: fn(), nom: &str, sources: &[Source]) -> Livraison {
    let mut dit = Vec::new();
    let mut unites = Vec::new();
    let mut secondes = 0.0;
    for s in sources {
        let so = match deja_compile(&l.modules(), s) {
            Some(so) => so,
            None => {
                etape(etat, montrer, format!("compilation de {}", s.fichier));
                let debut = Instant::now();
                match compiler(l, s) {
                    Ok(so) => {
                        let ko = std::fs::metadata(&so).map_or(0, |m| m.len().div_ceil(1024));
                        let quoi = if s.piece.is_empty() { "module".to_string() } else { format!("pièce {}", s.piece) };
                        let duree = debut.elapsed().as_secs_f32();
                        secondes += duree;
                        dit.push(format!("{quoi} en {duree:.1} s, {ko} Ko"));
                        so
                    }
                    // Sans le chemin du dossier des modules, qui se répète à chaque ligne
                    Err(e) => {
                        let fautes = crate::compilation::fautes(&e.journal, &l.sources(), s.langage == Langage::Rust);
                        return Livraison { fautes, ..Livraison::de(nom, Err(e.dit.replace(&format!("{}/", l.sources().display()), "")), String::new()) };
                    }
                }
            }
        };
        let u = if s.piece.is_empty() { nom } else { &s.piece };
        unites.push(Unite { nom: u.into(), empreinte: s.empreinte, so, cpp: s.langage == Langage::Cpp });
    }
    let dit = if dit.is_empty() { dit.concat() } else { format!("Compilé : {}.", dit.join(" ; ")) };
    let module = unites.remove(0);
    Livraison { secondes, ..Livraison::de(nom, Ok((module, unites)), dit) }
}

/// Les nuanceurs d'un module. Le processeur graphique les lit tels quels : rien à compiler ici.
fn nuanceurs(d: &Path) -> Vec<(String, String)> {
    let v = lister(&d.join("nuanceurs")).unwrap_or_default();
    v.into_iter().filter_map(|(n, p)| Some((n.strip_suffix(".glsl").filter(|n| !n.starts_with('.'))?.to_string(), String::from_utf8_lossy(&std::fs::read(p).ok()?).into_owned()))).collect()
}

/// Les sons d'un module, tels quels : le mixeur les lit quand le module les demande.
fn sons(d: &Path) -> Vec<(String, Arc<Vec<u8>>)> {
    let v = lister(&d.join("sons")).unwrap_or_default();
    v.into_iter().filter_map(|(n, p)| Some((n.strip_suffix(".wav").filter(|n| !n.starts_with('.'))?.to_string(), Arc::new(std::fs::read(p).ok()?)))).collect()
}

/// Une empreinte de 64 bits (FNV-1a), la même d'un lancement à l'autre.
struct Empreinte(u64);

impl Empreinte {
    fn ajouter(mut self, nom: &str, contenu: &[u8]) -> Empreinte {
        for b in nom.bytes().chain([0]).chain((contenu.len() as u64).to_le_bytes()).chain(contenu.iter().copied()) {
            self.0 = (self.0 ^ b as u64).wrapping_mul(0x0100_0000_01b3);
        }
        self
    }
}

type Projets = Vec<(String, Result<Vec<Source>, String>)>;

/// Les modules du dossier des sources, chacun avec ses morceaux : le module d'abord, puis ses
/// pièces par ordre alphabétique.
fn chercher(sources: &Path, outils: &str) -> Result<Projets, String> {
    let mut r = Vec::new();
    for (nom, d) in lister(sources)? {
        if d.is_dir() && !nom.starts_with('.') {
            r.push((nom.clone(), morceaux(&nom, &d, outils)));
        }
    }
    Ok(r)
}

fn lister(d: &Path) -> Result<Vec<(String, PathBuf)>, String> {
    let e = std::fs::read_dir(d).map_err(|e| format!("{} : {e}", d.display()))?;
    let mut v: Vec<_> = e.flatten().map(|e| (e.file_name().to_string_lossy().into_owned(), e.path())).collect();
    v.sort();
    Ok(v)
}

fn morceaux(nom: &str, d: &Path, outils: &str) -> Result<Vec<Source>, String> {
    let bon = |n: &str| !n.is_empty() && n.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    if !bon(nom) {
        return Err(format!("« {nom} » : lettres sans accent, chiffres, - et _ seulement"));
    }
    let lire = |p: &Path| std::fs::read(p).map_err(|e| format!("{} : {e}", p.display()));
    let base = || CONTRATS.iter().fold(Empreinte(0xcbf2_9ce4_8422_2325).ajouter("outils", outils.as_bytes()), |e, (n, t)| e.ajouter(n, t.as_bytes()));
    // Le module dépend de tous ses fichiers, sauf son icône et son descriptif, que Reflow lit
    // elle-même ; une pièce d'elle-même et de `commun`
    let (mut tout, mut commun, mut module) = (base(), base(), None);
    for (n, p) in lister(d)?.into_iter().filter(|(n, p)| p.is_file() && !n.starts_with('.') && n != "icone.svg" && n != FICHIER) {
        let c = lire(&p)?;
        tout = tout.ajouter(&n, &c);
        if n.starts_with("commun.") {
            commun = commun.ajouter(&n, &c);
        }
        if let (Some(l), Some("module")) = (Langage::de(&p), p.file_stem().and_then(OsStr::to_str)) {
            if module.replace((l, p)).is_some() {
                return Err("il y a plusieurs fichiers « module »".into());
            }
        }
    }
    let (langage, chemin) = module.ok_or("il manque module.rs, module.c ou module.cpp")?;
    let mut r = vec![Source { fichier: nom.into(), piece: String::new(), langage, chemin, empreinte: tout.0 }];
    let pieces = d.join("pieces");
    for (n, p) in if pieces.is_dir() { lister(&pieces)? } else { Vec::new() } {
        let Some(langage) = Langage::de(&p).filter(|_| !n.starts_with('.')) else { continue };
        let piece = p.file_stem().and_then(OsStr::to_str).unwrap_or_default().to_string();
        if !bon(&piece) {
            return Err(format!("pièce « {n} » : lettres sans accent, chiffres, - et _ seulement"));
        }
        if r.iter().any(|s| s.piece == piece) {
            return Err(format!("il y a deux pièces « {piece} »"));
        }
        let empreinte = Empreinte(commun.0).ajouter(&n, &lire(&p)?).0;
        r.push(Source { fichier: format!("{nom}.{piece}"), piece, langage, chemin: p, empreinte });
    }
    Ok(r)
}

/// Le morceau et l'empreinte que dit le nom d'une bibliothèque compilée.
pub fn lire_nom(n: &str) -> Option<(&str, u64)> {
    let (reste, heure) = n.strip_suffix(".so")?.rsplit_once('-')?;
    let (fichier, e) = reste.rsplit_once('-')?;
    (e.len() == 16 && heure.bytes().all(|b| b.is_ascii_digit())).then_some(())?;
    Some((fichier, u64::from_str_radix(e, 16).ok()?))
}

fn deja_compile(modules: &Path, s: &Source) -> Option<PathBuf> {
    lister(modules).ok()?.into_iter().find(|(n, _)| lire_nom(n) == Some((s.fichier.as_str(), s.empreinte))).map(|(_, p)| p)
}

/// Déplie les outils dans le dossier privé, si l'archive en apporte d'autres que ceux
/// déjà installés. L'archive peut être effacée ensuite.
fn installer(etat: &Mutex<Etat>, l: &Lieux, montrer: fn()) -> Result<(), String> {
    let (archive, la) = (l.archive(), version(l));
    if !archive.exists() {
        return match la {
            Some(_) => Ok(()),
            None => Err(format!("les outils manquent : {OU_PRENDRE} {}", l.partage.display())),
        };
    }
    let neuve = archive::premier(&archive, "version.txt")?.trim().to_string();
    if la.as_ref() == Some(&neuve) {
        return Ok(());
    }
    dossier(&l.interne)?;
    let total = std::fs::metadata(&archive).map_err(|e| e.to_string())?.len().max(1);
    if let Some(libre) = place_libre(&l.interne).filter(|p| *p < total + RESERVE) {
        return Err(format!("pas assez de place pour les outils : {} Mo libres, {} Mo nécessaires", libre >> 20, (total + RESERVE) >> 20));
    }
    // Dépliés à côté, puis mis en place d'un coup : une installation coupée ne laisse
    // pas des outils à moitié là
    let neufs = l.interne.join("outils-neufs");
    let _ = std::fs::remove_dir_all(&neufs);
    let mut dit = 101;
    let r = archive::deplier(&archive, &neufs, |o| {
        let p = o * 100 / total;
        if p != dit {
            dit = p;
            etape(etat, montrer, format!("installation des outils, {p} %"));
        }
    });
    if let Err(e) = r {
        let _ = std::fs::remove_dir_all(&neufs);
        return Err(e);
    }
    let _ = std::fs::remove_dir_all(l.outils());
    std::fs::rename(&neufs, l.outils()).map_err(|e| format!("mise en place des outils : {e}"))?;
    verrou(etat).suivi.outils = Some(neuve);
    Ok(())
}

fn place_libre(p: &Path) -> Option<u64> {
    let c = CString::new(p.to_string_lossy().as_bytes()).ok()?;
    // struct statvfs : f_bsize, f_frsize, f_blocks, f_bfree, f_bavail… en 64 bits
    let mut v = [0u64; 32];
    (unsafe { statvfs(c.as_ptr(), v.as_mut_ptr()) } == 0).then(|| v[4].saturating_mul(v[1]))
}

/// L'empreinte de tous les fichiers d'un module, sauf son descriptif et ses données, dans l'ordre de
/// leurs noms ; rien s'il ne se lit pas en entier.
fn empreinte_dossier(d: &Path) -> Option<u64> {
    fn ajouter(d: &Path, prefixe: &str, mut e: Empreinte) -> Option<Empreinte> {
        for (n, p) in lister(d).ok()? {
            let nom = format!("{prefixe}{n}");
            if nom == FICHIER || format!("{nom}/") == DONNEES {
                continue;
            }
            e = if p.is_dir() { ajouter(&p, &format!("{nom}/"), e)? } else { e.ajouter(&nom, &std::fs::read(&p).ok()?) };
        }
        Some(e)
    }
    ajouter(d, "", Empreinte(0xcbf2_9ce4_8422_2325)).map(|e| e.0)
}

/// L'empreinte qu'aurait le dossier de cet exemple, sitôt posé (`empreinte_dossier`).
fn empreinte_exemple(fichiers: &[(&str, &str)]) -> u64 {
    let mut l: Vec<_> = fichiers.iter().filter(|f| f.0 != FICHIER && !f.0.starts_with(DONNEES)).collect();
    // Dossier par dossier, comme ils se lisent sur le disque
    l.sort_by_key(|f| f.0.split('/').collect::<Vec<_>>());
    l.into_iter().fold(Empreinte(0xcbf2_9ce4_8422_2325), |e, (n, t)| e.ajouter(n, t.as_bytes())).0
}

/// Pose les modules d'exemple dont le dossier manque, et met à jour ceux dont personne n'a touché
/// le code ; un module modifié reste comme il est. Un descriptif retouché est gardé, sauf sa
/// version, qui suit le code ; un fichier de données aussi, tel quel. Le contrat suit la version de
/// Reflow.
fn poser_sources(l: &Lieux) -> Result<(), String> {
    let ecrire = |p: PathBuf, t: &str| {
        dossier(p.parent().unwrap_or(Path::new("/")))?;
        std::fs::write(&p, t).map_err(|e| format!("{} : {e}", p.display()))
    };
    for (n, t) in CONTRATS.into_iter().chain([GUIDE]) {
        ecrire(l.sources().join(n), t)?;
    }
    for (nom, fichiers) in EXEMPLES {
        let d = l.sources().join(nom);
        let ici = if d.exists() { empreinte_dossier(&d) } else { None };
        let a_jour = ici == Some(empreinte_exemple(fichiers));
        let a_poser = !d.exists() || ici.is_some_and(|e| EXEMPLES_PASSES.contains(&(nom, e)));
        for (n, t) in fichiers {
            let p = d.join(n);
            // Un fichier de données déjà là reste tel quel ; il en vient de nouveaux avec le code
            if n.starts_with(DONNEES) && p.exists() {
                continue;
            }
            if *n != FICHIER {
                if a_poser {
                    ecrire(p, t)?;
                }
                continue;
            }
            match std::fs::read_to_string(&p) {
                _ if !a_poser && !a_jour => {}
                Ok(ici) if ici == *t => {}
                Ok(ici) if DESCRIPTIFS_PASSES.contains(&(nom, Empreinte(0xcbf2_9ce4_8422_2325).ajouter(n, ici.as_bytes()).0)) => ecrire(p, t)?,
                Ok(ici) if a_poser => ecrire(p, &descriptif::numeroter(&ici, t))?,
                Ok(_) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => ecrire(p, t)?,
                Err(_) => {}
            }
        }
    }
    Ok(())
}

/// Un des outils, ouvert par le chargeur du système.
fn outil(l: &Lieux, nom: &str) -> Command {
    let o = l.outils();
    let mut c = Command::new(CHARGEUR);
    c.arg(o.join("bin").join(nom));
    c.env("LD_LIBRARY_PATH", o.join("lib")).env("TMPDIR", l.travail()).env("HOME", l.travail()).env("REFLOW_LIEUR", o.join("bin/lld"));
    c.current_dir(l.travail());
    c
}

/// Compile un morceau ; rend la bibliothèque produite, sous un nom neuf.
fn compiler(l: &Lieux, s: &Source) -> Result<PathBuf, Echec> {
    let o = l.outils();
    let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
    let so = l.modules().join(format!("{}-{:016x}-{n}.so", s.fichier, s.empreinte));
    // Produite à côté : une compilation coupée ne passe pas pour une bibliothèque finie
    let neuf = l.modules().join("en-cours.tmp");
    let _ = std::fs::remove_file(&neuf);
    if s.langage == Langage::Rust {
        let mut c = outil(l, "rustc");
        c.arg("--sysroot").arg(&o).args(["--edition", "2021", "--crate-type", "cdylib", "--crate-name"]);
        c.arg(format!("m_{}", s.fichier.replace(['-', '.'], "_")));
        c.args(["--color", "never", "-C", "opt-level=2", "-C", "panic=unwind", "-C", "linker-flavor=ld.lld"]);
        // Les messages disent « compteur-rust/module.rs », sans le chemin du dossier
        c.arg(format!("--remap-path-prefix={}/=", l.sources().display()));
        c.arg("-C").arg(format!("linker={}", l.programmes.join("librelais.so").display()));
        c.arg("-L").arg(format!("native={}", o.join("lier").display())).args(["-L", "native=/system/lib64"]);
        c.arg("-o").arg(&neuf).arg(&s.chemin);
        executer(c, l, "rustc")?;
    } else {
        let cpp = s.langage == Langage::Cpp;
        let entetes = o.join("include/c++/v1");
        if cpp && !entetes.exists() {
            return Err(format!("ces outils ne savent pas compiler le C++ : {OU_PRENDRE} {}", l.partage.display()).into());
        }
        let objet = l.travail().join("morceau.o");
        let mut c = outil(l, "clang");
        c.args([if cpp { "--driver-mode=g++" } else { "--driver-mode=gcc" }, "-target", "aarch64-linux-android26", "-fno-color-diagnostics", "-Wall", "-O2", "-fPIC", "-nostdlibinc"]);
        c.arg("-resource-dir").arg(o.join("lib/clang"));
        if cpp {
            // Avant ceux du C, qu'ils complètent
            c.args(["-std=c++20", "-nostdinc++", "-isystem"]).arg(entetes);
        }
        c.arg("-isystem").arg(o.join("include/aarch64-linux-android")).arg("-isystem").arg(o.join("include"));
        c.arg("-I").arg(l.sources()).arg("-c").arg(&s.chemin).arg("-o").arg(&objet);
        executer(c, l, "clang")?;
        let mut c = outil(l, "lld");
        // --eh-frame-hdr : sans lui, une exception C++ ne serait pas rattrapée
        c.args(["-flavor", "gnu", "-shared", "--eh-frame-hdr", "--no-undefined", "-o"]).arg(&neuf).arg(&objet);
        if cpp {
            c.arg(o.join("lib/libc++_shared.so"));
        }
        c.args(["-L/system/lib64", "-lm", "-lc"]).arg(o.join("lier/libbuiltins.a"));
        executer(c, l, "lld")?;
    }
    std::fs::rename(&neuf, &so).map_err(|e| format!("la compilation n'a rien produit : {e}"))?;
    Ok(so)
}

/// Lance un programme et attend sa fin ; en cas d'échec, rend la fin de ce qu'il a dit.
fn executer(mut c: Command, l: &Lieux, nom: &str) -> Result<(), Echec> {
    let journal = l.travail().join(format!("{nom}.txt"));
    let f = File::create(&journal).map_err(|e| format!("{} : {e}", journal.display()))?;
    let f2 = f.try_clone().map_err(|e| e.to_string())?;
    let mut p = c.stdin(Stdio::null()).stdout(f).stderr(f2).spawn().map_err(|e| format!("{nom} ne se lance pas : {e}"))?;
    let debut = Instant::now();
    let statut = loop {
        if let Some(s) = p.try_wait().map_err(|e| e.to_string())? {
            break s;
        }
        if debut.elapsed() > LIMITE {
            let _ = p.kill();
            let _ = p.wait();
            return Err(format!("{nom} arrêté après {} s", LIMITE.as_secs()).into());
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    if statut.success() {
        return Ok(());
    }
    let dit = std::fs::read(&journal).map(|v| String::from_utf8_lossy(&v).trim().to_string()).unwrap_or_default();
    Err(Echec { dit: format!("{nom} ({statut})\n{}", couper(&dit, 1500)), journal: dit })
}

/// Le début d'un texte, au plus `n` caractères : la première erreur est la bonne.
fn couper(s: &str, n: usize) -> String {
    match s.char_indices().nth(n) {
        Some((i, _)) => format!("{}…", &s[..i]),
        None => s.to_string(),
    }
}

/// Efface les bibliothèques qui ne correspondent plus à aucune source : celles encore ouvertes
/// restent en mémoire, mais ne prennent plus de place sur le disque. Un module qui n'a pas
/// compilé garde les siennes, et la version précédente de chacun reste là.
fn nettoyer(modules: &Path, projets: &Projets, registre: &Registre) {
    for (n, p) in lister(modules).unwrap_or_default() {
        let Some((fichier, e)) = lire_nom(&n) else {
            // Une bibliothèque de la 0.3, sans empreinte, ou une compilation coupée
            let _ = std::fs::remove_file(p);
            continue;
        };
        let nom = fichier.split('.').next().unwrap_or(fichier);
        let garder = match projets.iter().find(|(m, _)| m == nom) {
            Some((_, Ok(s))) => {
                let actuelles = || s.iter().all(|s| deja_compile(modules, s).is_some());
                s.iter().any(|s| (s.fichier.as_str(), s.empreinte) == (fichier, e)) || registre.retient(nom, &n) || !actuelles()
            }
            Some((_, Err(_))) => true,
            None => false,
        };
        if !garder {
            let _ = std::fs::remove_file(p);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::noyau::Noyau;

    fn lieux(nom: &str) -> Lieux {
        let d = std::env::temp_dir().join(format!("reflow-atelier-{nom}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("partage")).unwrap();
        Lieux { interne: d.join("interne"), programmes: d.join("programmes"), partage: d.join("partage") }
    }

    fn attendre(a: &Atelier) -> Suivi {
        while a.suivi().etape.is_some() {
            std::thread::sleep(Duration::from_millis(20));
        }
        a.suivi()
    }

    #[test]
    fn sans_outils_l_atelier_le_dit() {
        let l = lieux("sans-outils");
        let a = Atelier::default();
        a.lancer(l.clone(), None, || ()).unwrap();
        assert!(attendre(&a).erreur.unwrap().contains("les outils manquent"));
        assert!(a.prendre().1 && !a.prendre().1);
        std::fs::remove_dir_all(l.partage.parent().unwrap()).unwrap();
    }

    /// Les deux compteurs d'essai, un module et sa pièce : ils ne sont plus fournis.
    fn poser_compteurs(l: &Lieux) {
        for (f, t) in [
            ("compteur-rust/module.rs", include_str!("../essais/compteur-rust/module.rs")),
            ("compteur-rust/commun.rs", include_str!("../essais/compteur-rust/commun.rs")),
            ("compteur-rust/pieces/pas.rs", include_str!("../essais/compteur-rust/pieces/pas.rs")),
            ("compteur-rust/module.json", include_str!("../essais/compteur-rust/module.json")),
            ("compteur-c/module.c", include_str!("../essais/compteur-c/module.c")),
            ("compteur-c/commun.h", include_str!("../essais/compteur-c/commun.h")),
            ("compteur-c/pieces/pas.cpp", include_str!("../essais/compteur-c/pieces/pas.cpp")),
            ("compteur-c/module.json", include_str!("../essais/compteur-c/module.json")),
        ] {
            let p = l.sources().join(f);
            dossier(p.parent().unwrap()).unwrap();
            std::fs::write(p, t).unwrap();
        }
    }

    #[test]
    fn les_sources_modifiees_sont_gardees() {
        let l = lieux("sources");
        poser_sources(&l).unwrap();
        let d = l.sources().join("jeu");
        std::fs::write(d.join("module.c"), "à moi").unwrap();
        std::fs::remove_file(d.join("pieces/monde.c")).unwrap();
        poser_sources(&l).unwrap();
        assert!(EXEMPLES_PASSES.iter().all(|(n, _)| EXEMPLES.iter().any(|p| p.0 == *n)));
        assert_eq!(std::fs::read_to_string(d.join("module.c")).unwrap(), "à moi");
        assert!(!d.join("pieces/monde.c").exists());
        std::fs::remove_dir_all(l.partage.parent().unwrap()).unwrap();
    }

    #[test]
    fn un_niveau_change_ne_change_pas_le_code() {
        let l = lieux("niveaux");
        poser_sources(&l).unwrap();
        let (d, fichiers) = (l.sources().join("jeu"), EXEMPLES.iter().find(|e| e.0 == "jeu").unwrap().1);
        std::fs::write(d.join("niveaux/1-ile.txt"), "à moi").unwrap();
        std::fs::write(d.join("niveaux/neuf.txt"), "à moi").unwrap();
        assert_eq!(empreinte_dossier(&d), Some(empreinte_exemple(fichiers)));
        poser_sources(&l).unwrap();
        assert_eq!(std::fs::read_to_string(d.join("niveaux/1-ile.txt")).unwrap(), "à moi");
        std::fs::remove_dir_all(l.partage.parent().unwrap()).unwrap();
    }

    #[test]
    fn un_exemple_jamais_touche_suit_la_version() {
        let l = lieux("exemples");
        let d = l.sources().join("compteur-c");
        std::fs::create_dir_all(d.join("pieces")).unwrap();
        for (n, t) in [("commun.h", "a"), ("module.c", "b"), ("pieces/pas.cpp", "c")] {
            std::fs::write(d.join(n), t).unwrap();
        }
        // L'ordre et les noms comptent, comme pour les empreintes notées dans EXEMPLES_PASSES
        let e = Empreinte(0xcbf2_9ce4_8422_2325).ajouter("commun.h", b"a").ajouter("module.c", b"b").ajouter("pieces/pas.cpp", b"c").0;
        assert_eq!(empreinte_dossier(&d), Some(e));
        std::fs::write(d.join("notes.txt"), "").unwrap();
        assert_ne!(empreinte_dossier(&d), Some(e));
        std::fs::remove_dir_all(l.partage.parent().unwrap()).unwrap();
    }

    #[test]
    fn l_empreinte_suit_ce_dont_un_morceau_depend() {
        let l = lieux("empreintes");
        poser_compteurs(&l);
        let e = || -> Vec<u64> {
            let p = chercher(&l.sources(), "outils").unwrap();
            assert_eq!(p.iter().map(|p| p.0.as_str()).collect::<Vec<_>>(), ["compteur-c", "compteur-rust"]);
            p[1].1.as_ref().unwrap().iter().map(|s| s.empreinte).collect()
        };
        let ajouter = |f: &str| {
            let p = l.sources().join("compteur-rust").join(f);
            std::fs::write(&p, std::fs::read_to_string(&p).unwrap() + "// x\n").unwrap();
        };
        let a = e();
        assert_eq!(a, e());
        ajouter("pieces/pas.rs");
        let b = e();
        assert!(a[0] == b[0] && a[1] != b[1]);
        ajouter("module.rs");
        let c = e();
        assert!(b[0] != c[0] && b[1] == c[1]);
        ajouter("commun.rs");
        let d = e();
        assert!(c[0] != d[0] && c[1] != d[1]);
        std::fs::write(l.sources().join("compteur-rust/module.c"), "").unwrap();
        assert!(chercher(&l.sources(), "").unwrap()[1].1.as_ref().unwrap_err().contains("plusieurs"));
        std::fs::remove_dir_all(l.partage.parent().unwrap()).unwrap();
    }

    #[test]
    fn le_nom_d_une_bibliotheque_se_relit() {
        assert_eq!(lire_nom("a-b.c-00000000000000ff-123.so"), Some(("a-b.c", 255)));
        assert_eq!(lire_nom("essai-rust-1798300000000.so"), None);
    }

    /// Toute la chaîne, avec les vrais outils (dans Termux) :
    /// REFLOW_OUTILS=<outils.tar> REFLOW_RELAIS=<relais> cargo test chaine -- --ignored
    #[test]
    #[ignore]
    fn chaine_complete() {
        let l = lieux("chaine");
        let (tar, relais) = (std::env::var("REFLOW_OUTILS").unwrap(), std::env::var("REFLOW_RELAIS").unwrap());
        dossier(&l.programmes).unwrap();
        std::fs::copy(relais, l.programmes.join("librelais.so")).unwrap();
        std::os::unix::fs::symlink(tar, l.archive()).unwrap();
        poser_compteurs(&l);
        let a = Atelier::default();
        let mut n = Noyau::default();
        n.retrouver(&l.espace());
        let tour = |n: &mut Noyau| {
            a.lancer(l.clone(), None, || ()).unwrap();
            let s = attendre(&a);
            assert!(s.erreur.is_none(), "{:?}", s.erreur);
            a.prendre().0.into_iter().for_each(|x| n.livrer(x, &l.outils()));
            println!("{}", n.texte());
        };
        let changer = |f: &str, de: &str, en: &str| {
            let p = l.sources().join(f);
            let t = std::fs::read_to_string(&p).unwrap();
            assert!(t.contains(de), "{de}");
            std::fs::write(p, t.replace(de, en)).unwrap();
        };
        let mut b = crate::banc::Banc::new();
        let mut toucher = |n: &mut Noyau, quoi: &str| ["compteur-c", "compteur-rust"].iter().for_each(|m| b.toucher(n, m, 1, quoi));
        // Les autres exemples ne comptent rien
        let compteurs = |v: Vec<crate::noyau::VueModule>| v.into_iter().filter(|m| m.nom.starts_with("compteur")).collect::<Vec<_>>();
        let vu = |n: &Noyau, quoi: &str| assert!(compteurs(n.vues()).iter().all(|m| m.exemplaires[0].ligne == quoi), "{}", n.texte());

        dossier(&l.modules()).unwrap();
        std::fs::write(l.modules().join("essai-c-1798300000000.so"), "").unwrap();
        tour(&mut n);
        std::fs::remove_file(l.archive()).unwrap();
        toucher(&mut n, "Avancer");
        vu(&n, "Valeur 1 après 1 touches");
        // Une pièce changée : elle seule est recompilée, et les données restent
        changer("compteur-rust/pieces/pas.rs", "PAS: i64 = 1", "PAS: i64 = 5");
        changer("compteur-c/pieces/pas.cpp", "PAS = 1", "PAS = 5");
        tour(&mut n);
        assert!(compteurs(n.vues()).iter().all(|m| m.dit.contains("Pièce « pas » échangée") && !m.dit.contains("module en")));
        toucher(&mut n, "Avancer");
        vu(&n, "Valeur 6 après 2 touches");
        // Le module changé : il reprend de son état, sans recompiler la pièce
        changer("compteur-rust/module.rs", "Valeur {}", "Total {}");
        changer("compteur-c/module.c", "\"Valeur %\" PRId64 \" après", "\"Total %\" PRId64 \" après");
        tour(&mut n);
        assert!(compteurs(n.vues()).iter().all(|m| m.dit.contains("état repris") && !m.dit.contains("pièce pas en")));
        vu(&n, "Total 6 après 2 touches");
        // Une panne dans la pièce : panic en Rust, exception en C++
        changer("compteur-rust/pieces/pas.rs", "// panic!", "panic!");
        changer("compteur-c/pieces/pas.cpp", "// throw", "throw");
        tour(&mut n);
        toucher(&mut n, "Avancer");
        println!("{}", n.texte());
        assert!(compteurs(n.vues()).iter().all(|m| m.exemplaires[0].panne.as_ref().unwrap().contains("panne essayée à la valeur 6")));
        assert!(n.vues()[1].exemplaires[0].panne.as_ref().unwrap().starts_with("compteur-rust/pieces/pas.rs:"));
        // Une faute de frappe : dite clairement, rien ne change
        changer("compteur-c/pieces/pas.cpp", "combien = PAS", "combien = PAZ");
        tour(&mut n);
        assert!(n.vues()[0].erreur.as_ref().unwrap().contains("\ncompteur-c/pieces/pas.cpp:16") && n.vues()[0].dit.is_empty() && n.vues()[1].dit == "Rien n'a changé.");
        // Corrigées, les pièces relancent les compteurs où ils en étaient
        changer("compteur-c/pieces/pas.cpp", "PAZ", "PAS");
        changer("compteur-c/pieces/pas.cpp", "throw", "// throw");
        changer("compteur-rust/pieces/pas.rs", "panic!", "// panic!");
        tour(&mut n);
        toucher(&mut n, "Avancer");
        vu(&n, "Total 11 après 3 touches");
        // Reculer : le module écrit l'interrupteur, la pièce le lit
        toucher(&mut n, "Reculer");
        toucher(&mut n, "Avancer");
        vu(&n, "Total 6 après 4 touches");
        n.enregistrer();
        // Neuf bibliothèques, et rien d'autre ; un autre lancement ne recompile rien
        assert_eq!(std::fs::read_dir(l.modules()).unwrap().count(), 9);
        n.decharger();
        let mut n = Noyau::default();
        n.retrouver(&l.espace());
        tour(&mut n);
        assert!(compteurs(n.vues()).iter().all(|m| m.dit == "Module chargé."));
        vu(&n, "Total 6 après 4 touches");
        std::fs::remove_dir_all(l.partage.parent().unwrap()).unwrap();
    }
}
