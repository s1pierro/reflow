# Le contrat entre le noyau et les modules

Document de travail. Rien n'est codé tant qu'un point n'est pas accepté. Ce qui est écrit se
lit dans `modules/contrat.h` et `modules/contrat.rs` : contrat 5, depuis la 0.7. Pour écrire un
module, commencer par `modules/guide.md`.

| Point | Sujet | État |
|---|---|---|
| 1 | La vie d'un module | accepté le 2026-12-29 |
| 1 bis | Les pièces d'un module | accepté le 2026-12-29 |
| 2 | Les surfaces d'un module (subflow) | accepté le 2026-12-29 |
| 3 | L'interface commune : boutons, textes, curseurs | accepté le 2026-12-29 |
| 4 | La surface graphique et l'accélération matérielle | accepté le 2026-12-29 |
| 5 | Les gestes : TnT, pièce du système | accepté le 2026-12-29 |
| 6 | Les fenêtres : Full flow, Free flow, plein écran | accepté le 2026-12-29 |
| 7 | Les pannes | accepté le 2026-12-29 |
| 8 | Le son : le mixeur, pièce du système | accepté le 2026-12-31 |

## 1. La vie d'un module

### Les mots

- **Module** : un programme compilé par Reflow, en Rust, en C ou en C++. Il a un nom.
- **Exemplaire** : un module en marche, avec une fenêtre ou sans (point 2). Un module ouvert
  deux fois a deux exemplaires, qui ne partagent que le code.
- **État** : ce qu'un exemplaire veut retrouver plus tard (page affichée, zoom, choix en
  cours). Les données volumineuses vont dans des fichiers du module, pas dans l'état.

### Les étapes

1. **Charger.** Le noyau ouvre la bibliothèque et lit la fiche du module : numéro de
   contrat, nom, titre, version. Un autre numéro de contrat est refusé.
2. **Créer.** Le noyau demande un exemplaire et lui donne son dernier état, ou un état
   vide. Le module peut refuser.
3. **Vivre.** Dessin, gestes, fenêtre : points 2 à 6.
4. **Sauver.** Le noyau demande l'état et l'écrit lui-même sur le disque : quand Reflow
   passe à l'arrière-plan (Android peut ensuite l'arrêter sans prévenir) et avant un
   remplacement.
5. **Détruire.** L'exemplaire rend sa mémoire et arrête ses fils d'exécution.

### Remplacer un module par une version plus récente

1. Reflow compile. En cas d'erreur, rien ne change : l'ancienne version continue.
2. Elle charge la nouvelle version et vérifie sa fiche.
3. Elle sauve l'état de chaque exemplaire de l'ancienne version.
4. Elle crée les nouveaux exemplaires avec ces états.
5. Si tous sont créés, les fenêtres passent à la nouvelle version et les anciens
   exemplaires sont détruits. Si un seul refuse, les nouveaux sont détruits et l'ancienne
   version reste en place.

Deux conséquences :

- l'ancienne et la nouvelle version coexistent un instant : un module ne doit pas
  supposer qu'il est seul à tenir un fichier ou le son ;
- le code de l'ancienne version reste en mémoire jusqu'à la fermeture de Reflow. Le
  retirer ferait tomber l'application si un fil l'utilisait encore.

### Les règles

- Le noyau appelle un module depuis un seul fil, un appel à la fois. Un travail long se
  fait dans un fil du module, qui prévient le noyau quand il a fini.
- La mémoire ne change jamais de mains : celui qui l'a prise la rend. Un texte reçu n'est
  valable que pendant l'appel.
- Le contrat grandit par la fin. Chaque table dit sa taille : un ajout ne demande pas de
  recompiler les anciens modules. Le numéro ne change que si une fonction existante change.

### La forme en C

```c
#include <stddef.h>
#include <stdint.h>

/* Un texte UTF-8, sans zéro final */
typedef struct { const char *debut; size_t taille; } ReflowTexte;

/* À l'exemplaire du module : le noyau n'en connaît que l'adresse */
typedef struct ReflowExemplaire ReflowExemplaire;

/* Ce que le noyau offre ; complété par les points suivants */
typedef struct ReflowNoyau ReflowNoyau;
struct ReflowNoyau {
    uint32_t contrat, taille;
    /* Demande une nouvelle image ; permise depuis n'importe quel fil */
    void (*reveiller)(void);
    /* La ligne d'état de l'exemplaire (point 6) */
    void (*ligne)(const ReflowNoyau *noyau, ReflowTexte texte);
    /* Déclare l'exemplaire en panne (point 7) : le noyau l'abandonne dès que l'appel en
     * cours finit */
    void (*panne)(const ReflowNoyau *noyau, ReflowTexte raison);
    /* Donne les réglages de départ, pour la prochaine ouverture */
    void (*retenir)(const ReflowNoyau *noyau, ReflowTexte reglages);
};

typedef struct {
    uint32_t contrat, taille;
    ReflowTexte nom, titre, version;
    /* Rend NULL pour refuser */
    ReflowExemplaire *(*creer)(const ReflowNoyau *noyau, ReflowTexte etat);
    /* Donne l'état en appelant `ecrire`, en une ou plusieurs fois */
    void (*sauver)(ReflowExemplaire *e, void (*ecrire)(void *sortie, ReflowTexte t), void *sortie);
    void (*detruire)(ReflowExemplaire *e);
    /* Remplit une surface de la fenêtre (points 2 et 3) ; NULL pour un module sans fenêtre */
    void (*dessiner)(ReflowExemplaire *e, const ReflowSurface *s);
    uint32_t options;           /* REFLOW_UNIQUE, ou rien */
    ReflowTexte ouvre;          /* les types de fichiers qu'il ouvre (point 10), ou rien */
    /* Met fin à son travail en cours (point 6) ; false ou NULL, Reflow ferme l'exemplaire */
    bool (*arreter)(ReflowExemplaire *e);
} ReflowModule;

enum { REFLOW_UNIQUE = 1 };

/* Le seul symbole que le noyau cherche */
const ReflowModule *reflow_module(void);
```

### Décidé

- **Plusieurs fenêtres pour un module** : oui, chacune avec son propre état. Sauf s'il se
  déclare **unique** dans sa table : l'ouvrir encore ramène alors la fenêtre qui existe, ou la
  rouvre. S'il en avait déjà plusieurs quand il le devient, elles restent, mais aucune ne s'ajoute.
- **L'état est du texte** `clé = valeur`, comme `interface.txt`. Il se lit et se corrige à
  la main ; une clé inconnue est ignorée, une clé absente prend sa valeur par défaut, donc
  une nouvelle version relit l'état de l'ancienne.
- **Fermer une fenêtre oublie son état**, sauf si le module continue sans elle (point 6). Quitter
  Reflow, au contraire, garde les fenêtres ouvertes et leurs états.
- **Les réglages de départ** ne s'oublient pas. Un module les donne par `retenir`, sous la forme
  d'un état ; Reflow les écrit dans `espace.txt`, et les donne à `creer` la prochaine fois qu'on
  ouvre le module, à la place d'un état vide. Ils sont communs à ses exemplaires : les derniers
  donnés l'emportent, et ceux déjà ouverts ne changent pas. « Relancer sans son état » les ignore.
- **Un exemplaire sans fenêtre** se voit et s'arrête depuis le panneau Modules.

## 1 bis. Les pièces d'un module

Une **pièce** est un morceau de module compilé à part et remplacé à chaud sans toucher au
reste. Un module en a zéro, une ou plusieurs : on ne découpe que ce qu'on retouche souvent.

### L'exemple du jeu

```
modules/jeu/
  commun.h              la forme des données et des fonctions partagées
  module.c              la fenêtre et toutes les données : joueur, vitesse, monde
  pieces/deplacement.c  calcule la nouvelle position du joueur
  pieces/monde.c        répond aux questions de collision
  pieces/affichage.c    prépare l'image
```

À chaque image, le module appelle `deplacement`, qui interroge `monde`, puis `affichage`.
En Rust, les fichiers finissent en `.rs`.

### Les règles

- **Une pièce ne garde aucune donnée.** Tout appartient à l'exemplaire du module, qui le
  prête le temps d'un appel. Pour remplir une liste, la pièce écrit dans la mémoire que le
  module lui donne.
- **Une pièce se demande au noyau, par son nom, à chaque image** (ou au début de chaque
  travail, dans un fil). Garder la réponse, ou une adresse de fonction dans les données,
  ferait continuer l'ancienne version.
- **Chaque fonction d'une pièce reçoit d'abord le noyau.** Elle peut ainsi demander une autre
  pièce, et déclarer une panne : une erreur ne peut pas passer d'un morceau à l'autre, chacun
  rattrape les siennes et rend une valeur vide.
- **Tout ce qui est partagé est décrit dans `commun`** : les données et les fonctions de
  chaque pièce. Un module et ses pièces écrits dans des langages différents tiennent un
  `commun` par langage, à garder identiques.
- **Les grandes boucles restent dans une pièce.** Quelques milliers d'appels d'une pièce à
  l'autre par image ne coûtent rien de sensible ; un appel par triangle, si.

### Charger et remplacer

- Un module ne s'ouvre que si toutes ses pièces sont compilées et chargées.
- **Une pièce a changé** : Reflow ne compile qu'elle et l'échange entre deux images. Les
  données ne bougent pas : aucun état à sauver ni à relire.
- **Plusieurs pièces ont changé** : elles sont échangées ensemble. Si l'une ne compile pas,
  aucune n'est échangée.
- **`commun` a changé** : la forme des données n'est plus la même. Reflow recompile le module
  et toutes ses pièces, puis suit le remplacement complet du point 1, par l'état sauvé. Ce
  qui n'est pas dans l'état repart à neuf.
- **Le module lui-même a changé** : remplacement du point 1 ; les pièces restent en place.

### La forme en C

Ce que le contrat ajoute :

```c
/* Rendue par une pièce, avec la table de fonctions décrite dans `commun` */
typedef struct {
    uint32_t contrat, taille;
    ReflowTexte nom;
    const void *fonctions;
} ReflowPiece;

/* Le seul symbole que le noyau cherche dans une pièce */
const ReflowPiece *reflow_piece(void);
```

Et, à la fin de `ReflowNoyau` :

```c
    /* La table de fonctions de la pièce en place, ou NULL si ce module n'a pas de pièce de
     * ce nom. `noyau` est celui que l'exemplaire a reçu à sa création. */
    const void *(*piece)(const ReflowNoyau *noyau, ReflowTexte nom);
```

### Décidé

- **Les pièces d'un module sont à lui seul**, rangées dans son dossier.
- **Ce qui sert à plusieurs modules est une pièce du système**, fournie par Reflow :
  l'interface commune, les surfaces, les gestes TnT. Un module la demande au noyau par son
  nom, comme les siennes ; ces noms commencent par `reflow.`.

## 2. Les surfaces d'un module (subflow)

Un module n'a pas d'affichage par lui-même : il peut travailler sans fenêtre. Pour se
montrer, il demande des surfaces à une pièce du système, `reflow.surfaces` : sa fenêtre
s'ouvre alors.

### Le découpage

- Une fenêtre est découpée en **surfaces** qui se touchent sans jamais se recouvrir : le
  comportement Full flow, à l'intérieur de la fenêtre.
- Le module décrit ce découpage par un arbre. Pour chaque surface il donne son nom, sa
  nature, sa part de l'espace et si elle est redimensionnable.
- Le noyau calcule les rectangles et les refait quand la fenêtre change de taille.

### Les natures

- **Interface** : boutons, textes, curseurs, listes, dessinés par Reflow dans le thème
  commun (point 3).
- **Graphique** : une image calculée par le processeur graphique (point 4).
- D'autres pourront s'ajouter sans changer les modules existants.

Toutes reçoivent les gestes TnT, en coordonnées de la surface (point 5).

### L'arbre

Un texte, le même en Rust, en C et en C++, donné à `reflow.surfaces` :

```
colonnes(
  monde graphique 3,
  lignes(
    vie interface 1 fixe,
    reglages interface 2
  ) 1
)
```

- `colonnes` place les surfaces côte à côte, `lignes` l'une sous l'autre. Elles peuvent en
  contenir plus de deux, et s'emboîter.
- **Le nombre est la part**, comparée à celles des voisines : ici le monde prend trois
  quarts de la largeur, et `reglages` deux tiers de la hauteur restante.
- **Une surface est redimensionnable**, sauf si elle porte le mot `fixe`. La limite entre
  deux voisines se déplace du doigt si les deux sont redimensionnables. Ici, celle du monde
  se déplace, celle entre `vie` et `reglages` non.
- Les parts du module sont celles de départ. Celles que l'utilisateur a changées sont
  retenues par le noyau, sous le nom de la surface, avec l'état. Deux touches rapides sur la
  limite rendent les parts du module.
- **Une taille peut remplacer la part** : `barre interface 56dp` garde sa hauteur quelle que
  soit la fenêtre. Une telle surface n'est pas redimensionnable.
- Le module peut donner un autre arbre à tout moment : une surface de même nom et de même
  nature est gardée. Un arbre illisible est refusé et laisse l'ancien en place.

### La forme en C

```c
/* `reflow.surfaces`. Rend false si l'arbre est refusé ; le panneau Modules dit pourquoi */
bool (*decouper)(const ReflowNoyau *noyau, ReflowTexte arbre);

/* Prêtée au module pendant l'appel de `dessiner`, une fois par surface et par image */
typedef struct {
    uint32_t contrat, taille;
    ReflowTexte nom;         /* celui de l'arbre */
    float largeur, hauteur;  /* en dp */
} ReflowSurface;
```

- Sans nombre, la part vaut 1. Un groupe peut aussi être `fixe` ou avoir une taille en dp.
- Une surface gardée après l'appel, ou utilisée depuis un autre fil, est ignorée sans dommage.

### Le calque d'interface

Une surface graphique peut porter un calque d'interface : des boutons et des textes posés
par-dessus l'image, au style commun. Le doigt va d'abord aux éléments du calque ; partout
ailleurs, il va à la surface graphique. Les surfaces, elles, ne se recouvrent pas.

Les éléments sont ceux de `reflow.interface`, appelés sur la surface graphique. Ils s'empilent
depuis le coin en haut à gauche, ou depuis l'endroit donné par `placer`, sur un voile qui les
sépare de l'image. Un calque ne défile pas.

## 3. L'interface commune

La pièce du système `reflow.interface` remplit les surfaces d'interface et les calques :
l'équivalent de GTK pour Reflow.

### Un seul style

Un module dit **quoi** montrer, jamais de quelle couleur ni de quelle taille. Reflow dessine
avec le thème, l'accent, l'échelle du texte et l'arrondi choisis par l'utilisateur : les
changer change toutes les fenêtres d'un coup. Un dessin personnel se fait dans une surface
graphique.

### Décrire, et recevoir la réponse aussitôt

Quand une surface est à dessiner, le noyau appelle le module, qui énumère ses éléments. Chacun
répond sur place : le bouton dit s'il vient d'être touché, le curseur change la valeur qu'on
lui a prêtée.

```c
ui->section(s, T("Déplacement"));
ui->curseur(s, T("Vitesse"), &jeu->vitesse, 1, 10);
if (ui->bouton(s, T("Recommencer"))) recommencer(jeu);
```

GTK fait autrement : le module crée des objets une fois, puis y attache des fonctions à
rappeler. Ces adresses de fonctions resteraient celles de l'ancienne version après un
remplacement à chaud, ce qu'interdit le point 1 bis.

Le noyau n'appelle le module que s'il y a une raison : un doigt, un changement de taille, un
réveil demandé par le module. Sinon, rien ne se calcule. Depuis la 1.2, cela vaut fenêtre par
fenêtre : celle à qui rien n'est arrivé garde son dernier dessin, reposé sans appeler son module,
et une fenêtre couverte par une autre n'est pas dessinée. Un module qui change sans qu'on le
touche doit donc appeler `reveiller` : sa fenêtre, et elle seule, se redessine. La fonction garde
la même signature : chaque exemplaire reçoit la sienne.

### La disposition

- Dans une surface d'interface, les éléments s'empilent et la surface défile d'elle-même s'ils
  dépassent. Une **rangée** en met plusieurs côte à côte.
- Dans un calque, un groupe d'éléments se pose dans un coin ou contre un bord.

### Les éléments

- **Depuis la 0.5** : titre de section, paragraphe, bouton, bouton à icône, interrupteur,
  curseur, ligne de liste, onglets.
- **D'après Forg** : potentiomètre rond (ci-dessous).
- **D'après Flow** : rubrique repliable, molettes pour une valeur précise.
- **Depuis la 1.0** : rangée, champ de texte, menu, question à confirmer.
- **Depuis la 1.4** : grand texte.
- **Depuis la 1.9** : texte long.
- **Depuis la 2.3** : ligne avec icône et détail.
- **Depuis la 2.5** : menu avec icônes.

### Ce qui s'ajoute à la 1.0

- **Rangée** : le module donne la part de chaque élément ; le suivant de la dernière revient à
  la ligne. Un libellé trop long est coupé, il ne passe pas chez le voisin.
- **Champ de texte** : une seule ligne. Le module garde son texte ; le curseur et le clavier
  sont au noyau. Vide, il montre son libellé. Entrée ferme le clavier et le dit au module. Si
  le clavier le cache, la surface défile jusqu'à lui ; un calque, qui ne défile pas, non.
- **Menu** : une ligne qui montre le choix en cours et déplie la liste par-dessus tout. Le même
  élément sert aux actions, où rien ne reste choisi.
- **Molettes** : une valeur positive, neuf chiffres au plus. Chaque chiffre tourne de 9 à 0 sans
  toucher aux autres. Si la place manque, le libellé rétrécit un peu, puis passe au-dessus.
- **Rubrique** : c'est le module qui retient si elle est dépliée, donc son état peut le garder.
- **Question** : elle se montre tant que le module la demande. Toucher à côté, ou Retour, c'est
  non. Une seule liste ou question se montre à la fois, et l'ouvrir ferme le clavier.

### Le grand texte

Un résultat, une heure, un compte à rebours : ce qui se lit de loin. Le module donne le texte et
son côté (gauche, centre, droite), Reflow choisit la taille : deux fois et demie le texte courant,
puis trois paliers plus petits si la largeur manque, puis plusieurs lignes. Une ligne seule garde
la même hauteur à tous les paliers, et même vide : ce qui suit ne bouge pas.

### Le texte long

Un texte de plusieurs lignes, pour des notes ou du code. Le module garde le texte ; le curseur, la
sélection et le défilement sont au noyau, qui les retient tant que Reflow est ouvert.

- **Sa hauteur** se compte en lignes ; à zéro, il prend tout ce qui reste de la surface, jusqu'à ses
  bords et sans cadre. Dans une rangée ou un calque, il garde son cadre et ses marges.
- **Deux options** : les numéros de ligne, et la chasse fixe. En chasse fixe, Entrée garde les
  espaces du début de la ligne.
- **Toucher** place le curseur et ouvre le clavier. Glisser fait défiler ; un texte de plus de deux
  hauteurs a aussi une poignée à droite.
- **Un appui long**, ou deux touches rapides, choisit un mot. Deux poignées étendent la sélection,
  et une barre propose Couper, Copier, Coller et Tout. L'appui long n'ouvre pas le clavier. Loin
  d'un mot, ou en touchant le curseur, la barre ne propose que Coller et Tout.
- **Retour** défait la sélection, puis ferme le clavier.
- **Le presse-papiers** est celui d'Android. Un texte qu'il refuse, trop long, se colle quand même
  dans Reflow.

Une ligne trop large passe à la suivante, sans rien changer au texte. Le module reçoit le texte
entier à chaque frappe. Reflow n'offre pas d'annulation : un module peut garder les textes d'avant.

### Coller depuis le clavier

Le bandeau du clavier porte un bouton qui écrit le presse-papiers au curseur, ou à la place de la
sélection. Un champ d'une ligne en garde 2000 caractères, et ses retours à la ligne deviennent des
espaces. Un module n'a rien à faire. AZERTY ou QWERTY se choisit dans le panneau Préférences, onglet
Toucher.

### Le clavier flottant

Il se pose à côté du champ touché : dessous, dessus, à droite ou à gauche, le premier côté où il
tient. Tiré par son bandeau, il reste où on l'a mis jusqu'au champ suivant. Flottant ou en bas de
l'écran, son fond a la couleur d'accent.

### Se faire reconnaître

Un élément est reconnu d'une image à l'autre à son libellé ; deux boutons du même nom, à leur
ordre. Un libellé qui change pendant que le doigt est posé fait perdre le geste : mettre une
valeur changeante dans un paragraphe, pas dans le nom d'un bouton.

Un curseur s'arrête sur des valeurs rondes, une centaine environ entre ses bornes : ce qui est
affiché est la valeur exacte. `curseur_entier` ne donne que des nombres entiers. Un toucher le place
quand le doigt se lève, un glissement de côté le tire ; vers le haut ou le bas, la page défile et la
valeur ne change pas.

### Le potentiomètre rond

Il règle une valeur sur plusieurs ordres de grandeur d'un seul geste.

1. Au repos, un bouton rond montre la valeur.
2. Le doigt le **saisit au centre** : des anneaux apparaissent autour. Au centre, rien ne
   change.
3. Le doigt s'éloigne : le **rayon choisit le palier**, un anneau par puissance de dix (10, 1,
   0,1…), le plus grand près du centre. Le chiffre réglé est mis en évidence.
4. Le doigt **tourne autour du centre** : un tour vaut dix crans, soit un cran du palier
   au-dessus. Dans le sens des aiguilles d'une montre, la valeur monte.
5. On change d'anneau sans lever le doigt ; les chiffres déjà réglés sont gardés. Lever le
   doigt garde la valeur.

Le module donne le plus petit palier, leur nombre, et les bornes s'il y en a :

```c
ui->potentiometre(s, T("Échelle"), &jeu->echelle, 0.01, 4, 0.01, 100);
```

## 4. La surface graphique et l'accélération matérielle

La pièce du système `reflow.graphique` donne au module le processeur graphique, par
OpenGL ES (3.2 sur la tablette). Le module prépare, le noyau fait exécuter.

### Ce que le module confie au noyau

- **Maillage** : des points et leurs triangles. Un point a une place, une normale pour la
  lumière, une place dans l'image et une teinte.
- **Image** : une texture, ou une image calculée qui servira plus loin (ombres, reflets).
- **Nuanceur** : le petit programme, en texte GLSL, qui place les points et colore les
  pixels. Reflow en fournit de tout prêts : couleur unie, éclairé, texturé. Ceux du module
  sont des fichiers, `nuanceurs/<nom>.glsl`, demandés par leur nom.

Le noyau les garde sur la carte graphique et rend un **numéro** pour chacun. Le module retient
ce numéro dans ses données, comme n'importe quel nombre.

### Dessiner une image

```c
g->commencer(s, camera, ciel, 1);
g->dessiner(s, jeu->terrain, REFLOW_NUANCEUR_TEXTURE, position, blanc, jeu->herbe, NULL);
g->dessiner(s, jeu->voiture, REFLOW_NUANCEUR_ECLAIRE, voiture, rouge, 0, NULL);
```

- Une image se fait en une ou plusieurs **passes**. `commencer_image` remplit une image
  calculée, qui sert ensuite comme une autre ; `commencer` sans ciel dessine par-dessus la
  passe précédente, pour une petite carte ou un viseur.
- Le module redit toute l'image à chaque appel. Le noyau la compare à la précédente :
  pareille, elle n'est pas recalculée.

- Chaque surface graphique est calculée dans **une image à elle**, que le noyau pose ensuite
  dans la fenêtre. Un module ne peut pas déborder chez le voisin, et une surface qui n'a pas
  changé n'est pas recalculée.
- Le module peut demander une image **plus petite que la surface**, agrandie à l'affichage :
  moins nette, mais plus rapide. C'est la `finesse` donnée à `commencer`.
- Il choisit le rythme : à la demande, ou en continu pour un jeu, en appelant `animer`, qui
  donne le temps écoulé. Une surface cachée n'est jamais calculée.

### Et le remplacement à chaud

- **Pièce échangée** (`affichage`) : les numéros restent valables, rien n'est rechargé.
- **Module remplacé** : le nouvel exemplaire redonne ses maillages et ses images ; le noyau
  libère ceux de l'ancien. Un module ne peut donc pas en oublier.
- **Nuanceur** : c'est du texte. Il se change sans rien compiler dans l'atelier ; s'il est
  refusé, l'ancien reste et l'erreur s'affiche.
- **Contexte graphique perdu** (Android peut le reprendre) : le noyau recrée l'exemplaire avec
  son état, comme pour un remplacement. Le module n'a rien à prévoir.
- **Ce qui est refusé** (un numéro inconnu, un nuanceur faux) s'affiche au bas de la fenêtre et
  dans le panneau Modules, jusqu'à ce que ce soit corrigé.

### L'accès direct

Un moteur déjà écrit pour OpenGL, comme celui de WhiteRoom, ne tient pas dans ces commandes
sans être réécrit. Une seconde voie lui donnerait les fonctions d'OpenGL et l'image de sa
surface. En échange, une erreur peut abîmer l'affichage de tout Reflow, et le noyau ne peut
plus libérer ce que le module oublie.

Décidé : les commandes d'abord. L'accès direct est prévu, mais ne sera écrit que lorsqu'un
module en aura besoin.

## 5. Les gestes : TnT

La pièce du système `reflow.tnt` transforme les doigts en gestes. Reflow s'en sert elle-même
pour l'interface commune, les limites entre surfaces et les fenêtres : partout, le même geste
se fait de la même façon. Point de départ : `src/gestes.rs` de Flow, porté de tnt.js.

### Les zones

- Une surface graphique est une **zone** à elle seule. Le module peut en déclarer plusieurs,
  par exemple la moitié gauche pour marcher et la droite pour regarder.
- Chaque zone suit ses propres doigts : deux zones servent en même temps, une par pouce.
- Un doigt appartient à la zone où il s'est posé jusqu'à ce qu'il se lève, même s'il en sort.
- Les éléments du calque d'interface passent avant les zones.

### Les gestes

| Geste | Quand | Ce qu'il dit |
|---|---|---|
| tap, appui, appui long | au lever, selon la durée | la place, l'intensité, la précision |
| saisie | le doigt glisse | début, déplacement, fin : la place, le chemin, la vitesse |
| pincement | deux doigts | l'échelle, l'angle, le centre et son déplacement |
| annulation | cinq doigts, ou remplacement du module | le geste en cours ne compte pas |

La vitesse vient de Forg : elle permet de lancer un objet ou de laisser glisser une carte.
L'angle est nouveau : tourner une carte ou un modèle à deux doigts.

### Les lire

Au moment de dessiner, le module lit les gestes reçus depuis la fois précédente, dans l'ordre :

```c
ReflowGeste q;
t->zone(s, REGARDER, largeur / 2, 0, largeur / 2, hauteur, 0);
while (t->suivant(s, REGARDER, &q))
    if (q.nature == REFLOW_SAISIE) tourner(&jeu->camera, q.dx, q.dy);
```

Les longueurs sont en dp, depuis le coin de la surface. Le déplacement, l'échelle et l'angle
disent ce qui a changé depuis le geste précédent : le module les ajoute, ou multiplie, sans
rien retenir de plus. Un geste non lu à une image est perdu.

Aucune fonction à rappeler : une pièce échangée pendant un geste le continue.

### Les réglages

Les durées et les distances sont celles de l'utilisateur, communes à toutes les fenêtres et
gardées dans `interface.txt`. Le retour visuel (contact, durée, curseur) est dessiné par
Reflow.

### Au choix de chaque zone

- **Le curseur déporté** : utile pour dessiner ou placer un point, que le doigt ne cache
  plus ; gênant pour tourner une caméra. Une zone le demande ; sinon la saisie reste sous le
  doigt.
- **Les doigts bruts** : la place de chaque doigt posé, sans interprétation, pour un clavier
  de piano ou un manche tactile. Une telle zone ne reçoit pas de gestes, et cinq doigts n'y
  annulent rien.

## 6. Les fenêtres

Les fenêtres sont au noyau. Un module remplit la sienne par des surfaces (point 2) ; il ne
sait ni où elle est, ni comment elle est rangée. Un exemplaire a une fenêtre au plus.

### Trois façons d'être à l'écran

- **Full flow** : les fenêtres se partagent tout l'espace, sans se recouvrir.
- **Free flow** : chacune flotte à sa place, comme sur un bureau, et peut être réduite dans la
  barre des tâches. Celle-ci a une icône par module et un segment par fenêtre.
- **Plein écran** : une seule fenêtre prend tout l'écran, sans sa barre ni celle de Reflow.
  Les autres restent ouvertes, mais ne sont plus calculées. En sortir remet tout en place.

L'utilisateur choisit entre Full flow et Free flow pour toute l'application. Un module n'a
rien à faire pour marcher dans les deux.

### Ce que le module dit

- **Une ligne d'état**, montrée dans la barre de sa fenêtre, à côté de son nom.
- **Une taille minimale**, s'il lui en faut une. C'est un souhait : si la place manque, le
  noyau fait au mieux.
- **Une demande de plein écran**, ou de sortie. Le prendre doit répondre à une touche dans sa
  fenêtre, pendant `dessiner` : sinon, un module qui le redemanderait sans cesse empêcherait d'en
  sortir. Le menu de la fenêtre le propose aussi.
- **« Travail non enregistré »** : fermer une fenêtre oublie son état (point 1), donc Reflow
  demande confirmation avant de la fermer, ou d'y montrer autre chose.
- **« Je continue sans fenêtre »**, tant qu'il a un travail en cours, comme un minuteur qui
  compte.

### Continuer sans fenêtre

Tant qu'un module le demande, par `arriere_plan`, fermer sa fenêtre n'arrête pas l'exemplaire : il
garde son état, ses fils, ses sons et son applet, et ne dessine plus que le volet de celui-ci.

- **Il retrouve sa fenêtre** par le lien que Reflow ajoute sous le volet de son applet, ou par le
  panneau Modules ; s'il est unique, aussi par l'Accueil. En Free flow, elle revient à la place et
  à la taille qu'elle avait. Lui-même ne peut pas la rouvrir : `decouper` ne fait alors que changer
  l'arbre.
- **Il s'arrête** depuis le panneau Modules, ou de lui-même : quand il dit ne plus rien avoir à
  faire et qu'il n'a pas de fenêtre, Reflow le ferme.
- **Au lancement suivant**, il revient comme il était, sans fenêtre. En panne, il en retrouve une
  pour le dire.
- Fermer sa fenêtre ne perd rien : Reflow ne demande pas de confirmation.

Un module qui ne découpe jamais de surface n'a pas de fenêtre à fermer : il n'a besoin de le
demander que pour continuer hors de l'écran.

### Continuer hors de l'écran

Tant qu'un module a dit `arriere_plan`, avec ou sans fenêtre, une notification permanente d'Android
le montre : son nom, le mot de son applet, sa ligne d'état. C'est à cette condition qu'Android
n'endort pas une application qui n'est plus à l'écran, même tablette en veille.

- **La toucher ramène Reflow.** Elle se retire d'elle-même, le travail fini.
- **« Arrêter » y met fin sans ouvrir Reflow** : un bouton par travail, ou un seul pour tous à partir
  de quatre. Reflow appelle `arreter` : le module cesse son travail et garde sa fenêtre. S'il n'a pas
  cette fonction, ou si elle rend `false`, l'exemplaire est fermé.
- **Écarter Reflow des applications récentes l'arrête**, et ses modules avec elle.
- **Après dix minutes sans rien de neuf** (ni son, ni connexion, ni changement de la ligne d'état
  ou de l'applet), la tablette peut s'endormir ; la notification reste. Un long calcul muet doit
  donc dire où il en est.
- Android demande une fois la permission d'afficher des notifications. Refusée, Reflow continue
  quand même.
- Un module qui ne dit rien peut être endormi dès que Reflow quitte l'écran.

### Ce que le noyau dit

- La fenêtre est visible, cachée, ou en plein écran. Une fenêtre cachée ne dessine plus, mais
  un travail en cours dans le module continue.

### La forme en C

La pièce du système `reflow.fenetre` :

```c
enum { REFLOW_CACHEE = 0, REFLOW_VISIBLE, REFLOW_PLEIN_ECRAN };

typedef struct {
    uint32_t contrat, taille;
    void (*minimum)(const ReflowNoyau *noyau, float largeur, float hauteur);   /* en dp */
    void (*plein_ecran)(const ReflowNoyau *noyau, bool oui);
    void (*non_enregistre)(const ReflowNoyau *noyau, bool oui);
    uint32_t (*vue)(const ReflowNoyau *noyau);
    void (*arriere_plan)(const ReflowNoyau *noyau, bool oui);
} ReflowFenetre;
```

### Sur le disque

`/sdcard/Reflow/espace.txt` retient les fenêtres, leur disposition, les limites déplacées et
l'état de chaque exemplaire, en texte, comme dans Flow. Reflow les rouvre au lancement.

Au lancement, les modules déjà compilés se chargent seuls, sans rien recompiler : « Compiler et
charger » ne sert que si une source a changé. Seules les fenêtres laissées ouvertes reviennent ;
un module n'ouvre la sienne de lui-même que la toute première fois, et s'il est alors le seul
nouveau : à l'installation, le bureau reste vide. Un module en panne reste retenu. Si Reflow s'est
arrêtée dès son lancement sans que le coupable soit connu, elle ne relance aucun module cette
fois-là.

Le plein écran n'est pas retenu : Reflow démarre toujours dans la disposition normale.

### Sortir du plein écran

Par le geste Retour d'Android, que le noyau garde pour lui : un module ne le reçoit pas et ne
peut pas l'empêcher.

Hors du plein écran, Retour ferme ce qui est ouvert par-dessus : question, menu, clavier, volet
d'un applet, panneau.
S'il n'y a rien à fermer, Reflow passe à l'arrière-plan, comme avec le bouton Accueil, sans
s'arrêter.

### Les applets

Un module, même sans fenêtre, peut montrer une icône et un mot dans la barre du bas (lecture
en cours, avancement d'une copie). La toucher ouvre un petit volet, qui est une surface
d'interface.

La pièce du système `reflow.applet` a deux fonctions, permises depuis n'importe quel fil :
`montrer`, avec une icône et un mot, et `retirer`. Le volet est une surface nommée `applet`,
donnée à `dessiner` comme les autres ; Reflow lui donne la hauteur de son contenu. Un exemplaire
a un applet au plus. Fermer sa fenêtre l'arrête, et retire l'applet, sauf s'il continue sans
elle ; la réduire, non. En plein
écran, la barre et ses applets sont cachés.

## 7. Les pannes

Le noyau et les modules vivent dans le même programme : c'est ce qui rend les échanges
rapides, et c'est aussi pourquoi une faute grave d'un module peut arrêter tout Reflow.

### Ce qui n'arrête rien

- **Une erreur de compilation**, un contrat refusé, un état refusé : l'ancienne version
  continue (point 1).
- **Une erreur que le langage signale** : `panic` en Rust (indice hors d'un tableau, valeur
  absente), exception en C++. Le code que Reflow ajoute à chaque module la rattrape avant
  qu'elle n'atteigne le noyau. L'exemplaire est abandonné, sa fenêtre montre la panne ; les
  autres continuent.

### Ce qui arrête Reflow

- **Une faute de mémoire** : adresse fausse en C, en C++, ou dans du Rust `unsafe`. Android
  arrête le programme entier.

Pour que cela coûte peu :

- **L'état est sauvé régulièrement**, dès que le doigt se lève, et au plus toutes les
  5 secondes s'il change tout seul : on ne perd que les derniers instants.
- **Le coupable est connu.** Au moment de la faute, Reflow note dans un fichier de quel module
  ou de quelle pièce elle vient, dans quelle fonction, et ce qu'elle lui demandait. Si la faute
  a lieu dans une bibliothèque du système, elle remonte les appels jusqu'au module.
- **Reflow repart d'elle-même** quand un module est en cause et qu'elle tournait depuis plus de
  10 secondes. Sinon Android la ferme, comme toute application.
- **Pas de panne en boucle.** Au lancement suivant, toutes les fenêtres se rouvrent, sauf que
  le module en cause n'est pas relancé : sa fenêtre montre la panne. Il est retenu, d'un
  lancement à l'autre, tant que le morceau de code fautif est le même. Si la faute est venue
  en ouvrant sa bibliothèque, elle n'est plus ouverte.

### Un module qui ne rend plus la main

Une boucle sans fin fige l'affichage de toutes les fenêtres, et rien ne permet d'arrêter sans
danger le code en cours. Un surveillant, dans un autre fil, le remarque au bout de
5 secondes ; un message d'Android propose alors d'attendre, ou de relancer Reflow sans ce
module. Attendre, c'est 15 secondes de plus avant qu'il redemande ; le message se ferme seul si
le module rend la main. Un travail long se fait donc dans un fil du module (point 1).

### La fenêtre d'une panne

Le nom du module ou de la pièce, le message ou l'endroit, puis : **Relancer**, **Relancer sans
son état** (s'il est la cause), **Version précédente** (s'il y en a une),
**Fermer**. Compiler une version corrigée relance le module.

### Revenir en arrière

Une version, c'est le module compilé et toutes ses pièces ensemble : une pièce revenue seule en
arrière pourrait ne plus s'entendre avec les autres. Une version « a marché » si elle a tourné
5 secondes sans panne ; c'est alors elle qui est gardée quand une autre la remplace.

Y revenir ne touche pas aux sources. Reflow se sert de la version gardée tant qu'elles restent
telles quelles, et compile de nouveau dès qu'elles changent. Les nuanceurs, que rien ne compile,
ne sont pas gardés : un nuanceur faux laisse déjà l'ancien en place.

### Décidé

- **Après une faute de mémoire, Reflow s'arrête et repart proprement.** Essayer de survivre
  laisserait tourner une mémoire peut-être abîmée, au risque d'écrire des fichiers faux.
- **La version précédente de chaque module et de chaque pièce est gardée** : une seule, la
  dernière qui a marché, avec un bouton « Version précédente ».

## 8. Le son

Une seule sortie, tenue par Reflow : un module ne l'ouvre pas, il donne ses sons au mixeur.

### Les entrées

La pièce du système `reflow.son` ouvre des **entrées**, chacune avec un nom : « Musique »,
« Effets ». Un exemplaire en a seize au plus. Le module donne à chacune un volume et un équilibre
entre la gauche et la droite ; l'utilisateur y ajoute les siens. Reflow additionne le tout.

- **Sons préparés** : courts, 60 secondes au plus, calculés par le module ou lus dans
  `sons/*.wav`. On les joue une fois ou en boucle, plus ou moins vite, trente-deux à la fois sur
  une entrée.
- **Son continu** : le module le verse d'avance dans une réserve d'une seconde, où Reflow puise
  dix millisecondes à la fois. S'il est en retard, seule son entrée se tait : le fil du son
  n'appelle jamais un module.

Tout est permis depuis n'importe quel fil. Un refus se lit en bas de la fenêtre, comme ceux du
processeur graphique. Un fichier `.wav` changé remplace l'ancien sans recompiler le module.

### Quand il s'arrête

Fenêtre réduite ou couverte, le son continue. Fenêtre fermée, module en panne ou remplacé, ses
entrées se ferment, en s'éteignant sur dix millisecondes. Hors de l'écran, il ne continue sûrement
que si le module a dit `arriere_plan` (point 6).

### La table de mixage

Le haut-parleur, dans la barre du bas, ouvre un volet : le volume de l'ensemble, puis de chaque
module, avec son niveau en direct et un bouton muet ; toucher le nom d'un module montre ses
entrées. Les fenêtres d'un même module partagent leurs réglages, gardés dans `interface.txt`.

### Décidé

- **L'ensemble ne sature pas** : un limiteur le baisse quand la somme est trop forte.
- **Après trois secondes de silence, la sortie se ferme** ; elle se rouvre au son suivant.
- **Un curseur suit l'oreille** : à la moitié, il laisse passer le quart du son.
- **Le micro** aura sa place dans cette pièce ; il n'y est pas encore.

## 9. Le réseau

La pièce du système `reflow.reseau` lit une adresse `http://` ou `https://` : l'ouvrir, lire ce
qui arrive, la fermer. Android tient les connexions, et vérifie celles qui sont chiffrées. Tout est
permis depuis n'importe quel fil.

- **Rien n'attend** : `ouvrir` rend aussitôt un numéro, et `etat` dit où en est la connexion. Seul
  `lire` peut attendre, si on le lui demande : c'est fait pour un fil du module.
- **Une réserve de 256 Ko** garde ce qui n'est pas encore lu. Pleine, elle fait attendre le serveur.
- **Un flux sans fin**, comme une radio, se lit de la même façon qu'un fichier.
- **La fenêtre se redessine** quand l'état d'une connexion change, pas à chaque arrivée.
- Un exemplaire en a seize ouvertes au plus. Fermé, en panne ou remplacé, il les perd.
- Envoyer des données (`POST`) n'y est pas encore.

L'autorisation d'Android vaut pour toute l'application : **tout module peut aller sur Internet**, et
lire les fichiers de la tablette. N'installez pas un module sans savoir d'où il vient.

## 10. Les fichiers

La pièce du système `reflow.fichiers` permet à un module d'en faire ouvrir un par un autre, sans
le connaître : l'explorateur ouvre un texte dans l'éditeur, et ouvrira demain une image dans un
module d'images, sans changer.

- **Un module dit ce qu'il ouvre** dans sa table : `png jpg`, ou `*` pour tous. Celui qui nomme le
  type passe avant celui qui ouvre tout.
- **Celui qui a un fichier** demande `ouvreurs`, montre les titres reçus, puis appelle `ouvrir`. Il
  doit répondre à une touche dans sa fenêtre, comme pour le plein écran.
- **Celui qui l'ouvre** lit `recu` dans `dessiner`. La demande arrive une fois, dans une fenêtre
  neuve ou dans une fenêtre déjà ouverte.
- **Il dit ce qu'il montre** par `montre`, à chaque changement. Une fenêtre qui montre déjà le
  fichier passe devant ; sinon, il s'en ouvre une autre, et celles qui sont ouvertes ne changent
  pas. Un module unique reçoit tout dans la sienne.

En plein écran, ouvrir un fichier en fait sortir : la fenêtre ouverte serait cachée.

```c
typedef struct {
    uint32_t contrat, taille;
    /* Une ligne `nom = titre` pour chacun, le plus précis d'abord */
    void (*ouvreurs)(const ReflowNoyau *noyau, ReflowTexte chemin, void (*ecrire)(void *sortie, ReflowTexte t), void *sortie);
    bool (*ouvrir)(const ReflowNoyau *noyau, ReflowTexte chemin, ReflowTexte module);
    bool (*recu)(const ReflowNoyau *noyau, void (*ecrire)(void *sortie, ReflowTexte t), void *sortie);
    void (*montre)(const ReflowNoyau *noyau, ReflowTexte chemin);
} ReflowFichiers;
```

## 11. Compiler un module

La pièce du système `reflow.atelier` permet à un module d'en faire compiler un : l'éditeur compile
celui dont il montre un fichier.

- **Un seul à la fois**, celui qu'on nomme. Le bouton du panneau Modules s'occupe de tous ceux qui
  ont changé.
- **La demande** doit répondre à une touche dans sa fenêtre, comme pour ouvrir un fichier. Elle
  attend son tour si l'atelier travaille déjà.
- **Le résultat appartient au module compilé**, pas à celui qui l'a demandé : toutes les fenêtres
  peuvent le lire, et se redessinent quand il change. Un numéro distingue chaque compilation.
- **Les erreurs** arrivent sous la même forme pour Rust, C et C++ : le fichier, la ligne, la colonne
  et le message, en anglais comme le compilateur les dit. Cinquante au plus.
- **Le reste ne change pas** : une erreur laisse l'ancienne version en place, et un succès remplace
  le module à chaud.

`texte_aller`, dans l'interface commune, place le curseur d'un texte long à l'endroit voulu, ou y
choisit un morceau. Sans clavier, la ligne du curseur se voit quand même. `texte_endroit` dit, juste
après le texte long, ce qui y est choisi et ce qu'on en voit à l'écran.

```c
typedef struct {
    uint32_t contrat, taille;
    bool (*module)(const ReflowNoyau *noyau, ReflowTexte chemin, void (*ecrire)(void *sortie, ReflowTexte t), void *sortie);
    bool (*compiler)(const ReflowNoyau *noyau, ReflowTexte module);
    /* Une ligne par erreur : chemin, ligne, colonne et message, séparés par des tabulations */
    uint32_t (*resultat)(const ReflowNoyau *noyau, ReflowTexte module, uint32_t *passage, void (*ecrire)(void *sortie, ReflowTexte t), void *sortie);
} ReflowAtelier;
```

## 12. Les icônes

Une icône est un fichier SVG de `Reflow/icones`, rangé par usage comme dans Gnome : `actions`,
`types`, `lieux`, `etats`, `modules`. Son nom est son chemin sans `.svg` : `actions/copier`.

- **`usages.txt`** dit laquelle sert à quoi : le type d'un fichier d'après son nom
  (`[extensions]`), l'icône d'un type (`[types]`, du plus précis au plus général : `text/x-rust`,
  `text/*`, `*`), d'un dossier (`[lieux]`), d'un bouton (`[actions]`), d'un module (`[modules]`).
- **Sans ligne dans ce fichier**, un usage trouve l'icône du même nom, dans `actions`, `lieux` puis
  `etats`. Sans fichier non plus, Reflow la dessine si elle la connaît ; sinon, c'est un point
  d'interrogation.
- **Une seule couleur**, celle du thème. Les couleurs et les animations du fichier ne comptent pas.
- **Un module** peut apporter son icône, `icone.svg`, et celles de ses boutons, dans un dossier
  `icones`, à côté de son code. Lui seul voit ces dernières. Les fichiers de `Reflow/icones`
  passent toujours avant. Sans icône, il garde sa mosaïque.
- **Un changement se voit en quelques secondes**, dans toutes les fenêtres, sans APK ni
  compilation.
- **Le jeu de départ** vient avec Reflow. Une nouvelle version ne remplace que les fichiers restés
  tels qu'elle les avait posés, et ne remet pas ceux qu'on a effacés.

La pièce du système `reflow.icones` donne l'icône d'un fichier ou d'un dossier, sans l'ouvrir.
L'interface commune gagne `ligne_icone`, une ligne avec une icône devant et un détail à droite, et
`menu_icones`, un menu avec une icône devant chaque nom.

```c
typedef struct {
    uint32_t contrat, taille;
    void (*fichier)(const ReflowNoyau *noyau, ReflowTexte chemin, bool dossier, void (*ecrire)(void *sortie, ReflowTexte t), void *sortie);
} ReflowIcones;
```

## 13. Le descriptif d'un module

`module.json`, à côté du code, présente le module : `titre`, `version`, `description`,
`categorie`, `auteur`, `licence`, `reflow` (la plus ancienne version de Reflow qui lui convient), `unique`, `ouvre`. Tout
y est facultatif. Son nom n'y est pas : c'est celui du dossier.

- **Il l'emporte sur la table du module.** Une clé absente laisse parler la table, et sans elle le
  titre est le nom du dossier. Un module sans descriptif marche comme avant. La table ne change pas,
  mais ses textes peuvent maintenant être vides, `nom` compris.
- **Un changement se voit en quelques secondes**, sans compiler : il ne compte pas dans ce dont
  dépend une compilation. La version, elle, est lue quand l'atelier livre le module, et gardée avec
  lui : Reflow montre celle qui tourne, et la bonne si l'on revient à la précédente.
- **La catégorie range le module** dans le menu démarrer, que l'icône de Reflow déplie dans la barre, et dans
  l'Accueil. C'est un texte libre ; sans elle, le module va dans « Autres », en dernier. Une
  majuscule ou un accent de différence ne fait pas deux catégories.
- **Un module livré avec Reflow** suit ses nouvelles versions même si l'on a retouché son
  descriptif, qui est alors gardé ; seul son numéro de version suit le code.
- **Mal écrit, il ne casse rien.** Le dernier qui se lisait reste en place, et le panneau Modules
  dit la ligne fautive. Une clé inconnue est ignorée.
- **Trop récent**, le module n'est pas compilé, et dit quelle version de Reflow il demande. S'il
  tournait déjà, il continue.
- **Ni dépendances ni permissions.** Aucun module n'a besoin d'un autre, et Reflow ne sait pas
  interdire le réseau ou les fichiers à du code compilé : l'écrire promettrait ce qui n'est pas.

## 14. Les archives

La pièce du système `reflow.archives` liste, extrait et crée des archives.

| Format | Lire | Créer |
|---|---|---|
| `.zip` | oui, sauf protégé par un mot de passe | oui |
| `.tar.gz`, `.tgz`, `.tar` | oui | non |

- **Un travail rend aussitôt un numéro**, et se fait dans un fil de Reflow. `etat` et `avance`
  disent où il en est ; la fenêtre se redessine quatre fois par seconde au plus.
- **Rien n'est jamais écrasé** : le dossier ou l'archive à créer ne doit pas exister.
- **Rien ne reste à moitié** : un travail qui échoue, qu'on ferme, ou dont l'exemplaire s'arrête
  efface ce qu'il avait commencé. Un dossier s'appelle `….partiel` tant qu'il n'est pas complet ;
  il ne peut en rester un que si Android arrête Reflow à ce moment-là.
- **Une archive n'est pas crue sur parole** : un fichier qui sortirait du dossier la fait refuser
  tout entière, les liens sont laissés de côté, les sommes de contrôle sont vérifiées, et le travail
  s'arrête avant qu'il ne reste moins de 200 Mo sur l'appareil.
- **Pas de dossier dans un dossier du même nom** : `photos.zip` qui ne contient que `photos/` en
  donne un seul.
- Un exemplaire en a quatre ouverts au plus.

La compression elle-même vient d'Android, qui prête `libz.so` à toutes les applications.

## 15. Les entrées

La pièce du système `reflow.entrees` donne les manettes aux modules. Son nom est plus large
exprès : un clavier physique y viendra, sans changer ce qui suit.

- **La même manette pour tous** : deux sticks, deux gâchettes, une croix, des boutons nommés par
  leur place. A, B, X et Y changent de place selon les marques.
- **L'état, et les appuis** : `boutons` dit ce qui est tenu, `appuis` ce qui vient d'être enfoncé,
  même lâché avant l'image. Deux lectures dans la même image disent la même chose.
- **Un stick au repos est exactement à 0** : Reflow efface le petit écart du centre, et un stick
  poussé à fond en biais reste sur le cercle.
- **Seule la fenêtre active reçoit** : celle en plein écran, celle de devant en Free flow, la
  dernière touchée en Full flow. Les autres voient la manette branchée, au repos. Changer de fenêtre
  oublie les appuis en cours de route.
- **Retour** : tant que le module de la fenêtre active n'a lu aucune manette, le bouton droit fait
  « Retour ». Dès qu'il en lit une, tous les boutons sont à lui.
- **Un numéro par joueur**, à partir de 1. Une manette qui se débranche lâche tout, et retrouve son
  numéro en revenant ; une autre prend la première place libre. Huit au plus.
- **La structure peut grandir** : le module dit la taille de la sienne.

Plus tard, dans la même pièce : le clavier comme une manette de plus, que liront les modules écrits
pour elles ; ses touches une par une ; les vibrations.

## L'ordre d'écriture

Une version par étape, chacune essayée sur la tablette avant la suivante. Jusqu'à la 1.0, le
contrat peut encore bouger d'après les essais ; ensuite, il ne fait que grandir.

| Version | Points | Contenu | Ce qu'on essaie |
|---|---|---|---|
| 0.4 | 1, 1 bis, début du 7 | fiche, créer, sauver, détruire, remplacer ; pièces ; erreurs de Rust et de C++ rattrapées | un compteur et sa pièce, dans le panneau Modules |
| 0.5 | 2, 3 | arbre des surfaces, éléments déjà dessinés | un module avec sa fenêtre, ses boutons et ses curseurs |
| 0.5.1 | début du 6 | les fenêtres de Flow : Full flow et Free flow, poignées, menu, Accueil, barre des tâches ; leur disposition dans espace.txt | ranger ses fenêtres dans les deux modes |
| 0.6 | 5 | TnT dans les surfaces graphiques ; limites déplacées du doigt ; potentiomètre rond | les gestes, avec le module « Gestes » |
| 0.7 | 4 | surface graphique, trois nuanceurs et ceux des modules, images calculées, calque d'interface | un petit jeu en pièces : déplacement, monde, affichage |
| 0.8 | 7 | coupable noté, surveillant, fenêtre de panne, version précédente | des pannes provoquées exprès, avec le module « Pannes » |
| 0.9 | 6 | modules relancés au lancement, plein écran, geste Retour | un vrai bureau, retrouvé au lancement |
| 1.0 | reste du 3 et du 6 | champ de texte, menus, molettes, rubriques, rangées ; applets ; guide pour écrire un module | écrire un module sans aide |
| 1.1 | suite du 6 | le bureau peut rester vide ; l'Accueil s'ouvre depuis la barre du bas | fermer toutes ses fenêtres |
| 1.2 | suite du 3 | chaque fenêtre ne se redessine que si elle le demande ; durée d'une image et part de chaque fenêtre | un jeu qui tourne sans redessiner ses voisines |
| 1.3 | 8 | le mixeur et sa table de mixage, les sons préparés, le son continu | un minuteur qui sonne pendant qu'on joue des notes |
| 1.4 | suite du 3 | grand texte ; clavier flottant à côté du champ, au fond d'accent | la calculatrice, le minuteur et le carnet |
| 1.5 | hors contrat | panneau Modules en une ligne par module, les problèmes en tête ; une seule maison dans la barre | un module qui ne compile pas |
| 1.6 | suite du 1 et du 6 | module unique ; continuer sans fenêtre ; réglages de départ (1.6.2) | un minuteur dont on ferme la fenêtre |
| 1.7 | 9 | le réseau : lire une adresse, en http ou https | une radio |
| 1.8 | suite du 6 | la notification permanente : continuer hors de l'écran | la radio dans une autre application, tablette en veille |
| 1.9 | suite du 3 | le texte long, le presse-papiers | un éditeur de texte |
| 2.0 | 10 | ouvrir un fichier avec un autre module ; coller depuis le clavier | de l'explorateur à l'éditeur |
| 2.1 | suite du 3 | un texte long qui prend toute la place va jusqu'aux bords ; le clavier flottant laisse de la place à la barre Couper, Copier, Coller, et la ligne touchée ne saute plus | l'éditeur, sans zone morte |
| 2.2 | 11 | compiler un module depuis un autre, et lire ses erreurs ; placer le curseur d'un texte long | écrire un module sans quitter l'éditeur |
| 2.3 | 12 | les icônes en fichiers et leurs usages ; une ligne avec icône et détail ; une fenêtre fermée n'a plus de défilement à laisser à la suivante | changer une icône, l'explorateur |
| 2.4 | suite du 12 | un module apporte son icône et celles de ses boutons | la radio |
| 2.5 | suite des 11 et 12 | des icônes dans les menus ; où l'on en est dans un texte long | chercher dans l'éditeur, l'explorateur |
| 2.6 | suite du 6 | une icône par module dans la barre des tâches, un segment par fenêtre ; un texte centré à côté d'un bouton | ouvrir deux éditeurs |
| 2.7 | 13 | le descriptif d'un module, `module.json` | changer un titre sans compiler |
| 2.8 | suite du 13 | la catégorie d'un module ; le menu démarrer, et l'Accueil rangé par catégorie | retrouver un module |
| 2.9 | hors contrat | le carnet et les deux compteurs d'essai ne sont plus fournis | un menu démarrer plus court |
| 2.10 | suite du 6 | `arreter` : le bouton « Arrêter » de la notification ; les niveaux d'un jeu ne comptent plus dans son code | couper la radio depuis une autre application |
| 2.11 | hors contrat | les crédits dans le panneau Préférences ; l'icône de Reflow pour le menu démarrer, où se rangent aussi les panneaux Modules et Préférences | savoir de qui viennent les icônes |
| 2.12 | suite du 3 | un curseur ne se règle plus quand on fait défiler la page, et prend toute la largeur | parcourir les Préférences sans rien changer |
| 2.13 | 14 | lister, extraire et créer des archives ; les outils arrivent compressés | compresser un dossier dans l'explorateur, et le retrouver |
| 2.14 | 15 | les manettes, données à la fenêtre active ; en brancher une ne redémarre plus l'écran | une manette Bluetooth, avec le module « Manettes » |

Les pannes (0.8) passent avant la relance automatique des modules (0.9) : sinon un module fautif serait relancé à chaque démarrage, et Reflow ne s'ouvrirait plus.
