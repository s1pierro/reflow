/* La distance d'affichage : jusqu'où un jeu dessine son décor. Chaque jeu la range où il veut ; on ne
 * connaît que celle de Colin McRae Rally 2.0. */

/* La limite du jeu entier, dans son exécutable ; puis, en course, une par joueur, que le jeu change
 * d'une portion de circuit à l'autre. En unités du jeu, décalées de 16. */
#define D_LIMITE 0x80049104u
#define D_JOUEURS 0x800dab34u
#define D_COURSE "CMR2/GAME.OVR"
/* Combien de carrés de décor il retient autour de la vue : 16, ou 12 à deux joueurs */
#define D_CARRES 0x80049e9cu
#define D_LOIN (200u << 16)
#define D_CARRES_LOIN 24

static bool distance_connue(void) { return strstr(DOSSIER, "/ps1-sles_02605") != NULL; }

/* À chaque instant : le jeu réécrit ses distances quand il veut. À deux joueurs, rien ne change. Les
 * portions que ses auteurs ont beaucoup raccourcies, comme la nuit, non plus. */
static void distance_suivre(Machine *m) {
    Console *c = m->c;
    const uint32_t limite = lire32(c, D_LIMITE);
    if (limite != 150u << 16 && limite != D_LOIN) return;
    const bool course = m->morceau >= 0 && !strcmp(MORCEAUX[m->morceau].nom, D_COURSE);
    const uint32_t carres = course ? lire32(c, D_CARRES) : 0;
    const bool loin = atomic_load_explicit(&m->loin, memory_order_relaxed) && (carres == 16 || carres == D_CARRES_LOIN);
    if (limite != (loin ? D_LOIN : 150u << 16)) ecrire32(c, D_LIMITE, loin ? D_LOIN : 150u << 16);
    if (!course) {
        memset(&m->distance, 0, sizeof m->distance);
        return;
    }
    if (carres == (loin ? 16 : D_CARRES_LOIN)) ecrire32(c, D_CARRES, loin ? D_CARRES_LOIN : 16);
    for (uint32_t k = 0; k < 2; k++) {
        const uint32_t v = lire32(c, D_JOUEURS + 4 * k);
        if (v != m->distance.mise[k]) m->distance.origine[k] = v;
        const uint32_t o = m->distance.origine[k], d = o >> 16;
        m->distance.mise[k] = loin && !(o & 0xffff) && (d == 100 || d == 120 || d == 150 || d == 200) ? D_LOIN : o;
        if (m->distance.mise[k] != v) ecrire32(c, D_JOUEURS + 4 * k, m->distance.mise[k]);
    }
}

