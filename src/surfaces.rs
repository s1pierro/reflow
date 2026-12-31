//! La pièce du système `reflow.surfaces` : le découpage d'une fenêtre (docs/contrat.md,
//! point 2).
//!
//! Un module le décrit par un texte, le même dans tous les langages :
//!
//! ```text
//! colonnes(monde graphique 3, lignes(vie interface 1 fixe, reglages interface 2) 1)
//! ```
//!
//! `colonnes` et `lignes` s'emboîtent ; chaque élément a une part (1 si elle manque), ou une
//! taille en `dp`, et peut être `fixe`. Les surfaces se touchent sans jamais se recouvrir.

use crate::draw::Rect;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Nature {
    Interface,
    Graphique,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Taille {
    /// Comparée à celles des voisines.
    Part(f32),
    Dp(f32),
}

#[derive(Clone, PartialEq, Debug)]
pub enum Contenu {
    Surface { nom: String, nature: Nature },
    Groupe { colonnes: bool, noeuds: Vec<Noeud> },
}

#[derive(Clone, PartialEq, Debug)]
pub struct Noeud {
    pub contenu: Contenu,
    pub taille: Taille,
    /// La limite avec une voisine ne se déplace pas du doigt.
    pub fixe: bool,
}

/// Une surface à sa place.
#[derive(Clone, PartialEq, Debug)]
pub struct Placee {
    pub nom: String,
    pub nature: Nature,
    pub rect: Rect,
}

/// Au-delà, l'arbre est refusé : une fenêtre n'a pas la place d'en montrer autant.
const PROFONDEUR: usize = 16;
const SURFACES: usize = 64;

/// Les mots et les signes d'un arbre.
struct Lecture<'a> {
    mots: std::iter::Peekable<std::vec::IntoIter<&'a str>>,
    noms: Vec<String>,
}

fn decouper(t: &str) -> Vec<&str> {
    let mut r = Vec::new();
    let mut debut = None;
    for (i, c) in t.char_indices() {
        let signe = matches!(c, '(' | ')' | ',');
        if signe || c.is_whitespace() {
            r.extend(debut.take().map(|d| &t[d..i]));
        } else if debut.is_none() {
            debut = Some(i);
        }
        if signe {
            r.push(&t[i..i + 1]);
        }
    }
    r.extend(debut.map(|d| &t[d..]));
    r
}

impl<'a> Lecture<'a> {
    fn mot(&mut self) -> Result<&'a str, String> {
        self.mots.next().ok_or_else(|| "l'arbre s'arrête trop tôt".to_string())
    }

    fn noeud(&mut self, profondeur: usize) -> Result<Noeud, String> {
        if profondeur > PROFONDEUR {
            return Err(format!("plus de {PROFONDEUR} groupes emboîtés"));
        }
        let nom = self.mot()?;
        if matches!(nom, "(" | ")" | ",") {
            return Err(format!("« {nom} » au lieu d'une surface"));
        }
        let contenu = if self.mots.peek() == Some(&"(") {
            let colonnes = match nom {
                "colonnes" => true,
                "lignes" => false,
                _ => return Err(format!("« {nom}( » : un groupe est colonnes(…) ou lignes(…)")),
            };
            self.mot()?;
            let mut noeuds = vec![self.noeud(profondeur + 1)?];
            loop {
                match self.mot()? {
                    "," => noeuds.push(self.noeud(profondeur + 1)?),
                    ")" => break,
                    m => return Err(format!("« {m} » au lieu de « , » ou « ) »")),
                }
            }
            Contenu::Groupe { colonnes, noeuds }
        } else {
            let nature = match self.mot().map_err(|_| format!("surface {nom} : il manque sa nature, interface ou graphique"))? {
                "interface" => Nature::Interface,
                "graphique" => Nature::Graphique,
                m => return Err(format!("surface {nom} : « {m} » au lieu de sa nature, interface ou graphique")),
            };
            if self.noms.iter().any(|n| n == nom) {
                return Err(format!("deux surfaces se nomment {nom}"));
            }
            if self.noms.len() == SURFACES {
                return Err(format!("plus de {SURFACES} surfaces"));
            }
            self.noms.push(nom.to_string());
            Contenu::Surface { nom: nom.to_string(), nature }
        };
        let mut n = Noeud { contenu, taille: Taille::Part(1.0), fixe: false };
        if let Some(m) = self.mots.next_if(|m| m.starts_with(|c: char| c.is_ascii_digit() || c == '.' || c == '-')) {
            let (nombre, dp) = m.strip_suffix("dp").map_or((m, false), |n| (n, true));
            let v = nombre.parse::<f32>().ok().filter(|v| v.is_finite() && *v > 0.0).ok_or(format!("{nom} : « {m} » n'est pas une taille"))?;
            n.taille = if dp { Taille::Dp(v) } else { Taille::Part(v) };
            // Une taille en dp ne se change pas du doigt
            n.fixe = dp;
        }
        n.fixe |= self.mots.next_if_eq(&"fixe").is_some();
        Ok(n)
    }
}

impl Noeud {
    /// Relit un arbre ; en cas d'erreur, dit laquelle.
    pub fn lire(t: &str) -> Result<Noeud, String> {
        let mut l = Lecture { mots: decouper(t).into_iter().peekable(), noms: Vec::new() };
        if l.mots.peek().is_none() {
            return Err("l'arbre est vide".into());
        }
        let n = l.noeud(0)?;
        match l.mots.next() {
            None => Ok(n),
            Some(m) => Err(format!("« {m} » en trop")),
        }
    }

    /// Les surfaces dans le rectangle `r`, en pixels entiers.
    pub fn placer(&self, r: Rect, dp: f32) -> Vec<Placee> {
        let mut v = Vec::new();
        self.placer_dans(r, dp, &mut v);
        v
    }

    fn placer_dans(&self, r: Rect, dp: f32, sortie: &mut Vec<Placee>) {
        let (colonnes, noeuds) = match &self.contenu {
            Contenu::Surface { nom, nature } => return sortie.push(Placee { nom: nom.clone(), nature: *nature, rect: r }),
            Contenu::Groupe { colonnes, noeuds } => (*colonnes, noeuds),
        };
        let total = if colonnes { r.w } else { r.h };
        let somme = |f: fn(Taille) -> f32| noeuds.iter().map(|n| f(n.taille)).sum::<f32>();
        let fixes = somme(|t| if let Taille::Dp(v) = t { v } else { 0.0 }) * dp;
        let parts = somme(|t| if let Taille::Part(v) = t { v } else { 0.0 });
        // Trop serrées, les tailles en dp se réduisent ensemble ; sans part, elles remplissent
        let k = if fixes > 0.0 && (fixes > total || parts == 0.0) { total / fixes } else { 1.0 };
        let reste = (total - fixes * k).max(0.0);
        let mut fin = 0.0;
        for n in noeuds {
            let debut: f32 = fin;
            fin += match n.taille {
                Taille::Dp(v) => v * dp * k,
                Taille::Part(v) => reste * v / parts,
            };
            // Arrondir les bords, pas les tailles : ni trou ni recouvrement
            let (a, b) = (debut.round(), fin.round().min(total));
            let q = if colonnes { Rect::new(r.x + a, r.y, b - a, r.h) } else { Rect::new(r.x, r.y + a, r.w, b - a) };
            n.placer_dans(q, dp, sortie);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const R: Rect = Rect::new(10., 20., 800., 600.);

    fn places(t: &str) -> Vec<(String, Rect)> {
        Noeud::lire(t).unwrap().placer(R, 2.0).into_iter().map(|p| (p.nom, p.rect)).collect()
    }

    #[test]
    fn l_arbre_du_contrat() {
        let t = "colonnes(\n  monde graphique 3,\n  lignes(\n    vie interface 1 fixe,\n    reglages interface 2\n  ) 1\n)";
        let p = places(t);
        assert_eq!(p[0], ("monde".into(), Rect::new(10., 20., 600., 600.)));
        assert_eq!(p[1], ("vie".into(), Rect::new(610., 20., 200., 200.)));
        assert_eq!(p[2], ("reglages".into(), Rect::new(610., 220., 200., 400.)));
        let Contenu::Groupe { noeuds, .. } = Noeud::lire(t).unwrap().contenu else { panic!() };
        let Contenu::Groupe { noeuds, .. } = &noeuds[1].contenu else { panic!() };
        assert!(noeuds[0].fixe && !noeuds[1].fixe);
    }

    #[test]
    fn une_taille_en_dp_reste() {
        let p = places("lignes(barre interface 56dp, page interface)");
        assert_eq!((p[0].1.h, p[1].1.h), (112., 488.));
        // Plus de dp que de place : tout tient encore
        let p = places("lignes(a interface 200dp, b interface 400dp, c interface)");
        assert_eq!((p[0].1.h, p[1].1.h, p[2].1.h), (200., 400., 0.));
        assert_eq!(places("seule interface")[0].1, R);
    }

    #[test]
    fn les_surfaces_se_touchent_sans_se_recouvrir() {
        let p = Noeud::lire("colonnes(a interface, b interface, c interface)").unwrap().placer(Rect::new(0., 0., 1000., 10.), 1.0);
        assert_eq!(p[0].rect.right(), p[1].rect.x);
        assert_eq!(p[1].rect.right(), p[2].rect.x);
        assert_eq!(p[2].rect.right(), 1000.);
    }

    #[test]
    fn un_arbre_illisible_dit_pourquoi() {
        for (t, quoi) in [
            ("", "vide"),
            ("a", "il manque sa nature"),
            ("a bouton", "« bouton » au lieu de sa nature"),
            ("rangee(a interface)", "colonnes(…) ou lignes(…)"),
            ("colonnes(a interface", "trop tôt"),
            ("colonnes(a interface b interface)", "« b » au lieu"),
            ("colonnes(a interface,)", "« ) » au lieu d'une surface"),
            ("colonnes(a interface, a interface)", "deux surfaces se nomment a"),
            ("a interface 0", "n'est pas une taille"),
            ("a interface -3dp", "n'est pas une taille"),
            ("a interface 1 fixe 2", "« 2 » en trop"),
        ] {
            let e = Noeud::lire(t).unwrap_err();
            assert!(e.contains(quoi), "{t} : {e}");
        }
        assert!(Noeud::lire(&"lignes(".repeat(100_000)).unwrap_err().contains("emboîtés"));
    }
}
