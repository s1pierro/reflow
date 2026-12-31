//! Un écran d'essai : les fenêtres du noyau, dessinées et touchées sans Android.

use crate::draw::{DrawList, Rect};
use crate::fenetres::Fenetres;
use crate::noyau::Noyau;
use crate::text::Text;
use crate::ui::{Event, Ui};
use crate::widgets::{Cx, Scrolls};

pub struct Banc {
    pub ui: Ui,
    pub fenetres: Fenetres,
    text: Text,
    dl: DrawList,
    scrolls: Scrolls,
    t: f64,
}

pub const ECRAN: Rect = Rect::new(0., 0., 1600., 1000.);

impl Banc {
    pub fn new() -> Banc {
        Banc { ui: Ui::new(1.0), fenetres: Fenetres::default(), text: Text::new(), dl: DrawList::default(), scrolls: Scrolls::new(), t: 0.0 }
    }

    pub fn image(&mut self, n: &mut Noyau) {
        self.dl.clear();
        let mut cx = Cx { ui: &mut self.ui, text: &mut self.text, dl: &mut self.dl, dp: 1.0, theme: Default::default() };
        self.fenetres.montrer(&mut cx, &mut self.scrolls, n, ECRAN, None);
        self.ui.end_frame();
    }

    /// Touche l'écran en (x, y), puis dessine l'image qui répond.
    pub fn toucher_en(&mut self, n: &mut Noyau, x: f32, y: f32) {
        self.t += 1.0;
        self.ui.event(Event::Down { id: 0, x, y }, self.t);
        self.ui.event(Event::Up { id: 0 }, self.t + 0.1);
        self.image(n);
    }

    /// Touche l'élément `libelle` d'une fenêtre.
    pub fn toucher(&mut self, n: &mut Noyau, module: &str, numero: u32, libelle: &str) {
        self.image(n);
        let r = n.elements().iter().find(|(c, e)| c.0 == module && c.1 == numero && e.libelle == libelle).unwrap_or_else(|| panic!("{module} {numero} n'a pas « {libelle} »")).1.rect;
        self.toucher_en(n, r.cx(), r.cy());
    }
}
