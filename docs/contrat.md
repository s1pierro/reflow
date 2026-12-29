# Le contrat entre le noyau et les modules

Document de travail. Rien n'est codé tant qu'un point n'est pas accepté. Le contrat
d'essai de la 0.3 (`modules/contrat.h`) sera remplacé par celui-ci.

| Point | Sujet | État |
|---|---|---|
| 1 | La vie d'un module | accepté le 2026-12-29 |
| 1 bis | Les pièces d'un module | accepté le 2026-12-29 |
| 2 | Le dessin et l'accélération graphique | à écrire |
| 3 | Les gestes et le clavier | à écrire |
| 4 | Les fenêtres : Full flow, Free flow, plein écran | à écrire |
| 5 | Les pannes | à écrire |

## 1. La vie d'un module

### Les mots

- **Module** : un programme compilé par Reflow, en Rust, en C ou en C++. Il a un nom.
- **Exemplaire** : un module ouvert dans une fenêtre. Un module ouvert deux fois a deux
  exemplaires, qui ne partagent que le code.
- **État** : ce qu'un exemplaire veut retrouver plus tard (page affichée, zoom, choix en
  cours). Les données volumineuses vont dans des fichiers du module, pas dans l'état.

### Les étapes

1. **Charger.** Le noyau ouvre la bibliothèque et lit la fiche du module : numéro de
   contrat, nom, titre, version. Un autre numéro de contrat est refusé.
2. **Créer.** Une fenêtre s'ouvre : le noyau demande un exemplaire et lui donne son
   dernier état, ou un état vide. Le module peut refuser.
3. **Vivre.** Dessin, gestes, fenêtre : points 2 à 4.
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

/* Ce que le noyau offre ; complété par les points 1 bis à 4 */
typedef struct ReflowNoyau ReflowNoyau;
struct ReflowNoyau {
    uint32_t contrat, taille;
    /* Demande une nouvelle image ; permise depuis n'importe quel fil */
    void (*reveiller)(void);
};

typedef struct {
    uint32_t contrat, taille;
    ReflowTexte nom, titre, version;
    /* Rend NULL pour refuser */
    ReflowExemplaire *(*creer)(const ReflowNoyau *noyau, ReflowTexte etat);
    /* Donne l'état en appelant `ecrire`, en une ou plusieurs fois */
    void (*sauver)(ReflowExemplaire *e, void (*ecrire)(void *sortie, ReflowTexte t), void *sortie);
    void (*detruire)(ReflowExemplaire *e);
} ReflowModule;

/* Le seul symbole que le noyau cherche */
const ReflowModule *reflow_module(void);
```

### Décidé

- **Plusieurs fenêtres pour un module** : oui, chacune avec son propre état.
- **L'état est du texte** `clé = valeur`, comme `interface.txt`. Il se lit et se corrige à
  la main ; une clé inconnue est ignorée, une clé absente prend sa valeur par défaut, donc
  une nouvelle version relit l'état de l'ancienne.
- **Fermer une fenêtre oublie son état.** Quitter Reflow, au contraire, garde les fenêtres
  ouvertes et leurs états.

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
