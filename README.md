# Reflow

Application Android en Rust, tirée de [Templapp](https://github.com/s1pierro/templapp) 0.2.1
(interface tactile, panneaux, clavier, accès aux fichiers, 3D en OpenGL ES, pilotage
depuis Debian).

- Paquet : `fr.s1pierro.reflow`
- Réglages : `/sdcard/Reflow/interface.txt`
- Pilotage : `passerelle/reflow-pilote` (jeton dans `/sdcard/Reflow/pilote/jeton`)

## Les modules

Pour en écrire un : [modules/guide.md](modules/guide.md), que Reflow pose aussi dans
`/sdcard/Reflow/modules/`.

Reflow compile elle-même ses modules, en Rust, en C et en C++, et les remplace à chaud, sans
Termux : panneau Modules, « Compiler et charger ». Le panneau montre une ligne par module ; la
toucher la déplie. Un module qui ne compile pas ou qui est en panne y passe en tête, déjà déplié.

1. Depuis Debian, `passerelle/reflow-outils` prépare la trousse de compilation
   (rustc, clang, lld ; environ 430 Mo) dans `/sdcard/Reflow/outils.tar`. À la première
   compilation, Reflow la déplie dans son dossier privé ; l'archive peut alors être
   effacée.
2. Un module est un dossier de `/sdcard/Reflow/modules/` : `module.rs` (ou `.c`, `.cpp`), ses
   pièces dans `pieces/`, ce qu'elles partagent dans `commun.*`. Un carnet,
   un minuteur, une radio, un explorateur de fichiers, un éditeur de texte, une calculatrice, deux compteurs, un essai des gestes, un clavier de notes, un petit jeu et des pannes provoquées
   exprès servent d'exemples ; Reflow les pose s'ils manquent, et
   les met à jour tant qu'ils sont restés tels quels. Un dossier que vous avez modifié n'est jamais touché.
3. Seul ce qui a changé est recompilé. Une pièce changée est échangée sans toucher aux
   données ; un module changé reprend de son état sauvé.
4. Un module décrit sa fenêtre par un texte, puis la remplit à chaque image :

   ```rust
   noyau.decouper("colonnes(page interface 2, reglages interface 1)");
   // et dans `dessiner` :
   let ui = s.interface();
   ui.curseur_entier("Pas", &mut self.pas, 1, 10);
   if ui.bouton("Avancer") { self.valeur += self.pas; }
   ```

   Les fenêtres se partagent tout l'espace (Full flow) ou flottent chacune à sa place (Free
   flow) ; le mode se choisit dans le panneau Interface. Toucher le titre d'une fenêtre, dans
   sa barre du bas, ouvre son menu : ce qu'elle montre, la partager en deux, lui donner tout
   l'écran, la fermer. Toutes peuvent se fermer : la maison, dans la barre du bas, rouvre
   l'Accueil et ses modules, et en Free flow le réduit ou le ramène devant. Le geste Retour sort du plein écran. Sa
   poignée, au coin, la redimensionne.
5. Les états et la disposition des fenêtres sont dans `/sdcard/Reflow/espace.txt`, le compte rendu de la dernière
   compilation dans `/sdcard/Reflow/atelier.txt`. Au lancement, les modules déjà compilés
   reviennent seuls, avec les fenêtres laissées ouvertes.

6. Les sons des modules passent par un mixeur : le haut-parleur de la barre du bas ouvre la table
   de mixage, avec le volume de l'ensemble, de chaque module et de ses entrées.
7. Un module en panne n'emporte pas les autres. Si sa faute arrête Reflow, elle repart aussitôt,
   et sa fenêtre dit ce qui s'est passé : le relancer, revenir à sa version précédente, ou le
   fermer. S'il ne rend plus la main, Android propose de relancer Reflow sans lui.

Le contrat entre Reflow et ses modules est décrit dans [docs/contrat.md](docs/contrat.md), avec
l'ordre dans lequel il s'écrit. Aujourd'hui : la vie d'un
module, ses pièces, sa fenêtre, ses éléments d'interface, ses gestes, ses images, ses sons, ses
pannes et son applet dans la barre du bas.

## Construire

`bash build.sh` produit `dist/reflow.apk`.

Le tutoriel `docs/tutoriel.md` et la passerelle décrivent la chaîne de construction
en prenant Templapp pour exemple ; ils valent tels quels pour Reflow.
