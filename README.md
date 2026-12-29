# Reflow

Application Android en Rust, tirée de [Templapp](https://github.com/s1pierro/templapp) 0.2.1
(interface tactile, panneaux, clavier, accès aux fichiers, 3D en OpenGL ES, pilotage
depuis Debian).

- Paquet : `fr.s1pierro.reflow`
- Réglages : `/sdcard/Reflow/interface.txt`
- Pilotage : `passerelle/reflow-pilote` (jeton dans `/sdcard/Reflow/pilote/jeton`)

## Les modules (essai de la 0.3)

Reflow compile elle-même de petits modules, en Rust et en C, et les charge à chaud, sans
Termux : panneau Modules, « Compiler et charger ».

1. Depuis Debian, `passerelle/reflow-outils` prépare la trousse de compilation
   (rustc, clang, lld ; environ 415 Mo) dans `/sdcard/Reflow/outils.tar`. À la première
   compilation, Reflow la déplie dans son dossier privé ; l'archive peut alors être
   effacée.
2. Les sources sont dans `/sdcard/Reflow/modules/` : modifiez une phrase, compilez de
   nouveau, la réponse change sans réinstaller l'application.
3. Le résultat est aussi écrit dans `/sdcard/Reflow/atelier.txt`.

Le contrat (`modules/contrat.h`) est provisoire : il sert seulement à cet essai.
Le détail est en tête de `src/atelier.rs`.

## Construire

`bash build.sh` produit `dist/reflow.apk`.

Le tutoriel `docs/tutoriel.md` et la passerelle décrivent la chaîne de construction
en prenant Templapp pour exemple ; ils valent tels quels pour Reflow.
