//! Composants tactiles : pastilles, pilules, onglets, interrupteurs, curseurs,
//! listes défilantes. Mode immédiat : chaque image redécrit l'interface.

use crate::draw::{Color, DrawList, Rect};
use crate::icones;
use crate::text::Text;
use crate::ui::{sub_id, Id, Sense, Ui};
use std::collections::HashMap;

/// Les couleurs de l'interface, tirées du thème.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Couleurs {
    pub fond: Color,
    pub surface: Color,
    pub texte: Color,
    pub pale: Color,
    pub accent: Color,
    /// Le texte et les icônes posés sur l'accent.
    pub sur_accent: Color,
    pub puce: Color,
    pub ligne: Color,
    pub ombre: Color,
}

/// Les accents proposés : nom, teinte sur fond clair, teinte sur fond sombre.
pub const ACCENTS: [(&str, Color, Color); 6] = [
    ("Indigo", [0x2A, 0x22, 0xD8, 255], [0x8B, 0x85, 0xFF, 255]),
    ("Bleu", [0x1D, 0x6F, 0xE0, 255], [0x5A, 0xA2, 0xFF, 255]),
    ("Turquoise", [0x0F, 0x76, 0x6E, 255], [0x2D, 0xD4, 0xBF, 255]),
    ("Vert", [0x15, 0x80, 0x3D, 255], [0x4A, 0xDE, 0x80, 255]),
    ("Orange", [0xC2, 0x41, 0x0C, 255], [0xFB, 0x92, 0x3C, 255]),
    ("Rose", [0xBE, 0x18, 0x5D, 255], [0xF4, 0x72, 0xB6, 255]),
];

/// L'apparence, réglable : la taille des commandes (pastilles, pilules, boutons,
/// onglets) et des lignes de liste en dp, l'échelle du texte, l'arrondi (0 : coins
/// presque droits, 1 : bouts ronds), l'accent et le thème sombre. `marge` : l'écart
/// autour des commandes, en dp ; à 0, l'affichage est aplati (commandes jointives,
/// sans ombre). `padding` : l'espace entre le bord d'une commande et son contenu, en
/// dp, jamais nul.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Theme {
    pub commande: f32,
    pub ligne: f32,
    pub texte: f32,
    pub arrondi: f32,
    pub accent: usize,
    pub sombre: bool,
    pub marge: f32,
    pub padding: f32,
}

impl Default for Theme {
    fn default() -> Theme {
        Theme { commande: 48.0, ligne: 48.0, texte: 1.0, arrondi: 1.0, accent: 0, sombre: false, marge: 10.0, padding: 16.0 }
    }
}

impl Theme {
    pub fn couleurs(&self) -> Couleurs {
        let (_, clair, fonce) = ACCENTS[self.accent.min(ACCENTS.len() - 1)];
        if self.sombre {
            Couleurs {
                fond: [0x14, 0x14, 0x1C, 255],
                surface: [0x1E, 0x1E, 0x2A, 255],
                texte: [0xEC, 0xEC, 0xF4, 255],
                pale: [0x9A, 0x9A, 0xB0, 255],
                accent: fonce,
                sur_accent: [0x14, 0x14, 0x1C, 255],
                puce: [0x2C, 0x2C, 0x3A, 255],
                ligne: [0x34, 0x34, 0x46, 255],
                ombre: [0, 0, 0, 110],
            }
        } else {
            Couleurs {
                fond: [0xF3, 0xF2, 0xFA, 255],
                surface: [255, 255, 255, 255],
                texte: [0x1B, 0x1B, 0x24, 255],
                pale: [0x6C, 0x6C, 0x80, 255],
                accent: clair,
                sur_accent: [255, 255, 255, 255],
                puce: [0xEF, 0xEE, 0xF6, 255],
                ligne: [0xE3, 0xE2, 0xEC, 255],
                ombre: [0x1B, 0x1B, 0x40, 60],
            }
        }
    }

    /// Le rayon des coins d'une commande de hauteur `h`.
    pub fn rayon(&self, h: f32) -> f32 {
        h / 2.0 * (0.12 + 0.88 * self.arrondi.clamp(0.0, 1.0))
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Icon {
    List,
    Sliders,
    Help,
    Close,
    /// Trois points : le menu d'une fenêtre.
    Menu,
    Plus,
    /// Les touches spéciales du clavier : majuscule, effacer, entrée, baisser le clavier.
    Maj,
    Effacer,
    Entree,
    Baisser,
    /// Un presse-papiers : coller.
    Coller,
    /// Une batterie remplie à `niveau` (0 à 100) ; en charge, un éclair.
    Batterie { niveau: u8, charge: bool },
    /// Les fichiers : un dossier, un fichier ; une flèche vers le dossier parent.
    Dossier,
    Fichier,
    Haut,
    /// Les modules : une miniature de 6 × 6 pixels, entre l'accent et la couleur des
    /// légendes.
    Pixels,
    /// Un module : la même miniature, avec un motif tiré de l'empreinte de son nom.
    Module(Id),
    Maison,
    /// Reflow elle-même : le pavage de son icône.
    Reflow,
    /// La fenêtre Accueil : neuf points en carré.
    Accueil,
    /// Une fenêtre en deux moitiés : côte à côte, l'une sur l'autre.
    ScinderColonnes,
    ScinderLignes,
    /// Quatre coins qui s'écartent : tout l'écran.
    PleinEcran,
    /// Pour les applets : un cadran, un son ou un travail en cours, en pause.
    Horloge,
    Lecture,
    Pause,
    /// Un haut-parleur, et le même barré d'une croix.
    Son,
    Muet,
    /// Celle d'un fichier de `Reflow/icones`, par son rang.
    Svg(u32),
}

/// Celles que le noyau sait dessiner, et l'usage qui leur donne un autre dessin.
const NOMS_ICONES: [(&str, Icon); 26] = [
    ("liste", Icon::List),
    ("reglages", Icon::Sliders),
    ("aide", Icon::Help),
    ("fermer", Icon::Close),
    ("menu", Icon::Menu),
    ("plus", Icon::Plus),
    ("majuscule", Icon::Maj),
    ("effacer", Icon::Effacer),
    ("entree", Icon::Entree),
    ("baisser", Icon::Baisser),
    ("coller", Icon::Coller),
    ("dossier", Icon::Dossier),
    ("fichier", Icon::Fichier),
    ("haut", Icon::Haut),
    ("modules", Icon::Pixels),
    ("maison", Icon::Maison),
    ("reflow", Icon::Reflow),
    ("accueil", Icon::Accueil),
    ("scinder-colonnes", Icon::ScinderColonnes),
    ("scinder-lignes", Icon::ScinderLignes),
    ("plein-ecran", Icon::PleinEcran),
    ("horloge", Icon::Horloge),
    ("lecture", Icon::Lecture),
    ("pause", Icon::Pause),
    ("son", Icon::Son),
    ("muet", Icon::Muet),
];

impl Icon {
    /// L'icône que demande ce module : d'abord un fichier, de `Reflow/icones` ou de son dossier,
    /// puis le dessin du noyau, sinon un point d'interrogation.
    pub fn demandee(module: &str, nom: &str) -> Icon {
        let dessin = || NOMS_ICONES.iter().find(|n| n.0 == nom).map_or(Icon::Help, |n| n.1);
        icones::demandee(module, nom).map_or_else(dessin, Icon::Svg)
    }

    /// Le fichier qui la remplace.
    fn fichier(self) -> Option<u32> {
        match self {
            Icon::Svg(i) => Some(i),
            Icon::Module(m) => icones::module(m),
            i => icones::nommee(NOMS_ICONES.iter().find(|n| n.1 == i)?.0),
        }
    }
}

/// Ce que montre la ligne d'une rubrique, en plus du chevron.
#[derive(Default)]
pub struct Entete<'a> {
    pub icone: Option<Icon>,
    pub titre: &'a str,
    pub suite: &'a str,
    pub etat: &'a str,
    /// L'état demande qu'on s'en occupe : il prend la couleur d'accent.
    pub alerte: bool,
}

/// Les tailles d'un grand texte, de la préférée à la plus petite, en dp : la première fait deux
/// fois et demie le texte courant.
const GRANDS: [f32; 4] = [40.0, 32.0, 25.0, 20.0];

/// La miniature des modules : pour chaque pixel, la part de la couleur des légendes, en
/// neuvièmes (0 : l'accent pur).
const PIXELS: [[u8; 6]; 6] = [
    [3, 0, 7, 9, 2, 5],
    [8, 4, 1, 6, 0, 9],
    [0, 9, 5, 2, 7, 3],
    [6, 2, 8, 0, 4, 1],
    [1, 7, 3, 9, 5, 8],
    [9, 5, 0, 4, 6, 2],
];

/// Un nombre tiré de `graine` et de `i`, sans parenté visible d'un `i` à l'autre (splitmix64).
fn brasser(graine: Id, i: usize) -> u64 {
    let h = graine.wrapping_add((i as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15));
    let h = (h ^ (h >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    let h = (h ^ (h >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    h ^ (h >> 31)
}

/// La couleur entre `a` (k = 0) et `b` (k = 1).
fn melange(a: Color, b: Color, k: f32) -> Color {
    [0, 1, 2, 3].map(|i| (a[i] as f32 + (b[i] as f32 - a[i] as f32) * k).round() as u8)
}

/// Défilement de chaque zone : position et hauteur du contenu.
pub type Scrolls = HashMap<Id, (f32, f32)>;

pub struct Cx<'a> {
    pub ui: &'a mut Ui,
    pub text: &'a mut Text,
    pub dl: &'a mut DrawList,
    pub dp: f32,
    pub theme: Theme,
}

/// Colonne de composants dans une zone défilante.
pub struct Body {
    pub x: f32,
    pub w: f32,
    pub y: f32,
    /// De combien les lignes bord à bord dépassent la colonne, de chaque côté.
    pub bord: f32,
    top: f32,
    /// Où finit un élément qui va jusqu'au bas de la zone : rien à laisser dessous.
    plein: Option<f32>,
    id: Id,
    rect: Rect,
}

impl Body {
    /// L'identifiant de la zone défilante, pour qu'un glissement parti d'un composant
    /// la fasse défiler.
    pub fn id(&self) -> Id {
        self.id
    }

    /// La ligne suivante, bord à bord.
    fn bande(&self, h: f32) -> Rect {
        Rect::new(self.x - self.bord, self.y, self.w + 2.0 * self.bord, h)
    }

    /// Le rectangle visible de la zone.
    pub fn rect(&self) -> Rect {
        self.rect
    }

    /// La hauteur qui reste jusqu'au bas de la zone, sans la faire défiler.
    pub fn reste(&self, dp: f32) -> f32 {
        self.rect.h - (self.y - self.top) - 12.0 * dp
    }

    /// Tout ce qui reste de la zone, sans ses marges ; le haut aussi si rien n'est posé. Vrai si
    /// un élément est déjà posé au-dessus.
    pub fn jusqu_aux_bords(&self, dp: f32) -> (Rect, bool) {
        let suite = self.y - self.top > 8.0 * dp + 0.5;
        let haut = if suite { self.y } else { self.top };
        (Rect::new(self.rect.x, haut, self.rect.w, self.top + self.rect.h - haut), suite)
    }

    /// L'élément qui finit en `y` va jusqu'au bas de la zone.
    pub fn finir_au_bord(&mut self, y: f32) {
        (self.y, self.plein) = (y, Some(y));
    }
}

impl Cx<'_> {
    pub fn couleurs(&self) -> Couleurs {
        self.theme.couleurs()
    }

    /// La hauteur des commandes, en pixels.
    pub fn commande(&self) -> f32 {
        (self.theme.commande * self.dp).round()
    }

    /// L'écart entre deux commandes voisines, en pixels.
    pub fn ecart(&self) -> f32 {
        (self.theme.marge * self.dp).round()
    }

    /// La marge entre le bord d'une zone et les commandes posées dans son coin.
    pub fn coin(&self) -> f32 {
        (self.theme.marge * 1.4 * self.dp).round()
    }

    /// L'espace entre le bord d'une commande et son contenu, en pixels.
    pub fn pad(&self) -> f32 {
        (self.theme.padding.max(1.0) * self.dp).round()
    }

    /// L'ombre d'une commande, sauf en affichage aplati (marge nulle).
    pub fn ombre(&mut self, r: Rect, rayon: f32, flou: f32) {
        if self.theme.marge >= 1.0 {
            let c = self.couleurs().ombre;
            self.dl.shadow(Rect::new(r.x, r.y + 2.0 * self.dp, r.w, r.h), rayon, flou * self.dp, c);
        }
    }

    /// Une taille de texte (dp) en pixels, à l'échelle du thème.
    pub fn px(&self, size: f32) -> f32 {
        (size * self.theme.texte * self.dp).round()
    }

    pub fn measure(&mut self, s: &str, size: f32) -> f32 {
        let px = self.px(size);
        self.text.measure(s, px)
    }

    fn label(&mut self, x: f32, cy: f32, s: &str, size: f32, color: Color) {
        let px = self.px(size);
        let base = cy + self.text.center_offset(px);
        self.text.draw(self.dl, x, base, s, px, color);
    }

    pub fn text_at(&mut self, x: f32, cy: f32, s: &str, size: f32, color: Color) {
        self.label(x, cy, s, size, color);
    }

    /// Texte en police à chasse fixe (lignes d'état), centré verticalement sur `cy`.
    /// Largeur d'un texte en chasse fixe.
    pub fn mesure_mono(&mut self, s: &str, size: f32) -> f32 {
        let px = self.px(size);
        self.text.mesurer(s, px, true)
    }

    pub fn mono_at(&mut self, x: f32, cy: f32, s: &str, size: f32, color: Color) {
        let px = self.px(size);
        let base = cy + self.text.center_offset(px);
        self.text.dessiner(self.dl, x, base, s, px, color, true);
    }

    /// Texte calé à droite sur `right`.
    pub fn text_right(&mut self, right: f32, cy: f32, s: &str, size: f32, color: Color) {
        let w = self.measure(s, size);
        self.label(right - w, cy, s, size, color);
    }

    pub fn centered(&mut self, r: Rect, s: &str, size: f32, color: Color) {
        let w = self.measure(s, size);
        self.label(r.cx() - w / 2.0, r.cy(), s, size, color);
    }

    /// Découpe le dessin et les zones touchables à `c`, toujours dans le socle (le cadre de la
    /// fenêtre qui se dessine, en Free flow) ; rien : tout le socle.
    pub fn clip(&mut self, c: Option<Rect>) {
        let c = match (c, self.ui.socle) {
            (Some(c), Some(s)) => Some(c.intersect(&s)),
            (c, s) => c.or(s),
        };
        self.dl.set_clip(c);
        self.ui.set_clip(c);
    }

    pub fn icon(&mut self, r: Rect, icon: Icon, color: Color) {
        let (cx, cy, u) = (r.cx(), r.cy(), r.w.min(r.h) / 24.0);
        let t = 2.2 * u;
        let p = |x: f32, y: f32| [cx + x * u, cy + y * u];
        if icon.fichier().is_some_and(|i| self.text.icone(self.dl, r, i, color)) {
            return;
        }
        match icon {
            // Son fichier vient de disparaître
            Icon::Svg(_) => {}
            Icon::List => {
                for y in [-6.0, 0.0, 6.0] {
                    self.dl.rrect(Rect::new(cx - 8.5 * u - 1.3 * u, cy + (y - 1.3) * u, 2.6 * u, 2.6 * u), 1.3 * u, color);
                    self.dl.line(p(-4.0, y), p(9.0, y), t, color);
                }
            }
            Icon::Sliders => {
                for (y, k) in [(-6.0, 3.0), (0.0, -3.5), (6.0, 2.0)] {
                    self.dl.line(p(-9.0, y), p(9.0, y), 1.6 * u, color);
                    self.dl.rrect(Rect::new(cx + (k - 2.5) * u, cy + (y - 2.5) * u, 5.0 * u, 5.0 * u), 2.5 * u, color);
                }
            }
            Icon::Help => self.centered(r, "?", 0.85 * r.h / self.dp / self.theme.texte, color),
            Icon::Menu => {
                for y in [-6.5, 0.0, 6.5] {
                    self.dl.rrect(Rect::new(cx - 1.7 * u, cy + (y - 1.7) * u, 3.4 * u, 3.4 * u), 1.7 * u, color);
                }
            }
            Icon::Maj => {
                let v = [p(0.0, -9.0), p(8.0, 0.0), p(4.0, 0.0), p(4.0, 8.0), p(-4.0, 8.0), p(-4.0, 0.0), p(-8.0, 0.0)];
                for i in 0..v.len() {
                    self.dl.line(v[i], v[(i + 1) % v.len()], 1.8 * u, color);
                }
            }
            Icon::Effacer => {
                let v = [p(-10.0, 0.0), p(-4.0, -7.0), p(9.0, -7.0), p(9.0, 7.0), p(-4.0, 7.0)];
                for i in 0..v.len() {
                    self.dl.line(v[i], v[(i + 1) % v.len()], 1.8 * u, color);
                }
                self.dl.line(p(-1.0, -3.0), p(5.0, 3.0), 1.8 * u, color);
                self.dl.line(p(5.0, -3.0), p(-1.0, 3.0), 1.8 * u, color);
            }
            Icon::Entree => {
                self.dl.line(p(8.0, -7.0), p(8.0, 2.0), t, color);
                self.dl.line(p(8.0, 2.0), p(-8.0, 2.0), t, color);
                self.dl.line(p(-8.0, 2.0), p(-3.5, -2.5), t, color);
                self.dl.line(p(-8.0, 2.0), p(-3.5, 6.5), t, color);
            }
            Icon::Baisser => {
                self.dl.line(p(-7.0, -3.0), p(0.0, 4.0), t, color);
                self.dl.line(p(0.0, 4.0), p(7.0, -3.0), t, color);
            }
            Icon::Coller => {
                // iconoir--paste-clipboard.svg, ses arrondis en facettes
                let e = 1.8 * u;
                let planche = [p(-3.5, -8.0), p(-6.0, -8.0), p(-7.4, -7.4), p(-8.0, -6.0), p(-8.0, 8.0), p(-7.4, 9.4), p(-6.0, 10.0), p(6.0, 10.0), p(7.4, 9.4), p(8.0, 8.0), p(8.0, -6.0), p(7.4, -7.4), p(6.0, -8.0), p(3.5, -8.0)];
                let pince = [p(-4.0, -5.0), p(-4.0, -7.8), p(-3.1, -8.3), p(-2.3, -10.2), p(0.0, -11.0), p(2.3, -10.2), p(3.1, -8.3), p(4.0, -7.8), p(4.0, -5.0), p(-4.0, -5.0)];
                for l in planche.windows(2).chain(pince.windows(2)) {
                    self.dl.line(l[0], l[1], e, color);
                }
            }
            Icon::Batterie { niveau, charge } => {
                let (w, h, e) = (18.0 * u, 10.0 * u, 1.5 * u);
                let b = Rect::new(cx - w / 2.0 - u, cy - h / 2.0, w, h);
                self.dl.rrect(b, 2.0 * u, color);
                self.dl.rrect(b.inset(e), 1.0 * u, self.theme.couleurs().surface);
                let plein = b.inset(e + u);
                let f = (niveau.min(100) as f32 / 100.0) * plein.w;
                let teinte = if charge { self.theme.couleurs().accent } else if niveau <= 15 { [0xE0, 0x3A, 0x3A, 255] } else { color };
                self.dl.rrect(Rect::new(plein.x, plein.y, f, plein.h), 0.6 * u, teinte);
                self.dl.rrect(Rect::new(b.right(), cy - 2.5 * u, 2.0 * u, 5.0 * u), u, color);
                if charge {
                    let s = self.theme.couleurs().surface;
                    self.dl.line(p(1.0, -5.5), p(-2.0, 0.5), 2.2 * u, s);
                    self.dl.line(p(-2.0, 0.5), p(1.0, 0.5), 2.2 * u, s);
                    self.dl.line(p(1.0, 0.5), p(-2.0, 5.5), 2.2 * u, s);
                }
            }
            Icon::Plus => {
                self.dl.line(p(-8.0, 0.0), p(8.0, 0.0), t, color);
                self.dl.line(p(0.0, -8.0), p(0.0, 8.0), t, color);
            }
            Icon::Dossier => {
                self.dl.rrect(Rect::new(cx - 10.0 * u, cy - 8.5 * u, 9.0 * u, 5.0 * u), 1.5 * u, color);
                self.dl.rrect(Rect::new(cx - 10.0 * u, cy - 5.5 * u, 20.0 * u, 14.0 * u), 2.0 * u, color);
            }
            Icon::Fichier => {
                let e = 1.8 * u;
                let v = [p(-6.5, -9.5), p(2.5, -9.5), p(7.0, -5.0), p(7.0, 9.5), p(-6.5, 9.5)];
                for i in 0..v.len() {
                    self.dl.line(v[i], v[(i + 1) % v.len()], e, color);
                }
                self.dl.line(p(2.5, -9.5), p(2.5, -5.0), e, color);
                self.dl.line(p(2.5, -5.0), p(7.0, -5.0), e, color);
            }
            Icon::Haut => {
                self.dl.line(p(0.0, 8.0), p(0.0, -8.0), t, color);
                self.dl.line(p(-6.5, -1.5), p(0.0, -8.0), t, color);
                self.dl.line(p(6.5, -1.5), p(0.0, -8.0), t, color);
            }
            Icon::Maison => {
                let v = [p(-8.0, 9.0), p(-8.0, -1.0), p(0.0, -9.0), p(8.0, -1.0), p(8.0, 9.0)];
                for i in 0..4 {
                    self.dl.line(v[i], v[i + 1], t, color);
                }
                self.dl.line(p(-9.0, 9.0), p(9.0, 9.0), t, color);
                self.dl.rrect(Rect::new(cx - 2.5 * u, cy + 3.0 * u, 5.0 * u, 6.0 * u), 0.8 * u, color);
            }
            Icon::Reflow => {
                // Les proportions de res/drawable/ic_foreground.xml
                for (x, y, w, h) in [(-9.0, -9.0, 8.2, 18.0), (0.8, -9.0, 8.2, 6.6), (0.8, -0.8, 8.2, 9.8)] {
                    self.dl.rrect(Rect::new(cx + x * u, cy + y * u, w * u, h * u), 1.9 * u, color);
                }
            }
            Icon::Accueil => {
                for i in 0..9 {
                    let (x, y) = ((i % 3) as f32 * 7.0 - 7.0, (i / 3) as f32 * 7.0 - 7.0);
                    self.dl.rrect(Rect::new(cx + (x - 2.0) * u, cy + (y - 2.0) * u, 4.0 * u, 4.0 * u), 1.0 * u, color);
                }
            }
            Icon::ScinderColonnes | Icon::ScinderLignes => {
                let b = Rect::new(cx - 10.0 * u, cy - 8.0 * u, 20.0 * u, 16.0 * u);
                self.dl.rrect(b, 2.5 * u, color);
                self.dl.rrect(b.inset(1.8 * u), 1.2 * u, self.theme.couleurs().surface);
                if icon == Icon::ScinderColonnes {
                    self.dl.line(p(0.0, -8.0), p(0.0, 8.0), 1.8 * u, color);
                } else {
                    self.dl.line(p(-10.0, 0.0), p(10.0, 0.0), 1.8 * u, color);
                }
            }
            Icon::Horloge => {
                let v = |i: usize| {
                    let (s, c) = (i as f32 * std::f32::consts::TAU / 20.0).sin_cos();
                    p(9.0 * s, -9.0 * c)
                };
                for i in 0..20 {
                    self.dl.line(v(i), v(i + 1), t, color);
                }
                self.dl.line(p(0.0, 0.0), p(0.0, -5.5), t, color);
                self.dl.line(p(0.0, 0.0), p(4.0, 2.5), t, color);
            }
            Icon::Lecture => {
                let v = [p(-5.5, -8.0), p(8.0, 0.0), p(-5.5, 8.0)];
                for i in 0..3 {
                    self.dl.line(v[i], v[(i + 1) % 3], t, color);
                }
            }
            Icon::Pause => {
                for x in [-6.5, 2.5] {
                    self.dl.rrect(Rect::new(cx + x * u, cy - 8.0 * u, 4.0 * u, 16.0 * u), 1.2 * u, color);
                }
            }
            Icon::Son | Icon::Muet => {
                let v = [(-10.0, -3.5), (-6.0, -3.5), (0.0, -8.5), (0.0, 8.5), (-6.0, 3.5), (-10.0, 3.5)];
                for i in 0..v.len() {
                    let (a, b) = (v[i], v[(i + 1) % v.len()]);
                    self.dl.line(p(a.0, a.1), p(b.0, b.1), t, color);
                }
                if icon == Icon::Muet {
                    self.dl.line(p(4.0, -3.0), p(10.0, 3.0), t, color);
                    self.dl.line(p(4.0, 3.0), p(10.0, -3.0), t, color);
                } else {
                    for r in [4.5, 9.0] {
                        self.dl.secteur(p(0.5, 0.0), r * u, r * u + t, -0.8, 0.8, 0.0, color);
                    }
                }
            }
            Icon::PleinEcran => {
                for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                    self.dl.line(p(9.0 * x, 9.0 * y), p(3.5 * x, 9.0 * y), t, color);
                    self.dl.line(p(9.0 * x, 9.0 * y), p(9.0 * x, 3.5 * y), t, color);
                }
            }
            Icon::Pixels | Icon::Module(_) => {
                let motif = match icon {
                    Icon::Module(m) => std::array::from_fn(|j| std::array::from_fn(|i| (brasser(m, 6 * j + i) % 10) as u8)),
                    _ => PIXELS,
                };
                let c = self.couleurs();
                // Sur une pastille active, le fond est déjà l'accent : les pixels vont
                // alors de la couleur du dessus vers l'accent, sans s'y fondre
                let autre = if color == c.sur_accent { melange(color, c.accent, 0.6) } else { c.pale };
                // Des pixels entiers à l'écran, pour des bords nets
                let k = (r.w.min(r.h) / 6.0).floor().max(1.0);
                let (x0, y0) = ((cx - 3.0 * k).round(), (cy - 3.0 * k).round());
                for (j, rang) in motif.iter().enumerate() {
                    for (i, part) in rang.iter().enumerate() {
                        self.dl.rrect(Rect::new(x0 + i as f32 * k, y0 + j as f32 * k, k, k), 0.0, melange(color, autre, *part as f32 / 9.0));
                    }
                }
            }
            Icon::Close => {
                self.dl.line(p(-6.0, -6.0), p(6.0, 6.0), t, color);
                self.dl.line(p(6.0, -6.0), p(-6.0, 6.0), t, color);
            }
        }
    }

    /// Bouton flottant à icône, carré de la taille des commandes, à partir de (x, y).
    pub fn pastille(&mut self, id: Id, x: f32, y: f32, icon: Icon, active: bool) -> bool {
        let h = self.commande();
        let r = Rect::new(x, y, h, h);
        let c = self.couleurs();
        let clicked = self.ui.click(id, r, None);
        let pressed = self.ui.pressed(id);
        let rayon = self.theme.rayon(h);
        self.ombre(r, rayon, 8.0);
        let bg = if active { c.accent } else if pressed { c.puce } else { c.surface };
        self.dl.rrect(r, rayon, bg);
        let inset = (self.pad() * 0.6).min(r.w * 0.35);
        self.icon(r.inset(inset), icon, if active { c.sur_accent } else { c.accent });
        clicked
    }

    /// Pastille aplatie, pour une barre : carrée, sans marge ni ombre.
    pub fn pastille_plate(&mut self, id: Id, r: Rect, icon: Icon, active: bool) -> bool {
        let c = self.couleurs();
        let clicked = self.ui.click(id, r, None);
        if active {
            self.dl.rrect(r, 0.0, c.accent);
        } else if self.ui.pressed(id) {
            self.dl.rrect(r, 0.0, c.puce);
        }
        let inset = (self.pad() * 0.6).min(r.w * 0.35);
        self.icon(r.inset(inset), icon, if active { c.sur_accent } else { c.accent });
        clicked
    }

    /// Pilule flottante, à la taille des commandes, à partir de (x, y).
    pub fn pill(&mut self, id: Id, x: f32, y: f32, label: &str, active: bool) -> bool {
        let r = Rect::new(x, y, self.pill_width(label), self.commande());
        let c = self.couleurs();
        let clicked = self.ui.click(id, r, None);
        let pressed = self.ui.pressed(id);
        let rayon = self.theme.rayon(r.h);
        self.ombre(r, rayon, 6.0);
        self.dl.rrect(r, rayon, if active { c.accent } else if pressed { c.puce } else { c.surface });
        self.centered(r, label, 15.0, if active { c.sur_accent } else { c.texte });
        clicked
    }

    pub fn pill_width(&mut self, label: &str) -> f32 {
        self.measure(label, 15.0) + 2.0 * self.pad()
    }

    /// Rangée d'onglets, à la taille des commandes, à partir de (x, y). Renvoie
    /// l'onglet choisi.
    pub fn tabs(&mut self, id: Id, x: f32, y: f32, labels: &[&str], selected: usize) -> usize {
        let (mut x, mut result) = (x, selected);
        let (h, c) = (self.commande(), self.couleurs());
        for (i, label) in labels.iter().enumerate() {
            let w = self.measure(label, 15.0) + 2.0 * self.pad();
            let t = Rect::new(x, y, w, h);
            if self.ui.click(sub_id(id, i), t, None) {
                result = i;
            }
            let on = i == selected;
            self.dl.rrect(t, self.theme.rayon(h), if on { c.accent } else { c.puce });
            self.centered(t, label, 15.0, if on { c.sur_accent } else { c.texte });
            x += w + (self.theme.marge * 0.6 * self.dp).round();
        }
        result
    }

    pub fn body(&mut self, id: Id, rect: Rect, scrolls: &Scrolls) -> Body {
        self.ui.region_add(id, rect, Sense::Scroll);
        let delta = self.ui.take_scroll(id);
        let (off, content) = scrolls.get(&id).copied().unwrap_or((0.0, 0.0));
        let off = (off - delta).clamp(0.0, (content - rect.h).max(0.0));
        self.clip(Some(rect));
        let pad = 14.0 * self.dp;
        Body { x: rect.x + pad, w: rect.w - 2.0 * pad, y: rect.y + 8.0 * self.dp - off, bord: pad, top: rect.y - off, plein: None, id, rect }
    }

    /// Un corps posé sur une surface graphique : il ne défile pas, et laisse passer le doigt
    /// entre ses éléments.
    pub fn calque(&mut self, id: Id, rect: Rect) -> Body {
        self.clip(Some(rect));
        let pad = 14.0 * self.dp;
        Body { x: rect.x + pad, w: rect.w - 2.0 * pad, y: rect.y + 8.0 * self.dp, bord: 8.0 * self.dp, top: rect.y, plein: None, id, rect }
    }

    pub fn body_end(&mut self, b: Body, scrolls: &mut Scrolls) {
        self.clip(None);
        let content = b.y - b.top + if b.plein == Some(b.y) { 0.0 } else { 12.0 * self.dp };
        let off = b.rect.y - b.top;
        scrolls.insert(b.id, (off, content));
        if content > b.rect.h {
            let h = (b.rect.h * b.rect.h / content).max(32.0 * self.dp);
            let y = b.rect.y + off / (content - b.rect.h) * (b.rect.h - h);
            self.dl.rrect(Rect::new(b.rect.right() - 6.0 * self.dp, y, 3.0 * self.dp, h), 1.5 * self.dp, [0x6C, 0x6C, 0x80, 120]);
        }
    }

    pub fn section(&mut self, b: &mut Body, title: &str) {
        b.y += 10.0 * self.dp;
        let c = self.couleurs();
        self.label(b.x, b.y + 12.0 * self.dp * self.theme.texte, title, 12.5, c.pale);
        b.y += (10.0 + 18.0 * self.theme.texte) * self.dp;
    }

    pub fn paragraph(&mut self, b: &mut Body, s: &str) {
        let (px, c, k) = (self.px(15.0), self.couleurs(), self.theme.texte);
        for line in self.text.wrap(s, px, b.w) {
            self.label(b.x, b.y + 11.0 * self.dp * k, &line, 15.0, c.texte);
            b.y += 22.0 * self.dp * k;
        }
        b.y += 8.0 * self.dp;
    }

    /// Un long texte, coupé d'avance pour `ligne_lue`.
    pub fn couper(&mut self, s: &str, taille: f32, w: f32) -> Vec<String> {
        let px = self.px(taille);
        self.text.wrap(s, px, w)
    }

    /// Une ligne d'un long texte ; hors de la vue, elle garde seulement sa place.
    pub fn ligne_lue(&mut self, b: &mut Body, s: &str, pale: bool) {
        let c = self.couleurs();
        let (haut, taille, teinte) = if pale { (19.0, 13.0, c.pale) } else { (22.0, 15.0, c.texte) };
        let h = haut * self.dp * self.theme.texte;
        if b.y + h > b.rect.y && b.y < b.rect.bottom() {
            self.label(b.x, b.y + h / 2.0, s, taille, teinte);
        }
        b.y += h;
    }

    /// Un texte à lire de loin : aussi grand que la largeur le permet, par paliers, puis sur
    /// plusieurs lignes. `cote` : 0 à gauche, 0,5 au centre, 1 à droite. Vide, il garde sa place.
    pub fn grand_texte(&mut self, b: &mut Body, s: &str, cote: f32) {
        // Mesuré à la taille courante : les autres paliers n'ont pas à être dessinés pour rien
        let large = s.lines().map(|l| self.measure(l, 16.0)).fold(0.0, f32::max);
        let palier = GRANDS.into_iter().find(|t| large * t / 16.0 <= b.w);
        let taille = palier.unwrap_or(GRANDS[GRANDS.len() - 1]);
        let (px, c) = (self.px(taille), self.couleurs());
        let mut lignes: Vec<String> = match palier {
            Some(_) => s.lines().map(str::to_string).collect(),
            None => s.lines().flat_map(|l| self.text.wrap(l, px, b.w)).collect(),
        };
        if lignes.is_empty() {
            lignes.push(String::new());
        }
        // Une ligne seule garde la hauteur du premier palier : ce qui suit ne bouge pas quand
        // elle rétrécit
        let h = 1.25 * if lignes.len() == 1 { self.px(GRANDS[0]) } else { px };
        for l in &lignes {
            let reste = (b.w - self.measure(l, taille)).max(0.0);
            self.label(b.x + reste * cote, b.y + h / 2.0, l, taille, c.texte);
            b.y += h;
        }
        b.y = (b.y + 6.0 * self.dp).round();
    }

    /// Une rubrique : son titre bord à bord, un chevron à droite, vers le bas quand elle est
    /// dépliée. Vrai à l'appui.
    pub fn rubrique(&mut self, b: &mut Body, id: Id, titre: &str, ouverte: bool) -> bool {
        self.entete(b, id, Entete { titre, ..Entete::default() }, ouverte)
    }

    /// Le titre d'une rubrique, avec une icône, une suite en pâle et un état à droite. Si la place
    /// manque, le titre passe avant la suite et l'état, sauf si celui-ci alerte.
    pub fn entete(&mut self, b: &mut Body, id: Id, e: Entete, ouverte: bool) -> bool {
        let r = b.bande((self.theme.ligne * self.dp).round());
        let (c, u) = (self.couleurs(), self.dp);
        let touche = self.ui.click(id, r, Some(b.id));
        if self.ui.pressed(id) {
            self.dl.rrect(r.inset(2.0 * u), self.theme.rayon(r.h) * 0.45, c.puce);
        }
        let mut x = b.x;
        if let Some(i) = e.icone {
            let cote = (r.h * 0.5).round();
            self.icon(Rect::new(x, r.cy() - cote / 2.0, cote, cote), i, c.accent);
            x += cote + 10.0 * u;
        }
        let mut fin = b.x + b.w - 26.0 * u;
        let titre = self.measure(e.titre, 16.0);
        let w = self.measure(e.etat, 13.0);
        if !e.etat.is_empty() && (e.alerte || x + titre + 10.0 * u + w <= fin) {
            self.label(fin - w, r.cy(), e.etat, 13.0, if e.alerte { c.accent } else { c.pale });
            fin -= w + 10.0 * u;
        }
        let coupe = x + titre > fin;
        if coupe {
            self.clip(Some(Rect::new(x, r.y, (fin - x).max(0.0), r.h).intersect(&b.rect())));
        }
        self.label(x, r.cy(), e.titre, 16.0, if ouverte { c.accent } else { c.texte });
        if coupe {
            self.clip(Some(b.rect()));
        }
        x += titre + 8.0 * u;
        if !e.suite.is_empty() && x + self.measure(e.suite, 13.0) <= fin {
            self.label(x, r.cy(), e.suite, 13.0, c.pale);
        }
        let (x, y, col) = (b.x + b.w - 10.0 * u, r.cy(), if ouverte { c.accent } else { c.pale });
        let v = if ouverte { [[-6.0, -3.0], [0.0, 3.0], [6.0, -3.0]] } else { [[-3.0, -6.0], [3.0, 0.0], [-3.0, 6.0]] }.map(|p| [x + p[0] * u, y + p[1] * u]);
        self.dl.line(v[0], v[1], 2.0 * u, col);
        self.dl.line(v[1], v[2], 2.0 * u, col);
        self.dl.rrect(Rect::new(b.x, r.bottom() - 1.0, b.w, 1.0), 0.0, c.ligne);
        b.y += r.h + if ouverte { 6.0 * u } else { 0.0 };
        touche
    }

    /// Des actions en texte, rangées à droite ; elles vont à la ligne quand la largeur manque.
    /// Rend celle qu'on vient de toucher.
    pub fn liens(&mut self, b: &mut Body, id: Id, noms: &[&str]) -> Option<usize> {
        let (h, c, pad) = (self.commande(), self.couleurs(), 8.0 * self.dp);
        let larges: Vec<f32> = noms.iter().map(|n| self.measure(n, 15.0) + 2.0 * pad).collect();
        let (mut i, mut touche) = (0, None);
        while i < noms.len() {
            let (mut fin, mut w) = (i + 1, larges[i]);
            while fin < noms.len() && w + larges[fin] <= b.w + pad {
                w += larges[fin];
                fin += 1;
            }
            // Le texte, et non sa marge, s'aligne sur le bord de la colonne
            let mut x = b.x + b.w + pad - w;
            for j in i..fin {
                let (r, k) = (Rect::new(x, b.y, larges[j], h), sub_id(id, j));
                if self.ui.click(k, r, Some(b.id)) {
                    touche = Some(j);
                }
                if self.ui.pressed(k) {
                    self.dl.rrect(r, self.theme.rayon(h) * 0.45, c.puce);
                }
                self.centered(r, noms[j], 15.0, c.accent);
                x += larges[j];
            }
            b.y += h;
            i = fin;
        }
        touche
    }

    /// Une valeur positive réglée chiffre par chiffre, comme un cadenas à code : chacun entre un
    /// chevron au-dessus (+1) et un au-dessous (−1), et tourne de 9 à 0 sans retenue. Rend la
    /// nouvelle valeur si elle a changé.
    pub fn molettes(&mut self, b: &mut Body, id: Id, label: &str, unite: &str, valeur: f64, entiers: usize, decimales: usize) -> Option<f64> {
        let (c, d) = (self.couleurs(), self.dp);
        let entiers = entiers.clamp(1, 9);
        let decimales = decimales.min(9 - entiers);
        let n = entiers + decimales;
        let ecart = (2.0 * d).round();
        let virgule = if decimales > 0 { self.measure(",", 13.0) + 2.0 * ecart } else { 0.0 };
        let suite = virgule + self.measure(unite, 16.0) + ecart;
        // Deux fois plus petites qu'une commande ; moins, si la place manque
        let place = (b.w - suite) / n as f32 - ecart;
        let col = (self.commande() * 0.5).min(place).max(8.0 * d).round();
        let hc = (self.commande() * 0.35).round();
        let largeur = n as f32 * (col + ecart) + suite;
        let h = hc * 2.0 + col;
        // L'intitulé à gauche, à la ligne dans la largeur laissée par les molettes. Un mot trop
        // long n'est pas coupé : l'intitulé rétrécit un peu, sinon il passe au-dessus
        let place = b.w - largeur - 2.0 * ecart;
        let mut mot = |taille: f32| label.split_whitespace().map(|m| self.measure(m, taille)).fold(0.0, f32::max);
        let grand = mot(16.0);
        let reduit = if grand > place { (16.0 * place / grand).floor().clamp(12.0, 16.0) } else { 16.0 };
        let dessus = mot(reduit) > place;
        let taille = if dessus { 16.0 } else { reduit };
        let px = self.px(taille);
        let lignes = self.text.wrap(label, px, if dessus { b.w } else { place });
        let pas = (22.0 * d * self.theme.texte * taille / 16.0).round();
        let ht = lignes.len() as f32 * pas;
        let total = if dessus { h + ht } else { h.max(ht) };
        let (y0, yt) = if dessus { (b.y + ecart + ht, b.y + ecart) } else { (b.y + ecart + (total - h) / 2.0, b.y + ecart + (total - ht) / 2.0) };
        for (k, l) in lignes.iter().enumerate() {
            self.label(b.x, yt + (k as f32 + 0.5) * pas, l, taille, c.texte);
        }
        let m = 10f64.powi(decimales as i32);
        // Une valeur absurde se montre comme zéro
        let mut v = (valeur * m).round().clamp(0.0, 10f64.powi(n as i32) - 1.0) as i64;
        let mut change = false;
        let mut x = b.x + b.w - largeur;
        for i in 0..n {
            if i == entiers {
                self.centered(Rect::new(x - ecart, y0 + hc, virgule, col), ",", 13.0, c.texte);
                x += virgule;
            }
            let poids = 10i64.pow((n - 1 - i) as u32);
            let mut chiffre = v / poids % 10;
            let (haut, bas) = (Rect::new(x, y0, col, hc), Rect::new(x, y0 + hc + col, col, hc));
            for (r, k, sens) in [(haut, 0, 1i64), (bas, 1, 9)] {
                let k = sub_id(id, 2 * i + k);
                if self.ui.click(k, r, Some(b.id)) {
                    let neuf = (chiffre + sens) % 10;
                    v += (neuf - chiffre) * poids;
                    (chiffre, change) = (neuf, true);
                }
                if self.ui.pressed(k) {
                    self.dl.rrect(r, self.theme.rayon(r.h), c.ligne);
                }
                let (w2, h2) = (col * 0.22, if sens == 1 { -hc * 0.18 } else { hc * 0.18 });
                let pointe = [r.cx(), r.cy() + h2];
                self.dl.line([r.cx() - w2, r.cy() - h2], pointe, 1.5 * d, c.accent);
                self.dl.line(pointe, [r.cx() + w2, r.cy() - h2], 1.5 * d, c.accent);
            }
            let r = Rect::new(x, y0 + hc, col, col);
            self.dl.rrect(r, self.theme.rayon(col) * 0.5, c.puce);
            self.centered(r, &chiffre.to_string(), 13.0, c.texte);
            x += col + ecart;
        }
        self.label(x, y0 + hc + col / 2.0, unite, 16.0, c.pale);
        b.y += total + 2.0 * ecart;
        change.then(|| v as f64 / m)
    }

    /// Ligne de liste bord à bord. Renvoie vrai à l'appui.
    pub fn row(&mut self, b: &mut Body, id: Id, label: &str, swatch: Option<Color>, selected: bool) -> bool {
        let r = b.bande((self.theme.ligne * self.dp).round());
        let c = self.couleurs();
        let clicked = self.ui.click(id, r, Some(b.id));
        if self.ui.pressed(id) || selected {
            self.dl.rrect(r.inset(2.0 * self.dp), self.theme.rayon(r.h) * 0.45, c.puce);
        }
        let mut x = b.x;
        if let Some(sw) = swatch {
            let s = 22.0 * self.dp;
            self.dl.rrect(Rect::new(x, r.cy() - s / 2.0, s, s), 6.0 * self.dp * self.theme.arrondi.max(0.2), sw);
            x += s + 12.0 * self.dp;
        }
        self.label(x, r.cy(), label, 16.0, if selected { c.accent } else { c.texte });
        b.y += r.h;
        clicked
    }

    /// Une ligne avec une icône et un détail à droite. Le libellé trop long se coupe avant lui.
    /// `aligne` : sans icône, sa place reste.
    #[allow(clippy::too_many_arguments)]
    pub fn row_icone(&mut self, b: &mut Body, id: Id, icone: Option<Icon>, aligne: bool, label: &str, detail: &str, selected: bool) -> bool {
        let r = b.bande((self.theme.ligne * self.dp).round());
        let c = self.couleurs();
        let clicked = self.ui.click(id, r, Some(b.id));
        if self.ui.pressed(id) || selected {
            self.dl.rrect(r.inset(2.0 * self.dp), self.theme.rayon(r.h) * 0.45, c.puce);
        }
        let mut x = b.x;
        let s = (22.0 * self.dp).round();
        if let Some(i) = icone {
            self.icon(Rect::new(x, r.cy() - s / 2.0, s, s), i, c.accent);
        }
        if aligne || icone.is_some() {
            x += s + 12.0 * self.dp;
        }
        let mut droite = b.x + b.w;
        if !detail.is_empty() {
            self.text_right(droite, r.cy(), detail, 13.0, c.pale);
            droite -= self.measure(detail, 13.0) + 12.0 * self.dp;
        }
        let label = self.abreger(label, 16.0, droite - x);
        self.label(x, r.cy(), &label, 16.0, if selected { c.accent } else { c.texte });
        b.y += r.h;
        clicked
    }

    /// `s`, ou son début suivi de « … » s'il dépasse `w`.
    pub fn abreger(&mut self, s: &str, size: f32, w: f32) -> String {
        if self.measure(s, size) <= w {
            return s.to_string();
        }
        let (px, mut reste, mut t) = (self.px(size), w - self.measure("…", size), String::new());
        for ch in s.chars() {
            reste -= self.text.avance(ch, px, false);
            if reste < 0.0 {
                break;
            }
            t.push(ch);
        }
        t.truncate(t.trim_end().len());
        t + "…"
    }

    pub fn toggle(&mut self, b: &mut Body, id: Id, label: &str, value: &mut bool) {
        let r = Rect::new(b.x, b.y, b.w, (self.theme.ligne * self.dp).round());
        let c = self.couleurs();
        if self.ui.click(id, r, Some(b.id)) {
            *value = !*value;
        }
        self.label(b.x, r.cy(), label, 16.0, c.texte);
        let (w, h) = (46.0 * self.dp, 26.0 * self.dp);
        let track = Rect::new(r.right() - w, r.cy() - h / 2.0, w, h);
        let rt = self.theme.rayon(h);
        self.dl.rrect(track, rt, if *value { c.accent } else { c.ligne });
        let k = h - 6.0 * self.dp;
        let kx = if *value { track.right() - k - 3.0 * self.dp } else { track.x + 3.0 * self.dp };
        self.dl.rrect(Rect::new(kx, track.y + 3.0 * self.dp, k, k), self.theme.rayon(k), if *value { c.sur_accent } else { c.surface });
        b.y += r.h;
    }

    /// Curseur. Un toucher le place, un glissement de côté le tire ; vers le haut ou le bas, la
    /// colonne défile.
    pub fn slider(&mut self, b: &mut Body, id: Id, label: &str, shown: &str, value: &mut f32, lo: f32, hi: f32) {
        let r = Rect::new(b.x, b.y, b.w, (64.0 * self.dp * self.theme.texte.max(1.0)).round());
        let c = self.couleurs();
        let ty = r.y + 16.0 * self.dp * self.theme.texte;
        self.label(r.x, ty, label, 16.0, c.texte);
        self.text_right(r.right(), ty, shown, 14.0, c.pale);
        let track_y = r.bottom() - 20.0 * self.dp;
        let knob = 11.0 * self.dp;
        let (x0, x1) = (r.x + knob, r.right() - knob);
        if let Some(x) = self.ui.curseur(id, r, b.id) {
            *value = lo + ((x - x0) / (x1 - x0)).clamp(0.0, 1.0) * (hi - lo);
        }
        let t = 4.0 * self.dp;
        let at = x0 + (*value - lo) / (hi - lo) * (x1 - x0);
        self.dl.rrect(Rect::new(x0, track_y - t / 2.0, x1 - x0, t), t / 2.0, c.ligne);
        self.dl.rrect(Rect::new(x0, track_y - t / 2.0, at - x0, t), t / 2.0, c.accent);
        let grow = if self.ui.pressed(id) { 2.0 * self.dp } else { 0.0 };
        self.dl.rrect(Rect::new(at - knob - grow, track_y - knob - grow, 2.0 * (knob + grow), 2.0 * (knob + grow)), self.theme.rayon(2.0 * (knob + grow)), c.accent);
        b.y += r.h;
    }

    pub fn button(&mut self, b: &mut Body, id: Id, label: &str) -> bool {
        self.button_icone(b, id, None, label)
    }

    /// Un bouton de la colonne, avec une icône devant son texte.
    pub fn button_icone(&mut self, b: &mut Body, id: Id, icone: Option<Icon>, label: &str) -> bool {
        let r = Rect::new(b.x, b.y + (self.theme.marge * 0.4 * self.dp).round(), b.w, self.commande());
        let c = self.couleurs();
        let clicked = self.ui.click(id, r, Some(b.id));
        self.dl.rrect(r, self.theme.rayon(r.h), if self.ui.pressed(id) { c.ligne } else { c.puce });
        // Trop long, comme le nom de ce qui se compile, il est abrégé
        let large = r.w - 2.0 * self.theme.padding * self.dp - if icone.is_some() { r.h * 0.5 + 8.0 * self.dp } else { 0.0 };
        let label = &self.abreger(label, 15.0, large);
        match icone {
            None => self.centered(r, label, 15.0, c.accent),
            Some(i) => {
                let (cote, texte) = ((r.h * 0.5).round(), self.measure(label, 15.0));
                let ecart = if label.is_empty() { 0.0 } else { 8.0 * self.dp };
                let x = r.cx() - (cote + ecart + texte) / 2.0;
                self.icon(Rect::new(x, r.cy() - cote / 2.0, cote, cote), i, c.accent);
                self.text_at(x + cote + ecart, r.cy(), label, 15.0, c.accent);
            }
        }
        b.y += r.h + (self.theme.marge * 1.2 * self.dp).round();
        clicked
    }

    /// Des onglets dans la colonne : ils vont à la ligne quand la largeur manque. Rend celui
    /// qu'on vient de toucher.
    pub fn onglets(&mut self, b: &mut Body, id: Id, noms: &[String], choisi: usize) -> Option<usize> {
        let (h, c, ecart) = (self.commande(), self.couleurs(), (self.theme.marge * 0.6 * self.dp).round());
        let (mut x, mut touche) = (b.x, None);
        b.y += ecart;
        for (i, nom) in noms.iter().enumerate() {
            let w = (self.measure(nom, 15.0) + 2.0 * self.pad()).min(b.w);
            if x > b.x && x + w > b.x + b.w {
                x = b.x;
                b.y += h + ecart;
            }
            let (r, k) = (Rect::new(x, b.y, w, h), sub_id(id, i));
            if self.ui.click(k, r, Some(b.id)) {
                touche = Some(i);
            }
            let fond = if i == choisi { c.accent } else if self.ui.pressed(k) { c.ligne } else { c.puce };
            self.dl.rrect(r, self.theme.rayon(h), fond);
            self.centered(r, nom, 15.0, if i == choisi { c.sur_accent } else { c.texte });
            x += w + ecart;
        }
        b.y += h + ecart;
        touche
    }
}
