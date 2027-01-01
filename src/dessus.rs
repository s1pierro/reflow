//! Ce qu'un élément de module ouvre par-dessus tout le reste : la liste d'un menu, une question
//! (docs/contrat.md, point 3).
//!
//! L'élément se redemande à chaque image, pendant le dessin du module ; il se dessine après les
//! fenêtres et les panneaux (`montrer`). La réponse attend l'image suivante, où l'élément la
//! lit. Un élément qui ne se redemande plus, sa fenêtre fermée par exemple, disparaît.

use crate::draw::Rect;
use crate::ui::{id, sub_id, Id, Sense};
use crate::widgets::{Body, Cx, Icon, Scrolls};

#[derive(Clone, PartialEq, Debug)]
pub enum Dessus {
    /// `icones`, `details` : un par nom, ou aucun.
    Menu { id: Id, ancre: Rect, noms: Vec<String>, icones: Vec<Option<Icon>>, details: Vec<String>, choisi: usize },
    Question { id: Id, texte: String, oui: String },
}

/// Gardé par `Ui` d'une image à l'autre.
#[derive(Default)]
pub struct Etat {
    /// Le menu déplié.
    deroule: Option<Id>,
    demande: Option<Dessus>,
    reponse: Option<(Id, usize)>,
    /// Combien de demandes jusqu'ici : un élément qui en fait une se redessine à chaque image.
    demandes: u32,
    /// Un menu ou une question était à l'écran à la dernière image.
    ouvert: bool,
    /// Un élément vient de lire sa réponse, à cette image.
    repondu: bool,
}

impl Etat {
    /// La réponse à cet élément, une seule fois.
    pub fn reponse(&mut self, k: Id) -> Option<usize> {
        let r = self.reponse.take_if(|r| r.0 == k)?;
        self.repondu = true;
        // Ce qu'elle change a pu être dessiné avant : il faut encore une image
        crate::android::reveiller();
        Some(r.1)
    }

    /// Le premier demandé passe ; un seul se montre à la fois.
    pub fn demander(&mut self, d: Dessus) {
        self.demandes = self.demandes.wrapping_add(1);
        self.demande.get_or_insert(d);
    }

    pub fn demandes(&self) -> u32 {
        self.demandes
    }

    /// Le doigt qui se pose le fait sur un menu ou une question, pas sur ce qu'il y a dessous.
    pub fn ouvert(&self) -> bool {
        self.ouvert
    }

    /// Un module répond, à cette image, à un choix fait dans un menu ou une question.
    pub fn repondu(&self) -> bool {
        self.repondu
    }

    /// Déplie la liste de cet élément, ou la referme si elle l'est déjà ; `None` les referme.
    pub fn derouler(&mut self, k: Option<Id>) {
        self.deroule = k.filter(|_| k != self.deroule);
    }

    pub fn deplie(&self, k: Id) -> bool {
        self.deroule == Some(k)
    }

    /// Cet élément a sa liste dépliée, ou une réponse à lire.
    pub fn attend(&self, k: Id) -> bool {
        self.deroule == Some(k) || self.reponse.is_some_and(|r| r.0 == k)
    }
}

const VOILE: Id = id("dessus/voile");
const LIGNE: Id = id("dessus/ligne");
const QUESTION: Id = id("dessus/question");

/// La ligne d'un menu dans la colonne : son libellé, et ce qui est choisi. Rend ce qu'on vient
/// de choisir dans la liste.
pub fn menu(cx: &mut Cx, b: &mut Body, k: Id, libelle: &str, noms: Vec<String>, icones: Vec<Option<Icon>>, choisi: usize) -> Option<usize> {
    let (d, col) = (cx.dp, cx.couleurs());
    let r = Rect::new(b.x, b.y + (cx.theme.marge * 0.4 * d).round(), b.w, cx.commande());
    if cx.ui.click(k, r, Some(b.id())) && !noms.is_empty() {
        cx.ui.dessus.deroule = Some(k);
    }
    let ouvert = cx.ui.dessus.deroule == Some(k);
    cx.dl.rrect(r, cx.theme.rayon(r.h), if ouvert || cx.ui.pressed(k) { col.ligne } else { col.puce });
    let (pad, fleche) = ((cx.pad() * 0.75).round(), 12.0 * d);
    let bout = r.right() - pad - fleche - 6.0 * d;
    let nom = noms.get(choisi).cloned().unwrap_or_default();
    let (large, long) = (cx.measure(libelle, 15.0), cx.measure(&nom, 15.0));
    if nom.is_empty() {
        cx.text_at(r.x + pad, r.cy(), libelle, 15.0, col.accent);
    } else {
        // Sans la place pour les deux, ce qui est choisi compte plus que le libellé
        if r.x + pad + large + 12.0 * d + long <= bout {
            cx.text_at(r.x + pad, r.cy(), libelle, 15.0, col.texte);
        }
        cx.text_at((bout - long).max(r.x + pad), r.cy(), &nom, 15.0, col.accent);
    }
    let (x, y, u) = (r.right() - pad - fleche / 2.0, r.cy(), fleche / 2.0);
    cx.dl.line([x - u, y - u / 2.0], [x, y + u / 2.0], 2.0 * d, col.pale);
    cx.dl.line([x, y + u / 2.0], [x + u, y - u / 2.0], 2.0 * d, col.pale);
    b.y += r.h + (cx.theme.marge * 1.2 * d).round();
    if ouvert {
        cx.ui.dessus.demander(Dessus::Menu { id: k, ancre: r, noms, icones, details: Vec::new(), choisi });
    }
    cx.ui.dessus.reponse(k)
}

/// Dessine dans `r` ce que les modules ont demandé. `replier` : le geste Retour vient de le
/// refermer. Rend ce qu'on peut y toucher : rien, si rien n'est ouvert.
pub fn montrer(cx: &mut Cx, scrolls: &mut Scrolls, r: Rect, replier: bool) -> Vec<(String, Rect)> {
    let etat = &mut cx.ui.dessus;
    let demande = etat.demande.take();
    // Les éléments ont été dessinés : une réponse que personne n'a lue est perdue
    etat.reponse = None;
    (etat.ouvert, etat.repondu) = (demande.is_some(), false);
    if !matches!(&demande, Some(Dessus::Menu { id, .. }) if etat.deroule == Some(*id)) {
        etat.deroule = None;
    }
    let mut touches = Vec::new();
    match demande {
        None => {}
        Some(Dessus::Question { id, texte, oui }) => {
            let reponse = if replier { Some(false) } else { question(cx, r, &texte, &oui, &mut touches) };
            if let Some(x) = reponse {
                (cx.ui.dessus.reponse, cx.ui.dessus.ouvert) = (Some((id, x as usize)), false);
                touches.clear();
                crate::android::reveiller();
            }
        }
        Some(Dessus::Menu { id, ancre, noms, icones, details, choisi }) => {
            // Toucher à côté le referme
            let mut fini = replier | cx.ui.click(VOILE, r, None);
            if !fini {
                let choix = liste(cx, scrolls, r, sub_id(id, 1), ancre, (&noms, &icones, &details), choisi, &mut touches);
                cx.ui.dessus.reponse = choix.map(|i| (id, i));
                fini = choix.is_some();
            }
            if fini {
                (cx.ui.dessus.deroule, cx.ui.dessus.ouvert) = (None, false);
                touches.clear();
                crate::android::reveiller();
            }
        }
    }
    touches
}

/// La liste d'un menu, sous sa ligne ou au-dessus selon la place. Trop haute, elle défile.
#[allow(clippy::too_many_arguments)]
fn liste(cx: &mut Cx, scrolls: &mut Scrolls, r: Rect, zone: Id, ancre: Rect, (noms, icones, details): (&[String], &[Option<Icon>], &[String]), choisi: usize, touches: &mut Vec<(String, Rect)>) -> Option<usize> {
    let (d, col) = (cx.dp, cx.couleurs());
    let lh = (cx.theme.ligne * d).round();
    // Les marges du haut et du bas sont celles d'un corps qui défile
    let contenu = noms.len() as f32 * lh + 20.0 * d;
    // Un détail trop long laisse voir le nom
    let details: Vec<String> = details.iter().map(|t| cx.abreger(t, 13.0, r.w * 0.6)).collect();
    let detail = |i: usize| details.get(i).map_or("", String::as_str);
    let mut long = 0f32;
    for (i, n) in noms.iter().enumerate() {
        let suite = if detail(i).is_empty() { 0.0 } else { cx.measure(detail(i), 13.0) + 24.0 * d };
        long = long.max(cx.measure(n, 16.0) + suite);
    }
    let w = (long + if icones.is_empty() { 36.0 } else { 70.0 } * d).max(ancre.w).min(r.w - 8.0 * d);
    let (haut, bas) = (ancre.y - r.y, r.bottom() - ancre.bottom());
    let dessous = contenu + 6.0 * d <= bas || bas >= haut;
    let h = contenu.min((if dessous { bas } else { haut }) - 6.0 * d).max(lh + 20.0 * d).min(r.h);
    let y = if dessous { ancre.bottom() + 2.0 * d } else { ancre.y - h - 2.0 * d };
    let m = Rect::new(ancre.x.min(r.right() - w - 4.0 * d).max(r.x), y.min(r.bottom() - h).max(r.y), w, h);
    cx.dl.shadow(Rect::new(m.x, m.y + 2.0 * d, m.w, m.h), 10.0 * d, 10.0 * d, col.ombre);
    cx.dl.rrect(Rect::new(m.x - d, m.y - d, m.w + 2.0 * d, m.h + 2.0 * d), 11.0 * d, col.ligne);
    cx.dl.rrect(m, 10.0 * d, col.surface);
    let mut b = cx.body(zone, m, scrolls);
    let mut choix = None;
    for (i, n) in noms.iter().enumerate() {
        let y = b.y;
        let touche = match icones.get(i) {
            Some(icone) => cx.row_icone(&mut b, sub_id(LIGNE, i), *icone, true, n, detail(i), i == choisi),
            None if !detail(i).is_empty() => cx.row_icone(&mut b, sub_id(LIGNE, i), None, false, n, detail(i), i == choisi),
            None => cx.row(&mut b, sub_id(LIGNE, i), n, None, i == choisi),
        };
        if touche {
            choix = Some(i);
        }
        let vu = Rect::new(m.x, y, m.w, b.y - y).intersect(&m);
        if vu.h >= 1.0 {
            touches.push((n.clone(), vu));
        }
    }
    cx.body_end(b, scrolls);
    choix
}

/// Une question au milieu de `r`, avec « Annuler » et `oui`. Toucher à côté revient à annuler.
pub fn question(cx: &mut Cx, r: Rect, texte: &str, oui: &str, touches: &mut Vec<(String, Rect)>) -> Option<bool> {
    let (d, col) = (cx.dp, cx.couleurs());
    if cx.ui.click(sub_id(QUESTION, 0), r, None) {
        return Some(false);
    }
    cx.dl.rrect(r, 0.0, [0, 0, 0, 130]);
    let (marge, pas, hb) = (16.0 * d, 22.0 * d * cx.theme.texte, cx.commande());
    let large = (340.0 * d * cx.theme.texte).min(r.w - marge);
    let px = cx.px(15.0);
    let lignes: Vec<String> = texte.lines().flat_map(|l| cx.text.wrap(l, px, large - 2.0 * marge)).collect();
    let h = 3.0 * marge + lignes.len() as f32 * pas + hb;
    let m = Rect::new((r.cx() - large / 2.0).round(), (r.cy() - h / 2.0).round(), large, h);
    cx.ui.region_add(sub_id(QUESTION, 1), m, Sense::Sink);
    cx.dl.rrect(Rect::new(m.x - d, m.y - d, m.w + 2.0 * d, m.h + 2.0 * d), 11.0 * d, col.ligne);
    cx.dl.rrect(m, 10.0 * d, col.surface);
    for (i, l) in lignes.iter().enumerate() {
        cx.text_at(m.x + marge, m.y + marge + (i as f32 + 0.5) * pas, l, 15.0, col.texte);
    }
    let w = (m.w - 2.5 * marge) / 2.0;
    let mut reponse = None;
    for (i, (nom, teinte)) in [("Annuler", col.texte), (oui, col.accent)].into_iter().enumerate() {
        let q = Rect::new(m.x + marge + i as f32 * (w + marge / 2.0), m.bottom() - marge - hb, w, hb);
        let k = sub_id(QUESTION, 2 + i);
        if cx.ui.click(k, q, None) {
            reponse = Some(i == 1);
        }
        cx.dl.rrect(q, cx.theme.rayon(q.h), if cx.ui.pressed(k) { col.ligne } else { col.puce });
        cx.centered(q, nom, 15.0, teinte);
        touches.push((nom.to_string(), q));
    }
    reponse
}
