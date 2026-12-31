# Reflow

Application Android en Rust, tirée de [Templapp](https://github.com/s1pierro/templapp) 0.2.1
(interface tactile, panneaux, clavier, accès aux fichiers, 3D en OpenGL ES, pilotage
depuis Debian).

- Paquet : `fr.s1pierro.reflow`
- Réglages : `/sdcard/Reflow/interface.txt`
- Pilotage : `passerelle/reflow-pilote` (jeton dans `/sdcard/Reflow/pilote/jeton`)

## Les modules

Reflow compile elle-même ses modules, en Rust, en C et en C++, et les remplace à chaud, sans
Termux : panneau Modules, « Compiler et charger ».

1. Depuis Debian, `passerelle/reflow-outils` prépare la trousse de compilation
   (rustc, clang, lld ; environ 430 Mo) dans `/sdcard/Reflow/outils.tar`. À la première
   compilation, Reflow la déplie dans son dossier privé ; l'archive peut alors être
   effacée.
2. Un module est un dossier de `/sdcard/Reflow/modules/` : `module.rs` (ou `.c`, `.cpp`), ses
   pièces dans `pieces/`, ce qu'elles partagent dans `commun.*`. Deux compteurs servent
   d'exemples ; Reflow les pose s'ils manquent et ne touche jamais à vos fichiers.
3. Seul ce qui a changé est recompilé. Une pièce changée est échangée sans toucher aux
   données ; un module changé reprend de son état sauvé.
4. Les états sont dans `/sdcard/Reflow/espace.txt`, le compte rendu de la dernière
   compilation dans `/sdcard/Reflow/atelier.txt`.

Le contrat entre Reflow et ses modules est décrit dans [docs/contrat.md](docs/contrat.md), avec
l'ordre dans lequel il s'écrit. Aujourd'hui : la vie d'un module et ses pièces.

## Construire

`bash build.sh` produit `dist/reflow.apk`.

Le tutoriel `docs/tutoriel.md` et la passerelle décrivent la chaîne de construction
en prenant Templapp pour exemple ; ils valent tels quels pour Reflow.
