//! Qui demande une nouvelle image : chaque exemplaire a sa propre fonction `reveiller`.
//!
//! Le contrat ne lui donne aucun argument. Il en existe donc plusieurs, une par place, et le noyau
//! en donne une à chaque exemplaire : on sait ainsi quelle fenêtre redessiner, sans que les
//! modules aient rien à changer. Une place compte ses réveils au lieu de lever un drapeau ; deux
//! exemplaires peuvent la partager : ils se redessinent ensemble, et aucun réveil n'est perdu.

use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering::SeqCst};

pub const PLACES: usize = 64;

static COMPTES: [AtomicU32; PLACES] = [const { AtomicU32::new(0) }; PLACES];
static SUIVANTE: AtomicUsize = AtomicUsize::new(0);
/// Toutes les demandes d'image, d'où qu'elles viennent.
static TOTAL: AtomicU32 = AtomicU32::new(0);

extern "C" fn reveiller<const N: usize>() {
    marquer(N);
    crate::android::reveiller();
}

macro_rules! table {
    ($($n:literal)*) => { [$(reveiller::<$n>),*] };
}

#[rustfmt::skip]
static FONCTIONS: [extern "C" fn(); PLACES] = table!(0 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20 21 22 23 24 25 26 27 28 29 30 31 32 33 34 35 36 37 38 39 40 41 42 43 44 45 46 47 48 49 50 51 52 53 54 55 56 57 58 59 60 61 62 63);

/// Une place pour un nouvel exemplaire.
pub fn place() -> usize {
    SUIVANTE.fetch_add(1, SeqCst) % PLACES
}

/// La fonction `reveiller` de cette place.
pub fn fonction(place: usize) -> extern "C" fn() {
    FONCTIONS[place % PLACES]
}

/// Sa fenêtre est à redessiner à la prochaine image.
pub fn marquer(place: usize) {
    COMPTES[place % PLACES].fetch_add(1, SeqCst);
}

pub fn compte(place: usize) -> u32 {
    COMPTES[place % PLACES].load(SeqCst)
}

pub fn noter() {
    TOTAL.fetch_add(1, SeqCst);
}

pub fn total() -> u32 {
    TOTAL.load(SeqCst)
}
