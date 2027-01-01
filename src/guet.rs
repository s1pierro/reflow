//! Un fil regarde le dossier de Reflow tant qu'il est à l'écran, même si rien n'y bouge : une icône
//! ou un descriptif changé depuis une autre application se voit sans qu'on touche à rien.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::Duration;

/// Entre deux regards.
const REGARD: Duration = Duration::from_secs(3);

static DOSSIER: Mutex<Option<PathBuf>> = Mutex::new(None);
static TIENT: AtomicBool = AtomicBool::new(false);

/// À chaque image : lance le fil s'il ne tourne pas. Il s'arrête de lui-même quand Reflow n'est
/// plus à l'écran, et la première image au retour le relance.
pub fn tenir(partage: &Path) {
    let mut d = DOSSIER.lock().unwrap_or_else(|p| p.into_inner());
    if d.as_deref() != Some(partage) {
        *d = Some(partage.to_path_buf());
    }
    if !TIENT.swap(true, Relaxed) && std::thread::Builder::new().name("guet".into()).spawn(guetter).is_err() {
        TIENT.store(false, Relaxed);
    }
}

fn guetter() {
    loop {
        std::thread::sleep(REGARD);
        let d = DOSSIER.lock().unwrap_or_else(|p| p.into_inner()).clone();
        let Some(d) = d.filter(|_| crate::android::a_l_ecran()) else { break };
        let icones = crate::icones::regarder(&d);
        if crate::descriptif::parcourir(&d.join("modules")) || icones {
            crate::android::reveiller();
        }
    }
    TIENT.store(false, Relaxed);
}
