/* Dites ici ce que fait le module.
 *
 * Changez ce fichier, puis touchez la roue dentée de l'Éditeur : la fenêtre se met à jour et
 * garde son état. Tout ce qu'un module sait faire est dans `../guide.md`.
 *
 * Pour lui donner une icône, posez un dessin nommé `icone.svg` à côté de ce fichier. */
#include "contrat.h"
#include <stdio.h>

#define T reflow_texte

struct ReflowExemplaire {
    const ReflowNoyau *noyau;
    char nom[80];
    long long fois;
};

/* À l'ouverture, et après chaque compilation : relire l'état, demander la fenêtre */
static ReflowExemplaire *creer(const ReflowNoyau *noyau, ReflowTexte etat) {
    ReflowExemplaire *e = calloc(1, sizeof *e);
    if (!e) return NULL;
    e->noyau = noyau;
    reflow_copier(reflow_lire(etat, "nom"), e->nom, sizeof e->nom);
    e->fois = reflow_lire_entier(etat, "fois", 0);
    reflow_surfaces(noyau)->decouper(noyau, T("page interface"));
    return e;
}

/* Ce qui doit survivre à une compilation ou à un redémarrage */
static void sauver(ReflowExemplaire *e, void (*ecrire)(void *sortie, ReflowTexte t), void *sortie) {
    char t[160];
    snprintf(t, sizeof t, "nom = %s\nfois = %lld\n", e->nom, e->fois);
    ecrire(sortie, T(t));
}

static void detruire(ReflowExemplaire *e) { free(e); }

/* La fenêtre : les éléments s'empilent de haut en bas, et chacun répond sur place */
static void dessiner(ReflowExemplaire *e, const ReflowSurface *s) {
    const ReflowInterface *ui = reflow_interface(e->noyau);
    char t[160];
    reflow_champ(ui, s, T("Votre nom"), e->nom, sizeof e->nom);
    if (ui->bouton(s, T("Saluer"))) {
        e->fois++;
        /* La ligne d'état, dans la barre de la fenêtre */
        snprintf(t, sizeof t, "%lld fois", e->fois);
        e->noyau->ligne(e->noyau, T(t));
    }
    snprintf(t, sizeof t, "%lld fois bonjour %s", e->fois, e->nom);
    ui->paragraphe(s, T(t));
}

/* Le premier nom est celui de son dossier ; puis son titre et sa version */
static const ReflowModule MODULE = {
    REFLOW_CONTRAT, sizeof MODULE,
    REFLOW_T("LE_DOSSIER"), REFLOW_T("LE_TITRE"), REFLOW_T("1"),
    creer, sauver, detruire, dessiner,
};

const ReflowModule *reflow_module(void) { return &MODULE; }
