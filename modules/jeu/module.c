/* Un petit jeu en pièces : marcher sur une île et prendre toutes les étoiles.
 *
 * Le pouce gauche marche, le droit tourne la caméra ; deux doigts à droite l'éloignent, une
 * touche à droite fait sauter. Le module tient les données, la fenêtre et le menu ;
 * `deplacement`, `monde`, `niveaux` et `affichage` se remplacent pendant la partie.
 *
 * Les îles sont des fichiers texte, dans `niveaux/` : le premier dit comment les écrire. */
#include "commun.h"
#include <stdarg.h>
#include <stdio.h>

#define T reflow_texte

enum { MARCHER = 1, REGARDER };
/* Comment la fenêtre est découpée : l'île seule, ou le menu dessous, ou à côté */
enum { SEULE = 1, DESSOUS, A_COTE };

struct ReflowExemplaire {
    const ReflowNoyau *noyau;
    Jeu jeu;
    int arbre;
    /* Les largeurs de l'île et du menu à la dernière image */
    float large_ile, large_menu;
    /* Depuis la dernière visite des fichiers, en secondes */
    float depuis;
    /* Les étoiles prises à la dernière image ; et s'il y a une partie à reprendre */
    int prises;
    bool commencee;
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

#define PIECE(type, nom) ((const type *)e->noyau->piece(e->noyau, T(nom)))

/* Un texte qui s'allonge */
typedef struct {
    char *t;
    size_t taille, place;
} Texte;

static void allonger(void *sortie, ReflowTexte t) {
    Texte *x = sortie;
    if (x->taille + t.taille > x->place) {
        const size_t place = (x->taille + t.taille) * 2;
        char *neuf = realloc(x->t, place);
        if (!neuf) return;
        x->t = neuf;
        x->place = place;
    }
    memcpy(x->t + x->taille, t.debut, t.taille);
    x->taille += t.taille;
}

static void imprimer(void (*ecrire)(void *sortie, ReflowTexte t), void *sortie, const char *forme, ...) {
    char t[160];
    va_list a;
    va_start(a, forme);
    vsnprintf(t, sizeof t, forme, a);
    va_end(a);
    ecrire(sortie, T(t));
}

/* Ce qui survit à la fenêtre : le niveau où l'on joue, et les étoiles de chacun. Une ligne par
 * niveau : s'il a été fini, ses étoiles prises, rangée par rangée, puis son fichier. */
static void ecrire_progres(const Jeu *j, void (*ecrire)(void *sortie, ReflowTexte t), void *sortie) {
    if (j->actuel >= 0) imprimer(ecrire, sortie, "actuel = %s\n", j->niveaux[j->actuel].fichier);
    for (int k = 0; k < j->combien; k++) {
        const Niveau *n = &j->niveaux[k];
        imprimer(ecrire, sortie, "niveau%d = %d ", k, n->fini);
        for (int r = 0; r < COTE; r++) imprimer(ecrire, sortie, r ? ",%x" : "%x", n->prises[r]);
        imprimer(ecrire, sortie, " %s\n", n->fichier);
    }
}

static void lire_progres(Jeu *j, ReflowTexte etat) {
    char cle[16], t[COTE * 9 + 100];
    for (int k = 0; k < NIVEAUX; k++) {
        snprintf(cle, sizeof cle, "niveau%d", k);
        const ReflowTexte v = reflow_lire(etat, cle);
        if (!v.debut) break;
        reflow_copier(v, t, sizeof t);
        uint32_t prises[COTE];
        char *p = t;
        const bool fini = strtol(p, &p, 10) != 0;
        for (int r = 0; r < COTE; r++) {
            prises[r] = (uint32_t)strtoul(p, &p, 16);
            if (*p == ',') p++;
        }
        while (*p == ' ') p++;
        for (int i = 0; i < j->combien; i++) {
            if (strcmp(j->niveaux[i].fichier, p)) continue;
            j->niveaux[i].fini = fini;
            memcpy(j->niveaux[i].prises, prises, sizeof prises);
        }
    }
    reflow_copier(reflow_lire(etat, "actuel"), t, sizeof t);
    for (int i = 0; i < j->combien; i++) {
        if (strcmp(j->niveaux[i].fichier, t) == 0) j->actuel = i;
    }
}

/* Garde la progression pour la prochaine fenêtre */
static void retenir(ReflowExemplaire *e) {
    Texte x = { NULL, 0, 0 };
    ecrire_progres(&e->jeu, allonger, &x);
    const ReflowTexte t = { x.t, x.taille };
    if (x.t) e->noyau->retenir(e->noyau, t);
    free(x.t);
}

static int compter(ReflowExemplaire *e, const Niveau *n, int *total) {
    const Monde *m = PIECE(Monde, "monde");
    *total = 0;
    return m ? m->compter(n, total) : 0;
}

/* Le premier niveau jouable à partir de `k`, ou -1 */
static int jouable(const Jeu *j, int k) {
    while (k < j->combien && !(j->niveaux[k].la && j->niveaux[k].lisible)) k++;
    return k < j->combien ? k : -1;
}

static void visiter(ReflowExemplaire *e) {
    Jeu *j = &e->jeu;
    const Niveaux *n = PIECE(Niveaux, "niveaux");
    e->depuis = 0;
    if (!n || !n->relire(j)) return;
    j->construit = NULL;
    int total;
    if (niveau_actuel(j)) e->prises = compter(e, niveau_actuel(j), &total);
}

static void disposer(ReflowExemplaire *e, int arbre) {
    static const char *const ARBRES[] = { "", "lignes(monde graphique)", "lignes(monde graphique 2, menu interface 3)", "colonnes(menu interface 300dp, monde graphique)" };
    if (arbre == e->arbre) return;
    e->arbre = arbre;
    e->large_ile = e->large_menu = 0;
    reflow_surfaces(e->noyau)->decouper(e->noyau, T(ARBRES[arbre]));
}

static void montrer(ReflowExemplaire *e, int ecran) {
    e->jeu.ecran = ecran;
    e->jeu.vers_x = e->jeu.vers_y = 0;
    e->jeu.saut = false;
    if (ecran != MENU) disposer(e, SEULE);
    else if (e->arbre < DESSOUS) disposer(e, e->large_ile >= 600 ? A_COTE : DESSOUS);
    e->noyau->reveiller();
}

/* Va au départ du niveau `k` ; fini, il recommence */
static void jouer(ReflowExemplaire *e, int k, bool recommencer) {
    Jeu *j = &e->jeu;
    const Deplacement *d = PIECE(Deplacement, "deplacement");
    int total;
    j->actuel = k;
    j->construit = NULL;
    e->prises = compter(e, &j->niveaux[k], &total);
    if (recommencer || e->prises == total) {
        memset(j->niveaux[k].prises, 0, sizeof j->niveaux[k].prises);
        e->prises = 0;
    }
    j->tour = j->cap = 0;
    if (d) d->placer(j);
    e->commencee = true;
    retenir(e);
    montrer(e, PARTIE);
}

static ReflowExemplaire *creer(const ReflowNoyau *noyau, ReflowTexte etat) {
    ReflowExemplaire *e = calloc(1, sizeof *e);
    if (!e) return NULL;
    e->noyau = noyau;
    Jeu *j = &e->jeu;
    j->actuel = -1;
    visiter(e);
    lire_progres(j, etat);
    if (!niveau_actuel(j)) j->actuel = jouable(j, 0);
    int total;
    if (niveau_actuel(j)) e->prises = compter(e, niveau_actuel(j), &total);
    /* L'état ne tient que des entiers : les millimètres et les dixièmes de degré suffisent */
    const Deplacement *d = PIECE(Deplacement, "deplacement");
    if (d) d->placer(j);
    /* Une partie en cours : Reflow s'est fermée, ou le jeu vient d'être recompilé */
    e->commencee = reflow_lire_entier(etat, "commencee", 0) && niveau_actuel(j);
    if (e->commencee) {
        j->x = reflow_lire_entier(etat, "x", 0) / 1000.0f;
        j->y = reflow_lire_entier(etat, "y", 0) / 1000.0f;
        j->z = reflow_lire_entier(etat, "z", 0) / 1000.0f;
    }
    j->cap = reflow_lire_entier(etat, "cap", 0) / 10.0f;
    j->tour = reflow_lire_entier(etat, "tour", 0) / 10.0f;
    j->hausse = reflow_lire_entier(etat, "hausse", 350) / 10.0f;
    j->recul = reflow_lire_entier(etat, "recul", 7000) / 1000.0f;
    j->cube = faire_cube(noyau);
    j->carre = faire_carre(noyau);
    j->herbe = faire_herbe(noyau);
    j->eau = reflow_graphique(noyau)->nuanceur(noyau, T("eau"));
    j->carte = reflow_graphique(noyau)->image(noyau, 0, 256, 256, NULL, 0);
    j->effets = reflow_son(noyau)->entree(noyau, T("Effets"));
    j->etoile = faire_etoile(noyau);
    const long long ecran = reflow_lire_entier(etat, "ecran", MENU);
    montrer(e, e->commencee && (ecran == PARTIE || ecran == GAGNE) ? (int)ecran : MENU);
    reflow_fenetre(noyau)->minimum(noyau, 280, 240);
    return e;
}

static void sauver(ReflowExemplaire *e, void (*ecrire)(void *sortie, ReflowTexte t), void *sortie) {
    const Jeu *j = &e->jeu;
    imprimer(ecrire, sortie, "ecran = %d\ncommencee = %d\n", j->ecran, e->commencee);
    imprimer(ecrire, sortie, "x = %d\ny = %d\nz = %d\ncap = %d\n", (int)(j->x * 1000), (int)(j->y * 1000), (int)(j->z * 1000), (int)(j->cap * 10));
    imprimer(ecrire, sortie, "tour = %d\nhausse = %d\nrecul = %d\n", (int)(j->tour * 10), (int)(j->hausse * 10), (int)(j->recul * 1000));
    ecrire_progres(j, ecrire, sortie);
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

/* Pendant la partie, par-dessus l'image : touché avant elle */
static void calque_partie(ReflowExemplaire *e, const ReflowSurface *s, const char *etoiles) {
    const ReflowInterface *ui = reflow_interface(e->noyau);
    ui->placer(s, 12, 10, 150);
    ui->paragraphe(s, T(etoiles));
    if (ui->bouton(s, T("Menu"))) montrer(e, MENU);
    if (ui->bouton(s, T("Recommencer"))) jouer(e, e->jeu.actuel, true);
}

static void calque_gagne(ReflowExemplaire *e, const ReflowSurface *s, const Niveau *n) {
    const ReflowInterface *ui = reflow_interface(e->noyau);
    const float large = fminf(s->largeur - 24, 300);
    const int suivant = jouable(&e->jeu, e->jeu.actuel + 1);
    char t[160];
    ui->placer(s, (s->largeur - large) / 2, fmaxf(s->hauteur * 0.2f, 10), large);
    ui->grand_texte(s, T("Bravo !"), REFLOW_CENTRE);
    snprintf(t, sizeof t, "%s : toutes les étoiles sont prises.", n->nom);
    ui->paragraphe(s, T(t));
    if (suivant >= 0 && ui->bouton(s, T("Niveau suivant"))) {
        jouer(e, suivant, false);
        return;
    }
    ui->rangee(s, NULL, 2);
    if (ui->bouton(s, T("Rejouer"))) jouer(e, e->jeu.actuel, true);
    if (ui->bouton(s, T("Menu"))) montrer(e, MENU);
}

static void dessiner_menu(ReflowExemplaire *e, const ReflowSurface *s) {
    const ReflowInterface *ui = reflow_interface(e->noyau);
    Jeu *j = &e->jeu;
    const Niveau *ici = niveau_actuel(j);
    int total, prises = ici ? compter(e, ici, &total) : 0, choisi = -1;
    if (ici && e->commencee && prises < total && ui->bouton(s, T("Reprendre"))) montrer(e, PARTIE);
    ui->section(s, T("Niveaux"));
    bool aucun = true;
    for (int k = 0; k < j->combien; k++) {
        const Niveau *n = &j->niveaux[k];
        if (!n->la) continue;
        aucun = false;
        char detail[40] = "illisible";
        if (n->lisible) {
            prises = compter(e, n, &total);
            if (n->fini) snprintf(detail, sizeof detail, "terminé");
            else snprintf(detail, sizeof detail, "%d sur %d", prises, total);
        }
        if (ui->ligne_icone(s, T(""), T(n->nom), T(detail), k == j->actuel) && n->lisible) choisi = k;
        if (n->faute[0]) ui->paragraphe(s, T(n->faute));
    }
    if (aucun) ui->paragraphe(s, T("Aucun niveau : il faut au moins un fichier .txt dans Reflow/modules/jeu/niveaux."));
    const bool plein = reflow_fenetre(e->noyau)->vue(e->noyau) == REFLOW_PLEIN_ECRAN;
    if (ui->bouton(s, T(plein ? "Réduire" : "Plein écran"))) reflow_fenetre(e->noyau)->plein_ecran(e->noyau, !plein);
    if (choisi >= 0) jouer(e, choisi, false);
}

static void dessiner(ReflowExemplaire *e, const ReflowSurface *s) {
    Jeu *j = &e->jeu;
    if (reflow_est(s, "menu")) {
        e->large_menu = s->largeur;
        if (j->ecran == MENU) dessiner_menu(e, s);
        return;
    }
    e->large_ile = s->largeur;
    /* Le menu à côté de l'île s'il y a la largeur, sinon dessous */
    if (j->ecran == MENU && e->large_menu > 0) {
        if (e->arbre == A_COTE && e->large_ile + e->large_menu < 560) disposer(e, DESSOUS);
        else if (e->arbre == DESSOUS && e->large_ile >= 600) disposer(e, A_COTE);
    }
    const Affichage *affichage = PIECE(Affichage, "affichage");
    const Deplacement *d = PIECE(Deplacement, "deplacement");
    const float dt = reflow_graphique(e->noyau)->animer(s);
    j->temps = fmodf(j->temps + dt, 3600);
    e->depuis += dt;
    if (e->depuis > 1) visiter(e);
    if (!niveau_actuel(j)) {
        j->actuel = jouable(j, 0);
        if (d) d->placer(j);
        if (j->ecran != MENU) montrer(e, MENU);
    }
    if (j->ecran == PARTIE) {
        lire_les_doigts(e, s);
        if (d) d->avancer(e->noyau, j, dt);
    }
    if (affichage) affichage->peindre(e->noyau, j, s);

    Niveau *n = niveau_actuel(j);
    if (!n) {
        e->noyau->ligne(e->noyau, T("Aucun niveau"));
        return;
    }
    int total;
    const int prises = compter(e, n, &total);
    char t[160];
    if (j->ecran == PARTIE && prises != e->prises) {
        e->prises = prises;
        if (prises == total) {
            n->fini = true;
            montrer(e, GAGNE);
        }
        retenir(e);
    }
    snprintf(t, sizeof t, "%s : %d sur %d", n->nom, prises, total);
    e->noyau->ligne(e->noyau, T(t));
    snprintf(t, sizeof t, "Étoiles : %d sur %d", prises, total);
    if (j->ecran == PARTIE) calque_partie(e, s, t);
    else if (j->ecran == GAGNE) calque_gagne(e, s, n);
}

static const ReflowModule MODULE = {
    .contrat = REFLOW_CONTRAT, .taille = sizeof MODULE,
    .creer = creer, .sauver = sauver, .detruire = detruire, .dessiner = dessiner,
};

const ReflowModule *reflow_module(void) { return &MODULE; }
