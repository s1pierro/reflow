//! Dessine l'interface sur le vrai processeur graphique, hors écran, et écrit
//! des images PPM. Sert à valider nuanceurs et mise en page sans installer l'APK.
//!
//!   cargo run --example apercu -- <dossier> [interface.txt]
//!
//! Le second argument donne les réglages (thème, accent) à appliquer.

use reflow::app::App;
use reflow::contrat::{garder, table, Etat, Module, Noyau, TableModule};
use reflow::draw::{DrawList, Rect};
use reflow::gles::{load_gl, Egl};
use reflow::noyau::Ouvert;
use reflow::reglages::Reglages;
use reflow::renderer::Renderer;
use reflow::text::Text;
use reflow::ui::{Event, Ui};
use reflow::widgets::Cx;

struct Shot {
    name: &'static str,
    w: i32,
    h: i32,
    dp: f32,
    /// Ouvrir un panneau par un vrai appui sur sa pastille, la n-ième de la barre.
    pastille: Option<usize>,
}

/// Un compteur pour remplir le panneau Modules : le second exemplaire tombe en panne.
struct Compteur(Noyau, i64);
impl Module for Compteur {
    const NOM: &'static str = "compteur-rust";
    const TITRE: &'static str = "Compteur en Rust";
    const VERSION: &'static str = "1";
    fn creer(n: Noyau, _: &Etat) -> Option<Self> {
        Some(Compteur(n, 0))
    }
    fn sauver(&self, e: &mut Etat) {
        e.ecrire("valeur", self.1);
    }
    fn essai(&mut self) {
        self.1 += 1;
        if self.1 == 3 {
            garder(self.0, || (), || panic!("panne essayée à la valeur 2"));
        }
        self.0.ligne(&format!("Valeur {} après {} touches", self.1, self.1));
    }
}
static COMPTEUR: TableModule = table::<Compteur>();

fn main() {
    let dir = std::env::args().nth(1).expect("dossier de sortie");
    let reglages = std::env::args().nth(2).map(|f| Reglages::lire(&std::fs::read_to_string(f).expect("réglages")));
    let shots = [
        Shot { name: "tablette-ferme", w: 1920, h: 1200, dp: 1.5, pastille: None },
        Shot { name: "tablette-interface", w: 1920, h: 1200, dp: 1.5, pastille: Some(1) },
        Shot { name: "tablette-modules", w: 1920, h: 1200, dp: 1.5, pastille: Some(0) },
        Shot { name: "tablette-portrait", w: 1200, h: 1920, dp: 1.5, pastille: Some(1) },
        Shot { name: "telephone", w: 2400, h: 1080, dp: 2.5, pastille: Some(1) },
    ];
    let mut egl = Egl::new(true).expect("EGL");
    egl.attach_pbuffer(2400, 2400).expect("pbuffer");
    let render = Renderer::new(load_gl(true).expect("GL")).expect("nuanceurs");
    println!("nuanceurs compilés et liés");
    let mut text = Text::new();

    for s in shots {
        let (w, h) = (s.w as f32, s.h as f32);
        let screen = Rect::new(0.0, 0.0, w, h);
        let mut app = App::new(s.dp);
        if let Some(r) = &reglages {
            app.appliquer(r.clone());
        }
        if s.pastille == Some(0) {
            app.noyau.installer(Compteur::NOM, Ouvert { empreinte: 1, table: &COMPTEUR, pieces: Vec::new() }).unwrap();
            app.noyau.ouvrir(Compteur::NOM).unwrap();
            [1, 1, 2, 2, 2].iter().for_each(|n| app.noyau.essai(Compteur::NOM, *n).unwrap());
        }
        let mut ui = Ui::new(s.dp);
        let mut dl = DrawList::default();
        let mut scene = None;
        for i in 0..60 {
            if let Some(n) = s.pastille.filter(|_| i == 30) {
                // Vraie séquence tactile : appui sur la pastille du panneau, dans la barre du bas
                let c = 48.0 * s.dp;
                ui.event(Event::Down { id: 0, x: (n as f32 + 0.5) * c, y: h - c / 2.0 }, 0.0);
                ui.event(Event::Up { id: 0 }, 0.05);
            }
            dl.clear();
            let mut cx = Cx { ui: &mut ui, text: &mut text, dl: &mut dl, dp: s.dp, theme: app.theme };
            scene = Some(app.frame(&mut cx, screen, 0.05));
            ui.end_frame();
        }
        render.draw(w, h, &scene.unwrap(), &dl, &mut text);

        let gl = render.gl();
        let mut px = vec![0u8; (s.w * s.h * 4) as usize];
        unsafe {
            (gl.glReadPixels)(0, 0, s.w, s.h, 0x1908, 0x1401, px.as_mut_ptr() as *mut _);
            let e = (gl.glGetError)();
            println!("{} : {} sommets, erreur GL {e:#x}", s.name, dl.vertices.len());
        }
        let mut out = format!("P6\n{} {}\n255\n", s.w, s.h).into_bytes();
        for y in (0..s.h as usize).rev() {
            for x in 0..s.w as usize {
                out.extend_from_slice(&px[(y * s.w as usize + x) * 4..][..3]);
            }
        }
        std::fs::write(format!("{dir}/{}.ppm", s.name), out).unwrap();
    }
}
