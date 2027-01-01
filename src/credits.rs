//! Les crédits, que le lien en bas du panneau Préférences déplie : la licence de Reflow, les auteurs
//! des icônes et des bibliothèques, et le texte de leurs licences.
//!
//! Tout vient de `CREDITS.md`, `LICENSE.md` et `licences/`, mis dans l'APK : un seul texte à tenir à
//! jour, pour le dépôt et pour la tablette.

use crate::ui::{id, sub_id, Id};
use crate::widgets::{Body, Cx};

pub const CREDITS: Id = id("credits");

const TEXTES: [(&str, &str); 9] = [
    ("Reflow : PolyForm Noncommercial", include_str!("../LICENSE.md")),
    ("Iconoir : MIT", include_str!("../licences/iconoir.txt")),
    ("Tabler Icons : MIT", include_str!("../licences/tabler.txt")),
    ("TDesign Icons : MIT", include_str!("../licences/tdesign.txt")),
    ("Open Iconic : MIT", include_str!("../licences/open-iconic.txt")),
    ("Lucide : ISC", include_str!("../licences/lucide.txt")),
    ("Font Awesome Free", include_str!("../licences/font-awesome.txt")),
    ("Bibliothèques : MIT et Zlib", include_str!("../licences/bibliotheques.txt")),
    ("Apache 2.0", include_str!("../licences/apache-2.0.txt")),
];

/// Un alinéa ; pâle et plus petit pour ce qui précise le précédent.
#[derive(Clone, PartialEq, Debug)]
pub struct Alinea {
    texte: String,
    pale: bool,
}

struct Rubrique {
    titre: String,
    alineas: Vec<Alinea>,
}

#[derive(Default)]
pub struct Credits {
    pub ouvert: bool,
    /// La rubrique dépliée ; une seule à la fois.
    depliee: Option<usize>,
    /// Ce qui précède les rubriques, puis celles-ci : lus à la première ouverture.
    tete: Vec<Alinea>,
    rubriques: Vec<Rubrique>,
    /// Combien viennent de `CREDITS.md` ; les autres sont des textes de licences.
    propres: usize,
    /// Les lignes de la rubrique dépliée, coupées pour cette taille et cette largeur.
    lignes: Option<(usize, [u32; 2], Vec<(String, bool, bool)>)>,
    /// La hauteur de ce que montre la rubrique dépliée.
    hauteur: f32,
}

impl Credits {
    pub fn ouvrir(&mut self) {
        if self.rubriques.is_empty() {
            (self.tete, self.rubriques) = lire_credits(include_str!("../CREDITS.md"));
            self.propres = self.rubriques.len();
            self.rubriques.extend(TEXTES.iter().map(|(t, s)| Rubrique { titre: t.to_string(), alineas: lire_licence(s) }));
        }
        // D'abord les auteurs des icônes
        (self.ouvert, self.depliee) = (true, Some(0));
    }

    /// Rend de combien remonter : déplier une rubrique replie celle d'au-dessus, et son titre doit
    /// rester sous le doigt.
    pub fn montrer(&mut self, cx: &mut Cx, b: &mut Body) -> f32 {
        let mut remonter = 0.0;
        if cx.liens(b, sub_id(CREDITS, 0), &["Fermer les crédits"]).is_some() {
            self.ouvert = false;
            crate::android::reveiller();
        }
        cx.section(b, &format!("REFLOW {}", env!("CARGO_PKG_VERSION").trim_end_matches(".0")));
        for a in &self.tete {
            cx.paragraph(b, &a.texte);
        }
        for i in 0..self.rubriques.len() {
            if i == self.propres {
                cx.section(b, "TEXTES DES LICENCES");
            }
            let ouverte = self.depliee == Some(i);
            if cx.rubrique(b, sub_id(CREDITS, 1 + i), &self.rubriques[i].titre, ouverte) {
                if self.depliee.is_some_and(|j| j < i) {
                    remonter = self.hauteur;
                }
                self.depliee = if ouverte { None } else { Some(i) };
                crate::android::reveiller();
            }
            if ouverte {
                let y = b.y;
                self.deplier(cx, b, i);
                // Avec l'écart qui suit un titre déplié (`Cx::entete`)
                self.hauteur = b.y - y + 6.0 * cx.dp;
            }
        }
        remonter
    }

    fn deplier(&mut self, cx: &mut Cx, b: &mut Body, i: usize) {
        let mesure = [cx.px(15.0).to_bits(), b.w.to_bits()];
        if self.lignes.as_ref().is_none_or(|l| (l.0, l.1) != (i, mesure)) {
            let mut lignes = Vec::new();
            for a in &self.rubriques[i].alineas {
                lignes.extend(cx.couper(&a.texte, if a.pale { 13.0 } else { 15.0 }, b.w).into_iter().map(|l| (l, a.pale, false)));
                if let Some(l) = lignes.last_mut() {
                    l.2 = true;
                }
            }
            self.lignes = Some((i, mesure, lignes));
        }
        for (l, pale, derniere) in self.lignes.iter().flat_map(|l| &l.2) {
            cx.ligne_lue(b, l, *pale);
            if *derniere {
                b.y += 6.0 * cx.dp;
            }
        }
        b.y += 6.0 * cx.dp;
    }
}

/// Un morceau de Markdown sans ses marques, et les adresses de ses liens vers Internet.
fn sans_marques(s: &str) -> (String, Vec<String>) {
    let (mut r, mut adresses, mut reste) = (String::new(), Vec::new(), s);
    while let Some((avant, nom, adresse, suite)) = lien(reste) {
        r += avant;
        r += nom;
        if adresse.starts_with("http") {
            adresses.push(adresse.to_string());
        }
        reste = suite;
    }
    (r + reste, adresses)
}

/// Le premier lien `[nom](adresse)` : ce qui le précède, lui, et la suite.
fn lien(s: &str) -> Option<(&str, &str, &str, &str)> {
    let m = s.find("](")?;
    let d = s[..m].rfind('[')?;
    let f = m + 2 + s[m + 2..].find(')')?;
    Some((&s[..d], &s[d + 1..m], &s[m + 2..f], &s[f + 1..]))
}

/// `CREDITS.md` : ce qui précède le premier `##`, puis une rubrique pour chacun. Une ligne de
/// tableau devient un alinéa, suivi de ses précisions et de ses adresses.
fn lire_credits(s: &str) -> (Vec<Alinea>, Vec<Rubrique>) {
    let (mut tete, mut rubriques): (Vec<Alinea>, Vec<Rubrique>) = Default::default();
    for bloc in s.split("\n\n").map(str::trim).filter(|b| !b.is_empty() && !b.starts_with("# ")) {
        if let Some(t) = bloc.strip_prefix("## ") {
            rubriques.push(Rubrique { titre: t.trim().into(), alineas: Vec::new() });
            continue;
        }
        let ou = rubriques.last_mut().map_or(&mut tete, |r| &mut r.alineas);
        if !bloc.starts_with('|') {
            let (texte, adresses) = sans_marques(&bloc.replace('`', ""));
            ou.push(Alinea { texte, pale: false });
            ou.extend(adresses.into_iter().map(|texte| Alinea { texte, pale: true }));
            continue;
        }
        // Après les titres des colonnes et leur trait
        for l in bloc.lines().skip(2) {
            let mut cases = l.trim().trim_matches('|').split('|').map(|c| sans_marques(&c.trim().replace('`', "")));
            let Some((texte, mut adresses)) = cases.next() else { continue };
            let mut suite = Vec::new();
            for (t, a) in cases {
                suite.push(match t.parse::<u32>() {
                    Ok(1) => "1 icône".into(),
                    Ok(n) => format!("{n} icônes"),
                    Err(_) => t,
                });
                adresses.extend(a);
            }
            ou.push(Alinea { texte, pale: false });
            ou.push(Alinea { texte: suite.join(" · "), pale: true });
            ou.extend(adresses.into_iter().map(|texte| Alinea { texte, pale: true }));
        }
    }
    (tete, rubriques)
}

/// Le texte d'une licence : ses lignes, déjà coupées pour un écran large, se rejoignent.
fn lire_licence(s: &str) -> Vec<Alinea> {
    let trait_ = |l: &str| !l.is_empty() && l.chars().all(|c| "-=".contains(c));
    let mut r = Vec::new();
    let mut alinea = Vec::new();
    for l in s.lines().map(str::trim).chain([""]) {
        if !l.is_empty() && !trait_(l) {
            alinea.push(l);
        } else if !alinea.is_empty() {
            let texte = alinea.join(" ");
            r.push(Alinea { texte: sans_marques(texte.trim_start_matches('#').trim_start()).0, pale: false });
            alinea.clear();
        }
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_fichier_du_depot_se_lit() {
        let (tete, r) = lire_credits(include_str!("../CREDITS.md"));
        assert!(tete[0].texte.starts_with("Reflow est sous licence PolyForm Noncommercial 1.0.0."));
        assert!(r[0].titre.contains("icônes") && r.iter().all(|r| !r.alineas.is_empty()));
        assert!(r[0].alineas.iter().any(|a| a.texte == "https://creativecommons.org/licenses/by/4.0/"));
        assert!(r.iter().flat_map(|r| &r.alineas).all(|a| !a.texte.contains("](") && !a.texte.contains('`')));
        // Chaque texte de licence du dépôt est dans l'application
        let textes = std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/licences")).unwrap().count();
        assert_eq!(textes + 1, TEXTES.len());
    }

    #[test]
    fn une_licence_rejoint_ses_lignes() {
        let t = |s: &str| lire_licence(s).into_iter().map(|a| a.texte).collect::<Vec<_>>();
        assert_eq!(t("# Titre\n\nun\n  deux\n-----\ntrois [ici](#la)\n"), ["Titre", "un deux", "trois ici"]);
    }
}
