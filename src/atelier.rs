//! L'atelier : Reflow compile elle-même ses modules et les charge à chaud, sans Termux.
//!
//! - **Les outils** (rustc, clang, lld, bibliothèque standard, en-têtes) arrivent dans
//!   une archive, `Reflow/outils.tar`, dépliée une fois dans le dossier privé.
//! - **Android interdit d'exécuter un fichier du dossier privé** : les programmes sont
//!   ouverts par le chargeur du système, `/system/bin/linker64`. `rustc` lance lui-même
//!   l'éditeur de liens : il passe par le relais livré dans l'APK (`src/bin/relais.rs`).
//! - **Les sources** des modules sont dans `Reflow/modules/<nom>/`, modifiables ; le
//!   résultat est écrit directement dans le dossier privé, d'où il peut être ouvert.
//! - Chaque compilation porte un nom neuf : le système garde en mémoire une bibliothèque
//!   déjà ouverte sous le même nom. **Décharger** un module, c'est l'arrêter et
//!   l'oublier ; son code reste en mémoire jusqu'à la fin de l'application.
//!
//! Tout se fait dans un fil à part ; l'interface lit l'avancement (`Atelier::suivi`).

use crate::archive;
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

extern "C" {
    fn dlopen(nom: *const c_char, drapeaux: c_int) -> *mut c_void;
    fn dlsym(h: *mut c_void, nom: *const c_char) -> *mut c_void;
    fn dlerror() -> *const c_char;
    fn dladdr(adresse: *const c_void, info: *mut DlInfo) -> c_int;
    fn statvfs(chemin: *const c_char, v: *mut u64) -> c_int;
}
const RTLD_NOW: c_int = 2;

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
/// La place à garder libre en plus des outils dépliés.
const RESERVE: u64 = 200 << 20;

/// Le contrat d'essai, tel que l'écrit `modules/contrat.h`.
#[repr(C)]
struct Contrat {
    contrat: u32,
    repondre: extern "C" fn(i32, *mut u8, usize) -> usize,
    arreter: extern "C" fn(),
}
const CONTRAT: u32 = 1;
const CONTRAT_H: &str = include_str!("../modules/contrat.h");

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Langage {
    Rust,
    C,
}

/// Un module d'essai : son dossier, son langage, son fichier et la source de départ.
struct Source {
    nom: &'static str,
    langage: Langage,
    fichier: &'static str,
    depart: &'static str,
}

const SOURCES: [Source; 2] = [
    Source { nom: "essai-rust", langage: Langage::Rust, fichier: "module.rs", depart: include_str!("../modules/essai-rust/module.rs") },
    Source { nom: "essai-c", langage: Langage::C, fichier: "module.c", depart: include_str!("../modules/essai-c/module.c") },
];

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
    fn outils(&self) -> PathBuf {
        self.interne.join("outils")
    }
    fn travail(&self) -> PathBuf {
        self.interne.join("travail")
    }
    fn modules(&self) -> PathBuf {
        self.interne.join("modules")
    }
    pub fn archive(&self) -> PathBuf {
        self.partage.join("outils.tar")
    }
    pub fn sources(&self) -> PathBuf {
        self.partage.join("modules")
    }
    fn source(&self, s: &Source) -> PathBuf {
        self.sources().join(s.nom).join(s.fichier)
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

/// L'état d'un module, à montrer.
#[derive(Clone, Debug, Default)]
pub struct EtatModule {
    pub nom: String,
    pub charge: bool,
    pub tours: i32,
    /// La dernière compilation : sa durée en ms, la taille du module en octets.
    pub compile: Option<(u128, u64)>,
    pub reponse: String,
    pub erreur: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Suivi {
    /// L'étape en cours ; rien si l'atelier est libre.
    pub etape: Option<String>,
    /// La version des outils installés.
    pub outils: Option<String>,
    pub modules: Vec<EtatModule>,
    pub erreur: Option<String>,
}

impl Suivi {
    /// En texte : pour le pilote, et pour le fichier `atelier.txt`.
    pub fn texte(&self) -> String {
        let mut r = format!("atelier {}\noutils {}\n", self.etape.as_deref().unwrap_or("libre"), self.outils.as_deref().unwrap_or("non installés"));
        if let Some(e) = &self.erreur {
            r += &format!("erreur {e}\n");
        }
        for m in &self.modules {
            r += &format!("module {} {}, tour {}", m.nom, if m.charge { "chargé" } else { "déchargé" }, m.tours);
            if let Some((ms, o)) = m.compile {
                r += &format!(", compilé en {ms} ms, {o} octets");
            }
            r.push('\n');
            if !m.reponse.is_empty() {
                r += &format!("  réponse : {}\n", m.reponse);
            }
            if let Some(e) = &m.erreur {
                r += &format!("  erreur : {}\n", e.replace('\n', "\n    "));
            }
        }
        r
    }
}

/// Une table de module ouverte. Elle vit dans une bibliothèque jamais refermée.
struct Charge(&'static Contrat);

#[derive(Default)]
struct Etat {
    suivi: Suivi,
    charges: Vec<Option<Charge>>,
}

pub struct Atelier {
    etat: Arc<Mutex<Etat>>,
}

impl Default for Atelier {
    fn default() -> Atelier {
        let mut e = Etat::default();
        for s in &SOURCES {
            e.suivi.modules.push(EtatModule { nom: s.nom.into(), ..Default::default() });
            e.charges.push(None);
        }
        Atelier { etat: Arc::new(Mutex::new(e)) }
    }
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

    /// Installe les outils s'il le faut, compile les modules et les charge, dans un fil
    /// à part. `montrer` est appelé quand il y a du nouveau à dessiner.
    pub fn lancer(&self, l: Lieux, montrer: fn()) -> Result<(), String> {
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
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| tout_faire(&etat, &l, montrer))).unwrap_or_else(|_| Err("l'atelier s'est arrêté sur une erreur interne".into()));
            let texte = {
                let mut e = verrou(&etat);
                e.suivi.erreur = r.err();
                e.suivi.etape = None;
                e.suivi.texte()
            };
            let _ = std::fs::write(l.partage.join("atelier.txt"), texte);
            montrer();
        });
        fil.map(|_| ()).map_err(|e| {
            verrou(&self.etat).suivi.etape = None;
            format!("fil de l'atelier : {e}")
        })
    }

    /// Arrête et oublie tous les modules chargés ; rend leur nombre.
    pub fn decharger(&self) -> Result<usize, String> {
        let mut e = verrou(&self.etat);
        if e.suivi.etape.is_some() {
            return Err("l'atelier travaille : attendre qu'il ait fini".into());
        }
        let mut n = 0;
        for i in 0..e.charges.len() {
            if let Some(c) = e.charges[i].take() {
                (c.0.arreter)();
                n += 1;
            }
            let m = &mut e.suivi.modules[i];
            m.charge = false;
            m.reponse.clear();
        }
        Ok(n)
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

fn tout_faire(etat: &Mutex<Etat>, l: &Lieux, montrer: fn()) -> Result<(), String> {
    installer(etat, l, montrer)?;
    poser_sources(l)?;
    dossier(&l.modules())?;
    let _ = std::fs::remove_dir_all(l.travail());
    dossier(&l.travail())?;
    for (i, s) in SOURCES.iter().enumerate() {
        etape(etat, montrer, format!("compilation de {}", s.nom));
        let debut = Instant::now();
        // Une erreur dans un module n'arrête pas les autres, et laisse en place celui
        // qui était chargé
        let r = compiler(l, s).and_then(|so| {
            let compile = (debut.elapsed().as_millis(), std::fs::metadata(&so).map_or(0, |m| m.len()));
            etape(etat, montrer, format!("chargement de {}", s.nom));
            ouvrir(&so).map(|c| (c, compile, so))
        });
        let mut e = verrou(etat);
        match r {
            Ok((nouveau, compile, so)) => {
                if let Some(ancien) = e.charges[i].take() {
                    (ancien.0.arreter)();
                }
                let m = &mut e.suivi.modules[i];
                m.tours += 1;
                m.compile = Some(compile);
                m.reponse = repondre(&nouveau, m.tours);
                m.erreur = None;
                m.charge = true;
                e.charges[i] = Some(nouveau);
                nettoyer(&l.modules(), s.nom, &so);
            }
            Err(x) => e.suivi.modules[i].erreur = Some(x),
        }
        drop(e);
        montrer();
    }
    Ok(())
}

/// Déplie les outils dans le dossier privé, si l'archive en apporte d'autres que ceux
/// déjà installés. L'archive peut être effacée ensuite.
fn installer(etat: &Mutex<Etat>, l: &Lieux, montrer: fn()) -> Result<(), String> {
    let (archive, la) = (l.archive(), version(l));
    if !archive.exists() {
        return match la {
            Some(_) => Ok(()),
            None => Err(format!("les outils manquent : {} n'existe pas (le faire avec passerelle/reflow-outils)", archive.display())),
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

/// Écrit les sources de départ qui manquent, sans jamais toucher à celles qui existent ;
/// le contrat, lui, suit la version de Reflow.
fn poser_sources(l: &Lieux) -> Result<(), String> {
    dossier(&l.sources())?;
    let ecrire = |p: PathBuf, t: &str| std::fs::write(&p, t).map_err(|e| format!("{} : {e}", p.display()));
    ecrire(l.sources().join("contrat.h"), CONTRAT_H)?;
    for s in &SOURCES {
        let p = l.source(s);
        if !p.exists() {
            dossier(&l.sources().join(s.nom))?;
            ecrire(p, s.depart)?;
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

/// Compile un module ; rend la bibliothèque produite, sous un nom neuf.
fn compiler(l: &Lieux, s: &Source) -> Result<PathBuf, String> {
    let (o, source) = (l.outils(), l.source(s));
    let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
    let so = l.modules().join(format!("{}-{n}.so", s.nom));
    match s.langage {
        Langage::Rust => {
            let mut c = outil(l, "rustc");
            c.arg("--sysroot").arg(&o).args(["--edition", "2021", "--crate-type", "cdylib", "--crate-name"]).arg(s.nom.replace('-', "_"));
            c.args(["--color", "never", "-C", "opt-level=2", "-C", "panic=unwind", "-C", "linker-flavor=ld.lld"]);
            c.arg("-C").arg(format!("linker={}", l.programmes.join("librelais.so").display()));
            c.arg("-L").arg(format!("native={}", o.join("lier").display())).args(["-L", "native=/system/lib64"]);
            c.arg("-o").arg(&so).arg(&source);
            executer(c, l, "rustc")?;
        }
        Langage::C => {
            let objet = l.travail().join(format!("{}.o", s.nom));
            let mut c = outil(l, "clang");
            c.args(["--driver-mode=gcc", "-target", "aarch64-linux-android26", "-fno-color-diagnostics", "-Wall", "-O2", "-fPIC", "-nostdlibinc"]);
            c.arg("-resource-dir").arg(o.join("lib/clang"));
            c.arg("-isystem").arg(o.join("include/aarch64-linux-android")).arg("-isystem").arg(o.join("include"));
            c.arg("-I").arg(l.sources()).arg("-c").arg(&source).arg("-o").arg(&objet);
            executer(c, l, "clang")?;
            let mut c = outil(l, "lld");
            // --eh-frame-hdr : sans lui, une exception C++ ne serait pas rattrapée
            c.args(["-flavor", "gnu", "-shared", "--eh-frame-hdr", "--no-undefined", "-o"]).arg(&so).arg(&objet);
            c.args(["-L/system/lib64", "-lm", "-lc"]).arg(o.join("lier/libbuiltins.a"));
            executer(c, l, "lld")?;
        }
    }
    if so.exists() {
        Ok(so)
    } else {
        Err("la compilation n'a rien produit".into())
    }
}

/// Lance un programme et attend sa fin ; en cas d'échec, rend la fin de ce qu'il a dit.
fn executer(mut c: Command, l: &Lieux, nom: &str) -> Result<(), String> {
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
            return Err(format!("{nom} arrêté après {} s", LIMITE.as_secs()));
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    if statut.success() {
        return Ok(());
    }
    let dit = std::fs::read(&journal).map(|v| String::from_utf8_lossy(&v).trim().to_string()).unwrap_or_default();
    Err(format!("{nom} ({statut})\n{}", couper(&dit, 1500)))
}

/// Le début d'un texte, au plus `n` caractères : la première erreur est la bonne.
fn couper(s: &str, n: usize) -> String {
    match s.char_indices().nth(n) {
        Some((i, _)) => format!("{}…", &s[..i]),
        None => s.to_string(),
    }
}

/// Ouvre une bibliothèque et vérifie son contrat.
fn ouvrir(so: &Path) -> Result<Charge, String> {
    let c = CString::new(so.to_string_lossy().as_bytes()).map_err(|e| e.to_string())?;
    unsafe {
        let h = dlopen(c.as_ptr(), RTLD_NOW);
        if h.is_null() {
            let e = dlerror();
            return Err(format!("chargement refusé : {}", if e.is_null() { "?".into() } else { CStr::from_ptr(e).to_string_lossy() }));
        }
        let f = dlsym(h, c"reflow_module".as_ptr());
        if f.is_null() {
            return Err("le module n'a pas de fonction reflow_module".into());
        }
        let f: extern "C" fn() -> *const Contrat = std::mem::transmute(f);
        // Le numéro d'abord, seul : un autre contrat peut avoir une autre forme
        let t = f();
        if t.is_null() {
            return Err("reflow_module n'a rien rendu".into());
        }
        let numero = *(t as *const u32);
        if numero != CONTRAT {
            return Err(format!("contrat {numero} ; cette version de Reflow attend le {CONTRAT}"));
        }
        Ok(Charge(&*t))
    }
}

fn repondre(c: &Charge, tour: i32) -> String {
    let mut t = vec![0u8; 512];
    let n = (c.0.repondre)(tour, t.as_mut_ptr(), t.len()).min(t.len());
    String::from_utf8_lossy(&t[..n]).into_owned()
}

/// Efface les compilations précédentes d'un module, sauf `garder` : celles encore
/// ouvertes restent en mémoire, mais ne prennent plus de place sur le disque.
fn nettoyer(modules: &Path, nom: &str, garder: &Path) {
    for e in std::fs::read_dir(modules).into_iter().flatten().flatten() {
        let n = e.file_name().to_string_lossy().into_owned();
        let sien = n.strip_prefix(nom).and_then(|r| r.strip_prefix('-')).and_then(|r| r.strip_suffix(".so")).is_some_and(|r| r.bytes().all(|b| b.is_ascii_digit()));
        if sien && e.path() != garder {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        a.lancer(l.clone(), || ()).unwrap();
        assert!(attendre(&a).erreur.unwrap().contains("les outils manquent"));
        assert!(std::fs::read_to_string(l.partage.join("atelier.txt")).unwrap().contains("les outils manquent"));
        std::fs::remove_dir_all(l.partage.parent().unwrap()).unwrap();
    }

    #[test]
    fn les_sources_modifiees_sont_gardees() {
        let l = lieux("sources");
        poser_sources(&l).unwrap();
        let p = l.source(&SOURCES[0]);
        std::fs::write(&p, "à moi").unwrap();
        poser_sources(&l).unwrap();
        assert_eq!(std::fs::read_to_string(p).unwrap(), "à moi");
        assert_eq!(std::fs::read_to_string(l.source(&SOURCES[1])).unwrap(), SOURCES[1].depart);
        std::fs::remove_dir_all(l.partage.parent().unwrap()).unwrap();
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
        let a = Atelier::default();
        a.lancer(l.clone(), || ()).unwrap();
        let s = attendre(&a);
        println!("{}", s.texte());
        assert!(s.erreur.is_none() && s.modules.iter().all(|m| m.charge && m.erreur.is_none() && m.tours == 1));
        assert!(s.modules[0].reponse.contains("= 204") && s.modules[1].reponse.contains("= 42"));
        // Une source changée change la réponse ; l'archive n'est plus nécessaire
        std::fs::remove_file(l.archive()).unwrap();
        let p = l.source(&SOURCES[0]);
        std::fs::write(&p, SOURCES[0].depart.replace("Bonjour de Rust", "Re-bonjour")).unwrap();
        // Une faute en C : dite clairement, et l'ancien module reste chargé
        std::fs::write(l.source(&SOURCES[1]), "#include \"contrat.h\"\nint x = ;\n").unwrap();
        a.lancer(l.clone(), || ()).unwrap();
        let s = attendre(&a);
        println!("{}", s.texte());
        assert!(s.modules[0].reponse.starts_with("Re-bonjour ! Tour 2"));
        assert!(s.modules[1].charge && s.modules[1].erreur.as_ref().unwrap().contains("module.c:2"));
        assert_eq!(std::fs::read_dir(l.modules()).unwrap().count(), 2);
        assert_eq!(a.decharger().unwrap(), 2);
        assert_eq!(a.decharger().unwrap(), 0);
        std::fs::remove_dir_all(l.partage.parent().unwrap()).unwrap();
    }
}
