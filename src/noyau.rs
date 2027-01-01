//! Le noyau : les modules chargés, leurs exemplaires et leurs pièces (docs/contrat.md,
//! points 1, 1 bis et 2).
//!
//! - L'atelier compile et livre (`Livraison`) ; le noyau, dans le fil de l'interface, ouvre
//!   ce qui est nouveau et le met en place entre deux images.
//! - **Une pièce changée** est échangée : les données de l'exemplaire ne bougent pas.
//! - **Un module changé** est remplacé : chaque exemplaire donne son état, un nouveau est créé
//!   avec ; si un seul refuse, l'ancienne version reste en place.
//! - **Une panne déclarée** (panic, exception) : l'exemplaire est abandonné tel quel, avec
//!   l'état qu'il avait après son dernier appel réussi.
//! - **Une panne grave** a arrêté Reflow (`pannes`) : au lancement suivant, l'exemplaire en
//!   cause est retenu, avec son état, jusqu'à ce qu'on le relance ou que son code change.
//! - **La version précédente** de chaque module est gardée (`versions`).
//! - **Une fenêtre** s'ouvre quand l'exemplaire demande des surfaces (`reflow.surfaces`) ; à
//!   chaque image, le noyau les place et prête chacune au module, qui la remplit. Une fenêtre
//!   à qui rien n'est arrivé garde son dernier dessin (`Souvenir`), sans appeler le module.
//! - Les états sont gardés dans `Reflow/espace.txt`, en texte.
//!
//! Rien n'est jamais retiré de la mémoire : ni une bibliothèque ouverte, ni la table donnée à
//! un exemplaire abandonné, qu'un de ses fils pourrait encore lire.

use crate::atelier::{deja_en_place, Lieux, Livraison, Unite};
use crate::demarrer::plier;
use crate::descriptif::{self, Descriptif};
use crate::compilation;
use crate::contrat::{Ecrire, TableApplet, TableAtelier, TableFenetre, TableFichiers, TableModule, TableNoyau, TablePiece, TableSurface, TableSurfaces, Texte, APPLET, CONTRAT, UNIQUE};
use crate::draw::{Morceau, Rect};
use crate::entrees;
use crate::fenetres::{bouton_atelier, ecrire_place, id_de, lire_place, Cle, Modele, Place, Titre};
use crate::fichiers::{self, Ouvreur};
use crate::graphique::{self, Carnet, Nuanceurs};
use crate::interface::{self, Element};
use crate::mesure;
use crate::pannes::{self, pendant, Constat};
use crate::reseau::{self, Prise};
use crate::archives::{self, Chantier};
use crate::reveils;
use crate::son::{self, Fichiers, Poste};
use crate::surfaces::{Nature, Noeud, Parts};
use crate::tnt;
use crate::ui::{id, sub_id, Id, Region};
use crate::veille::Travail;
use crate::versions::Registre;
use crate::widgets::{Cx, Icon, Scrolls, Theme};
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, RwLock};
use std::time::{Duration, Instant};

extern "C" {
    fn dlopen(nom: *const c_char, drapeaux: c_int) -> *mut c_void;
    fn dlsym(h: *mut c_void, nom: *const c_char) -> *mut c_void;
    fn dlerror() -> *const c_char;
}
const RTLD_NOW: c_int = 2;
const RTLD_GLOBAL: c_int = 0x100;

/// Une pièce en place : son nom, son empreinte et sa table de fonctions.
#[derive(Clone)]
struct EnPlace {
    nom: String,
    empreinte: u64,
    fonctions: *const c_void,
}
// Une table de fonctions constante, dans une bibliothèque jamais refermée
unsafe impl Send for EnPlace {}
unsafe impl Sync for EnPlace {}

type Pieces = Arc<RwLock<Vec<EnPlace>>>;

/// Un applet de la barre du bas.
pub struct Applet {
    pub qui: Cle,
    pub icone: Icon,
    pub mot: String,
}

/// La zone défilante du volet d'un applet.
fn zone_volet(c: &Cle) -> Id {
    sub_id(id_de(c), id("volet") as usize)
}

/// Ce que reçoit un exemplaire : la table du contrat, en premier, puis ce qu'il faut au
/// noyau pour répondre.
#[repr(C)]
struct Service {
    table: TableNoyau,
    /// Le module et le numéro de l'exemplaire, pour dire qui travaille.
    qui: (String, u32),
    pieces: Pieces,
    ligne: Mutex<String>,
    panne: Mutex<Option<String>>,
    /// Le découpage de la fenêtre, et pourquoi le dernier demandé a été refusé.
    arbre: Mutex<Option<Arc<Noeud>>>,
    refus: Mutex<Option<String>>,
    /// Ce qu'il dit de sa fenêtre : sa taille minimale en dp, un travail que la fermer perdrait,
    /// et sa dernière demande de plein écran (1 : tout l'écran, 2 : le rendre).
    minimum: Mutex<(f32, f32)>,
    non_enregistre: AtomicBool,
    /// Ce qu'il dit de l'arrière-plan : rien (`TU`), oui (`CONTINUE`) ou non (`FINI`).
    arriere: AtomicU32,
    plein: AtomicU32,
    /// Comment elle se montre : cachée, visible, en plein écran (`contrat::Vue`).
    vue: AtomicU32,
    /// Il lit les manettes.
    ecoute: AtomicBool,
    /// Son applet dans la barre du bas : l'icône et le mot.
    applet: Mutex<Option<(String, String)>>,
    /// Le fichier que montre sa fenêtre ; celui qu'on lui demande d'ouvrir ; celui qu'il demande
    /// d'ouvrir, et à quel module.
    fichier: Mutex<String>,
    recu: Mutex<Option<String>>,
    ouvrir: Mutex<Option<(String, String)>>,
    /// Le module qu'il demande de compiler.
    compiler: Mutex<Option<String>>,
    /// Ce qu'il a confié au processeur graphique.
    carnet: Carnet,
    /// Ses entrées dans le mixeur, et ses sons.
    poste: Poste,
    /// Ses connexions.
    prise: Prise,
    /// Ses archives en cours.
    chantier: Chantier,
    /// Les réglages de départ de son module.
    depart: Depart,
}

/// L'état que reçoit un nouvel exemplaire d'un module ; vide s'il n'en a pas donné.
type Depart = Arc<Mutex<String>>;

/// Les réponses d'un exemplaire à « continuer sans fenêtre ? ».
const TU: u32 = 0;
const CONTINUE: u32 = 1;
const FINI: u32 = 2;

impl Service {
    /// L'exemplaire s'arrête : ses images, ses sons, ses connexions et ses archives aussi.
    fn rendre(&self) {
        self.carnet.fermer();
        self.poste.fermer();
        self.prise.fermer();
        self.chantier.fermer();
    }
    /// Ce que le processeur graphique et le mixeur n'ont pas accepté.
    fn refuses(&self) -> Vec<String> {
        [self.carnet.refus(), self.poste.refus()].concat()
    }
}

/// # Safety
/// `n` est la table donnée à un exemplaire qui vit encore.
pub unsafe fn carnet<'a>(n: *const TableNoyau) -> &'a Carnet {
    &(*(n as *const Service)).carnet
}

/// # Safety
/// `n` est la table donnée à un exemplaire qui vit encore.
pub unsafe fn poste<'a>(n: *const TableNoyau) -> &'a Poste {
    &(*(n as *const Service)).poste
}

/// # Safety
/// `n` est la table donnée à un exemplaire qui vit encore.
pub unsafe fn prise<'a>(n: *const TableNoyau) -> &'a Prise {
    &(*(n as *const Service)).prise
}

/// # Safety
/// `n` est la table donnée à un exemplaire qui vit encore.
pub unsafe fn chantier<'a>(n: *const TableNoyau) -> &'a Chantier {
    &(*(n as *const Service)).chantier
}

/// # Safety
/// `n` est la table donnée à un exemplaire qui vit encore.
pub unsafe fn ecoute<'a>(n: *const TableNoyau) -> &'a AtomicBool {
    &(*(n as *const Service)).ecoute
}

fn verrou<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

extern "C" fn donner_piece(n: *const TableNoyau, nom: Texte) -> *const c_void {
    let (s, nom) = unsafe { (&*(n as *const Service), nom.lire()) };
    match nom.as_str() {
        "reflow.surfaces" => return &raw const SURFACES as *const c_void,
        "reflow.fenetre" => return &raw const FENETRE as *const c_void,
        "reflow.applet" => return &raw const APPLETS as *const c_void,
        "reflow.fichiers" => return &raw const FICHIERS as *const c_void,
        "reflow.atelier" => return &raw const ATELIER as *const c_void,
        "reflow.icones" => return &raw const crate::icones::TABLE as *const c_void,
        "reflow.entrees" => return &raw const entrees::TABLE as *const c_void,
        "reflow.interface" => return &raw const interface::TABLE as *const c_void,
        "reflow.graphique" => return &raw const graphique::TABLE as *const c_void,
        "reflow.archives" => return &raw const archives::TABLE as *const c_void,
        "reflow.reseau" => return &raw const reseau::TABLE as *const c_void,
        "reflow.son" => return &raw const son::TABLE as *const c_void,
        "reflow.tnt" => return &raw const tnt::TABLE as *const c_void,
        _ => {}
    }
    let p = s.pieces.read().unwrap_or_else(|p| p.into_inner());
    p.iter().find(|e| e.nom == nom).map_or(std::ptr::null(), |e| e.fonctions)
}

extern "C" fn dire_ligne(n: *const TableNoyau, t: Texte) {
    let (s, t) = unsafe { (&*(n as *const Service), t.lire()) };
    *verrou(&s.ligne) = t.replace('\n', " ");
}

extern "C" fn dire_panne(n: *const TableNoyau, t: Texte) {
    let (s, t) = unsafe { (&*(n as *const Service), t.lire()) };
    // La première est la cause ; les suivantes, des conséquences
    verrou(&s.panne).get_or_insert(t);
}

extern "C" fn retenir(n: *const TableNoyau, t: Texte) {
    let (s, t) = unsafe { (&*(n as *const Service), t.lire()) };
    *verrou(&s.depart) = t;
}

static SURFACES: TableSurfaces = TableSurfaces { contrat: CONTRAT, taille: std::mem::size_of::<TableSurfaces>() as u32, decouper };

extern "C" fn decouper(n: *const TableNoyau, arbre: Texte) -> bool {
    let (s, t) = unsafe { (&*(n as *const Service), arbre.lire()) };
    let r = Noeud::lire(&t);
    let bon = r.is_ok();
    *verrou(&s.refus) = r.as_ref().err().cloned();
    if let Ok(a) = r {
        *verrou(&s.arbre) = Some(Arc::new(a));
    }
    crate::android::reveiller();
    bon
}

static APPLETS: TableApplet = TableApplet { contrat: CONTRAT, taille: std::mem::size_of::<TableApplet>() as u32, montrer: montrer_applet, retirer: retirer_applet };

fn poser_applet(n: *const TableNoyau, a: Option<(String, String)>) {
    let s = unsafe { &*(n as *const Service) };
    let mut place = verrou(&s.applet);
    if *place != a {
        *place = a;
        crate::android::reveiller();
    }
}

extern "C" fn montrer_applet(n: *const TableNoyau, icone: Texte, mot: Texte) {
    let (icone, mot) = unsafe { (icone.lire(), mot.lire()) };
    poser_applet(n, Some((icone, mot.replace('\n', " "))));
}

extern "C" fn retirer_applet(n: *const TableNoyau) {
    poser_applet(n, None);
}

static FENETRE: TableFenetre = TableFenetre { contrat: CONTRAT, taille: std::mem::size_of::<TableFenetre>() as u32, minimum, plein_ecran, non_enregistre, vue, arriere_plan };

extern "C" fn minimum(n: *const TableNoyau, largeur: f32, hauteur: f32) {
    let borne = |v: f32| if v.is_finite() { v.clamp(0.0, 4000.0) } else { 0.0 };
    let (s, voulu) = (unsafe { &*(n as *const Service) }, (borne(largeur), borne(hauteur)));
    if std::mem::replace(&mut *verrou(&s.minimum), voulu) != voulu {
        crate::android::reveiller();
    }
}

extern "C" fn plein_ecran(n: *const TableNoyau, oui: bool) {
    let s = unsafe { &*(n as *const Service) };
    s.plein.store(if oui { 1 } else { 2 }, Relaxed);
    // Rendre l'écran peut se demander de n'importe où ; le prendre, seulement en dessinant
    if !oui && s.vue.load(Relaxed) == 2 {
        crate::android::reveiller();
    }
}

extern "C" fn non_enregistre(n: *const TableNoyau, oui: bool) {
    unsafe { &*(n as *const Service) }.non_enregistre.store(oui, Relaxed);
}

extern "C" fn arriere_plan(n: *const TableNoyau, oui: bool) {
    let (s, dit) = (unsafe { &*(n as *const Service) }, if oui { CONTINUE } else { FINI });
    // Sans fenêtre, il se peut qu'il doive se fermer
    if s.arriere.swap(dit, Relaxed) != dit {
        crate::android::reveiller();
    }
}

extern "C" fn vue(n: *const TableNoyau) -> u32 {
    unsafe { &*(n as *const Service) }.vue.load(Relaxed)
}

static FICHIERS: TableFichiers = TableFichiers { contrat: CONTRAT, taille: std::mem::size_of::<TableFichiers>() as u32, ouvreurs, ouvrir: demander_ouverture, recu, montre: montrer_fichier };

extern "C" fn ouvreurs(_: *const TableNoyau, chemin: Texte, ecrire: Ecrire, sortie: *mut c_void) {
    let l: String = fichiers::pour(&unsafe { chemin.lire() }).iter().map(|o| format!("{} = {}\n", o.nom, o.titre)).collect();
    ecrire(sortie, Texte::de(&l));
}

/// Retient la demande : les fenêtres la lisent après le dessin (`Noyau::demandes_ouvrir`).
extern "C" fn demander_ouverture(n: *const TableNoyau, chemin: Texte, module: Texte) -> bool {
    let (s, chemin, module) = unsafe { (&*(n as *const Service), chemin.lire(), module.lire()) };
    let bon = !chemin.is_empty() && fichiers::pour(&chemin).iter().any(|o| o.nom == module);
    if bon {
        *verrou(&s.ouvrir) = Some((chemin, module));
    }
    bon
}

extern "C" fn recu(n: *const TableNoyau, ecrire: Ecrire, sortie: *mut c_void) -> bool {
    let chemin = verrou(&unsafe { &*(n as *const Service) }.recu).take();
    chemin.map(|c| ecrire(sortie, Texte::de(&c))).is_some()
}

extern "C" fn montrer_fichier(n: *const TableNoyau, chemin: Texte) {
    let (s, chemin) = unsafe { (&*(n as *const Service), chemin.lire()) };
    *verrou(&s.fichier) = chemin;
}

static ATELIER: TableAtelier = TableAtelier { contrat: CONTRAT, taille: std::mem::size_of::<TableAtelier>() as u32, module: module_de, compiler: demander_compilation, resultat };

extern "C" fn module_de(_: *const TableNoyau, chemin: Texte, ecrire: Ecrire, sortie: *mut c_void) -> bool {
    compilation::module_de(&unsafe { chemin.lire() }).map(|m| ecrire(sortie, Texte::de(&m))).is_some()
}

/// Retient la demande : les fenêtres la lisent après le dessin (`Noyau::demandes_compiler`).
extern "C" fn demander_compilation(n: *const TableNoyau, module: Texte) -> bool {
    let (s, module) = unsafe { (&*(n as *const Service), module.lire()) };
    let bon = compilation::existe(&module);
    if bon {
        *verrou(&s.compiler) = Some(module);
    }
    bon
}

extern "C" fn resultat(_: *const TableNoyau, module: Texte, passage: *mut u32, ecrire: Ecrire, sortie: *mut c_void) -> u32 {
    let r = compilation::resultat(&unsafe { module.lire() });
    if !passage.is_null() {
        unsafe { *passage = r.passage };
    }
    ecrire(sortie, Texte::de(&r.texte));
    r.etape
}

extern "C" fn ecrire(sortie: *mut c_void, t: Texte) {
    unsafe { (*(sortie as *mut String)).push_str(&t.lire()) }
}

/// Un exemplaire en marche. Sans `Drop` : oublié, il est abandonné.
#[derive(Clone, Copy)]
struct Vivant {
    table: &'static TableModule,
    service: *mut Service,
    corps: *mut c_void,
}

impl Vivant {
    /// Crée un exemplaire ; en cas d'échec, dit pourquoi.
    fn creer(c: &Charge, numero: u32, etat: &str) -> Result<Vivant, String> {
        let place = reveils::place();
        let noyau = TableNoyau {
            contrat: CONTRAT,
            taille: std::mem::size_of::<TableNoyau>() as u32,
            reveiller: reveils::fonction(place),
            piece: donner_piece,
            ligne: dire_ligne,
            panne: dire_panne,
            retenir,
        };
        let (table, qui) = (c.table, (c.nom.clone(), numero));
        let service = Box::into_raw(Box::new(Service { table: noyau, qui, pieces: c.pieces.clone(), ligne: Mutex::default(), panne: Mutex::default(), arbre: Mutex::default(), refus: Mutex::default(), minimum: Mutex::default(), non_enregistre: AtomicBool::new(false), arriere: AtomicU32::new(TU), plein: AtomicU32::new(0), vue: AtomicU32::new(0), ecoute: AtomicBool::new(false), applet: Mutex::default(), fichier: Mutex::default(), recu: Mutex::default(), ouvrir: Mutex::default(), compiler: Mutex::default(), carnet: Carnet::new(c.nuanceurs.clone(), place), poste: Poste::new(&c.nom, &nommer(&c.nom, Some(table)), c.sons.clone(), place), prise: Prise::new(place), chantier: Chantier::new(place), depart: c.depart.clone() }));
        let corps = pendant((c.nom.as_str(), numero), "la création de l'exemplaire", "", 0, || (table.creer)(service as *const TableNoyau, Texte::de(etat)));
        let v = Vivant { table, service, corps };
        // Un module ne commence pas en plein écran : ce serait sans qu'on l'ait touché
        v.service().plein.store(0, Relaxed);
        let r = match v.panne() {
            Some(p) => Err(p),
            None if v.corps.is_null() => Err("le module a refusé cet état".into()),
            None => Ok(v),
        };
        if r.is_err() {
            v.service().rendre();
        }
        r
    }
    fn service(&self) -> &Service {
        unsafe { &*self.service }
    }
    /// Combien de fois il a demandé à se redessiner.
    fn reveils(&self) -> u32 {
        reveils::compte(self.service().carnet.place)
    }
    /// Fait travailler le module ; il répond de ce qui arrive avant son retour.
    fn pendant<R>(&self, quoi: &str, surface: &str, f: impl FnOnce() -> R) -> R {
        let (module, numero) = &self.service().qui;
        pendant((module.as_str(), *numero), quoi, surface, 0, f)
    }
    /// Lui demande d'arrêter son travail ; faux s'il ne sait pas, ou s'il date d'avant la 2.10.
    fn arreter(&self) -> bool {
        let connue = self.table.taille as usize >= std::mem::offset_of!(TableModule, arreter) + std::mem::size_of::<usize>();
        connue && self.table.arreter.is_some_and(|f| self.pendant("l'arrêt de son travail", "", || f(self.corps)))
    }
    fn panne(&self) -> Option<String> {
        verrou(&self.service().panne).clone()
    }
    fn ligne(&self) -> String {
        verrou(&self.service().ligne).clone()
    }
    fn arriere(&self) -> u32 {
        self.service().arriere.load(Relaxed)
    }
    fn arbre(&self) -> Option<Arc<Noeud>> {
        verrou(&self.service().arbre).clone()
    }
    fn etat(&self) -> Result<String, String> {
        let mut s = String::new();
        let sortie = &mut s as *mut String as *mut c_void;
        self.pendant("l'enregistrement de son état", "", || (self.table.sauver)(self.corps, ecrire, sortie));
        self.panne().map_or(Ok(s), Err)
    }
    /// Après `detruire`, le module n'a plus de fil : sa table peut être rendue, sauf panne.
    fn detruire(self) {
        self.pendant("sa fermeture", "", || (self.table.detruire)(self.corps));
        self.service().rendre();
        if let Some(p) = self.panne() {
            crate::android::log(&format!("module, à la destruction : {p}"));
        } else {
            drop(unsafe { Box::from_raw(self.service) });
        }
    }
}

/// Tout ce dont dépend le dessin d'une fenêtre, à part le module lui-même.
#[derive(PartialEq)]
struct Cadre {
    r: Rect,
    socle: Option<Rect>,
    dp: f32,
    theme: Theme,
    vue: u32,
    reveils: u32,
    /// L'atlas des lettres (`Text::generation`).
    lettres: u32,
}

/// Le dernier dessin d'une fenêtre, à reposer tel quel tant que rien n'a changé.
struct Souvenir {
    cadre: Cadre,
    arbre: Arc<Noeud>,
    dessin: Morceau,
}

struct Exemplaire {
    numero: u32,
    vivant: Option<Vivant>,
    /// L'état après le dernier appel réussi.
    etat: String,
    panne: Option<String>,
    /// Sa panne a arrêté Reflow : il n'est pas relancé tant que le code de cette empreinte est
    /// là. 0 : le code en cause n'est pas connu, il attend une compilation qui change le module.
    retenu: Option<u64>,
    /// Il avait une fenêtre : en panne, il la garde pour le dire.
    fenetre: bool,
    /// On a fermé sa fenêtre, et il continue sans elle.
    sans: bool,
    /// Où était cette fenêtre, en Free flow.
    place: Option<Place>,
    /// Les parts des surfaces que l'utilisateur a changées.
    parts: Parts,
    /// La limite tenue du doigt, et l'écart du doigt à elle.
    tirage: Option<(usize, f32)>,
    /// Ses zones à gestes à la dernière image, et l'exemplaire qui les avait déclarées.
    zones: Vec<Id>,
    dessine: *mut c_void,
    /// Son dernier dessin, s'il peut resservir ; ce qu'on y touchait, et ses éléments.
    souvenir: Option<Souvenir>,
    touchables: Vec<Region>,
    elements: Vec<Element>,
    /// Il est à l'écran à cette image.
    montre: bool,
}

/// Combien de modules récents se retiennent : quelques-uns de plus que le menu démarrer n'en montre,
/// car un module effacé n'y paraît plus.
const RECENTS: usize = 8;

pub const INCHANGE: &str = "Rien n'a changé.";

/// L'épaisseur touchable d'une limite, et ce que garde chaque voisine, en dp.
const LIMITE: f32 = 20.0;
const MINI: f32 = 48.0;

impl Exemplaire {
    fn neuf(numero: u32, etat: String) -> Exemplaire {
        Exemplaire { numero, vivant: None, etat, panne: None, retenu: None, fenetre: false, sans: false, place: None, parts: Vec::new(), tirage: None, zones: Vec::new(), dessine: std::ptr::null_mut(), souvenir: None, touchables: Vec::new(), elements: Vec::new(), montre: false }
    }
    fn a_fenetre(&self) -> bool {
        self.vivant.map_or(self.fenetre && self.panne.is_some(), |v| !self.sans && v.arbre().is_some())
    }
    fn abandonner(&mut self, panne: String) {
        // Sans fenêtre, il en retrouve une pour dire sa panne
        self.fenetre = self.a_fenetre() || self.sans;
        self.sans = false;
        self.panne = Some(panne);
        if let Some(v) = self.vivant.take() {
            v.service().rendre();
        }
    }
    fn retenir(&mut self, empreinte: u64, panne: String) {
        (self.retenu, self.panne, self.fenetre, self.sans) = (Some(empreinte), Some(panne), true, false);
    }
    /// Relève la panne qu'un appel, ou un fil du module, a pu déclarer ; sinon, l'état.
    fn relever(&mut self) {
        let Some(v) = self.vivant else { return };
        match v.panne().map_or_else(|| v.etat(), Err) {
            Ok(e) => self.etat = e,
            Err(p) => self.abandonner(p),
        }
    }
    /// Faut-il encore se garder de le relancer, avec ces morceaux de code ? `premiere` : le
    /// module n'était pas chargé, on ne sait pas s'il a changé.
    fn attend(&self, codes: &[u64], premiere: bool) -> bool {
        self.retenu.is_some_and(|r| if r == 0 { premiere } else { codes.contains(&r) })
    }
    fn lancer(&mut self, c: &Charge) {
        (self.panne, self.retenu) = (None, None);
        self.dessine = std::ptr::null_mut();
        match Vivant::creer(c, self.numero, &self.etat) {
            Ok(v) => self.poser(v),
            Err(p) => self.panne = Some(p),
        }
    }
    fn poser(&mut self, v: Vivant) {
        // Il continuait sans fenêtre : c'est à lui de dire quand il a fini
        if self.sans {
            _ = v.service().arriere.compare_exchange(TU, CONTINUE, Relaxed, Relaxed);
        }
        self.vivant = Some(v);
    }
}

/// Un module ouvert et ses pièces.
struct Charge {
    nom: String,
    empreinte: u64,
    table: &'static TableModule,
    pieces: Pieces,
    nuanceurs: Nuanceurs,
    sons: Fichiers,
    depart: Depart,
}

struct Module {
    nom: String,
    charge: Option<Charge>,
    /// Celle que disait le descriptif de ce qui est chargé ; vide s'il ne disait rien.
    version: String,
    /// Leurs textes, relus à chaque livraison ; les exemplaires les partagent. De même ses sons.
    nuanceurs: Nuanceurs,
    sons: Fichiers,
    /// Les réglages de départ, que ses exemplaires donnent.
    depart: Depart,
    exemplaires: Vec<Exemplaire>,
    /// Ce que la dernière livraison a changé, ou pourquoi elle n'a rien changé.
    dit: String,
    erreur: Option<String>,
    /// La bibliothèque dont l'ouverture a arrêté Reflow, et ce qui s'est passé.
    banni: Option<(u64, String)>,
    /// Depuis quand la version en place l'est.
    depuis: Option<Instant>,
}

impl Module {
    /// La version qui tourne ; vide s'il n'est pas chargé, ou s'il ne la dit pas.
    fn version(&self) -> String {
        let Some(c) = &self.charge else { return String::new() };
        if self.version.is_empty() { unsafe { c.table.version.lire() } } else { self.version.clone() }
    }
}

/// Une version a fait ses preuves quand elle a tourné ce temps sans panne.
const EPREUVE: Duration = Duration::from_secs(5);

/// Un module prêt à être mis en place : ses tables, avec leurs empreintes.
pub struct Ouvert {
    pub empreinte: u64,
    pub table: &'static TableModule,
    pub pieces: Vec<(String, u64, &'static TablePiece)>,
}

/// Ce qu'il y a à montrer d'un exemplaire.
pub struct VueExemplaire {
    pub numero: u32,
    pub en_marche: bool,
    /// Il a une fenêtre, où il se relance et se ferme.
    pub fenetre: bool,
    /// Il continue sans la fenêtre qu'on lui a fermée.
    pub sans: bool,
    pub ligne: String,
    pub panne: Option<String>,
    /// Pourquoi le dernier découpage demandé a été refusé.
    pub refus: Option<String>,
    /// Ce que le processeur graphique ou le mixeur n'a pas accepté.
    pub refuses: Vec<String>,
}

/// Ce qu'il y a à montrer d'un module.
pub struct VueModule {
    pub nom: String,
    pub titre: String,
    /// Vide si le module n'est pas chargé, ou s'il ne la dit pas.
    pub version: String,
    pub descriptif: Descriptif,
    /// Ce qui ne va pas dans son descriptif.
    pub faute: Option<String>,
    pub charge: bool,
    pub pieces: Vec<String>,
    pub dit: String,
    pub erreur: Option<String>,
    /// Une version précédente est gardée.
    pub precedente: bool,
    pub exemplaires: Vec<VueExemplaire>,
}

impl VueModule {
    /// Il y a quelque chose à corriger ou à relancer.
    pub fn probleme(&self) -> bool {
        self.erreur.is_some() || self.faute.is_some() || self.exemplaires.iter().any(|e| e.panne.is_some() || e.refus.is_some() || !e.refuses.is_empty())
    }

    /// En deux mots, le plus grave d'abord ; vide s'il n'y a rien à dire.
    pub fn etat(&self) -> String {
        let fenetres = self.exemplaires.iter().filter(|e| e.fenetre).count();
        if self.exemplaires.iter().any(|e| e.panne.is_some()) {
            "en panne".into()
        } else if self.probleme() {
            "erreur".into()
        } else if !self.charge {
            "pas chargé".into()
        } else if self.exemplaires.len() > fenetres {
            "sans fenêtre".into()
        } else {
            match fenetres {
                0 => String::new(),
                1 => "1 fenêtre".into(),
                n => format!("{n} fenêtres"),
            }
        }
    }
}

#[derive(Default)]
pub struct Noyau {
    modules: Vec<Module>,
    /// `espace.txt`, et ce qui y est écrit.
    espace: Option<(PathBuf, String)>,
    /// La disposition des fenêtres, en texte : la première ligne d'`espace.txt`.
    pub disposition: String,
    /// Les modules ouverts par l'utilisateur, le dernier d'abord ; dans `espace.txt` aussi.
    pub recents: Vec<String>,
    /// Les éléments du volet ouvert, à la dernière image.
    elements: Vec<(Cle, Element)>,
    /// La dernière fenêtre dessinée l'a été en reposant son dessin d'avant.
    pub repris: bool,
    versions: Registre,
    /// Ce qui a arrêté Reflow la dernière fois, si aucun module n'est en cause.
    pub arret: Option<String>,
    /// Les modules à compiler, chacun seul, dès que l'atelier sera libre.
    pub a_compiler: Vec<String>,
    /// Les exemplaires fermés depuis la dernière image (`id_de`).
    pub fermees: Vec<Id>,
    /// Reflow s'est arrêtée dès son lancement, sans coupable connu : ne pas relancer les modules.
    prudent: bool,
    /// Plusieurs modules jamais vus arrivent ensemble : aucun n'ouvre sa fenêtre.
    en_nombre: bool,
}

/// Ce que demande la fenêtre d'un exemplaire en panne.
enum Remede {
    Relancer { avec_etat: bool },
    Revenir,
    Fermer,
}

impl Noyau {
    /// Relit `espace.txt`, une fois, et le dit ; les exemplaires attendent que leur module soit
    /// chargé.
    pub fn retrouver(&mut self, fichier: &Path) -> bool {
        if self.espace.is_some() {
            return false;
        }
        let t = match std::fs::read(fichier) {
            Ok(v) => String::from_utf8_lossy(&v).into_owned(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            // Illisible n'est pas vide : ne pas l'écraser
            Err(e) => {
                crate::android::log(&format!("{} : {e}", fichier.display()));
                return false;
            }
        };
        let tete: Vec<(&str, &str)> = t.lines().take_while(|l| !l.starts_with('[')).filter_map(|l| l.split_once('=')).map(|(c, v)| (c.trim(), v.trim())).collect();
        self.disposition = tete.iter().find(|(c, _)| *c == "fenetres").map_or(String::new(), |(_, v)| v.to_string());
        self.recents = tete.iter().find(|(c, _)| *c == "recents").map_or(Vec::new(), |(_, v)| v.split_whitespace().take(RECENTS).map(str::to_string).collect());
        for (nom, numero, etat) in lire_espace(&t) {
            let m = self.module(&nom);
            if numero == DEPART {
                *verrou(&m.depart) = etat;
            } else if m.exemplaires.iter().all(|e| e.numero != numero) {
                let mut e = Exemplaire::neuf(numero, etat);
                let cle = format!("parts {nom}.{numero}");
                e.parts = tete.iter().find(|(c, _)| *c == cle).map_or(Vec::new(), |(_, v)| lire_parts(v));
                let cle = format!("panne {nom}.{numero}");
                if let Some((r, p)) = tete.iter().find(|(c, _)| *c == cle).and_then(|(_, v)| lire_panne(v)) {
                    e.retenir(r, p);
                }
                let cle = format!("sans-fenetre {nom}.{numero}");
                if let Some((_, v)) = tete.iter().find(|(c, _)| *c == cle) {
                    (e.sans, e.place) = (e.retenu.is_none(), lire_place(v.split_whitespace()));
                }
                m.exemplaires.push(e);
            }
        }
        for (nom, v) in tete.iter().filter_map(|(c, v)| Some((c.strip_prefix("refuse ")?, v))) {
            self.module(nom).banni = lire_panne(v);
        }
        self.espace = Some((fichier.to_path_buf(), t));
        true
    }

    /// Où sont notées les versions, et les bibliothèques compilées.
    pub fn retrouver_versions(&mut self, fichier: &Path, dossier: &Path) {
        self.versions = Registre::lire(fichier, dossier);
    }

    /// Retient ce qui a arrêté Reflow la dernière fois : le module en cause ne sera pas relancé
    /// avec les autres, et sa fenêtre le dit.
    pub fn constater(&mut self, c: Constat) {
        crate::android::log(&format!("dernier arrêt : {}", c.texte.replace('\n', " ")));
        let Some(nom) = c.module else {
            self.prudent = c.tot;
            self.arret = Some(if c.tot { format!("{}\nC'était au lancement : les modules n'ont pas été relancés. « Compiler et charger » les relance.", c.texte) } else { c.texte });
            return;
        };
        self.versions.marquer(&nom, false);
        let m = self.module(&nom);
        if c.ouverture {
            m.erreur = Some(c.texte.clone());
            m.banni = Some((c.empreinte, c.texte));
            return;
        }
        // Ouvert depuis trop peu de temps, il n'était pas encore dans `espace.txt`
        if m.exemplaires.iter().all(|e| c.numero != 0 && e.numero != c.numero) {
            m.exemplaires.push(Exemplaire::neuf(c.numero.max(1), String::new()));
        }
        m.exemplaires.iter_mut().filter(|e| c.numero == 0 || e.numero == c.numero).for_each(|e| e.retenir(c.empreinte, c.texte.clone()));
    }

    /// Relance les modules tels qu'ils étaient en place, sans rien compiler : ceux qui avaient une
    /// fenêtre la retrouvent.
    pub fn relancer_tous(&mut self, l: &Lieux) {
        if self.prudent {
            return;
        }
        for x in deja_en_place(l, &self.versions) {
            self.livrer(x, &l.outils());
        }
    }

    /// Note les versions qui ont fait leurs preuves, et celles qui sont tombées en panne.
    fn eprouver(&mut self) {
        for m in &self.modules {
            if m.exemplaires.iter().any(|e| e.panne.is_some()) {
                self.versions.marquer(&m.nom, false);
            } else if m.exemplaires.iter().any(|e| e.vivant.is_some()) && m.depuis.is_some_and(|d| d.elapsed() > EPREUVE) {
                self.versions.marquer(&m.nom, true);
            }
        }
        self.versions.ecrire();
    }

    /// Revient à la version précédente d'un module. L'atelier doit ensuite la livrer.
    pub fn revenir(&mut self, nom: &str) -> Result<(), String> {
        self.versions.revenir(nom)?;
        let m = self.module(nom);
        m.banni = None;
        m.exemplaires.iter_mut().for_each(|e| e.retenu = None);
        Ok(())
    }

    /// Relève les états et écrit `espace.txt` s'il a changé.
    pub fn enregistrer(&mut self) {
        self.modules.iter_mut().flat_map(|m| &mut m.exemplaires).for_each(|e| e.relever());
        self.eprouver();
        let t = self.ecrire_espace();
        let Some((f, ecrit)) = &mut self.espace else { return };
        if *ecrit == t {
            return;
        }
        // Écrit à côté, puis mis en place : une écriture coupée ne perd pas les états
        let neuf = f.with_extension("txt.neuf");
        match std::fs::write(&neuf, &t).and_then(|_| std::fs::rename(&neuf, &*f)) {
            Ok(()) => *ecrit = t,
            Err(e) => crate::android::log(&format!("{} : {e}", f.display())),
        }
    }

    fn ecrire_espace(&self) -> String {
        let mut r = if self.disposition.is_empty() { String::new() } else { format!("fenetres = {}\n", self.disposition) };
        if !self.recents.is_empty() {
            r += &format!("recents = {}\n", self.recents.join(" "));
        }
        for m in &self.modules {
            for e in m.exemplaires.iter().filter(|e| !e.parts.is_empty()) {
                let p: Vec<String> = e.parts.iter().map(|(c, v)| format!("{c} {v:.4}")).collect();
                r += &format!("parts {}.{} = {}\n", m.nom, e.numero, p.join(", "));
            }
        }
        for m in &self.modules {
            for e in m.exemplaires.iter().filter(|e| e.sans) {
                r += &format!("sans-fenetre {}.{} = {}\n", m.nom, e.numero, e.place.map_or("oui".into(), ecrire_place));
            }
        }
        // Une panne qui a arrêté Reflow se retient d'un lancement à l'autre
        for m in &self.modules {
            for (e, p) in m.exemplaires.iter().filter_map(|e| Some((e, e.retenu.zip(e.panne.as_ref())?))) {
                r += &format!("panne {}.{} = {}\n", m.nom, e.numero, ecrire_panne(p.0, p.1));
            }
            if let Some((r2, p)) = &m.banni {
                r += &format!("refuse {} = {}\n", m.nom, ecrire_panne(*r2, p));
            }
        }
        if !r.is_empty() {
            r.push('\n');
        }
        for m in &self.modules {
            let depart = verrou(&m.depart).clone();
            let reglages = Some(("depart".to_string(), depart.as_str())).filter(|x| !x.1.is_empty());
            for (quoi, etat) in reglages.into_iter().chain(m.exemplaires.iter().map(|e| (e.numero.to_string(), e.etat.as_str()))) {
                r += &format!("[{} {quoi}]\n", m.nom);
                for l in etat.lines().filter(|l| !l.is_empty()) {
                    // Une ligne d'état ne doit pas passer pour un titre
                    r += if l.starts_with(['[', '\\']) { "\\" } else { "" };
                    r += l;
                    r.push('\n');
                }
                r.push('\n');
            }
        }
        r
    }

    /// Oublie les modules dont le dossier a disparu, sauf ceux qui tournent encore.
    pub fn oublier(&mut self, existe: impl Fn(&str) -> bool) {
        self.modules.retain(|m| !m.exemplaires.is_empty() || existe(&m.nom));
        self.publier();
    }

    fn module(&mut self, nom: &str) -> &mut Module {
        let i = self.modules.iter().position(|m| m.nom == nom).unwrap_or_else(|| {
            self.modules.push(Module { nom: nom.into(), charge: None, version: String::new(), nuanceurs: Nuanceurs::default(), sons: Fichiers::default(), depart: Depart::default(), exemplaires: Vec::new(), dit: String::new(), erreur: None, banni: None, depuis: None });
            self.modules.len() - 1
        });
        &mut self.modules[i]
    }

    /// Les modules que l'atelier va livrer. À la première installation, ils sont tous neufs.
    pub fn attendre(&mut self, noms: &[String]) {
        let neuf = |n: &&String| !self.versions.connait(n) && self.modules.iter().all(|m| m.nom != **n);
        self.en_nombre = noms.iter().filter(neuf).count() > 1;
    }

    /// Met en place ce que l'atelier livre. `outils` : où est la bibliothèque du C++.
    pub fn livrer(&mut self, l: Livraison, outils: &Path) {
        let (compile, secondes, fautes) = (!l.dit.is_empty(), l.secondes, l.fautes);
        let m = self.module(&l.module);
        // Les nuanceurs et les sons se changent sans rien compiler, même si le module, lui, ne
        // compile pas
        let mut change = {
            let mut place = m.nuanceurs.write().unwrap_or_else(|p| p.into_inner());
            let change: Vec<String> = l.nuanceurs.iter().filter(|n| place.iter().any(|a| a.0 == n.0 && a.1 != n.1)).map(|n| format!("Nuanceur « {} »", n.0)).collect();
            *place = l.nuanceurs;
            change
        };
        {
            let mut place = m.sons.write().unwrap_or_else(|p| p.into_inner());
            change.extend(l.sons.iter().filter(|n| place.iter().any(|a| a.0 == n.0 && a.1 != n.1)).map(|n| format!("Son « {} »", n.0)));
            *place = l.sons;
        }
        m.exemplaires.iter().filter_map(|e| e.vivant).for_each(|v| {
            v.service().carnet.actualiser();
            v.service().poste.actualiser();
        });
        let mut jeu = Vec::new();
        let r = l.unites.and_then(|(module, pieces)| {
            jeu.extend([module.clone()].into_iter().chain(pieces.iter().cloned()));
            if let Some((_, p)) = m.banni.as_ref().filter(|b| jeu.iter().any(|u| u.empreinte == b.0)) {
                return Err(format!("{p}\nIl attend une version corrigée."));
            }
            let deja = m.charge.as_ref();
            // Ce qui n'a pas changé n'est pas rouvert
            let table = match deja.filter(|c| c.empreinte == module.empreinte) {
                Some(c) => c.table,
                None => ouvrir_module(&module, &module.nom, outils)?,
            };
            let mut p = Vec::new();
            for u in &pieces {
                p.push((u.nom.clone(), u.empreinte, ouvrir_piece(u, &module.nom, outils)?));
            }
            Ok(Ouvert { empreinte: module.empreinte, table, pieces: p })
        });
        // L'ancienne a-t-elle marché ? À savoir avant de la remplacer
        self.eprouver();
        let bilan = match r.and_then(|o| self.installer(&l.module, o)) {
            Ok(mut quoi) => {
                self.versions.installer(&l.module, jeu);
                self.versions.numeroter(&l.module, &l.version);
                self.versions.ecrire();
                let m = self.module(&l.module);
                m.version = l.version;
                m.banni = None;
                if quoi != INCHANGE {
                    m.depuis = Some(Instant::now());
                }
                if !change.is_empty() {
                    let dit = format!("Changé sans compiler : {}.", change.join(", "));
                    quoi = if quoi == INCHANGE { dit } else { format!("{quoi} {dit}") };
                }
                let bref = (secondes > 0.0).then(|| format!("Compilé en {} s. {quoi}", format!("{secondes:.1}").replace('.', ",")));
                m.dit = if l.dit.is_empty() { quoi } else { format!("{quoi} {}", l.dit) };
                m.erreur = None;
                Ok(bref.unwrap_or_else(|| m.dit.clone()))
            }
            Err(e) => {
                let m = self.module(&l.module);
                m.dit.clear();
                m.erreur = Some(e.clone());
                Err(if fautes.is_empty() { compilation::sans_lieu(&e) } else { fautes })
            }
        };
        // Demandé encore depuis : ce n'est pas la bonne version
        if !self.a_compiler.contains(&l.module) {
            compilation::finir(&l.module, bilan, compile);
            self.redessiner();
        }
    }

    /// Chaque fenêtre se redessine : ce qu'elle peut lire du noyau a changé.
    fn redessiner(&mut self) {
        self.modules.iter_mut().flat_map(|m| &mut m.exemplaires).for_each(|e| e.souvenir = None);
    }

    /// Un module demande d'en compiler un.
    pub fn demander_compilation(&mut self, nom: String) {
        compilation::commencer(&nom);
        if !self.a_compiler.contains(&nom) {
            self.a_compiler.push(nom);
        }
        self.redessiner();
    }

    /// L'atelier a fini : ceux qu'il n'a pas livrés ne le seront plus.
    pub fn abandonner(&mut self, pourquoi: &str) {
        let perdus: Vec<String> = compilation::en_cours().into_iter().filter(|n| !self.a_compiler.contains(n)).collect();
        for nom in perdus {
            compilation::finir(&nom, Err(compilation::sans_lieu(pourquoi)), true);
            self.redessiner();
        }
    }

    /// Le cœur du remplacement à chaud ; dit ce qui a été fait, ou pourquoi rien ne change.
    pub fn installer(&mut self, nom: &str, o: Ouvert) -> Result<String, String> {
        // `options` est venu après : une table d'avant reste bonne
        verifier(o.table.contrat, o.table.taille as usize, std::mem::offset_of!(TableModule, options), o.table.nom, nom)?;
        let mut en_place = Vec::new();
        for (n, empreinte, t) in &o.pieces {
            verifier(t.contrat, t.taille as usize, std::mem::size_of::<TablePiece>(), t.nom, n).map_err(|e| format!("pièce {n} : {e}"))?;
            if t.fonctions.is_null() {
                return Err(format!("pièce {n} : pas de fonctions"));
            }
            en_place.push(EnPlace { nom: n.clone(), empreinte: *empreinte, fonctions: t.fonctions });
        }
        let codes: Vec<u64> = [o.empreinte].into_iter().chain(en_place.iter().map(|p| p.empreinte)).collect();
        let se_montre = !self.en_nombre && !self.versions.connait(nom);
        let m = self.module(nom);
        m.exemplaires.iter_mut().for_each(|e| e.relever());

        // Le même module : ses pièces s'échangent, les données ne bougent pas
        if let Some(c) = m.charge.as_ref().filter(|c| c.empreinte == o.empreinte) {
            let mut place = c.pieces.write().unwrap_or_else(|p| p.into_inner());
            let change: Vec<&str> = en_place.iter().filter(|n| place.iter().all(|a| (&a.nom, a.empreinte) != (&n.nom, n.empreinte))).map(|n| n.nom.as_str()).collect();
            let r = match change.as_slice() {
                [] if place.len() == en_place.len() => INCHANGE.to_string(),
                [] => "Pièce retirée.".to_string(),
                [une] => format!("Pièce « {une} » échangée, données intactes."),
                n => format!("Pièces {} échangées, données intactes.", n.join(", ")),
            };
            let relancer = !change.is_empty();
            *place = en_place;
            drop(place);
            // Une pièce échangée peut dessiner autrement
            m.exemplaires.iter_mut().for_each(|e| e.souvenir = None);
            // Une version corrigée relance ce qui était en panne
            if relancer {
                m.exemplaires.iter_mut().filter(|e| e.vivant.is_none() && !e.attend(&codes, false)).for_each(|e| e.lancer(c));
            }
            return Ok(r);
        }

        let neuve = Charge { nom: nom.into(), empreinte: o.empreinte, table: o.table, pieces: Arc::new(RwLock::new(en_place)), nuanceurs: m.nuanceurs.clone(), sons: m.sons.clone(), depart: m.depart.clone() };
        let premiere = m.charge.is_none();
        // Un module tout neuf, arrivé seul, se montre ; un module connu ne rouvre pas une fenêtre
        // qu'on a fermée
        if premiere && se_montre && m.exemplaires.is_empty() {
            m.exemplaires.push(Exemplaire::neuf(1, verrou(&m.depart).clone()));
        }
        let mut nouveaux = Vec::new();
        for e in &m.exemplaires {
            // Celui dont la panne a arrêté Reflow attend un code corrigé
            if e.attend(&codes, premiere) {
                nouveaux.push(None);
                continue;
            }
            let n = Vivant::creer(&neuve, e.numero, &e.etat);
            if let (Err(p), true) = (&n, e.vivant.is_some()) {
                let raison = format!("remplacement abandonné, l'ancienne version reste en place : {p}");
                nouveaux.into_iter().flatten().flat_map(|n: Result<Vivant, String>| n).for_each(Vivant::detruire);
                return Err(raison);
            }
            nouveaux.push(Some(n));
        }
        for (e, n) in m.exemplaires.iter_mut().zip(nouveaux) {
            let Some(n) = n else { continue };
            e.retenu = None;
            if let Some(v) = e.vivant.take() {
                v.detruire();
            }
            match n {
                Ok(v) => {
                    e.poser(v);
                    e.panne = None;
                }
                Err(p) => e.panne = Some(p),
            }
        }
        m.charge = Some(neuve);
        self.publier();
        Ok(if premiere { "Module chargé." } else { "Module remplacé, état repris." }.to_string())
    }

    /// Un descriptif a changé : les titres, et ce que les modules ouvrent.
    pub fn decrire(&mut self) {
        self.publier();
        self.redessiner();
    }

    /// Fait savoir quels modules chargés ouvrent des fichiers.
    fn publier(&self) {
        let charges = self.modules.iter().filter_map(|m| m.charge.as_ref());
        // Une table d'avant la 2.0 s'arrête avant ses types
        let dits = |c: &Charge| if c.table.taille as usize >= std::mem::offset_of!(TableModule, ouvre) + std::mem::size_of::<Texte>() { unsafe { c.table.ouvre.lire() } } else { String::new() };
        let ouvreurs = charges.map(|c| Ouvreur { nom: c.nom.clone(), titre: nommer(&c.nom, Some(c.table)).replace('\n', " "), types: descriptif::de(&c.nom).ouvre.unwrap_or_else(|| dits(c)) });
        fichiers::publier(ouvreurs.filter(|o| !o.types.trim().is_empty()).collect());
    }

    /// Ce que le rendu dit d'un nuanceur qu'un module vient de donner.
    pub fn juger(&self, numero: u32, erreur: &Option<String>) {
        self.modules.iter().flat_map(|m| &m.exemplaires).filter_map(|e| e.vivant).any(|v| v.service().carnet.juger(numero, erreur));
    }

    /// Android a repris le contexte graphique : les exemplaires qui y avaient quelque chose
    /// sont recréés avec leur état, et redonnent leurs maillages et leurs images.
    pub fn redonner(&mut self) {
        for m in &mut self.modules {
            let Some(c) = &m.charge else { continue };
            for e in m.exemplaires.iter_mut().filter(|e| e.vivant.is_some_and(|v| !v.service().carnet.vide())) {
                e.relever();
                if let Some(v) = e.vivant.take() {
                    v.detruire();
                    e.lancer(c);
                }
            }
        }
    }

    /// L'exemplaire à montrer plutôt que d'en ouvrir un autre, si ce module n'en veut qu'un.
    pub fn unique(&self, nom: &str) -> Option<Cle> {
        let m = self.modules.iter().find(|m| m.nom == nom)?;
        let t = m.charge.as_ref()?.table;
        // Une table d'avant la 1.6 s'arrête avant ses options
        let dit = || t.taille as usize >= std::mem::offset_of!(TableModule, options) + std::mem::size_of::<u32>() && t.options & UNIQUE != 0;
        let unique = descriptif::de(nom).unique.unwrap_or_else(dit);
        m.exemplaires.first().filter(|_| unique).map(|e| (m.nom.clone(), e.numero))
    }

    /// Un exemplaire de plus, avec les réglages de départ ; ou celui qui est déjà là, si le module
    /// n'en veut qu'un.
    pub fn ouvrir(&mut self, nom: &str) -> Result<u32, String> {
        if let Some(c) = self.unique(nom) {
            self.rouvrir(&c);
            self.retenir_recent(nom);
            return Ok(c.1);
        }
        let m = self.modules.iter_mut().find(|m| m.nom == nom).ok_or(format!("module inconnu : {nom}"))?;
        let c = m.charge.as_ref().ok_or("ce module n'est pas chargé")?;
        let numero = m.exemplaires.iter().map(|e| e.numero).max().unwrap_or(0) + 1;
        let mut e = Exemplaire::neuf(numero, verrou(&m.depart).clone());
        e.lancer(c);
        m.exemplaires.push(e);
        self.retenir_recent(nom);
        Ok(numero)
    }

    fn retenir_recent(&mut self, nom: &str) {
        self.recents.retain(|n| n != nom);
        self.recents.insert(0, nom.into());
        self.recents.truncate(RECENTS);
    }

    /// Fait ouvrir un fichier par un module : par l'exemplaire qui le montre déjà, par le seul s'il
    /// est unique, ou par un nouveau. Rend l'exemplaire, et vrai s'il était déjà là.
    pub fn ouvrir_fichier(&mut self, nom: &str, chemin: &str) -> Result<(Cle, bool), String> {
        let montre = |e: &&Exemplaire| e.vivant.is_some_and(|v| fichiers::meme(&verrou(&v.service().fichier), chemin));
        let m = self.modules.iter().find(|m| m.nom == nom).ok_or(format!("module inconnu : {nom}"))?;
        let la = m.exemplaires.iter().find(montre).map(|e| (nom.to_string(), e.numero)).or_else(|| self.unique(nom));
        let deja = la.is_some();
        let c = match la {
            Some(c) => c,
            None => (nom.to_string(), self.ouvrir(nom)?),
        };
        self.rouvrir(&c);
        let (_, e) = self.exemplaire(&c.0, c.1)?;
        // En panne, sa fenêtre le dit
        if let Some(v) = e.vivant {
            *verrou(&v.service().recu) = Some(chemin.into());
        }
        // Il le lira en se dessinant
        e.souvenir = None;
        Ok((c, deja))
    }

    fn exemplaire(&mut self, nom: &str, numero: u32) -> Result<(Option<&Charge>, &mut Exemplaire), String> {
        let m = self.modules.iter_mut().find(|m| m.nom == nom).ok_or(format!("module inconnu : {nom}"))?;
        let e = m.exemplaires.iter_mut().find(|e| e.numero == numero).ok_or(format!("{nom} n'a pas d'exemplaire {numero}"))?;
        Ok((m.charge.as_ref(), e))
    }

    /// La fenêtre de cet exemplaire a-t-elle encore lieu d'être ? Oui s'il attend son module ou
    /// s'il est en panne ; non s'il est fermé, ou en marche sans surface.
    pub fn garde(&self, c: &Cle) -> bool {
        self.modules.iter().find(|m| m.nom == c.0).and_then(|m| m.exemplaires.iter().find(|e| e.numero == c.1)).is_some_and(|e| e.vivant.is_none() || e.a_fenetre())
    }

    /// Cet exemplaire continue sans la fenêtre qu'on lui a fermée.
    pub fn sans_fenetre(&self, c: &Cle) -> bool {
        self.modules.iter().find(|m| m.nom == c.0).is_some_and(|m| m.exemplaires.iter().any(|e| e.numero == c.1 && e.sans))
    }

    /// La place qu'avait en Free flow la fenêtre qu'on lui a fermée.
    pub fn place(&self, c: &Cle) -> Option<Place> {
        self.modules.iter().find(|m| m.nom == c.0)?.exemplaires.iter().find(|e| e.numero == c.1)?.place
    }

    /// Lui rend sa fenêtre.
    pub fn rouvrir(&mut self, c: &Cle) {
        if let Ok((_, e)) = self.exemplaire(&c.0, c.1) {
            e.sans = false;
            crate::android::reveiller();
        }
    }

    /// Sa fenêtre se ferme : il s'arrête et son état est oublié, sauf s'il a dit continuer sans
    /// elle. `place` : celle qu'elle avait en Free flow, à retrouver.
    pub fn fermer_fenetre(&mut self, c: &Cle, place: Option<Place>) -> Result<(), String> {
        let (_, e) = self.exemplaire(&c.0, c.1)?;
        if e.vivant.is_some_and(|v| v.arriere() == CONTINUE) {
            (e.sans, e.souvenir, e.place) = (true, None, place.or(e.place));
            return Ok(());
        }
        self.fermer(&c.0, c.1)
    }

    /// Ferme ceux qui ont fini leur travail et n'ont pas de fenêtre.
    pub fn finir(&mut self) {
        let tous = self.modules.iter().flat_map(|m| m.exemplaires.iter().map(move |e| (m, e)));
        let finis: Vec<Cle> = tous.filter(|(_, e)| !e.a_fenetre() && e.vivant.is_some_and(|v| v.arriere() == FINI)).map(|(m, e)| (m.nom.clone(), e.numero)).collect();
        for c in finis {
            _ = self.fermer(&c.0, c.1);
        }
    }

    fn vivant(&self, c: &Cle) -> Option<Vivant> {
        self.modules.iter().find(|m| m.nom == c.0)?.exemplaires.iter().find(|e| e.numero == c.1)?.vivant
    }

    pub fn en_marche(&self, c: &Cle) -> bool {
        self.vivant(c).is_some()
    }

    /// La taille minimale que demande cet exemplaire, en dp ; zéro s'il n'en demande pas.
    pub fn minimum(&self, c: &Cle) -> (f32, f32) {
        self.vivant(c).map_or((0.0, 0.0), |v| *verrou(&v.service().minimum))
    }

    /// Fermer sa fenêtre perdrait un travail.
    pub fn non_enregistre(&self, c: &Cle) -> bool {
        self.vivant(c).is_some_and(|v| v.service().non_enregistre.load(Relaxed) && v.arriere() != CONTINUE)
    }

    /// Les exemplaires qui ont un travail en cours, avec ou sans fenêtre.
    pub fn travaux(&self) -> Vec<Travail> {
        let tous = self.modules.iter().flat_map(|m| m.exemplaires.iter().filter_map(move |e| Some((m, e.numero, e.vivant?))));
        tous.filter(|(_, _, v)| v.arriere() == CONTINUE && v.panne().is_none())
            .map(|(m, n, v)| Travail { qui: (m.nom.clone(), n), titre: self.titre(&(m.nom.clone(), n)).nom, mot: verrou(&v.service().applet).as_ref().map_or(String::new(), |a| a.1.clone()), ligne: v.ligne() })
            .collect()
    }

    /// Arrête le travail en cours de cet exemplaire : il s'en charge, et garde sa fenêtre ; s'il ne
    /// sait pas le faire, il est fermé.
    pub fn arreter(&mut self, nom: &str, numero: u32) -> Result<(), String> {
        let (_, e) = self.exemplaire(nom, numero)?;
        let v = e.vivant.filter(|v| v.arriere() == CONTINUE).ok_or(format!("{nom} {numero} n'a pas de travail en cours"))?;
        if !v.arreter() {
            self.fermer(nom, numero)?;
        }
        self.enregistrer();
        Ok(())
    }

    /// Les applets de la barre du bas, dans l'ordre des modules.
    pub fn applets(&self) -> Vec<Applet> {
        let tous = self.modules.iter().flat_map(|m| m.exemplaires.iter().filter_map(move |e| Some((m, e.numero, e.vivant?))));
        tous.filter_map(|(m, n, v)| {
            let (icone, mot) = verrou(&v.service().applet).clone()?;
            let icone = if icone.is_empty() { Icon::Module(id(&m.nom)) } else { Icon::demandee(&m.nom, &icone) };
            Some(Applet { qui: (m.nom.clone(), n), icone, mot })
        })
        .collect()
    }

    /// Remplit le volet d'un applet ; rend la hauteur de son contenu, s'il s'est dessiné.
    pub fn volet(&mut self, cx: &mut Cx, scrolls: &mut Scrolls, c: &Cle, r: Rect) -> Option<f32> {
        let (_, e) = self.exemplaire(&c.0, c.1).ok()?;
        cx.ui.module.clone_from(&c.0);
        // Ce qu'on fait dans le volet peut changer la fenêtre
        e.souvenir = None;
        let v = e.vivant?;
        let (f, base) = (v.table.dessiner?, zone_volet(c));
        let r = interface::dessiner(cx, scrolls, r, base, APPLET, |s: *const TableSurface| v.pendant("le dessin", APPLET, || f(v.corps, s)));
        let r = match r {
            Ok(x) => {
                self.elements.extend(x.into_iter().map(|x| (c.clone(), x)));
                scrolls.get(&base).map(|s| s.1)
            }
            Err(p) => {
                dire_panne(v.service as *const TableNoyau, Texte::de(&p));
                None
            }
        };
        if let Some(p) = v.panne() {
            self.exemplaire(&c.0, c.1).ok()?.1.abandonner(p);
            return None;
        }
        r
    }

    /// Les demandes de plein écran depuis la dernière image : vrai pour le prendre, faux pour le
    /// rendre.
    pub fn demandes_plein(&self) -> Vec<(Cle, bool)> {
        let tous = self.modules.iter().flat_map(|m| m.exemplaires.iter().filter_map(move |e| Some((m, e.numero, e.vivant?))));
        tous.filter_map(|(m, n, v)| match v.service().plein.swap(0, Relaxed) {
            0 => None,
            d => Some(((m.nom.clone(), n), d == 1)),
        })
        .collect()
    }

    /// Les fichiers à ouvrir demandés depuis la dernière image : par qui, le chemin et le module.
    pub fn demandes_ouvrir(&self) -> Vec<(Cle, String, String)> {
        let tous = self.modules.iter().flat_map(|m| m.exemplaires.iter().filter_map(move |e| Some((m, e.numero, e.vivant?))));
        tous.filter_map(|(m, n, v)| verrou(&v.service().ouvrir).take().map(|(chemin, module)| ((m.nom.clone(), n), chemin, module))).collect()
    }

    /// Les modules à compiler demandés depuis la dernière image, et par qui.
    pub fn demandes_compiler(&self) -> Vec<(Cle, String)> {
        let tous = self.modules.iter().flat_map(|m| m.exemplaires.iter().filter_map(move |e| Some((m, e.numero, e.vivant?))));
        tous.filter_map(|(m, n, v)| verrou(&v.service().compiler).take().map(|nom| ((m.nom.clone(), n), nom))).collect()
    }

    /// Dit à chaque exemplaire comment sa fenêtre se montre.
    pub fn dire_vues(&self, vue: impl Fn(&Cle) -> u32) {
        for m in &self.modules {
            for (n, v) in m.exemplaires.iter().filter_map(|e| Some((e.numero, e.vivant?))) {
                v.service().vue.store(vue(&(m.nom.clone(), n)), Relaxed);
            }
        }
    }

    /// Dit quelle fenêtre reçoit les manettes, et redessine celles pour qui cela change.
    pub fn dire_entrees(&self, active: Option<&Cle>) {
        let ecoute = |v: &Vivant| v.service().ecoute.load(Relaxed);
        let v = active.and_then(|c| self.vivant(c));
        let change = entrees::image(v.map_or(0, |v| v.service as usize), v.as_ref().is_some_and(ecoute));
        for v in self.modules.iter().flat_map(|m| &m.exemplaires).filter_map(|e| e.vivant) {
            if ecoute(&v) && change.concerne(v.service as usize) {
                reveils::marquer(v.service().carnet.place);
            }
        }
    }

    /// Les modules chargés, à ouvrir depuis l'Accueil ou le menu d'une fenêtre.
    pub fn modeles(&self) -> Vec<Modele> {
        let charges = self.modules.iter().filter_map(|m| Some((m, m.charge.as_ref()?)));
        let mut l: Vec<Modele> = charges
            .map(|(m, c)| {
                let n = m.exemplaires.iter().filter(|e| e.a_fenetre()).count();
                let ouvert = match n {
                    0 if m.exemplaires.iter().any(|e| e.vivant.is_some()) => "sans fenêtre".into(),
                    0 => String::new(),
                    1 => "1 fenêtre".into(),
                    n => format!("{n} fenêtres"),
                };
                let d = descriptif::de(&m.nom);
                let legende = match (d.description, m.version()) {
                    (d, v) if d.is_empty() && !v.is_empty() => format!("Version {v}"),
                    (d, _) => d,
                };
                Modele { nom: m.nom.clone(), titre: nommer(&m.nom, Some(c.table)), legende, categorie: d.categorie, ouvert }
            })
            .collect();
        l.sort_by_key(|m| plier(&m.titre));
        l
    }

    /// Les exemplaires qui demandent une fenêtre, par module.
    pub fn fenetres(&self) -> Vec<Cle> {
        self.modules.iter().flat_map(|m| m.exemplaires.iter().filter(|e| e.a_fenetre()).map(|e| (m.nom.clone(), e.numero))).collect()
    }

    /// Ce que montre la barre d'une fenêtre. Le numéro n'est dit que s'il distingue.
    pub fn titre(&self, c: &Cle) -> Titre {
        let m = self.modules.iter().find(|m| m.nom == c.0);
        let nom = nommer(&c.0, m.and_then(|m| m.charge.as_ref()).map(|h| h.table));
        let e = m.and_then(|m| m.exemplaires.iter().find(|e| e.numero == c.1));
        Titre {
            nom: if m.is_some_and(|m| m.exemplaires.len() > 1) { format!("{nom} {}", c.1) } else { nom },
            etat: e.map_or(String::new(), |e| e.vivant.map_or(if e.panne.is_some() { "en panne" } else { "en attente" }.into(), |v| v.ligne())),
        }
    }

    /// Oublie les éléments de l'image précédente ; à appeler avant les fenêtres.
    pub fn commencer_image(&mut self) {
        self.elements.clear();
        self.modules.iter_mut().flat_map(|m| &mut m.exemplaires).for_each(|e| e.montre = false);
    }

    /// Les éléments touchables de la dernière image, avec leur exemplaire.
    pub fn elements(&self) -> Vec<(Cle, Element)> {
        let tous = self.modules.iter().flat_map(|m| m.exemplaires.iter().filter(|e| e.montre).map(move |e| (m, e)));
        let fenetres = tous.flat_map(|(m, e)| e.elements.iter().map(move |x| ((m.nom.clone(), e.numero), x.clone())));
        fenetres.chain(self.elements.iter().cloned()).collect()
    }

    /// Remplit la fenêtre de l'exemplaire `c` : chaque surface à sa place, puis le module. Si
    /// rien ne lui demande de changer, son dernier dessin est reposé sans appeler le module.
    /// Vrai si l'on demande de compiler et charger les modules.
    pub fn dessiner(&mut self, cx: &mut Cx, scrolls: &mut Scrolls, c: &Cle, r: Rect, etape: Option<&str>) -> bool {
        let precedente = self.versions.a_precedente(&c.0);
        let erreur = self.modules.iter().find(|m| m.nom == c.0).and_then(|m| m.erreur.clone());
        self.repris = false;
        let Ok((_, e)) = self.exemplaire(&c.0, c.1) else { return false };
        e.fenetre = true;
        cx.ui.module.clone_from(&c.0);
        if let (Some(v), Some(arbre)) = (e.vivant, e.vivant.and_then(|v| v.arbre())) {
            e.montre = true;
            // Lu avant le dessin : un réveil demandé pendant vaut pour l'image suivante
            let cadre = Cadre { r, socle: cx.ui.socle, dp: cx.dp, theme: cx.theme, vue: v.service().vue.load(Relaxed), reveils: v.reveils(), lettres: cx.text.generation };
            let touchee = cx.ui.concerne(&e.touchables);
            let bon = e.souvenir.take().filter(|s| s.cadre == cadre && Arc::ptr_eq(&s.arbre, &arbre));
            if let Some(s) = bon.filter(|_| !touchee && e.dessine == v.corps && v.panne().is_none() && !mesure::tout()) {
                cx.dl.rejouer(&s.dessin);
                cx.ui.redeclarer(&e.touchables);
                cx.clip(None);
                e.souvenir = Some(s);
                self.repris = true;
                return false;
            }
            let (marque, rang) = (cx.dl.marquer(), cx.ui.rang());
            let (demandes, questions) = (reveils::total(), cx.ui.dessus.demandes());
            let mut anime = false;
            // Un exemplaire remplacé pendant un geste : le nouveau n'en a pas vu le début
            if e.dessine != v.corps {
                e.zones.iter().for_each(|z| cx.ui.annuler_gestes(*z));
                e.dessine = v.corps;
            }
            e.zones.clear();
            let (mut elements, col, fil) = (Vec::new(), cx.couleurs(), cx.dp.max(1.0));
            let (places, limites) = arbre.placer(r, cx.dp, &e.parts);
            for p in places {
                // La séparation avec les voisines de droite et du dessous
                let mut q = p.rect;
                if q.right() < r.right() - 0.5 {
                    cx.dl.rrect(Rect::new(q.right() - fil, q.y, fil, q.h), 0.0, col.ligne);
                    q.w -= fil;
                }
                if q.bottom() < r.bottom() - 0.5 {
                    cx.dl.rrect(Rect::new(q.x, q.bottom() - fil, q.w, fil), 0.0, col.ligne);
                    q.h -= fil;
                }
                // Trop petite pour y lire quoi que ce soit
                if q.w < 48.0 * cx.dp || q.h < 16.0 * cx.dp {
                    continue;
                }
                let base = sub_id(id_de(c), id(&p.nom) as usize);
                cx.ui.surfaces.insert(base, id_de(c));
                let r = match (p.nature, v.table.dessiner) {
                    (Nature::Interface, Some(f)) => interface::dessiner(cx, scrolls, q, base, &p.nom, |s: *const TableSurface| v.pendant("le dessin", &p.nom, || f(v.corps, s))),
                    (Nature::Graphique, Some(f)) => {
                        let (s, dp, ui) = (TableSurface::de(&p.nom, q.w / cx.dp, q.h / cx.dp), cx.dp, &raw mut *cx.ui);
                        // L'image se calcule avant l'interface : sa place, sous le calque
                        cx.clip(Some(q));
                        cx.dl.image(q, base);
                        let (mut zones, mut toile) = (Ok(Vec::new()), None);
                        let r = interface::calque(cx, q, base, &s, || {
                            zones = tnt::dessiner(ui, dp, q, base, &s, || {
                                toile = Some(graphique::dessiner(&v.service().carnet, base, (q.w, q.h), &s, || v.pendant("le dessin", &p.nom, || f(v.corps, &s))));
                            });
                        });
                        zones.and_then(|z| {
                            e.zones.extend(z);
                            let toile = toile.transpose()?;
                            anime |= toile.as_ref().is_some_and(|t| t.anime);
                            cx.dl.toiles.extend(toile);
                            r
                        })
                    }
                    (_, None) => Ok(Vec::new()),
                };
                match r {
                    Ok(x) => elements.extend(x),
                    Err(p) => dire_panne(v.service as *const TableNoyau, Texte::de(&p)),
                }
                // Une panne : ne plus rien demander à cet exemplaire
                if let Some(p) = v.panne() {
                    e.abandonner(p);
                    break;
                }
            }
            // Ce que le processeur graphique ou le mixeur a refusé, en bas de la fenêtre
            if let Some(x) = e.vivant.and_then(|v| v.service().refuses().into_iter().next()) {
                let (dp, px) = (cx.dp, cx.px(13.0));
                let lignes: Vec<String> = x.lines().flat_map(|l| cx.text.wrap(l, px, r.w - 24.0 * dp)).take(6).collect();
                let (pas, bas) = (20.0 * dp, r.bottom() - 8.0 * dp);
                let h = lignes.len() as f32 * pas;
                cx.clip(Some(r));
                cx.dl.rrect(Rect::new(r.x, bas - h - 8.0 * dp, r.w, r.bottom() - bas + h + 8.0 * dp), 0.0, [0x5A, 0x1E, 0x24, 235]);
                for (i, l) in lignes.iter().enumerate() {
                    cx.text_at(r.x + 12.0 * dp, bas - h + (i as f32 + 0.5) * pas, l, 13.0, [0xFF, 0xEC, 0xEC, 255]);
                }
                cx.clip(None);
            }
            // Les limites, par-dessus les surfaces
            let (demi, mini) = (LIMITE / 2.0 * cx.dp, MINI * cx.dp);
            let tenue = e.tirage.take();
            for (i, l) in limites.iter().enumerate().filter(|_| e.vivant.is_some()) {
                let (t, k) = (l.ligne, sub_id(sub_id(id_de(c), id("limite") as usize), i));
                let bande = if l.colonnes { Rect::new(t.x - demi, t.y, 2.0 * demi, t.h) } else { Rect::new(t.x, t.y - demi, t.w, 2.0 * demi) };
                let ici = if l.colonnes { t.x } else { t.y };
                let mut changer = |parts: Option<[f32; 2]>| {
                    e.parts.retain(|(c, _)| !l.cles.contains(c));
                    e.parts.extend(parts.into_iter().flat_map(|p| l.cles.iter().cloned().zip(p)));
                };
                if let Some(g) = cx.ui.drag(k, bande) {
                    let doigt = if l.colonnes { g.x } else { g.y };
                    let ecart = tenue.filter(|t| t.0 == i).map_or(ici - doigt, |t| t.1);
                    e.tirage = Some((i, ecart));
                    if g.moved {
                        changer(Some(l.tirer(doigt + ecart, mini)));
                    }
                } else if cx.ui.double_tapped(k) {
                    // Deux touches rapides : les parts du module
                    changer(None);
                }
                let (long, large) = (28.0 * cx.dp, 4.0 * cx.dp);
                let (w, h) = if l.colonnes { (large, long) } else { (long, large) };
                let teinte = if cx.ui.pressed(k) { col.accent } else { [0x6C, 0x6C, 0x80, 140] };
                cx.dl.rrect(Rect::new(bande.cx() - w / 2.0, bande.cy() - h / 2.0, w, h), large / 2.0, teinte);
                elements.push(Element { surface: String::new(), sorte: "limite", libelle: l.cles.join(" | "), rect: bande });
            }
            e.elements = elements;
            e.touchables = cx.ui.depuis(rang);
            cx.clip(None);
            // Un doigt change l'état après le dessin de ce qu'il touche : cette image est déjà en
            // retard, et la suivante doit être redessinée. De même tant que le module s'anime,
            // tient une question ouverte, ou vient de demander quelque chose
            let suite = touchee || anime || cx.ui.concerne(&e.touchables) || demandes != reveils::total() || questions != cx.ui.dessus.demandes();
            if e.vivant.is_some() && !suite {
                e.souvenir = Some(Souvenir { cadre, arbre, dessin: cx.dl.relever(marque) });
            }
        } else if let Some(p) = e.panne.clone() {
            let choix = montrer_panne(cx, scrolls, c, r, &p, precedente);
            let compiler = matches!(choix, Some(Remede::Revenir));
            let fait = match choix {
                Some(Remede::Relancer { avec_etat }) => self.relancer(&c.0, c.1, avec_etat),
                Some(Remede::Revenir) => self.revenir(&c.0),
                Some(Remede::Fermer) => self.fermer(&c.0, c.1),
                None => Ok(()),
            };
            if let Err(e) = fait {
                crate::android::log(&format!("{} : {e}", c.0));
            }
            return compiler;
        } else if e.vivant.is_none() {
            let base = sub_id(id_de(c), id("attente") as usize);
            let mut b = cx.body(base, r, scrolls);
            cx.section(&mut b, "EN ATTENTE");
            cx.paragraph(&mut b, "Ce module n'est pas chargé. Son état est gardé.");
            erreur.iter().flat_map(|e| e.lines()).for_each(|l| cx.paragraph(&mut b, l));
            let compiler = bouton_atelier(cx, &mut b, sub_id(base, 0), etape);
            cx.body_end(b, scrolls);
            return compiler;
        }
        false
    }

    /// Relance un exemplaire en panne, avec son dernier état ou un état vide.
    pub fn relancer(&mut self, nom: &str, numero: u32, avec_etat: bool) -> Result<(), String> {
        let (c, e) = self.exemplaire(nom, numero)?;
        if e.vivant.is_some() {
            return Err("cet exemplaire est en marche".into());
        }
        if !avec_etat {
            e.etat.clear();
        }
        match c {
            Some(c) => e.lancer(c),
            // Plus rien ne le retient : il partira avec son module
            None if e.retenu.is_some() => (e.panne, e.retenu) = (None, None),
            None => return Err("ce module n'est pas chargé".into()),
        }
        crate::android::reveiller();
        Ok(())
    }

    /// Ferme un exemplaire et oublie son état.
    pub fn fermer(&mut self, nom: &str, numero: u32) -> Result<(), String> {
        let (_, e) = self.exemplaire(nom, numero)?;
        if let Some(v) = e.vivant.take() {
            v.detruire();
        }
        self.module(nom).exemplaires.retain(|e| e.numero != numero);
        self.fermees.push(id_de(&(nom.to_string(), numero)));
        Ok(())
    }

    /// Arrête tout et oublie les modules chargés, en gardant les états ; rend le nombre de
    /// modules déchargés.
    pub fn decharger(&mut self) -> usize {
        self.enregistrer();
        let mut n = 0;
        for m in &mut self.modules {
            for e in &mut m.exemplaires {
                if let Some(v) = e.vivant.take() {
                    v.detruire();
                }
                // Celui dont la panne a arrêté Reflow la garde
                if e.retenu.is_none() {
                    (e.panne, e.fenetre) = (None, false);
                }
            }
            n += m.charge.take().is_some() as usize;
            m.dit.clear();
        }
        self.publier();
        n
    }

    pub fn vues(&self) -> Vec<VueModule> {
        self.modules
            .iter()
            .map(|m| VueModule {
                nom: m.nom.clone(),
                titre: nommer(&m.nom, m.charge.as_ref().map(|c| c.table)),
                version: m.version(),
                descriptif: descriptif::de(&m.nom),
                faute: descriptif::faute(&m.nom),
                charge: m.charge.is_some(),
                pieces: m.charge.as_ref().map_or(Vec::new(), |c| c.pieces.read().unwrap_or_else(|p| p.into_inner()).iter().map(|p| p.nom.clone()).collect()),
                dit: m.dit.clone(),
                erreur: m.erreur.clone(),
                precedente: self.versions.a_precedente(&m.nom),
                exemplaires: m.exemplaires.iter().map(|e| VueExemplaire { numero: e.numero, en_marche: e.vivant.is_some(), fenetre: e.vivant.map_or(e.fenetre, |_| e.a_fenetre()), sans: e.sans, ligne: e.vivant.map(|v| v.ligne()).unwrap_or_default(), panne: e.panne.clone(), refus: e.vivant.and_then(|v| verrou(&v.service().refus).clone()), refuses: e.vivant.map(|v| v.service().refuses()).unwrap_or_default() }).collect(),
            })
            .collect()
    }

    /// En texte : pour le pilote, et pour le fichier `atelier.txt`.
    pub fn texte(&self) -> String {
        let mut r = self.arret.as_ref().map_or(String::new(), |a| format!("dernier arrêt : {}\n", a.replace('\n', "\n  ")));
        for m in self.vues() {
            r += &format!("module {} ", m.nom);
            r += &if m.charge { format!("chargé ({}, version {})", m.titre, if m.version.is_empty() { "?" } else { &m.version }) } else { format!("déchargé ({})", m.titre) };
            if !m.pieces.is_empty() {
                r += &format!(", pièces : {}", m.pieces.join(", "));
            }
            r.push('\n');
            if !m.dit.is_empty() {
                r += &format!("  {}\n", m.dit);
            }
            if m.precedente {
                r += "  version précédente gardée\n";
            }
            if let Some(e) = &m.erreur {
                r += &format!("  erreur : {}\n", e.replace('\n', "\n    "));
            }
            if let Some(f) = &m.faute {
                r += &format!("  descriptif : {f}\n");
            }
            for e in &m.exemplaires {
                r += &match &e.panne {
                    Some(p) => format!("  exemplaire {} en panne : {}\n", e.numero, p.replace('\n', "\n    ")),
                    None if e.en_marche => format!("  exemplaire {} : {}{}\n", e.numero, e.ligne, if e.sans { " (sans fenêtre)" } else { "" }),
                    None => format!("  exemplaire {} en attente\n", e.numero),
                };
                if let Some(x) = &e.refus {
                    r += &format!("    découpage refusé : {x}\n");
                }
                for x in &e.refuses {
                    r += &format!("    refusé : {}\n", x.replace('\n', "\n      "));
                }
            }
        }
        r
    }
}

/// La fenêtre d'un exemplaire en panne : ce qui s'est passé, et que faire.
fn montrer_panne(cx: &mut Cx, scrolls: &mut Scrolls, c: &Cle, r: Rect, panne: &str, precedente: bool) -> Option<Remede> {
    let base = sub_id(id_de(c), id("panne") as usize);
    let mut b = cx.body(base, r, scrolls);
    let mut choix = None;
    cx.section(&mut b, "EN PANNE");
    panne.lines().for_each(|l| cx.paragraph(&mut b, l));
    if cx.button(&mut b, sub_id(base, 0), "Relancer") {
        choix = Some(Remede::Relancer { avec_etat: true });
    }
    if cx.button(&mut b, sub_id(base, 1), "Relancer sans son état") {
        choix = Some(Remede::Relancer { avec_etat: false });
    }
    if precedente && cx.button(&mut b, sub_id(base, 3), "Version précédente") {
        choix = Some(Remede::Revenir);
    }
    if cx.button(&mut b, sub_id(base, 2), "Fermer") {
        choix = Some(Remede::Fermer);
    }
    cx.body_end(b, scrolls);
    choix
}

/// Les parts changées du doigt, telles qu'`espace.txt` les retient : « monde 2.5, (vie 1 ».
fn lire_parts(t: &str) -> Parts {
    let part = |p: &str| p.trim().rsplit_once(' ').and_then(|(c, v)| Some((c.to_string(), v.parse::<f32>().ok().filter(|v| v.is_finite() && *v > 0.0)?)));
    t.split(',').filter_map(part).collect()
}

/// Une panne retenue, sur une ligne d'`espace.txt` : l'empreinte du code en cause, puis le texte.
fn ecrire_panne(empreinte: u64, texte: &str) -> String {
    format!("{empreinte:x} {}", texte.replace('\\', "\\\\").replace('\n', "\\n"))
}

fn lire_panne(t: &str) -> Option<(u64, String)> {
    let (empreinte, reste) = t.split_once(' ')?;
    let (mut texte, mut suite) = (String::new(), reste.chars());
    while let Some(c) = suite.next() {
        texte.extend(if c != '\\' { Some(c) } else { suite.next().map(|c| if c == 'n' { '\n' } else { c }) });
    }
    Some((u64::from_str_radix(empreinte, 16).ok()?, texte))
}

/// Les sections `[module numéro]` et l'état écrit sous chacune.
/// Dans `lire_espace`, à la place d'un numéro : les réglages de départ, `[module depart]`.
const DEPART: u32 = 0;

fn lire_espace(t: &str) -> Vec<(String, u32, String)> {
    let mut r: Vec<(String, u32, String)> = Vec::new();
    let mut garde = false;
    for l in t.lines().map(|l| l.trim_end()) {
        if let Some(titre) = l.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            let s = titre.rsplit_once(' ').and_then(|(m, n)| Some((m.trim().to_string(), if n == "depart" { DEPART } else { n.parse().ok()? }, String::new())));
            garde = s.is_some();
            r.extend(s);
        } else if let Some((_, _, etat)) = r.last_mut().filter(|_| garde && !l.is_empty()) {
            *etat += l.strip_prefix('\\').unwrap_or(l);
            etat.push('\n');
        }
    }
    r
}

/// Le titre d'un module : celui de son descriptif, sinon celui de son code, sinon son nom.
fn nommer(nom: &str, table: Option<&TableModule>) -> String {
    let code = || table.map(|t| unsafe { t.titre.lire() }).filter(|t| !t.is_empty());
    descriptif::titre(nom).or_else(code).unwrap_or_else(|| nom.into())
}

fn verifier(contrat: u32, taille: usize, attendue: usize, dit: Texte, nom: &str) -> Result<(), String> {
    if contrat != CONTRAT {
        return Err(format!("contrat {contrat} ; cette version de Reflow attend le {CONTRAT}"));
    }
    if taille < attendue {
        return Err(format!("table de {taille} octets au lieu de {attendue}"));
    }
    let dit = unsafe { dit.lire() };
    if !dit.is_empty() && dit != nom {
        return Err(format!("il se nomme « {dit} » dans son code, mais « {nom} » sur le disque"));
    }
    Ok(())
}

fn erreur_dl() -> String {
    unsafe {
        let e = dlerror();
        if e.is_null() {
            "?".into()
        } else {
            CStr::from_ptr(e).to_string_lossy().into_owned()
        }
    }
}

/// Ouvre une bibliothèque et rend la table que donne sa fonction `symbole`.
fn table_de(u: &Unite, module: &str, outils: &Path, symbole: &CStr) -> Result<*const u32, String> {
    let chemin = |p: &Path| CString::new(p.to_string_lossy().as_bytes()).map_err(|e| e.to_string());
    unsafe {
        if u.cpp {
            // Ouverte d'abord par son chemin : le système la retrouve ensuite par son nom
            static CPP: Mutex<bool> = Mutex::new(false);
            let mut faite = verrou(&CPP);
            if !*faite && dlopen(chemin(&outils.join("lib/libc++_shared.so"))?.as_ptr(), RTLD_NOW | RTLD_GLOBAL).is_null() {
                return Err(format!("bibliothèque du C++ : {}", erreur_dl()));
            }
            *faite = true;
        }
        // Dès l'ouverture, du code du module peut tourner : c'est lui qui en répond
        let so = chemin(&u.so)?;
        let h = pendant((module, 0), pannes::OUVERTURE, "", u.empreinte, || dlopen(so.as_ptr(), RTLD_NOW));
        if h.is_null() {
            return Err(format!("chargement refusé : {}", erreur_dl()));
        }
        let f = dlsym(h, symbole.as_ptr());
        if f.is_null() {
            return Err(format!("il n'a pas de fonction {}", symbole.to_string_lossy()));
        }
        pannes::retenir(&u.so, f);
        let f: extern "C" fn() -> *const u32 = std::mem::transmute(f);
        let t = pendant((module, 0), pannes::OUVERTURE, "", u.empreinte, || f());
        if t.is_null() {
            return Err(format!("{} n'a rien rendu", symbole.to_string_lossy()));
        }
        // Le numéro d'abord, seul : un autre contrat peut avoir une autre forme
        if *t != CONTRAT {
            return Err(format!("contrat {} ; cette version de Reflow attend le {CONTRAT}", *t));
        }
        Ok(t)
    }
}

fn ouvrir_module(u: &Unite, module: &str, outils: &Path) -> Result<&'static TableModule, String> {
    table_de(u, module, outils, c"reflow_module").map(|t| unsafe { &*(t as *const TableModule) })
}

fn ouvrir_piece(u: &Unite, module: &str, outils: &Path) -> Result<&'static TablePiece, String> {
    table_de(u, module, outils, c"reflow_piece").map(|t| unsafe { &*(t as *const TablePiece) }).map_err(|e| format!("pièce {} : {e}", u.nom))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::banc::Banc;
    use crate::contrat::{garder, table, Etat, Module as Contrat, Noyau as Vu, Piece, Surface};

    #[repr(C)]
    struct Pas {
        avancer: extern "C" fn(Vu, &mut i64),
    }
    impl Piece for Pas {
        const NOM: &'static str = "pas";
    }
    extern "C" fn un(_: Vu, v: &mut i64) {
        *v += 1;
    }
    extern "C" fn dix(_: Vu, v: &mut i64) {
        *v += 10;
    }
    extern "C" fn casse(n: Vu, v: &mut i64) {
        garder(n, || (), || panic!("cassé à {v}"))
    }
    const fn piece(p: &'static Pas) -> TablePiece {
        TablePiece { contrat: CONTRAT, taille: std::mem::size_of::<TablePiece>() as u32, nom: Texte::de("pas"), fonctions: p as *const Pas as *const c_void }
    }
    static UN: TablePiece = piece(&Pas { avancer: un });
    static DIX: TablePiece = piece(&Pas { avancer: dix });
    static CASSE: TablePiece = piece(&Pas { avancer: casse });

    /// Le même compteur en plusieurs versions ; il refuse un état supérieur à MAX.
    struct Compteur<const VERSION: u32, const MAX: i64>(Vu, i64);
    impl<const V: u32, const MAX: i64> Contrat for Compteur<V, MAX> {
        const NOM: &'static str = "compteur";
        const TITRE: &'static str = "Compteur";
        const VERSION: &'static str = "1";
        fn creer(n: Vu, etat: &Etat) -> Option<Self> {
            let v = etat.lire("valeur", 0);
            n.ligne(&format!("v{V} : {v}"));
            assert!(n.decouper("colonnes(page interface 2, monde graphique 1)"));
            (v <= MAX).then_some(Compteur(n, v))
        }
        fn sauver(&self, etat: &mut Etat) {
            etat.ecrire("valeur", self.1);
        }
        fn dessiner(&mut self, s: &Surface) {
            assert_eq!(s.nom(), "page");
            let ui = s.interface();
            ui.section("Valeur");
            ui.paragraphe(&format!("{}", self.1));
            if ui.bouton("Avancer") {
                let p = self.0.piece::<Pas>().unwrap();
                (p.avancer)(self.0, &mut self.1);
                self.0.ligne(&format!("v{V} : {}", self.1));
            }
            if ui.bouton("Mal découper") {
                assert!(!self.0.decouper("colonnes(page"));
            }
        }
    }
    static V1: TableModule = table::<Compteur<1, 1000>>();
    static V2: TableModule = table::<Compteur<2, 1000>>();
    static V3: TableModule = table::<Compteur<3, 20>>();

    fn o(empreinte: u64, table: &'static TableModule, e: u64, p: &'static TablePiece) -> Ouvert {
        Ouvert { empreinte, table, pieces: vec![("pas".into(), e, p)] }
    }
    fn ligne(n: &Noyau, i: usize) -> String {
        n.vues()[0].exemplaires[i].ligne.clone()
    }

    #[test]
    fn une_piece_echangee_garde_les_donnees() {
        let mut b = Banc::new();
        let mut n = Noyau::default();
        n.installer("compteur", o(1, &V1, 1, &UN)).unwrap();
        b.toucher(&mut n, "compteur", 1, "Avancer");
        // Une donnée absente de l'état survit aussi : l'exemplaire est le même
        let avant = n.modules[0].exemplaires[0].vivant.unwrap().corps;
        assert!(n.installer("compteur", o(1, &V1, 2, &DIX)).unwrap().contains("Pièce « pas » échangée"));
        assert_eq!(n.modules[0].exemplaires[0].vivant.unwrap().corps, avant);
        b.toucher(&mut n, "compteur", 1, "Avancer");
        assert_eq!(ligne(&n, 0), "v1 : 11");
        assert_eq!(n.installer("compteur", o(1, &V1, 2, &DIX)).unwrap(), "Rien n'a changé.");
    }

    #[test]
    fn un_module_remplace_reprend_l_etat_de_chaque_exemplaire() {
        let mut b = Banc::new();
        let mut n = Noyau::default();
        n.installer("compteur", o(1, &V1, 2, &DIX)).unwrap();
        assert_eq!(n.ouvrir("compteur"), Ok(2));
        b.toucher(&mut n, "compteur", 1, "Avancer");
        b.toucher(&mut n, "compteur", 2, "Avancer");
        b.toucher(&mut n, "compteur", 2, "Avancer");
        n.installer("compteur", o(2, &V2, 2, &DIX)).unwrap();
        assert_eq!((ligne(&n, 0), ligne(&n, 1)), ("v2 : 10".into(), "v2 : 20".into()));
        // Un seul refuse (30 > 20) : aucun n'est remplacé
        b.toucher(&mut n, "compteur", 2, "Avancer");
        assert!(n.installer("compteur", o(3, &V3, 2, &DIX)).unwrap_err().contains("l'ancienne version reste"));
        b.toucher(&mut n, "compteur", 1, "Avancer");
        assert_eq!((ligne(&n, 0), ligne(&n, 1)), ("v2 : 20".into(), "v2 : 30".into()));
        // Le second fermé, le remplacement passe
        n.fermer("compteur", 2).unwrap();
        n.installer("compteur", o(3, &V3, 2, &DIX)).unwrap();
        assert_eq!(ligne(&n, 0), "v3 : 20");
    }

    #[test]
    fn une_panne_n_abat_que_son_exemplaire() {
        let mut b = Banc::new();
        let mut n = Noyau::default();
        n.installer("compteur", o(1, &V1, 1, &UN)).unwrap();
        n.ouvrir("compteur").unwrap();
        b.toucher(&mut n, "compteur", 1, "Avancer");
        n.installer("compteur", o(1, &V1, 3, &CASSE)).unwrap();
        b.toucher(&mut n, "compteur", 1, "Avancer");
        let v = n.vues();
        assert!(v[0].exemplaires[0].panne.as_ref().unwrap().contains("cassé à 1") && v[0].exemplaires[1].en_marche);
        // La pièce corrigée relance l'exemplaire, avec l'état d'avant la panne
        n.installer("compteur", o(1, &V1, 1, &UN)).unwrap();
        b.toucher(&mut n, "compteur", 1, "Avancer");
        assert_eq!(ligne(&n, 0), "v1 : 2");
    }

    #[test]
    fn les_etats_se_retrouvent_apres_un_arret() {
        let mut b = Banc::new();
        let f = std::env::temp_dir().join(format!("reflow-espace-{}.txt", std::process::id()));
        let _ = std::fs::remove_file(&f);
        let mut n = Noyau::default();
        n.retrouver(&f);
        n.installer("compteur", o(1, &V1, 2, &DIX)).unwrap();
        b.toucher(&mut n, "compteur", 1, "Avancer");
        n.enregistrer();
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "[compteur 1]\nvaleur = 10\n\n");
        assert_eq!(n.decharger(), 1);
        assert!(!n.vues()[0].exemplaires[0].en_marche);
        // Un autre lancement ; un module absent garde sa place dans le fichier
        std::fs::write(&f, "[absent 4]\n\\[clé] = 1\n\n[compteur 3]\nvaleur = 40\n").unwrap();
        let mut n = Noyau::default();
        n.retrouver(&f);
        n.installer("compteur", o(1, &V1, 2, &DIX)).unwrap();
        b.toucher(&mut n, "compteur", 3, "Avancer");
        n.enregistrer();
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "[absent 4]\n\\[clé] = 1\n\n[compteur 3]\nvaleur = 50\n\n");
        std::fs::remove_file(f).unwrap();
    }

    static FOIS: AtomicU32 = AtomicU32::new(0);
    /// Compte ses dessins.
    struct Temoin(Vu);
    impl Contrat for Temoin {
        const NOM: &'static str = "temoin";
        const TITRE: &'static str = "Témoin";
        const VERSION: &'static str = "1";
        fn creer(n: Vu, _: &Etat) -> Option<Self> {
            n.decouper("page interface");
            Some(Temoin(n))
        }
        fn sauver(&self, _: &mut Etat) {}
        fn dessiner(&mut self, s: &Surface) {
            FOIS.fetch_add(1, Relaxed);
            if s.interface().bouton("Réveiller") {
                self.0.reveiller();
            }
        }
    }
    static TEMOIN: TableModule = table::<Temoin>();

    #[test]
    fn une_fenetre_ne_se_redessine_que_si_elle_le_demande() {
        let mut b = Banc::new();
        let mut n = Noyau::default();
        n.installer("temoin", Ouvert { empreinte: 1, table: &TEMOIN, pieces: Vec::new() }).unwrap();
        n.installer("compteur", o(1, &V1, 1, &UN)).unwrap();
        // Les autres tests demandent aussi des images : attendre une image calme
        let calme = |b: &mut Banc, n: &mut Noyau| {
            (0..1000).any(|_| {
                let avant = FOIS.load(Relaxed);
                b.image(n);
                FOIS.load(Relaxed) == avant
            })
        };
        assert!(calme(&mut b, &mut n));
        // Reposée, elle garde ses éléments, et ses touches répondent
        assert!(n.elements().iter().any(|(c, e)| c.0 == "temoin" && e.libelle == "Réveiller"));
        let avant = FOIS.load(Relaxed);
        b.toucher(&mut n, "temoin", 1, "Réveiller");
        b.image(&mut n);
        assert!(FOIS.load(Relaxed) >= avant + 2);
        assert!(calme(&mut b, &mut n));
        // Le réveil d'un autre fil n'en redessine qu'une
        let avant = FOIS.load(Relaxed);
        let autre = n.vivant(&("compteur".into(), 1)).unwrap();
        (autre.service().table.reveiller)();
        b.image(&mut n);
        assert_eq!(FOIS.load(Relaxed), avant);
        let elle = n.vivant(&("temoin".into(), 1)).unwrap();
        (elle.service().table.reveiller)();
        b.image(&mut n);
        assert_eq!(FOIS.load(Relaxed), avant + 1);
    }

    #[test]
    fn celui_qui_a_arrete_reflow_attend_une_correction() {
        let mut b = Banc::new();
        let f = std::env::temp_dir().join(format!("reflow-retenu-{}.txt", std::process::id()));
        std::fs::write(&f, "[compteur 1]\nvaleur = 5\n\n[compteur 2]\nvaleur = 7\n").unwrap();
        let mut n = Noyau::default();
        n.retrouver(&f);
        n.constater(Constat { module: Some("compteur".into()), numero: 2, empreinte: 3, ouverture: false, tot: false, texte: "Faute.\nDans C:\\pas".into() });
        n.enregistrer();
        // Retenu d'un lancement à l'autre ; l'autre exemplaire repart
        let mut n = Noyau::default();
        n.retrouver(&f);
        assert_eq!(n.fenetres(), [("compteur".to_string(), 2)]);
        n.installer("compteur", o(1, &V1, 3, &DIX)).unwrap();
        let v = n.vues();
        assert!(v[0].exemplaires[0].en_marche && !v[0].exemplaires[1].en_marche);
        assert_eq!(v[0].exemplaires[1].panne.as_deref(), Some("Faute.\nDans C:\\pas"));
        // Un autre morceau change : il attend toujours. Le sien change : il repart
        n.installer("compteur", o(2, &V2, 3, &DIX)).unwrap();
        assert!(!n.vues()[0].exemplaires[1].en_marche);
        n.installer("compteur", o(2, &V2, 4, &UN)).unwrap();
        b.toucher(&mut n, "compteur", 2, "Avancer");
        assert_eq!(ligne(&n, 1), "v2 : 8");
        std::fs::remove_file(f).unwrap();
    }

    #[test]
    fn un_module_connu_ne_rouvre_pas_sa_fenetre() {
        let mut n = Noyau::default();
        n.versions.installer("compteur", Vec::new());
        n.installer("compteur", o(1, &V1, 1, &UN)).unwrap();
        assert!(n.vues()[0].charge && n.fenetres().is_empty());
        assert_eq!(n.ouvrir("compteur"), Ok(1));
        assert_eq!(n.fenetres().len(), 1);
    }

    #[test]
    fn des_modules_neufs_arrives_ensemble_restent_fermes() {
        let noms = |v: &[&str]| v.iter().map(|n| n.to_string()).collect::<Vec<_>>();
        let mut n = Noyau::default();
        n.attendre(&noms(&["autre", "compteur"]));
        n.installer("compteur", o(1, &V1, 1, &UN)).unwrap();
        assert!(n.vues()[0].charge && n.fenetres().is_empty());
        // Un seul que Reflow ne connaît pas : il s'ouvre
        let mut n = Noyau::default();
        n.versions.installer("autre", Vec::new());
        n.attendre(&noms(&["autre", "compteur"]));
        n.installer("compteur", o(1, &V1, 1, &UN)).unwrap();
        assert_eq!(n.fenetres().len(), 1);
    }

    #[test]
    fn la_fenetre_suit_l_exemplaire() {
        let mut b = Banc::new();
        let mut n = Noyau::default();
        assert!(n.fenetres().is_empty());
        n.installer("compteur", o(1, &V1, 3, &CASSE)).unwrap();
        n.ouvrir("compteur").unwrap();
        assert_eq!(n.fenetres(), [("compteur".to_string(), 1), ("compteur".to_string(), 2)]);
        assert_eq!(n.titre(&("compteur".into(), 2)).nom, "Compteur 2");
        // Un arbre refusé laisse le découpage en place, et se dit
        b.toucher(&mut n, "compteur", 2, "Mal découper");
        assert!(n.texte().contains("découpage refusé : surface page : il manque sa nature") && n.fenetres().len() == 2);
        // En panne, la fenêtre reste ; déchargée, elle se ferme
        b.toucher(&mut n, "compteur", 1, "Avancer");
        assert_eq!((n.fenetres().len(), n.titre(&("compteur".into(), 1)).etat), (2, "en panne".into()));
        b.image(&mut n);
        assert!(n.elements().iter().all(|(c, _)| c.1 == 2));
        n.relancer("compteur", 1, true).unwrap();
        b.image(&mut n);
        assert!(n.elements().iter().any(|(c, _)| c.1 == 1));
        n.fermer("compteur", 1).unwrap();
        assert_eq!((n.fenetres().len(), n.titre(&("compteur".into(), 2)).nom), (1, "Compteur".into()));
        n.decharger();
        assert!(n.fenetres().is_empty());
    }

    #[test]
    fn un_mauvais_nom_ou_contrat_est_refuse() {
        let mut n = Noyau::default();
        assert!(n.installer("copie", o(1, &V1, 1, &UN)).unwrap_err().contains("se nomme « compteur »"));
        static VIEUX: TableModule = TableModule { contrat: 1, ..table::<Compteur<1, 1>>() };
        assert!(n.installer("compteur", o(1, &VIEUX, 1, &UN)).unwrap_err().contains("contrat 1"));
    }
}
