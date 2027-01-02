/* De vrais phares, la nuit. À un joueur, Colin McRae Rally 2.0 éclaire son décor autant sur les côtés
 * que devant la voiture. On lit où sont la vue et la voiture, et la grande image assombrit ce que les
 * phares n'éclairent pas. */

/* L'étape du moment ; le mode de jeu et le nombre de joueurs ; l'heure de départ de chaque étape */
#define P_ETAPE 0x800504b0u
#define P_MODE 0x800504b4u
#define P_HEURES 0x80049250u
/* Du monde à la vue : trois lignes de trois, puis ce qui s'ajoute. La fiche de la vue commence par ce
 * qui l'étire ensuite, dans chaque sens. */
#define P_MONDE 0x80056e98u
#define P_FICHE 0x800da0f0u
/* Quelle voiture la vue suit : par `P_SUIVIE` et `P_CHOIX`, son numéro dans `P_VOITURES` */
#define P_CHOIX 0x800dab54u
#define P_SUIVIE 0x800da8d4u
#define P_VOITURES 0x800de450u
/* Dans la fiche de la voiture : sa place, puis vers l'avant, le haut et le côté */
#define P_PLACE 0x2a4u
#define P_AVANT 0x31cu
#define P_HAUT 0x328u
#define P_COTE 0x334u

static double p_nombre(Console *c, uint32_t a) { return (int32_t)lire32(c, a) / 65536.0; }
static bool p_fiche(uint32_t a) { return a >= 0x80010000u && a <= 0x801ff000u && !(a & 3); }

/* Le jeu dit nuit à partir de 21 h. En arcade, il ne fait jamais nuit. */
static bool phares_nuit(Console *c) {
    const uint32_t e = lire32(c, P_ETAPE), pays = e >> 20 & 31, etape = e >> 25 & 31, mode = lire32(c, P_MODE);
    return (mode >> 2 & 3) < 2 && !(mode >> 12 & 1) && pays < 8 && etape < 11 && lire8(c, P_HEURES + pays * 22 + etape * 2) >= 21;
}

/* La vue, ce qui l'étire, et où elle voit la voiture */
static void phares_vue(Machine *m, double vue[3][3], double *place, double *etire) {
    Console *c = m->c;
    for (uint32_t k = 0; k < 3; k++) {
        place[k] = p_nombre(c, P_MONDE + 36 + 4 * k);
        for (uint32_t i = 0; i < 3; i++) {
            vue[k][i] = p_nombre(c, P_MONDE + 12 * k + 4 * i);
            place[k] += vue[k][i] * p_nombre(c, m->suivie + P_PLACE + 4 * i);
        }
        etire[k] = p_nombre(c, m->fiche + 16 * k);
    }
}

/* L'objet du moment garde-t-il sa lumière ? C'est le cas du ciel, et de la voiture elle-même. Ses
 * points se suivent : on ne regarde que le premier. */
static bool phares_hors(Machine *m, const int32_t *axes) {
    const Console *c = m->c;
    if (!m->suivie) return false;
    if (!memcmp(m->objet, c->gc, sizeof m->objet)) return m->hors;
    memcpy(m->objet, c->gc, sizeof m->objet);
    double vue[3][3], place[3], etire[3];
    phares_vue(m, vue, place, etire);
    return m->hors = g_ciel(c, axes) || phares_piece(axes, (const int32_t *)c->gc + G_PLACE, vue, place, etire);
}

/* Où sont les phares, vus d'ici : pendant que le jeu calcule l'image, tout est à sa place */
static void phares_lire(Machine *m) {
    Console *c = m->c;
    memset(&m->phares, 0, sizeof m->phares);
    m->suivie = 0;
    if (!atomic_load_explicit(&m->nuit, memory_order_relaxed) || m->morceau < 0 || strcmp(MORCEAUX[m->morceau].nom, D_COURSE) || !phares_nuit(c)) return;
    const uint32_t numero = lire8(c, P_SUIVIE + (lire8(c, P_CHOIX) & 1) * 84 + 2);
    const uint32_t voiture = numero < 8 ? lire32(c, P_VOITURES + 4 * numero) : 0;
    m->fiche = lire32(c, P_FICHE);
    if (!p_fiche(voiture) || !p_fiche(m->fiche)) return;
    m->suivie = voiture;
    static const uint32_t AXES[3] = { P_AVANT, P_COTE, P_HAUT };
    double vue[3][3], place[3], axes[3][3], etire[3];
    phares_vue(m, vue, place, etire);
    for (uint32_t k = 0; k < 3; k++) for (uint32_t i = 0; i < 3; i++) axes[k][i] = p_nombre(c, voiture + AXES[k] + 4 * i);
    phares_regler(&m->phares, vue, axes, place, etire, (double)(c->gc[G_H] & 0xffff), (int32_t)c->gc[G_OFX] / 65536.0, (int32_t)c->gc[G_OFY] / 65536.0, calcul_large(c) ? 0.75 : 1);
}
