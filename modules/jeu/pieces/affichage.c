/* La pièce `affichage` : l'image, en trois passes. L'île vue de haut, dans une image à part ;
 * l'île vue par le joueur ; puis, par-dessus, la petite carte.
 *
 * À essayer pendant que vous jouez : changez CIEL ou FINESSE, puis « Compiler et charger ». */
#include "../commun.h"

static const float CIEL[4] = { 0.55f, 0.75f, 0.92f, 1 };
/* 1 : chaque pixel est calculé ; 0,5 : un sur quatre, plus vite et moins net */
#define FINESSE 1.0f
#define CARTE 110.0f

static void cube(const ReflowGraphique *g, const Jeu *j, const ReflowSurface *s, const float place[16], float h, const float couleur[4], uint32_t nuanceur, uint32_t image) {
    float m[16];
    memcpy(m, place, sizeof m);
    reflow_agrandir(m, h, h, h);
    g->dessiner(s, j->cube, nuanceur, m, couleur, image, NULL);
}

static void ile(const ReflowNoyau *noyau, const ReflowGraphique *g, const Jeu *j, const ReflowSurface *s) {
    static const float VERTS[4][4] = { { 0.60f, 0.85f, 0.45f, 1 }, { 0.75f, 0.80f, 0.45f, 1 }, { 0.85f, 0.78f, 0.62f, 1 }, { 0.92f, 0.92f, 0.92f, 1 } };
    static const float OR[4] = { 1, 0.80f, 0.20f, 1 }, ROUGE[4] = { 0.90f, 0.30f, 0.25f, 1 }, PEAU[4] = { 1, 0.85f, 0.70f, 1 };
    const Monde *monde = noyau->piece(noyau, reflow_texte("monde"));
    float m[16];
    for (int k = 0; monde && k < COTE; k++) {
        for (int i = 0; i < COTE; i++) {
            const char c = monde->lire(noyau, i, k);
            if (c == '~') continue;
            const int h = c == '*' ? 0 : c - '0';
            reflow_origine(m);
            reflow_deplacer(m, i + 0.5f, -1, k + 0.5f);
            reflow_agrandir(m, 1, 1 + h, 1);
            g->dessiner(s, j->cube, REFLOW_NUANCEUR_TEXTURE, m, VERTS[h < 3 ? h : 3], j->herbe, NULL);
            if (c == '*' && !(j->prises[k] >> i & 1)) {
                reflow_origine(m);
                reflow_deplacer(m, i + 0.5f, 0.3f + 0.08f * sinf(j->temps * 3 + i), k + 0.5f);
                reflow_tourner(m, 0, 1, 0, j->temps * 120);
                cube(g, j, s, m, 0.32f, OR, REFLOW_NUANCEUR_ECLAIRE, 0);
            }
        }
    }
    reflow_origine(m);
    reflow_deplacer(m, j->x, j->y, j->z);
    reflow_tourner(m, 0, 1, 0, j->cap);
    cube(g, j, s, m, 0.5f, ROUGE, REFLOW_NUANCEUR_ECLAIRE, 0);
    reflow_deplacer(m, 0, 0.5f, 0.06f);
    cube(g, j, s, m, 0.34f, PEAU, REFLOW_NUANCEUR_ECLAIRE, 0);
    /* L'eau, transparente, en dernier : son nuanceur est dans nuanceurs/eau.glsl */
    const float bleu[4] = { 0.15f, 0.45f, 0.70f, 0.85f }, nombres[4] = { j->temps, 0, 0, 0 };
    reflow_origine(m);
    reflow_deplacer(m, -20, -0.35f, -20);
    reflow_tourner(m, 1, 0, 0, 90);
    reflow_agrandir(m, 52, 52, 1);
    g->dessiner(s, j->carre, j->eau, m, bleu, 0, nombres);
}

static void peindre(const ReflowNoyau *noyau, const Jeu *j, const ReflowSurface *s) {
    const ReflowGraphique *g = reflow_graphique(noyau);
    float vue[16], m[16];
    const float haut[3] = { 6, 15, 6.5f }, milieu[3] = { 6, 0, 6 };
    reflow_camera(vue, haut, milieu, 50, 1, 1, 40);
    if (g->commencer_image(s, j->carte, vue, CIEL)) ile(noyau, g, j, s);

    const float a = j->tour * 0.017453293f, b = j->hausse * 0.017453293f;
    const float tete[3] = { j->x, j->y + 0.6f, j->z };
    const float oeil[3] = { tete[0] + j->recul * sinf(a) * cosf(b), tete[1] + j->recul * sinf(b), tete[2] + j->recul * cosf(a) * cosf(b) };
    reflow_camera(vue, oeil, tete, 50, s->largeur / s->hauteur, 0.1f, 80);
    if (g->commencer(s, vue, CIEL, FINESSE)) ile(noyau, g, j, s);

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
