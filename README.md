# Reflow

Un environnement de bureau pour tablette Android, écrit en Rust : une barre des tâches, un menu
démarrer, des fenêtres, et des **modules** que Reflow compile elle-même, sur la tablette. On change
le code d'un module, on le recompile, et il est remplacé sans fermer sa fenêtre ni perdre son état.

![Reflow sur une tablette : le menu démarrer, un jeu, la radio et la calculatrice dans leurs fenêtres](docs/apercu.png)

L'APK ne contient qu'un noyau d'environ un mégaoctet et les sources des modules. Un module s'écrit
en Rust, en C ou en C++, dans l'Éditeur de Reflow ou avec l'outil de son choix.

Le projet est jeune, et n'a été essayé que sur une tablette (Android 16) et un téléphone. Pour s'en
servir, il suffit de [télécharger deux fichiers](#installer).

## Ce que fait le noyau

- **Les fenêtres** se partagent tout l'espace (Full flow) ou flottent chacune à sa place (Free
  flow) ; l'une d'elles peut prendre tout l'écran. Leur disposition revient au lancement suivant.
- **L'icône de Reflow**, dans la barre, déplie le menu démarrer : chercher un module, retrouver les
  derniers ouverts, ou parcourir les catégories. En bas du menu, les panneaux Modules et Préférences.
- **La compilation** ne reprend que ce qui a changé. Une erreur s'affiche avec son fichier et sa
  ligne, et l'ancienne version continue de tourner.
- **Une panne** reste celle du module : sa fenêtre dit ce qui s'est passé et propose de le relancer
  ou de revenir à sa version précédente. Si la faute arrête Reflow, elle repart aussitôt.
- **Le contrat** donne aux modules une interface prête à l'emploi, les gestes, les manettes, OpenGL ES 3,
  le son et sa table de mixage, les fichiers, le réseau et le travail en arrière-plan.

## Les modules fournis

| Module | Langage | Ce qu'il fait |
|---|---|---|
| Calculatrice | Rust | les quatre opérations, et les calculs précédents à reprendre |
| Éditeur | Rust | écrire du texte, et des modules que l'on compile sans quitter Reflow |
| Explorateur | Rust | parcourir les fichiers de la tablette, les ouvrir, les ranger, et faire ou défaire des archives |
| Minuteur | C | un compte à rebours, qui sonne même sans fenêtre |
| Clavier de notes | Rust | un clavier de musique, à plusieurs doigts |
| Radio | Rust | les radios d'Internet, même écran éteint |
| L'île aux étoiles | C | un petit jeu en 3D, dont les niveaux sont des fichiers texte |
| Gestes | Rust | essayer les gestes : toucher, glisser, pincer, tourner |
| Manettes | Rust | voir en direct chaque bouton et chaque stick des manettes branchées |
| Pannes | Rust | des pannes provoquées exprès, pour voir comment Reflow se relève |

Ils servent aussi d'exemples. Leurs sources sont posées dans `/sdcard/Reflow/modules/` ; Reflow met
à jour ceux qui n'ont pas été modifiés, et laisse les autres.

## Installer

Il faut une tablette ou un téléphone arm64, sous Android 8 ou plus récent, et 800 Mo de libre le
temps de l'installation. Reflow en garde ensuite un peu plus de la moitié.

1. **Téléchargez** l'APK de la
   [dernière version publiée](https://github.com/s1pierro/reflow/releases/latest), et
   [`outils.tar.gz`](https://github.com/s1pierro/reflow/releases/download/v2.13/outils.tar.gz) (133 Mo).
   Cette archive contient les compilateurs : sans elle, Reflow ne peut charger aucun module.
2. **Installez l'APK.** Android demande d'abord d'autoriser l'installation depuis votre navigateur
   ou votre gestionnaire de fichiers. Google Play Protect peut ensuite afficher « Appli non
   sécurisée bloquée », parce que Reflow vise une version plus ancienne d'Android (la 11) : pour
   continuer, touchez « Installer quand même », car « OK » annule l'installation.
3. **Ouvrez Reflow** et accordez-lui l'accès à tous les fichiers : ses réglages et les sources des
   modules sont dans le dossier `Reflow` du stockage partagé.
4. **Déplacez `outils.tar.gz`** dans ce dossier `Reflow`, avec votre gestionnaire de fichiers, sans
   la décompresser.
5. Dans Reflow, touchez l'icône en bas à gauche, puis **Modules**, puis **« Compiler et charger »**.
   Le bouton dit où en est l'installation. Les modules apparaissent ensuite dans le menu démarrer.

Vous pouvez alors effacer `outils.tar.gz` : Reflow en garde le contenu dans son dossier privé. Les
licences de ces outils sont dans l'archive, dossier `licences`.

## Construire Reflow soi-même

Utile pour modifier le noyau ; écrire des modules n'en demande pas tant. Tout se fait sur la
tablette, avec [Termux](https://f-droid.org/packages/com.termux/).

**L'APK**, dans Termux :

```bash
pkg install rust aapt apksigner zip unzip curl git openjdk-21 d8
git clone https://github.com/s1pierro/reflow
cd reflow
bash build.sh install
```

Le premier passage télécharge `android.jar` et crée une clé de signature dans
`~/.android/debug.keystore`. Gardez-la : sans elle, Android refusera les mises à jour. Il refusera
de même d'installer votre APK par-dessus celle qui est publiée, signée d'une autre clé : il faut
d'abord désinstaller celle-ci. Le [tutoriel](docs/tutoriel.md) explique chaque étape, avec Templapp
pour exemple.

**Les outils de compilation**, si vous ne voulez pas de l'archive publiée. Le script
`passerelle/reflow-outils` les prend dans Termux et écrit `/sdcard/Reflow/outils.tar.gz` :

```bash
pkg install rust clang lld ndk-sysroot
```

Il se lance depuis un Debian installé dans Termux, qui voit les dossiers de Termux
([comment faire](passerelle/LISEZMOI.md)) :

```bash
bash passerelle/reflow-outils
```

## Écrire un module

Le plus court : dans l'Éditeur, menu Fichier, « Nouveau module ». À la main, un module est un
dossier de `/sdcard/Reflow/modules/` qui contient :

- `module.rs`, `module.c` ou `module.cpp` ;
- `module.json`, facultatif : son titre, sa version, sa description, sa catégorie ;
- `icone.svg`, facultative : son icône ;
- `pieces/`, facultatif : des morceaux de code remplacés sans toucher aux données du module.

Il décrit sa fenêtre par un texte, puis la remplit à chaque image :

```rust
noyau.decouper("colonnes(page interface 2, reglages interface 1)");

// et dans `dessiner` :
let ui = s.interface();
ui.curseur_entier("Pas", &mut self.pas, 1, 10);
if ui.bouton("Avancer") {
    self.valeur += self.pas;
}
```

Le [guide](modules/guide.md) donne un module complet en Rust et en C. Le
[contrat](docs/contrat.md) décrit tout ce que le noyau et les modules se promettent.

**Un module n'est pas isolé.** Il tourne dans Reflow, avec ses droits : tous les fichiers du
stockage partagé, et le réseau. Ne compilez que du code en lequel vous avez confiance.

## Ce que Reflow range dans `/sdcard/Reflow`

| Fichier | Contenu |
|---|---|
| `modules/` | les sources des modules, le guide et le contrat |
| `icones/` | les icônes, et `usages.txt` qui dit où chacune sert ; à changer librement |
| `interface.txt` | les réglages : thème, tailles, clavier |
| `espace.txt` | l'état des modules et la disposition des fenêtres |
| `atelier.txt` | le compte rendu de la dernière compilation |

Un script, `passerelle/reflow-pilote`, commande aussi Reflow depuis Debian : ouvrir un module,
toucher l'écran, faire une capture. Ce pilotage est coupé tant qu'on ne l'arme pas dans le panneau
Préférences.

## Licence

Reflow est sous licence [PolyForm Noncommercial 1.0.0](LICENSE.md) : libre à utiliser, modifier et
partager, sauf à des fins commerciales. Elle est tirée de
[Templapp](https://github.com/s1pierro/templapp), un modèle d'application du même auteur.

Une partie des icônes vient de collections libres, qui gardent leur propre licence : voir les
[crédits](CREDITS.md), lisibles aussi dans le panneau Préférences.
