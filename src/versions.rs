//! La version précédente de chaque module (docs/contrat.md, point 7).
//!
//! Une version, c'est le module compilé et toutes ses pièces : une pièce seule pourrait ne plus
//! s'entendre avec les autres. On retient celle qui est en place, et la dernière qui a marché
//! avant elle. Y revenir ne touche pas aux sources : l'atelier livre la version gardée tant
//! qu'elles restent telles quelles, et compile de nouveau dès qu'elles changent.
//!
//! Le registre est un texte du dossier privé. Le noyau l'écrit, l'atelier le lit.

use crate::atelier::{lire_nom, Unite};
use crate::contrat::CONTRAT;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Un module et ses pièces, compilés ensemble ; le module d'abord. Vide s'il n'y en a pas.
pub type Jeu = Vec<Unite>;

/// Ce qui distingue une version d'une autre : les empreintes de tous ses morceaux.
pub fn signature(empreintes: impl Iterator<Item = u64>) -> u64 {
    empreintes.fold(0xcbf2_9ce4_8422_2325, |s, e| (s ^ e).wrapping_mul(0x0100_0000_01b3).rotate_left(5))
}

fn signer(j: &Jeu) -> u64 {
    signature(j.iter().map(|u| u.empreinte))
}

#[derive(Clone, Default, Debug)]
pub struct Versions {
    pub actuelle: Jeu,
    /// Elle a tourné quelque temps sans panne : c'est elle qu'on gardera.
    pub marche: bool,
    pub precedente: Jeu,
    /// Ce que le descriptif disait de l'une et de l'autre ; vide s'il ne disait rien.
    pub version: String,
    pub avant: String,
    /// Les sources qu'on ne compile plus, parce qu'on est revenu à la version d'avant.
    pub ecartee: Option<u64>,
}

#[derive(Default, Debug)]
pub struct Registre {
    fichier: Option<PathBuf>,
    modules: BTreeMap<String, Versions>,
    change: bool,
}

impl Registre {
    /// `dossier` : où sont les bibliothèques compilées. Une version à qui il en manque une, ou
    /// écrite pour un autre contrat, ne peut plus servir.
    pub fn lire(fichier: &Path, dossier: &Path) -> Registre {
        let mut r = Registre { fichier: Some(fichier.to_path_buf()), ..Registre::default() };
        let mut nom = None;
        for l in std::fs::read_to_string(fichier).unwrap_or_default().lines() {
            if let Some(n) = l.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                let (n, contrat) = n.split_once(' ').unwrap_or((n, ""));
                // Même inutilisable, elle dit que ce module est déjà connu
                r.modules.entry(n.to_string()).or_default();
                nom = (contrat.parse() == Ok(CONTRAT)).then(|| n.to_string());
                continue;
            }
            let (Some(n), Some((cle, valeur))) = (&nom, l.split_once(" = ")) else { continue };
            let v = r.modules.entry(n.clone()).or_default();
            match cle {
                "actuelle" => v.actuelle = lire_jeu(valeur, dossier),
                "precedente" => v.precedente = lire_jeu(valeur, dossier),
                "version" => v.version = valeur.into(),
                "avant" => v.avant = valeur.into(),
                "marche" => v.marche = valeur == "oui",
                "ecartee" => v.ecartee = u64::from_str_radix(valeur, 16).ok(),
                _ => {}
            }
        }
        r
    }

    /// L'écrit s'il a changé.
    pub fn ecrire(&mut self) {
        let Some(f) = self.fichier.as_ref().filter(|_| self.change) else { return };
        let mut t = String::new();
        for (nom, v) in &self.modules {
            t += &format!("[{nom} {CONTRAT}]\nactuelle = {}\nmarche = {}\nprecedente = {}\n", ecrire_jeu(&v.actuelle), if v.marche { "oui" } else { "non" }, ecrire_jeu(&v.precedente));
            for (cle, dit) in [("version", &v.version), ("avant", &v.avant)].into_iter().filter(|x| !x.1.is_empty()) {
                t += &format!("{cle} = {dit}\n");
            }
            if let Some(e) = v.ecartee {
                t += &format!("ecartee = {e:x}\n");
            }
        }
        let neuf = f.with_extension("neuf");
        match std::fs::write(&neuf, t).and_then(|_| std::fs::rename(&neuf, f)) {
            Ok(()) => self.change = false,
            Err(e) => crate::android::log(&format!("{} : {e}", f.display())),
        }
    }

    /// Dit si la version en place de ce module marche.
    pub fn marquer(&mut self, nom: &str, marche: bool) {
        if let Some(v) = self.modules.get_mut(nom).filter(|v| v.marche != marche) {
            v.marche = marche;
            self.change = true;
        }
    }

    /// Une version vient d'être mise en place : l'ancienne est gardée si elle marchait.
    pub fn installer(&mut self, nom: &str, j: Jeu) {
        let v = self.modules.entry(nom.to_string()).or_default();
        if !v.actuelle.is_empty() && signer(&v.actuelle) == signer(&j) {
            return;
        }
        // Revenue à l'identique par les sources, la version gardée n'est plus « précédente »
        let meme = signer(&v.precedente) == signer(&j);
        let ancienne = std::mem::replace(&mut v.actuelle, j);
        if v.marche && !ancienne.is_empty() {
            v.precedente = ancienne;
            v.avant = std::mem::take(&mut v.version);
        } else if meme {
            v.precedente.clear();
            v.avant.clear();
        }
        (v.marche, v.ecartee) = (false, None);
        self.change = true;
    }

    /// Le numéro que donne le descriptif de la version en place.
    pub fn numeroter(&mut self, nom: &str, version: &str) {
        if let Some(v) = self.modules.get_mut(nom).filter(|v| v.version != version) {
            v.version = version.into();
            self.change = true;
        }
    }

    pub fn numero(&self, nom: &str) -> String {
        self.modules.get(nom).map_or(String::new(), |v| v.version.clone())
    }

    /// Ce module a-t-il déjà été mis en place, à ce lancement ou à un autre ?
    pub fn connait(&self, nom: &str) -> bool {
        self.modules.contains_key(nom)
    }

    /// Les versions en place, à relancer telles quelles.
    pub fn en_place(&self) -> impl Iterator<Item = (String, Jeu)> + '_ {
        self.modules.iter().filter(|(_, v)| !v.actuelle.is_empty()).map(|(n, v)| (n.clone(), v.actuelle.clone()))
    }

    pub fn a_precedente(&self, nom: &str) -> bool {
        self.modules.get(nom).is_some_and(|v| !v.precedente.is_empty())
    }

    /// Revient à la version précédente ; l'atelier la livrera à sa prochaine compilation.
    pub fn revenir(&mut self, nom: &str) -> Result<(), String> {
        let v = self.modules.get_mut(nom).filter(|v| !v.precedente.is_empty()).ok_or(format!("{nom} n'a pas de version précédente"))?;
        v.ecartee = Some(signer(&v.actuelle));
        v.actuelle = std::mem::take(&mut v.precedente);
        v.version = std::mem::take(&mut v.avant);
        v.marche = true;
        self.change = true;
        self.ecrire();
        Ok(())
    }

    /// La version à livrer à la place de ces sources, si elles sont écartées.
    pub fn gardee(&self, nom: &str, sources: u64) -> Option<Jeu> {
        self.modules.get(nom).filter(|v| v.ecartee == Some(sources) && !v.actuelle.is_empty()).map(|v| v.actuelle.clone())
    }

    /// Les bibliothèques de ce module à ne pas effacer.
    pub fn retient(&self, nom: &str, fichier: &str) -> bool {
        self.modules.get(nom).is_some_and(|v| v.actuelle.iter().chain(&v.precedente).any(|u| u.so.file_name().is_some_and(|n| n == fichier)))
    }
}

/// Des noms de fichiers séparés par des espaces ; un + devant ceux du C++.
fn ecrire_jeu(j: &Jeu) -> String {
    let nom = |u: &Unite| format!("{}{}", if u.cpp { "+" } else { "" }, u.so.file_name().unwrap_or_default().to_string_lossy());
    j.iter().map(nom).collect::<Vec<_>>().join(" ")
}

fn lire_jeu(t: &str, dossier: &Path) -> Jeu {
    let unite = |m: &str| {
        let (n, cpp) = m.strip_prefix('+').map_or((m, false), |n| (n, true));
        let (fichier, empreinte) = lire_nom(n)?;
        let so = dossier.join(n);
        so.exists().then(|| Unite { nom: fichier.split_once('.').map_or(fichier, |(_, p)| p).to_string(), empreinte, so, cpp })
    };
    t.split_whitespace().map(unite).collect::<Option<Vec<_>>>().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn jeu(d: &Path, n: u64) -> Jeu {
        [("m", 1, false), ("m.p", n, true)]
            .map(|(f, e, cpp)| {
                let so = d.join(format!("{f}-{e:016x}-5.so"));
                std::fs::write(&so, "").unwrap();
                Unite { nom: f.trim_start_matches("m.").into(), empreinte: e, so, cpp }
            })
            .to_vec()
    }

    #[test]
    fn on_revient_a_la_derniere_version_qui_marchait() {
        let d = std::env::temp_dir().join(format!("reflow-versions-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("versions.txt");
        let mut r = Registre::lire(&f, &d);
        r.installer("m", jeu(&d, 10));
        r.marquer("m", true);
        // La deuxième tombe en panne ; la troisième aussi : la première reste gardée
        r.installer("m", jeu(&d, 20));
        r.installer("m", jeu(&d, 30));
        r.ecrire();
        let mut r = Registre::lire(&f, &d);
        assert!(r.a_precedente("m") && r.gardee("m", signer(&jeu(&d, 30))).is_none());
        r.revenir("m").unwrap();
        let r = Registre::lire(&f, &d);
        let g = r.gardee("m", signer(&jeu(&d, 30))).unwrap();
        assert_eq!((g[1].nom.as_str(), g[1].empreinte, g[1].cpp), ("p", 10, true));
        // D'autres sources : on compile de nouveau
        assert!(r.gardee("m", signer(&jeu(&d, 40))).is_none() && !r.a_precedente("m"));
        assert!(r.retient("m", "m.p-000000000000000a-5.so") && !r.retient("m", "m.p-000000000000001e-5.so"));
        std::fs::remove_dir_all(d).unwrap();
    }
}
