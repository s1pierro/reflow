/* La pièce `deplacement` : marcher, sauter, tomber, prendre les étoiles.
 *
 * À essayer pendant que vous jouez : changez SAUT ou VITESSE, puis « Compiler et charger ». */
#include "../commun.h"

#define VITESSE 3.5f  /* mètres par seconde */
#define SAUT 6.0f     /* la vitesse vers le haut, au départ d'un saut */
#define PESANTEUR 14.0f
#define RAYON 0.28f

static void placer(Jeu *j) {
    const Niveau *n = niveau_actuel(j);
    j->x = n ? (float)n->depart_i + 0.5f : 0;
    j->y = 0;
    j->z = n ? (float)n->depart_k + 0.5f : 0;
    j->chute = 0;
}

static void avancer(const ReflowNoyau *noyau, Jeu *j, float dt) {
    const Monde *monde = noyau->piece(noyau, reflow_texte("monde"));
    Niveau *n = niveau_actuel(j);
    if (!monde || !n) return;
    /* La marche suit le regard de la caméra */
    const float a = j->tour * 0.017453293f, s = sinf(a), c = cosf(a);
    const float dx = c * j->vers_x + s * j->vers_y, dz = -s * j->vers_x + c * j->vers_y;
    if (dx * dx + dz * dz > 0.01f) {
        /* Un axe après l'autre : contre un bloc, le joueur glisse */
        const float x = j->x + dx * VITESSE * dt, z = j->z + dz * VITESSE * dt;
        if (monde->sol(n, x, j->z, RAYON) <= j->y + 0.05f) j->x = x;
        if (monde->sol(n, j->x, z, RAYON) <= j->y + 0.05f) j->z = z;
        j->cap = atan2f(dx, dz) / 0.017453293f;
    }
    const float sol = monde->sol(n, j->x, j->z, RAYON);
    if (j->saut && j->y <= sol + 0.01f) j->chute = SAUT;
    j->saut = false;
    j->chute -= PESANTEUR * dt;
    j->y += j->chute * dt;
    if (j->y <= sol && sol > -50) {
        j->y = sol;
        j->chute = 0;
    }
    /* Tombé à l'eau */
    if (j->y < -3) placer(j);
    const int i = (int)floorf(j->x), k = (int)floorf(j->z);
    const char ici = monde->lire(n, i, k);
    if (monde->est_etoile(ici) && j->y < monde->hauteur(ici) + 1 && !(n->prises[k] >> i & 1)) {
        n->prises[k] |= 1u << i;
        /* Chaque étoile tinte un peu plus haut que la précédente, d'un demi-ton */
        int total;
        const int prises = monde->compter(n, &total);
        reflow_son(noyau)->jouer(noyau, j->effets, j->etoile, 0.7f, powf(2, (float)(prises - 1) / 12), false);
    }
}

static const Deplacement FONCTIONS = { placer, avancer };
static const ReflowPiece PIECE = { REFLOW_CONTRAT, sizeof PIECE, REFLOW_T("deplacement"), &FONCTIONS };
const ReflowPiece *reflow_piece(void) { return &PIECE; }
