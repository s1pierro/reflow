/* Un compteur en C, dont la pièce `pas` est en C++. Le module tient les données ; la pièce
 * dit de combien avancer.
 *
 * À essayer : changez la phrase de `montrer`, puis « Compiler et charger ». Le compteur
 * reprend où il en était, grâce à son état sauvé. */
#include "commun.h"
#include <stdio.h>

struct ReflowExemplaire {
    const ReflowNoyau *noyau;
    Compte compte;
};

static void montrer(const ReflowExemplaire *e) {
    char t[120];
    snprintf(t, sizeof t, "Valeur %lld après %lld touches", e->compte.valeur, e->compte.touches);
    e->noyau->ligne(e->noyau, reflow_texte(t));
}

static ReflowExemplaire *creer(const ReflowNoyau *noyau, ReflowTexte etat) {
    ReflowExemplaire *e = malloc(sizeof *e);
    if (!e) return NULL;
    e->noyau = noyau;
    e->compte.valeur = reflow_lire_entier(etat, "valeur", 0);
    e->compte.touches = reflow_lire_entier(etat, "touches", 0);
    montrer(e);
    return e;
}

static void sauver(ReflowExemplaire *e, void (*ecrire)(void *sortie, ReflowTexte t), void *sortie) {
    char t[120];
    snprintf(t, sizeof t, "valeur = %lld\ntouches = %lld\n", e->compte.valeur, e->compte.touches);
    ecrire(sortie, reflow_texte(t));
}

static void detruire(ReflowExemplaire *e) { free(e); }

/* Le bouton « Essai » du panneau Modules */
static void essai(ReflowExemplaire *e) {
    e->compte.touches++;
    const Pas *pas = e->noyau->piece(e->noyau, reflow_texte("pas"));
    if (pas) pas->avancer(e->noyau, &e->compte);
    montrer(e);
}

static const ReflowModule MODULE = {
    REFLOW_CONTRAT, sizeof MODULE,
    REFLOW_T("compteur-c"), REFLOW_T("Compteur en C"), REFLOW_T("1"),
    creer, sauver, detruire, essai,
};

const ReflowModule *reflow_module(void) { return &MODULE; }
