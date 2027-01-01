/* La pièce `affichage` : l'image, en trois passes. L'île vue de haut, dans une image à part ;
 * l'île vue par le joueur ; puis, par-dessus, la petite carte.
 *
 * À essayer pendant que vous jouez : changez SOLS ou FINESSE, puis « Compiler et charger ». */
#include "../commun.h"

/* La couleur du sol, de la hauteur 0 à 5 et plus */
static const uint8_t SOLS[6][3] = { { 153, 217, 115 }, { 191, 204, 115 }, { 217, 199, 158 }, { 190, 178, 165 }, { 205, 205, 210 }, { 245, 248, 252 } };
/* 1 : chaque pixel est calculé ; 0,5 : un sur quatre, plus vite et moins net */
#define FINESSE 1.0f
#define CARTE 110.0f
#define DEGRE 0.017453293f

/* Son adresse dit que le terrain vient de cette version de la pièce */
static const char VERSION = 0;

/* Une face : son coin, ses deux axes, dont le produit est sa normale, et sa teinte */
static void face(ReflowPoint *p, uint32_t *n, uint32_t f, const float coin[3], const float u[3], const float v[3], float haute, const uint8_t c[3]) {
    const float nx = u[1] * v[2] - u[2] * v[1], ny = u[2] * v[0] - u[0] * v[2], nz = u[0] * v[1] - u[1] * v[0];
    for (int k = 0; k < 4; k++) {
        const float a = (float)(k & 1), b = (float)(k >> 1) * haute;
        const ReflowPoint q = {
            coin[0] + a * u[0] + b * v[0], coin[1] + a * u[1] + b * v[1], coin[2] + a * u[2] + b * v[2],
            nx, ny, nz, a, haute - b, c[0], c[1], c[2], 255,
        };
        p[f * 4 + (uint32_t)k] = q;
    }
    static const uint32_t COINS[6] = { 0, 1, 2, 2, 1, 3 };
    for (int k = 0; k < 6; k++) n[f * 6 + (uint32_t)k] = f * 4 + COINS[k];
}

/* Toute l'île en un seul maillage : le dessus des cases, et les côtés qui se voient */
static void construire(const ReflowNoyau *noyau, const ReflowGraphique *g, const Monde *monde, Jeu *j, const Niveau *n) {
    static const float X[3] = { 1, 0, 0 }, Y[3] = { 0, 1, 0 }, Z[3] = { 0, 0, 1 }, MX[3] = { -1, 0, 0 }, MZ[3] = { 0, 0, -1 };
    /* Pour chaque côté : la case voisine, le coin d'où il part, et son axe couché */
    static const struct { int i, k; float x, z; const float *u; } COTES[4] = { { 0, 1, 0, 1, X }, { 0, -1, 1, 0, MX }, { 1, 0, 1, 1, MZ }, { -1, 0, 0, 0, Z } };
    const size_t faces = (size_t)n->large * (size_t)n->haut * 5;
    ReflowPoint *p = malloc(faces * 4 * sizeof *p);
    uint32_t *t = malloc(faces * 6 * sizeof *t), f = 0;
    for (int k = 0; p && t && k < n->haut; k++) {
        for (int i = 0; i < n->large; i++) {
            const char c = monde->lire(n, i, k);
            if (c == '~') continue;
            const float h = monde->hauteur(c);
            const uint8_t *teinte = SOLS[h < 5 ? (int)h : 5];
            const float coin[3] = { (float)i, h, (float)k + 1 };
            face(p, t, f++, coin, X, MZ, 1, teinte);
            for (int a = 0; a < 4; a++) {
                const float bas = fmaxf(monde->hauteur(monde->lire(n, i + COTES[a].i, k + COTES[a].k)), -1);
                if (bas >= h) continue;
                const float pied[3] = { (float)i + COTES[a].x, bas, (float)k + COTES[a].z };
                face(p, t, f++, pied, COTES[a].u, Y, h - bas, teinte);
            }
        }
    }
    if (f) j->terrain = g->maillage(noyau, j->terrain, p, f * 4, t, f * 6);
    j->construit = &VERSION;
    free(p);
    free(t);
}

static void cube(const ReflowGraphique *g, const Jeu *j, const ReflowSurface *s, const float place[16], float h, const float couleur[4]) {
    float m[16];
    memcpy(m, place, sizeof m);
    reflow_agrandir(m, h, h, h);
    g->dessiner(s, j->cube, REFLOW_NUANCEUR_ECLAIRE, m, couleur, 0, NULL);
}

static void ile(const ReflowGraphique *g, const Monde *monde, const Jeu *j, const Niveau *n, const ReflowSurface *s) {
    static const float OR[4] = { 1, 0.80f, 0.20f, 1 }, ROUGE[4] = { 0.90f, 0.30f, 0.25f, 1 }, PEAU[4] = { 1, 0.85f, 0.70f, 1 };
    float m[16];
    g->dessiner(s, j->terrain, REFLOW_NUANCEUR_TEXTURE, NULL, NULL, j->herbe, NULL);
    for (int k = 0; k < n->haut; k++) {
        for (int i = 0; i < n->large; i++) {
            const char c = monde->lire(n, i, k);
            if (!monde->est_etoile(c) || n->prises[k] >> i & 1) continue;
            reflow_origine(m);
            reflow_deplacer(m, (float)i + 0.5f, monde->hauteur(c) + 0.3f + 0.08f * sinf(j->temps * 3 + (float)i), (float)k + 0.5f);
            reflow_tourner(m, 0, 1, 0, j->temps * 120);
            cube(g, j, s, m, 0.32f, OR);
        }
    }
    reflow_origine(m);
    reflow_deplacer(m, j->x, j->y, j->z);
    reflow_tourner(m, 0, 1, 0, j->cap);
    cube(g, j, s, m, 0.5f, ROUGE);
    reflow_deplacer(m, 0, 0.5f, 0.06f);
    cube(g, j, s, m, 0.34f, PEAU);
    /* L'eau, transparente, en dernier : son nuanceur est dans nuanceurs/eau.glsl */
    const float bleu[4] = { 0.15f, 0.45f, 0.70f, 0.85f }, nombres[4] = { j->temps, 0, 0, 0 };
    reflow_origine(m);
    reflow_deplacer(m, -30, -0.35f, -30);
    reflow_tourner(m, 1, 0, 0, 90);
    reflow_agrandir(m, (float)n->large + 60, (float)n->haut + 60, 1);
    g->dessiner(s, j->carre, j->eau, m, bleu, 0, nombres);
}

static void peindre(const ReflowNoyau *noyau, Jeu *j, const ReflowSurface *s) {
    const ReflowGraphique *g = reflow_graphique(noyau);
    const Monde *monde = noyau->piece(noyau, reflow_texte("monde"));
    const Niveau *n = niveau_actuel(j);
    float vue[16], m[16];
    if (!monde || !n) {
        static const float NUIT[4] = { 0.15f, 0.20f, 0.28f, 1 };
        reflow_camera_plate(vue, s->largeur, s->hauteur);
        g->commencer(s, vue, NUIT, 1);
        return;
    }
    if (j->construit != &VERSION) construire(noyau, g, monde, j, n);
    const float cote = (float)(n->large > n->haut ? n->large : n->haut), mi_x = (float)n->large / 2, mi_z = (float)n->haut / 2;

    /* Dans le menu, la caméra fait le tour de l'île */
    if (j->ecran == MENU) {
        const float rapport = s->largeur / s->hauteur, a = j->temps * 8 * DEGRE, recul = (cote * 1.05f + 3) / fminf(rapport * 1.25f, 1), cible[3] = { mi_x, 0, mi_z };
        const float oeil[3] = { mi_x + recul * sinf(a), recul * 0.62f, mi_z + recul * cosf(a) };
        reflow_camera(vue, oeil, cible, 50, rapport, 0.5f, 160);
        if (g->commencer(s, vue, n->ciel, FINESSE)) ile(g, monde, j, n, s);
        return;
    }

    const float haut[3] = { mi_x, cote * 1.25f, mi_z + 0.5f }, milieu[3] = { mi_x, 0, mi_z };
    reflow_camera(vue, haut, milieu, 50, 1, 1, 80);
    if (g->commencer_image(s, j->carte, vue, n->ciel)) ile(g, monde, j, n, s);

    const float a = j->tour * DEGRE, b = j->hausse * DEGRE;
    const float tete[3] = { j->x, j->y + 0.6f, j->z };
    const float vers[3] = { sinf(a) * cosf(b), sinf(b), cosf(a) * cosf(b) };
    /* La caméra s'arrête avant d'entrer dans un bloc */
    float recul = 0;
    while (recul < j->recul) {
        const float d = fminf(recul + 0.1f, j->recul);
        if (monde->sol(n, tete[0] + d * vers[0], tete[2] + d * vers[2], 0.15f) > tete[1] + d * vers[1] - 0.15f) break;
        recul = d;
    }
    recul = fmaxf(recul, 0.8f);
    const float oeil[3] = { tete[0] + recul * vers[0], tete[1] + recul * vers[1], tete[2] + recul * vers[2] };
    reflow_camera(vue, oeil, tete, 50, s->largeur / s->hauteur, 0.1f, 80);
    if (g->commencer(s, vue, n->ciel, FINESSE)) ile(g, monde, j, n, s);

    /* Sans ciel : par-dessus l'image */
    const float cadre[4] = { 0, 0, 0, 0.5f };
    reflow_camera_plate(vue, s->largeur, s->hauteur);
    g->commencer(s, vue, NULL, FINESSE);
    reflow_origine(m);
    reflow_deplacer(m, s->largeur - CARTE - 14, 10, 0);
    reflow_agrandir(m, CARTE + 4, CARTE + 4, 1);
    g->dessiner(s, j->carre, REFLOW_NUANCEUR_UNI, m, cadre, 0, NULL);
    reflow_origine(m);
    reflow_deplacer(m, s->largeur - CARTE - 12, 12, 1);
    reflow_agrandir(m, CARTE, CARTE, 1);
    g->dessiner(s, j->carre, REFLOW_NUANCEUR_TEXTURE, m, NULL, j->carte, NULL);
}

static const Affichage FONCTIONS = { peindre };
static const ReflowPiece PIECE = { REFLOW_CONTRAT, sizeof PIECE, REFLOW_T("affichage"), &FONCTIONS };
const ReflowPiece *reflow_piece(void) { return &PIECE; }
