//! Un éditeur de texte : ouvrir, écrire, annuler, chercher et remplacer, enregistrer. Du code comme des notes, et un
//! module de Reflow se commence et se compile d'ici.
//!
//! Un fichier s'enregistre à côté, puis prend la place de l'ancien : une écriture coupée ne le
//! perd pas. Rien n'est écrasé ni abandonné sans question. Un texte pas encore enregistré reste
//! dans l'état : il revient quand Reflow se relance.
#[path = "../contrat.rs"]
mod contrat;
use contrat::*;
use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant, UNIX_EPOCH};

const RACINE: &str = "/storage/emulated/0";
/// Les raccourcis, s'ils existent.
const LIEUX: [(&str, &str); 4] = [("Tablette", ""), ("Téléchargements", "Download"), ("Documents", "Documents"), ("Modules de Reflow", "Reflow/modules")];
/// Ceux qui s'ouvrent avec les numéros de ligne et des lettres de même largeur.
const CODE: [&str; 24] = [
    "rs", "c", "h", "cpp", "hpp", "java", "kt", "py", "js", "ts", "css", "html", "xml", "svg", "json", "toml", "yaml", "yml", "ini", "sh", "glsl", "csv", "log", "lua",
];
/// Le plus gros fichier qu'on ouvre, et le plus long texte gardé dans l'état, en octets.
const MAXIMUM: u64 = 5_000_000;
const GARDE: usize = 500_000;
/// Ce qu'on peut annuler : combien de pas, et combien d'octets en tout.
const PAS: usize = 2000;
const POIDS: usize = 20_000_000;
/// Des frappes plus rapprochées s'annulent ensemble.
const ENSEMBLE: Duration = Duration::from_millis(1500);
const RECENTS: usize = 6;
/// Le dossier des modules, et de quoi en commencer un : le langage, le nom du fichier, son texte.
const MODULES: &str = "Reflow/modules";
const MODELES: [(&str, &str, &str); 3] =
    [("Rust", "module.rs", include_str!("modele.rs")), ("C", "module.c", include_str!("modele.c")), ("C++", "module.cpp", include_str!("modele.cpp"))];
/// Au-delà, en octets, ce qui est choisi dans le texte n'est plus un mot à chercher.
const LONG: usize = 200;
/// Dans le choix d'un fichier : combien de lignes à la fois, et à partir de combien on cherche.
const PAGE: usize = 200;
const BEAUCOUP: usize = 20;
/// En dp : plus large, toutes les actions ont leur icône dans la barre.
const LARGE: f32 = 420.0;

// ---- Les fichiers ----

fn nom_de(p: &Path) -> String {
    p.file_name().unwrap_or(p.as_os_str()).to_string_lossy().into_owned()
}

/// Avec son dossier : bien des modules ont un « module.rs ».
fn court(p: &Path) -> String {
    match p.parent().and_then(Path::file_name) {
        Some(d) if p.parent() != Some(Path::new(RACINE)) => format!("{}/{}", d.to_string_lossy(), nom_de(p)),
        _ => nom_de(p),
    }
}

fn expliquer(e: &io::Error) -> String {
    match e.kind() {
        ErrorKind::NotFound => "il n'existe plus".into(),
        ErrorKind::PermissionDenied => "Android refuse l'accès".into(),
        ErrorKind::StorageFull => "il n'y a plus de place".into(),
        _ => e.to_string(),
    }
}

/// Sa date, en nanosecondes ; 0 s'il n'existe pas.
fn date(p: &Path) -> u64 {
    fs::metadata(p).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos() as u64)
}

fn lire(p: &Path) -> Result<String, String> {
    let m = fs::metadata(p).map_err(|e| expliquer(&e))?;
    if m.len() > MAXIMUM {
        return Err(format!("il dépasse {} Mo", MAXIMUM / 1_000_000));
    }
    let o = fs::read(p).map_err(|e| expliquer(&e))?;
    if o.contains(&0) {
        return Err("ce n'est pas un fichier de texte".into());
    }
    String::from_utf8(o).map_err(|_| "ce n'est pas du texte en UTF-8".into())
}

fn ecrire(p: &Path, texte: &str) -> io::Result<()> {
    // Un nom à nous, qui n'existe pas encore
    let mut essais = (0..100).map(|i| p.with_file_name(format!(".{}.neuf{i}", nom_de(p))));
    let (neuf, mut f) = loop {
        let n = essais.next().ok_or(ErrorKind::AlreadyExists)?;
        match OpenOptions::new().write(true).create_new(true).open(&n) {
            Ok(f) => break (n, f),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    };
    let r = f.write_all(texte.as_bytes()).and_then(|_| f.sync_all()).and_then(|_| fs::rename(&neuf, p));
    if r.is_err() {
        let _ = fs::remove_file(&neuf);
    }
    r
}

/// La taille d'un texte et son empreinte (FNV-1a) : de quoi le reconnaître.
fn empreinte(t: &str) -> (usize, u64) {
    (t.len(), t.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ b as u64).wrapping_mul(0x0000_0100_0000_01B3)))
}

/// Un texte sur une seule ligne, entre guillemets : l'état n'en garde pas d'autres.
fn plier(t: &str) -> String {
    format!("\"{}\"", t.replace('\\', "\\\\").replace('\n', "\\n").replace('\r', "\\r"))
}

fn deplier(s: &str) -> String {
    let s = s.strip_prefix('"').and_then(|s| s.strip_suffix('"')).unwrap_or(s);
    let (mut r, mut c) = (String::with_capacity(s.len()), s.chars());
    while let Some(x) = c.next() {
        r.push(match x {
            '\\' => match c.next() {
                Some('n') => '\n',
                Some('r') => '\r',
                Some(y) => y,
                None => '\\',
            },
            x => x,
        });
    }
    r
}

/// Où est cette ligne et cette colonne, comptées à partir de 1 ; au plus loin la fin du texte.
fn position(t: &str, ligne: usize, colonne: usize) -> usize {
    let debut = if ligne < 2 { 0 } else { t.match_indices('\n').nth(ligne - 2).map_or(t.len(), |(i, _)| i + 1) };
    let l = t[debut..].split(['\n', '\r']).next().unwrap_or("");
    debut + l.char_indices().nth(colonne.saturating_sub(1)).map_or(l.len(), |(i, _)| i)
}

/// Le nom de dossier tiré d'un titre : « Été chaud » donne « ete-chaud ».
fn nom_dossier(titre: &str) -> String {
    let mut r = String::new();
    for c in titre.to_lowercase().chars() {
        match c {
            'a'..='z' | '0'..='9' | '_' => r.push(c),
            'à' | 'â' | 'ä' | 'á' | 'ã' | 'å' => r.push('a'),
            'é' | 'è' | 'ê' | 'ë' => r.push('e'),
            'î' | 'ï' | 'í' | 'ì' => r.push('i'),
            'ô' | 'ö' | 'ó' | 'ò' | 'õ' => r.push('o'),
            'ù' | 'û' | 'ü' | 'ú' => r.push('u'),
            'ÿ' | 'ý' => r.push('y'),
            'ç' => r.push('c'),
            'ñ' => r.push('n'),
            'œ' => r.push_str("oe"),
            'æ' => r.push_str("ae"),
            _ if r.is_empty() || r.ends_with('-') => {}
            _ => r.push('-'),
        }
    }
    r.truncate(40);
    r.trim_matches('-').into()
}

/// Où est ce mot, du début à la fin du texte. `exact` : avec les mêmes majuscules.
fn occurrences(t: &str, mot: &str, exact: bool) -> Vec<(usize, usize)> {
    if mot.is_empty() {
        return Vec::new();
    }
    if exact {
        return t.match_indices(mot).map(|(i, m)| (i, i + m.len())).collect();
    }
    let cible: Vec<char> = mot.chars().flat_map(char::to_lowercase).collect();
    let (mut r, mut libre) = (Vec::new(), 0);
    for (i, _) in t.char_indices() {
        if i < libre {
            continue;
        }
        // Une minuscule peut compter plus de lettres que sa majuscule : on avance dans les deux
        let (mut n, mut fin) = (0, i);
        for c in t[i..].chars() {
            let bon = c.to_lowercase().all(|c| {
                n += 1;
                cible.get(n - 1) == Some(&c)
            });
            if !bon {
                break;
            }
            fin += c.len_utf8();
            if n == cible.len() {
                r.push((i, fin));
                libre = fin;
                break;
            }
        }
    }
    r
}

// ---- Annuler et rétablir ----

/// Un changement : à cet endroit, `ote` a laissé la place à `mis`.
struct Pas {
    ou: usize,
    ote: String,
    mis: String,
}

impl Pas {
    /// Ce qui distingue deux textes, en un seul morceau.
    fn entre(avant: &str, apres: &str) -> Pas {
        let (a, b) = (avant.as_bytes(), apres.as_bytes());
        let mut d = a.iter().zip(b).take_while(|(x, y)| x == y).count();
        while !avant.is_char_boundary(d) || !apres.is_char_boundary(d) {
            d -= 1;
        }
        let mut f = a[d..].iter().rev().zip(b[d..].iter().rev()).take_while(|(x, y)| x == y).count();
        while !avant.is_char_boundary(a.len() - f) || !apres.is_char_boundary(b.len() - f) {
            f -= 1;
        }
        Pas { ou: d, ote: avant[d..a.len() - f].into(), mis: apres[d..b.len() - f].into() }
    }

    /// Ajoute à ce pas celui qui le suit, si c'est la même frappe qui continue.
    fn joindre(&mut self, p: &Pas) -> bool {
        if p.ote.is_empty() && self.ote.is_empty() && p.ou == self.ou + self.mis.len() && !self.mis.ends_with('\n') {
            self.mis += &p.mis;
        } else if p.mis.is_empty() && self.mis.is_empty() && p.ou + p.ote.len() == self.ou {
            self.ou = p.ou;
            self.ote.insert_str(0, &p.ote);
        } else {
            return false;
        }
        true
    }

    fn poids(&self) -> usize {
        self.ote.len() + self.mis.len()
    }
}

// ---- La fenêtre ----

/// Le fichier de chaque fenêtre de l'éditeur, sous son numéro : le même ne s'ouvre pas deux fois.
static OUVERTS: Mutex<Vec<(usize, PathBuf)>> = Mutex::new(Vec::new());
static SUIVANT: AtomicUsize = AtomicUsize::new(0);

fn ouverts() -> MutexGuard<'static, Vec<(usize, PathBuf)>> {
    OUVERTS.lock().unwrap_or_else(|p| p.into_inner())
}

#[derive(Clone, Copy, PartialEq)]
enum Vue {
    Texte,
    Ouvrir,
    Sous,
    Module,
}

#[derive(Clone, Copy, PartialEq)]
enum Bande {
    Fermee,
    Chercher,
    Remplacer,
}

/// Ce qui attend une réponse.
#[derive(Clone)]
enum Attente {
    /// Abandonner les changements, puis commencer un texte neuf ou ouvrir ce fichier.
    Neuf,
    Ouvrir(PathBuf),
    /// Écraser ce fichier.
    Ecraser(PathBuf),
    /// Commencer le module que dit la page.
    Module,
}

#[derive(Clone, Copy)]
enum Action {
    Neuf,
    Module,
    Ouvrir,
    Enregistrer,
    Sous,
    Compiler,
    Recent(usize),
}

struct Editeur {
    noyau: Noyau,
    /// Son numéro dans `OUVERTS`.
    moi: usize,
    texte: String,
    /// Le texte tel qu'il était à la dernière image : ce qui en diffère peut s'annuler.
    avant: String,
    fichier: Option<PathBuf>,
    /// Sa date quand il a été lu ou enregistré, et l'empreinte de ce qu'il contenait.
    lu: u64,
    sauve: (usize, u64),
    modifie: bool,
    passe: Vec<Pas>,
    futur: Vec<Pas>,
    derniere: Option<Instant>,
    numeros: bool,
    code: bool,
    /// Change à chaque fichier ouvert : le nouveau se montre depuis son début.
    numero: usize,
    message: String,
    attente: Option<(Attente, String, &'static str)>,
    posee: bool,
    vue: Vue,
    recents: Vec<PathBuf>,
    // La compilation
    /// Le module auquel appartient le fichier, et où en est sa compilation.
    module: Option<String>,
    compilation: Compilation,
    /// Pour chacune de ses erreurs : est-elle dans ce fichier ? Puis celle que l'on montre.
    ici: Vec<bool>,
    faute: usize,
    /// Compiler dès que le fichier est enregistré ; puis attendre le numéro de cette compilation.
    compile_apres: bool,
    demande: bool,
    /// La dernière demandée d'ici, et la dernière dont on a fermé le résultat.
    mien: u32,
    ferme: u32,
    /// Ce qu'il faut choisir dans le texte, à la prochaine image.
    vise: Option<(usize, usize)>,
    // Chercher et remplacer
    bande: Bande,
    mot: String,
    par: String,
    trouves: Vec<(usize, usize)>,
    /// Ce qui est choisi dans le texte, et ce qu'on en voit.
    endroit: Endroit,
    /// Combien viennent d'être remplacés d'un coup.
    remplaces: Option<usize>,
    // Le choix d'un fichier
    lieux: Vec<(&'static str, PathBuf)>,
    dossier: PathBuf,
    entrees: Vec<(String, bool)>,
    filtre: String,
    montrees: usize,
    nom: String,
    // Un nouveau module
    titre: String,
    langage: usize,
    /// Chaque dossier visité a sa surface, et y garde son défilement.
    surfaces: HashMap<PathBuf, usize>,
    arbre: String,
}

impl Editeur {
    fn disposer(&mut self) {
        let corps = if self.vue == Vue::Texte {
            let bande = match (self.bande, self.hauteur_compilation()) {
                (Bande::Chercher, _) => "recherche interface 64dp, ".into(),
                (Bande::Remplacer, _) => "recherche interface 108dp, ".into(),
                (_, 0) => String::new(),
                (_, h) => format!("compilation interface {h}dp, "),
            };
            format!("{}{bande}texte{} interface 1", if self.message.is_empty() { "" } else { "message interface 64dp, " }, self.numero)
        } else if self.vue == Vue::Module {
            "module interface 1".into()
        } else {
            let n = self.surfaces.len();
            format!("choix{} interface 1", self.surfaces.entry(self.dossier.clone()).or_insert(n))
        };
        let arbre = format!("lignes(barre interface 64dp, {corps})");
        if arbre != self.arbre {
            self.noyau.decouper(&arbre);
            self.arbre = arbre;
        }
    }

    fn dire(&mut self, message: String) {
        self.message = message;
        self.disposer();
    }

    /// La ligne d'état, le fichier que l'on montre, et si fermer la fenêtre perdrait quelque chose.
    fn etat(&self) {
        let mut o = ouverts();
        o.retain(|x| x.0 != self.moi);
        o.extend(self.fichier.clone().map(|p| (self.moi, p)));
        drop(o);
        self.noyau.fichier_montre(&self.fichier.as_deref().map_or(String::new(), |p| p.display().to_string()));
        let nom = self.fichier.as_deref().map_or("Sans nom".into(), court);
        let s = |n: usize| if n > 1 { "s" } else { "" };
        let compte = self.compte();
        let modifie = if self.modifie { " · modifié" } else { "" };
        // Le compte d'abord : une fenêtre étroite coupe la fin
        self.noyau.ligne(&if compte.is_empty() {
            let n = self.texte.bytes().filter(|b| *b == b'\n').count() + 1;
            format!("{nom}{modifie} · {n} ligne{}", s(n))
        } else {
            format!("{compte} · {nom}{modifie}")
        });
        self.noyau.non_enregistre(self.modifie);
    }

    fn retenir(&self) {
        let (d, r) = (self.dossier.display().to_string(), self.recents.clone());
        self.noyau.retenir(|e| {
            e.ecrire("dossier", d);
            r.iter().enumerate().for_each(|(i, p)| e.ecrire(&format!("recent{i}"), p.display()));
        });
    }

    // ---- Le texte ----

    /// Le texte vient de changer : retient de quoi revenir en arrière.
    fn noter(&mut self) {
        let p = Pas::entre(&self.avant, &self.texte);
        if p.poids() == 0 {
            return;
        }
        let suite = self.derniere.is_some_and(|t| t.elapsed() < ENSEMBLE);
        if !(suite && self.passe.last_mut().is_some_and(|d| d.joindre(&p))) {
            self.passe.push(p);
        }
        self.futur.clear();
        let mut poids: usize = self.passe.iter().map(Pas::poids).sum();
        while self.passe.len() > PAS || (poids > POIDS && self.passe.len() > 1) {
            poids -= self.passe.remove(0).poids();
        }
        self.derniere = Some(Instant::now());
        self.suivre();
    }

    fn suivre(&mut self) {
        if self.bande != Bande::Fermee {
            self.trouves = occurrences(&self.texte, &self.mot, self.bande == Bande::Remplacer);
        }
        self.remplaces = None;
        self.avant.clone_from(&self.texte);
        self.modifie = empreinte(&self.texte) != self.sauve;
        self.etat();
    }

    fn revenir(&mut self, avance: bool) {
        let Some(p) = (if avance { &mut self.futur } else { &mut self.passe }).pop() else { return };
        let (ote, mis) = if avance { (&p.ote, &p.mis) } else { (&p.mis, &p.ote) };
        self.texte.replace_range(p.ou..p.ou + ote.len(), mis);
        let (debut, fin) = (p.ou, p.ou + mis.len());
        (if avance { &mut self.passe } else { &mut self.futur }).push(p);
        self.derniere = None;
        self.suivre();
        // Ce qui était choisi n'est plus au même endroit
        let t = self.trouves.get(self.trouves.partition_point(|t| t.1 < debut)).filter(|t| self.bande != Bande::Fermee && t.0 <= fin).copied();
        self.vise = Some(t.unwrap_or((fin, fin)));
    }

    /// Met un autre texte à la place, sans retour possible.
    fn remplacer(&mut self, texte: String, fichier: Option<PathBuf>) {
        self.sauve = empreinte(&texte);
        self.lu = fichier.as_deref().map_or(0, date);
        let code = fichier.as_deref().and_then(Path::extension).is_some_and(|e| CODE.contains(&e.to_string_lossy().to_lowercase().as_str()));
        (self.code, self.numeros) = (code, code);
        (self.texte, self.fichier) = (texte, fichier);
        (self.passe, self.futur, self.derniere) = (Vec::new(), Vec::new(), None);
        self.numero += 1;
        self.endroit = Endroit::default();
        self.vue = Vue::Texte;
        self.reconnaitre();
        self.suivre();
        self.dire(String::new());
    }

    // ---- Chercher et remplacer ----

    /// Ouvre cette bande, ou la ferme. Remplacer respecte les majuscules, chercher les ignore.
    /// Un mot choisi dans le texte devient celui qu'on cherche.
    fn montrer_bande(&mut self, b: Bande) {
        if b != Bande::Fermee && (self.bande == Bande::Fermee || self.mot.is_empty()) {
            let choisi = self.texte.get(self.endroit.debut..self.endroit.fin).unwrap_or("");
            if choisi.len() <= LONG && !choisi.contains(['\n', '\r']) {
                self.mot = choisi.into();
            }
        }
        self.bande = b;
        if b == Bande::Fermee {
            self.mot.clear();
            self.par.clear();
        }
        self.chercher();
        self.disposer();
    }

    fn chercher(&mut self) {
        self.trouves = occurrences(&self.texte, &self.mot, self.bande == Bande::Remplacer);
        self.remplaces = None;
        self.etat();
    }

    /// Le rang, parmi ceux qu'on a trouvés, de celui qui est choisi dans le texte.
    fn rang(&self) -> Option<usize> {
        self.trouves.binary_search(&(self.endroit.debut, self.endroit.fin)).ok()
    }

    /// Où en est la recherche ; vide, il n'y en a pas.
    fn compte(&self) -> String {
        let s = |n: usize| if n > 1 { "s" } else { "" };
        match (self.trouves.len(), self.rang(), self.remplaces) {
            (.., Some(n)) => format!("{n} remplacé{}", s(n)),
            _ if self.bande == Bande::Fermee || self.mot.is_empty() => String::new(),
            (0, ..) => "aucun trouvé".into(),
            (n, Some(i), _) => format!("{} sur {n}", i + 1),
            (n, ..) => format!("{n} trouvé{}", s(n)),
        }
    }

    /// D'où part la recherche : de ce qui est choisi, du curseur, ou, s'il n'est plus à l'écran,
    /// de ce qu'on y voit.
    fn depart(&self) -> usize {
        let e = self.endroit;
        if self.rang().is_some() || (e.haut..=e.bas).contains(&e.debut) { e.debut } else { e.haut }
    }

    /// Choisit celui-ci dans le texte, et l'amène à l'écran.
    fn montrer(&mut self, t: Option<(usize, usize)>) {
        self.remplaces = None;
        self.vise = t.or(self.vise);
        self.etat();
    }

    /// Le premier à partir d'ici, ou le premier de tous.
    fn a_partir(&self, ou: usize) -> Option<(usize, usize)> {
        self.trouves.get(self.trouves.partition_point(|t| t.0 < ou)).or(self.trouves.first()).copied()
    }

    fn precedent(&self) -> Option<(usize, usize)> {
        let n = self.trouves.partition_point(|t| t.0 < self.depart());
        self.trouves[..n].last().or(self.trouves.last()).copied()
    }

    /// Change celui qui est choisi, puis va au suivant ; si aucun ne l'est, en montre un.
    fn remplacer_un(&mut self) {
        let Some((d, f)) = self.rang().map(|i| self.trouves[i]) else {
            return self.montrer(self.a_partir(self.depart()));
        };
        self.texte.replace_range(d..f, &self.par);
        self.a_part();
        self.montrer(self.a_partir(d + self.par.len()));
    }

    fn remplacer_tout(&mut self) {
        let n = self.trouves.len();
        if n == 0 {
            return;
        }
        let (mut t, mut ou) = (String::with_capacity(self.texte.len()), 0);
        // Le curseur va à celui qui était choisi, sinon au prochain
        let (mut ici, depart) = (None, self.depart());
        let mut passe = false;
        for (d, f) in &self.trouves {
            t += &self.texte[ou..*d];
            t += &self.par;
            ou = *f;
            if ici.is_none() || (*d >= depart && !passe) {
                passe = *d >= depart;
                ici = Some((t.len(), t.len()));
            }
        }
        t += &self.texte[ou..];
        self.texte = t;
        self.a_part();
        (self.remplaces, self.vise) = (Some(n), ici);
        self.etat();
    }

    /// Ce changement s'annule seul, sans la frappe d'avant ni celle d'après.
    fn a_part(&mut self) {
        self.derniere = None;
        self.noter();
        self.derniere = None;
    }

    fn montrer_recherche(&mut self, ui: Interface, largeur: f32) {
        let exact = self.bande == Bande::Remplacer;
        // En plein écran, la ligne du bas de la fenêtre ne se voit pas
        let plein = self.noyau.vue() == contrat::Vue::PleinEcran;
        ui.rangee(if plein { &[3.0, 1.4, 1.0, 1.0, 1.0] } else { &[3.0, 1.0, 1.0, 1.0] });
        let champ = ui.champ("Chercher", &mut self.mot);
        if plein {
            let c = self.compte();
            ui.paragraphe(if c.is_empty() { " " } else { &c });
        }
        let (avant, apres, fermer) = (ui.bouton_icone("precedent", ""), ui.bouton_icone("suivant", ""), ui.bouton_icone("fermer", ""));
        let (mut un, mut tout) = (false, false);
        if exact {
            ui.rangee(if largeur > LARGE { &[3.0, 1.8, 1.2] } else { &[2.0, 2.0, 1.2] });
            ui.champ("Par", &mut self.par);
            (un, tout) = (ui.bouton("Remplacer"), ui.bouton("Tout"));
        }
        if champ != Champ::Rien {
            self.chercher();
        }
        if fermer {
            self.montrer_bande(Bande::Fermee);
        } else if champ == Champ::Valide {
            self.montrer(self.a_partir(self.depart()));
        } else if avant {
            self.montrer(self.precedent());
        } else if apres {
            self.montrer(self.a_partir(self.depart() + self.rang().is_some() as usize));
        } else if un {
            self.remplacer_un();
        } else if tout {
            self.remplacer_tout();
        }
    }

    // ---- Le fichier ----

    fn recent(&mut self, p: &Path) {
        self.recents.retain(|r| r != p);
        self.recents.insert(0, p.to_path_buf());
        self.recents.truncate(RECENTS);
        if let Some(d) = p.parent() {
            self.dossier = d.to_path_buf();
        }
        self.retenir();
    }

    fn ouvrir(&mut self, p: PathBuf) {
        match lire(&p) {
            Ok(t) => {
                self.recent(&p);
                self.remplacer(t, Some(p));
            }
            Err(e) => {
                self.recents.retain(|r| *r != p);
                self.dire(format!("« {} » ne s'ouvre pas : {e}.", nom_de(&p)));
            }
        }
    }

    /// Un autre module demande d'ouvrir ce fichier.
    fn recevoir(&mut self, p: PathBuf) {
        self.vue = Vue::Texte;
        self.dire(String::new());
        if self.fichier.as_ref() != Some(&p) {
            self.demander(Attente::Ouvrir(p));
        }
    }

    /// Une autre fenêtre de l'éditeur a déjà ce fichier : la montrer plutôt que l'ouvrir ici.
    fn ailleurs(&mut self, p: &Path) -> bool {
        let deja = ouverts().iter().any(|x| x.0 != self.moi && x.1 == p);
        if !deja || !self.noyau.ouvrir(&p.display().to_string(), Self::NOM) {
            return false;
        }
        self.vue = Vue::Texte;
        self.dire(String::new());
        true
    }

    fn enregistrer(&mut self, p: PathBuf) {
        match ecrire(&p, &self.texte) {
            Ok(()) => {
                (self.lu, self.sauve) = (date(&p), empreinte(&self.texte));
                self.recent(&p);
                self.fichier = Some(p);
                self.vue = Vue::Texte;
                // Ce qui suit s'annulera à part
                self.derniere = None;
                self.reconnaitre();
                self.suivre();
                self.dire(String::new());
                if self.compile_apres {
                    self.compiler();
                }
            }
            Err(e) => self.dire(format!("« {} » n'est pas enregistré : {}.", nom_de(&p), expliquer(&e))),
        }
    }

    /// Une autre application, ou une copie, a pu changer le fichier.
    fn surveiller(&mut self) {
        let Some(p) = self.fichier.clone().filter(|_| !self.modifie) else { return };
        let d = date(&p);
        if d == self.lu || d == 0 {
            return;
        }
        self.lu = d;
        if let Ok(t) = lire(&p) {
            self.sauve = empreinte(&t);
            if t != self.texte {
                // Comme une frappe : l'ancien texte peut revenir
                self.texte = t;
                self.derniere = None;
                self.noter();
                self.dire("Le fichier a changé ailleurs : le voici à jour.".into());
            }
        }
    }

    // ---- La compilation ----

    /// Le fichier n'est plus le même : de quel module est-il ?
    fn reconnaitre(&mut self) {
        self.module = self.fichier.as_deref().and_then(|p| self.noyau.module_de(&p.display().to_string()));
        (self.compilation, self.demande, self.vise) = (Compilation::default(), false, None);
    }

    fn compiler(&mut self) {
        self.compile_apres = false;
        let Some(m) = self.module.clone() else { return };
        self.demande = self.noyau.compiler(&m);
        if !self.demande {
            self.dire(format!("Le module « {m} » n'existe plus."));
        }
    }

    fn suivre_compilation(&mut self) {
        let c = self.module.as_deref().map_or_else(Compilation::default, |m| self.noyau.compilation(m));
        if c == self.compilation {
            return;
        }
        if self.demande && c.etape == Etape::EnCours {
            (self.mien, self.demande) = (c.passage, false);
        }
        self.ici.clear();
        if let Etape::Erreur(f) = &c.etape {
            let moi = self.fichier.as_deref().and_then(|p| fs::canonicalize(p).ok());
            self.ici.extend(f.iter().map(|f| moi.as_deref() == Some(Path::new(&f.chemin))));
        }
        self.faute = self.ici.iter().position(|i| *i).unwrap_or(0);
        self.compilation = c;
        self.disposer();
    }

    /// La hauteur de ce qui en est dit, en dp ; 0 s'il n'y a rien à dire.
    fn hauteur_compilation(&self) -> u32 {
        let c = &self.compilation;
        match &c.etape {
            Etape::EnCours => 64,
            Etape::Compile(_) if c.passage == self.mien && c.passage != self.ferme => 64,
            Etape::Erreur(f) if c.passage != self.ferme && f.len() == 1 && f[0].chemin.is_empty() => 90,
            Etape::Erreur(f) if c.passage != self.ferme && !f.is_empty() => 132,
            _ => 0,
        }
    }

    fn montrer_compilation(&mut self, ui: Interface) {
        let (fautes, dit) = match &self.compilation.etape {
            Etape::Rien => return,
            Etape::EnCours => return ui.paragraphe("Compilation…"),
            Etape::Compile(t) => (&[] as &[Faute], t.clone()),
            Etape::Erreur(f) => (&f[..], String::new()),
        };
        let Some(f) = fautes.get(self.faute).cloned() else {
            ui.rangee(&[5.0, 1.0]);
            ui.paragraphe(&dit);
            if ui.bouton_icone("fermer", "") {
                self.ranger();
            }
            return;
        };
        let (n, ici) = (fautes.len(), self.ici.get(self.faute) == Some(&true));
        let rang = if n > 1 { format!("Erreur {} sur {n}", self.faute + 1) } else { "Erreur".into() };
        let lieu = match f.chemin.as_str() {
            "" => String::new(),
            _ if ici => format!(", ligne {}", f.ligne),
            p => format!(", {} ligne {}", court(Path::new(p)), f.ligne),
        };
        let texte = format!("{rang}{lieu} : {}", f.message);
        // Les boutons d'abord : un long message se lit en défilant
        let (va, suite) = (!f.chemin.is_empty(), n > 1);
        if !va && !suite {
            ui.rangee(&[5.0, 1.0]);
            ui.paragraphe(&texte);
        } else {
            ui.rangee(if va && suite { &[2.0, 2.0, 1.0] } else { &[4.0, 1.0] });
        }
        if va && ui.bouton(if ici { "Y aller" } else { "Ouvrir le fichier" }) {
            if ici {
                self.viser();
            } else {
                self.noyau.ouvrir(&f.chemin, Self::NOM);
            }
        }
        if suite && ui.bouton("Erreur suivante") {
            self.faute = (self.faute + 1) % n;
            self.viser();
        }
        if ui.bouton_icone("fermer", "") {
            self.ranger();
        }
        if va || suite {
            ui.paragraphe(&texte);
        }
    }

    /// Met le curseur sur l'erreur, si elle est dans ce fichier.
    fn viser(&mut self) {
        if let Etape::Erreur(f) = &self.compilation.etape {
            self.vise = f.get(self.faute).filter(|_| self.ici.get(self.faute) == Some(&true)).map(|f| position(&self.texte, f.ligne, f.colonne)).map(|p| (p, p));
        }
    }

    fn ranger(&mut self) {
        self.ferme = self.compilation.passage;
        self.disposer();
    }

    // ---- Les questions ----

    fn demander(&mut self, a: Attente) {
        if matches!(&a, Attente::Ouvrir(p) if self.ailleurs(p)) {
            return;
        }
        let question = match &a {
            Attente::Neuf | Attente::Ouvrir(_) | Attente::Module if self.modifie => {
                let nom = self.fichier.as_deref().map_or("Ce texte".into(), |p| format!("« {} »", nom_de(p)));
                Some((format!("{nom} n'est pas enregistré. Abandonner ses changements ?"), "Abandonner"))
            }
            Attente::Ecraser(p) if self.fichier.as_ref() == Some(p) => {
                let d = date(p);
                (d != self.lu && d != 0).then(|| (format!("« {} » a changé depuis que vous l'avez ouvert. L'écraser avec votre texte ?", nom_de(p)), "Écraser"))
            }
            Attente::Ecraser(p) => p.exists().then(|| (format!("« {} » existe déjà. Le remplacer ?", nom_de(p)), "Remplacer")),
            _ => None,
        };
        match question {
            Some((q, oui)) => (self.attente, self.posee) = (Some((a, q, oui)), true),
            None => self.faire(a),
        }
    }

    fn faire(&mut self, a: Attente) {
        match a {
            Attente::Neuf => self.remplacer(String::new(), None),
            Attente::Ouvrir(p) => self.ouvrir(p),
            Attente::Ecraser(p) => self.enregistrer(p),
            Attente::Module => self.commencer(),
        }
    }

    fn agir(&mut self, a: Action) {
        self.message.clear();
        self.compile_apres = false;
        match a {
            Action::Neuf => self.demander(Attente::Neuf),
            Action::Module => {
                self.vue = Vue::Module;
                self.titre.clear();
            }
            Action::Ouvrir => self.choisir(Vue::Ouvrir),
            Action::Enregistrer => match self.fichier.clone() {
                Some(p) => self.demander(Attente::Ecraser(p)),
                None => self.choisir(Vue::Sous),
            },
            Action::Sous => self.choisir(Vue::Sous),
            Action::Compiler => {
                let Some(p) = self.fichier.clone() else { return };
                // Son résultat prend la place de la recherche
                if self.bande != Bande::Fermee {
                    self.montrer_bande(Bande::Fermee);
                }
                if self.modifie || !p.exists() {
                    self.compile_apres = true;
                    self.demander(Attente::Ecraser(p));
                } else {
                    self.compiler();
                }
            }
            Action::Recent(i) => {
                if let Some(p) = self.recents.get(i).cloned() {
                    self.demander(Attente::Ouvrir(p));
                }
            }
        }
        self.disposer();
    }

    // ---- Un nouveau module ----

    /// Écrit le module, l'ouvre ici et le compile. Ne touche jamais à un dossier qui existe.
    fn commencer(&mut self) {
        let (nom, titre) = (nom_dossier(&self.titre), self.titre.trim().replace(char::is_control, " "));
        let (_, fichier, modele) = MODELES[self.langage.min(MODELES.len() - 1)];
        let d = Path::new(RACINE).join(MODULES).join(&nom);
        let p = d.join(fichier);
        // Le titre est écrit entre guillemets
        let titre = titre.replace('\\', r"\\").replace('"', "\\\"");
        if let Err(e) = fs::create_dir(&d) {
            self.message = if d.exists() { format!("« {nom} » existe déjà.") } else { format!("Le dossier « {nom} » ne se crée pas : {}.", expliquer(&e)) };
            return;
        }
        if let Err(e) = ecrire(&p, &modele.replace("LE_DOSSIER", &nom).replace("LE_TITRE", &titre)) {
            let _ = fs::remove_dir(&d);
            self.message = format!("Le module ne s'écrit pas : {}.", expliquer(&e));
            return;
        }
        self.ouvrir(p);
        self.compiler();
    }

    fn page_module(&mut self, ui: Interface) {
        if ui.champ("Nom du module", &mut self.titre) != Champ::Rien {
            self.message.clear();
        }
        ui.onglets(&MODELES.map(|m| m.0), &mut self.langage);
        let nom = nom_dossier(&self.titre);
        let pris = !nom.is_empty() && Path::new(RACINE).join(MODULES).join(&nom).exists();
        ui.paragraphe(&match (&self.message, nom.is_empty()) {
            (m, _) if !m.is_empty() => m.clone(),
            (_, true) => format!("Il aura son dossier dans {MODULES}, à son nom."),
            _ if pris => format!("{MODULES}/{nom} existe déjà : choisissez un autre nom."),
            _ => format!("Dossier : {MODULES}/{nom}"),
        });
        if ui.bouton("Créer") && !nom.is_empty() && !pris {
            self.demander(Attente::Module);
        }
    }

    // ---- Choisir un fichier ----

    fn choisir(&mut self, vue: Vue) {
        self.vue = vue;
        self.nom = self.fichier.as_deref().map_or("sans nom.txt".into(), nom_de);
        let d = self.dossier.clone();
        self.aller(d);
    }

    fn aller(&mut self, p: PathBuf) {
        self.dossier = p;
        while !self.dossier.is_dir() && self.dossier.pop() {}
        self.filtre.clear();
        self.montrees = PAGE;
        self.entrees.clear();
        self.message.clear();
        match fs::read_dir(&self.dossier) {
            Err(e) => self.message = format!("Ce dossier ne s'ouvre pas : {}.", expliquer(&e)),
            Ok(l) => {
                let noms = l.flatten().map(|e| (e.file_name().to_string_lossy().into_owned(), e.file_type().is_ok_and(|t| t.is_dir())));
                self.entrees.extend(noms.filter(|e| !e.0.starts_with('.')));
            }
        }
        self.entrees.sort_by_cached_key(|e| (!e.1, e.0.to_lowercase()));
        self.disposer();
    }

    // ---- Ce que montre chaque surface ----

    fn barre(&mut self, ui: Interface, largeur: f32) {
        if let Some((_, q, oui)) = &self.attente {
            let oui = ui.confirmer(q, oui, &mut self.posee);
            if !self.posee {
                if let Some((a, ..)) = self.attente.take().filter(|_| oui) {
                    self.faire(a);
                }
            }
        }
        if self.vue != Vue::Texte {
            return self.barre_choix(ui);
        }
        // Ce qui n'a pas sa place dans la barre est dans les menus
        let (large, module) = (largeur > LARGE, self.module.is_some());
        let ligne = |icone: &str, nom: &str, a| (icone.to_string(), nom.to_string(), a);
        let mut actions = vec![ligne("plus", "Nouveau", Action::Neuf), ligne("modules", "Nouveau module", Action::Module), ligne("dossier", "Ouvrir", Action::Ouvrir), ligne("enregistrer", "Enregistrer sous", Action::Sous)];
        if module && !large {
            actions.push(ligne("compiler", "Compiler", Action::Compiler));
        }
        actions.extend(self.recents.iter().enumerate().filter(|(_, p)| self.fichier.as_ref() != Some(*p)).map(|(i, p)| (self.noyau.icone_de(&p.display().to_string(), false), court(p), Action::Recent(i))));
        let noms: Vec<(&str, &str)> = actions.iter().map(|a| (a.0.as_str(), a.1.as_str())).collect();
        // En plein écran, c'est l'icône d'Enregistrer qui dit si le texte a changé
        let plein = self.noyau.vue() == contrat::Vue::PleinEcran;
        let parts = [1.9, 1.9, 1.0, 1.0, 1.0, if plein && large { 1.9 } else { 1.0 }, 1.0];
        ui.rangee(&parts[..if large { 6 + module as usize } else { 4 }]);
        let fichier = ui.menu_icones("Fichier", &noms);
        let oui = |b: bool| if b { "oui" } else { "non" };
        let (n, c) = (format!("Numéros de ligne : {}", oui(self.numeros)), format!("Lettres de même largeur : {}", oui(self.code)));
        let plus = [("retablir", "Rétablir"), ("chercher", "Chercher"), ("", "Remplacer"), ("", n.as_str()), ("", c.as_str())];
        let passes = if large { 2 } else { 0 };
        // Dans une grande fenêtre, il n'y reste que des lignes sans icône
        let plus = if large { ui.menu_actions("Plus", &plus[passes..].iter().map(|p| p.1).collect::<Vec<_>>()) } else { ui.menu_icones("Plus", &plus) };
        let plus = plus.map(|i| i + passes);
        let annuler = ui.bouton_icone("annuler", "");
        let retablir = large && ui.bouton_icone("retablir", "");
        let chercher = large && ui.bouton_icone("chercher", "");
        let enregistrer = ui.bouton_icone("enregistrer", if plein && large && self.modifie { "modifié" } else { "" });
        let compiler = large && module && ui.bouton_icone("compiler", "");
        match plus {
            Some(0) => self.revenir(true),
            Some(1) => self.montrer_bande(Bande::Chercher),
            Some(2) => self.montrer_bande(Bande::Remplacer),
            Some(3) => self.numeros = !self.numeros,
            Some(_) => self.code = !self.code,
            None => {}
        }
        if annuler {
            self.revenir(false);
        }
        if retablir {
            self.revenir(true);
        }
        if chercher {
            self.montrer_bande(if self.bande == Bande::Chercher { Bande::Fermee } else { Bande::Chercher });
        }
        if enregistrer {
            self.agir(Action::Enregistrer);
        }
        if compiler {
            self.agir(Action::Compiler);
        }
        if let Some(i) = fichier {
            self.agir(actions[i].2);
        }
    }

    fn barre_choix(&mut self, ui: Interface) {
        if self.vue == Vue::Module {
            ui.rangee(&[4.5, 1.0]);
            ui.paragraphe("Nouveau module");
            if ui.bouton_icone("fermer", "") {
                self.vue = Vue::Texte;
                self.dire(String::new());
            }
            return;
        }
        ui.rangee(&[1.0, 3.5, 1.0]);
        let haut = ui.bouton_icone("haut", "");
        let ici = nom_de(&self.dossier);
        let mut noms: Vec<&str> = self.lieux.iter().map(|l| l.0).collect();
        let mut i = self.lieux.iter().position(|l| l.1 == self.dossier).unwrap_or(noms.len());
        if i == noms.len() {
            noms.push(&ici);
        }
        let lieu = ui.menu("Dossier", &noms, &mut i).then(|| self.lieux.get(i).map(|l| l.1.clone())).flatten();
        if ui.bouton_icone("fermer", "") {
            self.vue = Vue::Texte;
            self.dire(String::new());
        } else if let Some(p) = lieu {
            self.aller(p);
        } else if haut && self.dossier != Path::new(RACINE) {
            let mut p = self.dossier.clone();
            p.pop();
            self.aller(p);
        }
    }

    fn choix(&mut self, ui: Interface) {
        if self.vue == Vue::Sous {
            ui.rangee(&[2.5, 1.0]);
            let entree = ui.champ("Nom du fichier", &mut self.nom) == Champ::Valide;
            if ui.bouton("Enregistrer") || entree {
                let nom = self.nom.trim();
                if nom.is_empty() || nom.contains('/') || nom == "." || nom == ".." || nom.len() > 240 {
                    self.message = "Ce nom ne convient pas : ni vide, ni barre oblique.".into();
                } else if self.dossier.join(nom).is_dir() {
                    self.message = "Un dossier porte déjà ce nom.".into();
                } else {
                    self.message.clear();
                    return self.demander(Attente::Ecraser(self.dossier.join(nom)));
                }
            }
        }
        if !self.message.is_empty() {
            ui.paragraphe(&self.message);
        }
        if self.entrees.len() > BEAUCOUP {
            ui.champ("Chercher dans ce dossier", &mut self.filtre);
        }
        let cherche = self.filtre.trim().to_lowercase();
        let garde = |e: &&(String, bool)| cherche.is_empty() || e.0.to_lowercase().contains(&cherche);
        let (mut touche, mut vues, mut genre) = (None, 0, None);
        for e in self.entrees.iter().filter(garde).take(self.montrees) {
            if genre != Some(e.1) {
                genre = Some(e.1);
                ui.section(if e.1 { "Dossiers" } else { "Fichiers" });
            }
            if ui.ligne(&e.0, false) {
                touche = Some(e.clone());
            }
            vues += 1;
        }
        if vues == 0 {
            ui.paragraphe(if cherche.is_empty() { "Ce dossier est vide." } else { "Rien de ce nom ici." });
        }
        if self.entrees.iter().filter(garde).count() > vues && ui.bouton("Montrer la suite") {
            self.montrees += PAGE;
        }
        match touche {
            Some((nom, true)) => self.aller(self.dossier.join(nom)),
            Some((nom, false)) if self.vue == Vue::Sous => self.nom = nom,
            Some((nom, false)) => self.demander(Attente::Ouvrir(self.dossier.join(nom))),
            None => {}
        }
    }
}

impl Module for Editeur {
    const NOM: &'static str = "editeur";
    const TITRE: &'static str = "Éditeur";
    const VERSION: &'static str = "6";
    // Ce qui n'est pas du texte se voit en le lisant
    const OUVRE: &'static str = "*";

    fn creer(noyau: Noyau, etat: &Etat) -> Option<Editeur> {
        let racine = Path::new(RACINE);
        let chemin = |cle: &str| Some(etat.lire(cle, String::new())).filter(|s| !s.is_empty()).map(PathBuf::from);
        let mut e = Editeur {
            noyau,
            moi: SUIVANT.fetch_add(1, Relaxed),
            texte: String::new(),
            avant: String::new(),
            fichier: None,
            lu: 0,
            sauve: empreinte(""),
            modifie: false,
            passe: Vec::new(),
            futur: Vec::new(),
            derniere: None,
            numeros: false,
            code: false,
            numero: etat.lire("numero", 0),
            message: String::new(),
            attente: None,
            posee: false,
            vue: Vue::Texte,
            recents: (0..RECENTS).filter_map(|i| chemin(&format!("recent{i}"))).filter(|p| p.is_file()).collect(),
            module: None,
            compilation: Compilation::default(),
            ici: Vec::new(),
            faute: 0,
            compile_apres: false,
            demande: false,
            mien: etat.lire("mien", 0),
            ferme: etat.lire("ferme", 0),
            vise: None,
            bande: match etat.lire("bande", 0) {
                1 => Bande::Chercher,
                2 => Bande::Remplacer,
                _ => Bande::Fermee,
            },
            mot: deplier(&etat.lire("mot", String::new())),
            par: deplier(&etat.lire("par", String::new())),
            trouves: Vec::new(),
            endroit: Endroit::default(),
            remplaces: None,
            lieux: LIEUX.iter().map(|(n, d)| (*n, if d.is_empty() { racine.to_path_buf() } else { racine.join(d) })).filter(|l| l.1.is_dir()).collect(),
            dossier: chemin("dossier").filter(|d| d.starts_with("/storage")).unwrap_or_else(|| racine.to_path_buf()),
            entrees: Vec::new(),
            filtre: String::new(),
            montrees: PAGE,
            nom: String::new(),
            titre: String::new(),
            langage: 0,
            surfaces: HashMap::new(),
            arbre: String::new(),
        };
        e.fichier = chemin("fichier");
        let brouillon = chemin("texte").map(|_| deplier(&etat.lire("texte", String::new())));
        if let Some(t) = brouillon {
            // Pas encore enregistré : il revient tel quel, à comparer au fichier d'alors
            e.texte = t;
            e.lu = etat.lire("lu", 0);
            e.sauve = (etat.lire("taille", 0), etat.lire("empreinte", 0));
        } else if let Some(p) = e.fichier.clone() {
            match lire(&p) {
                Ok(t) => {
                    (e.lu, e.sauve, e.texte) = (date(&p), empreinte(&t), t);
                    if etat.lire("perdu", false) {
                        e.message = "Le texte était trop long pour être gardé : ses derniers changements sont perdus.".into();
                    }
                }
                Err(x) => {
                    e.message = format!("« {} » ne s'ouvre plus : {x}.", nom_de(&p));
                    e.fichier = None;
                }
            }
        }
        (e.numeros, e.code) = (etat.lire("numeros", false), etat.lire("code", false));
        noyau.minimum(280.0, 260.0);
        e.reconnaitre();
        e.suivre();
        e.disposer();
        Some(e)
    }

    fn sauver(&self, etat: &mut Etat) {
        etat.ecrire("dossier", self.dossier.display());
        self.recents.iter().enumerate().for_each(|(i, p)| etat.ecrire(&format!("recent{i}"), p.display()));
        if let Some(p) = &self.fichier {
            etat.ecrire("fichier", p.display());
        }
        etat.ecrire("numero", self.numero);
        etat.ecrire("numeros", self.numeros);
        etat.ecrire("code", self.code);
        etat.ecrire("mien", self.mien);
        etat.ecrire("ferme", self.ferme);
        etat.ecrire("bande", self.bande as i32);
        etat.ecrire("mot", plier(&self.mot));
        etat.ecrire("par", plier(&self.par));
        if self.modifie && self.texte.len() <= GARDE {
            etat.ecrire("texte", plier(&self.texte));
            etat.ecrire("lu", self.lu);
            etat.ecrire("taille", self.sauve.0);
            etat.ecrire("empreinte", self.sauve.1);
        } else if self.modifie {
            etat.ecrire("perdu", true);
        }
    }

    fn dessiner(&mut self, s: &Surface) {
        let ui = s.interface();
        match s.nom() {
            "barre" => {
                if let Some(p) = self.noyau.fichier_recu() {
                    self.recevoir(p.into());
                }
                self.surveiller();
                self.suivre_compilation();
                self.barre(ui, s.taille().0);
            }
            "compilation" => self.montrer_compilation(ui),
            "module" => self.page_module(ui),
            "recherche" => self.montrer_recherche(ui, s.taille().0),
            "message" => {
                ui.rangee(&[5.0, 1.0]);
                ui.paragraphe(&self.message);
                if ui.bouton_icone("fermer", "") {
                    self.dire(String::new());
                }
            }
            n if n.starts_with("texte") => {
                let options = if self.numeros { NUMEROS } else { 0 } | if self.code { CHASSE_FIXE } else { 0 };
                if let Some((d, f)) = self.vise.take() {
                    ui.texte_aller(d, f);
                }
                let change = ui.texte_long("Écrivez ici", &mut self.texte, 0, options);
                let avant = self.rang();
                self.endroit = ui.texte_endroit().unwrap_or_default();
                if change {
                    self.noter();
                } else if self.bande != Bande::Fermee && self.rang() != avant {
                    self.etat();
                    // La bande est déjà dessinée
                    self.noyau.reveiller();
                }
            }
            _ => self.choix(ui),
        }
    }
}

impl Drop for Editeur {
    fn drop(&mut self) {
        ouverts().retain(|x| x.0 != self.moi);
    }
}

module!(Editeur);
