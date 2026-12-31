//! Dessine l'interface sur le vrai processeur graphique, hors écran, et écrit
//! des images PPM. Sert à valider nuanceurs et mise en page sans installer l'APK.
//!
//!   cargo run --example apercu -- <dossier> [interface.txt]
//!
//! Le second argument donne les réglages (thème, accent) à appliquer.

use reflow::app::App;
use reflow::contrat::{garder, table, Etat, Module, Noyau, Surface, TableModule};
use reflow::draw::{DrawList, Rect};
use reflow::fenetres::Vue;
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
    /// Le nombre de fenêtres de la vitrine ; à partir de deux, la première est en panne et le
    /// menu de la seconde est ouvert.
    fenetres: usize,
}

/// Un module qui montre tous les éléments de l'interface.
struct Vitrine {
    noyau: Noyau,
    oui: bool,
    vitesse: f64,
    fois: i64,
    onglet: usize,
    choix: usize,
}
impl Module for Vitrine {
    const NOM: &'static str = "vitrine";
    const TITRE: &'static str = "Vitrine";
    const VERSION: &'static str = "1";
    fn creer(noyau: Noyau, etat: &Etat) -> Option<Self> {
        noyau.ligne("Tous les éléments de la 0.5");
        noyau.decouper("colonnes(elements interface 3, lignes(liste interface 2, monde graphique 1) 2)");
        Some(Vitrine { noyau, oui: true, vitesse: 4.5, fois: 3, onglet: 0, choix: etat.lire("choix", 1) })
    }
    fn sauver(&self, _: &mut Etat) {}
    fn dessiner(&mut self, s: &Surface) {
        let ui = s.interface();
        if s.nom() == "liste" {
            ui.section("Liste");
            for (i, n) in ["Déplacement", "Monde", "Affichage"].iter().enumerate() {
                if ui.ligne(n, i == self.choix) {
                    self.choix = i;
                }
            }
            return;
        }
        ui.onglets(&["Marche", "Course", "Nage"], &mut self.onglet);
        ui.section("Déplacement");
        ui.paragraphe("Le module dit quoi montrer, Reflow le dessine dans son thème.");
        ui.curseur("Vitesse", &mut self.vitesse, 1.0, 10.0);
        ui.curseur_entier("Joueurs", &mut self.fois, 1, 8);
        ui.interrupteur("Collisions", &mut self.oui);
        ui.bouton_icone("plus", "Ajouter un obstacle");
        if ui.bouton("Recommencer") {
            garder(self.noyau, || (), || panic!("panne essayée à la vitesse {}", self.vitesse));
        }
    }
}
static VITRINE: TableModule = table::<Vitrine>();

fn main() {
    let dir = std::env::args().nth(1).expect("dossier de sortie");
    let reglages = std::env::args().nth(2).map(|f| Reglages::lire(&std::fs::read_to_string(f).expect("réglages")));
    let shots = [
        Shot { name: "tablette-ferme", w: 1920, h: 1200, dp: 1.5, pastille: None, fenetres: 0 },
        Shot { name: "tablette-interface", w: 1920, h: 1200, dp: 1.5, pastille: Some(1), fenetres: 0 },
        Shot { name: "tablette-modules", w: 1920, h: 1200, dp: 1.5, pastille: Some(0), fenetres: 2 },
        Shot { name: "tablette-portrait", w: 1200, h: 1920, dp: 1.5, pastille: Some(1), fenetres: 0 },
        Shot { name: "tablette-fenetre", w: 1920, h: 1200, dp: 1.5, pastille: None, fenetres: 1 },
        Shot { name: "tablette-fenetres", w: 1920, h: 1200, dp: 1.5, pastille: None, fenetres: 3 },
        Shot { name: "tablette-libre", w: 1920, h: 1200, dp: 1.5, pastille: None, fenetres: 3 },
        Shot { name: "telephone", w: 2400, h: 1080, dp: 2.5, pastille: Some(1), fenetres: 0 },
    ];
    let mut egl = Egl::new(true).expect("EGL");
    egl.attach_pbuffer(2400, 2400).expect("pbuffer");
    let mut render = Renderer::new(load_gl(true).expect("GL")).expect("nuanceurs");
    println!("nuanceurs compilés et liés");
    let mut text = Text::new();

    for s in shots {
        let (w, h) = (s.w as f32, s.h as f32);
        let screen = Rect::new(0.0, 0.0, w, h);
        let mut app = App::new(s.dp);
        if let Some(r) = &reglages {
            app.appliquer(r.clone());
        }
        if s.fenetres > 0 {
            app.noyau.installer(Vitrine::NOM, Ouvert { empreinte: 1, table: &VITRINE, pieces: Vec::new() }).unwrap();
            (1..s.fenetres).for_each(|_| assert!(app.noyau.ouvrir(Vitrine::NOM).is_ok()));
        }
        let mut ui = Ui::new(s.dp);
        let mut dl = DrawList::default();
        let mut scene = None;
        for i in 0..60 {
            if i == 20 && s.name.ends_with("libre") {
                app.fenetres.mettre_libre(true);
            }
            if let Some(n) = s.pastille.filter(|_| i == 30) {
                // Vraie séquence tactile : appui sur la pastille du panneau, dans la barre du bas
                let c = 48.0 * s.dp;
                ui.event(Event::Down { id: 0, x: (n as f32 + 0.5) * c, y: h - c / 2.0 }, 0.0);
                ui.event(Event::Up { id: 0 }, 0.05);
            }
            // De vrais appuis aussi : une panne dans la première, le menu de la seconde
            let element = |app: &App, l: &str| app.noyau.elements().iter().find(|(c, e)| c.1 == 1 && e.libelle == l).map(|(_, e)| (e.rect.cx(), e.rect.cy()));
            let vise = match i {
                10 if s.fenetres > 1 => element(&app, "Recommencer"),
                50 if s.fenetres > 1 => app.fenetres.placees().iter().find(|p| matches!(&p.vue, Vue::Module(c) if c.1 == 2)).map(|p| (p.barre.x + 20.0, p.barre.cy())),
                _ => None,
            };
            if let Some((x, y)) = vise {
                ui.event(Event::Down { id: 0, x, y }, i as f64);
                ui.event(Event::Up { id: 0 }, i as f64 + 0.05);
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
