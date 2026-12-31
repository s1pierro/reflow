//! La pièce du système `reflow.graphique` : ce qu'un module confie au processeur graphique, et
//! les images qu'il lui fait calculer (docs/contrat.md, point 4).
//!
//! Rien n'appelle OpenGL ici. Les maillages, les images et les nuanceurs deviennent des
//! `Demande`, que le rendu (`toiles`) prend à l'image suivante ; ce qu'un module dessine dans
//! une surface devient une `Toile`, une liste de passes que le rendu compare à la précédente :
//! pareille, elle n'est pas recalculée.
//!
//! Chaque exemplaire a son `Carnet` : les numéros qui lui appartiennent, rendus d'un coup
//! quand il s'arrête.

use crate::contrat::{Point, TableGraphique, TableNoyau, TableSurface, Texte, CONTRAT, NUANCEUR_TEXTURE, NUANCEUR_UNI};
use crate::reveils;
use crate::ui::Id;
use std::cell::Cell;
use std::collections::{BTreeMap, HashMap};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, RwLock};
use std::time::Instant;

/// Le plus grand côté d'une image, et le plus de points d'un maillage.
const COTE: u32 = 8192;
const POINTS: usize = 16 << 20;
/// Au-delà, une passe refuse les dessins, et une surface les passes.
const DESSINS: usize = 65536;
const PASSES: usize = 64;

pub type Matrice = [f32; 16];

/// Ce que le rendu a à préparer ou à rendre.
pub enum Demande {
    /// Les indices vont par trois, et désignent tous un point.
    Maillage { numero: u32, points: Vec<Point>, indices: Vec<u32> },
    /// Sans pixels, une image à calculer.
    Image { numero: u32, largeur: u32, hauteur: u32, pixels: Option<Vec<u8>>, options: u32 },
    Nuanceur { numero: u32, texte: String },
    Liberer(Vec<u32>),
}

static DEMANDES: Mutex<Vec<Demande>> = Mutex::new(Vec::new());
/// Les premiers numéros sont ceux des nuanceurs tout prêts.
static NUMERO: AtomicU32 = AtomicU32::new(16);

fn verrou<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// Les demandes depuis la dernière fois, dans l'ordre.
pub fn prendre() -> Vec<Demande> {
    std::mem::take(&mut *verrou(&DEMANDES))
}

fn demander(d: Demande) {
    verrou(&DEMANDES).push(d);
    crate::android::reveiller();
}

/// Un maillage à dessiner, avec son nuanceur et ce qu'il lui donne.
#[derive(Clone, PartialEq, Debug)]
pub struct Dessin {
    pub maillage: u32,
    pub nuanceur: u32,
    /// 0 : aucune.
    pub image: u32,
    pub place: Matrice,
    pub couleur: [f32; 4],
    pub nombres: [f32; 4],
}

/// Une image calculée : la surface elle-même, ou une image de l'exemplaire.
#[derive(Clone, PartialEq, Debug)]
pub struct Passe {
    pub cible: Option<u32>,
    pub camera: Matrice,
    /// Le fond ; sans lui, par-dessus ce que la passe précédente a dessiné.
    pub ciel: Option<[f32; 4]>,
    pub dessins: Vec<Dessin>,
}

/// Ce qu'une surface graphique montre à cette image.
#[derive(Clone, PartialEq, Debug)]
pub struct Toile {
    pub cle: Id,
    /// En pixels ; plus petite que la surface si le module l'a demandé.
    pub largeur: u32,
    pub hauteur: u32,
    pub passes: Vec<Passe>,
    /// Le module veut l'image suivante sans attendre.
    pub anime: bool,
}

/// Les nuanceurs d'un module : leur nom et leur texte, tels que l'atelier les a lus.
pub type Nuanceurs = Arc<RwLock<Vec<(String, String)>>>;

#[derive(Clone, Copy, PartialEq)]
enum Genre {
    Maillage,
    Image { calculee: bool },
    Nuanceur,
}

/// Un nuanceur demandé, et le texte donné au rendu.
struct Confie {
    nom: String,
    numero: u32,
    texte: String,
}

#[derive(Default)]
struct Pages {
    /// L'exemplaire est arrêté : plus rien n'est accepté.
    ferme: bool,
    connus: HashMap<u32, Genre>,
    nuanceurs: Vec<Confie>,
    /// La dernière image animée de chaque surface.
    vues: HashMap<String, Instant>,
    /// Ce qui a été refusé, par sujet : à montrer tant que ce n'est pas corrigé.
    refus: BTreeMap<String, String>,
}

/// Ce qu'un exemplaire a confié au processeur graphique.
pub struct Carnet {
    textes: Nuanceurs,
    /// Où se comptent les réveils de l'exemplaire (`reveils`).
    pub place: usize,
    pages: Mutex<Pages>,
}

impl Carnet {
    pub fn new(textes: Nuanceurs, place: usize) -> Carnet {
        Carnet { textes, place, pages: Mutex::default() }
    }

    /// Confie `d` au rendu ; la fenêtre de l'exemplaire se redessine, elle peut s'en servir.
    fn demander(&self, d: Demande) {
        reveils::marquer(self.place);
        demander(d);
    }

    pub fn vide(&self) -> bool {
        verrou(&self.pages).connus.is_empty()
    }

    /// Rend tout, et n'accepte plus rien.
    pub fn fermer(&self) {
        let mut p = verrou(&self.pages);
        p.ferme = true;
        let tout: Vec<u32> = p.connus.drain().map(|(n, _)| n).collect();
        if !tout.is_empty() {
            self.demander(Demande::Liberer(tout));
        }
    }

    pub fn refus(&self) -> Vec<String> {
        verrou(&self.pages).refus.iter().map(|(sujet, r)| format!("{sujet} : {r}")).collect()
    }

    /// Le numéro à remplir : celui donné s'il est à l'exemplaire et du même genre, un nouveau
    /// si c'est 0.
    fn numero(p: &mut Pages, numero: u32, genre: Genre) -> Result<u32, String> {
        if p.ferme {
            return Err("l'exemplaire est arrêté".into());
        }
        let n = if numero == 0 { NUMERO.fetch_add(1, Ordering::Relaxed) } else { numero };
        if numero != 0 && !p.connus.get(&n).is_some_and(|g| std::mem::discriminant(g) == std::mem::discriminant(&genre)) {
            return Err(format!("le numéro {n} n'est pas à lui"));
        }
        p.connus.insert(n, genre);
        Ok(n)
    }

    /// Note le refus sous son sujet, ou efface le précédent ; rend 0 en cas de refus.
    fn noter(p: &mut Pages, sujet: &str, r: Result<u32, String>) -> u32 {
        match r {
            Ok(n) => {
                p.refus.remove(sujet);
                n
            }
            Err(e) => {
                p.refus.insert(sujet.into(), e);
                0
            }
        }
    }

    pub fn maillage(&self, numero: u32, points: &[Point], indices: &[u32]) -> u32 {
        let mut p = verrou(&self.pages);
        let n = if indices.is_empty() { points.len() } else { indices.len() };
        let bon = if points.is_empty() || points.len() > POINTS || n > 3 * POINTS {
            Err(format!("{} points, il en faut de 1 à {POINTS}", points.len()))
        } else if !n.is_multiple_of(3) {
            Err(format!("{n} sommets : les triangles vont par trois"))
        } else if let Some(i) = indices.iter().find(|i| **i as usize >= points.len()) {
            Err(format!("l'indice {i} ne désigne aucun des {} points", points.len()))
        } else {
            Self::numero(&mut p, numero, Genre::Maillage)
        };
        let numero = Self::noter(&mut p, "Maillage", bon);
        if numero != 0 {
            let indices = if indices.is_empty() { (0..n as u32).collect() } else { indices.to_vec() };
            self.demander(Demande::Maillage { numero, points: points.to_vec(), indices });
        }
        numero
    }

    /// `pixels` : quatre octets par pixel, la première ligne en haut ; rien pour une image à
    /// calculer.
    pub fn image(&self, numero: u32, largeur: u32, hauteur: u32, pixels: Option<&[u8]>, options: u32) -> u32 {
        let mut p = verrou(&self.pages);
        let taille = largeur as usize * hauteur as usize * 4;
        let bon = if !(1..=COTE).contains(&largeur) || !(1..=COTE).contains(&hauteur) {
            Err(format!("{largeur} × {hauteur}, chaque côté doit aller de 1 à {COTE}"))
        } else if let Some(x) = pixels.filter(|x| x.len() != taille) {
            Err(format!("{} octets au lieu de {taille}", x.len()))
        } else {
            Self::numero(&mut p, numero, Genre::Image { calculee: pixels.is_none() })
        };
        let numero = Self::noter(&mut p, "Image", bon);
        if numero != 0 {
            self.demander(Demande::Image { numero, largeur, hauteur, pixels: pixels.map(|x| x.to_vec()), options });
        }
        numero
    }

    /// Le numéro du nuanceur `nom`, le même tant que l'exemplaire vit.
    pub fn nuanceur(&self, nom: &str) -> u32 {
        let mut p = verrou(&self.pages);
        if let Some(d) = p.nuanceurs.iter().find(|d| d.nom == nom) {
            return d.numero;
        }
        let texte = self.textes.read().unwrap_or_else(|p| p.into_inner()).iter().find(|t| t.0 == nom).map(|t| t.1.clone());
        let bon = texte.ok_or(format!("il manque nuanceurs/{nom}.glsl")).and_then(|t| Ok((Self::numero(&mut p, 0, Genre::Nuanceur)?, t)));
        let texte = bon.as_ref().map(|b| b.1.clone()).unwrap_or_default();
        let numero = Self::noter(&mut p, &format!("Nuanceur « {nom} »"), bon.map(|b| b.0));
        if numero != 0 {
            p.nuanceurs.push(Confie { nom: nom.into(), numero, texte: texte.clone() });
            self.demander(Demande::Nuanceur { numero, texte });
        }
        numero
    }

    /// L'atelier a relu les nuanceurs : ceux qui ont changé repartent au rendu, sous le même
    /// numéro.
    pub fn actualiser(&self) {
        let mut p = verrou(&self.pages);
        let textes = self.textes.read().unwrap_or_else(|p| p.into_inner());
        for d in &mut p.nuanceurs {
            if let Some((_, t)) = textes.iter().find(|t| t.0 == d.nom && t.1 != d.texte) {
                d.texte = t.clone();
                self.demander(Demande::Nuanceur { numero: d.numero, texte: t.clone() });
            }
        }
    }

    /// Ce que le rendu a dit d'un nuanceur : refusé, l'ancien reste. Vrai s'il est d'ici.
    pub fn juger(&self, numero: u32, erreur: &Option<String>) -> bool {
        let mut p = verrou(&self.pages);
        let Some(nom) = p.nuanceurs.iter().find(|d| d.numero == numero).map(|d| d.nom.clone()) else { return false };
        Self::noter(&mut p, &format!("Nuanceur « {nom} »"), erreur.clone().map_or(Ok(numero), Err));
        // Le refus se montre en bas de la fenêtre, ou en disparaît
        reveils::marquer(self.place);
        true
    }

    fn liberer(&self, numero: u32) {
        let mut p = verrou(&self.pages);
        if p.connus.remove(&numero).is_some() {
            p.nuanceurs.retain(|d| d.numero != numero);
            self.demander(Demande::Liberer(vec![numero]));
        }
    }

    fn est(&self, numero: u32, bon: impl Fn(Genre) -> bool) -> bool {
        verrou(&self.pages).connus.get(&numero).is_some_and(|g| bon(*g))
    }
}

/// La surface en train d'être dessinée.
struct EnCours<'a> {
    carnet: &'a Carnet,
    toile: Toile,
    /// La taille de la surface à l'écran, en pixels.
    pixels: (f32, f32),
    nom: String,
    refus: Option<String>,
    panne: Option<String>,
}

type Active = (*const TableSurface, *mut EnCours<'static>);
thread_local!(static ACTIVE: Cell<Active> = const { Cell::new((std::ptr::null(), std::ptr::null_mut())) });

/// Fait `f` sur la surface `s`, si c'est bien celle qu'on dessine.
fn avec<R>(s: *const TableSurface, defaut: R, f: impl FnOnce(&mut EnCours) -> R) -> R {
    let (active, en_cours) = ACTIVE.get();
    if active.is_null() || active != s {
        return defaut;
    }
    // Sûr : `dessiner` attend la fin de l'appel, et aucune de ces fonctions n'appelle le module
    let d = unsafe { &mut *en_cours };
    match catch_unwind(AssertUnwindSafe(|| f(d))) {
        Ok(r) => r,
        // Un panic ne doit pas traverser le module
        Err(_) => {
            d.panne.get_or_insert("erreur interne de reflow.graphique".into());
            defaut
        }
    }
}

/// Prête la surface `s` à `appel` ; rend ce que le module y a dessiné, ou l'erreur de cette
/// pièce.
pub fn dessiner(carnet: &Carnet, cle: Id, pixels: (f32, f32), s: &TableSurface, appel: impl FnOnce()) -> Result<Toile, String> {
    let toile = Toile { cle, largeur: 1, hauteur: 1, passes: Vec::new(), anime: false };
    let mut d = EnCours { carnet, toile, pixels, nom: unsafe { s.nom.lire() }, refus: None, panne: None };
    let p = &raw mut d;
    let avant = ACTIVE.replace((s, p.cast()));
    appel();
    ACTIVE.set(avant);
    let EnCours { toile, nom, refus, panne, .. } = d;
    let mut pages = verrou(&carnet.pages);
    Carnet::noter(&mut pages, &format!("Surface « {nom} »"), refus.map_or(Ok(1), Err));
    if !toile.anime {
        pages.vues.remove(&nom);
    }
    panne.map_or(Ok(toile), Err)
}

impl EnCours<'_> {
    /// Le premier refus est la cause ; les suivants, des conséquences.
    fn refuser(&mut self, r: String) -> bool {
        self.refus.get_or_insert(r);
        false
    }

    fn passe(&mut self, cible: Option<u32>, camera: *const f32, ciel: *const f32) -> bool {
        if self.toile.passes.len() == PASSES {
            return self.refuser(format!("plus de {PASSES} passes"));
        }
        let mut camera = lire(camera).unwrap_or(IDENTITE);
        if cible.is_some() {
            // Dans une image, la première ligne est en haut : l'inverse d'OpenGL
            [1, 5, 9, 13].into_iter().for_each(|i| camera[i] = -camera[i]);
        }
        self.toile.passes.push(Passe { cible, camera, ciel: lire(ciel), dessins: Vec::new() });
        true
    }
}

const IDENTITE: Matrice = [1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.];

/// Les nombres pointés, ou rien.
fn lire<const N: usize>(p: *const f32) -> Option<[f32; N]> {
    (!p.is_null()).then(|| unsafe { (p as *const [f32; N]).read_unaligned() })
}

fn tranche<'a, T>(p: *const T, n: usize) -> &'a [T] {
    if p.is_null() || n == 0 {
        return &[];
    }
    unsafe { std::slice::from_raw_parts(p, n) }
}

/// Un appel hors d'une surface, depuis n'importe quel fil.
fn garder<R>(n: *const TableNoyau, defaut: R, f: impl FnOnce(&Carnet) -> R) -> R {
    if n.is_null() {
        return defaut;
    }
    catch_unwind(AssertUnwindSafe(|| f(unsafe { crate::noyau::carnet(n) }))).unwrap_or(defaut)
}

extern "C" fn maillage(n: *const TableNoyau, numero: u32, points: *const Point, nombre: usize, indices: *const u32, combien: usize) -> u32 {
    garder(n, 0, |c| c.maillage(numero, tranche(points, nombre), tranche(indices, combien)))
}

extern "C" fn image(n: *const TableNoyau, numero: u32, largeur: u32, hauteur: u32, pixels: *const u8, options: u32) -> u32 {
    garder(n, 0, |c| {
        let bon = largeur <= COTE && hauteur <= COTE;
        let px = (!pixels.is_null()).then(|| tranche(pixels, if bon { largeur as usize * hauteur as usize * 4 } else { 0 }));
        c.image(numero, largeur, hauteur, px, options)
    })
}

extern "C" fn nuanceur(n: *const TableNoyau, nom: Texte) -> u32 {
    garder(n, 0, |c| c.nuanceur(&unsafe { nom.lire() }))
}

extern "C" fn liberer(n: *const TableNoyau, numero: u32) {
    garder(n, (), |c| c.liberer(numero))
}

extern "C" fn commencer(s: *const TableSurface, camera: *const f32, ciel: *const f32, finesse: f32) -> bool {
    avec(s, false, |d| {
        let f = if finesse.is_finite() { finesse.clamp(0.1, 1.0) } else { 1.0 };
        let cote = |v: f32| ((v * f).round() as u32).clamp(1, COTE);
        // La première passe fixe la taille ; les suivantes se dessinent par-dessus
        if d.toile.passes.iter().all(|p| p.cible.is_some()) {
            (d.toile.largeur, d.toile.hauteur) = (cote(d.pixels.0), cote(d.pixels.1));
        }
        d.passe(None, camera, ciel)
    })
}

extern "C" fn commencer_image(s: *const TableSurface, image: u32, camera: *const f32, ciel: *const f32) -> bool {
    avec(s, false, |d| {
        if !d.carnet.est(image, |g| g == Genre::Image { calculee: true }) {
            return image != 0 && d.refuser(format!("{image} n'est pas une image à calculer"));
        }
        d.passe(Some(image), camera, ciel)
    })
}

#[allow(clippy::too_many_arguments)]
extern "C" fn poser(s: *const TableSurface, maillage: u32, nuanceur: u32, place: *const f32, couleur: *const f32, image: u32, nombres: *const f32) -> bool {
    avec(s, false, |d| {
        // 0 : la création a été refusée, et déjà expliquée
        if maillage == 0 || nuanceur == 0 {
            return false;
        }
        if !d.carnet.est(maillage, |g| g == Genre::Maillage) {
            return d.refuser(format!("{maillage} n'est pas un maillage"));
        }
        if !(NUANCEUR_UNI..=NUANCEUR_TEXTURE).contains(&nuanceur) && !d.carnet.est(nuanceur, |g| g == Genre::Nuanceur) {
            return d.refuser(format!("{nuanceur} n'est pas un nuanceur"));
        }
        if image != 0 && !d.carnet.est(image, |g| matches!(g, Genre::Image { .. })) {
            return d.refuser(format!("{image} n'est pas une image"));
        }
        let Some(p) = d.toile.passes.last_mut() else { return d.refuser("dessiner vient avant commencer".into()) };
        if p.dessins.len() == DESSINS {
            return d.refuser(format!("plus de {DESSINS} dessins"));
        }
        p.dessins.push(Dessin {
            maillage,
            nuanceur,
            image,
            place: lire(place).unwrap_or(IDENTITE),
            couleur: lire(couleur).unwrap_or([1.0; 4]),
            nombres: lire(nombres).unwrap_or([0.0; 4]),
        });
        true
    })
}

extern "C" fn animer(s: *const TableSurface) -> f32 {
    avec(s, 0.0, |d| {
        // Une fois par image : un second appel rend zéro
        if std::mem::replace(&mut d.toile.anime, true) {
            return 0.0;
        }
        let maintenant = Instant::now();
        let avant = verrou(&d.carnet.pages).vues.insert(d.nom.clone(), maintenant);
        avant.map_or(0.0, |a| (maintenant - a).as_secs_f32().min(0.1))
    })
}

pub static TABLE: TableGraphique = TableGraphique {
    contrat: CONTRAT,
    taille: std::mem::size_of::<TableGraphique>() as u32,
    maillage,
    image,
    nuanceur,
    liberer,
    commencer,
    commencer_image,
    dessiner: poser,
    animer,
};

#[cfg(test)]
mod tests {
    use super::*;

    fn carnet(textes: &[(&str, &str)]) -> Carnet {
        Carnet::new(Arc::new(RwLock::new(textes.iter().map(|(n, t)| (n.to_string(), t.to_string())).collect())), 0)
    }
    const P: Point = Point::en(0., 0., 0.);

    #[test]
    fn ce_qui_est_faux_est_refuse_et_explique() {
        let c = carnet(&[("eau", "a")]);
        assert_eq!(c.maillage(0, &[P; 4], &[]), 0);
        assert!(c.refus()[0].contains("par trois"));
        assert_eq!(c.maillage(0, &[P; 3], &[0, 1, 3]), 0);
        assert!(c.refus()[0].contains("indice 3"));
        let n = c.maillage(0, &[P; 3], &[0, 1, 2]);
        assert!(n >= 16 && c.refus().is_empty());
        // Un numéro se remplit de nouveau, mais pas d'une autre nature
        assert_eq!(c.maillage(n, &[P; 6], &[]), n);
        assert_eq!(c.image(n, 1, 1, Some(&[0; 4]), 0), 0);
        assert_eq!(c.image(0, 2, 2, Some(&[0; 4]), 0), 0);
        assert_eq!(c.nuanceur("feu"), 0);
        let eau = c.nuanceur("eau");
        assert!(eau != 0 && c.nuanceur("eau") == eau);
        assert!(c.juger(eau, &Some("0:3 : faute".into())) && c.refus().iter().any(|r| r.contains("« eau » : 0:3")));
        assert!(c.juger(eau, &None) && !c.juger(n, &None));
        c.fermer();
        assert!(c.vide() && c.maillage(0, &[P; 3], &[]) == 0);
    }

    #[test]
    fn une_surface_devient_une_liste_de_passes() {
        let c = carnet(&[]);
        let (m, i) = (c.maillage(0, &[P; 3], &[]), c.image(0, 64, 64, None, 0));
        let s = TableSurface::de("monde", 200., 100.);
        let rien = std::ptr::null();
        let faire = || {
            dessiner(&c, 7, (400., 200.), &s, || {
                assert!(!(TABLE.dessiner)(&s, m, NUANCEUR_UNI, rien, rien, 0, rien));
                assert!((TABLE.commencer_image)(&s, i, rien, [0.0f32; 4].as_ptr()));
                assert!((TABLE.dessiner)(&s, m, NUANCEUR_UNI, rien, rien, 0, rien));
                assert!((TABLE.commencer)(&s, rien, rien, 0.5));
                assert!((TABLE.dessiner)(&s, m, NUANCEUR_TEXTURE, rien, rien, i, rien));
            })
            .unwrap()
        };
        let t = faire();
        assert_eq!((t.largeur, t.hauteur, t.passes.len(), t.anime), (200, 100, 2, false));
        assert_eq!((t.passes[0].cible, t.passes[0].camera[5]), (Some(i), -1.0));
        assert_eq!(t.passes[1].dessins[0].image, i);
        assert!(c.refus()[0].contains("avant commencer"));
        assert_eq!(faire(), t);
        // Hors de l'appel, la surface ne répond plus
        assert!(!(TABLE.commencer)(&s, rien, rien, 1.0));
    }
}
