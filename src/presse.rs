//! Le presse-papiers d'Android (`PressePapier.java`). Le dernier texte copié se garde aussi ici :
//! Android refuse un texte trop long, et ne se laisse lire que par l'application qui a le doigt.

use std::sync::Mutex;

const CLASSE: &str = "fr.s1pierro.reflow.PressePapier";

struct Copie {
    texte: String,
    /// Android l'a refusée : ce qu'il montrait alors. Tant qu'il montre la même chose, rien n'a été
    /// copié ailleurs depuis, et c'est cette copie qui vaut.
    refus: Option<Option<String>>,
}

static COPIE: Mutex<Option<Copie>> = Mutex::new(None);

/// À appeler depuis le fil de rendu, comme `lire`.
pub fn copier(texte: &str) {
    let fait = android().is_some_and(|(env, a)| unsafe { crate::acces::appeler(env, a, CLASSE, "copier", texte) });
    if !fait {
        crate::android::log("presse-papiers : Android a refusé la copie, elle reste dans Reflow");
    }
    let refus = if fait { None } else { Some(montre()) };
    *COPIE.lock().unwrap_or_else(|p| p.into_inner()) = Some(Copie { texte: texte.into(), refus });
}

/// Le texte à coller ; rien si le presse-papiers est vide ou ne contient pas de texte.
pub fn lire() -> Option<String> {
    let lu = montre();
    let t = match (&*COPIE.lock().unwrap_or_else(|p| p.into_inner()), lu) {
        (Some(c), lu) if c.refus.as_ref() == Some(&lu) => c.texte.clone(),
        (_, Some(t)) => t,
        (Some(c), None) => c.texte.clone(),
        (None, None) => return None,
    };
    // Un module en C s'arrêterait à un caractère nul
    Some(t.replace('\0', "")).filter(|t| !t.is_empty())
}

/// Ce que montre Android.
fn montre() -> Option<String> {
    let (env, a) = android()?;
    let o = unsafe { crate::acces::demander_octets(env, a, CLASSE, "lire") }?;
    Some(String::from_utf8_lossy(&o).into_owned())
}

type Objet = *mut std::ffi::c_void;

fn android() -> Option<(Objet, Objet)> {
    unsafe { crate::acces::attacher(crate::pannes::vm()) }.zip(crate::pannes::activite())
}

#[cfg(test)]
mod tests {
    #[test]
    fn une_copie_refusee_se_colle_quand_meme() {
        // Hors d'Android, toute copie est refusée
        super::copier("un texte");
        assert_eq!(super::lire().as_deref(), Some("un texte"));
    }
}
