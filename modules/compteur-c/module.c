/* Un compteur en C, dont la pièce `pas` est en C++. Le module tient les données et sa
 * fenêtre ; la pièce dit de combien avancer.
 *
 * À essayer, puis « Compiler et charger » : changez un texte de `dessiner`, ou les parts de
 * l'arbre dans `creer`. Le compteur reprend où il en était, grâce à son état sauvé. */
#include "commun.h"
#include <inttypes.h>
#include <stdio.h>

#define T reflow_texte

struct ReflowExemplaire {
    const ReflowNoyau *noyau;
    Compte compte;
};

/* La ligne d'état, dans la barre de la fenêtre */
static void dire(const ReflowExemplaire *e) {
    char t[120];
    snprintf(t, sizeof t, "Valeur %" PRId64 " après %" PRId64 " touches", e->compte.valeur, e->compte.touches);
    e->noyau->ligne(e->noyau, T(t));
}

static ReflowExemplaire *creer(const ReflowNoyau *noyau, ReflowTexte etat) {
    ReflowExemplaire *e = malloc(sizeof *e);
    if (!e) return NULL;
    e->noyau = noyau;
    e->compte.valeur = reflow_lire_entier(etat, "valeur", 0);
    e->compte.touches = reflow_lire_entier(etat, "touches", 0);
    e->compte.fois = reflow_lire_entier(etat, "fois", 1);
    e->compte.recule = reflow_lire_entier(etat, "recule", 0) != 0;
    /* Deux surfaces l'une sur l'autre : le nombre est leur part de la hauteur */
    reflow_surfaces(noyau)->decouper(noyau, T("lignes(compte interface 1, reglages interface 1)"));
    dire(e);
    return e;
}

static void sauver(ReflowExemplaire *e, void (*ecrire)(void *sortie, ReflowTexte t), void *sortie) {
    char t[200];
    snprintf(t, sizeof t, "valeur = %" PRId64 "\ntouches = %" PRId64 "\nfois = %" PRId64 "\nrecule = %d\n",
             e->compte.valeur, e->compte.touches, e->compte.fois, e->compte.recule);
    ecrire(sortie, T(t));
}

static void detruire(ReflowExemplaire *e) { free(e); }

static void dessiner(ReflowExemplaire *e, const ReflowSurface *s) {
    const ReflowInterface *ui = reflow_interface(e->noyau);
    Compte *c = &e->compte;
    if (reflow_est(s, "compte")) {
        char t[60];
        snprintf(t, sizeof t, "Valeur : %" PRId64, c->valeur);
        ui->section(s, T("Compte"));
        ui->paragraphe(s, T(t));
        if (ui->bouton(s, T("Avancer"))) {
            c->touches++;
            const Pas *pas = e->noyau->piece(e->noyau, T("pas"));
            if (pas) pas->avancer(e->noyau, c);
            dire(e);
        }
        if (ui->bouton(s, T("Remettre à zéro"))) {
            c->valeur = c->touches = 0;
            dire(e);
        }
    } else {
        ui->section(s, T("Réglages"));
        ui->curseur_entier(s, T("Pas à chaque touche"), &c->fois, 1, 10);
        ui->interrupteur(s, T("Reculer"), &c->recule);
    }
}

static const ReflowModule MODULE = {
    REFLOW_CONTRAT, sizeof MODULE,
    REFLOW_T("compteur-c"), REFLOW_T("Compteur en C"), REFLOW_T("2"),
    creer, sauver, detruire, dessiner,
};

const ReflowModule *reflow_module(void) { return &MODULE; }
