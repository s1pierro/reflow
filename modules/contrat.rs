//! Le contrat entre le noyau de Reflow et un module, en Rust (docs/contrat.md).
//!
//! Reflow réécrit ce fichier ; vos sources, jamais. Jusqu'à la version 1.0 de Reflow, le
//! contrat peut encore changer : les modules sont alors recompilés d'eux-mêmes.
//!
//! Un module réalise `Module`, puis écrit `module!(SonType);`. Une pièce écrit ses
//! fonctions, puis `piece!(SaTable { fonction(argument: Type) -> Type });`. Les deux macros
//! rattrapent les `panic` avant qu'ils n'atteignent le noyau.
#![allow(dead_code, unused_imports, unused_macros)]

use std::cell::RefCell;
use std::ffi::c_void;
use std::fmt::Display;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::str::FromStr;

pub const CONTRAT: u32 = 4;

// ---- Les formes partagées avec le noyau, les mêmes que dans contrat.h ----

/// Un texte UTF-8, sans zéro final.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Texte {
    pub debut: *const u8,
    pub taille: usize,
}

impl Texte {
    pub const fn de(s: &str) -> Texte {
        Texte { debut: s.as_ptr(), taille: s.len() }
    }
    /// # Safety
    /// Le texte doit être encore valable.
    pub unsafe fn lire(&self) -> String {
        if self.debut.is_null() || self.taille == 0 {
            return String::new();
        }
        String::from_utf8_lossy(std::slice::from_raw_parts(self.debut, self.taille)).into_owned()
    }
}

#[repr(C)]
pub struct TableNoyau {
    pub contrat: u32,
    pub taille: u32,
    pub reveiller: extern "C" fn(),
    pub piece: extern "C" fn(*const TableNoyau, Texte) -> *const c_void,
    pub ligne: extern "C" fn(*const TableNoyau, Texte),
    pub panne: extern "C" fn(*const TableNoyau, Texte),
}

pub type Ecrire = extern "C" fn(*mut c_void, Texte);

#[repr(C)]
pub struct TableModule {
    pub contrat: u32,
    pub taille: u32,
    pub nom: Texte,
    pub titre: Texte,
    pub version: Texte,
    pub creer: extern "C" fn(*const TableNoyau, Texte) -> *mut c_void,
    pub sauver: extern "C" fn(*mut c_void, Ecrire, *mut c_void),
    pub detruire: extern "C" fn(*mut c_void),
    /// Remplit une surface de la fenêtre. Absente, le module n'a rien à montrer.
    pub dessiner: Option<extern "C" fn(*mut c_void, *const TableSurface)>,
}
unsafe impl Sync for TableModule {}

#[repr(C)]
pub struct TablePiece {
    pub contrat: u32,
    pub taille: u32,
    pub nom: Texte,
    pub fonctions: *const c_void,
}
unsafe impl Sync for TablePiece {}

/// Une surface à dessiner, valable le temps de l'appel de `dessiner`.
#[repr(C)]
pub struct TableSurface {
    pub contrat: u32,
    pub taille: u32,
    pub nom: Texte,
    /// En dp.
    pub largeur: f32,
    pub hauteur: f32,
}

impl TableSurface {
    pub fn de(nom: &str, largeur: f32, hauteur: f32) -> TableSurface {
        TableSurface { contrat: CONTRAT, taille: std::mem::size_of::<TableSurface>() as u32, nom: Texte::de(nom), largeur, hauteur }
    }
}

/// La pièce du système `reflow.surfaces`.
#[repr(C)]
pub struct TableSurfaces {
    pub contrat: u32,
    pub taille: u32,
    pub decouper: extern "C" fn(*const TableNoyau, Texte) -> bool,
}

/// La pièce du système `reflow.interface`.
#[repr(C)]
pub struct TableInterface {
    pub contrat: u32,
    pub taille: u32,
    pub section: extern "C" fn(*const TableSurface, Texte),
    pub paragraphe: extern "C" fn(*const TableSurface, Texte),
    pub bouton: extern "C" fn(*const TableSurface, Texte) -> bool,
    pub bouton_icone: extern "C" fn(*const TableSurface, Texte, Texte) -> bool,
    pub interrupteur: extern "C" fn(*const TableSurface, Texte, *mut bool) -> bool,
    pub curseur: extern "C" fn(*const TableSurface, Texte, *mut f64, f64, f64) -> bool,
    pub curseur_entier: extern "C" fn(*const TableSurface, Texte, *mut i64, i64, i64) -> bool,
    pub ligne: extern "C" fn(*const TableSurface, Texte, bool) -> bool,
    pub onglets: extern "C" fn(*const TableSurface, *const Texte, usize, *mut usize) -> bool,
    pub potentiometre: extern "C" fn(*const TableSurface, Texte, *mut f64, f64, u32, f64, f64) -> bool,
}

/// Ce qu'est un geste.
#[repr(u32)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Nature {
    /// Au lever, selon la durée du contact.
    Tap = 1,
    Appui,
    AppuiLong,
    /// Un doigt glisse.
    Saisie,
    /// Deux doigts.
    Pincement,
    /// Le geste en cours ne compte pas : cinq doigts, ou le module vient d'être remplacé.
    Annulation,
}

/// Où il en est. Un tap, un appui, une annulation arrivent d'un coup, à leur fin.
#[repr(u32)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Phase {
    Debut = 1,
    Suite,
    Fin,
}

/// Un geste. Les longueurs sont en dp, depuis le coin haut gauche de la surface ; les durées,
/// en secondes. `dx`, `dy`, `echelle` et `angle` disent ce qui a changé depuis le geste
/// précédent : il suffit de les ajouter, ou de multiplier.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Geste {
    pub nature: Nature,
    pub phase: Phase,
    /// Le doigt, le curseur déporté, ou le milieu des deux doigts.
    pub x: f32,
    pub y: f32,
    pub dx: f32,
    pub dy: f32,
    /// La vitesse d'une saisie, par seconde ; à la fin, celle du lancer.
    pub vx: f32,
    pub vy: f32,
    /// Où il a commencé, et depuis combien de temps.
    pub x0: f32,
    pub y0: f32,
    pub duree: f32,
    /// D'un tap ou d'un appui : de 0 à 1, sa durée entre ses deux seuils.
    pub intensite: f32,
    /// Le plus grand écart à son départ.
    pub precision: f32,
    /// Le facteur d'un pincement ; 1 sinon.
    pub echelle: f32,
    /// En degrés, dans le sens des aiguilles d'une montre.
    pub angle: f32,
}

/// Un doigt posé, pour une zone `BRUTS`.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Doigt {
    /// Le même tant qu'il reste posé.
    pub numero: i32,
    pub x: f32,
    pub y: f32,
}

/// Les options d'une zone : le curseur déporté, que le doigt ne cache pas ; ou les doigts tels
/// quels, sans gestes.
pub const DEPORTE: u32 = 1;
pub const BRUTS: u32 = 2;

/// La pièce du système `reflow.tnt`.
#[repr(C)]
pub struct TableTnt {
    pub contrat: u32,
    pub taille: u32,
    pub zone: extern "C" fn(*const TableSurface, u32, f32, f32, f32, f32, u32) -> bool,
    pub suivant: extern "C" fn(*const TableSurface, u32, *mut Geste) -> bool,
    pub doigts: extern "C" fn(*const TableSurface, u32, *mut Doigt, usize) -> usize,
}

// ---- Ce dont un module se sert ----

/// Le noyau, vu d'un exemplaire. Il se copie, et sert depuis n'importe quel fil.
#[repr(transparent)]
#[derive(Clone, Copy)]
pub struct Noyau(pub *const TableNoyau);
unsafe impl Send for Noyau {}
unsafe impl Sync for Noyau {}

/// La table de fonctions d'une pièce, décrite dans `commun`. `NOM` est celui de son fichier.
pub trait Piece: 'static {
    const NOM: &'static str;
}

impl Noyau {
    fn table(&self) -> &TableNoyau {
        unsafe { &*self.0 }
    }
    /// Demande une nouvelle image.
    pub fn reveiller(&self) {
        (self.table().reveiller)()
    }
    /// La pièce en place. À redemander à chaque fois : gardée, elle resterait celle de
    /// l'ancienne version.
    pub fn piece<P: Piece>(&self) -> Option<&P> {
        unsafe { ((self.table().piece)(self.0, Texte::de(P::NOM)) as *const P).as_ref() }
    }
    /// La ligne d'état de l'exemplaire.
    pub fn ligne(&self, s: &str) {
        (self.table().ligne)(self.0, Texte::de(s))
    }
    /// Déclare l'exemplaire en panne : le noyau l'abandonne dès que l'appel en cours finit.
    pub fn panne(&self, s: &str) {
        (self.table().panne)(self.0, Texte::de(s))
    }
    /// Découpe la fenêtre de l'exemplaire en surfaces, et l'ouvre si elle ne l'est pas :
    /// `colonnes(page interface 2, reglages interface)`. Un arbre illisible est refusé et
    /// laisse l'ancien en place ; le panneau Modules dit pourquoi.
    pub fn decouper(&self, arbre: &str) -> bool {
        let t = (self.table().piece)(self.0, Texte::de("reflow.surfaces")) as *const TableSurfaces;
        unsafe { t.as_ref() }.is_some_and(|t| (t.decouper)(self.0, Texte::de(arbre)))
    }
}

/// Une surface à dessiner.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Surface<'a> {
    noyau: Noyau,
    table: &'a TableSurface,
}

impl<'a> Surface<'a> {
    /// Son nom dans l'arbre.
    pub fn nom(&self) -> &'a str {
        unsafe { std::str::from_utf8_unchecked(std::slice::from_raw_parts(self.table.nom.debut, self.table.nom.taille)) }
    }
    /// Sa largeur et sa hauteur, en dp.
    pub fn taille(&self) -> (f32, f32) {
        (self.table.largeur, self.table.hauteur)
    }
    /// De quoi la remplir de boutons et de textes, au style de Reflow.
    pub fn interface(&self) -> Interface<'a> {
        Interface { t: (self.noyau.table().piece)(self.noyau.0, Texte::de("reflow.interface")) as *const TableInterface, s: self.table }
    }
    /// Les gestes reçus par cette surface graphique.
    pub fn tnt(&self) -> Tnt<'a> {
        Tnt { t: (self.noyau.table().piece)(self.noyau.0, Texte::de("reflow.tnt")) as *const TableTnt, s: self.table }
    }
}

/// Les gestes d'une surface graphique, par zone. Chaque zone suit ses propres doigts, et un
/// doigt reste à celle où il s'est posé. À lire à chaque image : un geste non lu est perdu.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Tnt<'a> {
    t: *const TableTnt,
    s: &'a TableSurface,
}

impl Tnt<'_> {
    fn table(&self) -> &TableTnt {
        unsafe { &*self.t }
    }
    /// Déclare une zone, à chaque image ; la dernière déclarée est au-dessus. `options` : 0,
    /// `DEPORTE` ou `BRUTS`. Sans aucune déclaration, la zone 0 est la surface entière.
    pub fn zone(&self, numero: u32, x: f32, y: f32, largeur: f32, hauteur: f32, options: u32) -> bool {
        (self.table().zone)(self.s, numero, x, y, largeur, hauteur, options)
    }
    /// Le geste suivant reçu par cette zone.
    pub fn suivant(&self, numero: u32) -> Option<Geste> {
        let mut g = std::mem::MaybeUninit::uninit();
        // Rempli par le noyau s'il répond oui
        (self.table().suivant)(self.s, numero, g.as_mut_ptr()).then(|| unsafe { g.assume_init() })
    }
    /// Les doigts posés sur cette zone.
    pub fn doigts(&self, numero: u32) -> Vec<Doigt> {
        let mut d = [Doigt { numero: 0, x: 0.0, y: 0.0 }; 10];
        let n = (self.table().doigts)(self.s, numero, d.as_mut_ptr(), d.len());
        d[..n.min(10)].to_vec()
    }
}

/// Les éléments s'empilent de haut en bas ; la surface défile s'ils dépassent. Chacun répond
/// sur place : `true` s'il vient d'être touché, ou si sa valeur vient de changer. Il se
/// reconnaît à son libellé, d'une image à l'autre.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Interface<'a> {
    t: *const TableInterface,
    s: &'a TableSurface,
}

impl Interface<'_> {
    fn table(&self) -> &TableInterface {
        unsafe { &*self.t }
    }
    pub fn section(&self, titre: &str) {
        (self.table().section)(self.s, Texte::de(titre))
    }
    pub fn paragraphe(&self, texte: &str) {
        (self.table().paragraphe)(self.s, Texte::de(texte))
    }
    pub fn bouton(&self, libelle: &str) -> bool {
        (self.table().bouton)(self.s, Texte::de(libelle))
    }
    /// Les icônes : `liste`, `reglages`, `aide`, `fermer`, `menu`, `plus`, `dossier`,
    /// `fichier`, `haut`, `modules`.
    pub fn bouton_icone(&self, icone: &str, libelle: &str) -> bool {
        (self.table().bouton_icone)(self.s, Texte::de(icone), Texte::de(libelle))
    }
    pub fn interrupteur(&self, libelle: &str, valeur: &mut bool) -> bool {
        (self.table().interrupteur)(self.s, Texte::de(libelle), valeur)
    }
    pub fn curseur(&self, libelle: &str, valeur: &mut f64, min: f64, max: f64) -> bool {
        (self.table().curseur)(self.s, Texte::de(libelle), valeur, min, max)
    }
    pub fn curseur_entier(&self, libelle: &str, valeur: &mut i64, min: i64, max: i64) -> bool {
        (self.table().curseur_entier)(self.s, Texte::de(libelle), valeur, min, max)
    }
    /// Une ligne de liste, mise en évidence si elle est choisie.
    pub fn ligne(&self, libelle: &str, choisie: bool) -> bool {
        (self.table().ligne)(self.s, Texte::de(libelle), choisie)
    }
    pub fn onglets(&self, noms: &[&str], choisi: &mut usize) -> bool {
        let t: Vec<Texte> = noms.iter().map(|n| Texte::de(n)).collect();
        (self.table().onglets)(self.s, t.as_ptr(), t.len(), choisi)
    }
    /// Un bouton rond qu'on saisit au centre, puis autour duquel on tourne : un anneau par
    /// puissance de dix, dix crans par tour. `palier` est le plus petit (0,1 par exemple),
    /// `nombre` combien il y en a. Sans bornes : `f64::NEG_INFINITY`, `f64::INFINITY`.
    pub fn potentiometre(&self, libelle: &str, valeur: &mut f64, palier: f64, nombre: u32, min: f64, max: f64) -> bool {
        (self.table().potentiometre)(self.s, Texte::de(libelle), valeur, palier, nombre, min, max)
    }
}

/// L'état d'un exemplaire : des lignes `clé = valeur`. Une clé inconnue est ignorée, une clé
/// absente ou illisible prend la valeur par défaut.
#[derive(Default)]
pub struct Etat(Vec<(String, String)>);

impl Etat {
    pub fn de(texte: &str) -> Etat {
        Etat(texte.lines().filter_map(|l| l.split_once('=')).map(|(c, v)| (c.trim().to_string(), v.trim().to_string())).collect())
    }
    pub fn lire<T: FromStr>(&self, cle: &str, defaut: T) -> T {
        self.0.iter().find(|(c, _)| c == cle).and_then(|(_, v)| v.parse().ok()).unwrap_or(defaut)
    }
    /// Une valeur tient sur une ligne : un retour à la ligne devient une espace.
    pub fn ecrire(&mut self, cle: &str, valeur: impl Display) {
        self.0.push((cle.to_string(), valeur.to_string().replace(['\n', '\r'], " ")));
    }
    pub fn texte(&self) -> String {
        self.0.iter().map(|(c, v)| format!("{c} = {v}\n")).collect()
    }
}

/// Un module : ce type est un exemplaire, avec toutes ses données.
pub trait Module: Sized + 'static {
    /// Celui du dossier du module.
    const NOM: &'static str;
    const TITRE: &'static str;
    const VERSION: &'static str;
    /// `None` pour refuser : lors d'un remplacement, l'ancienne version reste alors en place.
    fn creer(noyau: Noyau, etat: &Etat) -> Option<Self>;
    fn sauver(&self, etat: &mut Etat);
    /// Remplit une surface de la fenêtre, demandée par `Noyau::decouper`. Appelée à chaque
    /// image, pour chaque surface.
    fn dessiner(&mut self, _s: &Surface) {}
}

thread_local!(static DITE: RefCell<String> = const { RefCell::new(String::new()) });

/// Fait `f` ; si elle panique, déclare la panne au noyau et rend `defaut`.
pub fn garder<R>(noyau: Noyau, defaut: impl FnOnce() -> R, f: impl FnOnce() -> R) -> R {
    static CROCHET: std::sync::Once = std::sync::Once::new();
    CROCHET.call_once(|| {
        std::panic::set_hook(Box::new(|i| {
            let p = i.payload();
            let quoi = p.downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| p.downcast_ref::<String>().cloned()).unwrap_or_else(|| "panic".into());
            let ou = i.location().map(|l| format!("{}:{} : ", l.file(), l.line())).unwrap_or_default();
            let _ = DITE.try_with(|d| *d.borrow_mut() = format!("{ou}{quoi}"));
        }))
    });
    catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|_| {
        noyau.panne(&DITE.with(|d| d.take()));
        defaut()
    })
}

struct Boite<T> {
    noyau: Noyau,
    module: T,
}

extern "C" fn creer<T: Module>(noyau: *const TableNoyau, etat: Texte) -> *mut c_void {
    let n = Noyau(noyau);
    garder(n, std::ptr::null_mut, || {
        let etat = Etat::de(&unsafe { etat.lire() });
        T::creer(n, &etat).map_or(std::ptr::null_mut(), |module| Box::into_raw(Box::new(Boite { noyau: n, module })) as *mut c_void)
    })
}

extern "C" fn sauver<T: Module>(e: *mut c_void, ecrire: Ecrire, sortie: *mut c_void) {
    let b = unsafe { &*(e as *const Boite<T>) };
    garder(b.noyau, || (), || {
        let mut etat = Etat::default();
        b.module.sauver(&mut etat);
        ecrire(sortie, Texte::de(&etat.texte()));
    })
}

extern "C" fn detruire<T: Module>(e: *mut c_void) {
    let b = unsafe { Box::from_raw(e as *mut Boite<T>) };
    garder(b.noyau, || (), || drop(b))
}

extern "C" fn dessiner<T: Module>(e: *mut c_void, s: *const TableSurface) {
    let (b, table) = unsafe { (&mut *(e as *mut Boite<T>), &*s) };
    let s = Surface { noyau: b.noyau, table };
    garder(b.noyau, || (), || b.module.dessiner(&s))
}

pub const fn table<T: Module>() -> TableModule {
    TableModule {
        contrat: CONTRAT,
        taille: std::mem::size_of::<TableModule>() as u32,
        nom: Texte::de(T::NOM),
        titre: Texte::de(T::TITRE),
        version: Texte::de(T::VERSION),
        creer: creer::<T>,
        sauver: sauver::<T>,
        detruire: detruire::<T>,
        dessiner: Some(dessiner::<T>),
    }
}

/// Fait d'un type qui réalise `Module` le module de ce fichier.
macro_rules! module {
    ($t:ty) => {
        #[no_mangle]
        pub extern "C" fn reflow_module() -> *const TableModule {
            static TABLE: TableModule = table::<$t>();
            &TABLE
        }
    };
}
pub(crate) use module;

/// Remplit la table d'une pièce avec les fonctions de ce fichier. Chacune reçoit d'abord le
/// noyau, qui n'est pas répété ici. Si l'une panique, l'exemplaire est en panne et elle rend
/// la valeur par défaut de son type.
macro_rules! piece {
    ($table:ident { $($f:ident($($a:ident: $t:ty),* $(,)?) $(-> $r:ty)?),* $(,)? }) => {
        mod passage {
            use super::*;
            $(pub extern "C" fn $f(noyau: Noyau, $($a: $t),*) $(-> $r)? {
                garder(noyau, Default::default, || super::$f(noyau, $($a),*))
            })*
        }
        #[no_mangle]
        pub extern "C" fn reflow_piece() -> *const TablePiece {
            static FONCTIONS: $table = $table { $($f: passage::$f),* };
            static TABLE: TablePiece = TablePiece {
                contrat: CONTRAT,
                taille: std::mem::size_of::<TablePiece>() as u32,
                nom: Texte::de(<$table as Piece>::NOM),
                fonctions: &raw const FONCTIONS as *const std::ffi::c_void,
            };
            &TABLE
        }
    };
}
pub(crate) use piece;
