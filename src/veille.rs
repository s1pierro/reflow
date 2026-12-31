//! Continuer quand Reflow n'est plus à l'écran : tant qu'un module a un travail en cours
//! (`arriere_plan`), une notification d'Android le dit, et Android ne l'endort pas.
//!
//! Le rendu dit ici, à chaque réveil, ce qui travaille ; c'est lui qui connaît les modules.
//! `Veille.java` vient le lire chaque seconde : elle n'a donc pas besoin de l'écran de Reflow,
//! qu'Android peut détruire entre-temps.

use std::ffi::c_void;
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// Sans son, sans connexion et sans rien de neuf à dire pendant ce temps, la tablette peut
/// dormir : un minuteur oublié sur « Terminé » ne vide pas la batterie.
const CALME: Duration = Duration::from_secs(600);

struct Dit {
    /// Un titre, puis un texte ; vide sans travail.
    texte: String,
    /// Depuis quand il n'a pas changé.
    depuis: Option<Instant>,
    demandee: bool,
    /// Android n'en a pas voulu : ne pas insister avant le prochain travail.
    refusee: bool,
}

static DIT: Mutex<Dit> = Mutex::new(Dit { texte: String::new(), depuis: None, demandee: false, refusee: false });

fn dit() -> MutexGuard<'static, Dit> {
    DIT.lock().unwrap_or_else(|p| p.into_inner())
}

/// Un exemplaire au travail : son module, le mot de son applet, sa ligne d'état.
pub struct Travail {
    pub titre: String,
    pub mot: String,
    pub ligne: String,
}

/// Le titre et le texte de la notification.
fn composer(travaux: &[Travail]) -> String {
    let details = |t: &Travail| match (t.mot.as_str(), t.ligne.as_str()) {
        (m, l) if m == l || l.is_empty() => m.to_string(),
        ("", l) => l.to_string(),
        (m, l) => format!("{m} · {l}"),
    };
    match travaux {
        [] => String::new(),
        [t] => format!("{}\n{}", t.titre, details(t)),
        _ => {
            let lignes: Vec<String> = travaux.iter().map(|t| format!("{} : {}", t.titre, details(t))).collect();
            format!("Reflow\n{}", lignes.join("\n"))
        }
    }
}

/// Ce qui travaille à présent. Demande la notification si elle manque.
pub fn suivre(env: Option<*mut c_void>, travaux: &[Travail]) {
    let texte = composer(travaux);
    let mut d = dit();
    if d.texte != texte {
        (d.texte, d.depuis) = (texte, Some(Instant::now()));
    }
    if d.texte.is_empty() {
        d.refusee = false;
        return;
    }
    if d.demandee || d.refusee {
        return;
    }
    let Some((env, a)) = env.zip(crate::pannes::activite()) else { return };
    d.demandee = true;
    drop(d);
    if !unsafe { crate::acces::appeler(env, a, "fr.s1pierro.reflow.Veille", "commencer", "") } {
        crate::android::log("veille : Android refuse la notification");
        let mut d = dit();
        (d.demandee, d.refusee) = (false, true);
    }
}

fn eveillee(d: &Dit) -> bool {
    d.depuis.is_some_and(|t| t.elapsed() < CALME) || crate::son::actif() || crate::reseau::actif()
}

/// Pour le pilote.
pub fn resume() -> String {
    let d = dit();
    match d.texte.as_str() {
        "" => "aucune".into(),
        t => format!("{}{}, « {} »", if d.demandee { "demandée" } else { "refusée" }, if eveillee(&d) { ", processeur éveillé" } else { "" }, t.replace('\n', " | ")),
    }
}

#[no_mangle]
pub extern "C" fn Java_fr_s1pierro_reflow_Veille_etat(env: *mut c_void, _classe: *mut c_void) -> *mut c_void {
    let mut d = dit();
    if d.texte.is_empty() {
        d.demandee = false;
        return std::ptr::null_mut();
    }
    let t = d.texte.clone();
    drop(d);
    unsafe { crate::acces::jstring(env, &t) }
}

#[no_mangle]
pub extern "C" fn Java_fr_s1pierro_reflow_Veille_besoins(_env: *mut c_void, _classe: *mut c_void) -> i32 {
    eveillee(&dit()) as i32 | (crate::reseau::actif() as i32) << 1
}
