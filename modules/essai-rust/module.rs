//! Module d'essai en Rust : changez la phrase, puis « Compiler et charger ».

/// Le contrat d'essai (voir `contrat.h`, à côté des modules).
#[repr(C)]
pub struct Module {
    contrat: u32,
    repondre: extern "C" fn(i32, *mut u8, usize) -> usize,
    arreter: extern "C" fn(),
}

extern "C" fn repondre(tour: i32, tampon: *mut u8, place: usize) -> usize {
    let somme: i32 = (1..=8).map(|n| n * n).sum();
    let phrase = format!("Bonjour de Rust ! Tour {tour}, somme des carrés de 1 à 8 = {somme}");
    let n = phrase.len().min(place);
    unsafe { std::ptr::copy_nonoverlapping(phrase.as_ptr(), tampon, n) };
    n
}

extern "C" fn arreter() {}

static MODULE: Module = Module { contrat: 1, repondre, arreter };

#[no_mangle]
pub extern "C" fn reflow_module() -> *const Module {
    &MODULE
}
