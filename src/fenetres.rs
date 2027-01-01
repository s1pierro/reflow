//! Les fenêtres, comme dans Flow (docs/contrat.md, point 6), en deux modes :
//!
//! - **Full flow** : un arbre de partages ; les fenêtres couvrent tout l'espace. La poignée
//!   du coin déplace le bord droit et le bord bas de sa fenêtre.
//! - **Free flow** : chaque fenêtre flotte à sa place, retenue en part de l'espace. Tirer sa
//!   barre la déplace, tirer sa poignée la redimensionne, la toucher la passe devant. La barre
//!   des tâches (`taches`) la montre ou la réduit.
//!
//! Chaque fenêtre a une barre, en bas : l'icône et le titre, la ligne d'état, la poignée.
//! Toucher le titre ouvre le menu : ce que la fenêtre montre, la partager en deux, la fermer.
//! Une fenêtre montre un exemplaire de module, ou l'Accueil, d'où l'on en ouvre un. Toutes
//! peuvent se fermer : il reste le bureau, et la barre du bas rouvre l'Accueil (`accueil`).
//!
//! En **plein écran**, une seule fenêtre se montre, sans barre ; les autres attendent. Ce n'est
//! jamais écrit : au lancement, Reflow retrouve la disposition d'avant.
//!
//! La disposition s'écrit en texte, comme dans Flow : `C0.4000(F1:accueil,F2:jeu.1)`, ou
//! `libre(F1:accueil 0.05 0.05 0.5 0.6;F2:jeu.1 …)` de l'arrière vers l'avant.

use crate::dessus::Dessus;
use crate::draw::{Color, Rect};
use crate::mesure;
use crate::noyau::Noyau;
use crate::ui::{id, sub_id, Id, Sense};
use crate::widgets::{Couleurs, Cx, Icon, Scrolls};
use std::time::Instant;

/// L'exemplaire que montre une fenêtre : son module et son numéro.
pub type Cle = (String, u32);

/// La place d'une fenêtre du Free flow, en part de l'espace : x, y, largeur, hauteur.
pub type Place = [f32; 4];

pub fn ecrire_place([x, y, w, h]: Place) -> String {
    format!("{x:.4} {y:.4} {w:.4} {h:.4}")
}

/// Relit `ecrire_place`. Une fenêtre reste toujours à portée du doigt.
pub fn lire_place<'a>(mots: impl Iterator<Item = &'a str>) -> Option<Place> {
    let n: Vec<f32> = mots.take(4).map(|x| x.parse().ok().filter(|v: &f32| v.is_finite())).collect::<Option<_>>()?;
    let [x, y, w, h] = n[..] else { return None };
    let (w, h) = (w.clamp(0.05, 1.0), h.clamp(0.05, 1.0));
    Some([x.clamp(0.02 - w, 0.98), y.clamp(0.0, 1.0 - h), w, h])
}
/// L'identifiant stable d'une fenêtre.
pub type FenetreId = u64;

/// Hauteur de la barre et des lignes du menu, en part de la taille des commandes.
const BARRE: f32 = 0.75;
const MENU_LIGNE: f32 = 0.875;
const MENU_LARGE: f32 = 240.0;
/// Bornes d'une proportion.
const MIN: f32 = 0.1;
const MAX: f32 = 0.9;
/// Une carte de l'Accueil, en dp : la largeur visée donne le nombre de colonnes.
const CARTE_LARGE: f32 = 280.0;
const CARTE_HAUTE: f32 = 80.0;

const TITRE: Id = id("fenetre/titre");
const POIGNEE: Id = id("fenetre/poignee");
const FOND: Id = id("fenetre/fond");
const DEPLACER: Id = id("fenetre/deplacer");
const MENU: Id = id("fenetre/menu");
const LIGNE_MENU: Id = id("fenetre/ligne-menu");
const TACHES: Id = id("fenetre/taches");
/// Au plus, sous une icône de la barre des tâches.
const SEGMENTS: usize = 6;
const ACCUEIL: Id = id("fenetre/accueil");

/// Ce que montre une fenêtre.
#[derive(Clone, PartialEq, Debug)]
pub enum Vue {
    Accueil,
    Module(Cle),
}

impl Vue {
    fn ecrire(&self) -> String {
        match self {
            Vue::Accueil => "accueil".into(),
            Vue::Module((m, n)) => format!("{m}.{n}"),
        }
    }

    fn lire(s: &str) -> Option<Vue> {
        if s == "accueil" {
            return Some(Vue::Accueil);
        }
        let (m, n) = s.rsplit_once('.')?;
        Some(Vue::Module((m.to_string(), n.parse().ok()?)))
    }

    fn nom(&self, noyau: &Noyau) -> String {
        match self {
            Vue::Accueil => "Accueil".into(),
            Vue::Module(c) => noyau.titre(c).nom,
        }
    }

    fn titre(&self, noyau: &Noyau) -> Titre {
        match self {
            Vue::Accueil => Titre { nom: "Accueil".into(), etat: String::new() },
            Vue::Module(c) => noyau.titre(c),
        }
    }

    fn icone(&self) -> Icon {
        match self {
            Vue::Accueil => Icon::Maison,
            Vue::Module(c) => Icon::Module(id(&c.0)),
        }
    }
}

#[derive(Clone, PartialEq, Debug)]
enum Noeud {
    Fenetre { id: FenetreId, vue: Vue },
    /// Deux parts selon `ratio` : côte à côte (`colonnes`), ou l'une sur l'autre.
    Partage { colonnes: bool, ratio: f32, a: Box<Noeud>, b: Box<Noeud> },
}

/// Une fenêtre du Free flow.
#[derive(Clone, PartialEq, Debug)]
struct Flottante {
    id: FenetreId,
    vue: Vue,
    place: Place,
    /// Cachée, mais toujours ouverte : la barre des tâches la rend.
    reduite: bool,
}

/// Une fenêtre à l'écran.
#[derive(Clone, PartialEq, Debug)]
pub struct Placee {
    pub id: FenetreId,
    pub vue: Vue,
    pub cadre: Rect,
    pub contenu: Rect,
    pub barre: Rect,
    titre: Rect,
    etat: Rect,
    poignee: Rect,
}

/// Ce que montre la barre d'une fenêtre de module.
pub struct Titre {
    pub nom: String,
    pub etat: String,
}

/// Un module chargé, tel que l'Accueil et le menu le proposent.
pub struct Modele {
    pub nom: String,
    pub titre: String,
    /// Ce qu'il fait ; à défaut, sa version.
    pub legende: String,
    /// `2 fenêtres` ; vide s'il n'est pas ouvert.
    pub ouvert: String,
}

/// Ce que demandent le menu et l'Accueil.
#[derive(Clone, PartialEq, Debug)]
enum Demande {
    Ouvrir(FenetreId, String),
    Accueil(FenetreId),
    Scinder(FenetreId, bool),
    PleinEcran(FenetreId),
    Fermer(FenetreId),
}

impl Demande {
    /// La fenêtre dont le contenu serait fermé.
    fn ferme(&self) -> Option<FenetreId> {
        match self {
            Demande::Ouvrir(f, _) | Demande::Accueil(f) | Demande::Fermer(f) => Some(*f),
            Demande::Scinder(..) | Demande::PleinEcran(_) => None,
        }
    }
}

/// Ce qu'il faut au moins à certaines fenêtres, barre comprise, en pixels.
type Besoins = [(FenetreId, (f32, f32))];

fn besoin(b: &Besoins, f: FenetreId) -> (f32, f32) {
    b.iter().find(|x| x.0 == f).map_or((0.0, 0.0), |x| x.1)
}

/// La part de la première moitié, une fois servi ce qu'il faut à chacune sur cette longueur.
fn part(ratio: f32, long: f32, a: f32, b: f32) -> f32 {
    if long <= 0.0 || a + b <= 0.0 {
        ratio
    } else if a + b >= long {
        // Pas assez de place pour les deux : chacune à proportion
        (a / (a + b)).clamp(MIN, MAX)
    } else {
        ratio.clamp(a / long, 1.0 - b / long)
    }
}

/// Un geste en cours sur une fenêtre, et l'écart du doigt à ce qu'il tient.
type Prise = Option<(FenetreId, f32, f32)>;

pub struct Fenetres {
    /// Rien : le bureau est vide.
    racine: Option<Noeud>,
    /// En Free flow, les fenêtres de l'arrière vers l'avant ; `racine` n'est alors plus lue.
    libres: Option<Vec<Flottante>>,
    suivant: FenetreId,
    deplace: Prise,
    tirage: Prise,
    menu: Option<FenetreId>,
    menu_defile: f32,
    /// Celle qui prend tout l'écran.
    plein: Option<FenetreId>,
    /// La dernière fenêtre où un doigt s'est posé.
    touchee: Option<FenetreId>,
    /// Un volet ou un menu de module est ouvert par-dessus : le toucher ne change pas l'ordre des
    /// fenêtres.
    pub couverte: bool,
    /// Une fermeture qui perdrait un travail : elle attend une réponse.
    confirmer: Option<Demande>,
    besoins: Vec<(FenetreId, (f32, f32))>,
    /// L'espace et les fenêtres de la dernière image.
    rect: Rect,
    placees: Vec<Placee>,
}

impl Default for Fenetres {
    fn default() -> Fenetres {
        Fenetres::de(Some(Noeud::Fenetre { id: 1, vue: Vue::Accueil }))
    }
}

/// L'identifiant tactile de ce que contient la fenêtre d'un exemplaire.
pub fn id_de(c: &Cle) -> Id {
    sub_id(id(&c.0), c.1 as usize)
}

fn couper(r: Rect, colonnes: bool, ratio: f32) -> (Rect, Rect) {
    if colonnes {
        let w = (r.w * ratio).round();
        (Rect::new(r.x, r.y, w, r.h), Rect::new(r.x + w, r.y, r.w - w, r.h))
    } else {
        let h = (r.h * ratio).round();
        (Rect::new(r.x, r.y, r.w, h), Rect::new(r.x, r.y + h, r.w, r.h - h))
    }
}

fn cadre_libre(p: [f32; 4], r: Rect) -> Rect {
    Rect::new((r.x + p[0] * r.w).round(), (r.y + p[1] * r.h).round(), (p[2] * r.w).round(), (p[3] * r.h).round())
}

impl Noeud {
    /// Ce qu'il faut à toutes ses fenêtres : (largeur, hauteur).
    fn besoin(&self, m: &Besoins) -> (f32, f32) {
        match self {
            Noeud::Fenetre { id, .. } => besoin(m, *id),
            Noeud::Partage { colonnes, a, b, .. } => {
                let (a, b) = (a.besoin(m), b.besoin(m));
                if *colonnes { (a.0 + b.0, a.1.max(b.1)) } else { (a.0.max(b.0), a.1 + b.1) }
            }
        }
    }

    /// Les deux moitiés d'un partage, dans `r`.
    fn moities(r: Rect, colonnes: bool, ratio: f32, a: &Noeud, b: &Noeud, m: &Besoins) -> (Rect, Rect) {
        let (a, b) = (a.besoin(m), b.besoin(m));
        couper(r, colonnes, if colonnes { part(ratio, r.w, a.0, b.0) } else { part(ratio, r.h, a.1, b.1) })
    }

    fn disposer(&self, r: Rect, m: &Besoins, sortie: &mut Vec<(FenetreId, Vue, Rect)>) {
        match self {
            Noeud::Fenetre { id, vue } => sortie.push((*id, vue.clone(), r)),
            Noeud::Partage { colonnes, ratio, a, b } => {
                let (ra, rb) = Noeud::moities(r, *colonnes, *ratio, a, b, m);
                a.disposer(ra, m, sortie);
                b.disposer(rb, m, sortie);
            }
        }
    }

    fn trouver(&mut self, f: FenetreId) -> Option<&mut Noeud> {
        match self {
            Noeud::Fenetre { id, .. } => (*id == f).then_some(self),
            Noeud::Partage { a, b, .. } => a.trouver(f).or_else(|| b.trouver(f)),
        }
    }

    /// Sans la fenêtre `f` : sa voisine prend toute la place.
    fn oter(self, f: FenetreId) -> Option<Noeud> {
        match self {
            Noeud::Fenetre { id, .. } if id == f => None,
            Noeud::Partage { colonnes, ratio, a, b } => match (a.oter(f), b.oter(f)) {
                (Some(a), Some(b)) => Some(Noeud::Partage { colonnes, ratio, a: Box::new(a), b: Box::new(b) }),
                (a, b) => a.or(b),
            },
            n => Some(n),
        }
    }

    /// Combien de fenêtres sont déjà rangées dans ce sens au premier niveau.
    fn rangs(&self, sens: bool) -> usize {
        match self {
            Noeud::Partage { colonnes, a, b, .. } if *colonnes == sens => a.rangs(sens) + b.rangs(sens),
            _ => 1,
        }
    }

    /// Amène les bords droit et bas de la fenêtre `f` en (x, y) : pour chaque axe, le partage
    /// le plus profond où `f` est dans la première part. `fait` : les axes déjà servis
    /// (colonnes, lignes). Vrai si `f` est dans ce nœud.
    fn tirer(&mut self, r: Rect, f: FenetreId, (x, y): (f32, f32), mini: f32, m: &Besoins, fait: &mut (bool, bool)) -> bool {
        let Noeud::Partage { colonnes, ratio, a, b } = self else {
            return matches!(self, Noeud::Fenetre { id, .. } if *id == f);
        };
        let (ra, rb) = Noeud::moities(r, *colonnes, *ratio, a, b, m);
        if !a.tirer(ra, f, (x, y), mini, m, fait) {
            return b.tirer(rb, f, (x, y), mini, m, fait);
        }
        let (pos, debut, long, deja) = if *colonnes { (x, r.x, r.w, &mut fait.0) } else { (y, r.y, r.h, &mut fait.1) };
        if !*deja && long > 0.0 {
            *deja = true;
            // Chaque part garde au moins `mini` pixels, si la place le permet
            let m = (mini / long).min(0.5);
            *ratio = ((pos - debut) / long).clamp(MIN.max(m).min(0.5), MAX.min(1.0 - m).max(0.5));
        }
        true
    }

    /// Les bords que la poignée de `f` déplace : (droit, bas).
    fn prises(&self, f: FenetreId) -> Option<(bool, bool)> {
        match self {
            Noeud::Fenetre { id, .. } => (*id == f).then_some((false, false)),
            Noeud::Partage { colonnes, a, b, .. } => match a.prises(f) {
                Some((c, l)) => Some((c || *colonnes, l || !*colonnes)),
                None => b.prises(f),
            },
        }
    }

    fn ecrire(&self) -> String {
        match self {
            Noeud::Fenetre { id, vue } => format!("F{id}:{}", vue.ecrire()),
            Noeud::Partage { colonnes, ratio, a, b } => format!("{}{ratio:.4}({},{})", if *colonnes { 'C' } else { 'L' }, a.ecrire(), b.ecrire()),
        }
    }

    fn lire(s: &mut &str, profondeur: usize) -> Option<Noeud> {
        // Le début de `s` jusqu'au premier signe
        fn mot<'a>(s: &mut &'a str) -> &'a str {
            let n = s.find(['(', ')', ',', ':']).unwrap_or(s.len());
            let (m, reste) = s.split_at(n);
            *s = reste;
            m
        }
        let m = mot(s);
        if let Some(n) = m.strip_prefix('F') {
            *s = s.strip_prefix(':')?;
            return Some(Noeud::Fenetre { id: n.parse().ok()?, vue: Vue::lire(mot(s))? });
        }
        let (colonnes, n) = m.strip_prefix('C').map(|n| (true, n)).or(m.strip_prefix('L').map(|n| (false, n)))?;
        let ratio = n.parse::<f32>().ok().filter(|r| r.is_finite() && profondeur < 32)?.clamp(MIN, MAX);
        *s = s.strip_prefix('(')?;
        let a = Box::new(Noeud::lire(s, profondeur + 1)?);
        *s = s.strip_prefix(',')?;
        let b = Box::new(Noeud::lire(s, profondeur + 1)?);
        *s = s.strip_prefix(')')?;
        Some(Noeud::Partage { colonnes, ratio, a, b })
    }
}

/// Des fenêtres libres en pavage : côte à côte, de gauche à droite, à parts égales.
fn pavage(l: &[Flottante]) -> Option<Noeud> {
    let mut v: Vec<&Flottante> = l.iter().collect();
    v.sort_by(|a, b| (a.place[0] + a.place[2] / 2.0).total_cmp(&(b.place[0] + b.place[2] / 2.0)));
    let mut n = None;
    for (k, f) in v.iter().enumerate().rev() {
        let feuille = Noeud::Fenetre { id: f.id, vue: f.vue.clone() };
        n = Some(match n {
            None => feuille,
            Some(reste) => Noeud::Partage { colonnes: true, ratio: (1.0 / (v.len() - k) as f32).clamp(MIN, MAX), a: Box::new(feuille), b: Box::new(reste) },
        });
    }
    n
}

impl Fenetres {
    fn de(racine: Option<Noeud>) -> Fenetres {
        let mut f = Fenetres { racine, libres: None, suivant: 0, deplace: None, tirage: None, menu: None, menu_defile: 0.0, plein: None, touchee: None, couverte: false, confirmer: None, besoins: Vec::new(), rect: Rect::default(), placees: Vec::new() };
        f.suivant = f.disposer(Rect::default()).iter().map(|x| x.0).max().unwrap_or(0) + 1;
        f
    }

    /// Toutes les fenêtres, réduites comprises, dans l'espace `r`.
    fn disposer(&self, r: Rect) -> Vec<(FenetreId, Vue, Rect)> {
        if let Some(l) = &self.libres {
            return l.iter().map(|f| (f.id, f.vue.clone(), self.cadre(f, r))).collect();
        }
        let mut v = Vec::new();
        if let Some(n) = &self.racine {
            n.disposer(r, &self.besoins, &mut v);
        }
        v
    }

    /// La place d'une fenêtre libre, agrandie s'il lui en faut davantage.
    fn cadre(&self, f: &Flottante, r: Rect) -> Rect {
        let (c, (l, h)) = (cadre_libre(f.place, r), besoin(&self.besoins, f.id));
        let (w, h) = (c.w.max(l.min(r.w)), c.h.max(h.min(r.h)));
        let x = if w > c.w { c.x.min(r.right() - w).max(r.x) } else { c.x };
        let y = if h > c.h { c.y.min(r.bottom() - h).max(r.y) } else { c.y };
        Rect::new(x, y, w, h)
    }

    /// Une fenêtre prend tout l'écran.
    pub fn plein(&self) -> bool {
        self.plein.is_some()
    }

    /// Donne tout l'écran à la fenêtre de cet exemplaire ; faux s'il n'en a pas.
    pub fn prendre_plein(&mut self, c: &Cle) -> bool {
        let f = self.disposer(Rect::default()).into_iter().find(|x| matches!(&x.1, Vue::Module(m) if m == c)).map(|x| x.0);
        self.plein = f.or(self.plein);
        f.is_some()
    }

    /// Remet tout en place ; faux si rien n'était en plein écran. La fenêtre devra être touchée de
    /// nouveau pour redemander tout l'écran.
    pub fn quitter_plein(&mut self) -> bool {
        self.touchee = None;
        self.plein.take().is_some()
    }

    /// Le menu d'une fenêtre, ou la question avant de la fermer, est à l'écran.
    pub fn menu_ouvert(&self) -> bool {
        self.confirmer.is_some() || self.menu.is_some()
    }

    /// Referme la question ou le menu ouvert ; faux s'il n'y en a pas.
    pub fn refermer(&mut self) -> bool {
        self.confirmer.take().is_some() || self.menu.take().is_some()
    }

    /// Les fenêtres placées à la dernière image, de l'arrière vers l'avant.
    pub fn placees(&self) -> &[Placee] {
        &self.placees
    }

    pub fn libre(&self) -> bool {
        self.libres.is_some()
    }

    /// Passe en Free flow (chaque fenêtre garde la place qu'elle avait), ou revient au Full flow
    /// (côte à côte, de gauche à droite).
    pub fn mettre_libre(&mut self, oui: bool) {
        if oui == self.libre() {
            return;
        }
        if oui {
            let r = if self.rect.w > 0.0 && self.rect.h > 0.0 { self.rect } else { Rect::new(0.0, 0.0, 1.0, 1.0) };
            let l = self.disposer(r).into_iter().map(|(id, vue, c)| Flottante { id, vue, place: [(c.x - r.x) / r.w, (c.y - r.y) / r.h, c.w / r.w, c.h / r.h], reduite: false });
            self.libres = Some(l.collect());
        } else if let Some(l) = self.libres.take() {
            self.racine = pavage(&l);
        }
        (self.menu, self.tirage, self.deplace) = (None, None, None);
    }

    pub fn ecrire(&self) -> String {
        let Some(l) = &self.libres else { return self.racine.as_ref().map_or("vide".into(), |n| n.ecrire()) };
        let f: Vec<String> = l
            .iter()
            .map(|f| format!("F{}:{} {}{}", f.id, f.vue.ecrire(), ecrire_place(f.place), if f.reduite { " reduite" } else { "" }))
            .collect();
        format!("libre({})", f.join(";"))
    }

    /// Relit `ecrire` ; rien si le texte ne se tient pas.
    pub fn lire(texte: &str) -> Option<Fenetres> {
        let mut s = texte.trim();
        if s == "vide" {
            return Some(Fenetres::de(None));
        }
        let Some(corps) = s.strip_prefix("libre(").and_then(|c| c.strip_suffix(')')) else {
            let racine = Noeud::lire(&mut s, 0)?;
            return s.is_empty().then(|| Fenetres::de(Some(racine)))?.sans_double();
        };
        let mut l = Vec::new();
        for f in corps.split(';').filter(|_| !corps.is_empty()) {
            let mut m = f.split_whitespace();
            let (id, vue) = m.next()?.strip_prefix('F')?.split_once(':')?;
            let place = lire_place(m.by_ref())?;
            let reduite = match m.next() {
                None => false,
                Some("reduite") => true,
                Some(_) => return None,
            };
            l.push(Flottante { id: id.parse().ok()?, vue: Vue::lire(vue)?, place, reduite });
        }
        let mut f = Fenetres::de(pavage(&l));
        f.libres = Some(l);
        f.sans_double()
    }

    /// Rien si deux fenêtres ont le même identifiant ou montrent le même exemplaire.
    fn sans_double(self) -> Option<Fenetres> {
        let v = self.disposer(Rect::default());
        let double = v.iter().enumerate().any(|(i, a)| v[..i].iter().any(|b| a.0 == b.0 || (a.1 == b.1 && a.1 != Vue::Accueil)));
        (!double).then_some(self)
    }

    fn vue(&mut self, f: FenetreId) -> Option<&mut Vue> {
        if let Some(l) = &mut self.libres {
            return l.iter_mut().find(|x| x.id == f).map(|x| &mut x.vue);
        }
        match self.racine.as_mut()?.trouver(f)? {
            Noeud::Fenetre { vue, .. } => Some(vue),
            Noeud::Partage { .. } => None,
        }
    }

    /// Une fenêtre de plus. En Full flow, sur le bord gauche (paysage) ou bas (portrait), avec
    /// une part égale à celle des autres ; en Free flow, à `place`, sinon en cascade sur celle de
    /// devant.
    fn inserer(&mut self, vue: Vue, place: Option<Place>) {
        let id = self.suivant;
        self.suivant += 1;
        let paysage = self.rect.w >= self.rect.h;
        if let Some(l) = &mut self.libres {
            let (w, h) = if paysage { (0.5, 0.6) } else { (0.85, 0.5) };
            let (mut x, mut y) = l.iter().rev().find(|f| !f.reduite).map_or((0.05, 0.05), |f| (f.place[0] + 0.04, f.place[1] + 0.05));
            if x + w > 1.0 || y + h > 1.0 {
                (x, y) = (0.03, 0.03);
            }
            l.push(Flottante { id, vue, place: place.unwrap_or([x, y, w, h]), reduite: false });
            return;
        }
        let nouvelle = Noeud::Fenetre { id, vue };
        let Some(ancienne) = self.racine.take() else {
            self.racine = Some(nouvelle);
            return;
        };
        let part = (1.0 / (ancienne.rangs(paysage) as f32 + 1.0)).clamp(MIN, MAX);
        let (a, b, ratio) = if paysage { (nouvelle, ancienne, part) } else { (ancienne, nouvelle, 1.0 - part) };
        self.racine = Some(Noeud::Partage { colonnes: paysage, ratio, a: Box::new(a), b: Box::new(b) });
    }

    /// L'Accueil que la maison de la barre représente en Free flow, le plus ancien : la barre des
    /// tâches ne le montre pas une seconde fois. Un autre, né d'un partage, y garde son icône.
    fn maison(&self) -> Option<&Flottante> {
        self.libres.as_ref()?.iter().filter(|x| x.vue == Vue::Accueil).min_by_key(|x| x.id)
    }

    /// Le segment sous la maison, comme sous les autres icônes.
    pub fn trait_accueil(&self, cx: &mut Cx, case: Rect) {
        let Some(f) = self.maison() else { return };
        let col = cx.couleurs();
        souligner(cx, case, &[teinte(f, self.devant(), &col)]);
    }

    /// La fenêtre de devant, en Free flow.
    fn devant(&self) -> Option<FenetreId> {
        self.libres.as_ref()?.iter().rev().find(|x| !x.reduite).map(|x| x.id)
    }

    /// Montre la fenêtre `f` et la passe devant ; si elle y est déjà, la réduit.
    fn basculer(&mut self, f: FenetreId) {
        let reduire = self.devant() == Some(f);
        if let Some(x) = self.libres.as_mut().and_then(|l| l.iter_mut().find(|x| x.id == f)) {
            x.reduite = reduire;
        }
        if reduire && self.menu == Some(f) {
            self.menu = None;
        }
        if !reduire {
            self.passer_devant(f);
        }
    }

    /// Montre l'Accueil : celui qui est déjà ouvert passe devant, sinon une fenêtre s'ouvre. En
    /// Free flow, celui qui est déjà devant se réduit.
    pub fn accueil(&mut self) {
        self.menu = None;
        if let Some(f) = self.maison().map(|x| x.id) {
            return self.basculer(f);
        }
        let ouvert = self.disposer(Rect::default()).iter().rev().find(|x| x.1 == Vue::Accueil).map(|x| x.0);
        if ouvert.is_none() {
            self.inserer(Vue::Accueil, None);
        }
    }

    /// Partage la fenêtre `f` en deux moitiés ; la nouvelle, à droite ou dessous, montre
    /// l'Accueil.
    fn scinder(&mut self, f: FenetreId, colonnes: bool) {
        let id = self.suivant;
        self.suivant += 1;
        if let Some(l) = &mut self.libres {
            let Some(x) = l.iter_mut().find(|x| x.id == f) else { return };
            let [px, py, w, h] = x.place;
            let (garde, donne) = if colonnes { ([px, py, w / 2.0, h], [px + w / 2.0, py, w / 2.0, h]) } else { ([px, py, w, h / 2.0], [px, py + h / 2.0, w, h / 2.0]) };
            x.place = garde;
            l.push(Flottante { id, vue: Vue::Accueil, place: donne, reduite: false });
        } else if let Some(n) = self.racine.as_mut().and_then(|n| n.trouver(f)) {
            *n = Noeud::Partage { colonnes, ratio: 0.5, a: Box::new(n.clone()), b: Box::new(Noeud::Fenetre { id, vue: Vue::Accueil }) };
        }
    }

    /// Retire la fenêtre `f`. Après la dernière, le bureau est vide.
    fn retirer(&mut self, f: FenetreId) {
        if self.menu == Some(f) {
            self.menu = None;
        }
        if let Some(l) = &mut self.libres {
            l.retain(|x| x.id != f);
        } else {
            self.racine = self.racine.take().and_then(|n| n.oter(f));
        }
    }

    /// Met les fenêtres en accord avec les exemplaires : ferme celles de ceux qui n'existent
    /// plus, montre ceux qui en demandent une, d'abord à la place d'un Accueil qui se voit.
    fn suivre(&mut self, noyau: &mut Noyau) {
        noyau.finir();
        for (f, v, _) in self.disposer(Rect::default()) {
            if matches!(&v, Vue::Module(c) if !noyau.garde(c)) {
                self.retirer(f);
            }
        }
        for c in noyau.fenetres() {
            // Celle qu'il avait, si on la lui avait fermée
            let connue = noyau.place(&c).filter(|_| self.libre());
            let v = Vue::Module(c);
            let la = self.disposer(Rect::default());
            if la.iter().any(|x| x.1 == v) {
                continue;
            }
            let reduite = |f: FenetreId| self.libres.as_ref().is_some_and(|l| l.iter().any(|x| x.id == f && x.reduite));
            let accueil = la.iter().find(|x| x.1 == Vue::Accueil && !reduite(x.0) && connue.is_none()).map(|x| x.0);
            match accueil.and_then(|f| self.vue(f)) {
                Some(place) => *place = v,
                None => self.inserer(v, connue),
            }
        }
    }

    /// La fenêtre où se montre déjà ce module, s'il ne veut qu'un exemplaire.
    fn montree(&self, noyau: &Noyau, m: &str) -> Option<FenetreId> {
        let v = Vue::Module(noyau.unique(m)?);
        self.disposer(Rect::default()).iter().find(|x| x.1 == v).map(|x| x.0)
    }

    /// Passe devant la fenêtre qui montre `v`, réduite ou non. En Free flow, l'ouvre s'il n'y en
    /// a pas, à `place` si elle est connue ; en Full flow, `suivre` lui trouvera une place.
    pub fn amener(&mut self, v: &Vue, place: Option<Place>) {
        let f = self.disposer(Rect::default()).iter().find(|x| x.1 == *v).map(|x| x.0);
        match f {
            Some(f) => {
                if let Some(x) = self.libres.as_mut().and_then(|l| l.iter_mut().find(|x| x.id == f)) {
                    x.reduite = false;
                }
                self.passer_devant(f);
            }
            None if self.libre() => self.inserer(v.clone(), place),
            None => {}
        }
    }

    fn traiter(&mut self, noyau: &mut Noyau, d: Demande) -> Result<(), String> {
        let (f, vue) = match d {
            Demande::Scinder(f, colonnes) => {
                self.scinder(f, colonnes);
                return Ok(());
            }
            Demande::PleinEcran(f) => {
                self.plein = Some(f);
                return Ok(());
            }
            Demande::Fermer(f) => (f, None),
            Demande::Accueil(f) => (f, Some(Vue::Accueil)),
            Demande::Ouvrir(_, m) if self.montree(noyau, &m).is_some() => {
                self.amener(&Vue::Module(noyau.unique(&m).unwrap_or_default()), None);
                return Ok(());
            }
            Demande::Ouvrir(f, m) => {
                let n = noyau.ouvrir(&m)?;
                (f, Some(Vue::Module((m, n))))
            }
        };
        // Ce que la fenêtre montrait se ferme
        if let Some(Vue::Module(c)) = self.vue(f).cloned() {
            let place = self.libres.as_ref().and_then(|l| l.iter().find(|x| x.id == f)).map(|x| x.place);
            noyau.fermer_fenetre(&c, place)?;
        }
        match vue {
            Some(v) => {
                // Rouvert depuis l'Accueil, il retrouve la place qu'il avait
                let connue = if let Vue::Module(c) = &v { noyau.place(c) } else { None };
                if let Some(x) = self.libres.as_mut().and_then(|l| l.iter_mut().find(|x| x.id == f && x.vue == Vue::Accueil)) {
                    x.place = connue.unwrap_or(x.place);
                }
                if let Some(place) = self.vue(f) {
                    *place = v;
                }
            }
            None => self.retirer(f),
        }
        Ok(())
    }

    /// Toute l'image des fenêtres dans l'espace `r`. `etape` : ce que fait l'atelier. Vrai si
    /// l'on demande de compiler et charger les modules.
    pub fn montrer(&mut self, cx: &mut Cx, scrolls: &mut Scrolls, noyau: &mut Noyau, r: Rect, etape: Option<&str>) -> bool {
        self.rect = r;
        noyau.commencer_image();
        self.suivre(noyau);
        let toutes = self.disposer(Rect::default());
        // Le plein écran ne survit pas à son module : en panne, sa fenêtre retrouve sa barre
        if self.plein.is_some_and(|f| !toutes.iter().any(|x| x.0 == f && matches!(&x.1, Vue::Module(c) if noyau.en_marche(c)))) {
            self.quitter_plein();
            crate::android::reveiller();
        }
        let barre = (BARRE * cx.commande()).round();
        let besoin = |c: &Cle| Some(noyau.minimum(c)).filter(|m| m.0 > 0.0 || m.1 > 0.0).map(|m| (m.0 * cx.dp, m.1 * cx.dp + barre));
        self.besoins = toutes.iter().filter_map(|(f, v, _)| if let Vue::Module(c) = v { Some((*f, besoin(c)?)) } else { None }).collect();
        self.disposition(cx, noyau);
        // Un menu ou une question répond pour la fenêtre qui l'a ouvert, où qu'il se pose
        for (x, y) in cx.ui.appuis().iter().filter(|_| !cx.ui.dessus.ouvert()) {
            self.touchee = self.placees.iter().rev().find(|p| p.cadre.contains(*x, *y)).map(|p| p.id);
        }
        let montree = if self.plein() { 2 } else { 1 };
        let cachees = self.cachees();
        noyau.dire_vues(|c| if self.placees.iter().zip(&cachees).any(|(p, cachee)| !cachee && matches!(&p.vue, Vue::Module(m) if m == c)) { montree } else { 0 });
        let (mut compiler, mut demande) = (false, None);
        for p in self.placees.clone().into_iter().zip(&cachees).filter(|(_, cachee)| !**cachee).map(|(p, _)| p) {
            let debut = Instant::now();
            noyau.repris = false;
            // En Free flow, tout le dessin de la fenêtre est restreint à son cadre
            self.habiller(cx, &p, noyau);
            if self.libre() && !self.plein() {
                cx.ui.socle = Some(p.cadre);
                cx.clip(None);
            }
            cx.dl.rrect(p.contenu, 0.0, cx.couleurs().surface);
            let etat = match &p.vue {
                Vue::Accueil => {
                    let modeles = noyau.modeles();
                    if let Some(m) = accueil(cx, scrolls, &p, &modeles, etape) {
                        demande = Some(Demande::Ouvrir(p.id, m));
                    }
                    format!("{} module{}", modeles.len(), if modeles.len() > 1 { "s" } else { "" })
                }
                Vue::Module(c) => {
                    compiler |= noyau.dessiner(cx, scrolls, c, p.contenu, etape);
                    noyau.titre(c).etat
                }
            };
            if p.etat.h > 0.0 {
                cx.clip(Some(p.etat));
                let pale = cx.couleurs().pale;
                cx.mono_at(p.etat.x + 4.0 * cx.dp, p.etat.cy(), &etat, 12.0, pale);
            }
            cx.ui.socle = None;
            cx.clip(None);
            if mesure::active() {
                let nom = if let Vue::Module(c) = &p.vue { format!("{} {}", c.0, c.1) } else { "Accueil".into() };
                mesure::fenetre(&nom, debut.elapsed(), !noyau.repris);
            }
        }
        self.ecouter_plein(cx, noyau);
        self.ecouter_fichiers(cx, noyau);
        self.ecouter_compilations(cx, noyau);
        let mut demande = self.menu(cx, noyau).or(demande);
        // Fermer perdrait un travail : demander d'abord
        let perdrait = |f: &mut Fenetres, d: &Demande| d.ferme().filter(|_| !matches!(d, Demande::Ouvrir(_, m) if f.montree(noyau, m).is_some())).and_then(|x| f.vue(x).cloned()).is_some_and(|v| matches!(&v, Vue::Module(c) if noyau.non_enregistre(c)));
        if demande.as_ref().is_some_and(|d| perdrait(self, d)) {
            self.confirmer = demande.take();
        }
        let demande = self.confirmation(cx, noyau).or(demande);
        if let Some(d) = demande {
            if let Err(e) = self.traiter(noyau, d) {
                crate::android::log(&format!("fenêtres : {e}"));
            }
            crate::android::reveiller();
        }
        compiler
    }

    /// Ce module répond-il à une touche dans sa fenêtre ? Rend cette fenêtre.
    fn repond(&self, cx: &Cx, c: &Cle) -> Option<FenetreId> {
        let f = self.placees.iter().find(|p| matches!(&p.vue, Vue::Module(m) if m == c)).map(|p| p.id)?;
        (self.touchee == Some(f) && (cx.ui.agite() || cx.ui.dessus.repondu())).then_some(f)
    }

    /// Les fichiers que les modules demandent d'ouvrir, en réponse à une touche dans leur fenêtre :
    /// un module ne couvre pas l'écran de fenêtres sans qu'on l'ait voulu.
    fn ecouter_fichiers(&mut self, cx: &Cx, noyau: &mut Noyau) {
        for (c, chemin, module) in noyau.demandes_ouvrir() {
            if self.repond(cx, &c).is_none() {
                continue;
            }
            match noyau.ouvrir_fichier(&module, &chemin) {
                Ok((ouvreur, deja)) => {
                    // Le plein écran la cacherait
                    self.quitter_plein();
                    // Une fenêtre neuve trouve sa place toute seule (`suivre`)
                    if deja {
                        let place = noyau.place(&ouvreur);
                        self.amener(&Vue::Module(ouvreur), place);
                    }
                }
                Err(e) => crate::android::log(&format!("ouvrir {chemin} : {e}")),
            }
            crate::android::reveiller();
        }
    }

    /// Les modules à compiler, en réponse à une touche, comme pour les fichiers.
    fn ecouter_compilations(&self, cx: &Cx, noyau: &mut Noyau) {
        for (c, nom) in noyau.demandes_compiler() {
            if self.repond(cx, &c).is_some() {
                noyau.demander_compilation(nom);
                crate::android::reveiller();
            }
        }
    }

    /// Ce que les modules demandent du plein écran. Le prendre doit répondre à une touche dans leur
    /// fenêtre : un module qui le redemanderait sans cesse empêcherait d'en sortir.
    fn ecouter_plein(&mut self, cx: &Cx, noyau: &Noyau) {
        for (c, prendre) in noyau.demandes_plein() {
            let Some(f) = self.placees.iter().find(|p| matches!(&p.vue, Vue::Module(m) if *m == c)).map(|p| p.id) else { continue };
            if prendre && self.plein.is_none() && self.repond(cx, &c).is_some() {
                self.plein = Some(f);
                crate::android::reveiller();
            } else if !prendre && self.plein == Some(f) {
                self.quitter_plein();
                crate::android::reveiller();
            }
        }
    }

    /// Pour chaque fenêtre placée : une autre, devant, la couvre entièrement. Rien n'en est
    /// dessiné, comme si elle était réduite.
    fn cachees(&self) -> Vec<bool> {
        let couvre = |a: &Rect, b: &Rect| a.x <= b.x && a.y <= b.y && a.right() >= b.right() && a.bottom() >= b.bottom();
        self.placees.iter().enumerate().map(|(i, p)| self.placees[i + 1..].iter().any(|q| couvre(&q.cadre, &p.cadre))).collect()
    }

    /// La question posée avant de perdre un travail. Rend la demande qui attendait, si l'on
    /// confirme.
    fn confirmation(&mut self, cx: &mut Cx, noyau: &Noyau) -> Option<Demande> {
        let attente = self.confirmer.clone()?;
        let vue = attente.ferme().and_then(|f| self.vue(f).cloned());
        let Some(Vue::Module(c)) = vue else {
            self.confirmer = None;
            return None;
        };
        let texte = format!("« {} » a un travail non enregistré. Fermer sa fenêtre le perdrait.", noyau.titre(&c).nom);
        let oui = crate::dessus::question(cx, self.rect, &texte, "Fermer", &mut Vec::new())?;
        self.confirmer = None;
        crate::android::reveiller();
        oui.then_some(attente)
    }

    /// Une fenêtre dans son cadre. `bord` : la séparation à droite, en Full flow.
    fn placer(cx: &mut Cx, id: FenetreId, vue: Vue, c: Rect, bord: f32, noyau: &Noyau) -> Placee {
        let d = cx.dp;
        let bh = (BARRE * cx.commande()).round().min(c.h / 2.0);
        let b = Rect::new(c.x, c.bottom() - bh, (c.w - bord).max(0.0), bh);
        let tw = cx.measure(&vue.nom(noyau), 14.0);
        let poignee = Rect::new((b.right() - bh).max(b.x), b.y, bh.min(b.w), bh);
        let titre = Rect::new(b.x, b.y, (24.0 * d + (bh * 0.6).round() + tw).min(poignee.x - b.x), bh);
        let etat = Rect::new(titre.right(), b.y, (poignee.x - titre.right()).max(0.0), bh);
        Placee { id, vue, cadre: c, contenu: Rect::new(c.x, c.y, b.w, c.h - bh), barre: b, titre, etat, poignee }
    }

    /// Place les fenêtres et suit les gestes ; en Full flow, dessine aussi leurs barres.
    fn disposition(&mut self, cx: &mut Cx, noyau: &Noyau) {
        let (r, d, col) = (self.rect, cx.dp, cx.couleurs());
        let tenu = |t: Prise, k: Id| t.filter(|t| cx.ui.pressed(sub_id(k, t.0 as usize)));
        self.deplace = tenu(self.deplace, DEPLACER);
        self.tirage = tenu(self.tirage, POIGNEE);
        // Tout l'écran pour une seule, sans barre ; les autres ne sont pas placées
        if let Some((id, vue, _)) = self.plein.and_then(|f| self.disposer(Rect::default()).into_iter().find(|x| x.0 == f)) {
            cx.ui.region_add(sub_id(FOND, id as usize), r, Sense::Sink);
            let b = Rect::new(r.x, r.bottom(), r.w, 0.0);
            self.placees = vec![Placee { id, vue, cadre: r, contenu: r, barre: b, titre: b, etat: b, poignee: b }];
            self.menu = None;
            return;
        }
        if self.libre() {
            // Une fenêtre touchée passe devant, sauf à travers le menu ouvert
            let appuis = if self.menu.is_none() && self.confirmer.is_none() && !self.couverte { cx.ui.appuis().to_vec() } else { Vec::new() };
            for (x, y) in appuis {
                let l = self.libres.as_ref().unwrap();
                if let Some(f) = l.iter().rev().find(|f| !f.reduite && self.cadre(f, r).contains(x, y)).map(|f| f.id) {
                    self.passer_devant(f);
                }
            }
            // Le bureau, puis les fenêtres qui se montrent
            cx.dl.rrect(r, 0.0, col.puce);
            cx.ui.region_add(FOND, r, Sense::Sink);
            let l = self.libres.as_ref().unwrap();
            self.placees = l.iter().filter(|f| !f.reduite).map(|f| Fenetres::placer(cx, f.id, f.vue.clone(), self.cadre(f, r), 0.0, noyau)).collect();
            return;
        }
        let fil = d.max(1.0);
        self.placees.clear();
        if self.racine.is_none() {
            // Le même bureau qu'en Free flow
            cx.dl.rrect(r, 0.0, col.puce);
            cx.ui.region_add(FOND, r, Sense::Sink);
        }
        for (id, vue, c) in self.disposer(r) {
            let bord = if c.right() < r.right() - 0.5 { fil } else { 0.0 };
            let p = Fenetres::placer(cx, id, vue, c, bord, noyau);
            // Un doigt posé entre deux éléments n'atteint pas ce qui est derrière
            cx.ui.region_add(sub_id(FOND, id as usize), c, Sense::Sink);
            if bord > 0.0 {
                cx.dl.rrect(Rect::new(c.right() - bord, c.y, bord, c.h), 0.0, col.ligne);
            }
            self.barre(cx, &p, noyau);
            let (px, pl) = self.racine.as_ref().and_then(|n| n.prises(id)).unwrap_or((false, false));
            let pk = sub_id(POIGNEE, id as usize);
            if px || pl {
                if let Some(g) = cx.ui.drag(pk, p.poignee) {
                    let (_, ox, oy) = *self.tirage.get_or_insert((id, c.right() - g.x, c.bottom() - g.y));
                    if let Some(n) = self.racine.as_mut().filter(|_| g.moved && self.tirage.is_some_and(|t| t.0 == id)) {
                        n.tirer(r, id, (g.x + ox, g.y + oy), p.barre.h + 16.0 * d, &self.besoins, &mut (!px, !pl));
                    }
                }
            }
            poignee(cx, &p, (px, pl), cx.ui.pressed(pk));
            self.placees.push(p);
        }
    }

    /// En Free flow, juste avant le contenu : l'ombre, le fond qui garde les doigts, la barre
    /// qu'on tire et la poignée. Ne fait rien en Full flow.
    fn habiller(&mut self, cx: &mut Cx, p: &Placee, noyau: &Noyau) {
        if !self.libre() || self.plein() {
            return;
        }
        let (d, col, c, r) = (cx.dp, cx.couleurs(), p.cadre, self.rect);
        cx.dl.shadow(Rect::new(c.x, c.y + 3.0 * d, c.w, c.h), 14.0 * d, 14.0 * d, col.ombre);
        cx.dl.rrect(Rect::new(c.x - d, c.y - d, c.w + 2.0 * d, c.h + 2.0 * d), 0.0, col.ligne);
        cx.ui.region_add(sub_id(FOND, p.id as usize), c, Sense::Sink);
        // Tirer la barre déplace la fenêtre, sans la perdre hors de l'espace
        if let Some(g) = cx.ui.drag(sub_id(DEPLACER, p.id as usize), p.barre) {
            let (_, ox, oy) = *self.deplace.get_or_insert((p.id, g.x - c.x, g.y - c.y));
            if g.moved && self.deplace.is_some_and(|t| t.0 == p.id) {
                let garde = (80.0 * d).min(c.w);
                let x = (g.x - ox).clamp(r.x - c.w + garde, (r.right() - garde).max(r.x - c.w + garde));
                let y = (g.y - oy).clamp(r.y, (r.bottom() - c.h).max(r.y));
                self.placer_libre(p.id, Rect::new(x, y, c.w, c.h));
            }
        }
        self.barre(cx, p, noyau);
        let pk = sub_id(POIGNEE, p.id as usize);
        if let Some(g) = cx.ui.drag(pk, p.poignee) {
            let (_, ox, oy) = *self.tirage.get_or_insert((p.id, c.right() - g.x, c.bottom() - g.y));
            if g.moved && self.tirage.is_some_and(|t| t.0 == p.id) {
                let (l, h) = besoin(&self.besoins, p.id);
                let (mini_w, mini_h) = ((160.0 * d).max(l).min(r.w), (3.0 * p.barre.h).max(h).min(r.h));
                let w = (g.x + ox - c.x).clamp(mini_w, (r.right() - c.x).max(mini_w));
                let h = (g.y + oy - c.y).clamp(mini_h, (r.bottom() - c.y).max(mini_h));
                self.placer_libre(p.id, Rect::new(c.x, c.y, w, h));
            }
        }
        poignee(cx, p, (true, true), cx.ui.pressed(pk));
    }

    /// La barre : son fond, l'icône et le titre, qui ouvrent le menu.
    fn barre(&mut self, cx: &mut Cx, p: &Placee, noyau: &Noyau) {
        let (d, col, b, titre) = (cx.dp, cx.couleurs(), p.barre, p.titre);
        cx.dl.rrect(b, 0.0, col.surface);
        cx.dl.rrect(Rect::new(b.x, b.y, b.w, d.max(1.0)), 0.0, col.ligne);
        let k = sub_id(TITRE, p.id as usize);
        if cx.ui.click(k, titre, None) {
            self.menu = if self.menu == Some(p.id) { None } else { Some(p.id) };
        }
        if self.menu == Some(p.id) || cx.ui.pressed(k) {
            cx.dl.rrect(titre.inset(3.0 * d), cx.theme.rayon(titre.h - 6.0 * d), col.puce);
        }
        let ic = (b.h * 0.6).round();
        cx.clip(Some(titre));
        cx.icon(Rect::new(b.x + 8.0 * d, b.cy() - ic / 2.0, ic, ic), p.vue.icone(), col.accent);
        cx.text_at(b.x + 14.0 * d + ic, b.cy(), &p.vue.nom(noyau), 14.0, col.accent);
        cx.clip(None);
    }

    fn passer_devant(&mut self, f: FenetreId) {
        if let Some(l) = &mut self.libres {
            if let Some(i) = l.iter().position(|x| x.id == f) {
                let x = l.remove(i);
                l.push(x);
            }
        }
    }

    fn placer_libre(&mut self, f: FenetreId, c: Rect) {
        let r = self.rect;
        if let Some(x) = self.libres.as_mut().and_then(|l| l.iter_mut().find(|x| x.id == f)).filter(|_| r.w > 0.0 && r.h > 0.0) {
            x.place = [(c.x - r.x) / r.w, (c.y - r.y) / r.h, c.w / r.w, c.h / r.h];
        }
    }

    /// La barre des tâches du Free flow : une icône par module, dans l'ordre d'ouverture, et un
    /// segment par fenêtre (`teinte`). La toucher montre la fenêtre et la passe devant, ou réduit
    /// celle de devant ; s'il y en a plusieurs, une liste demande laquelle.
    pub fn taches(&mut self, cx: &mut Cx, noyau: &Noyau, r: Rect) {
        let Some(libres) = &self.libres else { return };
        // La maison de la barre tient déjà lieu d'icône à l'Accueil
        let maison = self.maison().map(|x| x.id);
        let mut l: Vec<&Flottante> = libres.iter().filter(|x| Some(x.id) != maison).collect();
        if l.is_empty() || r.w < r.h * 0.6 {
            return;
        }
        l.sort_by_key(|f| f.id);
        let mut groupes: Vec<(Icon, Vec<&Flottante>)> = Vec::new();
        for f in l {
            let i = f.vue.icone();
            match groupes.iter_mut().find(|g| g.0 == i) {
                Some(g) => g.1.push(f),
                None => groupes.push((i, vec![f])),
            }
        }
        let (d, col, devant) = (cx.dp, cx.couleurs(), self.devant());
        let w = (r.w / groupes.len() as f32).clamp(r.h * 0.6, r.h);
        let mut touchee = None;
        for (i, (icone, g)) in groupes.iter().enumerate() {
            let case = Rect::new(r.x + i as f32 * w, r.y, w, r.h);
            if case.right() > r.right() + 0.5 {
                break;
            }
            let k = sub_id(TACHES, if let Icon::Module(m) = icone { *m as usize } else { 0 });
            let choisi = g.iter().position(|f| Some(f.id) == devant).unwrap_or(usize::MAX);
            if cx.ui.click(k, case, None) {
                // Une autre liste ouverte se referme
                cx.ui.dessus.derouler(Some(k).filter(|_| g.len() > 1));
                crate::android::reveiller();
                if let [f] = g[..] {
                    touchee = Some(f.id);
                }
            }
            let ouvert = g.len() > 1 && cx.ui.dessus.deplie(k);
            if ouvert {
                let titres = g.iter().map(|f| f.vue.titre(noyau));
                let (noms, details) = titres.map(|t| (t.nom, t.etat)).unzip();
                cx.ui.dessus.demander(Dessus::Menu { id: k, ancre: case, noms, icones: Vec::new(), details, choisi });
            }
            touchee = cx.ui.dessus.reponse(k).and_then(|i| g.get(i)).map(|f| f.id).or(touchee);
            if ouvert || cx.ui.pressed(k) {
                cx.dl.rrect(case.inset(3.0 * d), cx.theme.rayon(case.h - 6.0 * d), col.puce);
            }
            let teintes: Vec<Color> = g.iter().map(|f| teinte(f, devant, &col)).collect();
            // L'icône prend celle de la plus visible
            let vive = [col.accent, col.texte].into_iter().find(|c| teintes.contains(c)).unwrap_or(col.pale);
            let ic = (r.h * 0.5).min(w * 0.7);
            cx.icon(Rect::new(case.cx() - ic / 2.0, case.cy() - ic / 2.0, ic, ic), *icone, vive);
            souligner(cx, case, &teintes);
        }
        if let Some(f) = touchee {
            crate::android::reveiller();
            self.basculer(f);
        }
    }

    /// Le menu ouvert, par-dessus les fenêtres : l'Accueil et les modules, les partages, la
    /// fermeture.
    fn menu(&mut self, cx: &mut Cx, noyau: &Noyau) -> Option<Demande> {
        let f = self.menu?;
        let Some(p) = self.placees.iter().find(|p| p.id == f).cloned() else {
            self.menu = None;
            return None;
        };
        // Toucher hors du menu le referme
        if cx.ui.click(sub_id(MENU, 0), self.rect, None) {
            self.menu = None;
            return None;
        }
        let modeles = noyau.modeles();
        let (d, col) = (cx.dp, cx.couleurs());
        let lh = (MENU_LIGNE * cx.commande()).round();
        let plein = matches!(&p.vue, Vue::Module(c) if noyau.en_marche(c));
        let fixes = 2 + plein as usize;
        // Trop haute pour la place, la liste défile ; les partages et la fermeture restent
        let place = (p.barre.y - 2.0 * d - self.rect.y).max(lh * (fixes + 1) as f32 + 8.0 * d);
        let liste_h = (lh * (modeles.len() + 1) as f32).min(place - lh * fixes as f32 - 8.0 * d);
        let (w, h) = ((MENU_LARGE * d * cx.theme.texte).min(self.rect.w), liste_h + lh * fixes as f32 + 8.0 * d);
        let x = (p.titre.x + 4.0 * d).min(self.rect.right() - w).max(self.rect.x);
        let m = Rect::new(x, (p.barre.y - h - 2.0 * d).max(self.rect.y), w, h);
        cx.ui.region_add(sub_id(MENU, 1), m, Sense::Sink);
        cx.dl.shadow(Rect::new(m.x, m.y + 2.0 * d, m.w, m.h), 10.0 * d, 10.0 * d, col.ombre);
        // Un liseré : sans ombre visible, le menu se confondrait avec la fenêtre
        cx.dl.rrect(Rect::new(m.x - d, m.y - d, m.w + 2.0 * d, m.h + 2.0 * d), 11.0 * d, col.ligne);
        cx.dl.rrect(m, 10.0 * d, col.surface);
        let ic = (lh * 0.5).round();
        let (gauche, large) = (m.x + 4.0 * d, m.w - 8.0 * d);
        let mut choix = None;

        let liste = Rect::new(m.x, m.y + 4.0 * d, m.w, liste_h);
        let defile = sub_id(MENU, 2);
        cx.ui.region_add(defile, liste, Sense::Scroll);
        let trop = (lh * (modeles.len() + 1) as f32 - liste_h).max(0.0);
        self.menu_defile = (self.menu_defile - cx.ui.take_scroll(defile)).clamp(0.0, trop);
        cx.clip(Some(liste));
        let lignes = std::iter::once((Vue::Accueil, "Accueil".to_string())).chain(modeles.into_iter().map(|m| (Vue::Module((m.nom, 0)), m.titre)));
        for (i, (vue, nom)) in lignes.enumerate() {
            let l = Rect::new(gauche, liste.y + i as f32 * lh - self.menu_defile, large, lh);
            let k = sub_id(LIGNE_MENU, 10 + i);
            let actuelle = match (&vue, &p.vue) {
                (Vue::Module(a), Vue::Module(b)) => a.0 == b.0,
                (a, b) => a == b,
            };
            if cx.ui.click(k, l, Some(defile)) {
                self.menu = None;
                choix = match vue.clone() {
                    _ if actuelle => None,
                    Vue::Accueil => Some(Demande::Accueil(f)),
                    Vue::Module((m, _)) => Some(Demande::Ouvrir(f, m)),
                };
            }
            if cx.ui.pressed(k) {
                cx.dl.rrect(l, 8.0 * d, col.puce);
            }
            cx.icon(Rect::new(l.x + 10.0 * d, l.cy() - ic / 2.0, ic, ic), vue.icone(), if actuelle { col.accent } else { col.pale });
            cx.text_at(l.x + 18.0 * d + ic, l.cy(), &nom, 15.0, if actuelle { col.accent } else { col.texte });
        }
        cx.clip(None);

        // Deux moitiés : côte à côte, ou l'une sur l'autre
        let l = Rect::new(gauche, liste.bottom(), large, lh);
        cx.dl.rrect(Rect::new(l.x + 8.0 * d, l.y, l.w - 16.0 * d, d.max(1.0)), 0.0, col.ligne);
        for (i, icone) in [Icon::ScinderColonnes, Icon::ScinderLignes].into_iter().enumerate() {
            let q = Rect::new(l.x + i as f32 * l.w / 2.0, l.y, l.w / 2.0, l.h).inset(2.0 * d);
            let k = sub_id(LIGNE_MENU, i);
            if cx.ui.click(k, q, None) {
                self.menu = None;
                choix = Some(Demande::Scinder(f, i == 0));
            }
            if cx.ui.pressed(k) {
                cx.dl.rrect(q, 8.0 * d, col.puce);
            }
            cx.icon(Rect::new(q.cx() - ic / 2.0, q.cy() - ic / 2.0, ic, ic), icone, col.texte);
        }
        let mut bas = l.bottom();
        if plein {
            let l = Rect::new(gauche, bas, large, lh);
            bas = l.bottom();
            let k = sub_id(LIGNE_MENU, 3);
            if cx.ui.click(k, l, None) {
                self.menu = None;
                choix = Some(Demande::PleinEcran(f));
            }
            if cx.ui.pressed(k) {
                cx.dl.rrect(l, 8.0 * d, col.puce);
            }
            cx.dl.rrect(Rect::new(l.x + 8.0 * d, l.y, l.w - 16.0 * d, d.max(1.0)), 0.0, col.ligne);
            cx.icon(Rect::new(l.x + 10.0 * d, l.cy() - ic / 2.0, ic, ic), Icon::PleinEcran, col.texte);
            cx.text_at(l.x + 18.0 * d + ic, l.cy(), "Plein écran", 15.0, col.texte);
        }
        let l = Rect::new(gauche, bas, large, lh);
        let k = sub_id(LIGNE_MENU, 2);
        if cx.ui.click(k, l, None) {
            self.menu = None;
            choix = Some(Demande::Fermer(f));
        }
        if cx.ui.pressed(k) {
            cx.dl.rrect(l, 8.0 * d, col.puce);
        }
        cx.dl.rrect(Rect::new(l.x + 8.0 * d, l.y, l.w - 16.0 * d, d.max(1.0)), 0.0, col.ligne);
        cx.icon(Rect::new(l.x + 10.0 * d, l.cy() - ic / 2.0, ic, ic).inset(ic * 0.1), Icon::Close, col.pale);
        cx.text_at(l.x + 18.0 * d + ic, l.cy(), "Fermer la fenêtre", 15.0, col.pale);
        if self.menu.is_none() {
            self.menu_defile = 0.0;
        }
        choix
    }
}

/// La poignée : un point, et un tiret le long de chaque bord qu'elle déplace.
fn poignee(cx: &mut Cx, p: &Placee, (droit, bas): (bool, bool), appuyee: bool) {
    let (d, col) = (cx.dp, cx.couleurs());
    let [r, g, b, _] = col.pale;
    let couleur = if appuyee { col.accent } else if droit || bas { col.texte } else { [r, g, b, 110] };
    let (q, t, rd) = (p.poignee.inset(p.barre.h * 0.22), 2.0 * d, 2.6 * d);
    cx.dl.rrect(Rect::new(q.cx() - rd, q.cy() - rd, 2.0 * rd, 2.0 * rd), rd, couleur);
    if droit {
        cx.dl.line([q.right(), q.y], [q.right(), q.bottom()], t, couleur);
    }
    if bas {
        cx.dl.line([q.x, q.bottom()], [q.right(), q.bottom()], t, couleur);
    }
}

/// Le bouton qui lance l'atelier, ou ce qu'il est en train de faire.
pub fn bouton_atelier(cx: &mut Cx, b: &mut crate::widgets::Body, k: Id, etape: Option<&str>) -> bool {
    let libelle = etape.map_or("Compiler et charger".to_string(), |e| format!("En cours : {e}…"));
    cx.button(b, k, &libelle) && etape.is_none()
}

/// La couleur d'une fenêtre dans la barre : devant, derrière, ou réduite.
fn teinte(f: &Flottante, devant: Option<FenetreId>, col: &Couleurs) -> Color {
    if Some(f.id) == devant {
        col.accent
    } else if f.reduite {
        col.pale
    } else {
        col.texte
    }
}

/// Un segment par fenêtre, sous l'icône. Au-delà de `SEGMENTS`, les autres ne se voient pas, sauf
/// celle de devant, qui prend la dernière place.
fn souligner(cx: &mut Cx, case: Rect, teintes: &[Color]) {
    let (d, n, accent) = (cx.dp, teintes.len().min(SEGMENTS), cx.couleurs().accent);
    let (ecart, seul) = (3.0 * d, (case.w * 0.4).round());
    let w = seul.min((case.w * 0.76 - ecart * (n as f32 - 1.0)) / n.max(1) as f32).max(d);
    let mut x = case.cx() - (w * n as f32 + ecart * (n as f32 - 1.0)) / 2.0;
    for (i, t) in teintes[..n].iter().enumerate() {
        let t = if i + 1 == n && teintes[n..].contains(&accent) { accent } else { *t };
        cx.dl.rrect(Rect::new(x, case.bottom() - 6.0 * d, w, 2.5 * d), 1.25 * d, t);
        x += w + ecart;
    }
}

/// L'Accueil : les modules chargés, en cartes. Rend celui qu'on ouvre dans cette fenêtre.
fn accueil(cx: &mut Cx, scrolls: &mut Scrolls, p: &Placee, modeles: &[Modele], etape: Option<&str>) -> Option<String> {
    let (d, col) = (cx.dp, cx.couleurs());
    let base = sub_id(ACCUEIL, p.id as usize);
    let mut b = cx.body(base, p.contenu, scrolls);
    let vue = b.rect();
    let haut = (40.0 * d * cx.theme.texte).round();
    cx.text_at(b.x, b.y + haut / 2.0, "Modules", 20.0, col.texte);
    b.y += haut + cx.ecart();
    if modeles.is_empty() {
        let dit = etape.map_or("Aucun module n'est chargé. Dans le panneau Modules, touchez « Compiler et charger ».".to_string(), |e| format!("En cours : {e}…"));
        cx.paragraph(&mut b, &dit);
    }
    let ecart = cx.ecart().max(8.0 * d);
    let colonnes = (((b.w + ecart) / (CARTE_LARGE * d + ecart)).floor() as usize).clamp(1, modeles.len().max(1));
    let large = (b.w - ecart * (colonnes - 1) as f32) / colonnes as f32;
    let haute = (CARTE_HAUTE * d * cx.theme.texte).round();
    let mut choisi = None;
    for (i, m) in modeles.iter().enumerate() {
        let c = Rect::new(b.x + (i % colonnes) as f32 * (large + ecart), b.y + (i / colonnes) as f32 * (haute + ecart), large, haute);
        let k = sub_id(base, 10 + i);
        if cx.ui.click(k, c, Some(b.id())) {
            choisi = Some(m.nom.clone());
        }
        let appui = cx.ui.pressed(k);
        let rayon = cx.theme.rayon(c.h).min(16.0 * d);
        cx.dl.rrect(c, rayon, if appui { col.accent } else { col.ligne });
        cx.dl.rrect(c.inset(d.max(1.0)), rayon, if appui { col.puce } else { col.fond });
        let pad = cx.pad().max(10.0 * d);
        let ic = (c.h - 2.0 * pad).clamp(24.0 * d, 56.0 * d);
        cx.icon(Rect::new(c.x + pad, c.cy() - ic / 2.0, ic, ic), Icon::Module(id(&m.nom)), col.accent);
        let x = c.x + 2.0 * pad + ic;
        let w = (c.right() - pad - x).max(0.0);
        cx.clip(Some(Rect::new(x, c.y, w, c.h).intersect(&vue)));
        let t = cx.theme.texte;
        // Ce qu'il fait, sur deux lignes au plus
        let px = cx.px(13.0);
        let mut lignes = cx.text.wrap(&m.legende, px, w);
        if lignes.len() > 2 {
            let suite = lignes.split_off(1).join(" ");
            lignes.push(cx.abreger(&suite, 13.0, w));
        }
        let pas = 18.0 * d * t;
        let y = c.cy() - (if lignes.is_empty() { 0.0 } else { 5.0 * d * t } + pas * lignes.len() as f32) / 2.0;
        let ouvert = cx.measure(&m.ouvert, 13.0);
        let titre = cx.abreger(&m.titre, 17.0, w - ouvert - if ouvert > 0.0 { 8.0 * d } else { 0.0 });
        cx.text_at(x, y, &titre, 17.0, col.texte);
        cx.text_at(x + w - ouvert, y, &m.ouvert, 13.0, col.pale);
        for (i, l) in lignes.iter().enumerate() {
            cx.text_at(x, y + 5.0 * d * t + pas * (i + 1) as f32, l, 13.0, col.pale);
        }
        cx.clip(Some(vue));
    }
    b.y += modeles.len().div_ceil(colonnes) as f32 * (haute + ecart);
    cx.body_end(b, scrolls);
    choisi
}

#[cfg(test)]
mod tests {
    use super::*;

    const R: Rect = Rect::new(0., 0., 1000., 800.);

    fn v(n: u32) -> Vue {
        Vue::Module(("m".into(), n))
    }
    fn deux() -> Fenetres {
        let mut f = Fenetres { rect: R, ..Fenetres::default() };
        f.inserer(v(1), None);
        f
    }

    #[test]
    fn la_disposition_se_relit() {
        for t in ["F1:accueil", "C0.4000(F3:jeu-2.1,L0.5000(F2:accueil,F1:a_b.12))", "libre(F1:accueil 0.0500 0.0500 0.5000 0.6000;F4:jeu.1 0.1000 0.2000 0.3000 0.4000 reduite)", "vide", "libre()"] {
            assert_eq!(Fenetres::lire(t).unwrap().ecrire(), t);
        }
        for t in ["", "F1", "F1:jeu", "C0.5(F1:accueil)", "C0.5(F1:accueil,F2:accueil", "F1:accueil)", "libre(;)", "libre(F1:accueil 0 0 1)", "Cx(F1:accueil,F2:accueil)", "C0.5(F1:accueil,F1:jeu.1)", "C0.5(F1:jeu.1,F2:jeu.1)"] {
            assert!(Fenetres::lire(t).is_none(), "{t}");
        }
    }

    #[test]
    fn une_fenetre_s_insere_se_tire_et_se_ferme() {
        let mut f = deux();
        assert_eq!(f.ecrire(), "C0.5000(F2:m.1,F1:accueil)");
        f.scinder(2, false);
        assert_eq!(f.racine.as_ref().unwrap().prises(2), Some((true, true)));
        f.racine.as_mut().unwrap().tirer(R, 2, (300., 600.), 40., &[], &mut (false, false));
        assert_eq!(f.ecrire(), "C0.3000(L0.7500(F2:m.1,F3:accueil),F1:accueil)");
        f.retirer(2);
        f.retirer(1);
        assert_eq!(f.ecrire(), "F3:accueil");
    }

    #[test]
    fn le_bureau_peut_rester_vide() {
        let mut f = Fenetres { rect: R, ..Fenetres::default() };
        f.retirer(1);
        assert_eq!(f.ecrire(), "vide");
        f.mettre_libre(true);
        assert_eq!(f.ecrire(), "libre()");
        f.mettre_libre(false);
        assert_eq!(f.ecrire(), "vide");
        f.accueil();
        f.accueil();
        assert_eq!(f.ecrire(), "F2:accueil");
    }

    #[test]
    fn la_maison_montre_puis_reduit_l_accueil() {
        let mut f = deux();
        f.mettre_libre(true);
        f.passer_devant(2);
        f.accueil();
        assert_eq!(f.devant(), Some(1));
        f.accueil();
        assert!(f.devant() == Some(2) && f.maison().unwrap().reduite);
        f.accueil();
        assert_eq!(f.devant(), Some(1));
    }

    #[test]
    fn chaque_fenetre_recoit_sa_taille_minimale() {
        let mut f = deux();
        f.besoins = vec![(1, (700., 0.))];
        assert_eq!(f.disposer(R)[0].2.w, 300.);
        // Pas assez de place pour les deux : à proportion
        f.besoins = vec![(1, (900., 0.)), (2, (600., 0.))];
        assert_eq!(f.disposer(R)[0].2.w, 400.);
        assert_eq!(f.ecrire(), "C0.5000(F2:m.1,F1:accueil)");
        f.besoins.clear();
        f.mettre_libre(true);
        f.besoins = vec![(1, (600., 0.))];
        assert_eq!(f.disposer(R)[1].2, Rect::new(400., 0., 600., 800.));
    }

    #[test]
    fn retour_sort_du_plein_ecran() {
        let mut f = deux();
        assert!(!f.prendre_plein(&("m".into(), 9)) && f.prendre_plein(&("m".into(), 1)));
        // Jamais écrit : au lancement, la disposition d'avant
        assert_eq!(f.ecrire(), "C0.5000(F2:m.1,F1:accueil)");
        assert!(!f.refermer() && f.quitter_plein() && !f.plein() && !f.quitter_plein());
    }

    #[test]
    fn les_deux_modes_gardent_les_fenetres() {
        let mut f = deux();
        f.mettre_libre(true);
        assert_eq!(f.disposer(R)[0].2, Rect::new(0., 0., 500., 800.));
        f.inserer(v(2), None);
        f.passer_devant(2);
        assert_eq!(f.libres.as_ref().unwrap().last().unwrap().id, 2);
        f.mettre_libre(false);
        assert_eq!(f.disposer(R).len(), 3);
    }
}
