//! La pièce du système `reflow.interface` : boutons, textes, curseurs, au style commun
//! (docs/contrat.md, point 3).
//!
//! Le module énumère ses éléments pendant l'appel de `dessiner` ; chacun est dessiné et
//! répond aussitôt. Une surface gardée au-delà, ou prêtée à un autre fil, est ignorée :
//! seule celle en train d'être dessinée, dans ce fil, donne accès à l'écran (`ACTIVE`).

use crate::clavier;
use crate::contrat::{Ecrire, Endroit, TableInterface, TableSurface, Texte, CONTRAT};
use crate::dessus::{self, Dessus};
use crate::draw::Rect;
use crate::potentiometre::{self, Echelle};
use crate::ui::{id, sub_id, Id};
use crate::widgets::{Body, Cx, Icon, Scrolls};
use std::cell::Cell;
use std::ffi::c_void;
use std::panic::{catch_unwind, AssertUnwindSafe};

/// Un élément touchable à l'écran, pour le pilote et les tests.
#[derive(Clone, PartialEq, Debug)]
pub struct Element {
    pub surface: String,
    pub sorte: &'static str,
    pub libelle: String,
    pub rect: Rect,
}

/// La surface en train d'être dessinée.
struct Dessin<'a, 'b> {
    cx: &'a mut Cx<'b>,
    corps: Body,
    base: Id,
    /// Posé par-dessus une surface graphique.
    calque: bool,
    /// Les éléments déjà vus : deux libellés égaux se distinguent par leur rang.
    vus: Vec<Id>,
    elements: Vec<Element>,
    rangee: Option<Rangee>,
    /// Où le prochain texte long doit mettre son curseur.
    aller: Option<(usize, usize)>,
    /// Où l'on en est dans le dernier texte long dessiné.
    endroit: Option<Endroit>,
    panne: Option<String>,
}

/// Des éléments côte à côte : la colonne d'avant, et ce qui est déjà posé.
struct Rangee {
    x: f32,
    w: f32,
    bord: f32,
    y: f32,
    bas: f32,
    parts: Vec<f32>,
    posees: usize,
}

/// L'écart entre deux éléments d'une rangée, en dp.
const ECART: f32 = 12.0;

type Active = (*const TableSurface, *mut Dessin<'static, 'static>);
thread_local!(static ACTIVE: Cell<Active> = const { Cell::new((std::ptr::null(), std::ptr::null_mut())) });

/// Dessine un élément de la surface `s`, à sa place dans la rangée s'il y en a une.
fn avec<R>(s: *const TableSurface, defaut: R, f: impl FnOnce(&mut Dessin) -> R) -> R {
    prise(s, defaut, |d| {
        d.colonne();
        let r = voiler(d, f);
        d.posee();
        r
    })
}

/// Dans un calque, un voile sépare l'élément de l'image.
fn voiler<R>(d: &mut Dessin, f: impl FnOnce(&mut Dessin) -> R) -> R {
    if !d.calque {
        return f(d);
    }
    let (place, y, marge) = (d.cx.dl.reserver(), d.corps.y, 8.0 * d.cx.dp);
    let r = f(d);
    let [a, b, c, _] = d.cx.couleurs().surface;
    d.cx.dl.remplir(place, Rect::new(d.corps.x - marge, y, d.corps.w + 2.0 * marge, d.corps.y - y), [a, b, c, 190]);
    r
}

/// Fait `f` sur la surface `s`, si c'est bien celle qu'on dessine.
fn prise<R>(s: *const TableSurface, defaut: R, f: impl FnOnce(&mut Dessin) -> R) -> R {
    let (active, dessin) = ACTIVE.get();
    if active.is_null() || active != s {
        return defaut;
    }
    // Sûr : `dessiner` attend la fin de l'appel, et aucune de ces fonctions n'appelle le module
    let d = unsafe { &mut *dessin };
    match catch_unwind(AssertUnwindSafe(|| f(d))) {
        Ok(r) => r,
        // Un panic ne doit pas traverser le module
        Err(_) => {
            d.panne.get_or_insert("erreur interne de reflow.interface".into());
            defaut
        }
    }
}

impl Dessin<'_, '_> {
    /// Met la colonne à la place du prochain élément de la rangée.
    fn colonne(&mut self) {
        let Some(r) = &self.rangee else { return };
        let (ecart, dp) = (ECART * self.cx.dp, self.cx.dp);
        let utile = (r.w - ecart * (r.parts.len() - 1) as f32).max(0.0) / r.parts.iter().sum::<f32>();
        let x = r.x + utile * r.parts[..r.posees].iter().sum::<f32>() + ecart * r.posees as f32;
        (self.corps.x, self.corps.w, self.corps.y, self.corps.bord) = (x, utile * r.parts[r.posees], r.y, 4.0 * dp);
        // Un libellé trop long ne passe pas chez le voisin
        let z = self.corps.rect();
        self.cx.clip(Some(Rect::new(x - 5.0 * dp, z.y, self.corps.w + 10.0 * dp, z.h).intersect(&z)));
    }

    /// L'élément est posé ; le dernier ferme la rangée.
    fn posee(&mut self) {
        let Some(r) = &mut self.rangee else { return };
        r.bas = r.bas.max(self.corps.y);
        r.posees += 1;
        if r.posees == r.parts.len() {
            self.finir_rangee();
        }
    }

    fn finir_rangee(&mut self) {
        let Some(r) = self.rangee.take() else { return };
        (self.corps.x, self.corps.w, self.corps.bord, self.corps.y) = (r.x, r.w, r.bord, r.bas);
        self.cx.clip(Some(self.corps.rect()));
    }

    /// L'identifiant d'un élément : sa sorte, son libellé, son rang parmi ses semblables.
    fn id(&mut self, sorte: &'static str, libelle: &str) -> Id {
        let k = sub_id(self.base, sub_id(id(sorte), id(libelle) as usize) as usize);
        let rang = self.vus.iter().filter(|v| **v == k).count();
        self.vus.push(k);
        sub_id(k, rang)
    }

    /// Retient l'élément dessiné depuis la hauteur `y`, s'il se voit.
    fn noter(&mut self, sorte: &'static str, libelle: &str, y: f32) {
        let r = Rect::new(self.corps.x, y, self.corps.w, self.corps.y - y).intersect(&self.corps.rect());
        if r.h >= 1.0 {
            self.elements.push(Element { surface: String::new(), sorte, libelle: libelle.into(), rect: r });
        }
    }
}

/// Le nombre de décimales d'un curseur : assez pour une centaine de crans, pas plus que le
/// doigt ne sait viser.
fn decimales(min: f64, max: f64) -> usize {
    (2.0 - (max - min).log10()).round().clamp(0.0, 9.0) as usize
}

/// Où vont les éléments suivants d'un calque, en dp depuis le coin de la surface.
extern "C" fn placer(s: *const TableSurface, x: f32, y: f32, largeur: f32) {
    prise(s, (), |d| {
        d.finir_rangee();
        if d.calque && [x, y, largeur].iter().all(|v| v.is_finite()) {
            let (r, dp) = (d.corps.rect(), d.cx.dp);
            (d.corps.x, d.corps.y, d.corps.w) = (r.x + x * dp, r.y + y * dp, largeur.max(24.0) * dp);
        }
    })
}

extern "C" fn section(s: *const TableSurface, titre: Texte) {
    avec(s, (), |d| {
        let t = unsafe { titre.lire() };
        d.cx.section(&mut d.corps, &t.to_uppercase())
    })
}

extern "C" fn paragraphe(s: *const TableSurface, texte: Texte) {
    avec(s, (), |d| {
        let t = unsafe { texte.lire() };
        // À côté d'un bouton, un texte court se centre sur lui
        if d.rangee.is_some() {
            let (dp, px) = (d.cx.dp, d.cx.px(15.0));
            let pas = 22.0 * dp * d.cx.theme.texte;
            let h: f32 = t.lines().map(|l| d.cx.text.wrap(l, px, d.corps.w).len() as f32 * pas + 8.0 * dp).sum::<f32>() - 8.0 * dp;
            let bouton = d.cx.commande();
            if h < bouton {
                d.corps.y += (d.cx.theme.marge * 0.4 * dp).round() + (bouton - h) / 2.0;
            }
        }
        for l in t.lines() {
            d.cx.paragraph(&mut d.corps, l);
        }
    })
}

extern "C" fn grand_texte(s: *const TableSurface, texte: Texte, alignement: u32) {
    let cote = match alignement {
        1 => 0.5,
        2 => 1.0,
        _ => 0.0,
    };
    avec(s, (), |d| d.cx.grand_texte(&mut d.corps, &unsafe { texte.lire() }, cote))
}

extern "C" fn bouton(s: *const TableSurface, libelle: Texte) -> bool {
    avec(s, false, |d| poser_bouton(d, None, libelle))
}

extern "C" fn bouton_icone(s: *const TableSurface, nom: Texte, libelle: Texte) -> bool {
    avec(s, false, |d| {
        let i = Icon::demandee(&d.cx.ui.module, &unsafe { nom.lire() });
        poser_bouton(d, Some(i), libelle)
    })
}

fn poser_bouton(d: &mut Dessin, i: Option<Icon>, libelle: Texte) -> bool {
    let l = unsafe { libelle.lire() };
    let (k, y) = (d.id("bouton", &l), d.corps.y);
    let touche = d.cx.button_icone(&mut d.corps, k, i, &l);
    d.noter("bouton", &l, y);
    touche
}

extern "C" fn interrupteur(s: *const TableSurface, libelle: Texte, valeur: *mut bool) -> bool {
    if valeur.is_null() {
        return false;
    }
    avec(s, false, |d| {
        let l = unsafe { libelle.lire() };
        // Lu comme un octet : un module en C peut y avoir mis autre chose que 0 ou 1
        let avant = unsafe { *(valeur as *const u8) } != 0;
        let mut v = avant;
        let (k, y) = (d.id("interrupteur", &l), d.corps.y);
        d.cx.toggle(&mut d.corps, k, &l, &mut v);
        d.noter("interrupteur", &l, y);
        if v != avant {
            unsafe { *valeur = v };
        }
        v != avant
    })
}

/// Un curseur sur une échelle de 0 à 1 ; rend la nouvelle position si le doigt l'a changée.
fn glisser(d: &mut Dessin, libelle: &str, montre: &str, position: f64) -> Option<f64> {
    let avant = if position.is_finite() { position.clamp(0.0, 1.0) as f32 } else { 0.0 };
    let mut t = avant;
    let (k, y) = (d.id("curseur", libelle), d.corps.y);
    d.cx.slider(&mut d.corps, k, libelle, montre, &mut t, 0.0, 1.0);
    d.noter("curseur", libelle, y);
    (t != avant).then_some(t as f64)
}

extern "C" fn curseur(s: *const TableSurface, libelle: Texte, valeur: *mut f64, min: f64, max: f64) -> bool {
    if valeur.is_null() {
        return false;
    }
    avec(s, false, |d| {
        let (l, v) = unsafe { (libelle.lire(), *valeur) };
        // Des bornes à l'envers, égales ou absurdes : la valeur se montre, sans bouger
        let bon = (max - min).is_finite() && max > min;
        let n = if bon { decimales(min, max) } else { 2 };
        let position = if bon { (v - min) / (max - min) } else { 0.0 };
        let Some(t) = glisser(d, &l, &format!("{v:.n$}").replace('.', ","), position).filter(|_| bon) else { return false };
        // Ce qui s'affiche est la valeur exacte
        let k = 10f64.powi(n as i32);
        let neuf = (((min + t * (max - min)) * k).round() / k).clamp(min, max);
        unsafe { *valeur = neuf };
        neuf != v
    })
}

extern "C" fn curseur_entier(s: *const TableSurface, libelle: Texte, valeur: *mut i64, min: i64, max: i64) -> bool {
    if valeur.is_null() {
        return false;
    }
    avec(s, false, |d| {
        let (l, v) = unsafe { (libelle.lire(), *valeur) };
        let (a, b) = (min as f64, max as f64);
        let position = if max > min { (v as f64 - a) / (b - a) } else { 0.0 };
        let Some(t) = glisser(d, &l, &v.to_string(), position).filter(|_| max > min) else { return false };
        let neuf = ((a + t * (b - a)).round() as i64).clamp(min, max);
        unsafe { *valeur = neuf };
        neuf != v
    })
}

#[allow(clippy::too_many_arguments)]
extern "C" fn potentiometre(s: *const TableSurface, libelle: Texte, valeur: *mut f64, palier: f64, nombre: u32, min: f64, max: f64) -> bool {
    if valeur.is_null() {
        return false;
    }
    avec(s, false, |d| {
        let (l, v) = unsafe { (libelle.lire(), *valeur) };
        let k = d.id("potentiometre", &l);
        let (cx, b) = (&mut *d.cx, &mut d.corps);
        let (cote, dp, col) = (potentiometre::BOUTON * cx.dp, cx.dp, cx.couleurs());
        // Au milieu si le nom le permet : autour, le doigt a la place de tourner
        let x = (b.x + cx.measure(&l, 16.0) + 16.0 * dp).max(b.x + (b.w - cote) / 2.0).min(b.x + b.w - cote).max(b.x);
        let r = Rect::new(x, b.y + 4.0 * dp, cote, cote);
        cx.text_at(b.x, r.cy(), &l, 16.0, col.texte);
        let neuf = potentiometre::bouton(cx, k, r, Echelle::de(palier, nombre, min, max), v);
        b.y += cote + 8.0 * dp;
        let vu = r.intersect(&b.rect());
        if vu.h >= 1.0 {
            d.elements.push(Element { surface: String::new(), sorte: "potentiometre", libelle: l, rect: vu });
        }
        if neuf.to_bits() == v.to_bits() {
            return false;
        }
        unsafe { *valeur = neuf };
        true
    })
}

extern "C" fn ligne(s: *const TableSurface, libelle: Texte, choisie: bool) -> bool {
    avec(s, false, |d| {
        let l = unsafe { libelle.lire() };
        let (k, y) = (d.id("ligne", &l), d.corps.y);
        let touche = d.cx.row(&mut d.corps, k, &l, None, choisie);
        d.noter("ligne", &l, y);
        touche
    })
}

extern "C" fn ligne_icone(s: *const TableSurface, icone: Texte, libelle: Texte, detail: Texte, choisie: bool) -> bool {
    avec(s, false, |d| {
        let (i, l, t) = unsafe { (icone.lire(), libelle.lire(), detail.lire()) };
        let (k, y) = (d.id("ligne", &l), d.corps.y);
        let i = (!i.is_empty()).then(|| Icon::demandee(&d.cx.ui.module, &i));
        let touche = d.cx.row_icone(&mut d.corps, k, i, false, &l, &t, choisie);
        d.noter("ligne", &l, y);
        touche
    })
}

extern "C" fn onglets(s: *const TableSurface, noms: *const Texte, nombre: usize, choisi: *mut usize) -> bool {
    if noms.is_null() || choisi.is_null() || nombre == 0 {
        return false;
    }
    avec(s, false, |d| {
        let v: Vec<String> = unsafe { std::slice::from_raw_parts(noms, nombre) }.iter().map(|t| unsafe { t.lire() }).collect();
        let avant = unsafe { *choisi };
        let nom = v.join(" | ");
        let (k, y) = (d.id("onglets", &nom), d.corps.y);
        let touche = d.cx.onglets(&mut d.corps, k, &v, avant);
        d.noter("onglets", &nom, y);
        match touche.filter(|t| *t != avant) {
            Some(t) => {
                unsafe { *choisi = t };
                true
            }
            None => false,
        }
    })
}

extern "C" fn rangee(s: *const TableSurface, parts: *const f32, nombre: usize) {
    prise(s, (), |d| {
        d.finir_rangee();
        // Au-delà, chaque élément serait trop étroit
        let n = nombre.min(16);
        if n == 0 {
            return;
        }
        let parts = if parts.is_null() { vec![1.0; n] } else { unsafe { std::slice::from_raw_parts(parts, n) }.iter().map(|p| if p.is_finite() { p.clamp(0.01, 100.0) } else { 1.0 }).collect() };
        let c = &d.corps;
        d.rangee = Some(Rangee { x: c.x, w: c.w, bord: c.bord, y: c.y, bas: c.y, parts, posees: 0 });
    })
}

extern "C" fn champ(s: *const TableSurface, libelle: Texte, texte: Texte, ecrire: Option<Ecrire>, sortie: *mut c_void) -> u32 {
    let Some(ecrire) = ecrire else { return 0 };
    let (neuf, valide) = avec(s, (None, false), |d| {
        // Une seule ligne : un retour à la ligne se montre comme une espace
        let (l, t) = unsafe { (libelle.lire(), texte.lire().replace(['\n', '\r'], " ")) };
        let (k, y) = (d.id("champ", &l), d.corps.y);
        let r = clavier::champ_prete(d.cx, &mut d.corps, k, &l, &t);
        d.noter("champ", &l, y);
        r
    });
    // Ce que la frappe change a pu être dessiné avant le champ
    if valide || neuf.is_some() {
        crate::android::reveiller();
    }
    // Hors du dessin : ceci appelle le module
    if let Some(t) = &neuf {
        ecrire(sortie, Texte::de(t));
    }
    if valide { 2 } else { neuf.is_some() as u32 }
}

extern "C" fn texte_long(s: *const TableSurface, libelle: Texte, texte: Texte, lignes: u32, options: u32, ecrire: Option<Ecrire>, sortie: *mut c_void) -> bool {
    let Some(ecrire) = ecrire else { return false };
    let neuf = avec(s, None, |d| {
        let l = unsafe { libelle.lire() };
        // Lu sur place : il peut être long, et change rarement d'une image à l'autre
        let octets = if texte.debut.is_null() { &[] as &[u8] } else { unsafe { std::slice::from_raw_parts(texte.debut, texte.taille) } };
        let t = String::from_utf8_lossy(octets);
        let (k, y, mut touches) = (d.id("texte", &l), d.corps.y, Vec::new());
        let aller = d.aller.take();
        // Seul sur sa ligne, il peut prendre la place des marges
        let bords = lignes == 0 && d.rangee.is_none() && !d.calque;
        let (r, endroit) = crate::texte_long::dessiner(d.cx, &mut d.corps, crate::texte_long::Demande { cle: k, vide: &l, texte: &t, lignes, options, bords, aller }, &mut touches);
        d.endroit = Some(endroit);
        d.noter("texte", &l, y);
        d.elements.extend(touches.into_iter().map(|(nom, rect)| Element { surface: String::new(), sorte: "bouton", libelle: nom.into(), rect }));
        r
    });
    // Hors du dessin : ceci appelle le module
    if let Some(t) = &neuf {
        crate::android::reveiller();
        ecrire(sortie, Texte::de(t));
    }
    neuf.is_some()
}

extern "C" fn texte_aller(s: *const TableSurface, debut: usize, fin: usize) {
    prise(s, (), |d| d.aller = Some((debut, fin)));
}

extern "C" fn texte_endroit(s: *const TableSurface, endroit: *mut Endroit) -> bool {
    match prise(s, None, |d| d.endroit) {
        Some(e) if !endroit.is_null() => {
            unsafe { *endroit = e };
            true
        }
        _ => false,
    }
}

extern "C" fn menu(s: *const TableSurface, libelle: Texte, noms: *const Texte, nombre: usize, choisi: *mut usize) -> bool {
    menu_icones(s, libelle, std::ptr::null(), noms, nombre, choisi)
}

extern "C" fn menu_icones(s: *const TableSurface, libelle: Texte, icones: *const Texte, noms: *const Texte, nombre: usize, choisi: *mut usize) -> bool {
    if noms.is_null() || choisi.is_null() || nombre == 0 {
        return false;
    }
    avec(s, false, |d| {
        let v: Vec<String> = unsafe { std::slice::from_raw_parts(noms, nombre) }.iter().map(|t| unsafe { t.lire() }).collect();
        let l = unsafe { libelle.lire() };
        let (k, y) = (d.id("menu", &l), d.corps.y);
        let icones = if icones.is_null() { &[] as &[Texte] } else { unsafe { std::slice::from_raw_parts(icones, nombre) } };
        let icones = icones.iter().map(|t| unsafe { t.lire() }).map(|i| (!i.is_empty()).then(|| Icon::demandee(&d.cx.ui.module, &i))).collect();
        let choix = dessus::menu(d.cx, &mut d.corps, k, &l, v, icones, unsafe { *choisi });
        d.noter("menu", &l, y);
        // La liste a pu raccourcir entre-temps
        match choix.filter(|i| *i < nombre) {
            Some(i) => {
                unsafe { *choisi = i };
                true
            }
            None => false,
        }
    })
}

extern "C" fn molettes(s: *const TableSurface, libelle: Texte, unite: Texte, valeur: *mut f64, entiers: u32, decimales: u32) -> bool {
    if valeur.is_null() {
        return false;
    }
    avec(s, false, |d| {
        let (l, u, v) = unsafe { (libelle.lire(), unite.lire(), *valeur) };
        let (k, y) = (d.id("molettes", &l), d.corps.y);
        let neuf = d.cx.molettes(&mut d.corps, k, &l, &u, v, entiers as usize, decimales as usize);
        d.noter("molettes", &l, y);
        if let Some(n) = neuf {
            unsafe { *valeur = n };
        }
        neuf.is_some()
    })
}

extern "C" fn rubrique(s: *const TableSurface, titre: Texte, ouverte: *mut bool) -> bool {
    if ouverte.is_null() {
        return false;
    }
    avec(s, false, |d| {
        let l = unsafe { titre.lire() };
        let avant = unsafe { *(ouverte as *const u8) } != 0;
        let (k, y) = (d.id("rubrique", &l), d.corps.y);
        let neuf = avant != d.cx.rubrique(&mut d.corps, k, &l, avant);
        d.noter("rubrique", &l, y);
        unsafe { *ouverte = neuf };
        neuf
    })
}

extern "C" fn confirmer(s: *const TableSurface, question: Texte, oui: Texte, demandee: *mut bool) -> bool {
    if demandee.is_null() {
        return false;
    }
    // Elle ne prend pas de place dans la colonne
    prise(s, false, |d| {
        if unsafe { *(demandee as *const u8) } == 0 {
            return false;
        }
        let (texte, oui) = unsafe { (question.lire(), oui.lire()) };
        let k = d.id("question", &texte);
        match d.cx.ui.dessus.reponse(k) {
            Some(r) => {
                unsafe { *demandee = false };
                r == 1
            }
            None => {
                d.cx.ui.dessus.demander(Dessus::Question { id: k, texte, oui });
                false
            }
        }
    })
}

pub static TABLE: TableInterface = TableInterface {
    contrat: CONTRAT,
    taille: std::mem::size_of::<TableInterface>() as u32,
    section,
    paragraphe,
    bouton,
    bouton_icone,
    interrupteur,
    curseur,
    curseur_entier,
    ligne,
    onglets,
    potentiometre,
    placer,
    rangee,
    champ,
    menu,
    molettes,
    rubrique,
    confirmer,
    grand_texte,
    texte_long,
    texte_aller,
    ligne_icone,
    menu_icones,
    texte_endroit,
};

/// Dessine la surface `nom` dans `r` : `appel` la prête au module, qui la remplit. Rend ses
/// éléments, ou l'erreur de cette pièce.
pub fn dessiner(cx: &mut Cx, scrolls: &mut Scrolls, r: Rect, base: Id, nom: &str, appel: impl FnOnce(*const TableSurface)) -> Result<Vec<Element>, String> {
    let surface = TableSurface::de(nom, r.w / cx.dp, r.h / cx.dp);
    let corps = cx.body(base, r, scrolls);
    let (corps, r) = preter(cx, corps, base, false, &surface, || appel(&surface));
    cx.body_end(corps, scrolls);
    r
}

/// Le calque d'interface de la surface graphique `s`, dans `r` : mêmes éléments, posés où le
/// module le dit.
pub fn calque(cx: &mut Cx, r: Rect, base: Id, s: &TableSurface, appel: impl FnOnce()) -> Result<Vec<Element>, String> {
    let corps = cx.calque(base, r);
    let (_, r) = preter(cx, corps, base, true, s, appel);
    cx.clip(None);
    r
}

fn preter(cx: &mut Cx, corps: Body, base: Id, calque: bool, s: &TableSurface, appel: impl FnOnce()) -> (Body, Result<Vec<Element>, String>) {
    let mut d = Dessin { cx, corps, base, calque, vus: Vec::new(), elements: Vec::new(), rangee: None, aller: None, endroit: None, panne: None };
    let p = &raw mut d;
    let avant = ACTIVE.replace((s, p.cast()));
    appel();
    ACTIVE.set(avant);
    d.finir_rangee();
    let Dessin { corps, mut elements, panne, .. } = d;
    let nom = unsafe { s.nom.lire() };
    elements.iter_mut().for_each(|e| e.surface = nom.clone());
    (corps, panne.map_or(Ok(elements), Err))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::draw::DrawList;
    use crate::text::Text;
    use crate::ui::{Event, Ui};

    const R: Rect = Rect::new(0., 0., 400., 700.);

    struct Banc {
        ui: Ui,
        text: Text,
        dl: DrawList,
        scrolls: Scrolls,
        t: f64,
    }

    impl Banc {
        fn new() -> Banc {
            Banc { ui: Ui::new(1.0), text: Text::new(), dl: DrawList::default(), scrolls: Scrolls::new(), t: 0.0 }
        }
        fn image(&mut self, f: impl FnOnce(*const TableSurface)) -> Vec<Element> {
            self.dl.clear();
            let mut cx = Cx { ui: &mut self.ui, text: &mut self.text, dl: &mut self.dl, dp: 1.0, theme: Default::default() };
            let e = dessiner(&mut cx, &mut self.scrolls, R, 7, "page", f).unwrap();
            self.ui.end_frame();
            e
        }
        fn poser(&mut self, x: f32, y: f32) {
            self.t += 1.0;
            self.ui.event(Event::Down { id: 0, x, y }, self.t);
        }
        fn lever(&mut self) {
            self.ui.event(Event::Up { id: 0 }, self.t + 0.1);
        }
    }

    fn t(s: &str) -> Texte {
        Texte::de(s)
    }

    #[test]
    fn chaque_element_repond_sur_place() {
        let mut b = Banc::new();
        let (mut oui, mut vitesse, mut fois, mut onglet) = (false, 5.0, 3i64, 0usize);
        let mut tout = |b: &mut Banc| {
            let mut r = [false; 6];
            let e = b.image(|s| {
                section(s, t("Réglages"));
                r[0] = bouton(s, t("Avancer"));
                r[1] = bouton(s, t("Avancer"));
                r[2] = interrupteur(s, t("Reculer"), &mut oui);
                r[3] = curseur(s, t("Vitesse"), &mut vitesse, 1.0, 10.0);
                r[4] = curseur_entier(s, t("Fois"), &mut fois, 1, 10);
                r[5] = onglets(s, [t("Un"), t("Deux")].as_ptr(), 2, &mut onglet);
            });
            (e, r, (oui, vitesse, fois, onglet))
        };
        let e = tout(&mut b).0;
        assert_eq!(e.iter().map(|e| (e.sorte, e.libelle.as_str())).collect::<Vec<_>>(), [("bouton", "Avancer"), ("bouton", "Avancer"), ("interrupteur", "Reculer"), ("curseur", "Vitesse"), ("curseur", "Fois"), ("onglets", "Un | Deux")]);
        // Deux boutons du même nom ne se confondent pas ; une réponse ne vient qu'une fois
        b.poser(200., e[1].rect.cy());
        b.lever();
        assert_eq!(tout(&mut b).1, [false, true, false, false, false, false]);
        assert_eq!(tout(&mut b).1, [false; 6]);
        b.poser(200., e[2].rect.cy());
        b.lever();
        let (_, r, v) = tout(&mut b);
        assert!(r[2] && v.0);
        // Tout à droite : le maximum ; au milieu : une valeur ronde
        b.poser(380., e[3].rect.cy());
        assert_eq!(tout(&mut b).2 .1, 10.0);
        b.ui.event(Event::Move { id: 0, x: 250., y: 0. }, b.t);
        let v = tout(&mut b).2 .1;
        assert!(v > 1.0 && v < 10.0 && (v * 10.0).fract() == 0.0, "{v}");
        b.lever();
        b.poser(380., e[4].rect.cy());
        b.lever();
        b.poser(100., e[5].rect.cy());
        b.lever();
        let (_, r, v) = tout(&mut b);
        assert!(r[5] && v.3 == 1);
    }

    #[test]
    fn une_rangee_met_cote_a_cote() {
        let mut b = Banc::new();
        let e = b.image(|s| {
            rangee(s, [3.0f32, 1.0].as_ptr(), 2);
            bouton(s, t("Large"));
            bouton(s, t("Étroit"));
            bouton(s, t("Dessous"));
            // Une rangée jamais finie ne décale pas la suite
            rangee(s, std::ptr::null(), 3);
            bouton(s, t("Seul"));
        });
        let r: Vec<Rect> = e.iter().map(|e| e.rect).collect();
        assert!((r[0].w - 3.0 * r[1].w).abs() < 0.1 && r[1].x > r[0].right());
        assert_eq!((r[0].y, r[1].right()), (r[1].y, r[2].right()));
        assert!(r[2].y >= r[0].bottom() && r[2].w > r[0].w && r[3].w < r[2].w / 2.0);
    }

    #[test]
    fn un_champ_recoit_le_clavier() {
        extern "C" fn recevoir(sortie: *mut c_void, t: Texte) {
            unsafe { *(sortie as *mut String) = t.lire() }
        }
        let mut b = Banc::new();
        let mut texte = "ab".to_string();
        let mut image = |b: &mut Banc| {
            let (avant, sortie) = (texte.clone(), &raw mut texte as *mut c_void);
            let mut r = 0;
            let e = b.image(|s| r = champ(s, t("Nom"), t(&avant), Some(recevoir), sortie));
            (r, e[0].rect, texte.clone())
        };
        let (_, r, _) = image(&mut b);
        b.poser(r.right() - 20.0, r.cy());
        b.lever();
        image(&mut b);
        b.ui.saisie.cible = b.ui.saisie.demande.take();
        assert!(b.ui.saisie.cible.is_some());
        b.ui.saisie.frappes = vec![clavier::Frappe::Car('c'), clavier::Frappe::Gauche, clavier::Frappe::Effacer];
        assert_eq!((image(&mut b).0, image(&mut b).2), (1, "ac".into()));
        b.ui.saisie.frappes = vec![clavier::Frappe::Entree];
        assert_eq!(image(&mut b).0, 2);
        assert!(b.ui.saisie.fini);
    }

    #[test]
    fn les_molettes_tournent_sans_retenue() {
        let mut b = Banc::new();
        let mut v = 9.5;
        let e = b.image(|s| _ = molettes(s, t("Durée"), t(""), &mut v, 2, 1));
        // Le chevron du haut du dernier chiffre : 9,5 devient 9,6
        let r = e[0].rect;
        b.poser(r.right() - 12.0, r.y + 8.0);
        b.lever();
        b.image(|s| assert!(molettes(s, t("Durée"), t(""), &mut v, 2, 1)));
        assert_eq!(v, 9.6);
        for x in [f64::NAN, -4.0, 1e300] {
            let mut y = x;
            b.image(|s| assert!(!molettes(s, t("x"), t(""), &mut y, 40, 40)));
        }
    }

    #[test]
    fn des_valeurs_absurdes_ne_font_rien_tomber() {
        let mut b = Banc::new();
        for (min, max, v) in [(5.0, 1.0, 3.0), (1.0, 1.0, 1.0), (f64::NAN, 2.0, 1.0), (0.0, 1.0, f64::NAN), (f64::MIN, f64::MAX, 0.0), (0.0, f64::INFINITY, 1.0)] {
            let mut x = v;
            b.image(|s| _ = curseur(s, t("x"), &mut x, min, max));
            b.poser(300., 40.);
            b.image(|s| _ = curseur(s, t("x"), &mut x, min, max));
            b.lever();
        }
        for (min, max) in [(9, 1), (i64::MIN, i64::MAX), (0, 0)] {
            let mut x = 4;
            b.image(|s| _ = curseur_entier(s, t("x"), &mut x, min, max));
            b.poser(300., 40.);
            b.image(|s| _ = curseur_entier(s, t("x"), &mut x, min, max));
            b.lever();
        }
        b.image(|s| {
            assert!(!interrupteur(s, t("x"), std::ptr::null_mut()) && !onglets(s, std::ptr::null(), 3, &mut 0));
            bouton(s, Texte { debut: std::ptr::null(), taille: 4 });
        });
    }

    #[test]
    fn une_surface_gardee_est_ignoree() {
        let mut b = Banc::new();
        let mut gardee = std::ptr::null();
        b.image(|s| {
            gardee = s;
            // Un autre fil n'a pas accès à l'écran
            let s = s as usize;
            assert!(!std::thread::spawn(move || bouton(s as *const TableSurface, t("Ailleurs"))).join().unwrap());
        });
        assert!(!bouton(gardee, t("Trop tard")));
        assert!(b.image(|_| ()).is_empty());
    }

    #[test]
    fn les_decimales_suivent_l_etendue() {
        assert_eq!([(1.0, 10.0), (0.0, 1.0), (0.0, 100.0), (0.0, 5000.0), (0.0, 0.01)].map(|(a, b)| decimales(a, b)), [1, 2, 0, 0, 4]);
    }
}
