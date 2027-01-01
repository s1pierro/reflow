//! zlib, telle qu'Android la prête à toutes les applications (`libz.so`) : gonfler et dégonfler
//! ce que contiennent les `.gz` et les `.zip`. Chargée à l'exécution, comme OpenGL : la liaison
//! ordinaire prendrait le nom de celle de Termux, qui n'existe pas ailleurs.

use std::ffi::{c_char, c_int, c_void, CStr};
use std::io::{self, ErrorKind, Read};
use std::sync::OnceLock;

/// `z_stream` de zlib.h, en 64 bits.
#[repr(C)]
struct Flux {
    entree: *const u8,
    entree_reste: u32,
    entree_total: u64,
    sortie: *mut u8,
    sortie_reste: u32,
    sortie_total: u64,
    message: *const c_char,
    etat: *mut c_void,
    reserver: *const c_void,
    rendre: *const c_void,
    opaque: *mut c_void,
    genre: c_int,
    somme: u64,
    reserve: u64,
}

const TAILLE: c_int = std::mem::size_of::<Flux>() as c_int;
/// zlib n'en regarde que le premier chiffre.
const VERSION: &CStr = c"1";
const BON: c_int = 0;
const FIN: c_int = 1;
/// Rien à faire de plus pour l'instant : ce n'est pas une erreur.
const ATTEND: c_int = -5;
const TAMPON: usize = 1 << 18;

type Simple = unsafe extern "C" fn(*mut Flux) -> c_int;
type Avancer = unsafe extern "C" fn(*mut Flux, c_int) -> c_int;

struct Fonctions {
    inflate_init: unsafe extern "C" fn(*mut Flux, c_int, *const c_char, c_int) -> c_int,
    inflate: Avancer,
    inflate_reset: Simple,
    inflate_end: Simple,
    deflate_init: unsafe extern "C" fn(*mut Flux, c_int, c_int, c_int, c_int, c_int, *const c_char, c_int) -> c_int,
    deflate: Avancer,
    deflate_reset: Simple,
    deflate_end: Simple,
    crc32: unsafe extern "C" fn(u64, *const u8, u32) -> u64,
}

extern "C" {
    fn dlopen(nom: *const c_char, drapeaux: c_int) -> *mut c_void;
    fn dlsym(h: *mut c_void, nom: *const c_char) -> *mut c_void;
}

unsafe fn charger() -> Option<Fonctions> {
    const RTLD_NOW: c_int = 2;
    let h = dlopen(c"libz.so".as_ptr(), RTLD_NOW);
    if h.is_null() {
        return None;
    }
    let f = |n: &CStr| Some(dlsym(h, n.as_ptr())).filter(|p| !p.is_null());
    Some(Fonctions {
        inflate_init: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut Flux, c_int, *const c_char, c_int) -> c_int>(f(c"inflateInit2_")?),
        inflate: std::mem::transmute::<*mut c_void, Avancer>(f(c"inflate")?),
        inflate_reset: std::mem::transmute::<*mut c_void, Simple>(f(c"inflateReset")?),
        inflate_end: std::mem::transmute::<*mut c_void, Simple>(f(c"inflateEnd")?),
        deflate_init: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut Flux, c_int, c_int, c_int, c_int, c_int, *const c_char, c_int) -> c_int>(f(c"deflateInit2_")?),
        deflate: std::mem::transmute::<*mut c_void, Avancer>(f(c"deflate")?),
        deflate_reset: std::mem::transmute::<*mut c_void, Simple>(f(c"deflateReset")?),
        deflate_end: std::mem::transmute::<*mut c_void, Simple>(f(c"deflateEnd")?),
        crc32: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(u64, *const u8, u32) -> u64>(f(c"crc32")?),
    })
}

fn zlib() -> io::Result<&'static Fonctions> {
    static Z: OnceLock<Option<Fonctions>> = OnceLock::new();
    Z.get_or_init(|| unsafe { charger() }).as_ref().ok_or_else(|| io::Error::other("Android ne donne pas sa bibliothèque zlib"))
}

/// zlib garde l'adresse du flux : il reste où il est né.
fn flux() -> Box<Flux> {
    use std::ptr::{null, null_mut};
    Box::new(Flux { entree: null(), entree_reste: 0, entree_total: 0, sortie: null_mut(), sortie_reste: 0, sortie_total: 0, message: null(), etat: null_mut(), reserver: null(), rendre: null(), opaque: null_mut(), genre: 0, somme: 0, reserve: 0 })
}

/// La somme de contrôle des zip, continuée avec ces octets ; 0 pour commencer.
pub fn somme(crc: u32, b: &[u8]) -> io::Result<u32> {
    let z = zlib()?;
    Ok(b.chunks(1 << 30).fold(crc, |c, m| unsafe { (z.crc32)(c as u64, m.as_ptr(), m.len() as u32) } as u32))
}

/// Lit ce que `source` donne compressé.
pub struct Gonfleur<R> {
    source: R,
    z: Box<Flux>,
    tampon: Vec<u8>,
    /// Un `.gz`, qui peut avoir plusieurs morceaux à la suite ; sinon, les données seules d'un zip.
    gzip: bool,
    /// Un morceau vient de finir.
    entre_deux: bool,
    epuisee: bool,
    fini: bool,
}

impl<R: Read> Gonfleur<R> {
    pub fn new(source: R, gzip: bool) -> io::Result<Gonfleur<R>> {
        let mut z = flux();
        // 15 : la fenêtre la plus grande ; 16 de plus : l'en-tête et la somme d'un `.gz` ;
        // négatif : sans en-tête
        let r = unsafe { (zlib()?.inflate_init)(&mut *z, if gzip { 15 + 16 } else { -15 }, VERSION.as_ptr(), TAILLE) };
        if r != BON {
            return Err(io::Error::other("zlib refuse de commencer"));
        }
        Ok(Gonfleur { source, z, tampon: vec![0; TAMPON], gzip, entre_deux: false, epuisee: false, fini: false })
    }
}

impl<R: Read> Read for Gonfleur<R> {
    fn read(&mut self, s: &mut [u8]) -> io::Result<usize> {
        if s.is_empty() || self.fini {
            return Ok(0);
        }
        let f = zlib()?;
        let place = s.len().min(1 << 30) as u32;
        (self.z.sortie, self.z.sortie_reste) = (s.as_mut_ptr(), place);
        loop {
            if self.z.entree_reste == 0 && !self.epuisee {
                let n = self.source.read(&mut self.tampon)?;
                self.epuisee = n == 0;
                (self.z.entree, self.z.entree_reste) = (self.tampon.as_ptr(), n as u32);
            }
            if self.entre_deux {
                // Un autre morceau, ou rien que du remplissage
                if self.z.entree_reste == 0 || unsafe { *self.z.entree } != 0x1f {
                    self.fini = true;
                    return Ok(0);
                }
                unsafe { (f.inflate_reset)(&mut *self.z) };
                self.entre_deux = false;
            }
            let r = unsafe { (f.inflate)(&mut *self.z, 0) };
            let n = (place - self.z.sortie_reste) as usize;
            match r {
                FIN => {
                    (self.entre_deux, self.fini) = (self.gzip, !self.gzip);
                    if n > 0 || self.fini {
                        return Ok(n);
                    }
                }
                BON | ATTEND if n > 0 => return Ok(n),
                // Tout est lu, et la fin n'est pas venue
                BON | ATTEND if self.epuisee => return Err(ErrorKind::UnexpectedEof.into()),
                BON | ATTEND => {}
                _ => return Err(io::Error::other("les données compressées sont abîmées")),
            }
        }
    }
}

impl<R> Drop for Gonfleur<R> {
    fn drop(&mut self) {
        if let Ok(f) = zlib() {
            unsafe { (f.inflate_end)(&mut *self.z) };
        }
    }
}

/// Compresse un fichier après l'autre, sans en-tête, comme le veut un zip.
pub struct Degonfleur {
    z: Box<Flux>,
    tampon: Vec<u8>,
}

impl Degonfleur {
    pub fn new() -> io::Result<Degonfleur> {
        let mut z = flux();
        // Le niveau 6 et la mémoire 8 sont les choix ordinaires de zlib ; 8 : deflate
        let r = unsafe { (zlib()?.deflate_init)(&mut *z, 6, 8, -15, 8, 0, VERSION.as_ptr(), TAILLE) };
        if r != BON {
            return Err(io::Error::other("zlib refuse de commencer"));
        }
        Ok(Degonfleur { z, tampon: vec![0; TAMPON] })
    }

    /// Passe au fichier suivant.
    pub fn recommencer(&mut self) -> io::Result<()> {
        unsafe { (zlib()?.deflate_reset)(&mut *self.z) };
        Ok(())
    }

    /// Compresse `b` et donne à `vers` ce qui est prêt ; `fin` : il n'y a plus rien après.
    pub fn donner(&mut self, b: &[u8], fin: bool, vers: &mut dyn FnMut(&[u8]) -> io::Result<()>) -> io::Result<()> {
        let f = zlib()?;
        (self.z.entree, self.z.entree_reste) = (b.as_ptr(), u32::try_from(b.len()).map_err(io::Error::other)?);
        loop {
            (self.z.sortie, self.z.sortie_reste) = (self.tampon.as_mut_ptr(), self.tampon.len() as u32);
            let r = unsafe { (f.deflate)(&mut *self.z, if fin { 4 } else { 0 }) };
            if !matches!(r, BON | FIN | ATTEND) {
                return Err(io::Error::other("la compression a échoué"));
            }
            let n = self.tampon.len() - self.z.sortie_reste as usize;
            vers(&self.tampon[..n])?;
            // De la place reste dans le tampon : zlib n'a plus rien à donner
            let fait = if fin { r == FIN } else { self.z.sortie_reste > 0 };
            if fait {
                return Ok(());
            }
            if fin && n == 0 {
                return Err(io::Error::other("la compression n'avance plus"));
            }
        }
    }
}

impl Drop for Degonfleur {
    fn drop(&mut self) {
        if let Ok(f) = zlib() {
            unsafe { (f.deflate_end)(&mut *self.z) };
        }
    }
}
