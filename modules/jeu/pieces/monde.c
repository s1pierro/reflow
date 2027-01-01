/* La pièce `monde` : ce que veut dire chaque case de la carte, et la hauteur du sol.
 *
 * Les cartes, elles, sont dans `niveaux/`. */
#include "../commun.h"

static char lire(const Niveau *n, int i, int k) { return i >= 0 && i < n->large && k >= 0 && k < n->haut ? n->cases[k][i] : '~'; }

static float hauteur(char c) {
    if (c == '~') return -100;
    if (c >= '0' && c <= '9') return (float)(c - '0');
    if (c >= 'a' && c <= 'i') return (float)(c - 'a' + 1);
    return 0;
}

static bool est_etoile(char c) { return c == '*' || (c >= 'a' && c <= 'i'); }

static float sol(const Niveau *n, float x, float z, float rayon) {
    float h = -100;
    for (int k = 0; k < 4; k++) {
        const float cx = x + (k & 1 ? rayon : -rayon), cz = z + (k & 2 ? rayon : -rayon);
        h = fmaxf(h, hauteur(lire(n, (int)floorf(cx), (int)floorf(cz))));
    }
    return h;
}

static int compter(const Niveau *n, int *total) {
    int prises = 0;
    *total = 0;
    for (int k = 0; k < n->haut; k++) {
        for (int i = 0; i < n->large; i++) {
            if (!est_etoile(n->cases[k][i])) continue;
            ++*total;
            prises += n->prises[k] >> i & 1;
        }
    }
    return prises;
}

static const Monde FONCTIONS = { lire, hauteur, est_etoile, sol, compter };
static const ReflowPiece PIECE = { REFLOW_CONTRAT, sizeof PIECE, REFLOW_T("monde"), &FONCTIONS };
const ReflowPiece *reflow_piece(void) { return &PIECE; }
