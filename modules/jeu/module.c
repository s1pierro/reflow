/* Un petit jeu en pièces : marcher sur une île et prendre toutes les étoiles.
 *
 * Le pouce gauche marche, le droit tourne la caméra ; deux doigts à droite l'éloignent, une
 * touche à droite fait sauter. Le module tient les données et la fenêtre ; `deplacement`,
 * `monde` et `affichage` se remplacent pendant la partie. */
#include "commun.h"
#include <stdio.h>

#define T reflow_texte

enum { MARCHER = 1, REGARDER };

struct ReflowExemplaire {
    const ReflowNoyau *noyau;
    Jeu jeu;
};

/* Un cube d'un mètre, posé sur l'origine */
static uint32_t faire_cube(const ReflowNoyau *noyau) {
    /* Pour chaque face : sa normale, puis ses deux axes */
    static const float F[6][9] = {
        { 0, 0, 1, 1, 0, 0, 0, 1, 0 },  { 0, 0, -1, -1, 0, 0, 0, 1, 0 }, { 1, 0, 0, 0, 0, -1, 0, 1, 0 },
        { -1, 0, 0, 0, 0, 1, 0, 1, 0 }, { 0, 1, 0, 1, 0, 0, 0, 0, -1 },  { 0, -1, 0, 1, 0, 0, 0, 0, 1 },
    };
    ReflowPoint p[24];
    uint32_t n[36];
    for (int f = 0; f < 6; f++) {
        const float *a = F[f];
        for (int k = 0; k < 4; k++) {
            const float u = k & 1 ? 0.5f : -0.5f, v = k & 2 ? 0.5f : -0.5f;
            const ReflowPoint q = {
                a[0] * 0.5f + a[3] * u + a[6] * v, 0.5f + a[1] * 0.5f + a[4] * u + a[7] * v, a[2] * 0.5f + a[5] * u + a[8] * v,
                a[0], a[1], a[2], u + 0.5f, 0.5f - v, 255, 255, 255, 255,
            };
            p[f * 4 + k] = q;
        }
        static const uint32_t COINS[6] = { 0, 1, 2, 2, 1, 3 };
        for (int k = 0; k < 6; k++) n[f * 6 + k] = (uint32_t)f * 4 + COINS[k];
    }
    return reflow_graphique(noyau)->maillage(noyau, 0, p, 24, n, 36);
}

/* Un carré plat, de 0 à 1 */
static uint32_t faire_carre(const ReflowNoyau *noyau) {
    ReflowPoint p[4];
    for (int k = 0; k < 4; k++) {
        const float u = (float)(k & 1), v = (float)(k >> 1);
        const ReflowPoint q = { u, v, 0, 0, 0, 0, u, v, 255, 255, 255, 255 };
        p[k] = q;
    }
    static const uint32_t N[6] = { 0, 1, 2, 2, 1, 3 };
    return reflow_graphique(noyau)->maillage(noyau, 0, p, 4, N, 6);
}

/* Un grain clair et sombre, au bord marqué */
static uint32_t faire_herbe(const ReflowNoyau *noyau) {
    static uint8_t px[32 * 32 * 4];
    uint32_t hasard = 1;
    for (int i = 0; i < 32 * 32; i++) {
        hasard = hasard * 1103515245u + 12345u;
        const int x = i % 32, y = i / 32, bord = x == 0 || y == 0 || x == 31 || y == 31;
        const uint8_t v = (uint8_t)(bord ? 175 : 215 + (hasard >> 16) % 40);
        px[i * 4] = px[i * 4 + 1] = px[i * 4 + 2] = v;
        px[i * 4 + 3] = 255;
    }
    return reflow_graphique(noyau)->image(noyau, 0, 32, 32, px, 0);
}

/* Deux notes claires, l'une après l'autre */
static uint32_t faire_etoile(const ReflowNoyau *noyau) {
    enum { F = 24000, N = F * 6 / 10 };
    static float v[N];
    for (int i = 0; i < N; i++) {
        const float t = (float)i / F, u = t - 0.07f;
        v[i] = 0.4f * fminf(t * 500, 1) * expf(-14 * t) * sinf(6.2831853f * 880 * t);
        if (u > 0) v[i] += 0.5f * fminf(u * 500, 1) * expf(-8 * u) * (sinf(6.2831853f * 1318.5f * u) + 0.3f * sinf(6.2831853f * 2637 * u));
    }
    return reflow_son(noyau)->preparer(noyau, 0, v, N, 1, F);
}

static const Deplacement *deplacement(const ReflowExemplaire *e) { return e->noyau->piece(e->noyau, T("deplacement")); }

static ReflowExemplaire *creer(const ReflowNoyau *noyau, ReflowTexte etat) {
    ReflowExemplaire *e = calloc(1, sizeof *e);
    if (!e) return NULL;
    e->noyau = noyau;
    Jeu *j = &e->jeu;
    /* L'état ne tient que des entiers : les millimètres et les dixièmes de degré suffisent */
    j->x = reflow_lire_entier(etat, "x", 5500) / 1000.0f;
    j->y = reflow_lire_entier(etat, "y", 0) / 1000.0f;
    j->z = reflow_lire_entier(etat, "z", 5500) / 1000.0f;
    j->cap = reflow_lire_entier(etat, "cap", 0) / 10.0f;
    j->tour = reflow_lire_entier(etat, "tour", 0) / 10.0f;
    j->hausse = reflow_lire_entier(etat, "hausse", 350) / 10.0f;
    j->recul = reflow_lire_entier(etat, "recul", 7000) / 1000.0f;
    for (int k = 0; k < COTE; k++) {
        char cle[16];
        snprintf(cle, sizeof cle, "prises%d", k);
        j->prises[k] = (uint32_t)reflow_lire_entier(etat, cle, 0);
    }
    j->cube = faire_cube(noyau);
    j->carre = faire_carre(noyau);
    j->herbe = faire_herbe(noyau);
    j->eau = reflow_graphique(noyau)->nuanceur(noyau, T("eau"));
    j->carte = reflow_graphique(noyau)->image(noyau, 0, 256, 256, NULL, 0);
    j->effets = reflow_son(noyau)->entree(noyau, T("Effets"));
    j->etoile = faire_etoile(noyau);
    reflow_surfaces(noyau)->decouper(noyau, T("lignes(monde graphique)"));
    reflow_fenetre(noyau)->minimum(noyau, 280, 240);
    return e;
}

static void sauver(ReflowExemplaire *e, void (*ecrire)(void *sortie, ReflowTexte t), void *sortie) {
    const Jeu *j = &e->jeu;
    char t[240];
    snprintf(t, sizeof t, "x = %d\ny = %d\nz = %d\ncap = %d\ntour = %d\nhausse = %d\nrecul = %d\n", (int)(j->x * 1000), (int)(j->y * 1000),
             (int)(j->z * 1000), (int)(j->cap * 10), (int)(j->tour * 10), (int)(j->hausse * 10), (int)(j->recul * 1000));
    ecrire(sortie, T(t));
    for (int k = 0; k < COTE; k++) {
        snprintf(t, sizeof t, "prises%d = %u\n", k, j->prises[k]);
        ecrire(sortie, T(t));
    }
}

static void detruire(ReflowExemplaire *e) { free(e); }

static float borner(float v, float min, float max) { return fminf(fmaxf(v, min), max); }

static void lire_les_doigts(ReflowExemplaire *e, const ReflowSurface *s) {
    const ReflowTnt *t = reflow_tnt(e->noyau);
    Jeu *j = &e->jeu;
    ReflowGeste g;
    const float moitie = s->largeur / 2;
    t->zone(s, MARCHER, 0, 0, moitie, s->hauteur, 0);
    t->zone(s, REGARDER, moitie, 0, moitie, s->hauteur, 0);
    while (t->suivant(s, MARCHER, &g)) {
        const bool marche = g.nature == REFLOW_SAISIE && g.phase != REFLOW_FIN;
        /* À 40 dp de son départ, le pouce demande toute la vitesse */
        const float dx = g.x - g.x0, dy = g.y - g.y0, l = fmaxf(hypotf(dx, dy), 40);
        j->vers_x = marche ? dx / l : 0;
        j->vers_y = marche ? dy / l : 0;
    }
    while (t->suivant(s, REGARDER, &g)) {
        if (g.nature == REFLOW_TAP) j->saut = true;
        if (g.nature == REFLOW_SAISIE) {
            j->tour = fmodf(j->tour - g.dx * 0.4f, 360);
            j->hausse = borner(j->hausse + g.dy * 0.3f, 5, 85);
        }
        if (g.nature == REFLOW_PINCEMENT) j->recul = borner(j->recul / g.echelle, 2, 20);
    }
}

static void dessiner(ReflowExemplaire *e, const ReflowSurface *s) {
    const Monde *monde = e->noyau->piece(e->noyau, T("monde"));
    const Affichage *affichage = e->noyau->piece(e->noyau, T("affichage"));
    const Deplacement *d = deplacement(e);
    Jeu *j = &e->jeu;
    lire_les_doigts(e, s);
    const float dt = reflow_graphique(e->noyau)->animer(s);
    j->temps = fmodf(j->temps + dt, 3600);
    if (d) d->avancer(e->noyau, j, dt);
    if (affichage) affichage->peindre(e->noyau, j, s);

    int reste = 0, total = 0;
    for (int k = 0; monde && k < COTE; k++) {
        for (int i = 0; i < COTE; i++) {
            if (monde->lire(e->noyau, i, k) != '*') continue;
            total++;
            if (!(j->prises[k] >> i & 1)) reste++;
        }
    }
    char t[60];
    snprintf(t, sizeof t, "Étoiles : %d sur %d", total - reste, total);
    e->noyau->ligne(e->noyau, T(t));

    /* Le calque : par-dessus l'image, et touché avant elle */
    const ReflowInterface *ui = reflow_interface(e->noyau);
    ui->placer(s, 12, 10, 150);
    ui->paragraphe(s, T(reste ? t : "Toutes les étoiles !"));
    if (ui->bouton(s, T("Recommencer"))) {
        memset(j->prises, 0, sizeof j->prises);
        if (d) d->placer(e->noyau, j);
    }
    const bool plein = reflow_fenetre(e->noyau)->vue(e->noyau) == REFLOW_PLEIN_ECRAN;
    if (ui->bouton(s, T(plein ? "Réduire" : "Plein écran"))) reflow_fenetre(e->noyau)->plein_ecran(e->noyau, !plein);
}

static const ReflowModule MODULE = {
    REFLOW_CONTRAT, sizeof MODULE,
    REFLOW_T("jeu"), REFLOW_T("L'île aux étoiles"), REFLOW_T("2"),
    creer, sauver, detruire, dessiner,
};

const ReflowModule *reflow_module(void) { return &MODULE; }
