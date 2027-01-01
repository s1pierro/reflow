//! Quel module ouvre quel fichier (docs/contrat.md, point 10). Chaque module dit dans sa table les
//! types qu'il sait ouvrir ; le noyau tient ici la liste de ceux qui sont chargés, où l'on
//! cherche depuis n'importe quel fil.

use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::sync::RwLock;

/// Un module chargé qui ouvre des fichiers. `types` : `png jpg`, ou `*` pour tous.
#[derive(Clone, Debug, PartialEq)]
pub struct Ouvreur {
    pub nom: String,
    pub titre: String,
    pub types: String,
}

static OUVREURS: RwLock<Vec<Ouvreur>> = RwLock::new(Vec::new());

/// Remplace la liste.
pub fn publier(l: Vec<Ouvreur>) {
    *OUVREURS.write().unwrap_or_else(|p| p.into_inner()) = l;
}

/// Ceux qui ouvrent ce fichier : d'abord ceux qui nomment son type, puis ceux qui ouvrent tout.
pub fn pour(chemin: &str) -> Vec<Ouvreur> {
    ranger(&OUVREURS.read().unwrap_or_else(|p| p.into_inner()), chemin)
}

fn ranger(tous: &[Ouvreur], chemin: &str) -> Vec<Ouvreur> {
    let mut l: Vec<(u8, &Ouvreur)> = tous.iter().filter_map(|o| Some((rang(&o.types, chemin)?, o))).collect();
    l.sort_by_key(|(r, o)| (*r, crate::demarrer::plier(&o.titre)));
    l.into_iter().map(|(_, o)| o.clone()).collect()
}

/// 0 si `types` nomme celui de ce fichier, 1 s'il les accepte tous ; rien sinon.
fn rang(types: &str, chemin: &str) -> Option<u8> {
    let types = || types.split([' ', ',']).filter(|t| !t.is_empty());
    let sien = Path::new(chemin).extension().map(|e| e.to_string_lossy().to_lowercase());
    if sien.is_some_and(|s| types().any(|t| t.to_lowercase() == s)) {
        return Some(0);
    }
    types().any(|t| t == "*").then_some(1)
}

/// Le même fichier, peut-être sous deux noms : le stockage d'Android ne distingue pas les
/// majuscules.
pub fn meme(a: &str, b: &str) -> bool {
    let lieu = |p: &str| std::fs::metadata(p).ok().map(|m| (m.dev(), m.ino()));
    !a.is_empty() && (a == b || lieu(a).is_some_and(|l| lieu(b) == Some(l)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn celui_qui_nomme_le_type_passe_avant_celui_qui_ouvre_tout() {
        let o = |nom: &str, types: &str| Ouvreur { nom: nom.into(), titre: nom.into(), types: types.into() };
        let tous = [o("editeur", "*"), o("images", "png, JPG"), o("radio", "")];
        let noms = |c: &str| ranger(&tous, c).into_iter().map(|o| o.nom).collect::<Vec<_>>();
        assert_eq!(noms("/a/photo.jpg"), ["images", "editeur"]);
        assert_eq!(noms("/a/notes.txt"), ["editeur"]);
        assert_eq!(noms("/a/LISEZMOI"), ["editeur"]);
    }
}
