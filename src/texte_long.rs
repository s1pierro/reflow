//! Le texte long : plusieurs lignes, qui défilent, avec un curseur, une sélection et le
//! presse-papiers (docs/contrat.md, point 3).
//!
//! Le module tient son texte et le prête à chaque image ; le curseur, la sélection et le
//! défilement sont ici, dans `Ui::longs`. Le découpage en lignes se garde d'une image à l'autre :
//! une frappe ne refait que le paragraphe qu'elle touche.
//!
//! Les positions sont en octets dans le texte, toujours entre deux caractères.

use crate::clavier::Frappe;
use crate::contrat::{Endroit, CHASSE_FIXE, NUMEROS};
use crate::draw::Rect;
use crate::presse;
use crate::text::Text;
use crate::ui::{sub_id, Id, Sense};
use crate::widgets::{Body, Cx};

/// Une ligne à l'écran : un paragraphe trop large en fait plusieurs, au même numéro. `fin` ne
/// compte pas le retour à la ligne.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Ligne {
    debut: usize,
    fin: usize,
    numero: usize,
}

/// Ce dont dépend le découpage, en plus du texte.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Style {
    px: f32,
    mono: bool,
    largeur: f32,
    /// L'atlas des lettres : plein, il a pu donner de fausses largeurs.
    lettres: u32,
}

impl Style {
    /// La place de `c`, à `x` du début de sa ligne : une tabulation va à la prochaine colonne.
    fn avance(&self, t: &mut Text, c: char, x: f32) -> f32 {
        match c {
            '\t' => {
                let pas = 4.0 * t.avance(' ', self.px, self.mono).max(1.0);
                pas - x % pas
            }
            c if c.is_control() => 0.0,
            c => t.avance(c, self.px, self.mono),
        }
    }

    fn mesurer(&self, t: &mut Text, s: &str) -> f32 {
        s.chars().fold(0.0, |x, c| x + self.avance(t, c, x))
    }

    /// Découpe un paragraphe, aux espaces ; un mot trop long, n'importe où.
    fn couper(&self, t: &mut Text, texte: &str, debut: usize, fin: usize, numero: usize, lignes: &mut Vec<Ligne>) {
        let fin = if texte[debut..fin].ends_with('\r') { fin - 1 } else { fin };
        let (mut tete, mut x, mut espace) = (debut, 0.0, None);
        for (i, c) in texte[debut..fin].char_indices() {
            let i = debut + i;
            let mut a = self.avance(t, c, x);
            // Les espaces du bout dépassent sans se voir
            if x + a > self.largeur && i > tete && !c.is_whitespace() {
                let coupe = espace.take().unwrap_or(i);
                lignes.push(Ligne { debut: tete, fin: coupe, numero });
                tete = coupe;
                x = self.mesurer(t, &texte[coupe..i]);
                a = self.avance(t, c, x);
            }
            x += a;
            if c.is_whitespace() {
                espace = Some(i + c.len_utf8());
            }
        }
        lignes.push(Ligne { debut: tete, fin, numero });
    }

    /// Découpe les paragraphes entiers de `debut` à `fin`, numérotés depuis `numero`.
    fn decouper(&self, t: &mut Text, texte: &str, mut debut: usize, fin: usize, mut numero: usize) -> Vec<Ligne> {
        let mut lignes = Vec::new();
        loop {
            let bout = texte[debut..fin].find('\n').map_or(fin, |i| debut + i);
            self.couper(t, texte, debut, bout, numero, &mut lignes);
            if bout == fin {
                return lignes;
            }
            (debut, numero) = (bout + 1, numero + 1);
        }
    }
}

fn retours(s: &str) -> usize {
    s.bytes().filter(|b| *b == b'\n').count()
}

/// Un texte découpé pour l'écran. Il a toujours au moins une ligne, même vide.
struct Mise {
    texte: String,
    style: Style,
    lignes: Vec<Ligne>,
    /// Combien de paragraphes : le dernier numéro.
    nombre: usize,
}

impl Mise {
    fn new(t: &mut Text, texte: &str, style: Style) -> Mise {
        let lignes = style.decouper(t, texte, 0, texte.len(), 1);
        Mise { texte: texte.into(), style, nombre: retours(texte) + 1, lignes }
    }

    /// Met `neuf` à la place de `a..b`, et redécoupe les seuls paragraphes touchés.
    fn changer(&mut self, t: &mut Text, a: usize, b: usize, neuf: &str) {
        let p = self.texte[..a].rfind('\n').map_or(0, |i| i + 1);
        let q = self.texte[b..].find('\n').map_or(self.texte.len(), |i| b + i);
        let i = self.lignes.partition_point(|l| l.debut < p);
        let j = self.lignes.partition_point(|l| l.debut <= q);
        let (numero, otes, mis) = (self.lignes[i].numero, retours(&self.texte[a..b]), retours(neuf));
        self.texte.replace_range(a..b, neuf);
        let decaler = |x: usize| x + neuf.len() - (b - a);
        for l in &mut self.lignes[j..] {
            (l.debut, l.fin, l.numero) = (decaler(l.debut), decaler(l.fin), l.numero + mis - otes);
        }
        let neuves = self.style.decouper(t, &self.texte, p, decaler(q), numero);
        drop(self.lignes.splice(i..j, neuves));
        self.nombre = self.nombre + mis - otes;
    }

    /// La position valable la plus proche avant `p`.
    fn borner(&self, p: usize) -> usize {
        let mut p = p.min(self.texte.len());
        while !self.texte.is_char_boundary(p) {
            p -= 1;
        }
        p
    }

    /// Un caractère plus tôt, plus tard. Un retour à la ligne de Windows compte pour un seul.
    fn precedent(&self, p: usize) -> usize {
        let avant = &self.texte[..p];
        if avant.ends_with("\r\n") {
            return p - 2;
        }
        p - avant.chars().next_back().map_or(0, char::len_utf8)
    }

    fn suivant(&self, p: usize) -> usize {
        let apres = &self.texte[p..];
        if apres.starts_with("\r\n") {
            return p + 2;
        }
        p + apres.chars().next().map_or(0, char::len_utf8)
    }

    /// La ligne où se trouve `p`.
    fn ligne(&self, p: usize) -> usize {
        self.lignes.partition_point(|l| l.debut <= p).max(1) - 1
    }

    /// La position la plus proche de `x` dans la ligne `i`.
    fn en(&self, t: &mut Text, i: usize, x: f32) -> usize {
        let l = self.lignes[i];
        let mut ici = 0.0;
        for (j, c) in self.texte[l.debut..l.fin].char_indices() {
            let a = self.style.avance(t, c, ici);
            if x < ici + a / 2.0 {
                return l.debut + j;
            }
            ici += a;
        }
        // Le bout d'une ligne coupée est aussi le début de la suivante : rester sur celle-ci
        let coupee = self.lignes.get(i + 1).is_some_and(|s| s.debut == l.fin);
        if coupee { self.precedent(l.fin).max(l.debut) } else { l.fin }
    }

    /// Le mot autour de `p`, ou le signe qui suit.
    fn mot(&self, p: usize) -> Option<(usize, usize)> {
        let lettre = |c: char| c.is_alphanumeric() || c == '_';
        let (avant, apres) = self.texte.split_at(p);
        let a = avant.char_indices().rev().take_while(|(_, c)| lettre(*c)).last().map_or(p, |(i, _)| i);
        let b = apres.char_indices().find(|(_, c)| !lettre(*c)).map_or(self.texte.len(), |(i, _)| p + i);
        if a < b {
            return Some((a, b));
        }
        let c = apres.chars().next().filter(|c| !c.is_whitespace())?;
        Some((p, p + c.len_utf8()))
    }

    /// Ce qu'écrit la touche Entrée en `p` : la fin de ligne du texte ; en chasse fixe, avec les
    /// espaces du début de la ligne, comme pour du code.
    fn entree(&self, p: usize) -> String {
        let fin = if self.texte.contains("\r\n") { "\r\n" } else { "\n" };
        let debut = self.texte[..p].rfind('\n').map_or(0, |i| i + 1);
        let marge = if self.style.mono { self.texte[debut..p].chars().take_while(|c| matches!(c, ' ' | '\t')).collect() } else { String::new() };
        format!("{fin}{marge}")
    }
}

/// Ce qui dure d'une image à l'autre, pour un texte long.
#[derive(Default)]
pub struct Etat {
    /// La surface où il est.
    pub surface: Id,
    defil: f32,
    /// La sélection va de l'une à l'autre ; égales, il n'y a que le curseur.
    ancre: usize,
    curseur: usize,
    /// La barre se montre même sans sélection, pour coller.
    barre: bool,
    /// Le module vient d'y mettre le curseur : sa ligne se voit, même sans le clavier.
    pose: bool,
    /// Ramener le curseur à l'écran.
    montrer: bool,
    /// La place libre à la dernière image : le clavier la réduit.
    libre: (f32, f32),
    /// Où était le clavier flottant, et la part choisie : au-dessus de lui (0) ou dessous (1).
    cote: Option<(Rect, usize)>,
    /// L'écart entre le doigt et le bout de sélection qu'il tient, ou la poignée de défilement.
    tenue: Option<(f32, f32)>,
    ascenseur: Option<f32>,
    mise: Option<Mise>,
}

impl Etat {
    /// Il n'est plus dessiné : ne garder que sa place dans le texte.
    pub fn alleger(&mut self) {
        (self.mise, self.tenue, self.ascenseur) = (None, None, None);
    }

    fn bouts(&self) -> (usize, usize) {
        (self.ancre.min(self.curseur), self.ancre.max(self.curseur))
    }

    fn aller(&mut self, p: usize) {
        (self.ancre, self.curseur, self.barre, self.montrer, self.pose) = (p, p, false, true, false);
    }

    /// Met `neuf` à la place de la sélection, ou au curseur.
    fn ecrire(&mut self, t: &mut Text, m: &mut Mise, neuf: &str) {
        let (a, b) = self.bouts();
        m.changer(t, a, b, neuf);
        self.aller(a + neuf.len());
    }

    /// Met le presse-papiers à la place de la sélection ; faux s'il est vide.
    fn coller(&mut self, t: &mut Text, m: &mut Mise) -> bool {
        let Some(s) = presse::lire() else { return false };
        // Les fins de ligne du presse-papiers prennent celles du texte
        let s = s.replace("\r\n", "\n");
        let s = if m.texte.contains("\r\n") { s.replace('\n', "\r\n") } else { s };
        self.ecrire(t, m, &s);
        true
    }

    /// Applique une frappe ; vrai si le texte a changé.
    fn frapper(&mut self, t: &mut Text, m: &mut Mise, f: Frappe) -> bool {
        let (a, b) = self.bouts();
        match f {
            Frappe::Car(c) => self.ecrire(t, m, c.encode_utf8(&mut [0; 4])),
            Frappe::Entree => {
                let s = m.entree(a);
                self.ecrire(t, m, &s);
            }
            Frappe::Effacer => {
                if a == b {
                    self.ancre = m.precedent(a);
                }
                if self.ancre == self.curseur {
                    return false;
                }
                self.ecrire(t, m, "");
            }
            Frappe::Coller => return self.coller(t, m),
            // Une sélection se replie d'abord sur son bout
            Frappe::Gauche => {
                self.aller(if a == b { m.precedent(a) } else { a });
                return false;
            }
            Frappe::Droite => {
                self.aller(if a == b { m.suivant(b) } else { b });
                return false;
            }
        }
        true
    }
}

/// Où le texte se montre : la place des lignes, la hauteur d'une ligne, le défilement.
#[derive(Clone, Copy)]
struct Vue {
    r: Rect,
    lh: f32,
    defil: f32,
}

impl Vue {
    /// Le haut du curseur en `p`.
    fn place(&self, t: &mut Text, m: &Mise, p: usize) -> (f32, f32) {
        let i = m.ligne(p);
        let l = m.lignes[i];
        let x = m.style.mesurer(t, &m.texte[l.debut..p.min(l.fin)]);
        ((self.r.x + x).min(self.r.right()), self.r.y + i as f32 * self.lh - self.defil)
    }

    /// La position sous le doigt.
    fn sous(&self, t: &mut Text, m: &Mise, x: f32, y: f32) -> usize {
        let i = ((y - self.r.y + self.defil) / self.lh).floor().max(0.0) as usize;
        m.en(t, i.min(m.lignes.len() - 1), x - self.r.x)
    }
}

/// Ce qui reste de `r` au-dessus du clavier flottant `c`, et dessous, s'il en couvre une partie.
fn degager(r: Rect, c: Rect) -> Option<[Rect; 2]> {
    let i = r.intersect(&c);
    if i.w <= 0.0 || i.h <= 0.0 {
        return None;
    }
    Some([Rect::new(r.x, r.y, r.w, i.y - r.y), Rect::new(r.x, i.bottom(), r.w, r.bottom() - i.bottom())])
}

/// Les identifiants des poignées, au début et à la fin de la sélection, et de l'ascenseur.
const POIGNEES: usize = 1;
const ASCENSEUR: usize = 3;
/// Les actions sur la sélection.
const ACTIONS: usize = 10;
const NOMS: [&str; 4] = ["Couper", "Copier", "Coller", "Tout"];
/// La hauteur de leur barre, et son écart à la sélection, dessus et dessous, en dp.
const BARRE: f32 = 40.0;
const DESSUS: f32 = 6.0;
const DESSOUS: f32 = 26.0;

/// Un texte long demandé par un module. `lignes` : sa hauteur ; 0, tout ce qui reste de la
/// surface.
pub struct Demande<'a> {
    pub cle: Id,
    pub vide: &'a str,
    pub texte: &'a str,
    pub lignes: u32,
    pub options: u32,
    /// Il prend tout ce qui reste, marges comprises, et n'a pas de cadre.
    pub bords: bool,
    /// Choisir ce qui est entre ces deux endroits, en octets ; égaux, y mettre le curseur.
    pub aller: Option<(usize, usize)>,
}

/// Dessine un texte long ; rend le nouveau texte s'il a changé, et où l'on y est. Ajoute à `touches` les actions
/// de sa barre, pour le pilote.
pub fn dessiner(cx: &mut Cx, b: &mut Body, q: Demande, touches: &mut Vec<(&'static str, Rect)>) -> (Option<String>, Endroit) {
    let (d, col, k) = (cx.dp, cx.couleurs(), q.cle);
    let mono = q.options & CHASSE_FIXE != 0;
    let px = cx.px(if mono { 14.0 } else { 16.0 });
    let lh = (px * 1.4).round().max(1.0);
    let (pad, pv) = ((cx.pad() * 0.75).round(), (6.0 * d).round());
    let marge = (cx.theme.marge * 0.4 * d).round();

    // Sa place
    let zone = b.rect();
    // Jusqu'aux bords, la dernière ligne garde dessous la place des poignées
    let (r, bas, trait_haut) = if q.bords {
        let (r, suite) = b.jusqu_aux_bords(d);
        let bas = (20.0 * d).round();
        let r = Rect::new(r.x, r.y, r.w, r.h.max(3.0 * lh + pv + bas).floor());
        b.finir_au_bord(r.bottom());
        (r, bas, suite)
    } else {
        let h = match q.lignes {
            0 => (b.reste(d) - marge - 1.0).max(3.0 * lh + 2.0 * pv),
            n => n.min(500) as f32 * lh + 2.0 * pv,
        };
        let r = Rect::new(b.x, b.y + marge, b.w, h.floor());
        b.y = r.bottom() + if q.lignes == 0 { 0.0 } else { (cx.theme.marge * 1.2 * d).round() };
        (r, pv, false)
    };

    let mut e = cx.ui.longs.remove(&k).unwrap_or_default();
    e.surface = b.id();
    let focus = cx.ui.saisie.cible == Some(k);
    if cx.ui.saisie.lache == Some(k) {
        cx.ui.saisie.lache = None;
    }

    // Son découpage : celui de la dernière image s'il vaut encore
    let connue = e.mise.take().filter(|m| m.texte == q.texte);
    let nombre = connue.as_ref().map_or_else(|| retours(q.texte) + 1, |m| m.nombre);
    let numeros = if q.options & NUMEROS != 0 { (cx.mesure_mono("0", 12.0) * nombre.to_string().len().max(2) as f32 + 10.0 * d).round() } else { 0.0 };
    let gauche = r.x + pad + numeros;
    let dedans = Rect::new(gauche, r.y + pv, (r.right() - pad - gauche).max(px), r.h - pv - bas);
    let style = Style { px, mono, largeur: dedans.w, lettres: cx.text.generation };
    let mut m = match connue {
        Some(m) if m.style == style => m,
        _ => Mise::new(cx.text, q.texte, style),
    };
    // Le module a pu changer le texte
    (e.ancre, e.curseur) = (m.borner(e.ancre), m.borner(e.curseur));
    if cx.ui.saisie.selection != Some(k) {
        (e.ancre, e.barre) = (e.curseur, false);
    }
    if let Some((a, z)) = q.aller {
        e.aller(m.borner(z));
        (e.ancre, e.pose, e.cote) = (m.borner(a), true, None);
    }

    // Le clavier
    let mut change = false;
    if focus {
        for f in std::mem::take(&mut cx.ui.saisie.frappes) {
            change |= e.frapper(cx.text, &mut m, f);
        }
    }

    // La barre de la sélection
    if let Some(i) = (0..NOMS.len()).find(|i| cx.ui.clicked(sub_id(k, ACTIONS + i))) {
        let (a, z) = e.bouts();
        if i < 2 && a < z {
            presse::copier(&m.texte[a..z]);
        }
        match i {
            0 if a < z => {
                e.ecrire(cx.text, &mut m, "");
                change = true;
            }
            1 => e.aller(z),
            2 => change |= e.coller(cx.text, &mut m),
            3 => (e.ancre, e.curseur, e.barre) = (0, m.texte.len(), true),
            _ => {}
        }
    }

    // Le doigt. Un texte qui tient entier laisse défiler la surface
    e.defil -= cx.ui.take_scroll(k);
    let defile = m.lignes.len() as f32 * lh > dedans.h;
    cx.ui.region_add(k, r, Sense::Texte { scroll: if defile { k } else { b.id() }, tenir: sub_id(k, POIGNEES + 1) });
    let vue = Vue { r: dedans, lh, defil: e.defil };
    let mut demande = false;
    if let Some((x, y)) = cx.ui.appui_long(k) {
        // Un mot, que le doigt peut étendre sans se lever ; ailleurs, de quoi coller
        let p = vue.sous(cx.text, &m, x, y);
        let mot = m.mot(p);
        (e.ancre, e.curseur) = mot.unwrap_or((p, p));
        (e.barre, e.tenue) = (true, mot.map(|_| (0.0, 0.0)));
    } else if let Some((x, y)) = cx.ui.clic_en(k) {
        let p = vue.sous(cx.text, &m, x, y);
        let (ici, choisi) = (e.curseur == p, e.ancre != e.curseur);
        e.aller(p);
        e.cote = None;
        if cx.ui.double_tapped(k) {
            (e.ancre, e.curseur) = m.mot(p).unwrap_or((p, p));
            e.barre = true;
        } else if focus && ici && !choisi {
            // Toucher le curseur : de quoi coller
            e.barre = true;
        }
        demande = !focus;
    }

    // Les poignées, sous les deux bouts de la sélection
    let mut tenu = false;
    if e.ancre != e.curseur {
        let (a, z) = e.bouts();
        for (i, (ici, autre)) in [(a, z), (z, a)].into_iter().enumerate() {
            let (x, y) = vue.place(cx.text, &m, ici);
            // Près d'un bord, elle reste assez large pour le doigt
            let (x0, large) = if i == 0 {
                let x0 = (x - 34.0 * d).max(zone.x);
                (x0, (x + 6.0 * d - x0).max(28.0 * d))
            } else {
                ((x - 6.0 * d).min(zone.right() - 28.0 * d), 40.0 * d)
            };
            let prise = Rect::new(x0, y + lh - 4.0 * d, large, 36.0 * d);
            let Some(g) = cx.ui.drag(sub_id(k, POIGNEES + i), prise) else { continue };
            tenu = true;
            if e.tenue.is_none() {
                (e.ancre, e.curseur) = (autre, ici);
                e.tenue = Some((x - g.x, y + lh / 2.0 - g.y));
            }
            if let Some((dx, dy)) = e.tenue.filter(|_| g.moved) {
                // Une sélection ne devient jamais vide sous le doigt
                let p = vue.sous(cx.text, &m, g.x + dx, g.y + dy);
                if p != e.ancre {
                    e.curseur = p;
                }
                // Près d'un bord, le texte défile
                let bord = if g.y < dedans.y + lh { -0.3 } else if g.y > dedans.bottom() - lh { 0.3 } else { 0.0 };
                if bord != 0.0 {
                    e.defil += bord * lh;
                    crate::android::reveiller();
                }
            }
        }
    }
    if !tenu {
        e.tenue = None;
    }
    let (a, z) = e.bouts();
    if a != z || e.barre {
        cx.ui.saisie.selectionner(k);
    } else if cx.ui.saisie.selection == Some(k) {
        cx.ui.saisie.selection = None;
    }

    // Le défilement : le curseur qui vient de bouger reste en vue, clavier compris
    let total = m.lignes.len() as f32 * lh;
    let clavier = cx.ui.saisie.clavier;
    let libre = match degager(dedans, clavier).filter(|_| focus) {
        Some(parts) => {
            // Du côté de la ligne touchée, pour qu'elle ne saute pas, s'il y a de quoi écrire ;
            // et du même côté tant que le clavier ne bouge pas
            let milieu = vue.place(cx.text, &m, e.curseur).1 + lh / 2.0;
            let garde = e.cote.filter(|c| c.0 == clavier).map(|c| c.1);
            let i = garde.or_else(|| parts.iter().position(|p| p.contains(p.cx(), milieu)));
            let i = i.filter(|&i| parts[i].h >= 3.0 * lh).unwrap_or((parts[1].h > parts[0].h) as usize);
            e.cote = Some((clavier, i));
            parts[i]
        }
        None => {
            e.cote = None;
            dedans
        }
    };
    let libre = if libre.h < lh { dedans } else { libre };
    if focus && e.libre != (libre.y - r.y, libre.h) {
        (e.libre, e.montrer) = ((libre.y - r.y, libre.h), true);
    }
    let (haut, cache) = (libre.y - dedans.y, dedans.bottom() - libre.bottom());
    if cx.ui.saisie.hauteur != zone.h && focus {
        e.montrer = true;
    }
    let montrer = std::mem::take(&mut e.montrer) && !tenu;
    if montrer {
        let y = m.ligne(e.curseur) as f32 * lh;
        if q.aller.is_some() && !(y + lh - libre.h - haut..=y - haut).contains(&e.defil) {
            // Venu de loin, il se montre avec ce qui le précède
            e.defil = y - haut - libre.h / 3.0;
        }
        e.defil = e.defil.max(y + lh - libre.h - haut).min(y - haut);
    }
    let (mini, maxi) = (-haut, (total - dedans.h + cache).max(-haut));
    // Une poignée à droite, dès que le texte est long
    let hp = (dedans.h * dedans.h / total.max(1.0)).max(32.0 * d).min(dedans.h);
    let course = (dedans.h - hp).max(1.0);
    let hauteur_poignee = |defil: f32| dedans.y + ((defil - mini) / (maxi - mini).max(1.0)).clamp(0.0, 1.0) * course;
    if total > 2.0 * dedans.h {
        let y = hauteur_poignee(e.defil);
        match cx.ui.drag(sub_id(k, ASCENSEUR), Rect::new(r.right() - 22.0 * d, y, 22.0 * d, hp)) {
            Some(g) => {
                let ecart = *e.ascenseur.get_or_insert(y - g.y);
                if g.moved {
                    e.defil = mini + (g.y + ecart - dedans.y) / course * (maxi - mini);
                }
            }
            None => e.ascenseur = None,
        }
    }
    e.defil = e.defil.clamp(mini, maxi).round();
    let vue = Vue { defil: e.defil, ..vue };
    let (xc, yc) = vue.place(cx.text, &m, e.curseur);

    // Le clavier flottant se pose à côté de la ligne touchée, et n'en bouge plus
    let s = &mut cx.ui.saisie;
    if demande {
        (s.demande, s.hauteur, s.ancre) = (Some(k), 0.0, Some(Rect::new(r.x, yc, r.w, lh)));
        // Une ligne au bord du texte n'a de place pour sa barre que d'un côté : la lui laisser
        let barre = (DESSUS + BARRE + lh / d + DESSOUS + BARRE) * d;
        let (y0, y1) = ((r.bottom() - barre).max(r.y).min(yc), (r.y + barre).min(r.bottom()).max(yc + lh));
        s.aise = Some(Rect::new(r.x, y0, r.w, y1 - y0));
    }
    if focus {
        s.vu = true;
        if montrer {
            // La surface aussi, si elle défile
            s.hauteur = zone.h;
            let ecart = (yc + lh + pv - zone.bottom()).max(0.0) - (zone.y - yc + pv).max(0.0);
            if ecart != 0.0 {
                cx.ui.defiler(b.id(), -ecart);
                crate::android::reveiller();
            }
        }
    }

    // Le cadre, puis les lignes qui se voient
    let rayon = cx.theme.rayon(cx.commande()) * 0.4;
    let fil = d.max(1.0);
    if !q.bords {
        cx.dl.rrect(r, rayon, if focus { col.accent } else { col.ligne });
        cx.dl.rrect(r.inset(if focus { 2.0 } else { 1.0 } * d), (rayon - d).max(0.0), col.surface);
    } else if trait_haut {
        cx.dl.rrect(Rect::new(r.x, r.y, r.w, fil), 0.0, col.ligne);
    }
    // Sans cadre, les lignes se voient jusqu'aux bords
    let (sur, sous) = if q.bords { (pv - if trait_haut { fil } else { 0.0 }, bas) } else { (0.0, 0.0) };
    cx.clip(Some(Rect::new(r.x, dedans.y - sur, r.w, dedans.h + sur + sous).intersect(&zone)));
    if m.texte.is_empty() {
        cx.text_at(dedans.x, dedans.y + lh / 2.0, q.vide, 16.0, col.pale);
    }
    let base = lh / 2.0 + cx.text.center_offset(px);
    let premiere = ((e.defil - sur) / lh).floor().max(0.0) as usize;
    let derniere = (((e.defil + dedans.h + sous) / lh).ceil().max(0.0) as usize).min(m.lignes.len());
    let posee = (e.pose && a == z).then(|| m.ligne(e.curseur));
    for i in premiere.min(derniere)..derniere {
        let (l, y) = (m.lignes[i], dedans.y + i as f32 * lh - e.defil);
        if Some(i) == posee {
            let [cr, cv, cb, _] = col.accent;
            cx.dl.rrect(Rect::new(r.x, y, r.w, lh), 0.0, [cr, cv, cb, 40]);
        }
        if numeros > 0.0 && (i == 0 || m.lignes[i - 1].numero != l.numero) {
            let n = l.numero.to_string();
            let w = cx.mesure_mono(&n, 12.0);
            cx.mono_at(dedans.x - 10.0 * d - w, y + lh / 2.0, &n, 12.0, col.pale);
        }
        if a < z && a <= l.fin && z > l.debut {
            let x0 = style.mesurer(cx.text, &m.texte[l.debut..a.clamp(l.debut, l.fin)]);
            let mut x1 = style.mesurer(cx.text, &m.texte[l.debut..z.min(l.fin)]);
            // Le retour à la ligne est choisi aussi : un peu de couleur après le dernier mot
            if z > l.fin && a <= l.fin {
                x1 += 5.0 * d;
            }
            let [cr, cv, cb, _] = col.accent;
            cx.dl.rrect(Rect::new(dedans.x + x0, y, (x1 - x0).min(dedans.right() - dedans.x - x0).max(0.0), lh), 0.0, [cr, cv, cb, 70]);
        }
        let mut x = 0.0;
        for bout in m.texte[l.debut..l.fin].split_inclusive('\t') {
            // Les signes invisibles n'ont pas de place, donc pas de dessin
            let mots: String = bout.chars().filter(|c| !c.is_control()).collect();
            cx.text.dessiner(cx.dl, dedans.x + x, y + base, &mots, px, col.texte, mono);
            x = bout.chars().fold(x, |x, c| x + style.avance(cx.text, c, x));
        }
    }
    if (focus || e.barre || e.pose) && a == z {
        cx.dl.rrect(Rect::new(xc.min(dedans.right() - 2.0 * d), yc, 2.0 * d, lh), d, col.accent);
    }
    cx.clip(Some(zone));
    if total > dedans.h {
        let y = hauteur_poignee(e.defil);
        let w = if e.ascenseur.is_some() { 6.0 } else { 3.0 } * d;
        cx.dl.rrect(Rect::new(r.right() - w - 3.0 * d, y, w, hp), w / 2.0, [0x6C, 0x6C, 0x80, 140]);
    }

    // La sélection : ses poignées, puis sa barre, au-dessus d'elle si elle y tient
    let bouts = [a, z].map(|p| vue.place(cx.text, &m, p));
    if a < z {
        for (i, (x, y)) in bouts.into_iter().enumerate().filter(|(_, p)| p.1 > dedans.y - lh / 2.0 && p.1 < dedans.bottom() - lh / 2.0) {
            let c = 16.0 * d;
            cx.dl.rrect(Rect::new(x - d, y, 2.0 * d, lh + 4.0 * d), d, col.accent);
            let x = if i == 0 { (x - c + d).max(zone.x) } else { (x + d).min(zone.right() - c) };
            cx.dl.rrect(Rect::new(x, y + lh + 2.0 * d, c, c), c / 2.0, col.accent);
        }
    }
    if !tenu && (a < z || e.barre) {
        let actions = if a < z { 0..NOMS.len() } else { 2..NOMS.len() };
        let textes: Vec<(usize, f32)> = actions.map(|i| (i, cx.measure(NOMS[i], 15.0))).collect();
        let large: f32 = textes.iter().map(|t| t.1).sum();
        let bord = (24.0 * d).min(((r.w - 8.0 * d - large) / textes.len() as f32).max(4.0 * d));
        let (w, h) = (large + bord * textes.len() as f32, (BARRE * d).round());
        let [(x0, y0), (x1, y1)] = bouts;
        let milieu = if y0 == y1 { (x0 + x1) / 2.0 } else { dedans.cx() };
        // Ce que le clavier laisse voir, marges comprises
        let (ciel, sol) = (if haut > 0.0 { libre.y } else { r.y }, if cache > 0.0 { libre.bottom() } else { r.bottom() });
        let dessus = y0 - h - DESSUS * d;
        let dessous = y1 + lh + if a < z { DESSOUS } else { DESSUS } * d;
        let y = if dessus >= ciel {
            dessus
        } else if dessous >= ciel && dessous + h <= sol {
            dessous
        } else {
            ciel + 4.0 * d
        };
        let y = y.min(sol - h - 4.0 * d).max(r.y);
        let barre = Rect::new((milieu - w / 2.0).min(r.right() - w - 4.0 * d).max(r.x + 4.0 * d), y, w, h);
        cx.ui.region_add(sub_id(k, ACTIONS - 1), barre, Sense::Sink);
        cx.dl.shadow(Rect::new(barre.x, barre.y + 2.0 * d, w, h), 8.0 * d, 10.0 * d, col.ombre);
        cx.dl.rrect(barre.inset(-d), 9.0 * d, col.ligne);
        cx.dl.rrect(barre, 8.0 * d, col.surface);
        let mut x = barre.x;
        for (i, l) in textes {
            let (case, ki) = (Rect::new(x, barre.y, l + bord, h), sub_id(k, ACTIONS + i));
            cx.ui.region_add(ki, case, Sense::Click { scroll: None });
            if cx.ui.pressed(ki) {
                cx.dl.rrect(case, 8.0 * d, col.puce);
            }
            cx.centered(case, NOMS[i], 15.0, col.accent);
            let vu = case.intersect(&zone);
            if vu.h >= 1.0 {
                touches.push((NOMS[i], vu));
            }
            x += l + bord;
        }
    }

    let neuf = change.then(|| m.texte.clone());
    // Les lignes entières à l'écran ; un peu de jeu, pour un défilement arrondi
    let premiere = ((e.defil / lh - 0.1).ceil().max(0.0) as usize).min(m.lignes.len() - 1);
    let derniere = (((e.defil + dedans.h) / lh + 0.1).floor() as usize).clamp(premiere + 1, m.lignes.len()) - 1;
    let (debut, fin) = e.bouts();
    let endroit = Endroit { debut, fin, haut: m.lignes[premiere].debut, bas: m.lignes[derniere].fin };
    e.mise = Some(m);
    cx.ui.longs.insert(k, e);
    (neuf, endroit)
}
