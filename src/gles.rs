//! EGL et OpenGL ES 3 chargés à l'exécution (dlopen).
//!
//! Lier l'APK aux libEGL de Termux serait une erreur : leur nom de chargement
//! (libEGL.so.1, Mesa) n'existe pas sur Android, l'application planterait au démarrage.

#![allow(non_snake_case, clippy::too_many_arguments)]

use std::ffi::{c_char, c_void, CStr, CString};
use std::ptr::null_mut;
use std::sync::OnceLock;

extern "C" {
    fn dlopen(name: *const c_char, flags: i32) -> *mut c_void;
    pub(crate) fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
}
const RTLD_NOW: i32 = 2;

/// Une table de fonctions du système, chargée par leurs noms. Le son s'en sert aussi (`son`).
macro_rules! api {
    ($name:ident { $($f:ident : fn($($a:ty),*) $(-> $r:ty)?;)* }) => {
        pub struct $name { $(pub $f: unsafe extern "C" fn($($a),*) $(-> $r)?,)* }
        impl $name {
            unsafe fn load(h: *mut c_void) -> Result<$name, String> {
                Ok($name { $($f: {
                    let p = dlsym(h, concat!(stringify!($f), "\0").as_ptr() as *const c_char);
                    if p.is_null() { return Err(concat!("symbole absent : ", stringify!($f)).to_string()); }
                    std::mem::transmute::<*mut c_void, unsafe extern "C" fn($($a),*) $(-> $r)?>(p)
                },)* })
            }
        }
    };
}
pub(crate) use api;

type P = *mut c_void;

api!(EglApi {
    eglGetDisplay: fn(P) -> P;
    eglInitialize: fn(P, *mut i32, *mut i32) -> u32;
    eglChooseConfig: fn(P, *const i32, *mut P, i32, *mut i32) -> u32;
    eglCreateContext: fn(P, P, P, *const i32) -> P;
    eglDestroyContext: fn(P, P) -> u32;
    eglCreateWindowSurface: fn(P, P, P, *const i32) -> P;
    eglCreatePbufferSurface: fn(P, P, *const i32) -> P;
    eglDestroySurface: fn(P, P) -> u32;
    eglMakeCurrent: fn(P, P, P, P) -> u32;
    eglSwapBuffers: fn(P, P) -> u32;
    eglQuerySurface: fn(P, P, i32, *mut i32) -> u32;
    eglGetError: fn() -> i32;
    eglGetProcAddress: fn(*const c_char) -> P;
});

api!(GlApi {
    glCreateShader: fn(u32) -> u32;
    glShaderSource: fn(u32, i32, *const *const c_char, *const i32);
    glCompileShader: fn(u32);
    glDeleteShader: fn(u32);
    glDeleteProgram: fn(u32);
    glGetShaderiv: fn(u32, u32, *mut i32);
    glGetShaderInfoLog: fn(u32, i32, *mut i32, *mut c_char);
    glCreateProgram: fn() -> u32;
    glAttachShader: fn(u32, u32);
    glLinkProgram: fn(u32);
    glGetProgramiv: fn(u32, u32, *mut i32);
    glGetProgramInfoLog: fn(u32, i32, *mut i32, *mut c_char);
    glUseProgram: fn(u32);
    glGetUniformLocation: fn(u32, *const c_char) -> i32;
    glUniform1i: fn(i32, i32);
    glUniform1f: fn(i32, f32);
    glUniform2f: fn(i32, f32, f32);
    glUniform3f: fn(i32, f32, f32, f32);
    glUniform4fv: fn(i32, i32, *const f32);
    glUniformMatrix4fv: fn(i32, i32, u8, *const f32);
    glGenVertexArrays: fn(i32, *mut u32);
    glBindVertexArray: fn(u32);
    glDeleteVertexArrays: fn(i32, *const u32);
    glGenBuffers: fn(i32, *mut u32);
    glBindBuffer: fn(u32, u32);
    glDeleteBuffers: fn(i32, *const u32);
    glBufferData: fn(u32, isize, *const c_void, u32);
    glVertexAttribPointer: fn(u32, i32, u32, u8, i32, *const c_void);
    glEnableVertexAttribArray: fn(u32);
    glGenTextures: fn(i32, *mut u32);
    glBindTexture: fn(u32, u32);
    glDeleteTextures: fn(i32, *const u32);
    glGenerateMipmap: fn(u32);
    glGenFramebuffers: fn(i32, *mut u32);
    glBindFramebuffer: fn(u32, u32);
    glFramebufferTexture2D: fn(u32, u32, u32, u32, i32);
    glFramebufferRenderbuffer: fn(u32, u32, u32, u32);
    glCheckFramebufferStatus: fn(u32) -> u32;
    glBlitFramebuffer: fn(i32, i32, i32, i32, i32, i32, i32, i32, u32, u32);
    glInvalidateFramebuffer: fn(u32, i32, *const u32);
    glGenRenderbuffers: fn(i32, *mut u32);
    glBindRenderbuffer: fn(u32, u32);
    glRenderbufferStorageMultisample: fn(u32, i32, u32, i32, i32);
    glDeleteRenderbuffers: fn(i32, *const u32);
    glActiveTexture: fn(u32);
    glTexParameteri: fn(u32, u32, i32);
    glTexImage2D: fn(u32, i32, i32, i32, i32, i32, u32, u32, *const c_void);
    glTexSubImage2D: fn(u32, i32, i32, i32, i32, i32, u32, u32, *const c_void);
    glPixelStorei: fn(u32, i32);
    glViewport: fn(i32, i32, i32, i32);
    glScissor: fn(i32, i32, i32, i32);
    glEnable: fn(u32);
    glDisable: fn(u32);
    glBlendFunc: fn(u32, u32);
    glClearColor: fn(f32, f32, f32, f32);
    glClear: fn(u32);
    glDrawArrays: fn(u32, i32, i32);
    glDrawElements: fn(u32, i32, u32, *const c_void);
    glGetError: fn() -> u32;
    glGetString: fn(u32) -> *const c_char;
    glReadPixels: fn(i32, i32, i32, i32, u32, u32, *mut c_void);
});

/// Où trouver les fonctions des extensions ; connu une fois EGL chargé.
static CHERCHER: OnceLock<unsafe extern "C" fn(*const c_char) -> P> = OnceLock::new();

/// Le lissage directement dans une texture (`GL_EXT_multisampled_render_to_texture`) : les
/// échantillons restent dans la mémoire interne du processeur graphique, et n'en sortent pas.
pub struct Direct {
    /// cible, attache, sorte de texture, texture, niveau, échantillons
    pub texture: unsafe extern "C" fn(u32, u32, u32, u32, i32, i32),
    /// cible, échantillons, format, largeur, hauteur
    pub memoire: unsafe extern "C" fn(u32, i32, u32, i32, i32),
}

impl Direct {
    /// Rien si cet appareil ne le propose pas. À appeler avec un contexte courant.
    pub fn charger(gl: &GlApi) -> Option<Direct> {
        let chercher = *CHERCHER.get()?;
        unsafe {
            let e = (gl.glGetString)(0x1F03);
            if e.is_null() || !CStr::from_ptr(e).to_string_lossy().split_whitespace().any(|x| x == "GL_EXT_multisampled_render_to_texture") {
                return None;
            }
            let texture = chercher(c"glFramebufferTexture2DMultisampleEXT".as_ptr());
            let memoire = chercher(c"glRenderbufferStorageMultisampleEXT".as_ptr());
            if texture.is_null() || memoire.is_null() {
                return None;
            }
            Some(Direct {
                texture: std::mem::transmute::<P, unsafe extern "C" fn(u32, u32, u32, u32, i32, i32)>(texture),
                memoire: std::mem::transmute::<P, unsafe extern "C" fn(u32, i32, u32, i32, i32)>(memoire),
            })
        }
    }
}

pub(crate) unsafe fn open(names: &[&str]) -> Result<P, String> {
    for n in names {
        let c = CString::new(*n).unwrap();
        let h = dlopen(c.as_ptr(), RTLD_NOW);
        if !h.is_null() {
            return Ok(h);
        }
    }
    Err(format!("bibliothèque introuvable : {}", names[0]))
}

pub struct Egl {
    pub api: EglApi,
    display: P,
    config: P,
    context: P,
    pub surface: P,
}

const CONTEXTE_PERDU: i32 = 0x300E;
const NONE: i32 = 0x3038;
const WIDTH: i32 = 0x3057;
const HEIGHT: i32 = 0x3056;

impl Egl {
    /// `pbuffer` : rendu hors écran, pour l'outil d'aperçu. Celui-ci tourne dans Termux,
    /// où « libEGL.so » désigne Mesa : il vise donc la bibliothèque du système par son chemin.
    pub fn new(pbuffer: bool) -> Result<Egl, String> {
        unsafe {
            let names = if pbuffer { ["/system/lib64/libEGL.so", "libEGL.so"] } else { ["libEGL.so", "/system/lib64/libEGL.so"] };
            let api = EglApi::load(open(&names)?)?;
            let _ = CHERCHER.set(api.eglGetProcAddress);
            let display = (api.eglGetDisplay)(null_mut());
            if (api.eglInitialize)(display, null_mut(), null_mut()) == 0 {
                return Err(format!("eglInitialize : {:#x}", (api.eglGetError)()));
            }
            let kind = if pbuffer { 1 } else { 4 };
            let mut config = null_mut();
            // Antialiasing 4× si possible : la 3D en a besoin, l'interface s'en passe.
            let chosen = [4, 0].iter().any(|&samples| {
                let at = [
                    0x3033, kind, 0x3040, 0x40, 0x3024, 8, 0x3023, 8, 0x3022, 8, 0x3025, 16, 0x3032,
                    (samples > 0) as i32, 0x3031, samples, NONE,
                ];
                let mut n = 0;
                (api.eglChooseConfig)(display, at.as_ptr(), &mut config, 1, &mut n) != 0 && n > 0
            });
            if !chosen {
                return Err("aucune configuration EGL OpenGL ES 3".to_string());
            }
            let mut egl = Egl { api, display, config, context: null_mut(), surface: null_mut() };
            egl.contexte()?;
            Ok(egl)
        }
    }

    unsafe fn contexte(&mut self) -> Result<(), String> {
        self.context = (self.api.eglCreateContext)(self.display, self.config, null_mut(), [0x3098, 3, NONE].as_ptr());
        if self.context.is_null() {
            return Err(format!("eglCreateContext : {:#x}", (self.api.eglGetError)()));
        }
        Ok(())
    }

    /// Android a repris le contexte : un neuf, sur la même fenêtre. Tout ce qui était sur la
    /// carte graphique est à refaire.
    pub fn refaire(&mut self) -> Result<(), String> {
        unsafe {
            (self.api.eglMakeCurrent)(self.display, null_mut(), null_mut(), null_mut());
            (self.api.eglDestroyContext)(self.display, self.context);
            self.contexte()?;
            self.current()
        }
    }

    pub fn attach_window(&mut self, window: P) -> Result<(), String> {
        unsafe {
            self.surface = (self.api.eglCreateWindowSurface)(self.display, self.config, window, [NONE].as_ptr());
            self.current()
        }
    }

    pub fn attach_pbuffer(&mut self, w: i32, h: i32) -> Result<(), String> {
        unsafe {
            self.surface = (self.api.eglCreatePbufferSurface)(self.display, self.config, [WIDTH, w, HEIGHT, h, NONE].as_ptr());
            self.current()
        }
    }

    unsafe fn current(&self) -> Result<(), String> {
        if self.surface.is_null() || (self.api.eglMakeCurrent)(self.display, self.surface, self.surface, self.context) == 0 {
            return Err(format!("surface EGL : {:#x}", (self.api.eglGetError)()));
        }
        Ok(())
    }

    /// Lâche la surface ; le contexte, et donc les ressources OpenGL, restent valides.
    pub fn detach(&mut self) {
        unsafe {
            (self.api.eglMakeCurrent)(self.display, null_mut(), null_mut(), null_mut());
            (self.api.eglDestroySurface)(self.display, self.surface);
        }
        self.surface = null_mut();
    }

    pub fn size(&self) -> (f32, f32) {
        let (mut w, mut h) = (0, 0);
        unsafe {
            (self.api.eglQuerySurface)(self.display, self.surface, WIDTH, &mut w);
            (self.api.eglQuerySurface)(self.display, self.surface, HEIGHT, &mut h);
        }
        (w as f32, h as f32)
    }

    /// Montre l'image. Faux si Android a repris le contexte graphique.
    pub fn swap(&self) -> bool {
        unsafe { (self.api.eglSwapBuffers)(self.display, self.surface) != 0 || (self.api.eglGetError)() != CONTEXTE_PERDU }
    }
}

pub fn load_gl(pbuffer: bool) -> Result<GlApi, String> {
    let names = if pbuffer { ["/system/lib64/libGLESv3.so", "libGLESv3.so"] } else { ["libGLESv3.so", "/system/lib64/libGLESv3.so"] };
    unsafe { GlApi::load(open(&names)?) }
}
