//! Intégration Android : NativeActivity et thread de rendu.
//!
//! Le thread principal ne fait que transmettre les événements ; toute l'interface
//! vit sur le thread de rendu, qui dort tant qu'il n'y a rien à redessiner.

#![allow(non_camel_case_types)]

use crate::app::App;
use crate::draw::{DrawList, Rect};
use crate::entrees::Suite;
use crate::gles::{load_gl, Egl};
use crate::reglages::{Fichier, DOSSIER, NOM};
use crate::renderer::Renderer;
use crate::text::Text;
use crate::ui::{Event, Ui};
use crate::widgets::Cx;
use std::ffi::{c_void, CStr, CString};
use std::path::PathBuf;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex, Once, OnceLock};
use std::time::{Duration, Instant};

type ANativeWindow = c_void;
type AInputQueue = c_void;
type AInputEvent = c_void;
type ALooper = c_void;

#[repr(C)]
pub struct ANativeActivity {
    callbacks: *mut ANativeActivityCallbacks,
    vm: *mut c_void,
    env: *mut c_void,
    clazz: *mut c_void,
    internal_data_path: *const i8,
    external_data_path: *const i8,
    sdk_version: i32,
    instance: *mut c_void,
    asset_manager: *mut c_void,
    obb_path: *const i8,
}

type Cb = Option<unsafe extern "C" fn(*mut ANativeActivity)>;
type CbWindow = Option<unsafe extern "C" fn(*mut ANativeActivity, *mut ANativeWindow)>;
type CbQueue = Option<unsafe extern "C" fn(*mut ANativeActivity, *mut AInputQueue)>;

#[repr(C)]
pub struct ANativeActivityCallbacks {
    on_start: Cb,
    on_resume: Cb,
    on_save_instance_state: Option<unsafe extern "C" fn(*mut ANativeActivity, *mut usize) -> *mut c_void>,
    on_pause: Cb,
    on_stop: Cb,
    on_destroy: Cb,
    on_window_focus_changed: Option<unsafe extern "C" fn(*mut ANativeActivity, i32)>,
    on_native_window_created: CbWindow,
    on_native_window_resized: CbWindow,
    on_native_window_redraw_needed: CbWindow,
    on_native_window_destroyed: CbWindow,
    on_input_queue_created: CbQueue,
    on_input_queue_destroyed: CbQueue,
    on_content_rect_changed: Option<unsafe extern "C" fn(*mut ANativeActivity, *const c_void)>,
    on_configuration_changed: Cb,
    on_low_memory: Cb,
}

/// D'où vient un événement : les boutons d'une manette, et ses sticks.
const SOURCE_MANETTE: i32 = 0x401;
const SOURCE_STICKS: i32 = 0x0100_0010;

const AINPUT_EVENT_TYPE_KEY: i32 = 1;
const AINPUT_EVENT_TYPE_MOTION: i32 = 2;
/// La touche Retour ; le geste au bord de l'écran en est une aussi.
const AKEYCODE_BACK: i32 = 4;
/// Android a finalement repris la touche.
const AKEY_EVENT_FLAG_CANCELED: i32 = 0x20;
const ACTION_DOWN: i32 = 0;
const ACTION_UP: i32 = 1;
const ACTION_MOVE: i32 = 2;
const ACTION_CANCEL: i32 = 3;
const ACTION_POINTER_DOWN: i32 = 5;
const ACTION_POINTER_UP: i32 = 6;
const ACTION_MASK: i32 = 0xff;
const ACTION_POINTER_INDEX_MASK: i32 = 0xff00;
const ACTION_POINTER_INDEX_SHIFT: i32 = 8;

type ALooperCallback = unsafe extern "C" fn(fd: i32, events: i32, data: *mut c_void) -> i32;

#[link(name = "android")]
extern "C" {
    fn ALooper_forThread() -> *mut ALooper;
    fn AInputQueue_attachLooper(q: *mut AInputQueue, l: *mut ALooper, ident: i32, cb: Option<ALooperCallback>, data: *mut c_void);
    fn AInputQueue_detachLooper(q: *mut AInputQueue);
    fn AInputQueue_getEvent(q: *mut AInputQueue, out: *mut *mut AInputEvent) -> i32;
    fn AInputQueue_preDispatchEvent(q: *mut AInputQueue, e: *mut AInputEvent) -> i32;
    fn AInputQueue_finishEvent(q: *mut AInputQueue, e: *mut AInputEvent, handled: i32);
    fn AInputEvent_getType(e: *const AInputEvent) -> i32;
    fn AInputEvent_getDeviceId(e: *const AInputEvent) -> i32;
    fn AInputEvent_getSource(e: *const AInputEvent) -> i32;
    fn AKeyEvent_getAction(e: *const AInputEvent) -> i32;
    fn AKeyEvent_getKeyCode(e: *const AInputEvent) -> i32;
    fn AKeyEvent_getFlags(e: *const AInputEvent) -> i32;
    fn AMotionEvent_getAction(e: *const AInputEvent) -> i32;
    fn AMotionEvent_getAxisValue(e: *const AInputEvent, axe: i32, pointer_index: usize) -> f32;
    fn AMotionEvent_getPointerCount(e: *const AInputEvent) -> usize;
    fn AMotionEvent_getPointerId(e: *const AInputEvent, pointer_index: usize) -> i32;
    fn AMotionEvent_getX(e: *const AInputEvent, pointer_index: usize) -> f32;
    fn AMotionEvent_getY(e: *const AInputEvent, pointer_index: usize) -> f32;
    fn AConfiguration_new() -> *mut c_void;
    fn AConfiguration_fromAssetManager(c: *mut c_void, am: *mut c_void);
    fn AConfiguration_getDensity(c: *const c_void) -> i32;
    fn AConfiguration_delete(c: *mut c_void);
}

#[link(name = "log")]
extern "C" {
    fn __android_log_write(prio: i32, tag: *const i8, text: *const i8) -> i32;
}

pub fn log(s: &str) {
    let text = CString::new(s).unwrap_or_default();
    unsafe {
        __android_log_write(6, c"Reflow".as_ptr() as *const _, text.as_ptr() as *const _);
    }
}

// ---------------------------------------------------------------------------
// État partagé entre le thread principal et le thread de rendu
// ---------------------------------------------------------------------------

struct Shared {
    window: *mut ANativeWindow,
    window_changed: bool,
    /// Le rendu a lâché l'ancienne fenêtre : Android peut la détruire.
    released: bool,
    redraw: bool,
    events: Vec<(Event, f64)>,
    /// Les gestes Retour à traiter.
    retours: u32,
    dp: f32,
    /// Le dossier de l'application : les réglages de l'interface y vivent tant que
    /// l'accès à tous les fichiers n'est pas accordé.
    dossier: Option<PathBuf>,
    /// Le dossier privé : le seul d'où Android charge du code.
    interne: Option<PathBuf>,
    /// L'accès à tous les fichiers est accordé, et la racine du stockage partagé.
    acces: bool,
    racine: Option<PathBuf>,
    /// Relire les réglages (retour dans l'application, accès changé).
    relire: bool,
    /// La machine virtuelle, pour parler à Android depuis le thread de rendu.
    vm: usize,
}
unsafe impl Send for Shared {}

static SHARED: Mutex<Shared> =
    Mutex::new(Shared { window: null_mut(), window_changed: false, released: true, redraw: false, events: Vec::new(), retours: 0, dp: 1.0, dossier: None, interne: None, acces: false, racine: None, relire: true, vm: 0 });
static WAKE: Condvar = Condvar::new();
static START: OnceLock<Instant> = OnceLock::new();

fn now() -> f64 {
    START.get_or_init(Instant::now).elapsed().as_secs_f64()
}

/// Reflow se voit : Android lui a donné une surface.
pub fn a_l_ecran() -> bool {
    SHARED.lock().is_ok_and(|s| !s.window.is_null())
}

/// Redessine dès que possible : appelé hors du thread de rendu (le pilote).
pub fn reveiller() {
    crate::reveils::noter();
    if let Ok(mut s) = SHARED.lock() {
        s.redraw = true;
    }
    WAKE.notify_all();
}

/// Redessine dès que possible, sans rien demander de plus : une entrée vient d'arriver.
pub fn demander_image() {
    if let Ok(mut s) = SHARED.lock() {
        s.redraw = true;
    }
    WAKE.notify_all();
}

fn push(events: &[Event]) {
    let t = now();
    let mut s = SHARED.lock().unwrap();
    s.events.extend(events.iter().map(|e| (*e, t)));
    WAKE.notify_all();
}

// ---------------------------------------------------------------------------
// Thread de rendu
// ---------------------------------------------------------------------------

fn render_loop() -> Result<(), String> {
    let mut egl = Egl::new(false)?;
    let mut gl = Some(load_gl(false)?);
    let mut renderer: Option<Renderer> = None;
    let mut app: Option<(App, Ui)> = None;
    let mut text = Text::new();
    let mut dl = DrawList::default();
    let mut last = Instant::now();
    let mut perdu = false; // Android a repris le contexte graphique
    let mut again = false; // la dernière image demande à être suivie d'une autre
    let mut fichier: Option<Fichier> = None;
    // L'heure et la batterie de la barre : relues à chaque minute, et l'écran redessiné
    let vm = SHARED.lock().unwrap().vm as *mut c_void;
    let env = unsafe { crate::acces::attacher(vm) };
    let mut minute = None;
    let mut relire = true;

    loop {
        let (window, changed, events, retours, dp, chemin, racine, acces, interne) = {
            let mut s = SHARED.lock().unwrap();
            loop {
                let drawing = !egl.surface.is_null();
                let busy = drawing && (again || crate::pilote::occupe() || app.as_ref().is_some_and(|(a, _)| a.animating()));
                if s.window_changed || s.redraw || busy || (drawing && !s.events.is_empty()) || (drawing && minute != Some(heure().1)) {
                    break;
                }
                // Réveil à la minute suivante, pour l'heure de la barre
                let reste = 60 - heure().2 as u64;
                s = WAKE.wait_timeout(s, Duration::from_secs(reste.max(1))).unwrap().0;
            }
            s.redraw = false;
            let changed = std::mem::take(&mut s.window_changed);
            relire |= std::mem::take(&mut s.relire);
            // Les réglages : dans le stockage partagé si l'accès est accordé, sinon dans
            // le dossier de l'application
            let chemin = match (&s.racine, s.acces) {
                (Some(r), true) => Some(r.join(DOSSIER).join(NOM)),
                _ => s.dossier.as_ref().map(|d| d.join(NOM)),
            };
            let racine = s.racine.clone();
            (s.window, changed, std::mem::take(&mut s.events), std::mem::take(&mut s.retours), s.dp, chemin, racine, s.acces, s.interne.clone())
        };
        if fichier.as_ref().map(|f| &f.chemin) != chemin.as_ref() {
            // Le nouveau fichier part des réglages actuels s'il n'existe pas encore
            fichier = chemin.map(Fichier::new);
            relire = true;
        }
        again = false;
        // Même sans écran : ce qui travaille, pour la notification
        if let Some((app, _)) = &mut app {
            for (m, n) in crate::veille::a_arreter(|| app.noyau.travaux()) {
                if let Err(e) = app.noyau.arreter(&m, n) {
                    log(&format!("arrêt : {e}"));
                }
            }
            crate::veille::suivre(env, &app.noyau.travaux());
        }

        if changed {
            if !egl.surface.is_null() {
                egl.detach();
            }
            if window.is_null() {
                // En arrière-plan, Android peut arrêter l'application sans prévenir
                if let Some((app, _)) = app.as_mut() {
                    app.noyau.dire_vues(|_| 0);
                    app.noyau.enregistrer();
                }
                SHARED.lock().unwrap().released = true;
                WAKE.notify_all();
                continue;
            }
            if egl.attach_window(window).is_err() {
                // Le contexte a pu être repris pendant l'absence
                egl.refaire()?;
                perdu = renderer.is_some();
            }
            if let Some(api) = gl.take() {
                renderer = Some(Renderer::new(api)?);
            }
            last = Instant::now();
            // Au retour dans l'application, les réglages ont pu être modifiés à la main
            relire = true;
        }
        if egl.surface.is_null() {
            continue;
        }
        if std::mem::take(&mut perdu) {
            log("contexte graphique perdu : tout est refait");
            renderer = Some(Renderer::new(load_gl(false)?)?);
            text.dirty = true;
            if let Some((app, _)) = app.as_mut() {
                app.noyau.redonner();
            }
        }
        let (Some(render), (app, ui)) = (renderer.as_mut(), app.get_or_insert_with(|| (App::new(dp), Ui::new(dp)))) else { continue };
        let h = heure();
        if minute != Some(h.1) {
            minute = Some(h.1);
            app.heure = Some((h.0, h.1));
            if let Some((env, a)) = env.zip(crate::pannes::activite()) {
                app.batterie = unsafe { crate::acces::batterie(env, a) };
            }
        }
        if std::mem::take(&mut relire) {
            if let Some(r) = fichier.as_mut().and_then(|f| f.relire()) {
                app.appliquer(r);
            }
            app.fichier_reglages = fichier.as_ref().map(|f| f.chemin.display().to_string());
            app.acces = acces;
            app.racine = racine.clone();
            app.dossier = fichier.as_ref().and_then(|f| f.chemin.parent()).map(|d| d.to_path_buf());
            app.interne = interne;
            if let Some(l) = app.lieux() {
                app.atelier.relever(&l);
            }
            // Une fois par lancement : le pilotage armé de nouveau, s'il l'était et que
            // son armement est mémorisé
            static PILOTE: Once = Once::new();
            if app.pilote_memorise && app.pilote_arme && app.dossier.is_some() {
                PILOTE.call_once(|| {
                    if let Err(e) = crate::pilote::armer(true, app.dossier.as_deref()) {
                        log(&format!("pilotage : {e}"));
                    }
                });
            }
        }

        for (e, t) in events {
            ui.event(e, t);
        }
        // Les doigts du pilote (commandes venues du bus d'Android)
        let t = now();
        for e in crate::pilote::evenements() {
            ui.event(e, t);
        }
        (0..retours).for_each(|_| app.retour());
        ui.horloge(now());
        let dt = last.elapsed().as_secs_f32().min(0.05);
        last = Instant::now();

        let (w, h) = egl.size();
        crate::pilote::traiter(app, w, h, dp);
        // Retour, sans rien à refermer : l'application passe derrière, et continue
        if std::mem::take(&mut app.arriere_plan) && !env.zip(crate::pannes::activite()).is_some_and(|(e, a)| unsafe { crate::acces::arriere_plan(e, a) }) {
            log("passage à l'arrière-plan refusé");
        }
        dl.clear();
        let debut = Instant::now();
        let mut cx = Cx { ui, text: &mut text, dl: &mut dl, dp, theme: Default::default() };
        let scene = app.frame(&mut cx, Rect::new(0.0, 0.0, w, h), dt);
        ui.end_frame();
        let dessin = debut.elapsed();
        // Les réglages changés s'enregistrent une fois le doigt levé, pas à chaque pas
        // d'un curseur
        if ui.doigts() == 0 {
            if let Some(Err(e)) = fichier.as_mut().map(|f| f.suivre(&app.reglages())) {
                log(&format!("réglages non enregistrés : {e}"));
                fichier = None;
            }
        }
        let envoi = Instant::now();
        let juges = render.draw(w, h, &scene, &dl, &mut text);
        if crate::mesure::active() {
            crate::mesure::image(debut, dessin, envoi.elapsed());
        }
        juges.iter().for_each(|(n, e)| app.noyau.juger(*n, e));
        crate::pilote::apres_dessin(w as usize, h as usize, || render.lire_pixels(w as usize, h as usize));
        if !egl.swap() {
            egl.refaire()?;
            perdu = true;
        }
        // Après une rotation, la nouvelle taille n'est connue qu'ici ; et un appui change
        // l'état après le dessin du widget, qu'il faut redessiner à jour.
        again = egl.size() != (w, h) || ui.a_redessiner() || ui.gestes_en_attente() || perdu || !juges.is_empty() || dl.toiles.iter().any(|t| t.anime);
    }
}

#[repr(C)]
struct Tm {
    sec: i32,
    min: i32,
    hour: i32,
    mday: i32,
    mon: i32,
    year: i32,
    wday: i32,
    yday: i32,
    isdst: i32,
    gmtoff: i64,
    zone: *const i8,
}

extern "C" {
    fn time(t: *mut i64) -> i64;
    fn localtime_r(t: *const i64, tm: *mut Tm) -> *mut Tm;
}

/// L'heure locale : heures, minutes, secondes.
fn heure() -> (u8, u8, u8) {
    unsafe {
        let t = time(null_mut());
        let mut tm: Tm = std::mem::zeroed();
        if localtime_r(&t, &mut tm).is_null() {
            return (0, 0, 0);
        }
        (tm.hour as u8, tm.min as u8, tm.sec.clamp(0, 59) as u8)
    }
}

fn spawn_render_thread() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        std::thread::spawn(|| {
            if let Err(e) = render_loop() {
                log(&e);
                // Personne ne doit rester bloqué sur une fenêtre à lâcher.
                SHARED.lock().unwrap().released = true;
                WAKE.notify_all();
            }
        });
    });
}

// ---------------------------------------------------------------------------
// Callbacks de l'activité
// ---------------------------------------------------------------------------

unsafe extern "C" fn on_window_created(_: *mut ANativeActivity, window: *mut ANativeWindow) {
    let mut s = SHARED.lock().unwrap();
    s.window = window;
    s.window_changed = true;
    s.released = false;
    WAKE.notify_all();
}

unsafe extern "C" fn on_window_changed(_: *mut ANativeActivity, _: *mut ANativeWindow) {
    SHARED.lock().unwrap().redraw = true;
    WAKE.notify_all();
}

/// Android détruit la fenêtre au retour : le rendu doit l'avoir lâchée avant.
unsafe extern "C" fn on_window_destroyed(_: *mut ANativeActivity, _: *mut ANativeWindow) {
    let mut s = SHARED.lock().unwrap();
    s.window = null_mut();
    s.window_changed = true;
    WAKE.notify_all();
    let (_guard, _) = WAKE.wait_timeout_while(s, Duration::from_secs(2), |s| !s.released).unwrap();
}

fn demander_retour() {
    let mut s = SHARED.lock().unwrap();
    s.retours += 1;
    s.redraw = true;
    WAKE.notify_all();
}

/// Une autre fenêtre d'Android passe devant : elle reçoit la suite des touches.
unsafe extern "C" fn on_focus_changed(_: *mut ANativeActivity, devant: i32) {
    if devant == 0 {
        crate::entrees::relacher();
    }
}

unsafe extern "C" fn on_input(_fd: i32, _events: i32, data: *mut c_void) -> i32 {
    let queue = data as *mut AInputQueue;
    let mut event: *mut AInputEvent = null_mut();
    while AInputQueue_getEvent(queue, &mut event) >= 0 {
        if AInputQueue_preDispatchEvent(queue, event) != 0 {
            continue;
        }
        let (genre, appareil, source) = (AInputEvent_getType(event), AInputEvent_getDeviceId(event), AInputEvent_getSource(event));
        // Une manette : ses sticks ne sont pas des doigts
        if genre == AINPUT_EVENT_TYPE_MOTION && source & SOURCE_STICKS == SOURCE_STICKS {
            crate::entrees::axes(appareil, |axe| AMotionEvent_getAxisValue(event, axe, 0));
            AInputQueue_finishEvent(queue, event, 1);
            continue;
        }
        if genre == AINPUT_EVENT_TYPE_KEY && source & SOURCE_MANETTE == SOURCE_MANETTE {
            let action = AKeyEvent_getAction(event);
            let suite = if matches!(action, ACTION_DOWN | ACTION_UP) { crate::entrees::touche(appareil, AKeyEvent_getKeyCode(event), action == ACTION_DOWN) } else { Suite::Laissee };
            if suite == Suite::Retour {
                demander_retour();
            }
            AInputQueue_finishEvent(queue, event, (suite != Suite::Laissee) as i32);
            continue;
        }
        let mut handled = 0;
        if genre == AINPUT_EVENT_TYPE_MOTION {
            handled = 1;
            let action = AMotionEvent_getAction(event);
            let idx = ((action & ACTION_POINTER_INDEX_MASK) >> ACTION_POINTER_INDEX_SHIFT) as usize;
            let id = |i: usize| AMotionEvent_getPointerId(event, i);
            match action & ACTION_MASK {
                ACTION_DOWN | ACTION_POINTER_DOWN => {
                    push(&[Event::Down { id: id(idx), x: AMotionEvent_getX(event, idx), y: AMotionEvent_getY(event, idx) }])
                }
                ACTION_MOVE => {
                    let moves: Vec<Event> = (0..AMotionEvent_getPointerCount(event))
                        .map(|i| Event::Move { id: id(i), x: AMotionEvent_getX(event, i), y: AMotionEvent_getY(event, i) })
                        .collect();
                    push(&moves);
                }
                ACTION_UP | ACTION_POINTER_UP => push(&[Event::Up { id: id(idx) }]),
                ACTION_CANCEL => push(&[Event::Cancel]),
                _ => handled = 0,
            }
        }
        // Retour est à Reflow : laissé à Android, il fermerait l'application
        if genre == AINPUT_EVENT_TYPE_KEY && AKeyEvent_getKeyCode(event) == AKEYCODE_BACK {
            handled = 1;
            if AKeyEvent_getAction(event) == ACTION_UP && AKeyEvent_getFlags(event) & AKEY_EVENT_FLAG_CANCELED == 0 {
                demander_retour();
            }
        }
        AInputQueue_finishEvent(queue, event, handled);
    }
    1
}

/// Au premier plan : l'accès à tous les fichiers est-il accordé ? Sinon, il est demandé
/// une fois par lancement. La réponse arrive au retour suivant.
unsafe extern "C" fn on_resume(activity: *mut ANativeActivity) {
    static DEMANDE: AtomicBool = AtomicBool::new(false);
    let a = &*activity;
    let acces = crate::acces::accorde(a.env, a.clazz, a.sdk_version);
    if !acces && !DEMANDE.swap(true, Ordering::Relaxed) && !crate::acces::demander(a.env, a.clazz, a.sdk_version) {
        log("accès à tous les fichiers : demande impossible");
    }
    if !crate::acces::appeler(a.env, a.clazz, "fr.s1pierro.reflow.Manettes", "suivre", "") {
        log("manettes : Android ne dit pas lesquelles sont branchées");
    }
    let racine = crate::acces::racine(a.env).map(PathBuf::from);
    let mut s = SHARED.lock().unwrap();
    s.acces = acces;
    s.racine = racine.or_else(|| Some(PathBuf::from("/storage/emulated/0")));
    s.relire = true;
    WAKE.notify_all();
}

unsafe extern "C" fn on_destroy(activity: *mut ANativeActivity) {
    crate::pannes::oublier_activite((*activity).clazz);
}

unsafe extern "C" fn on_queue_created(_: *mut ANativeActivity, queue: *mut AInputQueue) {
    AInputQueue_attachLooper(queue, ALooper_forThread(), 1, Some(on_input), queue);
}

unsafe extern "C" fn on_queue_destroyed(_: *mut ANativeActivity, queue: *mut AInputQueue) {
    AInputQueue_detachLooper(queue);
}

/// Un pixel indépendant de la densité (dp), en pixels réels.
unsafe fn density(activity: *mut ANativeActivity) -> f32 {
    let c = AConfiguration_new();
    AConfiguration_fromAssetManager(c, (*activity).asset_manager);
    let d = AConfiguration_getDensity(c);
    AConfiguration_delete(c);
    // 0 : non précisée, 0xFFFF / 0xFFFE : valeurs spéciales
    if (1..=1000).contains(&d) {
        d as f32 / 160.0
    } else {
        2.0
    }
}

/// Point d'entrée appelé par `android.app.NativeActivity`.
///
/// # Safety
/// Appelé uniquement par Android, avec une activité valide.
#[no_mangle]
pub unsafe extern "C" fn ANativeActivity_onCreate(activity: *mut ANativeActivity, _: *mut c_void, _: usize) {
    let mut s = SHARED.lock().unwrap();
    s.dp = density(activity);
    s.vm = (*activity).vm as usize;
    // Le dossier externe de l'application, qu'on peut ouvrir depuis un gestionnaire de
    // fichiers ; à défaut, le dossier interne
    let dossier = |p: *const i8| (!p.is_null()).then(|| PathBuf::from(CStr::from_ptr(p as *const _).to_string_lossy().into_owned()));
    s.dossier = dossier((*activity).external_data_path).or_else(|| dossier((*activity).internal_data_path));
    s.interne = dossier((*activity).internal_data_path);
    if let Some(i) = &s.interne {
        crate::pannes::armer(i, (*activity).vm, (*activity).clazz);
    }
    drop(s);
    let cb = &mut *(*activity).callbacks;
    cb.on_resume = Some(on_resume);
    cb.on_destroy = Some(on_destroy);
    cb.on_window_focus_changed = Some(on_focus_changed);
    cb.on_native_window_created = Some(on_window_created);
    cb.on_native_window_redraw_needed = Some(on_window_changed);
    cb.on_native_window_resized = Some(on_window_changed);
    cb.on_native_window_destroyed = Some(on_window_destroyed);
    cb.on_input_queue_created = Some(on_queue_created);
    cb.on_input_queue_destroyed = Some(on_queue_destroyed);
    spawn_render_thread();
}
