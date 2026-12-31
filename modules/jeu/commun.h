/* Ce que le jeu et ses pièces partagent : la forme des données, et les fonctions de chaque
 * pièce. Changer ce fichier recompile tout ; le joueur revient où il était. */
#ifndef COMMUN_H
#define COMMUN_H
#include "contrat.h"

/* L'île est un carré de cases d'un mètre */
#define COTE 12

typedef struct {
    /* Le joueur : ses pieds, sa vitesse vers le haut, la direction où il regarde */
    float x, y, z, chute, cap;
    /* La caméra tourne autour de lui : en degrés, et en mètres */
    float tour, hausse, recul;
    /* Ce que demandent les doigts : la marche, de -1 à 1, et un saut */
    float vers_x, vers_y;
    bool saut;
    /* Un bit par case dont l'étoile est prise */
    uint32_t prises[COTE];
    /* Depuis le début, en secondes */
    float temps;
    /* Les numéros donnés par le processeur graphique */
    uint32_t cube, carre, herbe, eau, carte;
    /* Et par le mixeur : une entrée, et le son d'une étoile */
    uint32_t effets, etoile;
} Jeu;

/* pieces/monde.c */
typedef struct {
    /* La case i, j : un chiffre, sa hauteur ; '*', une étoile à prendre ; '~', l'eau */
    char (*lire)(const ReflowNoyau *noyau, int i, int j);
    /* La hauteur du sol sous un corps large de deux fois `rayon` */
    float (*sol)(const ReflowNoyau *noyau, float x, float z, float rayon);
} Monde;

/* pieces/deplacement.c */
typedef struct {
    /* Remet le joueur au départ */
    void (*placer)(const ReflowNoyau *noyau, Jeu *jeu);
    /* Fait passer `dt` secondes */
    void (*avancer)(const ReflowNoyau *noyau, Jeu *jeu, float dt);
} Deplacement;

/* pieces/affichage.c */
typedef struct {
    void (*peindre)(const ReflowNoyau *noyau, const Jeu *jeu, const ReflowSurface *s);
} Affichage;

#endif
