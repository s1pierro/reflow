//! Ce que coûte une image, et la part de chaque fenêtre.
//!
//! Le temps est vu du processeur. « Dessin » est du calcul : l'interface et les modules. « Envoi »
//! va jusqu'à la remise à OpenGL, et comprend ses attentes : quand les images s'enchaînent, OpenGL
//! peut y retenir l'appel. Ce n'est donc pas une mesure du travail du processeur graphique. Un relevé
//! couvre au moins une seconde ; au repos, il dure jusqu'à l'image qui le clôt.

use std::fmt::Write;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

static ACTIVE: AtomicBool = AtomicBool::new(false);
static TOUT: AtomicBool = AtomicBool::new(false);

#[derive(Default)]
struct Part {
    nom: String,
    rappels: u32,
    reprises: u32,
    temps: Duration,
}

#[derive(Default)]
struct Releve {
    duree: Duration,
    images: u32,
    dessin: Duration,
    envoi: Duration,
    parts: Vec<Part>,
}

#[derive(Default)]
struct Mesure {
    debut: Option<Instant>,
    cours: Releve,
    dernier: Option<Releve>,
}

static MESURE: Mutex<Option<Mesure>> = Mutex::new(None);

fn verrou() -> MutexGuard<'static, Option<Mesure>> {
    MESURE.lock().unwrap_or_else(|p| p.into_inner())
}

pub fn active() -> bool {
    ACTIVE.load(Relaxed)
}

/// Commence ou arrête de mesurer ; chaque début oublie les relevés d'avant.
pub fn activer(oui: bool) {
    *verrou() = oui.then(Mesure::default);
    ACTIVE.store(oui, Relaxed);
}

/// Redessiner toutes les fenêtres à chaque image, comme avant la 1.2 : pour comparer.
pub fn tout() -> bool {
    TOUT.load(Relaxed)
}

pub fn tout_redessiner(oui: bool) {
    TOUT.store(oui, Relaxed);
    if active() {
        activer(true);
    }
}

/// Une fenêtre à cette image. `rappelee` : elle s'est redessinée ; sinon, son dernier dessin a été
/// reposé.
pub fn fenetre(nom: &str, temps: Duration, rappelee: bool) {
    let mut m = verrou();
    let Some(m) = m.as_mut() else { return };
    let parts = &mut m.cours.parts;
    let i = parts.iter().position(|p| p.nom == nom).unwrap_or_else(|| {
        parts.push(Part { nom: nom.into(), ..Part::default() });
        parts.len() - 1
    });
    parts[i].temps += temps;
    *(if rappelee { &mut parts[i].rappels } else { &mut parts[i].reprises }) += 1;
}

/// La fin d'une image commencée à `debut`.
pub fn image(debut: Instant, dessin: Duration, envoi: Duration) {
    let mut m = verrou();
    let Some(m) = m.as_mut() else { return };
    let depuis = *m.debut.get_or_insert(debut);
    m.cours.images += 1;
    m.cours.dessin += dessin;
    m.cours.envoi += envoi;
    if depuis.elapsed() >= Duration::from_secs(1) {
        m.cours.duree = depuis.elapsed();
        m.dernier = Some(std::mem::take(&mut m.cours));
        m.debut = None;
    }
}

/// Le dernier relevé fini, une ligne pour l'image et une par fenêtre.
pub fn texte() -> String {
    let m = verrou();
    let Some(m) = m.as_ref() else { return "Rien n'est mesuré.".into() };
    let Some(r) = &m.dernier else { return "Premier relevé en cours…".into() };
    let ms = |d: Duration| format!("{:.2}", d.as_secs_f64() * 1000.0 / r.images.max(1) as f64).replace('.', ",");
    let mut t = format!("En {} s : {} image{}, {} ms chacune (dessin {}, envoi {}).", format!("{:.1}", r.duree.as_secs_f64()).replace('.', ","), r.images, if r.images > 1 { "s" } else { "" }, ms(r.dessin + r.envoi), ms(r.dessin), ms(r.envoi));
    for p in &r.parts {
        let _ = write!(t, "\n{} : {} ms par image, redessinée {} fois, reposée {} fois.", p.nom, ms(p.temps), p.rappels, p.reprises);
    }
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_releve_couvre_une_seconde() {
        activer(true);
        assert_eq!(texte(), "Premier relevé en cours…");
        let debut = Instant::now() - Duration::from_secs(2);
        fenetre("jeu 1", Duration::from_millis(3), true);
        fenetre("carnet 1", Duration::ZERO, false);
        image(debut, Duration::from_millis(4), Duration::from_millis(1));
        let t = texte();
        assert!(t.starts_with("En 2,0 s : 1 image, 5,00 ms chacune (dessin 4,00, envoi 1,00)."), "{t}");
        assert!(t.contains("jeu 1 : 3,00 ms par image, redessinée 1 fois") && t.contains("carnet 1 : 0,00 ms par image, redessinée 0 fois, reposée 1 fois"), "{t}");
        activer(false);
    }
}
