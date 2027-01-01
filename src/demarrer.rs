//! Le menu démarrer, que la maison de la barre déplie : chercher un module, retrouver les derniers
//! ouverts, et tous les autres par catégorie. L'Accueil se range de la même façon (`classer`).

use crate::draw::Rect;
use crate::fenetres::Modele;
use crate::ui::{id, sub_id, Id, Sense};
use crate::widgets::{Body, Cx, Icon, Scrolls};

const DEMARRER: Id = id("demarrer");
const CHERCHER: Id = id("demarrer/chercher");
const LISTE: Id = id("demarrer/liste");
const TUILE: Id = id("demarrer/tuile");

/// En dp : la largeur du menu, et celle que vise une tuile, qui donne le nombre de colonnes.
const LARGE: f32 = 420.0;
const TUILE_LARGE: f32 = 88.0;
/// La hauteur de résultats que le clavier laisse voir : deux rangées de tuiles.
const VISIBLES: f32 = 170.0;
/// Combien de modules récents se montrent.
const RECENTS: usize = 4;
/// La catégorie de ceux qui n'en disent pas.
pub const AUTRES: &str = "Autres";

/// Ce qu'on vient de toucher.
pub enum Choix {
    Ouvrir(String),
    Fermer,
}

#[derive(Default)]
pub struct Demarrer {
    pub ouvert: bool,
    cherche: String,
    /// La hauteur de ce qu'il montre, sans recherche : elle ne saute pas quand on tape.
    hauteur: f32,
    /// Ce qu'on peut y toucher, pour le pilote.
    pub places: Vec<(String, Rect)>,
}

impl Demarrer {
    pub fn basculer(&mut self) {
        self.ouvert = !self.ouvert;
        self.cherche.clear();
    }

    /// Le menu, en bas à gauche de `r`. `recents` : du dernier ouvert au plus ancien.
    pub fn montrer(&mut self, cx: &mut Cx, scrolls: &mut Scrolls, r: Rect, modeles: &[Modele], recents: &[String]) -> Option<Choix> {
        self.places.clear();
        // Toucher à côté referme
        if cx.ui.click(sub_id(DEMARRER, 0), r, None) {
            return Some(Choix::Fermer);
        }
        let (d, col) = (cx.dp, cx.couleurs());
        let marge = 6.0 * d;
        let w = (LARGE * d * cx.theme.texte).min(r.w - 2.0 * marge);
        let voulue = if self.hauteur > 0.0 { self.hauteur } else { r.h };
        let h = voulue.min(r.h * 0.85).round();
        let m = Rect::new(r.x + marge, (r.bottom() - h - marge).round(), w, h);
        cx.ui.region_add(sub_id(DEMARRER, 1), m, Sense::Sink);
        cx.dl.shadow(Rect::new(m.x, m.y + 2.0 * d, m.w, m.h), 10.0 * d, 10.0 * d, col.ombre);
        cx.dl.rrect(Rect::new(m.x - d, m.y - d, m.w + 2.0 * d, m.h + 2.0 * d), 11.0 * d, col.ligne);
        cx.dl.rrect(m, 10.0 * d, col.surface);

        // La recherche reste en place quand la liste défile
        let mut b = cx.calque(sub_id(DEMARRER, 2), m);
        let y = b.y;
        let (neuf, valide) = crate::clavier::champ_prete(cx, &mut b, CHERCHER, "Chercher un module", &self.cherche);
        self.places.push(("Chercher un module".into(), Rect::new(b.x, y, b.w, b.y - y)));
        cx.clip(None);
        if let Some(t) = neuf {
            self.cherche = t;
            scrolls.remove(&LISTE);
            crate::android::reveiller();
        }
        let tete = b.y - m.y;
        // Le clavier flottant laisse voir les premiers résultats
        if cx.ui.saisie.demande == Some(CHERCHER) || (cx.ui.saisie.demande.is_none() && cx.ui.saisie.cible == Some(CHERCHER)) {
            cx.ui.saisie.aise = Some(Rect::new(m.x, y, m.w, b.y - y + VISIBLES * d * cx.theme.texte));
        }
        let corps = Rect::new(m.x, m.y + tete, m.w, (m.h - tete - 4.0 * d).max(0.0));
        let mut b = cx.body(LISTE, corps, scrolls);
        let mut choisi = None;
        let quoi = plier(self.cherche.trim());
        if modeles.is_empty() {
            cx.paragraph(&mut b, "Aucun module n'est chargé. Dans le panneau Modules, touchez « Compiler et charger ».");
        } else if quoi.is_empty() {
            let derniers: Vec<&Modele> = recents.iter().filter_map(|n| modeles.iter().find(|m| m.nom == *n)).take(RECENTS).collect();
            if !derniers.is_empty() {
                cx.section(&mut b, "RÉCENTS");
                choisi = self.tuiles(cx, &mut b, sub_id(TUILE, 0), &derniers);
            }
            for (i, (categorie, l)) in classer(modeles).into_iter().enumerate() {
                cx.section(&mut b, &categorie.to_uppercase());
                choisi = self.tuiles(cx, &mut b, sub_id(TUILE, 1 + i), &l).or(choisi);
            }
        } else {
            let trouves = trouver(modeles, &quoi);
            if trouves.is_empty() {
                cx.paragraph(&mut b, "Aucun module ne correspond.");
            }
            choisi = self.tuiles(cx, &mut b, sub_id(TUILE, 0), &trouves);
            // Entrée ouvre le premier
            if let Some(m) = trouves.first().filter(|_| valide) {
                choisi = Some(m.nom.clone());
            }
        }
        cx.body_end(b, scrolls);
        let haute = tete + 4.0 * d + scrolls.get(&LISTE).map_or(0.0, |s| s.1);
        if quoi.is_empty() && (haute - self.hauteur).abs() > 0.5 {
            self.hauteur = haute;
            crate::android::reveiller();
        }
        choisi.map(Choix::Ouvrir)
    }

    /// Des tuiles côte à côte : l'icône, et le titre dessous, sur deux lignes au plus.
    fn tuiles(&mut self, cx: &mut Cx, b: &mut Body, base: Id, l: &[&Modele]) -> Option<String> {
        let (d, col, t, vue) = (cx.dp, cx.couleurs(), cx.theme.texte, b.rect());
        let n = ((b.w / (TUILE_LARGE * d * t)).floor() as usize).max(1);
        let (w, ic, pas, px) = (b.w / n as f32, (32.0 * d).round(), 17.0 * d * t, cx.px(13.0));
        let mut choisi = None;
        for (i, rang) in l.chunks(n).enumerate() {
            let titres: Vec<Vec<String>> = rang
                .iter()
                .map(|m| {
                    let mut l = cx.text.wrap(&m.titre, px, w - 8.0 * d);
                    if l.len() > 2 {
                        let suite = l.split_off(1).join(" ");
                        l.push(suite);
                    }
                    l.iter().map(|l| cx.abreger(l, 13.0, w - 8.0 * d)).collect()
                })
                .collect();
            let lignes = titres.iter().map(Vec::len).max().unwrap_or(1);
            let h = (8.0 * d + ic + 6.0 * d + pas * lignes as f32 + 6.0 * d).round();
            for (j, (m, titre)) in rang.iter().zip(&titres).enumerate() {
                let r = Rect::new(b.x + j as f32 * w, b.y, w, h);
                let k = sub_id(base, i * n + j);
                if cx.ui.click(k, r, Some(b.id())) {
                    choisi = Some(m.nom.clone());
                }
                if cx.ui.pressed(k) {
                    cx.dl.rrect(r, cx.theme.rayon(r.h).min(12.0 * d), col.puce);
                }
                cx.icon(Rect::new((r.cx() - ic / 2.0).round(), r.y + 8.0 * d, ic, ic), Icon::Module(id(&m.nom)), col.accent);
                for (q, l) in titre.iter().enumerate() {
                    cx.centered(Rect::new(r.x, r.y + 14.0 * d + ic + pas * q as f32, r.w, pas), l, 13.0, col.texte);
                }
                if vue.contains(r.cx(), r.cy()) {
                    self.places.push((m.titre.clone(), r));
                }
            }
            b.y += h;
        }
        choisi
    }
}

/// Les modules par catégorie, dans l'ordre alphabétique ; `AUTRES` en dernier. Une majuscule ou un
/// accent de différence ne fait pas deux catégories.
pub fn classer(modeles: &[Modele]) -> Vec<(String, Vec<&Modele>)> {
    let mut r: Vec<(String, Vec<&Modele>)> = Vec::new();
    for m in modeles {
        let c = if m.categorie.is_empty() { AUTRES } else { m.categorie.as_str() };
        match r.iter_mut().find(|g| plier(&g.0) == plier(c)) {
            Some(g) => g.1.push(m),
            None => r.push((c.to_string(), vec![m])),
        }
    }
    r.sort_by_key(|g| (plier(&g.0) == plier(AUTRES), plier(&g.0)));
    r
}

/// Les modules où se lit `quoi`, déjà plié : ceux dont le titre commence par lui, ceux dont le
/// titre le contient, puis ceux dont le nom, la catégorie ou la description le contiennent.
fn trouver<'a>(modeles: &'a [Modele], quoi: &str) -> Vec<&'a Modele> {
    let rang = |m: &Modele| {
        let titre = plier(&m.titre);
        if titre.starts_with(quoi) {
            Some(0)
        } else if titre.contains(quoi) {
            Some(1)
        } else {
            [&m.nom, &m.categorie, &m.legende].into_iter().any(|t| plier(t).contains(quoi)).then_some(2)
        }
    };
    let mut l: Vec<(i32, &Modele)> = modeles.iter().filter_map(|m| Some((rang(m)?, m))).collect();
    l.sort_by_key(|x| x.0);
    l.into_iter().map(|x| x.1).collect()
}

/// Sans majuscules ni accents, pour chercher, comparer et ranger.
pub fn plier(t: &str) -> String {
    let nu = |c| match c {
        'à' | 'â' | 'ä' => 'a',
        'ç' => 'c',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'î' | 'ï' => 'i',
        'ô' | 'ö' => 'o',
        'ù' | 'û' | 'ü' => 'u',
        '’' => '\'',
        c => c,
    };
    t.to_lowercase().chars().map(nu).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_modules_se_rangent_par_categorie() {
        let m = |nom: &str, categorie: &str| Modele { nom: nom.into(), titre: nom.into(), legende: String::new(), categorie: categorie.into(), ouvert: String::new() };
        let l = [m("a", ""), m("b", "Son"), m("c", "Écriture"), m("d", "son"), m("e", "Zoo")];
        let r: Vec<(String, usize)> = classer(&l).into_iter().map(|(c, l)| (c, l.len())).collect();
        let noms = |quoi| trouver(&l, quoi).into_iter().map(|m| m.nom.as_str()).collect::<Vec<_>>().join("");
        assert_eq!((noms("e"), noms("son"), noms("x")), ("ec".into(), "bd".into(), String::new()));
        assert_eq!(r, [("Écriture".into(), 1), ("Son".into(), 2), ("Zoo".into(), 1), ("Autres".into(), 1)]);
    }
}
