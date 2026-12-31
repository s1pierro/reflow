/* Le contrat entre le noyau de Reflow et un module, en C et en C++ (docs/contrat.md).
 *
 * Reflow réécrit ce fichier ; vos sources, jamais. Jusqu'à la version 1.0 de Reflow, le
 * contrat peut encore changer : les modules sont alors recompilés d'eux-mêmes. */
#ifndef REFLOW_CONTRAT_H
#define REFLOW_CONTRAT_H
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#define REFLOW_CONTRAT 3u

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
     * gardée, elle resterait celle de l'ancienne version. Les pièces du système ont un nom
     * en `reflow.` ; voir plus bas `reflow_surfaces` et `reflow_interface`. */
    const void *(*piece)(const ReflowNoyau *noyau, ReflowTexte nom);
    /* La ligne d'état de l'exemplaire */
    void (*ligne)(const ReflowNoyau *noyau, ReflowTexte texte);
    /* Déclare l'exemplaire en panne : le noyau l'abandonne dès que l'appel en cours finit */
    void (*panne)(const ReflowNoyau *noyau, ReflowTexte raison);
};

/* Une surface de la fenêtre, à dessiner ; valable le temps de l'appel de `dessiner` */
typedef struct {
    uint32_t contrat, taille;
    /* Son nom dans l'arbre */
    ReflowTexte nom;
    /* En dp */
    float largeur, hauteur;
} ReflowSurface;

typedef struct {
    uint32_t contrat, taille;
    /* `nom` est celui du dossier du module */
    ReflowTexte nom, titre, version;
    /* Rend NULL pour refuser */
    ReflowExemplaire *(*creer)(const ReflowNoyau *noyau, ReflowTexte etat);
    /* Donne l'état en appelant `ecrire`, en une ou plusieurs fois */
    void (*sauver)(ReflowExemplaire *e, void (*ecrire)(void *sortie, ReflowTexte t), void *sortie);
    void (*detruire)(ReflowExemplaire *e);
    /* Remplit une surface de la fenêtre. Appelée à chaque image, pour chaque surface ; NULL
     * pour un module sans fenêtre. */
    void (*dessiner)(ReflowExemplaire *e, const ReflowSurface *s);
} ReflowModule;

/* `nom` est celui du fichier de la pièce ; `fonctions`, une table décrite dans `commun`,
 * dont chaque fonction reçoit d'abord le noyau */
typedef struct {
    uint32_t contrat, taille;
    ReflowTexte nom;
    const void *fonctions;
} ReflowPiece;

/* ---- Les pièces du système ---- */

/* `reflow.surfaces` */
typedef struct {
    uint32_t contrat, taille;
    /* Découpe la fenêtre de l'exemplaire en surfaces, et l'ouvre si elle ne l'est pas :
     * `colonnes(page interface 2, reglages interface)`. Rend false si l'arbre est illisible :
     * l'ancien reste en place, et le panneau Modules dit pourquoi. */
    bool (*decouper)(const ReflowNoyau *noyau, ReflowTexte arbre);
} ReflowSurfaces;

/* `reflow.interface` : les éléments s'empilent de haut en bas, la surface défile s'ils
 * dépassent. Chacun répond sur place : true s'il vient d'être touché, ou si sa valeur vient
 * de changer. Il se reconnaît à son libellé, d'une image à l'autre. */
typedef struct {
    uint32_t contrat, taille;
    void (*section)(const ReflowSurface *s, ReflowTexte titre);
    void (*paragraphe)(const ReflowSurface *s, ReflowTexte texte);
    bool (*bouton)(const ReflowSurface *s, ReflowTexte libelle);
    /* Les icônes : liste, reglages, aide, fermer, menu, plus, dossier, fichier, haut, modules */
    bool (*bouton_icone)(const ReflowSurface *s, ReflowTexte icone, ReflowTexte libelle);
    bool (*interrupteur)(const ReflowSurface *s, ReflowTexte libelle, bool *valeur);
    bool (*curseur)(const ReflowSurface *s, ReflowTexte libelle, double *valeur, double min, double max);
    bool (*curseur_entier)(const ReflowSurface *s, ReflowTexte libelle, int64_t *valeur, int64_t min, int64_t max);
    /* Une ligne de liste, mise en évidence si elle est choisie */
    bool (*ligne)(const ReflowSurface *s, ReflowTexte libelle, bool choisie);
    bool (*onglets)(const ReflowSurface *s, const ReflowTexte *noms, size_t nombre, size_t *choisi);
} ReflowInterface;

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

static inline const ReflowSurfaces *reflow_surfaces(const ReflowNoyau *noyau) {
    return (const ReflowSurfaces *)noyau->piece(noyau, reflow_texte("reflow.surfaces"));
}

static inline const ReflowInterface *reflow_interface(const ReflowNoyau *noyau) {
    return (const ReflowInterface *)noyau->piece(noyau, reflow_texte("reflow.interface"));
}

/* La surface `s` est-elle celle de ce nom ? */
static inline bool reflow_est(const ReflowSurface *s, const char *nom) {
    return s->nom.taille == strlen(nom) && memcmp(s->nom.debut, nom, s->nom.taille) == 0;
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
