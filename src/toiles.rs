//! Le côté OpenGL de `graphique` : les maillages, les images et les nuanceurs des modules, et
//! l'image de chaque surface graphique, que l'interface pose ensuite dans sa fenêtre.
//!
//! Les bords sont lissés : quatre échantillons par pixel. Quand l'appareil le permet (`Direct`),
//! ils se fondent directement dans l'image demandée, sans passer par la mémoire : c'est ce qui
//! coûtait le plus. Sinon, ou quand un nuanceur relit l'image qu'il est en train de refaire, tout
//! se calcule dans un tampon à part, puis se recopie.

use crate::contrat::{Point, BORD, NET, NUANCEUR_ECLAIRE, NUANCEUR_TEXTURE, NUANCEUR_UNI};
use crate::gles::{Direct, GlApi};
use crate::graphique::{Demande, Passe, Toile};
use crate::renderer::{lieu, program};
use std::collections::HashMap;
use std::ffi::c_void;
use std::mem::{offset_of, size_of};

const TEXTURE_2D: u32 = 0x0DE1;
const RGBA: u32 = 0x1908;
const RGBA8: i32 = 0x8058;
const UBYTE: u32 = 0x1401;
const FLOAT: u32 = 0x1406;
const FRAMEBUFFER: u32 = 0x8D40;
const LECTURE: u32 = 0x8CA8;
const ECRITURE: u32 = 0x8CA9;
const COULEUR: u32 = 0x8CE0;
const PROFONDEUR: u32 = 0x8D00;
const RENDERBUFFER: u32 = 0x8D41;
const COLOR_BIT: u32 = 0x4000;
const DEPTH_BIT: u32 = 0x0100;

/// Ce que reçoit tout nuanceur, avant son propre texte.
const COMMUN: &str = "
uniform mat4 camera;
uniform mat4 place;
uniform vec4 couleur;
uniform vec4 nombres;
uniform sampler2D image;
";
const POINTS: &str = "#version 300 es
#define POINTS
#define VARIE out
precision highp float;
precision highp int;
precision highp sampler2D;
layout(location=0) in vec3 point;
layout(location=1) in vec3 normale;
layout(location=2) in vec2 coord;
layout(location=3) in vec4 teinte;
";
const PIXELS: &str = "#version 300 es
#define PIXELS
#define VARIE in
precision highp float;
precision highp int;
precision highp sampler2D;
out vec4 pixel;
";

/// Les nuanceurs tout prêts, écrits comme ceux des modules. Un point sans normale (0, 0, 0)
/// est en pleine lumière.
const PRETS: &str = "
VARIE vec4 v_teinte;
VARIE vec3 v_normale;
VARIE vec2 v_coord;
#ifdef POINTS
void main() {
  v_teinte = teinte * couleur;
  v_normale = mat3(place) * normale;
  v_coord = coord;
  gl_Position = camera * place * vec4(point, 1.0);
}
#else
void main() {
  pixel = v_teinte;
#ifdef AVEC_IMAGE
  pixel *= texture(image, v_coord);
#endif
#ifdef AVEC_LUMIERE
  float n = length(v_normale);
  if (n > 0.0001) pixel.rgb *= 0.45 + 0.55 * max(dot(v_normale / n, normalize(vec3(0.4, 0.8, 0.5))), 0.0);
#endif
}
#endif
";

struct Maillage {
    vao: u32,
    vbo: u32,
    ebo: u32,
    combien: i32,
}

struct Image {
    texture: u32,
    largeur: i32,
    hauteur: i32,
    calculee: bool,
}

struct Nuanceur {
    programme: u32,
    camera: i32,
    place: i32,
    couleur: i32,
    nombres: i32,
}

/// L'image d'une surface, et la liste dont elle vient.
struct Faite {
    texture: u32,
    toile: Toile,
}

/// Les deux façons de lisser une image.
#[derive(Clone, Copy, PartialEq)]
enum Voie {
    Directe,
    Tampon,
}

/// Une passe qui continue l'image de la précédente, par-dessus.
fn suite(a: &Passe, b: &Passe) -> bool {
    a.cible == b.cible && b.ciel.is_none()
}

/// La première de ces passes et ses suites relisent-elles l'image qu'elles refont ?
fn se_relit(passes: &[Passe]) -> bool {
    let n = 1 + passes.windows(2).take_while(|p| suite(&p[0], &p[1])).count();
    passes.iter().take(n).any(|p| p.cible.is_some_and(|c| p.dessins.iter().any(|d| d.image == c)))
}

#[derive(Default)]
pub struct Toiles {
    maillages: HashMap<u32, Maillage>,
    images: HashMap<u32, Image>,
    nuanceurs: HashMap<u32, Nuanceur>,
    faites: HashMap<u64, Faite>,
    /// Le lissage direct, s'il existe ici, et de quoi l'appliquer à une texture.
    direct: Option<Direct>,
    cadre: u32,
    /// Une profondeur par taille d'image ; vrai si elle vient de servir.
    profondeurs: HashMap<(i32, i32), (u32, bool)>,
    /// Le tampon lissé, ses deux mémoires et sa taille ; et de quoi écrire dans une texture.
    tampon: (u32, u32, u32),
    taille: (i32, i32),
    sortie: u32,
    /// Un pixel blanc, pour qui dessine sans image.
    blanc: u32,
    /// Une ressource a changé : tout est à recalculer.
    change: bool,
}

unsafe fn preparer(gl: &GlApi, texte: &str) -> Result<Nuanceur, String> {
    let entier = |debut: &str| format!("{debut}{COMMUN}#line 1\n{texte}");
    let p = program(gl, &entier(POINTS), &entier(PIXELS))?;
    (gl.glUseProgram)(p);
    (gl.glUniform1i)(lieu(gl, p, "image"), 0);
    Ok(Nuanceur { programme: p, camera: lieu(gl, p, "camera"), place: lieu(gl, p, "place"), couleur: lieu(gl, p, "couleur"), nombres: lieu(gl, p, "nombres") })
}

unsafe fn texture(gl: &GlApi, largeur: i32, hauteur: i32, pixels: Option<&[u8]>, options: u32) -> u32 {
    let mut t = 0;
    (gl.glGenTextures)(1, &mut t);
    (gl.glBindTexture)(TEXTURE_2D, t);
    (gl.glTexImage2D)(TEXTURE_2D, 0, RGBA8, largeur, hauteur, 0, RGBA, UBYTE, pixels.map_or(std::ptr::null(), |p| p.as_ptr() as *const c_void));
    let net = options & NET != 0;
    // Une image donnée se répète et garde ses réductions, pour rester nette de loin
    let petit = match (net, pixels.is_some()) {
        (true, _) => 0x2600,
        (_, true) => 0x2703,
        _ => 0x2601,
    };
    let bord = if options & BORD != 0 || pixels.is_none() { 0x812F } else { 0x2901 };
    for (k, v) in [(0x2801, petit), (0x2800, if net { 0x2600 } else { 0x2601 }), (0x2802, bord), (0x2803, bord)] {
        (gl.glTexParameteri)(TEXTURE_2D, k, v);
    }
    if petit == 0x2703 {
        (gl.glGenerateMipmap)(TEXTURE_2D);
    }
    t
}

impl Toiles {
    /// À créer avec un contexte courant.
    pub fn new(gl: &GlApi) -> Result<Toiles, String> {
        let mut t = Toiles { direct: Direct::charger(gl), ..Toiles::default() };
        unsafe {
            for (n, quoi) in [(NUANCEUR_UNI, ""), (NUANCEUR_ECLAIRE, "#define AVEC_LUMIERE\n"), (NUANCEUR_TEXTURE, "#define AVEC_LUMIERE\n#define AVEC_IMAGE\n")] {
                t.nuanceurs.insert(n, preparer(gl, &format!("{quoi}{PRETS}"))?);
            }
            (gl.glGenFramebuffers)(1, &mut t.cadre);
            (gl.glGenFramebuffers)(1, &mut t.sortie);
            (gl.glGenFramebuffers)(1, &mut t.tampon.0);
            (gl.glGenRenderbuffers)(1, &mut t.tampon.1);
            (gl.glGenRenderbuffers)(1, &mut t.tampon.2);
            t.blanc = texture(gl, 1, 1, Some(&[255; 4]), NET);
        }
        Ok(t)
    }

    /// La texture d'une surface, si elle a une image.
    pub fn texture(&self, cle: u64) -> Option<u32> {
        self.faites.get(&cle).map(|f| f.texture)
    }

    unsafe fn retirer(&mut self, gl: &GlApi, numero: u32) {
        if let Some(m) = self.maillages.remove(&numero) {
            (gl.glDeleteVertexArrays)(1, &m.vao);
            (gl.glDeleteBuffers)(2, [m.vbo, m.ebo].as_ptr());
        }
        if let Some(i) = self.images.remove(&numero) {
            (gl.glDeleteTextures)(1, &i.texture);
        }
        if let Some(n) = self.nuanceurs.remove(&numero) {
            (gl.glDeleteProgram)(n.programme);
        }
    }

    /// Prépare ce que les modules ont demandé ; rend, pour chaque nuanceur, son erreur ou rien.
    pub fn preparer(&mut self, gl: &GlApi, demandes: Vec<Demande>) -> Vec<(u32, Option<String>)> {
        let mut juges = Vec::new();
        self.change |= !demandes.is_empty();
        for d in demandes {
            unsafe {
                match d {
                    Demande::Liberer(n) => n.into_iter().for_each(|n| self.retirer(gl, n)),
                    Demande::Maillage { numero, points, indices } => {
                        self.retirer(gl, numero);
                        self.maillages.insert(numero, maillage(gl, &points, &indices));
                    }
                    Demande::Image { numero, largeur, hauteur, pixels, options } => {
                        self.retirer(gl, numero);
                        let (l, h) = (largeur as i32, hauteur as i32);
                        let texture = texture(gl, l, h, pixels.as_deref(), options);
                        self.images.insert(numero, Image { texture, largeur: l, hauteur: h, calculee: pixels.is_none() });
                    }
                    Demande::Nuanceur { numero, texte } => {
                        let r = preparer(gl, &texte).map(|n| {
                            self.retirer(gl, numero);
                            self.nuanceurs.insert(numero, n);
                        });
                        juges.push((numero, r.err()));
                    }
                }
            }
        }
        juges
    }

    /// Calcule l'image des surfaces qui ont changé, et oublie celles qu'on ne montre plus.
    pub fn calculer(&mut self, gl: &GlApi, toiles: &[Toile]) {
        let montrees = |cle: &u64| toiles.iter().any(|t| t.cle == *cle && t.passes.iter().any(|p| p.cible.is_none()));
        self.faites.retain(|cle, f| {
            let garder = montrees(cle);
            if !garder {
                unsafe { (gl.glDeleteTextures)(1, &f.texture) };
            }
            garder
        });
        if toiles.is_empty() {
            return;
        }
        let pareille = |s: &Toiles, t: &Toile| !t.anime && s.faites.get(&t.cle).is_some_and(|f| f.toile == *t);
        // Une image recalculée peut servir à une autre surface
        let tout = std::mem::take(&mut self.change) || toiles.iter().any(|t| !pareille(self, t) && t.passes.iter().any(|p| p.cible.is_some()));
        let mut calcule = false;
        for t in toiles {
            if tout || !pareille(self, t) {
                unsafe { self.toile(gl, t) };
                calcule = true;
            }
        }
        if calcule {
            // Les tailles qui ne servent plus : une fenêtre a changé de taille, ou s'est fermée
            self.profondeurs.retain(|_, (p, sert)| {
                if !*sert {
                    unsafe { (gl.glDeleteRenderbuffers)(1, p) };
                }
                std::mem::take(sert)
            });
        }
        unsafe {
            (gl.glBindFramebuffer)(FRAMEBUFFER, 0);
            (gl.glBindVertexArray)(0);
        }
    }

    unsafe fn toile(&mut self, gl: &GlApi, t: &Toile) {
        let (l, h) = (t.largeur as i32, t.hauteur as i32);
        if t.passes.iter().any(|p| p.cible.is_none()) {
            let garde = self.faites.remove(&t.cle).filter(|f| {
                let bonne = (f.toile.largeur, f.toile.hauteur) == (t.largeur, t.hauteur);
                if !bonne {
                    (gl.glDeleteTextures)(1, &f.texture);
                }
                bonne
            });
            let texture = garde.map_or_else(|| texture(gl, l, h, None, 0), |f| f.texture);
            self.faites.insert(t.cle, Faite { texture, toile: t.clone() });
        }
        let mut voie = Voie::Tampon;
        for (i, p) in t.passes.iter().enumerate() {
            let cible = match p.cible {
                None => self.faites.get(&t.cle).map(|f| (f.texture, l, h)),
                Some(n) => self.images.get(&n).filter(|i| i.calculee).map(|i| (i.texture, i.largeur, i.hauteur)),
            };
            let Some((texture, l, h)) = cible else { continue };
            let dessus = i > 0 && suite(&t.passes[i - 1], p);
            if !dessus {
                voie = if !se_relit(&t.passes[i..]) && self.directe(gl, texture, l, h) { Voie::Directe } else { Voie::Tampon };
            }
            if voie == Voie::Tampon {
                self.tampon(gl, l, h);
            }
            self.passe(gl, p, l, h, dessus, voie);
            // La passe suivante peut encore dessiner par-dessus
            if t.passes.get(i + 1).is_some_and(|n| suite(p, n)) {
                continue;
            }
            if voie == Voie::Directe {
                (gl.glInvalidateFramebuffer)(FRAMEBUFFER, 1, &PROFONDEUR);
            } else {
                (gl.glBindFramebuffer)(LECTURE, self.tampon.0);
                (gl.glBindFramebuffer)(ECRITURE, self.sortie);
                (gl.glFramebufferTexture2D)(ECRITURE, COULEUR, TEXTURE_2D, texture, 0);
                (gl.glBlitFramebuffer)(0, 0, l, h, 0, 0, l, h, COLOR_BIT, 0x2600);
                (gl.glInvalidateFramebuffer)(LECTURE, 2, [COULEUR, PROFONDEUR].as_ptr());
            }
        }
    }

    /// Vise `texture` elle-même, lissée. Faux si l'appareil ne le permet pas.
    unsafe fn directe(&mut self, gl: &GlApi, texture: u32, l: i32, h: i32) -> bool {
        let Some(d) = &self.direct else { return false };
        (gl.glBindFramebuffer)(FRAMEBUFFER, self.cadre);
        (d.texture)(FRAMEBUFFER, COULEUR, TEXTURE_2D, texture, 0, 4);
        let neuve = !self.profondeurs.contains_key(&(l, h));
        let p = self.profondeurs.entry((l, h)).or_insert_with(|| {
            let mut p = 0;
            (gl.glGenRenderbuffers)(1, &mut p);
            (gl.glBindRenderbuffer)(RENDERBUFFER, p);
            (d.memoire)(RENDERBUFFER, 4, 0x81A6, l, h);
            (p, true)
        });
        p.1 = true;
        (gl.glFramebufferRenderbuffer)(FRAMEBUFFER, PROFONDEUR, RENDERBUFFER, p.0);
        if neuve {
            let etat = (gl.glCheckFramebufferStatus)(FRAMEBUFFER);
            if etat != 0x8CD5 {
                crate::android::log(&format!("lissage direct refusé en {l} × {h} : {etat:#x}"));
                self.direct = None;
                return false;
            }
        }
        true
    }

    /// Le tampon, assez grand pour `l` × `h` ; il ne rétrécit pas.
    unsafe fn tampon(&mut self, gl: &GlApi, l: i32, h: i32) {
        (gl.glBindFramebuffer)(FRAMEBUFFER, self.tampon.0);
        if l <= self.taille.0 && h <= self.taille.1 {
            return;
        }
        // Par paliers : une fenêtre qu'on agrandit du doigt ne le refait pas à chaque image
        let palier = |v: i32, a: i32| ((v + 127) / 128 * 128).max(a);
        self.taille = (palier(l, self.taille.0), palier(h, self.taille.1));
        for (tampon, format, ou) in [(self.tampon.1, RGBA8 as u32, COULEUR), (self.tampon.2, 0x81A6, PROFONDEUR)] {
            (gl.glBindRenderbuffer)(RENDERBUFFER, tampon);
            (gl.glRenderbufferStorageMultisample)(RENDERBUFFER, 4, format, self.taille.0, self.taille.1);
            (gl.glFramebufferRenderbuffer)(FRAMEBUFFER, ou, RENDERBUFFER, tampon);
        }
        let etat = (gl.glCheckFramebufferStatus)(FRAMEBUFFER);
        if etat != 0x8CD5 {
            crate::android::log(&format!("tampon graphique {:?} : {etat:#x}", self.taille));
        }
    }

    unsafe fn passe(&self, gl: &GlApi, p: &Passe, l: i32, h: i32, dessus: bool, voie: Voie) {
        (gl.glViewport)(0, 0, l, h);
        // Le tampon peut être plus grand que l'image ; sinon, tout effacer d'un coup coûte moins
        if voie == Voie::Tampon {
            (gl.glEnable)(0x0C11);
            (gl.glScissor)(0, 0, l, h);
        } else {
            (gl.glDisable)(0x0C11);
        }
        (gl.glEnable)(0x0B71);
        (gl.glEnable)(0x0BE2);
        (gl.glBlendFunc)(0x0302, 0x0303);
        let c = p.ciel.unwrap_or([0.0, 0.0, 0.0, 1.0]);
        (gl.glClearColor)(c[0], c[1], c[2], c[3]);
        (gl.glClear)(if dessus { DEPTH_BIT } else { COLOR_BIT | DEPTH_BIT });
        (gl.glActiveTexture)(0x84C0);
        let mut actif = 0;
        for d in &p.dessins {
            // Un nuanceur refusé dès le début n'a pas de programme : rien à dessiner
            let (Some(m), Some(n)) = (self.maillages.get(&d.maillage), self.nuanceurs.get(&d.nuanceur)) else { continue };
            if actif != d.nuanceur {
                actif = d.nuanceur;
                (gl.glUseProgram)(n.programme);
                (gl.glUniformMatrix4fv)(n.camera, 1, 0, p.camera.as_ptr());
            }
            (gl.glUniformMatrix4fv)(n.place, 1, 0, d.place.as_ptr());
            (gl.glUniform4fv)(n.couleur, 1, d.couleur.as_ptr());
            (gl.glUniform4fv)(n.nombres, 1, d.nombres.as_ptr());
            (gl.glBindTexture)(TEXTURE_2D, self.images.get(&d.image).map_or(self.blanc, |i| i.texture));
            (gl.glBindVertexArray)(m.vao);
            (gl.glDrawElements)(4, m.combien, 0x1405, std::ptr::null());
        }
    }
}

unsafe fn maillage(gl: &GlApi, points: &[Point], indices: &[u32]) -> Maillage {
    let (mut vao, mut b) = (0, [0u32; 2]);
    (gl.glGenVertexArrays)(1, &mut vao);
    (gl.glGenBuffers)(2, b.as_mut_ptr());
    (gl.glBindVertexArray)(vao);
    (gl.glBindBuffer)(0x8892, b[0]);
    (gl.glBufferData)(0x8892, std::mem::size_of_val(points) as isize, points.as_ptr() as *const c_void, 0x88E4);
    (gl.glBindBuffer)(0x8893, b[1]);
    (gl.glBufferData)(0x8893, std::mem::size_of_val(indices) as isize, indices.as_ptr() as *const c_void, 0x88E4);
    let pas = size_of::<Point>() as i32;
    for (i, n, t, norme, ou) in [
        (0u32, 3, FLOAT, 0u8, offset_of!(Point, place)),
        (1, 3, FLOAT, 0, offset_of!(Point, normale)),
        (2, 2, FLOAT, 0, offset_of!(Point, coord)),
        (3, 4, UBYTE, 1, offset_of!(Point, teinte)),
    ] {
        (gl.glEnableVertexAttribArray)(i);
        (gl.glVertexAttribPointer)(i, n, t, norme, pas, ou as *const c_void);
    }
    (gl.glBindVertexArray)(0);
    Maillage { vao, vbo: b[0], ebo: b[1], combien: indices.len() as i32 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graphique::Dessin;

    #[test]
    fn une_image_qui_se_relit_passe_par_le_tampon() {
        let passe = |cible, ciel: bool, image| Passe {
            cible,
            camera: Default::default(),
            ciel: ciel.then_some([0.0; 4]),
            dessins: vec![Dessin { maillage: 1, nuanceur: 1, image, place: Default::default(), couleur: [1.0; 4], nombres: [0.0; 4] }],
        };
        // Le jeu : la petite carte, puis la vue, qui la montre par-dessus
        let jeu = [passe(Some(7), true, 3), passe(None, true, 3), passe(None, false, 7)];
        assert!(!se_relit(&jeu) && !se_relit(&jeu[1..]));
        // Relue par la passe elle-même, ou par sa suite ; pas par l'image d'après
        assert!(se_relit(&[passe(Some(7), true, 7)]));
        assert!(se_relit(&[passe(Some(7), true, 3), passe(Some(7), false, 7)]));
        assert!(!se_relit(&[passe(Some(7), true, 3), passe(Some(8), true, 7)]));
    }
}
