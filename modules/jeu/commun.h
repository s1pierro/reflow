/* Ce que le jeu et ses pièces partagent : la forme des données, et les fonctions de chaque
 * pièce. Changer ce fichier recompile tout ; le joueur revient où il était. */
#ifndef COMMUN_H
#define COMMUN_H
#include "contrat.h"

/* Le plus grand côté d'une carte, en cases d'un mètre ; et combien de niveaux au plus */
#define COTE 32
#define NIVEAUX 32

/* Un fichier de `niveaux/` */
typedef struct {
    char fichier[80], nom[80];
    /* Ce qui ne va pas dans le fichier, ou rien */
    char faute[200];
    /* Le fichier est là ; il a pu être lu ; toutes ses étoiles ont été prises au moins une fois */
    bool la, lisible, fini;
    /* Sa date et sa taille à la dernière lecture */
    long long date, taille;
    float ciel[4];
    /* La carte : `cases[k][i]`, k vers le bas ; et la case de départ */
    int large, haut, depart_i, depart_k;
    char cases[COTE][COTE];
    /* Un bit par case dont l'étoile est prise */
    uint32_t prises[COTE];
} Niveau;

/* Ce que montre la fenêtre : la partie, le menu, ou la fin du niveau */
enum { PARTIE = 0, MENU, GAGNE };

typedef struct {
    /* Le joueur : ses pieds, sa vitesse vers le haut, la direction où il regarde */
    float x, y, z, chute, cap;
    /* La caméra tourne autour de lui : en degrés, et en mètres */
    float tour, hausse, recul;
    /* Ce que demandent les doigts : la marche, de -1 à 1, et un saut */
    float vers_x, vers_y;
    bool saut;
    /* Les niveaux, par nom de fichier, et celui où l'on joue ; -1, aucun */
    Niveau niveaux[NIVEAUX];
    int combien, actuel;
    int ecran;
    /* Depuis le début, en secondes */
    float temps;
    /* Les numéros donnés par le processeur graphique */
    uint32_t cube, carre, terrain, herbe, eau, carte;
    /* Pour quoi `terrain` a été construit : NULL, il est à refaire */
    const void *construit;
    /* Et par le mixeur : une entrée, et le son d'une étoile */
    uint32_t effets, etoile;
} Jeu;

/* Le niveau où l'on joue, ou NULL */
static inline Niveau *niveau_actuel(Jeu *j) {
    return j->actuel >= 0 && j->actuel < j->combien && j->niveaux[j->actuel].lisible ? &j->niveaux[j->actuel] : NULL;
}

/* pieces/niveaux.c */
typedef struct {
    /* Relit les fichiers de niveaux qui ont changé ; true s'il y en avait */
    bool (*relire)(Jeu *jeu);
} Niveaux;

/* pieces/monde.c */
typedef struct {
    /* La case i, k de la carte ; hors d'elle, l'eau */
    char (*lire)(const Niveau *n, int i, int k);
    /* La hauteur du sol d'une case, d'après son signe ; très bas pour l'eau */
    float (*hauteur)(char c);
    bool (*est_etoile)(char c);
    /* La hauteur du sol sous un corps large de deux fois `rayon` */
    float (*sol)(const Niveau *n, float x, float z, float rayon);
    /* Combien d'étoiles sont prises ; et combien il y en a, dans `total` */
    int (*compter)(const Niveau *n, int *total);
} Monde;

/* pieces/deplacement.c */
typedef struct {
    /* Remet le joueur au départ */
    void (*placer)(Jeu *jeu);
    /* Fait passer `dt` secondes */
    void (*avancer)(const ReflowNoyau *noyau, Jeu *jeu, float dt);
} Deplacement;

/* pieces/affichage.c */
typedef struct {
    void (*peindre)(const ReflowNoyau *noyau, Jeu *jeu, const ReflowSurface *s);
} Affichage;

#endif
