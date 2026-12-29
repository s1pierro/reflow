# Reflow

Application Android en Rust, tirée de [Templapp](https://github.com/s1pierro/templapp) 0.2.1
(interface tactile, panneaux, clavier, accès aux fichiers, 3D en OpenGL ES, pilotage
depuis Debian).

- Paquet : `fr.s1pierro.reflow`
- Réglages : `/sdcard/Reflow/interface.txt`
- Pilotage : `passerelle/reflow-pilote` (jeton dans `/sdcard/Reflow/pilote/jeton`)

Construire : `bash build.sh` produit `dist/reflow.apk`.

Le tutoriel `docs/tutoriel.md` et la passerelle décrivent la chaîne de construction
en prenant Templapp pour exemple ; ils valent tels quels pour Reflow.
