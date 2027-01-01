//! Le contrat entre le noyau de Reflow et un module, en Rust (docs/contrat.md).
//!
//! Reflow réécrit ce fichier ; vos sources, jamais. Depuis la version 1.0 de Reflow, le
//! contrat ne fait que grandir : ce qui marche continue de marcher. Pour commencer :
//! guide.md, à côté de ce fichier.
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

pub const CONTRAT: u32 = 5;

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
    pub retenir: extern "C" fn(*const TableNoyau, Texte),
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
    /// `UNIQUE`, ou zéro. Depuis la 1.6 : une table plus ancienne s'arrête avant.
    pub options: u32,
    /// Les types de fichiers qu'il ouvre : `png jpg`, ou `*` pour tous. Depuis la 2.0.
    pub ouvre: Texte,
    /// Arrête son travail en cours ; faux s'il ne sait pas. Depuis la 2.10.
    pub arreter: Option<extern "C" fn(*mut c_void) -> bool>,
}
unsafe impl Sync for TableModule {}

/// Option d'un module : un seul exemplaire à la fois.
pub const UNIQUE: u32 = 1;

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

/// La pièce du système `reflow.fenetre`.
#[repr(C)]
pub struct TableFenetre {
    pub contrat: u32,
    pub taille: u32,
    pub minimum: extern "C" fn(*const TableNoyau, f32, f32),
    pub plein_ecran: extern "C" fn(*const TableNoyau, bool),
    pub non_enregistre: extern "C" fn(*const TableNoyau, bool),
    pub vue: extern "C" fn(*const TableNoyau) -> u32,
    pub arriere_plan: extern "C" fn(*const TableNoyau, bool),
}

/// La pièce du système `reflow.applet`.
#[repr(C)]
pub struct TableApplet {
    pub contrat: u32,
    pub taille: u32,
    pub montrer: extern "C" fn(*const TableNoyau, Texte, Texte),
    pub retirer: extern "C" fn(*const TableNoyau),
}

/// La pièce du système `reflow.fichiers`.
#[repr(C)]
pub struct TableFichiers {
    pub contrat: u32,
    pub taille: u32,
    pub ouvreurs: extern "C" fn(*const TableNoyau, Texte, Ecrire, *mut c_void),
    pub ouvrir: extern "C" fn(*const TableNoyau, Texte, Texte) -> bool,
    pub recu: extern "C" fn(*const TableNoyau, Ecrire, *mut c_void) -> bool,
    pub montre: extern "C" fn(*const TableNoyau, Texte),
}

/// La pièce du système `reflow.atelier`.
#[repr(C)]
pub struct TableAtelier {
    pub contrat: u32,
    pub taille: u32,
    pub module: extern "C" fn(*const TableNoyau, Texte, Ecrire, *mut c_void) -> bool,
    pub compiler: extern "C" fn(*const TableNoyau, Texte) -> bool,
    pub resultat: extern "C" fn(*const TableNoyau, Texte, *mut u32, Ecrire, *mut c_void) -> u32,
}

/// La pièce du système `reflow.icones`.
#[repr(C)]
pub struct TableIcones {
    pub contrat: u32,
    pub taille: u32,
    pub fichier: extern "C" fn(*const TableNoyau, Texte, bool, Ecrire, *mut c_void),
}

/// Où en est la compilation d'un module.
#[derive(Clone, PartialEq, Debug, Default)]
pub enum Etape {
    /// Pas compilé depuis que Reflow est ouvert.
    #[default]
    Rien,
    EnCours,
    /// Il est en place : de quoi le dire.
    Compile(String),
    /// L'ancienne version continue.
    Erreur(Vec<Faute>),
}

/// La dernière compilation d'un module. `passage` change à chacune.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Compilation {
    pub passage: u32,
    pub etape: Etape,
}

/// Une erreur du compilateur. `ligne` et `colonne` partent de 1, en caractères ; 0 et un chemin
/// vide si l'on ne sait pas où elle est.
#[derive(Clone, PartialEq, Debug)]
pub struct Faute {
    pub chemin: String,
    pub ligne: usize,
    pub colonne: usize,
    pub message: String,
}

/// La surface d'interface du volet d'un applet. Ce nom lui est réservé.
pub const APPLET: &str = "applet";

/// Comment se montre la fenêtre d'un exemplaire.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Vue {
    /// Réduite, derrière un plein écran, ou Reflow n'est pas à l'écran.
    Cachee,
    Visible,
    PleinEcran,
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
    pub placer: extern "C" fn(*const TableSurface, f32, f32, f32),
    pub rangee: extern "C" fn(*const TableSurface, *const f32, usize),
    pub champ: extern "C" fn(*const TableSurface, Texte, Texte, Option<Ecrire>, *mut c_void) -> u32,
    pub menu: extern "C" fn(*const TableSurface, Texte, *const Texte, usize, *mut usize) -> bool,
    pub molettes: extern "C" fn(*const TableSurface, Texte, Texte, *mut f64, u32, u32) -> bool,
    pub rubrique: extern "C" fn(*const TableSurface, Texte, *mut bool) -> bool,
    pub confirmer: extern "C" fn(*const TableSurface, Texte, Texte, *mut bool) -> bool,
    pub grand_texte: extern "C" fn(*const TableSurface, Texte, u32),
    pub texte_long: extern "C" fn(*const TableSurface, Texte, Texte, u32, u32, Option<Ecrire>, *mut c_void) -> bool,
    pub texte_aller: extern "C" fn(*const TableSurface, usize, usize),
    pub ligne_icone: extern "C" fn(*const TableSurface, Texte, Texte, Texte, bool) -> bool,
    pub menu_icones: extern "C" fn(*const TableSurface, Texte, *const Texte, *const Texte, usize, *mut usize) -> bool,
    pub texte_endroit: extern "C" fn(*const TableSurface, *mut Endroit) -> bool,
}

/// Les options d'un texte long, à additionner : numéroter les lignes ; des lettres toutes de
/// même largeur, pour du code. Entrée garde alors les espaces du début de la ligne.
pub const NUMEROS: u32 = 1;
pub const CHASSE_FIXE: u32 = 2;

/// Où l'on en est dans un texte long, en octets.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub struct Endroit {
    /// Ce qui est choisi ; égaux, il n'y a que le curseur.
    pub debut: usize,
    pub fin: usize,
    /// Le début de la première ligne à l'écran, et la fin de la dernière.
    pub haut: usize,
    pub bas: usize,
}

/// De quel côté se range un grand texte.
#[repr(u32)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Alignement {
    Gauche = 0,
    Centre,
    Droite,
}

/// Ce que rend un champ de texte.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Champ {
    Rien,
    /// Le texte vient de changer.
    Change,
    /// La touche Entrée : le clavier se ferme.
    Valide,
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

/// Un point d'un maillage.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Point {
    pub place: [f32; 3],
    /// Vers l'extérieur, pour la lumière ; nulle, le point est en pleine lumière.
    pub normale: [f32; 3],
    /// Sa place dans l'image : 0, 0 en haut à gauche, 1, 1 en bas à droite.
    pub coord: [f32; 2],
    /// Rouge, vert, bleu, opacité, multipliés par la couleur du dessin.
    pub teinte: [u8; 4],
}

impl Point {
    /// Un point blanc, sans normale.
    pub const fn en(x: f32, y: f32, z: f32) -> Point {
        Point { place: [x, y, z], normale: [0.0; 3], coord: [0.0; 2], teinte: [255; 4] }
    }
}

/// Les nuanceurs tout prêts : la couleur telle quelle ; éclairée ; éclairée, avec l'image.
pub const NUANCEUR_UNI: u32 = 1;
pub const NUANCEUR_ECLAIRE: u32 = 2;
pub const NUANCEUR_TEXTURE: u32 = 3;

/// Les options d'une image : des pixels nets, sans les adoucir ; et le bord étiré au lieu de
/// répéter l'image.
pub const NET: u32 = 1;
pub const BORD: u32 = 2;

/// La pièce du système `reflow.graphique`.
#[repr(C)]
pub struct TableGraphique {
    pub contrat: u32,
    pub taille: u32,
    pub maillage: extern "C" fn(*const TableNoyau, u32, *const Point, usize, *const u32, usize) -> u32,
    pub image: extern "C" fn(*const TableNoyau, u32, u32, u32, *const u8, u32) -> u32,
    pub nuanceur: extern "C" fn(*const TableNoyau, Texte) -> u32,
    pub liberer: extern "C" fn(*const TableNoyau, u32),
    pub commencer: extern "C" fn(*const TableSurface, *const f32, *const f32, f32) -> bool,
    pub commencer_image: extern "C" fn(*const TableSurface, u32, *const f32, *const f32) -> bool,
    pub dessiner: extern "C" fn(*const TableSurface, u32, u32, *const f32, *const f32, u32, *const f32) -> bool,
    pub animer: extern "C" fn(*const TableSurface) -> f32,
}

/// La pièce du système `reflow.son`.
#[repr(C)]
pub struct TableSon {
    pub contrat: u32,
    pub taille: u32,
    pub entree: extern "C" fn(*const TableNoyau, Texte) -> u32,
    pub regler: extern "C" fn(*const TableNoyau, u32, f32, f32),
    pub preparer: extern "C" fn(*const TableNoyau, u32, *const f32, usize, u32, u32) -> u32,
    pub fichier: extern "C" fn(*const TableNoyau, Texte) -> u32,
    pub liberer: extern "C" fn(*const TableNoyau, u32),
    pub jouer: extern "C" fn(*const TableNoyau, u32, u32, f32, f32, bool) -> u32,
    pub arreter: extern "C" fn(*const TableNoyau, u32),
    pub verser: extern "C" fn(*const TableNoyau, u32, *const f32, usize) -> usize,
    pub reste: extern "C" fn(*const TableNoyau, u32) -> usize,
}

/// La pièce du système `reflow.reseau`.
#[repr(C)]
pub struct TableReseau {
    pub contrat: u32,
    pub taille: u32,
    pub ouvrir: extern "C" fn(*const TableNoyau, Texte, Texte) -> u32,
    pub etat: extern "C" fn(*const TableNoyau, u32) -> u32,
    pub erreur: extern "C" fn(*const TableNoyau, u32, Ecrire, *mut c_void),
    pub entete: extern "C" fn(*const TableNoyau, u32, Texte, Ecrire, *mut c_void) -> bool,
    pub lire: extern "C" fn(*const TableNoyau, u32, *mut u8, usize, u32) -> usize,
    pub fermer: extern "C" fn(*const TableNoyau, u32),
}

/// Les boutons d'une manette, par leur place : A, B, X et Y en changent selon les marques. Chacun est
/// un bit de `Manette::boutons`.
pub mod bouton {
    pub const CROIX_HAUT: u32 = 1;
    pub const CROIX_BAS: u32 = 1 << 1;
    pub const CROIX_GAUCHE: u32 = 1 << 2;
    pub const CROIX_DROITE: u32 = 1 << 3;
    /// Les quatre boutons de droite : A, B, X, Y, ou croix, rond, carré, triangle.
    pub const BAS: u32 = 1 << 4;
    pub const DROITE: u32 = 1 << 5;
    pub const GAUCHE: u32 = 1 << 6;
    pub const HAUT: u32 = 1 << 7;
    /// L1 et R1, puis L2 et R2, enfoncées à moitié au moins.
    pub const EPAULE_GAUCHE: u32 = 1 << 8;
    pub const EPAULE_DROITE: u32 = 1 << 9;
    pub const GACHETTE_GAUCHE: u32 = 1 << 10;
    pub const GACHETTE_DROITE: u32 = 1 << 11;
    /// Les sticks s'enfoncent aussi.
    pub const STICK_GAUCHE: u32 = 1 << 12;
    pub const STICK_DROIT: u32 = 1 << 13;
    pub const SELECT: u32 = 1 << 14;
    pub const START: u32 = 1 << 15;
    /// Android le garde souvent pour lui.
    pub const ACCUEIL: u32 = 1 << 16;
}

/// Une manette, telle qu'elle est à cette image.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Manette {
    /// Les boutons tenus.
    pub boutons: u32,
    /// Ceux enfoncés depuis l'image précédente, même déjà lâchés.
    pub appuis: u32,
    /// Le stick gauche, puis le droit : de -1 à 1, vers la droite et vers le bas ; au repos,
    /// exactement 0.
    pub gx: f32,
    pub gy: f32,
    pub dx: f32,
    pub dy: f32,
    /// De 0 à 1.
    pub gachette_gauche: f32,
    pub gachette_droite: f32,
}

impl Manette {
    /// Ce bouton est-il tenu ? `bouton::BAS | bouton::START` : l'un des deux.
    pub fn tenu(&self, bouton: u32) -> bool {
        self.boutons & bouton != 0
    }
    /// Vient-il d'être enfoncé ?
    pub fn appuye(&self, bouton: u32) -> bool {
        self.appuis & bouton != 0
    }
}

/// La pièce du système `reflow.entrees`.
#[repr(C)]
pub struct TableEntrees {
    pub contrat: u32,
    pub taille: u32,
    pub manettes: extern "C" fn(*const TableNoyau) -> u32,
    pub manette: extern "C" fn(*const TableNoyau, u32, *mut Manette, usize) -> bool,
    pub nom: extern "C" fn(*const TableNoyau, u32, Ecrire, *mut c_void),
}

/// La pièce du système `reflow.archives`.
#[repr(C)]
pub struct TableArchives {
    pub contrat: u32,
    pub taille: u32,
    pub lister: extern "C" fn(*const TableNoyau, Texte) -> u32,
    pub extraire: extern "C" fn(*const TableNoyau, Texte, Texte) -> u32,
    pub compresser: extern "C" fn(*const TableNoyau, Texte, Texte) -> u32,
    pub etat: extern "C" fn(*const TableNoyau, u32) -> u32,
    pub avance: extern "C" fn(*const TableNoyau, u32, *mut u32, *mut u64) -> f32,
    pub message: extern "C" fn(*const TableNoyau, u32, Ecrire, *mut c_void),
    pub contenu: extern "C" fn(*const TableNoyau, u32, Ecrire, *mut c_void),
    pub fermer: extern "C" fn(*const TableNoyau, u32),
}

/// Trames par seconde d'un son continu. Une trame : deux nombres de -1 à 1, à gauche et à droite.
pub const FREQUENCE: u32 = 48000;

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
    /// Donne les réglages de départ : l'état que recevra `creer` la prochaine fois qu'on ouvrira
    /// ce module, même après une fermeture. Ils remplacent les précédents, et sont communs à tous
    /// ses exemplaires : `noyau.retenir(|r| r.ecrire("timbre", 2))`.
    pub fn retenir(&self, remplir: impl FnOnce(&mut Etat)) {
        let mut r = Etat::default();
        remplir(&mut r);
        (self.table().retenir)(self.0, Texte::de(&r.texte()))
    }
    /// Découpe la fenêtre de l'exemplaire en surfaces, et l'ouvre si elle ne l'est pas :
    /// `colonnes(page interface 2, reglages interface)`. Un arbre illisible est refusé et
    /// laisse l'ancien en place ; le panneau Modules dit pourquoi.
    pub fn decouper(&self, arbre: &str) -> bool {
        let t = (self.table().piece)(self.0, Texte::de("reflow.surfaces")) as *const TableSurfaces;
        unsafe { t.as_ref() }.is_some_and(|t| (t.decouper)(self.0, Texte::de(arbre)))
    }
    fn fenetre(&self) -> Option<&TableFenetre> {
        unsafe { ((self.table().piece)(self.0, Texte::de("reflow.fenetre")) as *const TableFenetre).as_ref() }
    }
    /// La taille en dessous de laquelle la fenêtre n'est plus utilisable, en dp. Un souhait :
    /// si la place manque, le noyau fait au mieux.
    pub fn minimum(&self, largeur: f32, hauteur: f32) {
        if let Some(f) = self.fenetre() {
            (f.minimum)(self.0, largeur, hauteur)
        }
    }
    /// Demande tout l'écran, ou le rend. La demande n'est écoutée que pendant un appel de
    /// `dessiner` qui répond à une touche dans cette fenêtre ; le geste Retour en sort toujours.
    pub fn plein_ecran(&self, oui: bool) {
        if let Some(f) = self.fenetre() {
            (f.plein_ecran)(self.0, oui)
        }
    }
    /// Dit s'il y a un travail que fermer la fenêtre perdrait : Reflow demande alors
    /// confirmation.
    pub fn non_enregistre(&self, oui: bool) {
        if let Some(f) = self.fenetre() {
            (f.non_enregistre)(self.0, oui)
        }
    }
    /// Dit s'il y a un travail à continuer sans fenêtre : la fermer n'arrête alors pas
    /// l'exemplaire. Peut changer à tout moment, depuis n'importe quel fil ; sans fenêtre, dire
    /// non le ferme. Montrez un applet, pour qu'on le retrouve.
    pub fn arriere_plan(&self, oui: bool) {
        if let Some(f) = self.fenetre() {
            (f.arriere_plan)(self.0, oui)
        }
    }
    /// Comment se montre la fenêtre : utile à un fil qui travaille pendant qu'elle est cachée.
    pub fn vue(&self) -> Vue {
        match self.fenetre().map_or(1, |f| (f.vue)(self.0)) {
            0 => Vue::Cachee,
            2 => Vue::PleinEcran,
            _ => Vue::Visible,
        }
    }
    fn table_applet(&self) -> Option<&TableApplet> {
        unsafe { ((self.table().piece)(self.0, Texte::de("reflow.applet")) as *const TableApplet).as_ref() }
    }
    /// Montre une icône et un mot dans la barre du bas, ou les change ; même sans fenêtre, et
    /// depuis n'importe quel fil. Les toucher ouvre un volet : la surface `APPLET`, que
    /// `dessiner` remplit comme les autres. Les icônes sont celles de `Interface::bouton_icone` ;
    /// sans nom d'icône, c'est celle du module.
    pub fn applet(&self, icone: &str, mot: &str) {
        if let Some(a) = self.table_applet() {
            (a.montrer)(self.0, Texte::de(icone), Texte::de(mot))
        }
    }
    /// Retire l'applet de la barre du bas.
    pub fn sans_applet(&self) {
        if let Some(a) = self.table_applet() {
            (a.retirer)(self.0)
        }
    }
    fn fichiers(&self) -> Option<&TableFichiers> {
        unsafe { ((self.table().piece)(self.0, Texte::de("reflow.fichiers")) as *const TableFichiers).as_ref() }
    }
    /// Les modules qui ouvrent ce fichier, d'après son type : leur nom, et leur titre à montrer.
    /// Le plus précis d'abord.
    pub fn ouvreurs(&self, chemin: &str) -> Vec<(String, String)> {
        let mut s = String::new();
        if let Some(f) = self.fichiers() {
            (f.ouvreurs)(self.0, Texte::de(chemin), ajouter_texte, &raw mut s as *mut c_void);
        }
        s.lines().filter_map(|l| l.split_once(" = ")).map(|(n, t)| (n.to_string(), t.to_string())).collect()
    }
    /// Ouvre ce fichier avec ce module, un de ceux que rend `ouvreurs` : sa fenêtre qui le montre
    /// déjà passe devant, sinon il en ouvre une. La demande n'est écoutée que pendant un appel de
    /// `dessiner` qui répond à une touche dans cette fenêtre. Faux si ce module ne l'ouvre pas.
    pub fn ouvrir(&self, chemin: &str, module: &str) -> bool {
        self.fichiers().is_some_and(|f| (f.ouvrir)(self.0, Texte::de(chemin), Texte::de(module)))
    }
    /// Le fichier qu'un autre module lui demande d'ouvrir, une seule fois. À lire dans
    /// `dessiner` : la fenêtre peut être neuve, ou déjà ouverte.
    pub fn fichier_recu(&self) -> Option<String> {
        let mut s = String::new();
        self.fichiers().is_some_and(|f| (f.recu)(self.0, ajouter_texte, &raw mut s as *mut c_void)).then_some(s)
    }
    /// Dit quel fichier montre la fenêtre, à chaque fois qu'il change ; vide pour aucun. C'est ce
    /// qui évite d'ouvrir deux fois le même.
    pub fn fichier_montre(&self, chemin: &str) {
        if let Some(f) = self.fichiers() {
            (f.montre)(self.0, Texte::de(chemin))
        }
    }
    fn atelier(&self) -> Option<&TableAtelier> {
        unsafe { ((self.table().piece)(self.0, Texte::de("reflow.atelier")) as *const TableAtelier).as_ref() }
    }
    /// Le module auquel appartient ce fichier, s'il est dans le dossier des modules.
    pub fn module_de(&self, chemin: &str) -> Option<String> {
        let mut s = String::new();
        self.atelier().is_some_and(|a| (a.module)(self.0, Texte::de(chemin), ajouter_texte, &raw mut s as *mut c_void)).then_some(s)
    }
    /// Compile ce module, et lui seul, puis le remplace à chaud. La demande n'est écoutée que
    /// pendant un appel de `dessiner` qui répond à une touche dans cette fenêtre. Faux si ce
    /// module n'existe pas. La suite se lit avec `compilation`.
    pub fn compiler(&self, module: &str) -> bool {
        self.atelier().is_some_and(|a| (a.compiler)(self.0, Texte::de(module)))
    }
    /// Où en est la compilation de ce module. La fenêtre se redessine quand cela change.
    pub fn compilation(&self, module: &str) -> Compilation {
        let (mut s, mut passage) = (String::new(), 0);
        let etape = self.atelier().map_or(0, |a| (a.resultat)(self.0, Texte::de(module), &mut passage, ajouter_texte, &raw mut s as *mut c_void));
        let faute = |l: &str| {
            let mut p = l.splitn(4, '\t');
            let (chemin, ligne, colonne) = (p.next()?.to_string(), p.next()?.parse().ok()?, p.next()?.parse().ok()?);
            Some(Faute { chemin, ligne, colonne, message: p.next()?.to_string() })
        };
        let etape = match etape {
            1 => Etape::EnCours,
            2 => Etape::Compile(s),
            3 => Etape::Erreur(s.lines().filter_map(faute).collect()),
            _ => Etape::Rien,
        };
        Compilation { passage, etape }
    }
    /// L'icône d'un fichier, d'après son type, ou d'un dossier : le nom à donner à `ligne_icone` ou
    /// à `bouton_icone`. Le fichier n'est pas ouvert, et peut ne pas exister.
    pub fn icone_de(&self, chemin: &str, dossier: bool) -> String {
        let mut s = String::new();
        if let Some(t) = unsafe { ((self.table().piece)(self.0, Texte::de("reflow.icones")) as *const TableIcones).as_ref() } {
            (t.fichier)(self.0, Texte::de(chemin), dossier, ajouter_texte, &raw mut s as *mut c_void)
        }
        s
    }
    /// De quoi confier maillages, images et nuanceurs au processeur graphique.
    pub fn graphique(&self) -> Graphique {
        Graphique { noyau: *self, t: self.table_graphique() }
    }
    /// De quoi se faire entendre.
    pub fn son(&self) -> Son {
        Son { noyau: *self, t: (self.table().piece)(self.0, Texte::de("reflow.son")) as *const TableSon }
    }
    /// De quoi lire une adresse d'Internet.
    pub fn reseau(&self) -> Reseau {
        Reseau { noyau: *self, t: (self.table().piece)(self.0, Texte::de("reflow.reseau")) as *const TableReseau }
    }
    /// De quoi lister, extraire et créer des archives.
    pub fn archives(&self) -> Archives {
        Archives { noyau: *self, t: (self.table().piece)(self.0, Texte::de("reflow.archives")) as *const TableArchives }
    }
    fn entrees(&self) -> Option<&TableEntrees> {
        unsafe { ((self.table().piece)(self.0, Texte::de("reflow.entrees")) as *const TableEntrees).as_ref() }
    }
    /// Le plus grand numéro de joueur dont la manette est branchée, ou 0. Une manette garde le sien
    /// quand elle revient : il peut en manquer entre deux.
    pub fn manettes(&self) -> u32 {
        self.entrees().map_or(0, |e| (e.manettes)(self.0))
    }
    /// La manette de ce joueur, à partir de 1, si elle est branchée. Seule la fenêtre active la
    /// reçoit ; les autres la voient au repos. La fenêtre se redessine quand elle change. Dès qu'un
    /// module en lit une, son bouton droit ne fait plus « Retour ».
    pub fn manette(&self, numero: u32) -> Option<Manette> {
        let mut m = Manette::default();
        self.entrees().is_some_and(|e| (e.manette)(self.0, numero, &mut m, std::mem::size_of::<Manette>())).then_some(m)
    }
    /// Le nom que se donne cette manette ; vide si elle n'est pas branchée.
    pub fn nom_manette(&self, numero: u32) -> String {
        let mut s = String::new();
        if let Some(e) = self.entrees() {
            (e.nom)(self.0, numero, ajouter_texte, &raw mut s as *mut c_void);
        }
        s
    }
    fn table_graphique(&self) -> *const TableGraphique {
        (self.table().piece)(self.0, Texte::de("reflow.graphique")) as *const TableGraphique
    }
}

/// Ce que le processeur graphique garde pour l'exemplaire, sous un numéro. Sert depuis
/// n'importe quel fil. Un numéro de 0 en crée un nouveau, sinon il remplace le contenu de
/// celui donné. Chaque fonction rend 0 en cas de refus ; la fenêtre dit pourquoi.
///
/// À faire dans `creer` : un exemplaire remplacé redonne tout, le noyau rend ce qu'avait
/// l'ancien.
#[derive(Clone, Copy)]
pub struct Graphique {
    noyau: Noyau,
    t: *const TableGraphique,
}

impl Graphique {
    fn table(&self) -> &TableGraphique {
        unsafe { &*self.t }
    }
    /// `indices` : trois par triangle ; vide, les points se suivent trois par trois.
    pub fn maillage(&self, numero: u32, points: &[Point], indices: &[u32]) -> u32 {
        (self.table().maillage)(self.noyau.0, numero, points.as_ptr(), points.len(), indices.as_ptr(), indices.len())
    }
    /// `pixels` : rouge, vert, bleu, opacité, ligne par ligne depuis le haut. `options` : 0,
    /// `NET`, `BORD`.
    pub fn image(&self, numero: u32, largeur: u32, hauteur: u32, pixels: &[u8], options: u32) -> u32 {
        assert_eq!(pixels.len(), largeur as usize * hauteur as usize * 4, "quatre octets par pixel");
        (self.table().image)(self.noyau.0, numero, largeur, hauteur, pixels.as_ptr(), options)
    }
    /// Une image que `Rendu::commencer_image` remplira.
    pub fn image_calculee(&self, numero: u32, largeur: u32, hauteur: u32, options: u32) -> u32 {
        (self.table().image)(self.noyau.0, numero, largeur, hauteur, std::ptr::null(), options)
    }
    /// Le nuanceur écrit dans `nuanceurs/<nom>.glsl`. Le fichier changé, « Compiler et
    /// charger » le met en place sous le même numéro ; s'il est faux, l'ancien reste.
    pub fn nuanceur(&self, nom: &str) -> u32 {
        (self.table().nuanceur)(self.noyau.0, Texte::de(nom))
    }
    /// Rend un maillage, une image ou un nuanceur avant la fin de l'exemplaire.
    pub fn liberer(&self, numero: u32) {
        (self.table().liberer)(self.noyau.0, numero)
    }
}

/// Le mixeur. Un module y ouvre des entrées, que l'utilisateur règle dans la table de mixage, et
/// y joue des sons préparés ou y verse un son continu. Sert depuis n'importe quel fil. Chaque
/// fonction rend 0 en cas de refus ; la fenêtre dit pourquoi, et jouer le numéro 0 ne fait rien.
///
/// Les entrées et les sons s'ouvrent dans `creer`, et se ferment avec l'exemplaire. Le son
/// continue quand la fenêtre est réduite.
#[derive(Clone, Copy)]
pub struct Son {
    noyau: Noyau,
    t: *const TableSon,
}
unsafe impl Send for Son {}
unsafe impl Sync for Son {}

impl Son {
    fn table(&self) -> &TableSon {
        unsafe { &*self.t }
    }
    /// L'entrée de ce nom (« Musique », « Effets »), ouverte au premier appel ; seize au plus.
    pub fn entree(&self, nom: &str) -> u32 {
        (self.table().entree)(self.noyau.0, Texte::de(nom))
    }
    /// Le volume d'une entrée, de 0 à 1, et son équilibre, de -1 (à gauche) à 1 (à droite). Ceux
    /// de l'utilisateur s'y ajoutent.
    pub fn regler(&self, entree: u32, volume: f32, equilibre: f32) {
        (self.table().regler)(self.noyau.0, entree, volume, equilibre)
    }
    /// Un son court, 60 secondes au plus, calculé par le module : des nombres de -1 à 1. `voies` :
    /// 1, ou 2 pour gauche et droite tour à tour. `frequence` : trames par seconde. `numero` : 0
    /// en crée un, sinon il est remplacé.
    pub fn preparer(&self, numero: u32, echantillons: &[f32], voies: u32, frequence: u32) -> u32 {
        (self.table().preparer)(self.noyau.0, numero, echantillons.as_ptr(), echantillons.len() / voies.max(1) as usize, voies, frequence)
    }
    /// Le son du fichier `sons/<nom>.wav`. Le fichier changé, « Compiler et charger » le remplace
    /// sous le même numéro ; s'il est faux, l'ancien reste.
    pub fn fichier(&self, nom: &str) -> u32 {
        (self.table().fichier)(self.noyau.0, Texte::de(nom))
    }
    /// Rend un son avant la fin de l'exemplaire ; s'il se joue, il va à son bout.
    pub fn liberer(&self, son: u32) {
        (self.table().liberer)(self.noyau.0, son)
    }
    /// Joue un son préparé, une fois ou en boucle ; `volume`, de 0 à 1 ; `vitesse`, 1 pour tel
    /// quel, 2 pour une octave plus haut. Rend de quoi l'arrêter.
    pub fn jouer(&self, entree: u32, son: u32, volume: f32, vitesse: f32, boucle: bool) -> u32 {
        (self.table().jouer)(self.noyau.0, entree, son, volume, vitesse, boucle)
    }
    /// Éteint ce que `jouer` a commencé.
    pub fn arreter(&self, lecture: u32) {
        (self.table().arreter)(self.noyau.0, lecture)
    }
    /// Verse la suite d'un son continu, sans attendre ; rend combien de trames ont tenu dans la
    /// réserve d'une seconde. Un fil du module la garde un peu remplie : plus il y en a, moins il
    /// risque un trou, et plus le son répond tard.
    pub fn verser(&self, entree: u32, trames: &[[f32; 2]]) -> usize {
        (self.table().verser)(self.noyau.0, entree, trames.as_ptr() as *const f32, trames.len())
    }
    /// Ce qui attend encore dans cette réserve, en trames.
    pub fn reste(&self, entree: u32) -> usize {
        (self.table().reste)(self.noyau.0, entree)
    }
}

/// Où en est une connexion : le serveur n'a pas répondu ; ses données arrivent ; tout est
/// arrivé, il reste à lire jusqu'à zéro ; elle a échoué, ou s'est coupée.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Reception {
    Attend,
    Recoit,
    Finie,
    Echec,
}

/// Le réseau. Sert depuis n'importe quel fil. Une connexion se ferme avec l'exemplaire, au plus
/// tard.
#[derive(Clone, Copy)]
pub struct Reseau {
    noyau: Noyau,
    t: *const TableReseau,
}
unsafe impl Send for Reseau {}
unsafe impl Sync for Reseau {}

/// Reçoit un texte du noyau dans une `String`.
extern "C" fn ajouter_texte(sortie: *mut c_void, t: Texte) {
    unsafe { (*(sortie as *mut String)).push_str(&t.lire()) }
}

impl Reseau {
    fn table(&self) -> &TableReseau {
        unsafe { &*self.t }
    }
    /// Demande une adresse `http://` ou `https://`, sans attendre ; rend le numéro de la
    /// connexion, ou 0 si seize sont déjà ouvertes. `entetes` : des lignes `Nom: valeur` à
    /// envoyer, ou rien. Les renvois sont suivis.
    pub fn ouvrir(&self, adresse: &str, entetes: &str) -> u32 {
        (self.table().ouvrir)(self.noyau.0, Texte::de(adresse), Texte::de(entetes))
    }
    pub fn etat(&self, lien: u32) -> Reception {
        match (self.table().etat)(self.noyau.0, lien) {
            0 => Reception::Attend,
            1 => Reception::Recoit,
            2 => Reception::Finie,
            _ => Reception::Echec,
        }
    }
    /// Pourquoi elle a échoué.
    pub fn erreur(&self, lien: u32) -> String {
        let mut s = String::new();
        (self.table().erreur)(self.noyau.0, lien, ajouter_texte, &raw mut s as *mut c_void);
        s
    }
    /// Un en-tête de la réponse, comme `Content-Type` ; majuscules ou non.
    pub fn entete(&self, lien: u32, nom: &str) -> Option<String> {
        let mut s = String::new();
        (self.table().entete)(self.noyau.0, lien, Texte::de(nom), ajouter_texte, &raw mut s as *mut c_void).then_some(s)
    }
    /// Copie dans `tampon` la suite de ce qui est arrivé, et rend combien d'octets. S'il n'y a
    /// rien, attend au plus `attente` ; dans `dessiner`, donnez zéro.
    pub fn lire(&self, lien: u32, tampon: &mut [u8], attente: std::time::Duration) -> usize {
        (self.table().lire)(self.noyau.0, lien, tampon.as_mut_ptr(), tampon.len(), attente.as_millis().min(10_000) as u32)
    }
    pub fn fermer(&self, lien: u32) {
        (self.table().fermer)(self.noyau.0, lien)
    }
}

/// Où en est un travail sur une archive.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Avancement {
    EnCours,
    Fini,
    /// `Archives::message` dit pourquoi.
    Echec,
}

/// Les archives `.zip`, `.tar` et `.tar.gz`. Sert depuis n'importe quel fil. Chaque travail se fait
/// dans un fil de Reflow : il rend aussitôt un numéro, ou 0 si quatre sont déjà ouverts. Rien n'est
/// jamais écrasé, et un travail qui échoue ou qu'on ferme efface ce qu'il avait commencé. Il se
/// ferme avec l'exemplaire, au plus tard. Les chemins sont entiers.
#[derive(Clone, Copy)]
pub struct Archives {
    noyau: Noyau,
    t: *const TableArchives,
}
unsafe impl Send for Archives {}
unsafe impl Sync for Archives {}

impl Archives {
    fn table(&self) -> &TableArchives {
        unsafe { &*self.t }
    }
    /// Lit les noms de tout ce que contient l'archive, sans rien écrire ; voir `contenu`.
    pub fn lister(&self, archive: &str) -> u32 {
        (self.table().lister)(self.noyau.0, Texte::de(archive))
    }
    /// Déplie l'archive dans ce dossier, qui ne doit pas exister. Il ne prend son nom qu'une fois
    /// complet. Une archive dont un fichier sortirait du dossier est refusée.
    pub fn extraire(&self, archive: &str, dossier: &str) -> u32 {
        (self.table().extraire)(self.noyau.0, Texte::de(archive), Texte::de(dossier))
    }
    /// Met un fichier ou un dossier dans un `.zip`, qui ne doit pas exister.
    pub fn compresser(&self, quoi: &str, archive: &str) -> u32 {
        (self.table().compresser)(self.noyau.0, Texte::de(quoi), Texte::de(archive))
    }
    pub fn etat(&self, travail: u32) -> Avancement {
        match (self.table().etat)(self.noyau.0, travail) {
            0 => Avancement::EnCours,
            1 => Avancement::Fini,
            _ => Avancement::Echec,
        }
    }
    /// La part faite, de 0 à 1, puis les fichiers et les octets traités.
    pub fn avance(&self, travail: u32) -> (f32, u32, u64) {
        let (mut f, mut o) = (0, 0);
        let p = (self.table().avance)(self.noyau.0, travail, &mut f, &mut o);
        (p, f, o)
    }
    /// Pourquoi il a échoué ; fini, ce qu'il a laissé de côté, ou rien.
    pub fn message(&self, travail: u32) -> String {
        let mut s = String::new();
        (self.table().message)(self.noyau.0, travail, ajouter_texte, &raw mut s as *mut c_void);
        s
    }
    /// Ce que `lister` a trouvé jusqu'ici : la taille et le nom. Celui d'un dossier finit par `/`.
    pub fn contenu(&self, travail: u32) -> Vec<(u64, String)> {
        let mut s = String::new();
        (self.table().contenu)(self.noyau.0, travail, ajouter_texte, &raw mut s as *mut c_void);
        s.lines().filter_map(|l| l.split_once(' ')).filter_map(|(t, n)| Some((t.parse().ok()?, n.to_string()))).collect()
    }
    /// Oublie ce travail, et l'arrête s'il n'est pas fini.
    pub fn fermer(&self, travail: u32) {
        (self.table().fermer)(self.noyau.0, travail)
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
    /// De quoi calculer l'image de cette surface graphique.
    pub fn rendu(&self) -> Rendu<'a> {
        Rendu { t: self.noyau.table_graphique(), s: self.table }
    }
}

/// L'image d'une surface graphique, décrite en entier à chaque appel : une ou plusieurs
/// passes, et dans chacune des maillages. Si rien n'a changé, elle n'est pas recalculée.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Rendu<'a> {
    t: *const TableGraphique,
    s: &'a TableSurface,
}

fn adresse<const N: usize>(v: Option<&[f32; N]>) -> *const f32 {
    v.map_or(std::ptr::null(), |v| v.as_ptr())
}

impl Rendu<'_> {
    fn table(&self) -> &TableGraphique {
        unsafe { &*self.t }
    }
    /// Commence l'image de la surface, vue par `camera`, sur un fond `ciel`. Sans fond, la
    /// passe se dessine par-dessus la précédente : un viseur, une petite carte. `finesse` :
    /// 1, ou moins pour une image plus petite, agrandie et plus rapide.
    pub fn commencer(&self, camera: &Matrice, ciel: Option<[f32; 4]>, finesse: f32) -> bool {
        (self.table().commencer)(self.s, camera.as_ptr(), adresse(ciel.as_ref()), finesse)
    }
    /// Commence une image calculée, qui servira ensuite comme n'importe quelle image.
    pub fn commencer_image(&self, image: u32, camera: &Matrice, ciel: Option<[f32; 4]>) -> bool {
        (self.table().commencer_image)(self.s, image, camera.as_ptr(), adresse(ciel.as_ref()))
    }
    /// Dessine un maillage dans la passe commencée. `image` : 0 sans image. `nombres` : pour
    /// un nuanceur du module. Ce qui est transparent se dessine en dernier.
    pub fn dessiner(&self, maillage: u32, nuanceur: u32, place: &Matrice, couleur: [f32; 4], image: u32, nombres: [f32; 4]) -> bool {
        (self.table().dessiner)(self.s, maillage, nuanceur, place.as_ptr(), couleur.as_ptr(), image, nombres.as_ptr())
    }
    /// Demande l'image suivante sans attendre, et rend le temps écoulé depuis la précédente,
    /// en secondes : 0 au début, 0,1 au plus. Une fois par image.
    pub fn animer(&self) -> f32 {
        (self.table().animer)(self.s)
    }
}

/// Seize nombres, colonne par colonne : une place, ou une caméra.
pub type Matrice = [f32; 16];

/// De quoi placer les maillages et la caméra.
pub mod matrice {
    use super::Matrice;

    pub const IDENTITE: Matrice = [1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.];

    /// Le produit, de gauche à droite : la dernière agit la première.
    pub fn produit(m: &[Matrice]) -> Matrice {
        m.iter().fold(IDENTITE, |a, b| {
            let mut r = [0.0; 16];
            for (i, v) in r.iter_mut().enumerate() {
                *v = (0..4).map(|k| a[k * 4 + i % 4] * b[i / 4 * 4 + k]).sum();
            }
            r
        })
    }
    pub fn deplacer(x: f32, y: f32, z: f32) -> Matrice {
        [1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., x, y, z, 1.]
    }
    pub fn agrandir(x: f32, y: f32, z: f32) -> Matrice {
        [x, 0., 0., 0., 0., y, 0., 0., 0., 0., z, 0., 0., 0., 0., 1.]
    }
    /// Autour d'un axe de longueur 1, en degrés.
    pub fn tourner(axe: [f32; 3], angle: f32) -> Matrice {
        let ((s, c), [x, y, z]) = (angle.to_radians().sin_cos(), axe);
        let k = 1.0 - c;
        [
            x * x * k + c, y * x * k + z * s, z * x * k - y * s, 0.,
            x * y * k - z * s, y * y * k + c, z * y * k + x * s, 0.,
            x * z * k + y * s, y * z * k - x * s, z * z * k + c, 0.,
            0., 0., 0., 1.,
        ]
    }
    /// Une caméra placée en `oeil`, qui regarde `cible`, le haut vers +y. `ouverture` : l'angle
    /// vu de haut en bas, en degrés ; `rapport` : largeur sur hauteur ; et ce qu'elle voit, de
    /// `pres` à `loin`.
    pub fn camera(oeil: [f32; 3], cible: [f32; 3], ouverture: f32, rapport: f32, pres: f32, loin: f32) -> Matrice {
        let unite = |v: [f32; 3]| {
            let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt().max(1e-6);
            [v[0] / l, v[1] / l, v[2] / l]
        };
        let croix = |a: [f32; 3], b: [f32; 3]| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
        let point = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let f = unite([cible[0] - oeil[0], cible[1] - oeil[1], cible[2] - oeil[2]]);
        let d = unite(croix(f, [0., 1., 0.]));
        let h = croix(d, f);
        let vue = [d[0], h[0], -f[0], 0., d[1], h[1], -f[1], 0., d[2], h[2], -f[2], 0., -point(d, oeil), -point(h, oeil), point(f, oeil), 1.];
        let (t, p) = (1.0 / (ouverture.to_radians() / 2.0).tan(), 1.0 / (pres - loin));
        produit(&[[t / rapport, 0., 0., 0., 0., t, 0., 0., 0., 0., (loin + pres) * p, -1., 0., 0., 2.0 * loin * pres * p, 0.], vue])
    }
    /// Pour dessiner à plat, dans les mesures de la surface : 0, 0 en haut à gauche, y vers le
    /// bas. Un z plus grand passe devant, de -1000 à 1000.
    pub fn camera_plate(largeur: f32, hauteur: f32) -> Matrice {
        [2.0 / largeur, 0., 0., 0., 0., -2.0 / hauteur, 0., 0., 0., 0., -0.001, 0., -1., 1., 0., 1.]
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

/// Reçoit le texte qu'un champ vient de changer. Le noyau a fini de lire l'ancien.
extern "C" fn recevoir(sortie: *mut c_void, t: Texte) {
    unsafe { *(sortie as *mut String) = t.lire() }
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
    /// Une icône est celle d'un usage, `enregistrer`, ou un fichier de `Reflow/icones`,
    /// `actions/copier`. Toujours là : `liste`, `reglages`, `aide`, `fermer`, `menu`, `plus`,
    /// `dossier`, `fichier`, `haut`, `modules`, `horloge`, `lecture`, `pause`, `son`, `muet`.
    /// Un nom inconnu montre un point d'interrogation.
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
    /// La même, avec une icône devant et un détail à droite ; vides, rien. Trop long, le libellé
    /// finit par « … ».
    pub fn ligne_icone(&self, icone: &str, libelle: &str, detail: &str, choisie: bool) -> bool {
        (self.table().ligne_icone)(self.s, Texte::de(icone), Texte::de(libelle), Texte::de(detail), choisie)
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
    /// Dans une surface graphique seulement, où les éléments se posent par-dessus l'image :
    /// l'endroit des suivants, en dp, et leur largeur.
    pub fn placer(&self, x: f32, y: f32, largeur: f32) {
        (self.table().placer)(self.s, x, y, largeur)
    }
    /// Met les éléments suivants côte à côte, un par part : `&[3.0, 1.0]`, deux éléments dont le
    /// premier est trois fois plus large.
    pub fn rangee(&self, parts: &[f32]) {
        (self.table().rangee)(self.s, parts.as_ptr(), parts.len())
    }
    /// Un champ de texte d'une ligne. Le toucher ouvre le clavier ; vide, il montre son libellé.
    pub fn champ(&self, libelle: &str, texte: &mut String) -> Champ {
        let avant = Texte::de(texte);
        match (self.table().champ)(self.s, Texte::de(libelle), avant, Some(recevoir), texte as *mut String as *mut c_void) {
            0 => Champ::Rien,
            1 => Champ::Change,
            _ => Champ::Valide,
        }
    }
    /// Un texte de plusieurs lignes, qui défile, avec sélection, copier et coller. Vide, il montre
    /// son libellé. `lignes` : sa hauteur ; 0, tout ce qui reste de la surface. `options` : 0,
    /// `NUMEROS`, `CHASSE_FIXE`, ou `NUMEROS | CHASSE_FIXE`. Rend `true` si le texte vient de
    /// changer.
    pub fn texte_long(&self, libelle: &str, texte: &mut String, lignes: u32, options: u32) -> bool {
        let avant = Texte::de(texte);
        (self.table().texte_long)(self.s, Texte::de(libelle), avant, lignes, options, Some(recevoir), texte as *mut String as *mut c_void)
    }
    /// Choisit ce qui est entre ces deux endroits du prochain `texte_long` de la surface, en
    /// octets, et l'amène à l'écran. Égaux, le curseur s'y met et sa ligne se voit. À appeler une
    /// fois, pas à chaque image.
    pub fn texte_aller(&self, debut: usize, fin: usize) {
        (self.table().texte_aller)(self.s, debut, fin)
    }
    /// Où l'on en est dans le dernier `texte_long` de la surface. À demander juste après lui.
    pub fn texte_endroit(&self) -> Option<Endroit> {
        let mut e = Endroit::default();
        (self.table().texte_endroit)(self.s, &mut e).then_some(e)
    }
    /// Un choix dans une liste qui se déplie ; la ligne montre celui en cours.
    pub fn menu(&self, libelle: &str, noms: &[&str], choisi: &mut usize) -> bool {
        let t: Vec<Texte> = noms.iter().map(|n| Texte::de(n)).collect();
        (self.table().menu)(self.s, Texte::de(libelle), t.as_ptr(), t.len(), choisi)
    }
    /// Le même, pour des actions : rien n'y reste choisi. Rend celle qu'on vient de toucher.
    pub fn menu_actions(&self, libelle: &str, noms: &[&str]) -> Option<usize> {
        let mut i = usize::MAX;
        self.menu(libelle, noms, &mut i).then_some(i)
    }
    /// Le même, avec une icône devant chaque nom ; vide, sa place reste. L'icône, puis le nom :
    /// `&[("copier", "Copier"), ("", "Renommer")]`.
    pub fn menu_icones(&self, libelle: &str, lignes: &[(&str, &str)]) -> Option<usize> {
        let (i, n): (Vec<Texte>, Vec<Texte>) = lignes.iter().map(|l| (Texte::de(l.0), Texte::de(l.1))).unzip();
        let mut choisi = usize::MAX;
        (self.table().menu_icones)(self.s, Texte::de(libelle), i.as_ptr(), n.as_ptr(), n.len(), &mut choisi).then_some(choisi)
    }
    /// Une valeur positive réglée chiffre par chiffre, comme un cadenas à code. Chaque chiffre
    /// tourne de 9 à 0 sans toucher aux autres. Neuf chiffres au plus.
    pub fn molettes(&self, libelle: &str, unite: &str, valeur: &mut f64, entiers: u32, decimales: u32) -> bool {
        (self.table().molettes)(self.s, Texte::de(libelle), Texte::de(unite), valeur, entiers, decimales)
    }
    /// Un titre qui se déplie. Rend `true` tant qu'il est déplié, pas seulement à la touche :
    /// `if ui.rubrique("Avancé", &mut self.avance) { … }`.
    pub fn rubrique(&self, titre: &str, ouverte: &mut bool) -> bool {
        (self.table().rubrique)(self.s, Texte::de(titre), ouverte)
    }
    /// Pose une question par-dessus tout tant que `demandee` est vrai, avec « Annuler » et
    /// `oui`. Une réponse remet `demandee` à faux ; rend `true` si c'est oui. À appeler à chaque
    /// image, hors d'une rubrique repliée.
    pub fn confirmer(&self, question: &str, oui: &str, demandee: &mut bool) -> bool {
        (self.table().confirmer)(self.s, Texte::de(question), Texte::de(oui), demandee)
    }
    /// Un texte à lire de loin, deux fois et demie le texte courant : un résultat, une heure.
    /// Trop long pour la largeur, il rétrécit, puis passe à la ligne. Vide, il garde sa place.
    pub fn grand_texte(&self, texte: &str, alignement: Alignement) {
        (self.table().grand_texte)(self.s, Texte::de(texte), alignement as u32)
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
    // Ces constantes se disent plutôt dans `module.json`, à côté du code, qui l'emporte sur elles
    // (`guide.md`).
    /// Celui du dossier du module, ou rien.
    const NOM: &'static str = "";
    const TITRE: &'static str = "";
    const VERSION: &'static str = "";
    /// Un seul exemplaire à la fois : l'ouvrir encore ramène sa fenêtre.
    const UNIQUE: bool = false;
    /// Les types de fichiers qu'il ouvre, donnés par `Noyau::fichier_recu` : `png jpg`, ou `*`
    /// pour tous.
    const OUVRE: &'static str = "";
    /// `None` pour refuser : lors d'un remplacement, l'ancienne version reste alors en place.
    fn creer(noyau: Noyau, etat: &Etat) -> Option<Self>;
    fn sauver(&self, etat: &mut Etat);
    /// Remplit une surface de la fenêtre, demandée par `Noyau::decouper`. Appelée à chaque
    /// image, pour chaque surface.
    fn dessiner(&mut self, _s: &Surface) {}
    /// Le bouton « Arrêter » de la notification : met fin au travail annoncé par
    /// `Noyau::arriere_plan`, et le dit par `arriere_plan(false)`. `false`, s'il ne sait pas le
    /// faire : Reflow ferme alors l'exemplaire.
    fn arreter(&mut self) -> bool {
        false
    }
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

extern "C" fn arreter<T: Module>(e: *mut c_void) -> bool {
    let b = unsafe { &mut *(e as *mut Boite<T>) };
    garder(b.noyau, || true, || b.module.arreter())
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
        options: if T::UNIQUE { UNIQUE } else { 0 },
        ouvre: Texte::de(T::OUVRE),
        arreter: Some(arreter::<T>),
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
