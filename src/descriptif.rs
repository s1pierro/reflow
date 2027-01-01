//! Le descriptif d'un module, `module.json`, à côté de son code (docs/contrat.md, point 13) : son
//! titre, sa version, ce qu'il fait, ce qu'il ouvre.
//!
//! Il l'emporte sur ce que dit le code. Les dossiers sont surveillés par le guet, comme les
//! icônes : un changement se voit sans rien compiler. Mal écrit, il ne casse rien : le dernier
//! qui se lisait reste en place, et le panneau Modules dit la ligne fautive.

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard};
use std::time::SystemTime;

pub const FICHIER: &str = "module.json";
/// Un fichier plus gros n'est pas un descriptif.
const GROS: u64 = 64 * 1024;
/// Des listes dans des listes, au plus.
const PROFOND: usize = 16;

/// Ce que dit le fichier. Vide ou absent, c'est au code de le dire.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Descriptif {
    pub titre: String,
    pub version: String,
    pub description: String,
    /// Où le ranger, dans l'Accueil et le menu démarrer.
    pub categorie: String,
    pub auteur: String,
    pub licence: String,
    /// La plus ancienne version de Reflow qui lui convient : `2.7`.
    reflow: String,
    pub unique: Option<bool>,
    /// `png jpg`, ou `*` pour tous.
    pub ouvre: Option<String>,
}

/// Ce qui change quand on touche au fichier.
type Vu = (u64, Option<SystemTime>);

#[derive(Default)]
struct Lu {
    vu: Option<Vu>,
    /// Le dernier qui se lisait.
    bon: Descriptif,
    faute: Option<String>,
}

static LUS: Mutex<Option<HashMap<String, Lu>>> = Mutex::new(None);
/// Un descriptif a changé depuis la dernière image.
static CHANGE: AtomicBool = AtomicBool::new(false);

fn lus() -> MutexGuard<'static, Option<HashMap<String, Lu>>> {
    LUS.lock().unwrap_or_else(|p| p.into_inner())
}

/// Celui de ce module ; vide s'il n'en a pas.
pub fn de(nom: &str) -> Descriptif {
    lus().as_ref().and_then(|l| l.get(nom)).map(|l| l.bon.clone()).unwrap_or_default()
}

/// Le titre qu'il donne, s'il en donne un.
pub fn titre(nom: &str) -> Option<String> {
    lus().as_ref()?.get(nom).map(|l| l.bon.titre.clone()).filter(|t| !t.is_empty())
}

/// Ce qui ne va pas dans le fichier de ce module.
pub fn faute(nom: &str) -> Option<String> {
    lus().as_ref()?.get(nom)?.faute.clone()
}

/// À chaque image, avant de dessiner. Lit les descriptifs si le dossier est neuf ; ensuite, c'est
/// le guet qui les relit. Vrai s'il y a du nouveau.
pub fn suivre(sources: &Path, neuf: bool) -> bool {
    if neuf {
        parcourir(sources);
    }
    CHANGE.swap(false, Relaxed)
}

/// Relit ceux qui ont changé ; vrai s'il y a du nouveau depuis la dernière image.
pub fn parcourir(sources: &Path) -> bool {
    let Ok(dossiers) = std::fs::read_dir(sources) else { return false };
    let noms: Vec<String> = dossiers.flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())).filter_map(|e| e.file_name().into_string().ok()).collect();
    for nom in &noms {
        regarder(sources, nom);
    }
    // Un dossier effacé emporte le sien
    if let Some(l) = lus().as_mut() {
        let avant = l.len();
        l.retain(|n, _| noms.contains(n));
        if l.len() != avant {
            CHANGE.store(true, Relaxed);
        }
    }
    CHANGE.load(Relaxed)
}

/// Le descriptif de ce module, tel qu'il est maintenant sur le disque.
pub fn relire(sources: &Path, nom: &str) -> Descriptif {
    regarder(sources, nom);
    de(nom)
}

/// Lit le fichier s'il a changé.
fn regarder(sources: &Path, nom: &str) {
    let p = sources.join(nom).join(FICHIER);
    let vu: Option<Vu> = std::fs::metadata(&p).ok().filter(|m| m.is_file()).map(|m| (m.len(), m.modified().ok()));
    let connu = lus().as_ref().and_then(|l| l.get(nom)).map(|l| l.vu);
    if connu.unwrap_or(None) == vu {
        return;
    }
    let neuf = vu.map(|(taille, _)| {
        if taille > GROS {
            return Err(format!("{FICHIER} est trop gros pour un descriptif"));
        }
        let t = std::fs::read(&p).map_err(|e| format!("{FICHIER} ne se lit pas : {e}"))?;
        let t = String::from_utf8(t).map_err(|_| format!("{FICHIER} n'est pas écrit en UTF-8"))?;
        Descriptif::lire(&t).map_err(|(ligne, dit)| format!("{FICHIER}, ligne {ligne} : {dit}"))
    });
    let mut l = lus();
    let l = l.get_or_insert_with(HashMap::new);
    match neuf {
        None => _ = l.remove(nom),
        Some(Ok(bon)) => _ = l.insert(nom.into(), Lu { vu, bon, faute: None }),
        Some(Err(faute)) => {
            let place = l.entry(nom.into()).or_default();
            (place.vu, place.faute) = (vu, Some(faute));
        }
    }
    CHANGE.store(true, Relaxed);
}

/// La ligne, à partir de 1, et ce qui ne va pas.
type Faute = (usize, String);

impl Descriptif {
    /// Une clé inconnue est ignorée : une version plus récente de Reflow peut la connaître.
    fn lire(t: &str) -> Result<Descriptif, Faute> {
        let mut d = Descriptif::default();
        for (cle, ligne, v) in Lecteur::tout(t)? {
            let faux = |quoi: &str| Err((ligne, format!("« {cle} » attend {quoi}")));
            let texte = match &v {
                Valeur::Nul => continue,
                Valeur::Texte(t) => Some(t.replace(char::is_control, " ").trim().to_string()),
                _ => None,
            };
            match (cle.as_str(), texte, v) {
                ("unique", _, Valeur::Oui(b)) => d.unique = Some(b),
                ("unique", ..) => return faux("true ou false, sans guillemets"),
                ("ouvre", _, Valeur::Liste(l)) => {
                    let mut types = Vec::new();
                    for v in l {
                        let Valeur::Texte(t) = v else { return faux("des types entre guillemets, comme [\"png\", \"jpg\"]") };
                        types.push(t.trim().trim_start_matches('.').to_string());
                    }
                    d.ouvre = Some(types.join(" "));
                }
                ("ouvre", ..) => return faux("une liste, comme [\"png\", \"jpg\"]"),
                ("reflow", Some(t), _) if numero(&t).is_some() => d.reflow = t,
                ("reflow", ..) => return faux("une version entre guillemets, comme \"2.7\""),
                ("titre", Some(t), _) => d.titre = t,
                ("version", Some(t), _) => d.version = t,
                ("description", Some(t), _) => d.description = t,
                ("categorie", Some(t), _) => d.categorie = t,
                ("auteur", Some(t), _) => d.auteur = t,
                ("licence", Some(t), _) => d.licence = t,
                ("titre" | "version" | "description" | "categorie" | "auteur" | "licence", None, _) => return faux("un texte entre guillemets"),
                _ => {}
            }
        }
        Ok(d)
    }

    /// Pourquoi cette version de Reflow ne lui convient pas ; rien si elle convient.
    pub fn exige(&self) -> Option<String> {
        let ici = env!("CARGO_PKG_VERSION");
        (numero(&self.reflow)? > numero(ici)?).then(|| format!("Ce module demande Reflow {} ; c'est la {} qui est installée.", self.reflow, ici.trim_end_matches(".0")))
    }
}

/// Ce descriptif-ci, avec le numéro de version de `neuf` ; tout le reste y est laissé tel quel.
pub fn numeroter(ici: &str, neuf: &str) -> String {
    let version = Descriptif::lire(neuf).map(|d| d.version).unwrap_or_default();
    let cle = "\"version\"";
    for (i, _) in ici.match_indices(cle) {
        let apres = i + cle.len();
        let Some(reste) = ici[apres..].trim_start().strip_prefix(':').map(str::trim_start) else { continue };
        let Some(fin) = reste.strip_prefix('"').and_then(|t| t.find('"')) else { continue };
        let debut = ici.len() - reste.len() + 1;
        return format!("{}{version}{}", &ici[..debut], &ici[debut + fin..]);
    }
    ici.into()
}

/// `2.7` vaut `2.7.0`.
fn numero(t: &str) -> Option<[u32; 3]> {
    let mut r = [0; 3];
    for (i, n) in t.split('.').enumerate() {
        *r.get_mut(i)? = n.parse().ok()?;
    }
    Some(r)
}

#[derive(Debug)]
enum Valeur {
    Nul,
    Oui(bool),
    Nombre,
    Texte(String),
    Liste(Vec<Valeur>),
    Objet,
}

/// Lit du JSON, et dit la ligne de la première faute.
struct Lecteur<'a> {
    t: &'a [u8],
    i: usize,
}

impl Lecteur<'_> {
    /// Ce que contient le fichier : chaque nom, sa ligne, sa valeur.
    fn tout(t: &str) -> Result<Vec<(String, usize, Valeur)>, Faute> {
        let mut l = Lecteur { t: t.strip_prefix('\u{feff}').unwrap_or(t).as_bytes(), i: 0 };
        l.blancs();
        if l.ici() != Some(b'{') {
            return Err(l.faute(l.i, "le fichier doit commencer par {"));
        }
        let r = l.objet(0)?;
        l.blancs();
        match l.ici() {
            None => Ok(r),
            Some(_) => Err(l.faute(l.i, "il y a du texte après l'accolade de la fin")),
        }
    }

    fn ici(&self) -> Option<u8> {
        self.t.get(self.i).copied()
    }

    fn blancs(&mut self) {
        while self.ici().is_some_and(|c| c.is_ascii_whitespace()) {
            self.i += 1;
        }
    }

    fn faute(&self, ou: usize, dit: impl Into<String>) -> Faute {
        (1 + self.t[..ou.min(self.t.len())].iter().filter(|c| **c == b'\n').count(), dit.into())
    }

    fn objet(&mut self, prof: usize) -> Result<Vec<(String, usize, Valeur)>, Faute> {
        let mut r = Vec::new();
        self.i += 1;
        self.blancs();
        if self.ici() == Some(b'}') {
            self.i += 1;
            return Ok(r);
        }
        loop {
            if self.ici() != Some(b'"') {
                return Err(self.faute(self.i, "il faut ici un nom entre guillemets"));
            }
            let ligne = self.faute(self.i, "").0;
            let nom = self.texte()?;
            self.blancs();
            if self.ici() != Some(b':') {
                return Err((ligne, format!("il manque « : » après « {nom} »")));
            }
            self.i += 1;
            self.blancs();
            let v = self.valeur(prof + 1)?;
            r.push((nom, ligne, v));
            if !self.suite(b'}')? {
                return Ok(r);
            }
        }
    }

    /// Après une valeur : vrai s'il y en a une autre, faux si `fin` ferme le tout.
    fn suite(&mut self, fin: u8) -> Result<bool, Faute> {
        let apres = self.i;
        self.blancs();
        match self.ici() {
            Some(b',') => {
                let virgule = self.i;
                self.i += 1;
                self.blancs();
                if self.ici() == Some(fin) {
                    return Err(self.faute(virgule, format!("la virgule avant {} est de trop", fin as char)));
                }
                Ok(true)
            }
            Some(c) if c == fin => {
                self.i += 1;
                Ok(false)
            }
            Some(_) => Err(self.faute(apres, "il manque une virgule à la fin")),
            None => Err(self.faute(apres, format!("il manque {} ensuite", fin as char))),
        }
    }

    fn valeur(&mut self, prof: usize) -> Result<Valeur, Faute> {
        if prof > PROFOND {
            return Err(self.faute(self.i, "trop de listes les unes dans les autres"));
        }
        match self.ici() {
            Some(b'"') => Ok(Valeur::Texte(self.texte()?)),
            Some(b'{') => self.objet(prof).map(|_| Valeur::Objet),
            Some(b'[') => {
                let mut r = Vec::new();
                self.i += 1;
                self.blancs();
                if self.ici() == Some(b']') {
                    self.i += 1;
                    return Ok(Valeur::Liste(r));
                }
                loop {
                    r.push(self.valeur(prof + 1)?);
                    if !self.suite(b']')? {
                        return Ok(Valeur::Liste(r));
                    }
                }
            }
            _ => {
                let debut = self.i;
                while self.ici().is_some_and(|c| c.is_ascii_alphanumeric() || b"+-.".contains(&c)) {
                    self.i += 1;
                }
                match &self.t[debut..self.i] {
                    b"true" => Ok(Valeur::Oui(true)),
                    b"false" => Ok(Valeur::Oui(false)),
                    b"null" => Ok(Valeur::Nul),
                    n if n.first().is_some_and(|c| *c == b'-' || c.is_ascii_digit()) => Ok(Valeur::Nombre),
                    b"" => Err(self.faute(debut, "il manque une valeur")),
                    _ => Err(self.faute(debut, "un texte se met entre guillemets")),
                }
            }
        }
    }

    fn texte(&mut self) -> Result<String, Faute> {
        let debut = self.i;
        let ouvert = |l: &Self| l.faute(debut, "il manque un guillemet à la fin du texte");
        let mut r = Vec::new();
        loop {
            self.i += 1;
            match self.ici() {
                None | Some(b'\n') => return Err(ouvert(self)),
                Some(b'"') => break,
                Some(b'\\') => {
                    self.i += 1;
                    let c = match self.ici() {
                        Some(c @ (b'"' | b'\\' | b'/')) => c as char,
                        Some(b'n') => '\n',
                        Some(b't') => '\t',
                        Some(b'r') => '\r',
                        Some(b'b') => '\u{8}',
                        Some(b'f') => '\u{c}',
                        Some(b'u') => self.code()?,
                        None => return Err(ouvert(self)),
                        Some(_) => return Err(self.faute(self.i, "une barre oblique inverse s'écrit deux fois : \\\\")),
                    };
                    r.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes());
                }
                Some(c) => r.push(c),
            }
        }
        self.i += 1;
        // Coupé entre deux guillemets, c'est toujours de l'UTF-8
        Ok(String::from_utf8_lossy(&r).into_owned())
    }

    /// `\u00e9`, ou deux à la suite pour ce qui n'y tient pas ; reste sur le dernier chiffre.
    fn code(&mut self) -> Result<char, Faute> {
        let quatre = |l: &mut Self| {
            let n = l.t.get(l.i + 1..l.i + 5).filter(|n| n.iter().all(u8::is_ascii_hexdigit));
            let n = n.and_then(|n| u32::from_str_radix(std::str::from_utf8(n).ok()?, 16).ok());
            l.i += if n.is_some() { 4 } else { 0 };
            n.ok_or_else(|| l.faute(l.i, "\\u attend quatre chiffres"))
        };
        let n = quatre(self)?;
        if (0xd800..0xdc00).contains(&n) && self.t.get(self.i + 1..self.i + 3) == Some(b"\\u") {
            self.i += 2;
            let m = quatre(self)?;
            return Ok(char::from_u32(0x10000 + ((n - 0xd800) << 10) + (m.wrapping_sub(0xdc00) & 0x3ff)).unwrap_or('\u{fffd}'));
        }
        Ok(char::from_u32(n).unwrap_or('\u{fffd}'))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_descriptif_complet() {
        let d = Descriptif::lire("{\n \"titre\": \"L'\\u00eele \\\"bleue\\\"\", \"version\": \"2\", \"reflow\": \"2.7\",\n \"unique\": true, \"ouvre\": [\"mp3\", \".ogg\"], \"auteur\": null, \"plus tard\": {\"a\": [1, 2]}\n}\n").unwrap();
        assert_eq!((d.titre.as_str(), d.version.as_str(), d.unique, d.ouvre.as_deref()), ("L'île \"bleue\"", "2", Some(true), Some("mp3 ogg")));
        assert_eq!(d.exige(), None);
        assert!(Descriptif { reflow: "99.1".into(), ..d }.exige().unwrap().contains("demande Reflow 99.1"));
        assert_eq!(Descriptif::lire("{}").unwrap(), Descriptif::default());
    }

    #[test]
    fn la_version_suit_le_code() {
        let neuf = "{\"version\": \"8\"}";
        assert_eq!(numeroter("{\n \"titre\": \"version\",\n \"version\" : \"7\",\n \"auteur\": \"é\"\n}", neuf), "{\n \"titre\": \"version\",\n \"version\" : \"8\",\n \"auteur\": \"é\"\n}");
        assert_eq!(numeroter("{\"titre\": \"a\"}", neuf), "{\"titre\": \"a\"}");
    }

    #[test]
    fn la_ligne_de_la_faute() {
        for (t, ligne, mot) in [
            ("{\n\"titre\": \"a\"\n\"version\": \"2\"\n}", 2, "virgule"),
            ("{\n\"titre\": \"a\",\n}", 2, "de trop"),
            ("{\n\"titre\": \"a\n}", 2, "guillemet"),
            ("{\n\"titre\": 3\n}", 2, "« titre »"),
            ("{\n\"titre\" \"a\"\n}", 2, "« : »"),
            ("{\n\"reflow\": \"bientôt\"\n}", 2, "version"),
            ("{\n\"titre\": \"a\"", 2, "}"),
            ("titre = a", 1, "commencer"),
        ] {
            let (l, dit) = Descriptif::lire(t).unwrap_err();
            assert!(l == ligne && dit.contains(mot), "{t} : {l}, {dit}");
        }
    }
}
