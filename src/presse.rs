//! Le presse-papiers d'Android (`PressePapier.java`). Le dernier texte copié se garde aussi ici :
//! Android refuse un texte trop long, et ne se laisse lire que par l'application qui a le doigt.

use std::sync::Mutex;

const CLASSE: &str = "fr.s1pierro.reflow.PressePapier";

static COPIE: Mutex<Option<String>> = Mutex::new(None);

/// À appeler depuis le fil de rendu, comme `lire`.
pub fn copier(texte: &str) {
    *COPIE.lock().unwrap_or_else(|p| p.into_inner()) = Some(texte.into());
    let fait = android().is_some_and(|(env, a)| unsafe { crate::acces::appeler(env, a, CLASSE, "copier", texte) });
    if !fait {
        crate::android::log("presse-papiers : Android a refusé la copie, elle reste dans Reflow");
    }
}

/// Le texte à coller ; rien si le presse-papiers est vide ou ne contient pas de texte.
pub fn lire() -> Option<String> {
    let lu = android().and_then(|(env, a)| unsafe { crate::acces::demander_octets(env, a, CLASSE, "lire") });
    let t = match lu {
        Some(o) => String::from_utf8_lossy(&o).into_owned(),
        None => COPIE.lock().unwrap_or_else(|p| p.into_inner()).clone()?,
    };
    // Un module en C s'arrêterait à un caractère nul
    Some(t.replace('\0', "")).filter(|t| !t.is_empty())
}

type Objet = *mut std::ffi::c_void;

fn android() -> Option<(Objet, Objet)> {
    unsafe { crate::acces::attacher(crate::pannes::vm()) }.zip(crate::pannes::activite())
}
