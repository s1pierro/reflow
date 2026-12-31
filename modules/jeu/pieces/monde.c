/* La pièce `monde` : l'île, et la hauteur du sol.
 *
 * À essayer pendant que vous jouez : changez une case, puis « Compiler et charger ». L'île
 * change sous le joueur, qui ne bouge pas. */
#include "../commun.h"

static const char *const ILE[COTE] = {
    "~~~~~~~~~~~~",
    "~~000*000~~~",
    "~0000000000~",
    "~*0012100*0~",
    "~0001*10000~",
    "~0000000000~",
    "~0~~00000*0~",
    "~0*~0011000~",
    "~00001210*0~",
    "~~0*00*000~~",
    "~~~000000~~~",
    "~~~~~~~~~~~~",
};

static char lire(const ReflowNoyau *noyau, int i, int j) {
    (void)noyau;
    return i >= 0 && i < COTE && j >= 0 && j < COTE ? ILE[j][i] : '~';
}

static float hauteur(char c) { return c == '~' ? -100.0f : c == '*' ? 0.0f : (float)(c - '0'); }

static float sol(const ReflowNoyau *noyau, float x, float z, float rayon) {
    float h = -100;
    for (int k = 0; k < 4; k++) {
        float cx = x + (k & 1 ? rayon : -rayon), cz = z + (k & 2 ? rayon : -rayon);
        h = fmaxf(h, hauteur(lire(noyau, (int)floorf(cx), (int)floorf(cz))));
    }
    return h;
}

static const Monde FONCTIONS = { lire, sol };
static const ReflowPiece PIECE = { REFLOW_CONTRAT, sizeof PIECE, REFLOW_T("monde"), &FONCTIONS };
const ReflowPiece *reflow_piece(void) { return &PIECE; }
