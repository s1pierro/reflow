//! Traduire en C le code d'un disque de PlayStation, et le faire compiler par Reflow.
//!
//! Le résultat est un autre module, `ps1-…`, écrit à côté de celui-ci : ses pièces sont le code
//! traduit, `modele.h` dit ce que fait chaque instruction, `console.c` lui répond et note ce qu'il
//! demande, avec `lecteur.c` pour le disque, `image.c`, `tracer.c`, `grand.c` et `video.c` pour l'écran,
//! `son.c` pour le son, `calcul.c` pour la 3D, `distance.c` pour voir plus loin, `phares.c`
//! pour la nuit, `manettes.c` et
//! `cartes.c` (les cartes mémoire) ;
//! `modele.c` est sa fenêtre. L'essai traduit un petit programme, `essai.c`, dont la tablette
//! connaît les résultats.
//!
//! L'analyse vient du module `analyseur`, dont il reprend les fichiers. Après un changement
//! là-bas, changez quelque chose ici : Reflow ne recompile que ce dont le dossier a
//! changé.
#[path = "../analyseur/analyse.rs"]
mod analyse;
#[path = "../contrat.rs"]
mod contrat;
#[path = "../analyseur/disque.rs"]
mod disque;
#[path = "../analyseur/mips.rs"]
mod mips;
mod traduire;
use analyse::Analyse;
use contrat::*;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use traduire::{Bilan, Piece, MARQUE};

const MODULES: &str = "/storage/emulated/0/Reflow/modules";
/// Ce fichier dit qu'un dossier vient d'ici : aucun autre n'est touché.
const TEMOIN: (&str, &str) = ("traduit.txt", "Ce dossier est écrit par le Traducteur PS1, qui le remplace à chaque traduction.\n");
const ESSAI: &[u8] = include_bytes!("essai.exe");

fn verrou<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// « 3 fonctions » : seul le premier mot s'accorde.
fn compte(n: usize, quoi: &str) -> String {
    let (mot, suite) = quoi.split_at(quoi.find(' ').unwrap_or(quoi.len()));
    format!("{n} {mot}{}{suite}", if n < 2 { "" } else { "s" })
}

/// Un nom de module ou de pièce : des lettres sans accent, des chiffres, `-` et `_`.
fn simple(s: &str) -> String {
    let s: String = s.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '_' }).collect();
    s.trim_matches('_').to_string()
}

/// Un texte à mettre entre guillemets dans du C ou du JSON.
fn texte(s: &str) -> String {
    s.replace(['\\', '"'], "'")
}

#[derive(Clone)]
enum Source {
    Essai,
    Image(PathBuf),
}

struct Traduit {
    /// Le nom du module écrit.
    module: String,
    titre: String,
    pieces: usize,
    /// Combien de pièces ont changé, et sont donc à compiler.
    changees: usize,
    bilan: Bilan,
}

/// Écrit un fichier s'il a changé ; une écriture coupée ne laisse pas un fichier à moitié.
fn poser(p: &Path, d: &[u8]) -> Result<bool, String> {
    if fs::read(p).is_ok_and(|a| a == d) {
        return Ok(false);
    }
    let neuf = p.with_file_name(".en-cours");
    fs::write(&neuf, d).and_then(|_| fs::rename(&neuf, p)).map_err(|e| format!("« {} » ne s'écrit pas : {e}", p.display()))?;
    Ok(true)
}

fn traduire(s: &Source, dire: &dyn Fn(&str), arret: &AtomicBool) -> Result<Traduit, String> {
    let (analyse, nom, titre, programme) = match s {
        Source::Essai => {
            let d = Path::new(MODULES).join("ps1-essai");
            preparer(&d)?;
            let p = d.join("donnees/programme.exe");
            poser(&p, ESSAI)?;
            (Analyse::faire(&p, dire, arret)?, "ps1-essai".to_string(), "Essai PS1".to_string(), None)
        }
        Source::Image(p) => {
            let a = Analyse::faire(p, dire, arret)?;
            // « Jeu (Europe) (Fr) » : le reste n'intéresse que les collections
            let titre = p.file_stem().unwrap_or_default().to_string_lossy().split(" (").next().unwrap_or_default().to_string();
            let nom = simple(a.disque.as_ref().map_or(titre.as_str(), |d| d.volume.as_str()));
            let programme = match &a.disque {
                Some(d) => d.contenu(d.trouver(&a.morceaux[0].nom).ok_or("le programme du disque ne se retrouve pas")?)?,
                None => fs::read(p).map_err(|e| e.to_string())?,
            };
            (a, format!("ps1-{nom}"), titre, Some(programme))
        }
    };
    let d = Path::new(MODULES).join(&nom);
    preparer(&d)?;
    if let Some(p) = programme {
        poser(&d.join("donnees/programme.exe"), &p)?;
    }
    let (mut bilan, mut pieces) = (Bilan::default(), Vec::new());
    let recouvert = analyse.morceaux[1..].iter().filter_map(|m| m.base).min();
    let reecrites = analyse.reecrites();
    let (mut morceaux, mut traces) = (String::new(), String::new());
    for (i, m) in analyse.morceaux.iter().enumerate() {
        if arret.load(Relaxed) {
            return Err("arrêtée".into());
        }
        dire(&format!("Traduction de {}…", m.nom));
        // « CMR2/GAME.OVR » devient « game » ; deux fichiers peuvent porter le même nom
        let court = if i == 0 { "tronc".into() } else { simple(Path::new(&m.nom).file_stem().unwrap_or_default().to_str().unwrap_or("code")) };
        let court = if pieces.iter().any(|p: &Piece| p.nom.starts_with(&format!("{court}_"))) { format!("{court}{i}") } else { court };
        let p = traduire::morceau(analyse.vue(i), &court, recouvert.filter(|_| i == 0).unwrap_or(u32::MAX), &reecrites[i], &mut bilan);
        if i > 0 && !p.is_empty() {
            // À quoi le reconnaître en mémoire : quelques-unes de ses instructions
            let n = m.fonctions.len();
            let reperes: BTreeSet<u32> = (0..n.min(64)).map(|k| m.fonctions[k * n / n.min(64)].debut).collect();
            let mots: String = reperes.iter().filter_map(|a| Some(format!("0x{a:08x}u, 0x{:08x}u, ", analyse.vue(i).lire(*a)?.mot))).collect();
            let noms: String = p.iter().map(|p| format!("\"{}\", ", p.nom)).collect();
            traces.push_str(&format!("static const uint32_t TRACES_{i}[] = {{ {mots}0 }};\nstatic const char *const PIECES_{i}[] = {{ {noms}NULL }};\n"));
            morceaux.push_str(&format!("    {{ \"{}\", PIECES_{i}, TRACES_{i} }},\n", texte(&m.nom)));
        }
        pieces.extend(p);
    }
    if !bilan.reecrites.is_empty() {
        let ou: Vec<String> = bilan.reecrites.iter().map(|a| format!("{a:08x}")).collect();
        bilan.manques.push(format!("Réécrit en marche, sans doute des données : {}", ou.join(", ")));
    }
    let essai = matches!(s, Source::Essai);
    dire("Écriture…");
    let mut changees = 0;
    for p in &pieces {
        changees += poser(&d.join(format!("pieces/{}.c", p.nom)), p.texte.as_bytes())? as usize;
    }
    if essai {
        changees += poser(&d.join("pieces/attendu.c"), ATTENDU.replace("ICI", include_str!("essai.c")).as_bytes())? as usize;
    }
    // Les pièces d'une traduction passée, et elles seules
    for e in fs::read_dir(d.join("pieces")).into_iter().flatten().flatten() {
        let n = e.file_name().to_string_lossy().into_owned();
        let garde = n.strip_suffix(".c").is_none_or(|n| n == "attendu" || pieces.iter().any(|p| p.nom == n));
        if !garde && fs::read_to_string(e.path()).is_ok_and(|t| t.starts_with(MARQUE)) {
            let _ = fs::remove_file(e.path());
        }
    }
    // Les morceaux chargés en cours de route se posent au même endroit : un seul à la fois. Au
    // départ, il n'y a que l'exécutable.
    let premieres: String = pieces.iter().filter(|p| p.nom.starts_with("tronc_")).map(|p| format!("\"{}\", ", p.nom)).collect();
    // Le disque : où il est, ses pistes et ses fichiers
    let (mut image, mut pas, mut pistes, mut fichiers) = (String::new(), 0, String::new(), String::new());
    if let Some(k) = &analyse.disque {
        image = k.piste.display().to_string().replace('\\', "\\\\").replace('"', "\\\"");
        pas = k.pas;
        pistes = k.debuts.iter().map(|d| format!("{d}, ")).collect();
        fichiers = k.fichiers.iter().map(|f| format!("    {{ {}, {}, \"{}\" }},\n", f.secteur, f.taille, texte(&f.nom))).collect();
    }
    let disque = format!(
        "#define IMAGE_DISQUE \"{image}\"\n#define PAS {pas}\nstatic const uint32_t PISTES[] = {{ {pistes}0, 0 }};\nstatic const struct {{ uint32_t secteur, taille; const char *nom; }} FICHIERS[] = {{\n{fichiers}    {{ 0, 0, NULL }},\n}};\n\
         /* Le code qui se charge en cours de route, à la même place : ses pièces, et de quoi le reconnaître */\n#define RECOUVERT 0x{:08x}u\ntypedef struct {{ const char *nom; const char *const *pieces; const uint32_t *traces; }} MorceauConnu;\n{traces}static const MorceauConnu MORCEAUX[] = {{\n{morceaux}    {{ NULL, NULL, NULL }},\n}};\n",
        recouvert.unwrap_or(0),
    );
    // Les noms des fonctions du système, pour le journal
    let mut noms = String::new();
    for (i, t) in [0xa0, 0xb0, 0xc0].into_iter().enumerate() {
        for n in 0..256 {
            let s = analyse::bios_nom(t, n);
            if !s.starts_with("BIOS ") {
                noms.push_str(&format!("    [{i}][0x{n:02x}] = \"{s}\",\n"));
            }
        }
    }
    let h = format!(
        "{MARQUE} */\n#define TITRE \"{}\"\n#define DOSSIER \"{}\"\n#define FONCTIONS {}\n/* L'essai compare ses résultats ; un jeu montre ce qu'il demande */\n#define JEU {}\nstatic const char *const PIECES[] = {{ {premieres}NULL }};\nstatic const char *const SYSTEME[3][256] = {{\n{noms}}};\n{disque}",
        texte(&titre),
        d.display(),
        bilan.fonctions,
        !essai as u32,
    );
    poser(&d.join("programme.h"), h.as_bytes())?;
    poser(&d.join("commun.h"), include_bytes!("modele.h"))?;
    poser(&d.join("son.c"), include_bytes!("son.c"))?;
    poser(&d.join("lecteur.c"), include_bytes!("lecteur.c"))?;
    poser(&d.join("image.c"), include_bytes!("image.c"))?;
    poser(&d.join("video.c"), include_bytes!("video.c"))?;
    poser(&d.join("tracer.c"), include_bytes!("tracer.c"))?;
    poser(&d.join("grand.c"), include_bytes!("grand.c"))?;
    poser(&d.join("distance.c"), include_bytes!("distance.c"))?;
    poser(&d.join("phares.c"), include_bytes!("phares.c"))?;
    poser(&d.join("calcul.c"), include_bytes!("calcul.c"))?;
    poser(&d.join("manettes.c"), include_bytes!("manettes.c"))?;
    poser(&d.join("cartes.c"), include_bytes!("cartes.c"))?;
    poser(&d.join("console.c"), include_bytes!("console.c"))?;
    poser(&d.join("module.c"), include_bytes!("modele.c"))?;
    let json = format!("{{\n  \"titre\": \"{}\",\n  \"version\": \"1\",\n  \"description\": \"Écrit par le Traducteur PS1.\",\n  \"categorie\": \"Jeux\",\n  \"reflow\": \"2.7\",\n  \"unique\": true\n}}\n", texte(&titre));
    poser(&d.join("module.json"), json.as_bytes())?;
    Ok(Traduit { module: nom, titre, pieces: pieces.len() + essai as usize, changees, bilan })
}

/// Crée le dossier du module à écrire ; refuse celui de quelqu'un d'autre.
fn preparer(d: &Path) -> Result<(), String> {
    if d.exists() && !d.join(TEMOIN.0).is_file() {
        return Err(format!("le dossier « {} » existe déjà et ne vient pas d'ici", d.display()));
    }
    for n in ["pieces", "donnees"] {
        fs::create_dir_all(d.join(n)).map_err(|e| format!("« {} » ne se crée pas : {e}", d.display()))?;
    }
    poser(&d.join(TEMOIN.0), TEMOIN.1.as_bytes()).map(|_| ())
}

/// La pièce qui refait les calculs de l'essai sur la tablette. Elle n'inclut pas `commun.h`, dont
/// les noms de registres gêneraient ceux de l'essai.
const ATTENDU: &str = r#"#include "contrat.h"
#pragma clang diagnostic ignored "-Wimplicit-fallthrough"
ICI
static const char *const TITRES[] = {
#define X(nom, titre) titre,
    CAS
#undef X
};
/* La même forme que dans commun.h */
typedef struct {
    int combien;
    const char *const *titres;
    void (*calculer)(uint32_t *r);
} Attendu;
static const Attendu ATTENDU = { COMBIEN, TITRES, essayer };
static const ReflowPiece PIECE = { REFLOW_CONTRAT, sizeof PIECE, REFLOW_T("attendu"), &ATTENDU };
const ReflowPiece *reflow_piece(void) { return &PIECE; }
"#;

#[derive(Default)]
struct Suivi {
    dit: Mutex<String>,
    fini: Mutex<Option<Result<Traduit, String>>>,
    arret: AtomicBool,
}

struct Traducteur {
    noyau: Noyau,
    traduit: Option<Traduit>,
    message: String,
    /// La compilation a été demandée d'ici.
    demandee: bool,
    suivi: Arc<Suivi>,
    fil: Option<JoinHandle<()>>,
}

impl Traducteur {
    fn lancer(&mut self, s: Source) {
        (self.traduit, self.demandee) = (None, false);
        self.message.clear();
        *verrou(&self.suivi.dit) = "Lecture…".into();
        let (noyau, suivi) = (self.noyau, self.suivi.clone());
        self.fil = Some(std::thread::spawn(move || {
            let echec = || Err("la traduction est tombée en panne".to_string());
            let r = garder(noyau, echec, || {
                let dire = |s: &str| {
                    *verrou(&suivi.dit) = s.into();
                    noyau.ligne(s);
                    noyau.reveiller();
                };
                traduire(&s, &dire, &suivi.arret)
            });
            *verrou(&suivi.fini) = Some(r);
            noyau.reveiller();
        }));
    }

    fn recevoir(&mut self) {
        let Some(r) = verrou(&self.suivi.fini).take() else { return };
        if let Some(f) = self.fil.take() {
            let _ = f.join();
        }
        match r {
            Ok(t) => {
                self.noyau.ligne(&format!("{} en C", compte(t.bilan.fonctions, "fonction")));
                self.traduit = Some(t);
            }
            Err(e) => {
                self.noyau.ligne("");
                self.message = format!("La traduction n'est pas faite : {e}.");
            }
        }
    }

    fn resultat(&mut self, ui: &Interface) {
        let Some(t) = &self.traduit else { return };
        let b = &t.bilan;
        ui.section(&t.titre);
        ui.paragraphe(&format!("{}, {} : {} de C, en {}.", compte(b.fonctions, "fonction"), compte(b.instructions, "instruction"), compte(b.lignes, "ligne"), compte(t.pieces, "pièce")));
        if b.retards > 0 {
            ui.paragraphe(&match b.retards {
                1 => "Une valeur est lue avant d'être arrivée dans son registre : c'est rendu comme sur la console.".to_string(),
                n => format!("{n} valeurs sont lues avant d'être arrivées dans leur registre : c'est rendu comme sur la console."),
            });
        }
        if !b.manques.is_empty() {
            let suite = if b.manques.len() > 12 { format!("\net {} autres", b.manques.len() - 12) } else { String::new() };
            ui.paragraphe(&format!("Ce qui n'est pas traduit fidèlement :\n{}{suite}", b.manques.iter().take(12).cloned().collect::<Vec<_>>().join("\n")));
        }
        let c = self.noyau.compilation(&t.module);
        match c.etape {
            Etape::EnCours => {
                ui.paragraphe("Reflow le compile. Le menu Modules dit où elle en est.");
                return;
            }
            Etape::Compile(s) if self.demandee => ui.paragraphe(&format!("C'est compilé : « {} » est dans le menu démarrer.\n{s}", t.titre)),
            Etape::Erreur(l) if self.demandee => {
                let l: Vec<String> = l.iter().take(5).map(|f| format!("{}, ligne {} : {}", f.chemin, f.ligne, f.message)).collect();
                ui.paragraphe(&format!("Il ne compile pas.\n{}", l.join("\n")));
            }
            _ => ui.paragraphe(&match t.changees {
                0 => format!("Écrit dans « {} ». Rien n'a changé depuis la dernière fois.", t.module),
                n => format!("Écrit dans « {} ». {} à compiler.", t.module, compte(n, "pièce")),
            }),
        }
        if ui.bouton("Compiler") {
            self.demandee = self.noyau.compiler(&t.module);
        }
    }
}

impl Module for Traducteur {
    fn creer(noyau: Noyau, _etat: &Etat) -> Option<Traducteur> {
        noyau.minimum(300.0, 260.0);
        noyau.decouper("page interface");
        Some(Traducteur { noyau, traduit: None, message: String::new(), demandee: false, suivi: Arc::default(), fil: None })
    }

    fn sauver(&self, _etat: &mut Etat) {}

    fn dessiner(&mut self, s: &Surface) {
        let ui = s.interface();
        self.recevoir();
        if self.fil.is_some() {
            ui.paragraphe(&verrou(&self.suivi.dit).clone());
            return;
        }
        if !self.message.is_empty() {
            ui.paragraphe(&self.message);
        }
        self.resultat(&ui);
        ui.section("Traduire");
        let mut choix = None;
        if ui.ligne_icone("", "L'essai", "des calculs dont on connaît le résultat", false) {
            choix = Some(Source::Essai);
        }
        for p in disque::images() {
            let nom = p.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            if ui.ligne_icone("", &nom, "", false) {
                choix = Some(Source::Image(p));
            }
        }
        if let Some(c) = choix {
            self.lancer(c);
        }
    }
}

/// Le fil s'arrête avant que la mémoire ne soit rendue.
impl Drop for Traducteur {
    fn drop(&mut self) {
        self.suivi.arret.store(true, Relaxed);
        if let Some(f) = self.fil.take() {
            let _ = f.join();
        }
    }
}

module!(Traducteur);
