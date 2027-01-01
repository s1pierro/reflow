//! Reflow : application Android en Rust, tirée de Templapp.
//!
//! - `gles`, `renderer`, `android` : ce qui touche à OpenGL ES et à Android ;
//! - `acces` : l'accès à tous les fichiers, demandé par JNI ;
//! - `draw`, `text`, `ui`, `widgets`, `clavier`, `shell` : l'interface (champs de
//!   saisie, clavier virtuel, panneaux), sans aucun appel OpenGL, donc testable sur
//!   n'importe quelle machine ;
//! - `math` : matrices de la 3D ;
//! - `reglages` : les réglages de l'interface dans un fichier texte ;
//! - `pilote` : le pilotage depuis Debian (Termux), par le bus d'Android ;
//! - `atelier`, `compilation` : compiler des modules sur l'appareil, et le dire à ceux qui le
//!   demandent ;
//! - `archive`, `zip`, `zlib`, `archives` : lire et créer des archives, pour l'atelier et pour les
//!   modules ;
//! - `noyau`, `contrat` : les charger à chaud, les faire vivre et les remplacer ;
//! - `credits` : les auteurs et les licences de ce que Reflow reprend ;
//! - `demarrer` : le menu démarrer, et leur classement par catégorie ;
//! - `descriptif` : leur `module.json`, titre, version et ce qu'ils ouvrent ;
//! - `fenetres`, `surfaces`, `interface` : leurs fenêtres, leur découpage, leurs éléments ;
//! - `texte_long`, `presse` : le texte de plusieurs lignes, et le presse-papiers ;
//! - `icones`, `svg` : les icônes, des fichiers que l'on change sans rien compiler ;
//! - `guet` : surveiller leurs fichiers, tant que Reflow est à l'écran ;
//! - `tnt`, `gestes`, `potentiometre` : leurs gestes, et le bouton rond qui en vient ;
//! - `entrees` : les manettes, et qui les reçoit ;
//! - `graphique`, `toiles` : leurs images, ce que le module demande et ce qu'OpenGL en fait ;
//! - `son`, `mixage` : leurs sons, additionnés dans une seule sortie, et la table de mixage ;
//! - `reseau` : leurs connexions, tenues par Android ;
//! - `veille` : la notification permanente, pour continuer hors de l'écran ;
//! - `pannes`, `versions` : la faute notée, le module figé, la version précédente ;
//! - `dessus` : les menus et les questions des modules, par-dessus tout ;
//! - `reveils` : quelle fenêtre redessiner ; `mesure` : ce que coûte une image ;
//! - `app` : l'application elle-même, à adapter.

pub mod acces;
pub mod android;
pub mod app;
pub mod archive;
pub mod archives;
pub mod atelier;
#[cfg(test)]
mod banc;
pub mod clavier;
pub mod compilation;
#[path = "../modules/contrat.rs"]
pub mod contrat;
pub mod credits;
pub mod demarrer;
pub mod descriptif;
pub mod dessus;
pub mod draw;
pub mod entrees;
pub mod fenetres;
pub mod fichiers;
pub mod gestes;
pub mod gles;
pub mod graphique;
pub mod guet;
pub mod icones;
pub mod interface;
pub mod math;
pub mod mesure;
pub mod mixage;
pub mod noyau;
pub mod pannes;
pub mod pilote;
pub mod potentiometre;
pub mod presse;
pub mod reglages;
pub mod reseau;
pub mod reveils;
pub mod renderer;
pub mod shell;
pub mod son;
pub mod surfaces;
pub mod svg;
pub mod text;
pub mod texte_long;
pub mod tnt;
pub mod toiles;
pub mod ui;
pub mod veille;
pub mod versions;
pub mod widgets;
pub mod zip;
pub mod zlib;
