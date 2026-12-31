//! La pièce du système `reflow.tnt` : les gestes d'une surface graphique (docs/contrat.md,
//! point 5), dans ses mesures, en dp depuis son coin haut gauche.
//!
//! Les éléments du calque d'interface passent avant les zones, dans quelque ordre que le
//! module les déclare. Comme pour `interface`, seule la surface en train d'être dessinée, dans ce fil, répond.

use crate::contrat::{Doigt, Geste, TableSurface, TableTnt, BRUTS, CONTRAT, DEPORTE};
use crate::draw::Rect;
use crate::gestes::Mode;
use crate::ui::{sub_id, Id, Ui};
use std::cell::Cell;
use std::panic::{catch_unwind, AssertUnwindSafe};

/// Au-delà, une zone est refusée.
const ZONES: usize = 32;

struct Dessin {
    /// Prêté aussi au calque d'interface, qui parle à son tour : jamais les deux à la fois.
    ui: *mut Ui,
    rect: Rect,
    dp: f32,
    base: Id,
    /// Où va la prochaine zone, parmi les zones touchables de l'écran.
    rang: usize,
    /// Les zones déclarées à cette image.
    zones: Vec<Id>,
    panne: Option<String>,
}

type Active = (*const TableSurface, *mut Dessin);
thread_local!(static ACTIVE: Cell<Active> = const { Cell::new((std::ptr::null(), std::ptr::null_mut())) });

/// Fait `f` sur la surface `s`, si c'est bien celle qu'on dessine.
fn avec<R>(s: *const TableSurface, defaut: R, f: impl FnOnce(&mut Dessin) -> R) -> R {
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
            d.panne.get_or_insert("erreur interne de reflow.tnt".into());
            defaut
        }
    }
}

impl Dessin {
    fn ui(&mut self) -> &mut Ui {
        unsafe { &mut *self.ui }
    }

    fn declarer(&mut self, k: Id, r: Rect, mode: Mode) -> bool {
        if !self.zones.contains(&k) {
            if self.zones.len() == ZONES {
                return false;
            }
            self.zones.push(k);
        }
        let (rang, r) = (self.rang, r.intersect(&self.rect));
        self.ui().zone(rang, k, r, mode);
        self.rang += 1;
        true
    }

    /// L'identifiant d'une zone déclarée ; la zone 0 qui ne l'est pas est la surface entière.
    fn trouver(&mut self, numero: u32) -> Option<Id> {
        let k = sub_id(self.base, numero as usize);
        let la = self.zones.contains(&k) || (numero == 0 && self.declarer(k, self.rect, Mode::Direct));
        la.then_some(k)
    }
}

extern "C" fn zone(s: *const TableSurface, numero: u32, x: f32, y: f32, largeur: f32, hauteur: f32, options: u32) -> bool {
    avec(s, false, |d| {
        if ![x, y, largeur, hauteur].iter().all(|v| v.is_finite()) {
            return false;
        }
        let mode = if options & BRUTS != 0 {
            Mode::Brut
        } else if options & DEPORTE != 0 {
            Mode::Deporte
        } else {
            Mode::Direct
        };
        let r = Rect::new(d.rect.x + x * d.dp, d.rect.y + y * d.dp, largeur.max(0.0) * d.dp, hauteur.max(0.0) * d.dp);
        d.declarer(sub_id(d.base, numero as usize), r, mode)
    })
}

extern "C" fn suivant(s: *const TableSurface, numero: u32, sortie: *mut Geste) -> bool {
    if sortie.is_null() {
        return false;
    }
    avec(s, false, |d| {
        let Some(g) = d.trouver(numero).and_then(|k| d.ui().geste(k)) else { return false };
        let (x, y, k) = (d.rect.x, d.rect.y, 1.0 / d.dp);
        let g = Geste {
            x: (g.x - x) * k,
            y: (g.y - y) * k,
            dx: g.dx * k,
            dy: g.dy * k,
            vx: g.vx * k,
            vy: g.vy * k,
            x0: (g.x0 - x) * k,
            y0: (g.y0 - y) * k,
            precision: g.precision * k,
            ..g
        };
        unsafe { sortie.write(g) };
        true
    })
}

extern "C" fn doigts(s: *const TableSurface, numero: u32, sortie: *mut Doigt, max: usize) -> usize {
    if sortie.is_null() {
        return 0;
    }
    avec(s, 0, |d| {
        let Some(k) = d.trouver(numero) else { return 0 };
        let poses = d.ui().doigts_de(k);
        let n = poses.len().min(max);
        for (i, (numero, x, y)) in poses.into_iter().take(n).enumerate() {
            unsafe { sortie.add(i).write(Doigt { numero, x: (x - d.rect.x) / d.dp, y: (y - d.rect.y) / d.dp }) };
        }
        n
    })
}

pub static TABLE: TableTnt = TableTnt { contrat: CONTRAT, taille: std::mem::size_of::<TableTnt>() as u32, zone, suivant, doigts };

/// Prête la surface `s`, dans `r`, à `appel`. Rend ses zones, ou l'erreur de cette pièce.
/// `ui` doit rester valable tout l'appel.
pub fn dessiner(ui: *mut Ui, dp: f32, r: Rect, base: Id, s: &TableSurface, appel: impl FnOnce()) -> Result<Vec<Id>, String> {
    let rang = unsafe { (*ui).rang() };
    let mut d = Dessin { ui, rect: r, dp, base, rang, zones: Vec::new(), panne: None };
    let p = &raw mut d;
    let avant = ACTIVE.replace((s, p));
    appel();
    ACTIVE.set(avant);
    let Dessin { zones, panne, .. } = d;
    panne.map_or(Ok(zones), Err)
}
