//! Les dessins des icônes : lit un fichier SVG et le rend en une image d'une seule couleur, la
//! part de chaque pixel que le dessin couvre.
//!
//! De SVG, ce que les icônes emploient : chemins, cercles, ellipses, rectangles, lignes, groupes
//! et leurs transformations ; remplis ou au trait. Les couleurs du fichier ne comptent pas, c'est
//! le thème qui donne la sienne. Sont ignorés : animations, flous, dégradés, masques, textes.
//! Aucun appel OpenGL.

type P = [f32; 2];

/// Un dessin, ramené dans un carré de côté 1.
pub struct Dessin {
    formes: Vec<Forme>,
}

struct Forme {
    /// Son opacité, et la règle de ses creux : pair-impair, ou non nul.
    opacite: f32,
    pair: bool,
    contours: Vec<Vec<P>>,
}

#[derive(Clone, Copy, PartialEq)]
enum Bout {
    Droit,
    Rond,
    Carre,
}

#[derive(Clone, Copy, PartialEq)]
enum Coin {
    Vif,
    Rond,
    Coupe,
}

/// Ce dont une forme hérite de ses groupes.
#[derive(Clone, Copy)]
struct Style {
    rempli: bool,
    trait_: bool,
    epais: f32,
    bout: Bout,
    coin: Coin,
    pair: bool,
    opacite: f32,
    opacite_plein: f32,
    opacite_trait: f32,
    /// Ni lui, ni ce qu'il contient ne se dessine.
    tu: bool,
    m: [f32; 6],
}

const DEPART: Style = Style {
    rempli: true,
    trait_: false,
    epais: 1.0,
    bout: Bout::Droit,
    coin: Coin::Vif,
    pair: false,
    opacite: 1.0,
    opacite_plein: 1.0,
    opacite_trait: 1.0,
    tu: false,
    m: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
};

/// Au-delà, ce n'est plus une icône.
const POINTS: usize = 60_000;

impl Dessin {
    /// Rien si ce n'est pas du SVG, ou s'il n'y a rien à dessiner.
    pub fn lire(texte: &str) -> Option<Dessin> {
        let (mut pile, mut formes): (Vec<Style>, Vec<Forme>) = (Vec::new(), Vec::new());
        let (mut cadre, mut points) = (None, 0);
        let mut reste = texte;
        while let Some(i) = reste.find('<') {
            reste = &reste[i + 1..];
            if let Some(r) = reste.strip_prefix("!--") {
                reste = &r[r.find("-->")?..];
                continue;
            }
            if reste.starts_with(['?', '!']) {
                continue;
            }
            if reste.starts_with('/') {
                pile.pop();
                continue;
            }
            let (nom, attributs, seul, suite) = balise(reste)?;
            reste = suite;
            let lire = |n: &str| attributs.iter().find(|a| a.0 == n).map(|a| a.1);
            let nombre = |n: &str| lire(n).and_then(longueur).unwrap_or(0.0);
            let style = pile.last().copied().unwrap_or(DEPART).suivre(nom, &attributs);
            let mut contours: Vec<(Vec<P>, bool)> = Vec::new();
            // La taille du dessin, pour savoir en combien de traits couper une courbe
            let cote = cadre.map_or(24.0, |c: [f32; 4]| c[2].max(c[3])) / echelle(&style.m).max(1e-6);
            match nom {
                "svg" if cadre.is_none() => {
                    let v: Vec<f32> = lire("viewBox").map(nombres).unwrap_or_default();
                    let c = if let [x, y, w, h] = v[..] { [x, y, w, h] } else { [0.0, 0.0, nombre("width"), nombre("height")] };
                    cadre = Some(c).filter(|c| c[2] > 0.0 && c[3] > 0.0);
                    cadre?;
                }
                "path" => contours = Chemin::lire(lire("d").unwrap_or(""), cote),
                "circle" | "ellipse" => {
                    let (rx, ry) = if nom == "circle" { (nombre("r"), nombre("r")) } else { (nombre("rx"), nombre("ry")) };
                    if rx > 0.0 && ry > 0.0 {
                        contours.push((ovale([nombre("cx"), nombre("cy")], rx, ry, cote), true));
                    }
                }
                "rect" => {
                    let (x, y, w, h) = (nombre("x"), nombre("y"), nombre("width").max(0.0), nombre("height").max(0.0));
                    let rx = lire("rx").or(lire("ry")).and_then(longueur).unwrap_or(0.0).clamp(0.0, w / 2.0);
                    let ry = lire("ry").or(lire("rx")).and_then(longueur).unwrap_or(0.0).clamp(0.0, h / 2.0);
                    if w > 0.0 && h > 0.0 {
                        let d = format!("M{} {y}H{}A{rx} {ry} 0 0 1 {} {}V{}A{rx} {ry} 0 0 1 {} {}H{}A{rx} {ry} 0 0 1 {x} {}V{}A{rx} {ry} 0 0 1 {} {y}Z", x + rx, x + w - rx, x + w, y + ry, y + h - ry, x + w - rx, y + h, x + rx, y + h - ry, y + ry, x + rx);
                        contours = Chemin::lire(&d, cote);
                    }
                }
                "line" => contours.push((vec![[nombre("x1"), nombre("y1")], [nombre("x2"), nombre("y2")]], false)),
                "polyline" | "polygon" => {
                    let v = nombres(lire("points").unwrap_or(""));
                    contours.push((v.chunks_exact(2).map(|p| [p[0], p[1]]).collect(), nom == "polygon"));
                }
                _ => {}
            }
            if !style.tu {
                style.poser(&contours, &mut formes);
                points += contours.iter().map(|c| c.0.len()).sum::<usize>();
            }
            if points > POINTS {
                return None;
            }
            if !seul {
                pile.push(style);
            }
        }
        // Centré dans le carré, sans le déformer
        let [x, y, w, h] = cadre?;
        let c = w.max(h);
        let (dx, dy) = ((c - w) / 2.0 - x, (c - h) / 2.0 - y);
        for p in formes.iter_mut().flat_map(|f| &mut f.contours).flatten() {
            *p = [(p[0] + dx) / c, (p[1] + dy) / c];
        }
        (!formes.is_empty() && formes.iter().flat_map(|f| &f.contours).flatten().all(|p| p[0].is_finite() && p[1].is_finite())).then_some(Dessin { formes })
    }

    /// L'image de `n` pixels de côté : 0 hors du dessin, 255 dedans.
    pub fn image(&self, n: usize) -> Vec<u8> {
        let mut total = vec![0.0f32; n * n];
        for f in &self.formes {
            let couvert = couvrir(&f.contours, f.pair, n);
            for (t, c) in total.iter_mut().zip(couvert) {
                *t += (1.0 - *t) * c.min(1.0) * f.opacite;
            }
        }
        total.iter().map(|v| (v * 255.0).round() as u8).collect()
    }
}

/// Des bandes par pixel, dans la hauteur ; dans la largeur, la part est exacte.
const BANDES: usize = 8;

fn couvrir(contours: &[Vec<P>], pair: bool, n: usize) -> Vec<f32> {
    let (mut r, cote, pas) = (vec![0.0f32; n * n], n as f32, 1.0 / BANDES as f32);
    // Les côtés, de haut en bas, avec leur sens
    let mut cotes: Vec<(P, P, i32)> = Vec::new();
    for c in contours {
        for i in 0..c.len() {
            let (a, b) = (c[i].map(|v| v * cote), c[(i + 1) % c.len()].map(|v| v * cote));
            if a[1] < b[1] {
                cotes.push((a, b, 1));
            } else if b[1] < a[1] {
                cotes.push((b, a, -1));
            }
        }
    }
    cotes.sort_by(|a, b| a.0[1].total_cmp(&b.0[1]));
    let (mut actifs, mut suivant, mut x): (Vec<(P, P, i32)>, usize, Vec<(f32, i32)>) = (Vec::new(), 0, Vec::new());
    for bande in 0..n * BANDES {
        let y = (bande as f32 + 0.5) * pas;
        while suivant < cotes.len() && cotes[suivant].0[1] <= y {
            actifs.push(cotes[suivant]);
            suivant += 1;
        }
        actifs.retain(|c| c.1[1] > y);
        x.clear();
        x.extend(actifs.iter().map(|(a, b, s)| (a[0] + (b[0] - a[0]) * (y - a[1]) / (b[1] - a[1]), *s)));
        x.sort_by(|a, b| a.0.total_cmp(&b.0));
        let ligne = &mut r[bande / BANDES * n..][..n];
        let mut tours = 0;
        for w in x.windows(2) {
            tours += w[0].1;
            if if pair { tours % 2 != 0 } else { tours != 0 } {
                let (a, b) = (w[0].0.clamp(0.0, cote), w[1].0.clamp(0.0, cote));
                for (i, p) in ligne.iter_mut().enumerate().take(b.ceil() as usize).skip(a as usize) {
                    *p += (b.min(i as f32 + 1.0) - a.max(i as f32)).max(0.0) * pas;
                }
            }
        }
    }
    r
}

/// Une balise ouvrante, après son `<` : son nom, ses attributs, si elle se referme aussitôt, et
/// la suite du texte.
#[allow(clippy::type_complexity)]
fn balise(t: &str) -> Option<(&str, Vec<(&str, &str)>, bool, &str)> {
    let fin = t.find(|c: char| c.is_whitespace() || c == '>' || c == '/')?;
    let nom = t[..fin].rsplit(':').next()?;
    let (mut t, mut attributs) = (&t[fin..], Vec::new());
    loop {
        t = t.trim_start();
        if let Some(s) = t.strip_prefix('>') {
            return Some((nom, attributs, false, s));
        }
        if let Some(s) = t.strip_prefix('/') {
            return Some((nom, attributs, true, s.trim_start().strip_prefix('>')?));
        }
        let egal = t.find('=')?;
        let valeur = t[egal + 1..].trim_start();
        let guillemet = valeur.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        let valeur = &valeur[1..];
        let fin = valeur.find(guillemet)?;
        attributs.push((t[..egal].trim(), &valeur[..fin]));
        t = &valeur[fin + 1..];
    }
}

/// Une longueur : `1.5`, `1.5px`.
fn longueur(s: &str) -> Option<f32> {
    s.trim().trim_end_matches(|c: char| c.is_ascii_alphabetic()).parse().ok().filter(|v: &f32| v.is_finite())
}

fn nombres(s: &str) -> Vec<f32> {
    let mut l = Lecteur { t: s.as_bytes(), i: 0 };
    std::iter::from_fn(|| l.nombre()).collect()
}

fn appliquer(m: &[f32; 6], p: P) -> P {
    [m[0] * p[0] + m[2] * p[1] + m[4], m[1] * p[0] + m[3] * p[1] + m[5]]
}

/// D'abord `b`, puis `a`.
fn composer(a: &[f32; 6], b: &[f32; 6]) -> [f32; 6] {
    let (x, y, o) = (appliquer(a, [b[0], b[1]]), appliquer(a, [b[2], b[3]]), appliquer(a, [b[4], b[5]]));
    [x[0] - a[4], x[1] - a[5], y[0] - a[4], y[1] - a[5], o[0], o[1]]
}

fn echelle(m: &[f32; 6]) -> f32 {
    (m[0] * m[3] - m[1] * m[2]).abs().sqrt()
}

/// `translate(2 3) rotate(45)` : chacune s'applique à ce qui la suit.
fn transformation(s: &str) -> [f32; 6] {
    let mut m = DEPART.m;
    for t in s.split(')') {
        let Some((nom, v)) = t.split_once('(') else { continue };
        let v = nombres(v);
        let a = |i: usize| v.get(i).copied();
        let n = match nom.trim_matches(|c: char| c.is_whitespace() || c == ',') {
            "matrix" if v.len() == 6 => [v[0], v[1], v[2], v[3], v[4], v[5]],
            "translate" => [1.0, 0.0, 0.0, 1.0, a(0).unwrap_or(0.0), a(1).unwrap_or(0.0)],
            "scale" => [a(0).unwrap_or(1.0), 0.0, 0.0, a(1).or(a(0)).unwrap_or(1.0), 0.0, 0.0],
            "rotate" => {
                let (s, c) = a(0).unwrap_or(0.0).to_radians().sin_cos();
                let (x, y) = (a(1).unwrap_or(0.0), a(2).unwrap_or(0.0));
                [c, s, -s, c, x - c * x + s * y, y - s * x - c * y]
            }
            "skewX" => [1.0, 0.0, a(0).unwrap_or(0.0).to_radians().tan(), 1.0, 0.0, 0.0],
            "skewY" => [1.0, a(0).unwrap_or(0.0).to_radians().tan(), 0.0, 1.0, 0.0, 0.0],
            _ => continue,
        };
        m = composer(&m, &n);
    }
    m
}

impl Style {
    /// Le style d'un élément, d'après celui de son groupe.
    fn suivre(mut self, nom: &str, attributs: &[(&str, &str)]) -> Style {
        self.tu |= matches!(nom, "defs" | "clipPath" | "mask" | "symbol" | "pattern" | "marker" | "filter" | "metadata" | "text");
        let style = attributs.iter().filter(|a| a.0 == "style").flat_map(|a| a.1.split(';')).filter_map(|p| p.split_once(':'));
        for (k, v) in attributs.iter().copied().chain(style) {
            let (k, v) = (k.trim(), v.trim());
            let peint = !matches!(v, "none" | "transparent");
            let part = || v.parse::<f32>().ok().map_or(1.0, |v| v.clamp(0.0, 1.0));
            match k {
                "fill" => self.rempli = peint,
                "stroke" => self.trait_ = peint,
                "stroke-width" => self.epais = longueur(v).unwrap_or(self.epais).max(0.0),
                "stroke-linecap" => self.bout = if v == "round" { Bout::Rond } else if v == "square" { Bout::Carre } else { Bout::Droit },
                "stroke-linejoin" => self.coin = if v == "round" { Coin::Rond } else if v == "bevel" { Coin::Coupe } else { Coin::Vif },
                "fill-rule" => self.pair = v == "evenodd",
                "opacity" => self.opacite *= part(),
                "fill-opacity" => self.opacite_plein = part(),
                "stroke-opacity" => self.opacite_trait = part(),
                "display" => self.tu |= v == "none",
                "visibility" => self.tu |= v == "hidden",
                "transform" => self.m = composer(&self.m, &transformation(v)),
                _ => {}
            }
        }
        self
    }

    /// Le plein d'abord, le trait par-dessus.
    fn poser(&self, contours: &[(Vec<P>, bool)], formes: &mut Vec<Forme>) {
        let plein = self.opacite * self.opacite_plein;
        let pleins: Vec<Vec<P>> = contours.iter().filter(|c| c.0.len() > 2).map(|c| c.0.iter().map(|p| appliquer(&self.m, *p)).collect()).collect();
        if self.rempli && plein > 0.0 && !pleins.is_empty() {
            formes.push(Forme { opacite: plein, pair: self.pair, contours: pleins });
        }
        let opacite = self.opacite * self.opacite_trait;
        if self.trait_ && opacite > 0.0 && self.epais > 0.0 {
            let mut morceaux = Vec::new();
            contours.iter().for_each(|c| self.tracer(&c.0, c.1, &mut morceaux));
            if !morceaux.is_empty() {
                formes.push(Forme { opacite, pair: false, contours: morceaux });
            }
        }
    }

    /// Le trait, en morceaux qui se recouvrent : un rectangle par côté, ses coins, ses bouts.
    fn tracer(&self, points: &[P], ferme: bool, sortie: &mut Vec<Vec<P>>) {
        let h = self.epais / 2.0;
        let mut poser = |v: Vec<P>| {
            let mut v: Vec<P> = v.into_iter().map(|p| appliquer(&self.m, p)).collect();
            // Tous dans le même sens : deux morceaux l'un sur l'autre ne font pas un trou
            let aire: f32 = (0..v.len()).map(|i| (v[i], v[(i + 1) % v.len()])).map(|(a, b)| a[0] * b[1] - b[0] * a[1]).sum();
            if aire < 0.0 {
                v.reverse();
            }
            sortie.push(v);
        };
        let rond = |c: P| -> Vec<P> { (0..20).map(|i| (i as f32 * std::f32::consts::TAU / 20.0).sin_cos()).map(|(s, k)| [c[0] + h * k, c[1] + h * s]).collect() };
        let mut v: Vec<P> = Vec::new();
        for p in points {
            if v.last().is_none_or(|d| (d[0] - p[0]).hypot(d[1] - p[1]) > h * 1e-3) {
                v.push(*p);
            }
        }
        if ferme && v.len() > 1 && (v[0][0] - v[v.len() - 1][0]).hypot(v[0][1] - v[v.len() - 1][1]) <= h * 1e-3 {
            v.pop();
        }
        if v.len() < 2 {
            // Un point : seuls ses bouts se voient
            match (v.first(), self.bout) {
                (Some(c), Bout::Rond) => poser(rond(*c)),
                (Some(c), Bout::Carre) => poser(vec![[c[0] - h, c[1] - h], [c[0] + h, c[1] - h], [c[0] + h, c[1] + h], [c[0] - h, c[1] + h]]),
                _ => {}
            }
            return;
        }
        let n = v.len();
        let cotes = if ferme { n } else { n - 1 };
        let sens = |i: usize| {
            let (a, b) = (v[i % n], v[(i + 1) % n]);
            let l = (b[0] - a[0]).hypot(b[1] - a[1]).max(1e-9);
            [(b[0] - a[0]) / l, (b[1] - a[1]) / l]
        };
        for i in 0..cotes {
            let (mut a, mut b, d) = (v[i], v[(i + 1) % n], sens(i));
            if self.bout == Bout::Carre && !ferme {
                if i == 0 {
                    a = [a[0] - h * d[0], a[1] - h * d[1]];
                }
                if i == cotes - 1 {
                    b = [b[0] + h * d[0], b[1] + h * d[1]];
                }
            }
            let (x, y) = (-d[1] * h, d[0] * h);
            poser(vec![[a[0] + x, a[1] + y], [b[0] + x, b[1] + y], [b[0] - x, b[1] - y], [a[0] - x, a[1] - y]]);
        }
        for i in if ferme { 0..n } else { 1..n - 1 } {
            let (c, a, b) = (v[i], sens((i + n - 1) % n), sens(i));
            let (croix, droit) = (a[0] * b[1] - a[1] * b[0], a[0] * b[0] + a[1] * b[1]);
            // Presque droit : une courbe coupée en traits, sans vrai coin
            if self.coin == Coin::Rond && droit < 0.94 {
                poser(rond(c));
                continue;
            }
            let k = if croix > 0.0 { h } else { -h };
            let (p, q) = ([c[0] + a[1] * k, c[1] - a[0] * k], [c[0] + b[1] * k, c[1] - b[0] * k]);
            // La pointe d'un coin vif, tant qu'elle ne part pas trop loin
            let moitie = ((1.0 + droit) / 2.0).max(0.0).sqrt();
            if self.coin != Coin::Coupe && moitie > 0.25 {
                let m = [p[0] + q[0] - 2.0 * c[0], p[1] + q[1] - 2.0 * c[1]];
                let l = m[0].hypot(m[1]).max(1e-9);
                let r = h / moitie / l;
                poser(vec![c, p, [c[0] + m[0] * r, c[1] + m[1] * r], q]);
            } else {
                poser(vec![c, p, q]);
            }
        }
        if self.bout == Bout::Rond && !ferme {
            poser(rond(v[0]));
            poser(rond(v[n - 1]));
        }
    }
}

/// En combien de traits couper une courbe longue de `l`, dans un dessin de côté `cote`.
fn coupes(l: f32, cote: f32) -> usize {
    ((l / cote * 128.0).max(0.0).sqrt().ceil() as usize).clamp(2, 40)
}

fn ovale(c: P, rx: f32, ry: f32, cote: f32) -> Vec<P> {
    let n = 4 * coupes(1.6 * rx.max(ry), cote);
    (0..n).map(|i| (i as f32 * std::f32::consts::TAU / n as f32).sin_cos()).map(|(s, k)| [c[0] + rx * k, c[1] + ry * s]).collect()
}

/// Les nombres d'un chemin, collés ou non : `1.5-2.5.5` en fait trois.
struct Lecteur<'a> {
    t: &'a [u8],
    i: usize,
}

impl Lecteur<'_> {
    fn blancs(&mut self) {
        while self.t.get(self.i).is_some_and(|c| c.is_ascii_whitespace() || *c == b',') {
            self.i += 1;
        }
    }

    fn nombre(&mut self) -> Option<f32> {
        self.blancs();
        let debut = self.i;
        let (mut point, mut exposant) = (false, false);
        while let Some(c) = self.t.get(self.i) {
            let avant = self.i > debut && matches!(self.t[self.i - 1], b'e' | b'E');
            match c {
                b'0'..=b'9' => {}
                b'-' | b'+' if self.i == debut || avant => {}
                b'.' if !point && !exposant => point = true,
                b'e' | b'E' if !exposant && self.i > debut => exposant = true,
                _ => break,
            }
            self.i += 1;
        }
        std::str::from_utf8(&self.t[debut..self.i]).ok()?.parse().ok().filter(|v: &f32| v.is_finite())
    }

    /// Un drapeau d'arc, souvent collé à la suite : `a1 1 0 011-1`.
    fn drapeau(&mut self) -> Option<bool> {
        self.blancs();
        let c = *self.t.get(self.i)?;
        self.i += 1;
        matches!(c, b'0' | b'1').then_some(c == b'1')
    }

    fn lettre(&mut self) -> Option<u8> {
        self.blancs();
        let c = *self.t.get(self.i).filter(|c| c.is_ascii_alphabetic())?;
        self.i += 1;
        Some(c)
    }
}

/// Le tracé d'un chemin, en cours.
struct Chemin {
    faits: Vec<(Vec<P>, bool)>,
    ici: Vec<P>,
    p: P,
    /// Le point de contrôle de la dernière courbe, pour `S` et `T`.
    poignee: Option<(u8, P)>,
    cote: f32,
}

impl Chemin {
    /// Ses contours, et s'ils sont fermés. Comme le veut SVG, une faute arrête le tracé où elle
    /// est, sans effacer ce qui précède.
    fn lire(d: &str, cote: f32) -> Vec<(Vec<P>, bool)> {
        let mut c = Chemin { faits: Vec::new(), ici: Vec::new(), p: [0.0; 2], poignee: None, cote };
        let mut l = Lecteur { t: d.as_bytes(), i: 0 };
        let mut commande = l.lettre();
        while let Some(k) = commande {
            if c.faire(k, &mut l).is_none() {
                break;
            }
            // Sans nouvelle lettre, la même recommence ; après M, c'est une ligne
            commande = match l.lettre() {
                Some(k) => Some(k),
                None if l.i >= l.t.len() || matches!(k, b'Z' | b'z') => None,
                None => Some(match k {
                    b'M' => b'L',
                    b'm' => b'l',
                    k => k,
                }),
            };
        }
        c.lever(false);
        c.faits
    }

    /// Finit le contour en cours.
    fn lever(&mut self, ferme: bool) {
        let v = std::mem::take(&mut self.ici);
        if ferme {
            self.p = v.first().copied().unwrap_or(self.p);
        }
        if v.len() > 1 || (ferme && !v.is_empty()) {
            self.faits.push((v, ferme));
        }
    }

    fn vers(&mut self, p: P) {
        if self.ici.is_empty() {
            self.ici.push(self.p);
        }
        self.ici.push(p);
        self.p = p;
    }

    fn courbe(&mut self, a: P, b: P, z: P) {
        let o = self.p;
        let d = |a: P, b: P| (a[0] - b[0]).hypot(a[1] - b[1]);
        let n = coupes(d(o, a) + d(a, b) + d(b, z), self.cote);
        for i in 1..=n {
            let (t, u) = (i as f32 / n as f32, 1.0 - i as f32 / n as f32);
            let q = [0, 1].map(|k| u * u * u * o[k] + 3.0 * u * u * t * a[k] + 3.0 * u * t * t * b[k] + t * t * t * z[k]);
            self.vers(if i == n { z } else { q });
        }
    }

    fn arc(&mut self, rx: f32, ry: f32, incline: f32, grand: bool, horaire: bool, z: P) {
        let (o, mut rx, mut ry) = (self.p, rx.abs(), ry.abs());
        if rx < 1e-6 || ry < 1e-6 || o == z {
            return self.vers(z);
        }
        // Le centre, depuis les deux bouts (annexe B.2.4 de SVG)
        let (s, c) = incline.to_radians().sin_cos();
        let (dx, dy) = ((o[0] - z[0]) / 2.0, (o[1] - z[1]) / 2.0);
        let (x, y) = (c * dx + s * dy, c * dy - s * dx);
        let trop = (x / rx).powi(2) + (y / ry).powi(2);
        if trop > 1.0 {
            (rx, ry) = (rx * trop.sqrt(), ry * trop.sqrt());
        }
        let bas = (rx * y).powi(2) + (ry * x).powi(2);
        let k = (((rx * ry).powi(2) - bas) / bas).max(0.0).sqrt() * if grand == horaire { -1.0 } else { 1.0 };
        let (cx, cy) = (k * rx * y / ry, -k * ry * x / rx);
        let centre = [c * cx - s * cy + (o[0] + z[0]) / 2.0, s * cx + c * cy + (o[1] + z[1]) / 2.0];
        let a0 = ((y - cy) / ry).atan2((x - cx) / rx);
        let mut tour = ((-y - cy) / ry).atan2((-x - cx) / rx) - a0;
        let plein = std::f32::consts::TAU;
        if horaire && tour < 0.0 {
            tour += plein;
        } else if !horaire && tour > 0.0 {
            tour -= plein;
        }
        let n = (4.0 * tour.abs() / plein).ceil().max(1.0) as usize * coupes(1.6 * rx.max(ry), self.cote);
        for i in 1..=n {
            let (b, a) = (a0 + tour * i as f32 / n as f32).sin_cos();
            self.vers(if i == n { z } else { [centre[0] + c * rx * a - s * ry * b, centre[1] + s * rx * a + c * ry * b] });
        }
    }

    fn faire(&mut self, k: u8, l: &mut Lecteur) -> Option<()> {
        let base = if k.is_ascii_lowercase() { self.p } else { [0.0; 2] };
        fn point(l: &mut Lecteur, base: P) -> Option<P> {
            Some([base[0] + l.nombre()?, base[1] + l.nombre()?])
        }
        let (o, majuscule) = (self.p, k.to_ascii_uppercase());
        // Le reflet de la dernière poignée, si la courbe d'avant était de la même famille
        let reflet = self.poignee.take().filter(|q| q.0 == if matches!(majuscule, b'C' | b'S') { b'C' } else { b'Q' }).map_or(o, |q| [2.0 * o[0] - q.1[0], 2.0 * o[1] - q.1[1]]);
        match majuscule {
            b'M' => {
                let p = point(l, base)?;
                self.lever(false);
                (self.p, self.ici) = (p, vec![p]);
            }
            b'L' => {
                let p = point(l, base)?;
                self.vers(p);
            }
            b'H' => {
                let x = base[0] + l.nombre()?;
                self.vers([x, o[1]]);
            }
            b'V' => {
                let y = base[1] + l.nombre()?;
                self.vers([o[0], y]);
            }
            b'C' | b'S' => {
                let a = if majuscule == b'C' { point(l, base)? } else { reflet };
                let (b, z) = (point(l, base)?, point(l, base)?);
                self.courbe(a, b, z);
                self.poignee = Some((b'C', b));
            }
            b'Q' | b'T' => {
                let a = if majuscule == b'Q' { point(l, base)? } else { reflet };
                let z = point(l, base)?;
                let tiers = |p: P| [0, 1].map(|i| p[i] + 2.0 / 3.0 * (a[i] - p[i]));
                self.courbe(tiers(o), tiers(z), z);
                self.poignee = Some((b'Q', a));
            }
            b'A' => {
                let (rx, ry, incline) = (l.nombre()?, l.nombre()?, l.nombre()?);
                let (grand, horaire) = (l.drapeau()?, l.drapeau()?);
                let z = point(l, base)?;
                self.arc(rx, ry, incline, grand, horaire, z);
            }
            b'Z' => self.lever(true),
            _ => return None,
        }
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// La part couverte en tout, et celle d'un point.
    fn mesurer(corps: &str, n: usize) -> (f32, impl Fn(usize, usize) -> u8) {
        let v = Dessin::lire(&format!("<svg viewBox=\"0 0 10 10\">{corps}</svg>")).unwrap().image(n);
        (v.iter().map(|p| *p as f32 / 255.0).sum::<f32>() / (n * n) as f32, move |x, y| v[y * n + x])
    }

    #[test]
    fn les_formes_ont_la_bonne_surface() {
        let proche = |a: f32, b: f32| assert!((a - b).abs() < 0.004, "{a} au lieu de {b}");
        proche(mesurer("<rect x='1' y='2' width='5' height='4'/>", 40).0, 0.20);
        proche(mesurer("<circle cx='5' cy='5' r='4'/>", 40).0, 0.5027);
        // Le même cercle en arcs, drapeaux collés, puis au trait
        proche(mesurer("<path d='M1 5a4 4 0 018 0a4 4 0 01-8 0z'/>", 40).0, 0.5027);
        proche(mesurer("<circle cx='5' cy='5' r='3.5' fill='none' stroke='#123' stroke-width='1'/>", 40).0, 0.2199);
        proche(mesurer("<path d='M2 5h6' fill='none' stroke='red' stroke-width='2' stroke-linecap='square'/>", 40).0, 0.16);
        proche(mesurer("<g transform='translate(5 5) rotate(90) scale(.5)'><rect width='4' height='8'/></g>", 40).0, 0.08);
    }

    #[test]
    fn les_creux_et_les_coins() {
        let trou = "<path fill-rule='evenodd' d='M1 1H9V9H1ZM3 3H7V7H3Z'/>";
        assert_eq!(mesurer(trou, 20).1(10, 10), 0);
        assert_eq!(mesurer(&trou.replace("evenodd", "nonzero"), 20).1(10, 10), 255);
        // Un coin vif remplit sa pointe, un coin coupé non
        let coin = |c: &str| mesurer(&format!("<path d='M2 9V2H9' fill='none' stroke='red' stroke-width='2' stroke-linejoin='{c}'/>"), 20).1(2, 2);
        assert_eq!((coin("miter"), coin("bevel")), (255, 0));
    }

    #[test]
    fn un_fichier_abime_ne_casse_rien() {
        for t in ["", "<svg", "<svg>", "<svg viewBox='0 0 0 0'><path d='M0 0h1'/></svg>", "<svg viewBox='0 0 9 9'></svg>", "<!-- ", "<svg viewBox='0 0 9 9'><path d='"] {
            assert!(Dessin::lire(t).is_none(), "{t}");
        }
        // Une faute au milieu garde ce qui précède
        assert!(Dessin::lire("<svg viewBox='0 0 9 9'><path d='M0 0h5v5h-5zL?'/></svg>").is_some());
    }
}
