/* Le contrat entre le noyau de Reflow et un module, en C et en C++ (docs/contrat.md).
 *
 * Reflow réécrit ce fichier ; vos sources, jamais. Jusqu'à la version 1.0 de Reflow, le
 * contrat peut encore changer : les modules sont alors recompilés d'eux-mêmes. */
#ifndef REFLOW_CONTRAT_H
#define REFLOW_CONTRAT_H
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#define REFLOW_CONTRAT 2u

#ifdef __cplusplus
extern "C" {
#endif

/* Un texte UTF-8, sans zéro final, valable le temps de l'appel */
typedef struct {
    const char *debut;
    size_t taille;
} ReflowTexte;

/* À l'exemplaire du module : le noyau n'en connaît que l'adresse */
typedef struct ReflowExemplaire ReflowExemplaire;

/* Ce que le noyau offre à un exemplaire. Tout est permis depuis n'importe quel fil. */
typedef struct ReflowNoyau ReflowNoyau;
struct ReflowNoyau {
    uint32_t contrat, taille;
    /* Demande une nouvelle image */
    void (*reveiller)(void);
    /* La table de fonctions de la pièce en place, ou NULL. À redemander à chaque fois :
     * gardée, elle resterait celle de l'ancienne version. */
    const void *(*piece)(const ReflowNoyau *noyau, ReflowTexte nom);
    /* La ligne d'état de l'exemplaire */
    void (*ligne)(const ReflowNoyau *noyau, ReflowTexte texte);
    /* Déclare l'exemplaire en panne : le noyau l'abandonne dès que l'appel en cours finit */
    void (*panne)(const ReflowNoyau *noyau, ReflowTexte raison);
};

typedef struct {
    uint32_t contrat, taille;
    /* `nom` est celui du dossier du module */
    ReflowTexte nom, titre, version;
    /* Rend NULL pour refuser */
    ReflowExemplaire *(*creer)(const ReflowNoyau *noyau, ReflowTexte etat);
    /* Donne l'état en appelant `ecrire`, en une ou plusieurs fois */
    void (*sauver)(ReflowExemplaire *e, void (*ecrire)(void *sortie, ReflowTexte t), void *sortie);
    void (*detruire)(ReflowExemplaire *e);
    /* PROVISOIRE (0.4) : le bouton « Essai » du panneau Modules, avant les surfaces */
    void (*essai)(ReflowExemplaire *e);
} ReflowModule;

/* `nom` est celui du fichier de la pièce ; `fonctions`, une table décrite dans `commun`,
 * dont chaque fonction reçoit d'abord le noyau */
typedef struct {
    uint32_t contrat, taille;
    ReflowTexte nom;
    const void *fonctions;
} ReflowPiece;

/* Le seul symbole cherché : l'un dans un module, l'autre dans une pièce */
const ReflowModule *reflow_module(void);
const ReflowPiece *reflow_piece(void);

/* ---- Commodités ---- */

/* Un texte écrit entre guillemets, dans une table */
#define REFLOW_T(s) { s, sizeof(s) - 1 }

static inline ReflowTexte reflow_texte(const char *s) {
    ReflowTexte t = { s, strlen(s) };
    return t;
}

/* La valeur entière de la ligne `cle = valeur` d'un état, ou `defaut` */
static inline long long reflow_lire_entier(ReflowTexte etat, const char *cle, long long defaut) {
    const char *p = etat.debut, *fin = etat.debut + etat.taille;
    size_t n = strlen(cle);
    while (p < fin) {
        const char *bout = (const char *)memchr(p, '\n', (size_t)(fin - p));
        if (!bout) bout = fin;
        if ((size_t)(bout - p) > n && memcmp(p, cle, n) == 0) {
            const char *q = p + n;
            while (q < bout && *q == ' ') q++;
            if (q < bout && *q == '=') {
                char nombre[32];
                size_t k = (size_t)(bout - q - 1);
                if (k >= sizeof nombre) k = sizeof nombre - 1;
                memcpy(nombre, q + 1, k);
                nombre[k] = 0;
                char *apres;
                long long v = strtoll(nombre, &apres, 10);
                return apres == nombre ? defaut : v;
            }
        }
        p = bout + 1;
    }
    return defaut;
}

#ifdef __cplusplus
}
#endif
#endif
