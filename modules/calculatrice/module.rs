//! Une calculatrice : le calcul et les précédents en haut, les touches en bas.
//!
//! Le résultat se montre en grand pendant qu'on écrit. Toucher un calcul précédent reprend son résultat.
#[path = "../contrat.rs"]
mod contrat;
use contrat::*;

const TOUCHES: [[&str; 4]; 5] = [["AC", "(", ")", "÷"], ["7", "8", "9", "×"], ["4", "5", "6", "−"], ["1", "2", "3", "+"], ["0", ",", "C", "="]];
/// Au plus autant de signes dans un calcul, et de calculs gardés.
const LONG: usize = 200;
const GARDES: usize = 20;

struct Calculatrice {
    noyau: Noyau,
    calcul: String,
    /// `calcul` est un résultat : un chiffre commence un autre calcul, un signe le continue.
    fini: bool,
    /// Les calculs précédents et leur résultat, le dernier d'abord.
    passes: Vec<(String, String)>,
}

fn signe(c: char) -> bool {
    matches!(c, '+' | '−' | '×' | '÷')
}

impl Calculatrice {
    fn dernier(&self) -> Option<char> {
        self.calcul.chars().last()
    }

    /// Le nombre en train de s'écrire, à la fin du calcul.
    fn nombre(&self) -> &str {
        let debut = self.calcul.char_indices().rev().take_while(|(_, c)| c.is_ascii_digit() || matches!(c, ',' | 'E' | '-')).last();
        debut.map_or("", |(i, _)| &self.calcul[i..])
    }

    fn toucher(&mut self, t: &str) {
        let c = t.chars().next().unwrap_or(' ');
        let operande = self.dernier().is_some_and(|c| c.is_ascii_digit() || c == ')' || c == ',');
        match t {
            "AC" => self.calcul.clear(),
            "C" if self.fini => self.calcul.clear(),
            "C" => {
                self.calcul.pop();
            }
            "=" => return self.egale(),
            _ if signe(c) => {
                // Un moins peut suivre × ou ÷ ; sinon le nouveau signe remplace l'ancien
                if !(c == '−' && self.dernier().is_some_and(|d| matches!(d, '×' | '÷'))) {
                    while self.dernier().is_some_and(signe) {
                        self.calcul.pop();
                    }
                }
                if c == '−' || !matches!(self.dernier(), None | Some('(')) {
                    self.calcul.push(c);
                }
            }
            ")" => {
                if operande && self.calcul.matches('(').count() > self.calcul.matches(')').count() {
                    self.calcul.push(')');
                }
            }
            _ => {
                if self.fini {
                    self.calcul.clear();
                }
                if self.calcul.chars().count() >= LONG {
                    return;
                }
                if c == ',' {
                    match self.nombre() {
                        "" => self.calcul.push_str("0,"),
                        n if n.contains([',', 'E']) => {}
                        _ => self.calcul.push(','),
                    }
                } else {
                    if c != '(' && self.nombre() == "0" {
                        self.calcul.pop();
                    }
                    self.calcul.push(c);
                }
            }
        }
        self.fini = false;
        self.noyau.ligne("");
    }

    fn egale(&mut self) {
        if self.calcul.is_empty() || self.fini {
            return;
        }
        match calculer(&self.calcul) {
            Ok(v) => {
                let r = ecrire(v);
                let passe = (self.calcul.clone(), r.clone());
                // Une seule fois le même : une ligne se reconnaît à son texte
                self.passes.retain(|p| *p != passe);
                self.passes.insert(0, passe);
                self.passes.truncate(GARDES);
                self.noyau.ligne(&format!("= {r}"));
                (self.calcul, self.fini) = (r, true);
            }
            Err(e) => self.noyau.ligne(e),
        }
    }
}

/// Lit un calcul de gauche à droite : × et ÷ avant + et −, les parenthèses d'abord.
struct Lecture {
    signes: Vec<char>,
    i: usize,
}

type Valeur = Result<f64, &'static str>;
const INCOMPLET: &str = "Calcul incomplet";

fn calculer(t: &str) -> Valeur {
    let mut l = Lecture { signes: t.chars().collect(), i: 0 };
    let v = l.somme()?;
    if l.i < l.signes.len() {
        return Err(INCOMPLET);
    }
    if v.is_finite() { Ok(v) } else { Err("Nombre trop grand") }
}

impl Lecture {
    fn suivant(&self) -> Option<char> {
        self.signes.get(self.i).copied()
    }

    fn somme(&mut self) -> Valeur {
        let mut v = self.produit()?;
        while let Some(c @ ('+' | '−')) = self.suivant() {
            self.i += 1;
            let b = self.produit()?;
            v = arrondir(if c == '+' { v + b } else { v - b }, v.abs().max(b.abs()));
        }
        Ok(v)
    }

    fn produit(&mut self) -> Valeur {
        let mut v = self.facteur()?;
        loop {
            match self.suivant() {
                Some('÷') => {
                    self.i += 1;
                    let b = self.facteur()?;
                    if b == 0.0 {
                        return Err("Division par zéro");
                    }
                    v /= b;
                }
                Some('×') => {
                    self.i += 1;
                    v *= self.facteur()?;
                }
                // 2(3+4) et (1+2)3 : le × est sous-entendu
                Some(c) if c == '(' || c.is_ascii_digit() => v *= self.facteur()?,
                _ => return Ok(v),
            }
        }
    }

    fn facteur(&mut self) -> Valeur {
        match self.suivant() {
            Some('−') => {
                self.i += 1;
                Ok(-self.facteur()?)
            }
            Some('(') => {
                self.i += 1;
                let v = self.somme()?;
                // Une parenthèse laissée ouverte se ferme à la fin
                match self.suivant() {
                    Some(')') => self.i += 1,
                    None => {}
                    _ => return Err(INCOMPLET),
                }
                Ok(v)
            }
            _ => {
                let mut t = String::new();
                while let Some(c) = self.suivant().filter(|c| c.is_ascii_digit() || matches!(c, ',' | 'E' | '-')) {
                    t.push(if c == ',' { '.' } else { c });
                    self.i += 1;
                }
                t.parse().map_err(|_| INCOMPLET)
            }
        }
    }
}

/// Une somme n'est sûre qu'au quinzième chiffre de son plus grand terme : 100 − 99,9 donne 0,1.
fn arrondir(v: f64, grand: f64) -> f64 {
    let n = 14.0 - grand.log10().floor();
    if !(1.0..=200.0).contains(&n) {
        return v;
    }
    let k = 10f64.powi(n as i32);
    (v * k).round() / k
}

/// Douze chiffres significatifs : 0,1 + 0,2 donne 0,3. Quinze pour un grand nombre, dont aucun
/// chiffre ne doit se perdre.
fn ecrire(v: f64) -> String {
    let n = if v.abs() < 1e9 { 11 } else { 14 };
    let v: f64 = format!("{v:.n$e}").parse().unwrap_or(v);
    let a = v.abs();
    let t = if a != 0.0 && !(1e-6..1e15).contains(&a) { format!("{a:E}") } else { format!("{a}") };
    format!("{}{}", if v < 0.0 { "−" } else { "" }, t.replace('.', ","))
}

/// Ce que vaut ce qui est déjà écrit : « 12 × » vaut 12. Un nombre seul se montre tel qu'il
/// s'écrit ; rien si le calcul est impossible.
fn apercu(calcul: &str) -> String {
    if calcul.is_empty() {
        return "0".into();
    }
    let t = calcul.trim_end_matches(|c| signe(c) || c == '(');
    if t.is_empty() {
        return aerer(calcul);
    }
    if !compose(t) {
        return t.into();
    }
    calculer(t).map_or(String::new(), ecrire)
}

/// Il y a une opération, pas seulement un nombre.
fn compose(calcul: &str) -> bool {
    calcul.chars().skip(1).any(|c| signe(c) || c == '(')
}

/// Des espaces autour des signes, sauf le moins d'un nombre négatif.
fn aerer(calcul: &str) -> String {
    let (mut t, mut avant) = (String::new(), '(');
    for c in calcul.chars() {
        if signe(c) && avant != '(' && !signe(avant) {
            t.extend([' ', c, ' ']);
        } else {
            t.push(c);
        }
        avant = c;
    }
    t
}

impl Module for Calculatrice {
    const NOM: &'static str = "calculatrice";
    const TITRE: &'static str = "Calculatrice";
    const VERSION: &'static str = "4";

    fn creer(noyau: Noyau, etat: &Etat) -> Option<Calculatrice> {
        noyau.minimum(220.0, 340.0);
        noyau.decouper("lignes(calcul interface 1, touches interface 236dp fixe)");
        let n: usize = etat.lire("passes", 0);
        let lu = |cle: String| etat.lire(&cle, String::new());
        Some(Calculatrice {
            noyau,
            calcul: etat.lire("calcul", String::new()),
            fini: etat.lire("fini", false),
            passes: (0..n.min(GARDES)).map(|i| (lu(format!("calcul{i}")), lu(format!("resultat{i}")))).filter(|p| !p.0.is_empty()).collect(),
        })
    }

    fn sauver(&self, etat: &mut Etat) {
        etat.ecrire("calcul", &self.calcul);
        etat.ecrire("fini", self.fini);
        etat.ecrire("passes", self.passes.len());
        for (i, (calcul, resultat)) in self.passes.iter().enumerate() {
            etat.ecrire(&format!("calcul{i}"), calcul);
            etat.ecrire(&format!("resultat{i}"), resultat);
        }
    }

    fn dessiner(&mut self, s: &Surface) {
        let ui = s.interface();
        if s.nom() == "touches" {
            let mut touchee = None;
            for rang in TOUCHES {
                ui.rangee(&[1.0; 4]);
                for t in rang {
                    if ui.bouton(t) {
                        touchee = Some(t);
                    }
                }
            }
            if let Some(t) = touchee {
                self.toucher(t);
                // Le calcul, plus haut, est déjà dessiné : il faut encore une image
                self.noyau.reveiller();
            }
            return;
        }
        ui.grand_texte(&if self.fini { self.calcul.clone() } else { apercu(&self.calcul) }, Alignement::Droite);
        // Le calcul lui-même, dès qu'il n'est plus un simple nombre
        if !self.fini && compose(&self.calcul) {
            ui.paragraphe(&aerer(&self.calcul));
        }
        if !self.passes.is_empty() {
            ui.section("Calculs précédents");
        }
        let mut repris = None;
        for (calcul, resultat) in &self.passes {
            if ui.ligne(&format!("{} = {resultat}", aerer(calcul)), false) {
                repris = Some(resultat.clone());
            }
        }
        if let Some(r) = repris {
            (self.calcul, self.fini) = (r, true);
            self.noyau.ligne("");
            self.noyau.reveiller();
        }
    }
}

module!(Calculatrice);
