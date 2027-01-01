//! Texte : polices du système, glyphes dessinés à la demande dans un atlas.
//! Aucun appel OpenGL : le moteur de rendu envoie l'atlas quand `dirty` est levé.

use crate::draw::{Color, DrawList, Rect};
use std::collections::HashMap;

pub const ATLAS: usize = 1024;
const FONTS: [&str; 3] = ["/system/fonts/RobotoStatic-Regular.ttf", "/system/fonts/Roboto-Regular.ttf", "/system/fonts/DroidSans.ttf"];
/// La police à chasse fixe, pour les lignes d'état ; à défaut, la police principale.
const MONO: [&str; 3] = ["/system/fonts/DroidSansMono.ttf", "/system/fonts/RobotoMono-Regular.ttf", "/system/fonts/CutiveMono.ttf"];

#[derive(Clone, Copy)]
struct Glyph {
    rect: Rect, // relatif au point de base
    uv0: [f32; 2],
    uv1: [f32; 2],
    advance: f32,
}

pub struct Text {
    font: Option<fontdue::Font>,
    mono: Option<fontdue::Font>,
    glyphs: HashMap<(char, u32, bool), Glyph>,
    /// Les icônes des fichiers, par rang et par côté ; et le jeu dont elles viennent.
    icones: HashMap<(u32, usize), Option<Glyph>>,
    jeu: u32,
    pub atlas: Vec<u8>,
    pub dirty: bool,
    shelf: (usize, usize, usize), // x, y, hauteur de la rangée courante
    /// Un glyphe n'a pas trouvé de place ; et les images dessinées depuis le dernier atlas neuf.
    plein: bool,
    images: u32,
    /// Change avec chaque atlas neuf : un dessin gardé d'avant n'y retrouverait pas ses lettres.
    pub generation: u32,
}

impl Text {
    /// Sans police lisible, l'application reste utilisable, le texte n'est simplement pas dessiné.
    pub fn new() -> Text {
        let charger = |chemins: &[&str]| {
            chemins.iter().find_map(|p| {
                let bytes = std::fs::read(p).ok()?;
                fontdue::Font::from_bytes(bytes, fontdue::FontSettings::default()).ok()
            })
        };
        let (font, mono) = (charger(&FONTS), charger(&MONO));
        Text { font, mono, glyphs: HashMap::new(), icones: HashMap::new(), jeu: 0, atlas: vec![0; ATLAS * ATLAS], dirty: true, shelf: (1, 1, 0), plein: false, images: 0, generation: 0 }
    }

    /// À chaque image, avant de dessiner : vide l'atlas s'il est plein. Les tailles et les
    /// caractères qui ne servent plus rendent ainsi leur place.
    pub fn renouveler(&mut self) {
        self.images = self.images.saturating_add(1);
        let jeu = crate::icones::version();
        // Une seule image qui n'y tiendrait pas ne doit pas le vider sans fin
        if (self.plein && self.images > 60) || self.jeu != jeu {
            self.jeu = jeu;
            self.icones.clear();
            self.glyphs.clear();
            self.atlas.fill(0);
            (self.shelf, self.plein, self.images, self.dirty) = ((1, 1, 0), false, 0, true);
            self.generation = self.generation.wrapping_add(1);
        }
    }

    fn glyph(&mut self, c: char, px: f32, mono: bool) -> Option<Glyph> {
        let key = (c, px.to_bits(), mono);
        if let Some(g) = self.glyphs.get(&key) {
            return Some(*g);
        }
        let font = if mono { self.mono.as_ref().or(self.font.as_ref()) } else { self.font.as_ref() };
        let (m, bitmap) = font?.rasterize(c, px);
        let (w, h) = (m.width, m.height);
        let (uv0, uv1) = self.loger(w, h, &bitmap)?;
        let g = Glyph { rect: Rect::new(m.xmin as f32, -(m.ymin as f32) - h as f32, w as f32, h as f32), uv0, uv1, advance: m.advance_width };
        self.glyphs.insert(key, g);
        Some(g)
    }

    /// Donne sa place à une image dans l'atlas, et rend ses deux coins.
    fn loger(&mut self, w: usize, h: usize, bitmap: &[u8]) -> Option<([f32; 2], [f32; 2])> {
        let (mut x, mut y, mut row) = self.shelf;
        if x + w + 1 >= ATLAS {
            (x, y, row) = (1, y + row + 1, 0);
        }
        if y + h + 1 >= ATLAS {
            // Atlas plein : le glyphe manque jusqu'à ce que `renouveler` lui fasse de la place
            if !std::mem::replace(&mut self.plein, true) {
                crate::android::reveiller();
            }
            return None;
        }
        for line in 0..h {
            let at = (y + line) * ATLAS + x;
            self.atlas[at..at + w].copy_from_slice(&bitmap[line * w..(line + 1) * w]);
        }
        self.shelf = (x + w + 1, y, row.max(h));
        self.dirty = true;
        let t = ATLAS as f32;
        Some(([x as f32 / t, y as f32 / t], [(x + w) as f32 / t, (y + h) as f32 / t]))
    }

    /// Dessine l'icône de ce rang au milieu de `r`, aussi grande qu'il le permet. Faux si son
    /// fichier n'est plus là.
    pub fn icone(&mut self, dl: &mut DrawList, r: Rect, rang: u32, color: Color) -> bool {
        // Au quart de l'atlas, une icône y laisse encore de la place aux lettres
        let n = (r.w.min(r.h).round().max(1.0) as usize).min(ATLAS / 4);
        let g = match self.icones.get(&(rang, n)) {
            Some(g) => *g,
            None => {
                let image = crate::icones::image(rang, n);
                let connue = image.is_some();
                let g = image.and_then(|i| self.loger(n, n, &i)).map(|(uv0, uv1)| Glyph { rect: Rect::new(0.0, 0.0, n as f32, n as f32), uv0, uv1, advance: 0.0 });
                // Sans place, elle manque jusqu'à ce que `renouveler` lui en fasse
                if connue && g.is_none() {
                    return true;
                }
                self.icones.insert((rang, n), g);
                g
            }
        };
        if let Some(g) = g {
            let cote = r.w.min(r.h).round();
            dl.glyph(Rect::new((r.cx() - cote / 2.0).round(), (r.cy() - cote / 2.0).round(), cote, cote), g.uv0, g.uv1, color);
        }
        g.is_some()
    }

    pub fn measure(&mut self, s: &str, px: f32) -> f32 {
        self.mesurer(s, px, false)
    }

    /// `mono` : la police à chasse fixe.
    pub fn mesurer(&mut self, s: &str, px: f32, mono: bool) -> f32 {
        s.chars().map(|c| self.avance(c, px, mono)).sum()
    }

    /// La place d'un seul caractère.
    pub fn avance(&mut self, c: char, px: f32, mono: bool) -> f32 {
        self.glyph(c, px, mono).map_or(px * 0.55, |g| g.advance)
    }

    /// Décalage entre le centre d'une ligne et son point de base.
    pub fn center_offset(&self, px: f32) -> f32 {
        match self.font.as_ref().and_then(|f| f.horizontal_line_metrics(px)) {
            Some(m) => (m.ascent + m.descent) / 2.0,
            None => px * 0.35,
        }
    }

    pub fn draw(&mut self, dl: &mut DrawList, x: f32, baseline: f32, s: &str, px: f32, color: Color) {
        self.dessiner(dl, x, baseline, s, px, color, false);
    }

    /// `mono` : la police à chasse fixe.
    #[allow(clippy::too_many_arguments)]
    pub fn dessiner(&mut self, dl: &mut DrawList, x: f32, baseline: f32, s: &str, px: f32, color: Color, mono: bool) {
        let (mut pen, base) = (x, baseline.round());
        for c in s.chars() {
            if let Some(g) = self.glyph(c, px, mono) {
                if g.rect.w > 0.0 {
                    let r = Rect::new((pen + g.rect.x).round(), base + g.rect.y, g.rect.w, g.rect.h);
                    dl.glyph(r, g.uv0, g.uv1, color);
                }
                pen += g.advance;
            }
        }
    }

    /// Découpe `s` en lignes de largeur `w` au plus, aux espaces ; un mot trop long, comme un
    /// chemin, est coupé après une barre oblique, ou n'importe où.
    pub fn wrap(&mut self, s: &str, px: f32, w: f32) -> Vec<String> {
        let mut lines = Vec::new();
        let mut line = String::new();
        for word in s.split_whitespace() {
            let candidate = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
            if self.measure(&candidate, px) > w && !line.is_empty() {
                lines.push(std::mem::replace(&mut line, word.to_string()));
            } else {
                line = candidate;
            }
            if self.measure(&line, px) > w {
                let mut m = String::new();
                for c in std::mem::take(&mut line).chars() {
                    m.push(c);
                    if self.measure(&m, px) > w && m.chars().nth(1).is_some() {
                        m.pop();
                        let coupe = m.rfind('/').map(|i| i + 1).filter(|i| *i > m.len() / 2).unwrap_or(m.len());
                        let suite = m.split_off(coupe);
                        lines.push(std::mem::replace(&mut m, suite));
                        m.push(c);
                    }
                }
                line = m;
            }
        }
        if !line.is_empty() {
            lines.push(line);
        }
        lines
    }
}

impl Default for Text {
    fn default() -> Text {
        Text::new()
    }
}
