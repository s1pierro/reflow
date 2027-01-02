/* La haute définition : la même image, en deux, trois ou quatre fois plus large et plus haut. Écrit
 * par le Traducteur PS1.
 *
 * Le programme trace dans la mémoire d'image d'origine, comme sur la console. Chaque commande part
 * aussi dans une file, que des fils de travail refont dans la grande image : chacun trace ses
 * bandes, et tous s'attendent autour de ce qui ne se partage pas (une image reçue, une copie, la
 * photo de l'écran). Les textures se lisent dans `fond`, à la taille d'origine ; si une forme se
 * sert de ce qui vient d'être tracé, `fond` est d'abord mis à jour.
 *
 * La console arrondit la place de chaque coin, et les formes tremblent quand elles bougent. Le
 * calcul 3D note donc ici la place exacte à côté de l'arrondie, et le tracé la retrouve par elle :
 * deux formes qui partagent un coin retrouvent la même, et restent jointes. La profondeur du coin est
 * notée aussi : la console ne s'en sert pas pour les textures, qui ondulent ; ici elles suivent la
 * perspective. */
#define OUVRIERS 6
/* En mots ; une puissance de deux */
#define FILE_ (1u << 20)
/* Combien de mots attendre avant de réveiller les ouvriers */
#define LOT 2048
/* Combien de photos la grande image peut avoir de retard */
#define RETARD 1
#define SALES 6
#define FOIS 4
/* Les places exactes, rangées par place et oubliées au bout de quelques photos */
#define EXACTS_BITS 17
#define EXACTS (1u << EXACTS_BITS)
#define MEMOIRE 3
/* Pour l'ombre, un coin derrière la vue est juste devant elle */
#define DERRIERE 6.4e-6f
/* Plus loin de l'arrondie, en points, ce n'est plus un arrondi */
#define ECART 8
/* Une vraie place plus lointaine, en points, ne sert plus à rien */
#define PORTEE 16384
/* En deçà de ce rapport entre ses coins, la profondeur d'une forme ne change rien de visible */
#define RELIEF 1.01f

enum { G_FORME, G_EXACTE, G_PROFONDE, G_ECLAIREE, G_TRAIT, G_REGLAGE, G_PHARES, G_REMPLIR, G_COPIER, G_RECU, G_REGARDER, G_PHOTO, G_TOUT };

typedef struct { int32_t x1, y1, x2, y2; } Cadre;

/* Un coin calculé. `place` : celle de la console. `x`, `y` : ce qu'il faut y ajouter pour avoir la vraie,
 * en 256es de point. `proche` : l'inverse de la profondeur, ou 0 derrière la vue. `loin` : la console
 * l'a mis ailleurs qu'à sa vraie place, faute de savoir compter jusque-là. `hors` : les phares ne l'éclairent pas. */
typedef struct { uint32_t place; int32_t x, y; float proche; uint32_t photo : 29, hors : 2, loin : 1; } Note;
/* Plusieurs objets peuvent passer par le même point : de la dernière note à la plus ancienne */
#define OBJETS 4
typedef struct { Note notes[OBJETS]; } Exact;

typedef struct Grand Grand;
typedef struct { Grand *g; pthread_t fil; uint32_t rang, reglages[8]; Phares phares; _Atomic uint32_t lu; } Ouvrier;
struct Grand {
    /* `fois` : en combien de fois plus grand. Un ouvrier change de toile quand la file y arrive. */
    uint16_t *points, *fond;
    int32_t fois;
    struct { uint16_t *_Atomic points; int32_t fois; } neuve;
    uint32_t *file;
    Exact *exacts;
    /* Les phares sont allumés ; et la profondeur de la dernière forme sûre */
    bool phares;
    float fond_suivi;
    /* Ce que le programme a préparé, et ce que les ouvriers peuvent lire */
    uint32_t prepare;
    _Atomic uint32_t pret, arrives, tour, photos;
    uint32_t demandees;
    pthread_mutex_t verrou;
    pthread_cond_t reveil;
    bool fin, actif;
    int fils;
    Ouvrier ouvriers[OUVRIERS];
    /* Ce qui est tracé en grand et pas encore dans `fond`, par zone permise */
    struct { Cadre zone, trace; } sales[SALES];
    int sales_nombre;
    void (*montrer)(void *hote, const Ecran *e, const uint16_t *points, uint32_t fois);
    void *hote;
};

/* ---- Côté programme ---- */
static void grand_publier(Grand *g) {
    pthread_mutex_lock(&g->verrou);
    atomic_store(&g->pret, g->prepare);
    pthread_cond_broadcast(&g->reveil);
    pthread_mutex_unlock(&g->verrou);
}

static void grand_dormir(void) { nanosleep(&(struct timespec){ .tv_nsec = 200000 }, NULL); }

/* Fait de la place pour `n` mots, et écrit l'en-tête : la sorte, et combien de mots suivent */
static void grand_ouvrir(Grand *g, uint32_t sorte, uint32_t n) {
    for (;;) {
        uint32_t pris = 0;
        for (int k = 0; k < OUVRIERS; k++) {
            const uint32_t p = g->prepare - atomic_load_explicit(&g->ouvriers[k].lu, memory_order_acquire);
            if (p > pris) pris = p;
        }
        if (pris + n + 1 <= FILE_) break;
        grand_publier(g);
        grand_dormir();
    }
    g->file[g->prepare++ & (FILE_ - 1)] = sorte << 24 | n;
}
static void grand_mot(Grand *g, uint32_t v) { g->file[g->prepare++ & (FILE_ - 1)] = v; }
static void grand_fermer(Grand *g) { if (g->prepare - atomic_load_explicit(&g->pret, memory_order_relaxed) >= LOT) grand_publier(g); }

static void grand_mots(Grand *g, uint32_t sorte, const uint32_t *m, uint32_t n) {
    grand_ouvrir(g, sorte, n);
    for (uint32_t k = 0; k < n; k++) grand_mot(g, m[k]);
    grand_fermer(g);
}

static Cadre cadre_zone(const uint32_t *e) { return (Cadre){ (int32_t)(e[3] & 1023), (int32_t)(e[3] >> 10 & 511), (int32_t)(e[4] & 1023), (int32_t)(e[4] >> 10 & 511) }; }

static void grand_salir(Grand *g, Cadre zone, Cadre c) {
    c.x1 = c.x1 > zone.x1 ? c.x1 : zone.x1;
    c.y1 = c.y1 > zone.y1 ? c.y1 : zone.y1;
    c.x2 = c.x2 < zone.x2 ? c.x2 : zone.x2;
    c.y2 = c.y2 < zone.y2 ? c.y2 : zone.y2;
    if (c.x1 > c.x2 || c.y1 > c.y2) return;
    int k = 0;
    while (k < g->sales_nombre && memcmp(&g->sales[k].zone, &zone, sizeof zone)) k++;
    if (k == g->sales_nombre && k < SALES) {
        g->sales[k].zone = zone;
        g->sales[k].trace = c;
        g->sales_nombre++;
        return;
    }
    /* Plus de place : la dernière s'élargit. Regarder trop large ne fausse rien. */
    Cadre *t = &g->sales[k < SALES ? k : SALES - 1].trace;
    t->x1 = c.x1 < t->x1 ? c.x1 : t->x1;
    t->y1 = c.y1 < t->y1 ? c.y1 : t->y1;
    t->x2 = c.x2 > t->x2 ? c.x2 : t->x2;
    t->y2 = c.y2 > t->y2 ? c.y2 : t->y2;
}

/* Une forme va lire ici : ce qui y est tracé passe d'abord dans `fond` */
static void grand_regarder(Grand *g, Cadre c) {
    /* Au bout de la mémoire, on revient au début */
    if (c.x2 >= IL) c.x1 = 0, c.x2 = IL - 1;
    if (c.y2 >= IH) c.y1 = 0, c.y2 = IH - 1;
    for (int k = 0; k < g->sales_nombre;) {
        const Cadre t = g->sales[k].trace;
        if (c.x1 > t.x2 || c.x2 < t.x1 || c.y1 > t.y2 || c.y2 < t.y1) {
            k++;
            continue;
        }
        grand_mots(g, G_REGARDER, (const uint32_t[]){ (uint32_t)t.x1 | (uint32_t)t.y1 << 16, (uint32_t)t.x2 | (uint32_t)t.y2 << 16 }, 2);
        g->sales[k] = g->sales[--g->sales_nombre];
    }
}

/* Les textures que lit une forme : entre ces coins, dans cette page, avec cette palette */
static void grand_texture(Grand *g, const uint32_t *e, uint32_t page, uint32_t palette, int32_t u1, int32_t w1, int32_t u2, int32_t w2) {
    const uint32_t p = page >> 7 & 3;
    const int32_t x = (int32_t)(page & 15) * 64, y = (int32_t)(page >> 4 & 1) * 256, n = p >= 2 ? 1 : p ? 2 : 4;
    if (e[2] & 0xfffff || u1 < 0 || w1 < 0 || u2 > 255 || w2 > 255) u1 = w1 = 0, u2 = w2 = 255;
    grand_regarder(g, (Cadre){ x + u1 / n, y + w1, x + u2 / n, y + w2 });
    if (p < 2) grand_regarder(g, (Cadre){ (int32_t)(palette & 63) * 16, (int32_t)(palette >> 6 & 511), (int32_t)(palette & 63) * 16 + (p ? 255 : 15), (int32_t)(palette >> 6 & 511) });
}

static Exact *grand_exact(Grand *g, uint32_t place) { return &g->exacts[((place & 0x7ff) | (place >> 5 & 0x3ff800)) * 2654435769u >> (32 - EXACTS_BITS)]; }
static bool grand_fraiche(const Grand *g, const Note *n, uint32_t place) { return n->place == place && g->demandees - n->photo <= MEMOIRE; }

/* Ce qui garde sa lumière : la voiture suivie, et le ciel */
enum { DEHORS = 1, CIEL };

/* Un coin vient d'être calculé : sa place pour la console, et la vraie. `fond` : 0 ou moins derrière la vue. */
static void grand_noter(Grand *g, uint32_t place, double x, double y, double fond, uint32_t hors) {
    place &= 0x07ff07ff;
    Note *e = grand_exact(g, place)->notes, n = { .place = place, .photo = g->demandees & 0x1fffffff, .hors = hors, .loin = true };
    if (fond > 0 && fabs(x) < PORTEE && fabs(y) < PORTEE) {
        x -= t_11bits(place);
        y -= t_11bits(place >> 16);
        n.x = (int32_t)lrint(x * 256);
        n.y = (int32_t)lrint(y * 256);
        n.proche = (float)(1 / fond);
        n.loin = !(fabs(x) < ECART && fabs(y) < ECART);
    } else if (g->phares && fond && fabs(x) < INT32_MAX / 512 && fabs(y) < INT32_MAX / 512) {
        /* Derrière la vue : sa place n'a de sens que pour calculer le plan de la forme */
        n.x = (int32_t)lrint((x - t_11bits(place)) * 256);
        n.y = (int32_t)lrint((y - t_11bits(place >> 16)) * 256);
        n.proche = (float)(1 / fond);
    }
    /* Le même coin revient souvent : il reprend sa ligne. Un autre prend celle du plus ancien. */
    int k = 0, vieux = 0;
    for (; k < OBJETS; k++) {
        if (e[k].place == place && e[k].loin == n.loin && (n.loin ? e[k].x == n.x && e[k].y == n.y && e[k].proche == n.proche : fabsf(e[k].proche - n.proche) < n.proche * 0.01f)) break;
        if (g->demandees - e[k].photo >= g->demandees - e[vieux].photo) vieux = k;
    }
    for (k = k < OBJETS ? k : vieux; k; k--) e[k] = e[k - 1];
    e[0] = n;
}

/* La note qui dit où est vraiment un coin, ou NULL ; et ses profondeurs possibles. */
static const Note *grand_trouver(Grand *g, uint32_t place, float *proches, int *combien) {
    place &= 0x07ff07ff;
    const Note *e = grand_exact(g, place)->notes, *trouve = NULL;
    *combien = 0;
    for (int k = 0; k < OBJETS; k++) if (!e[k].loin && grand_fraiche(g, &e[k], place)) {
        if (!trouve) trouve = &e[k];
        proches[(*combien)++] = e[k].proche;
    }
    if (trouve) return trouve;
    /* Trop près de la vue, la console pose un coin n'importe où à l'écran, parfois sur un coin de
     * l'affichage, qui n'a rien à voir : on ne croit que ceux de la limite, où l'affichage ne va pas */
    const int32_t x = t_11bits(place), y = t_11bits(place >> 16);
    if (x != -1024 && x != 1023 && y != -1024 && y != 1023) return NULL;
    /* Là, des coins sans rapport ont la même place : au moindre doute, celle de la console */
    for (int k = 0; k < OBJETS; k++) if (grand_fraiche(g, &e[k], place)) {
        if (!trouve || (int32_t)(e[k].photo - trouve->photo) > 0) {
            trouve = &e[k];
            *combien = 1;
        } else if (e[k].photo == trouve->photo) *combien = 2;
    }
    if (*combien != 1 || !(trouve->proche > 0)) {
        *combien = 0;
        return NULL;
    }
    proches[0] = trouve->proche;
    return trouve;
}

/* Un coin trop près de la vue, ou derrière elle, que `grand_trouver` n'a pas voulu croire. `sur` : il est le seul à cette place. */
static const Note *grand_approcher(Grand *g, uint32_t place, bool *sur) {
    place &= 0x07ff07ff;
    const Note *e = grand_exact(g, place)->notes, *trouve = NULL;
    *sur = true;
    for (int k = 0; k < OBJETS; k++) if (grand_fraiche(g, &e[k], place)) {
        if (!trouve || (int32_t)(e[k].photo - trouve->photo) > 0) trouve = &e[k];
        else if (e[k].photo == trouve->photo) *sur = false;
    }
    return trouve;
}

/* Parmi les profondeurs possibles de chaque coin, celles qui vont ensemble : les moins éloignées les
 * unes des autres. Rend la plus lointaine et la plus proche. */
static void grand_choisir(float connus[4][OBJETS], const int *combien, uint32_t n, float *proches, float *loin, float *pres) {
    *loin = 1;
    *pres = INFINITY;
    for (uint32_t a = 0; a < n; a++) for (int b = 0; b < combien[a]; b++) {
        /* Si celle-ci était la plus lointaine */
        const float bas = connus[a][b];
        float haut = bas, choix[4] = { 0 };
        for (uint32_t k = 0; k < n && haut < INFINITY; k++) {
            float c = INFINITY;
            for (int q = 0; q < combien[k]; q++) if (connus[k][q] >= bas && connus[k][q] < c) c = connus[k][q];
            choix[k] = c;
            haut = fmaxf(haut, c);
        }
        if (haut / bas >= *pres / *loin) continue;
        *loin = bas;
        *pres = haut;
        memcpy(proches, choix, sizeof choix);
    }
}

/* `vue`, `axes` : les axes de la vue (côté, haut, avant) et de la voiture (avant, côté, haut), dans le
 * monde. `place` : où la vue voit la voiture. `etire` : ce que la vue étire. Puis ce que sait le
 * calcul 3D : la distance de l'écran, son milieu, et ce que retire le 16/9. `feu`, `lieu` : la flamme, vue
 * d'ici elle aussi. */
static void phares_regler(Phares *p, double vue[3][3], double axes[3][3], const double *place, const double *etire, double h, double ofx, double ofy, double large, double feu, const double *lieu) {
    /* Les profondeurs sont notées en 4096es de 128es d'unité */
    const double unite = 1 / (4096.0 * 128);
    if (h < 1 || fabs(etire[0]) < 0.01 || fabs(etire[1]) < 0.01 || fabs(etire[2]) < 0.01) return;
    for (int k = 0; k < 3; k++) {
        double v[3] = { 0 }, d = 0, f = 0;
        for (int i = 0; i < 3; i++) {
            for (int j = 0; j < 3; j++) v[j] += axes[k][i] * vue[j][i];
        }
        for (int j = 0; j < 3; j++) {
            d += v[j] * place[j];
            f += v[j] * (lieu[j] - place[j]);
        }
        const double x = v[0] / (h * large * etire[0]) * unite, y = v[1] / (h * etire[1]) * unite;
        p->axes[k][0] = (float)x;
        p->axes[k][1] = (float)y;
        p->axes[k][2] = (float)(v[2] / etire[2] * unite - x * ofx - y * ofy);
        p->axes[k][3] = (float)d;
        p->lieu[k] = (float)f;
        /* Le haut est du côté du haut de l'écran */
        if (k == 2 && v[1] * etire[1] > 0) {
            for (int i = 0; i < 4; i++) p->axes[k][i] = -p->axes[k][i];
            p->lieu[k] = -p->lieu[k];
        }
    }
    p->feu = (float)feu;
    p->actifs = 1;
}

/* Un objet est-il une pièce de la voiture ? Elle est placée près de son milieu, et tourne avec elle ; le
 * décor est posé droit dans le monde, et n'a alors que les axes de la vue. `m`, `t` : ce que le jeu a
 * donné au calcul 3D, où 1 vaut 16384 et une unité 128. */
static bool phares_piece(const int32_t *m, const int32_t *t, double vue[3][3], const double *place, const double *etire) {
    double loin = 0, tourne = 0;
    for (int k = 0; k < 3; k++) {
        if (fabs(etire[k]) < 0.01) return false;
        const double d = t[k] / (128 * etire[k]) - place[k];
        loin += d * d;
        for (int i = 0; i < 3; i++) {
            const double a = m[3 * k + i] / (16384 * etire[k]) - vue[k][i];
            tourne += a * a;
        }
    }
    return loin < 9 && tourne > 2e-5;
}

/* Où sont les phares, pour tout ce qui suit */
static void grand_phares(Grand *g, const Phares *p) {
    if (!p->actifs && !g->phares) return;
    uint32_t m[sizeof *p / 4];
    memcpy(m, p, sizeof m);
    g->phares = p->actifs;
    g->fond_suivi = 0;
    grand_mots(g, G_PHARES, m, sizeof m / 4);
}

/* Les phares éclairent-ils cette forme ? Il faut sa profondeur. Le jeu finit lui-même certains arbres :
 * un ou deux de leurs coins n'ont pas de note, mais tout l'arbre est à la même distance. Un coin de
 * l'affichage peut tomber sur une note : on ne croit que ce qui va avec la forme d'avant, le jeu
 * dessinant du plus loin au plus près. */
static bool grand_eclairer(Grand *g, const int *combien, float connus[4][OBJETS], uint32_t coins, uint32_t hors, float *proches) {
    float p[4][OBJETS], choix[4], loin, pres;
    int c[4];
    uint32_t n = 0;
    for (uint32_t k = 0; k < coins; k++) if (combien[k]) {
        memcpy(p[n], connus[k], sizeof p[n]);
        c[n++] = combien[k];
    }
    if (n < 2 || hors == n) return false;
    grand_choisir(p, c, n, choix, &loin, &pres);
    if (n == coins) {
        memcpy(proches, choix, sizeof choix);
        g->fond_suivi = loin;
        return true;
    }
    if (pres > loin * 1.03f || !(loin > g->fond_suivi * 0.7f && loin < g->fond_suivi * 1.4f)) return false;
    for (uint32_t k = 0; k < 4; k++) proches[k] = loin;
    return true;
}

/* Le plan de trois coins : leur place à l'écran et l'inverse de leur profondeur, négatif derrière la vue */
static Plan grand_plan(const double coins[4][3], int i, int j, int k) {
    const double *a = coins[i], *b = coins[j], *c = coins[k];
    const double d = (b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1]);
    double bas = INFINITY, haut = 0, x = 0, y = 0;
    bool derriere = false;
    for (int n = 0; n < 3; n++) {
        const double q = coins[n == 0 ? i : n == 1 ? j : k][2];
        if (q > 0) {
            bas = fmin(bas, q);
            haut = fmax(haut, q);
        } else derriere = true;
    }
    if (!haut) return (Plan){ 0, 0, DERRIERE, DERRIERE, DERRIERE };
    if (fabs(d) > 0.01) {
        x = ((b[2] - a[2]) * (c[1] - a[1]) - (c[2] - a[2]) * (b[1] - a[1])) / d;
        y = ((c[2] - a[2]) * (b[0] - a[0]) - (b[2] - a[2]) * (c[0] - a[0])) / d;
    } else a = haut == a[2] ? a : haut == b[2] ? b : c;
    return (Plan){ (float)x, (float)y, (float)(a[2] - x * a[0] - y * a[1]), (float)bas, derriere ? DERRIERE : (float)haut };
}

/* Est-ce un morceau de ciel ? Un coin du décor tombe souvent à la même place qu'un des siens : il suffit
 * que le ciel ait un coin à chacune. Au bord de ce que la console sait compter, trop de coins se
 * confondent : ceux-là ne disent rien. */
static bool grand_ciel(Grand *g, const uint32_t *m, uint32_t pas, uint32_t coins) {
    uint32_t sus = 0;
    for (uint32_t k = 0; k < coins; k++) {
        const uint32_t place = m[1 + k * pas] & 0x07ff07ff;
        const int32_t x = t_11bits(place), y = t_11bits(place >> 16);
        if (x == -1024 || x == 1023 || y == -1024 || y == 1023) continue;
        const Note *e = grand_exact(g, place)->notes;
        int n = 0;
        while (n < OBJETS && !(e[n].hors == CIEL && grand_fraiche(g, &e[n], place))) n++;
        if (n == OBJETS) return false;
        sus++;
    }
    return sus > 0;
}

static void grand_polygone(Grand *g, const uint32_t *e, const uint32_t *m, uint32_t n) {
    const uint32_t op = m[0] >> 24, coins = op & 8 ? 4 : 3, texture = op >> 2 & 1, pas = 1 + texture + (op >> 4 & 1);
    Cadre c = { 4096, 4096, -4096, -4096 }, t = { 255, 255, 0, 0 };
    int32_t ecarts[8] = { 0 };
    bool exact = false, profonde = texture;
    float proches[4] = { 0 }, loin = 1, pres = 1;
    float connus[4][OBJETS];
    int combien[4];
    uint32_t hors = 0, notes = 0;
    const Note *approches[4] = { NULL };
    bool surs[4];
    for (uint32_t k = 0; k < coins; k++) {
        const uint32_t v = m[1 + k * pas], s = texture ? m[2 + k * pas] : 0;
        const int32_t x = t_11bits(v) + t_11bits(e[5]), y = t_11bits(v >> 16) + t_11bits(e[5] >> 11), u = (int32_t)(s & 255), w = (int32_t)(s >> 8 & 255);
        const Note *f = grand_trouver(g, v, connus[k], &combien[k]);
        if (f) {
            ecarts[2 * k] = f->x;
            ecarts[2 * k + 1] = f->y;
            exact = true;
            hors += f->hors != 0;
            if (f->loin) {
                const int32_t a = x + (f->x >> 8), b = y + (f->y >> 8);
                c = (Cadre){ a < c.x1 ? a : c.x1, b < c.y1 ? b : c.y1, a > c.x2 ? a : c.x2, b > c.y2 ? b : c.y2 };
            }
        } else {
            profonde = false;
            if (g->phares) approches[k] = grand_approcher(g, v, &surs[k]);
        }
        notes += f || approches[k];
        c = (Cadre){ x < c.x1 ? x : c.x1, y < c.y1 ? y : c.y1, x > c.x2 ? x : c.x2, y > c.y2 ? y : c.y2 };
        t = (Cadre){ u < t.x1 ? u : t.x1, w < t.y1 ? w : t.y1, u > t.x2 ? u : t.x2, w > t.y2 ? w : t.y2 };
    }
    if (texture) grand_texture(g, e, m[2 + pas] >> 16, m[2] >> 16, t.x1, t.y1, t.x2, t.y2);
    /* Ce qui ajoute de la lumière en est une : un feu, un reflet. L'ombre ne l'atteint pas. */
    const bool lueur = op >> 1 & 1 && ((texture ? m[2 + pas] >> 16 : e[1]) >> 5 & 3) == 1;
    /* L'ombre demande la profondeur de tous. Si chacun a une note, ce n'est pas l'affichage. */
    if (g->phares && notes == coins) for (uint32_t k = 0; k < coins; k++) {
        const Note *f = approches[k];
        if (!f) continue;
        exact = true;
        hors += f->hors != 0;
        combien[k] = 1;
        connus[k][0] = f->proche > 0 ? f->proche : DERRIERE;
        if (!surs[k] || !(f->proche > 0)) continue;
        ecarts[2 * k] = f->x;
        ecarts[2 * k + 1] = f->y;
        const uint32_t v = m[1 + k * pas];
        const int32_t a = t_11bits(v) + t_11bits(e[5]) + (f->x >> 8), b = t_11bits(v >> 16) + t_11bits(e[5] >> 11) + (f->y >> 8);
        c = (Cadre){ a < c.x1 ? a : c.x1, b < c.y1 ? b : c.y1, a > c.x2 ? a : c.x2, b > c.y2 ? b : c.y2 };
    }
    if (exact) {
        if (profonde) grand_choisir(connus, combien, coins, proches, &loin, &pres);
        profonde = profonde && pres > loin * RELIEF;
        const bool eclairee = g->phares && !lueur && !grand_ciel(g, m, pas, coins) && grand_eclairer(g, combien, connus, coins, hors, proches);
        profonde |= eclairee;
        grand_ouvrir(g, eclairee ? G_ECLAIREE : profonde ? G_PROFONDE : G_EXACTE, n + (eclairee ? 22 : profonde ? 12 : 8));
        for (uint32_t k = 0; k < n; k++) grand_mot(g, m[k]);
        for (uint32_t k = 0; k < 8; k++) grand_mot(g, (uint32_t)ecarts[k]);
        if (profonde) for (uint32_t k = 0; k < 4; k++) {
            uint32_t v;
            memcpy(&v, &proches[k], 4);
            grand_mot(g, v);
        }
        if (eclairee) {
            double vrais[4][3];
            int doute = -1, doutes = 0;
            for (uint32_t k = 0; k < coins; k++) {
                const Note *f = notes == coins ? approches[k] : NULL;
                const uint32_t v = m[1 + k * pas];
                vrais[k][0] = t_11bits(v) + (f ? f->x : ecarts[2 * k]) / 256.0;
                vrais[k][1] = t_11bits(v >> 16) + (f ? f->y : ecarts[2 * k + 1]) / 256.0;
                vrais[k][2] = f && f->proche != 0 ? f->proche : proches[k];
                if (f && (!surs[k] || f->proche == 0)) {
                    doute = (int)k;
                    doutes++;
                }
            }
            /* Un seul coin douteux sur quatre : les trois autres disent le plan */
            static const int AUTRES[4][3] = { { 1, 2, 3 }, { 0, 2, 3 }, { 0, 1, 3 }, { 0, 1, 2 } };
            for (int k = 0; k < 2; k++) {
                const int *q = AUTRES[doute < 0 ? 0 : doute];
                Plan p = { 0 };
                if (coins == 4 && doutes == 1) p = grand_plan(vrais, q[0], q[1], q[2]);
                else if (k + 3 <= (int)coins) p = grand_plan(vrais, k, k + 1, k + 2);
                uint32_t v[5];
                memcpy(v, &p, sizeof v);
                for (int i = 0; i < 5; i++) grand_mot(g, v[i]);
            }
        }
        grand_fermer(g);
        c = (Cadre){ c.x1 - ECART, c.y1 - ECART, c.x2 + ECART, c.y2 + ECART };
    } else grand_mots(g, G_FORME, m, n);
    grand_salir(g, cadre_zone(e), c);
}

static void grand_rectangle(Grand *g, const uint32_t *e, const uint32_t *m, uint32_t n) {
    const uint32_t op = m[0] >> 24, texture = op >> 2 & 1, taille = op >> 3 & 3;
    const int32_t x = t_11bits(m[1]) + t_11bits(e[5]), y = t_11bits(m[1] >> 16) + t_11bits(e[5] >> 11);
    const int32_t l = !taille ? (int32_t)(m[2 + texture] & 1023) : taille == 1 ? 1 : taille == 2 ? 8 : 16, h = !taille ? (int32_t)(m[2 + texture] >> 16 & 511) : l;
    if (texture) {
        const int32_t u = (int32_t)(m[2] & 255), w = (int32_t)(m[2] >> 8 & 255), loin = e[1] >> 12 & 3 ? 256 : 0;
        grand_texture(g, e, e[1], m[2] >> 16, u, w, u + l + loin, w + h + loin);
    }
    grand_mots(g, G_FORME, m, n);
    grand_salir(g, cadre_zone(e), (Cadre){ x, y, x + l - 1, y + h - 1 });
}

static void grand_trait(Grand *g, const uint32_t *e, uint32_t op, uint32_t teinte1, uint32_t place1, uint32_t teinte2, uint32_t place2) {
    grand_mots(g, G_TRAIT, (const uint32_t[]){ op, teinte1, place1, teinte2, place2 }, 5);
    /* Un trait est rare : toute la zone permise */
    grand_salir(g, cadre_zone(e), cadre_zone(e));
}

static void grand_remplir(Grand *g, uint32_t x, uint32_t y, uint32_t l, uint32_t h, uint16_t v) {
    grand_mots(g, G_REMPLIR, (const uint32_t[]){ x | y << 16, l | h << 16, v }, 3);
    const bool tour = x + l > IL || y + h > IH;
    grand_salir(g, (Cadre){ 0, 0, IL - 1, IH - 1 }, tour ? (Cadre){ 0, 0, IL - 1, IH - 1 } : (Cadre){ (int32_t)x, (int32_t)y, (int32_t)(x + l) - 1, (int32_t)(y + h) - 1 });
}

/* Une image est arrivée : telle qu'elle est maintenant dans la mémoire d'origine */
static void grand_recu(Grand *g, const uint16_t *points, const Zone *z) {
    const uint32_t n = z->l * z->h;
    grand_ouvrir(g, G_RECU, 2 + (n + 1) / 2);
    grand_mot(g, z->x | z->y << 16);
    grand_mot(g, z->l | z->h << 16);
    uint32_t v = 0;
    for (uint32_t k = 0; k < n; k++) {
        const uint32_t p = points[((z->y + k / z->l) & (IH - 1)) * IL + ((z->x + k % z->l) & (IL - 1))];
        if (k & 1) grand_mot(g, v | p << 16);
        else v = p;
    }
    if (n & 1) grand_mot(g, v);
    grand_fermer(g);
}

/* Repart de la mémoire d'origine, en `fois` plus grand : à la mise en marche, ou pour changer de
 * taille. Rend false s'il n'y a pas la place ; rien ne change alors. */
static bool grand_reprendre(Grand *g, const uint16_t *points, const uint32_t *reglages, int32_t fois) {
    while (atomic_load(&g->neuve.points)) {
        grand_publier(g);
        grand_dormir();
    }
    uint16_t *p = malloc((size_t)(fois * fois) * IL * IH * 2);
    if (!p) return false;
    g->neuve.fois = fois;
    atomic_store(&g->neuve.points, p);
    grand_ouvrir(g, G_TOUT, 8 + IL * IH / 2);
    for (int k = 0; k < 8; k++) grand_mot(g, reglages[k]);
    for (uint32_t k = 0; k < IL * IH; k += 2) grand_mot(g, points[k] | (uint32_t)points[k + 1] << 16);
    grand_fermer(g);
    g->sales_nombre = 0;
    return g->actif = true;
}

/* L'écran a fini une image. Si les ouvriers ont trop de retard, le programme les attend : ses
 * gestes se verraient trop tard. */
static void grand_photo(Grand *g, const Ecran *e) {
    while (g->demandees - atomic_load(&g->photos) > RETARD) grand_dormir();
    /* Une vidéo se montre depuis `fond` : ce qui vient d'être effacé ou tracé doit y être */
    if (e->mode & 0x10) grand_regarder(g, (Cadre){ 0, 0, IL - 1, IH - 1 });
    g->demandees++;
    grand_mots(g, G_PHOTO, (const uint32_t[]){ e->depart, e->colonnes, e->lignes, e->mode, e->eteint }, 5);
    grand_publier(g);
}

/* Arrête, une fois tout montré */
static void grand_arreter(Grand *g) {
    grand_publier(g);
    while (g->demandees != atomic_load(&g->photos)) grand_dormir();
    g->actif = false;
}

/* ---- Côté ouvriers ---- */
/* Combien tracent, selon la taille. Les autres se contentent d'attendre avec eux. */
static int32_t grand_equipe(const Grand *g) { return g->fois <= 2 ? 3 : g->fois == 3 ? 4 : OUVRIERS; }

/* Tous s'y attendent */
static void grand_attendre(Grand *g) {
    const uint32_t tour = atomic_load(&g->tour);
    if (atomic_fetch_add(&g->arrives, 1) + 1 == OUVRIERS) {
        atomic_store(&g->arrives, 0);
        atomic_store(&g->tour, tour + 1);
        return;
    }
    for (uint32_t n = 0; atomic_load_explicit(&g->tour, memory_order_acquire) == tour; n++) {
        if (n > 4000) nanosleep(&(struct timespec){ .tv_nsec = 30000 }, NULL);
    }
}

/* Un carré de points pour un */
static void grand_poser(Grand *g, uint32_t x, uint32_t y, uint16_t v) {
    x &= IL - 1;
    y &= IH - 1;
    g->fond[y * IL + x] = v;
    const uint32_t z = (uint32_t)g->fois;
    uint16_t *p = g->points + (y * z * IL + x) * z;
    for (uint32_t b = 0; b < z; b++, p += z * IL) for (uint32_t a = 0; a < z; a++) p[a] = v;
}

static void grand_reduire(Grand *g, uint32_t x, uint32_t y) {
    x &= IL - 1;
    y &= IH - 1;
    const uint32_t z = (uint32_t)g->fois;
    g->fond[y * IL + x] = g->points[(y * z * IL + x) * z];
}

/* Ce qui ne se partage pas : un seul le fait, pendant que les autres attendent */
static void grand_seul(Grand *g, const Ouvrier *o, uint32_t sorte, uint32_t ou) {
#define MOT(k) g->file[(ou + (k)) & (FILE_ - 1)]
    const uint32_t a = MOT(0), b = MOT(1);
    switch (sorte) {
    case G_RECU: {
        const uint32_t l = b & 0xffff, n = l * (b >> 16);
        for (uint32_t k = 0; k < n; k++) grand_poser(g, (a & 0xffff) + k % l, (a >> 16) + k / l, (uint16_t)(MOT(2 + k / 2) >> (k & 1) * 16));
        break;
    }
    case G_TOUT:
        free(g->points);
        g->points = atomic_load(&g->neuve.points);
        g->fois = g->neuve.fois;
        atomic_store(&g->neuve.points, NULL);
        for (uint32_t k = 0; k < IL * IH; k++) grand_poser(g, k & (IL - 1), k / IL, (uint16_t)(MOT(8 + k / 2) >> (k & 1) * 16));
        break;
    case G_REGARDER:
        for (uint32_t y = a >> 16; y <= b >> 16; y++) for (uint32_t x = a & 0xffff; x <= (b & 0xffff); x++) grand_reduire(g, x, y);
        break;
    case G_COPIER: {
        const Zone de = image_zone(a, MOT(2)), vers = image_zone(b, MOT(2));
        const bool protege = o->reglages[6] & 2;
        const uint16_t marque = (uint16_t)((o->reglages[6] & 1) << 15);
        uint16_t ligne[FOIS * IL];
        const uint32_t z = (uint32_t)g->fois, il = z * IL, ih = z * IH;
        for (uint32_t y = 0; y < z * de.h; y++) {
            const uint16_t *s = g->points + (z * de.y + y) % ih * il;
            uint16_t *d = g->points + (z * vers.y + y) % ih * il;
            for (uint32_t x = 0; x < z * de.l; x++) ligne[x] = s[(z * de.x + x) % il];
            for (uint32_t x = 0; x < z * de.l; x++) {
                uint16_t *p = d + (z * vers.x + x) % il;
                if (!(protege && *p & 0x8000)) *p = ligne[x] | marque;
            }
        }
        for (uint32_t y = 0; y < de.h; y++) for (uint32_t x = 0; x < de.l; x++) grand_reduire(g, vers.x + x, vers.y + y);
        break;
    }
    case G_PHOTO: {
        const Ecran e = { a, b, MOT(2), MOT(3), MOT(4) };
        /* Une vidéo range trois octets par point : elle se montre telle quelle */
        const bool brut = e.mode & 0x10;
        g->montrer(g->hote, &e, brut ? g->fond : g->points, brut ? 1 : (uint32_t)g->fois);
        atomic_fetch_add(&g->photos, 1);
        break;
    }
    }
#undef MOT
}

static void grand_faire(Grand *g, Ouvrier *o, uint32_t sorte, uint32_t ou, uint32_t n) {
    const int32_t equipe = grand_equipe(g);
    /* Ses réglages lui reviendront avec la prochaine toile, seul moment où l'équipe change */
    if (sorte <= G_REMPLIR && (int32_t)o->rang >= equipe) return;
    const Toile t = { g->points, g->fond, o->reglages, (int32_t)o->rang, equipe, g->fois, &o->phares };
    uint32_t m[40] = { 0 };
    for (uint32_t k = 0; k < n && k < 40; k++) m[k] = g->file[(ou + k) & (FILE_ - 1)];
    switch (sorte) {
    case G_FORME:
        if (m[0] >> 29 == 1) tracer_polygone(&t, m, NULL, NULL, NULL);
        else tracer_rectangle(&t, m);
        break;
    case G_EXACTE: tracer_polygone(&t, m, m + n - 8, NULL, NULL); break;
    case G_PROFONDE: tracer_polygone(&t, m, m + n - 12, m + n - 4, NULL); break;
    case G_ECLAIREE: tracer_polygone(&t, m, m + n - 22, m + n - 14, m + n - 10); break;
    case G_TRAIT: {
        Coin a = { 0 }, b = { 0 };
        t_teinte(&a, m[1]);
        t_place(&t, &a, m[2]);
        t_teinte(&b, m[3]);
        t_place(&t, &b, m[4]);
        tracer_trait(&t, m[0], a, b);
        break;
    }
    case G_REGLAGE: o->reglages[m[0] & 7] = m[1]; break;
    case G_PHARES: memcpy(&o->phares, m, sizeof o->phares); break;
    case G_REMPLIR: {
        const uint32_t z = (uint32_t)g->fois, x = z * (m[0] & 0xffff), y = z * (m[0] >> 16), l = z * (m[1] & 0xffff), h = z * (m[1] >> 16), il = z * IL;
        for (uint32_t b = 0; b < h; b++) {
            const uint32_t yy = (y + b) % (z * IH);
            if ((yy >> 4) % (uint32_t)equipe != o->rang) continue;
            for (uint32_t a = 0; a < l; a++) g->points[yy * il + (x + a) % il] = (uint16_t)m[2];
        }
        break;
    }
    default:
        if (sorte == G_TOUT) memcpy(o->reglages, m, sizeof o->reglages);
        grand_attendre(g);
        if (!o->rang) grand_seul(g, o, sorte, ou);
        grand_attendre(g);
    }
}

static void *grand_travailler(void *x) {
    Ouvrier *o = x;
    Grand *g = o->g;
    uint32_t lu = 0;
    for (;;) {
        uint32_t pret = atomic_load(&g->pret);
        if (lu == pret) {
            pthread_mutex_lock(&g->verrou);
            while (lu == (pret = atomic_load(&g->pret)) && !g->fin) pthread_cond_wait(&g->reveil, &g->verrou);
            pthread_mutex_unlock(&g->verrou);
            if (lu == pret) return NULL;
        }
        while (lu != pret) {
            const uint32_t t = g->file[lu & (FILE_ - 1)], n = t & 0xffffff;
            grand_faire(g, o, t >> 24, lu + 1, n);
            lu += n + 1;
            atomic_store_explicit(&o->lu, lu, memory_order_release);
        }
    }
}

/* ---- Le début et la fin ---- */
static void grand_rendre(Grand *g) {
    if (!g) return;
    pthread_mutex_lock(&g->verrou);
    g->fin = true;
    /* Ce qui est commencé se finit : les ouvriers s'attendent entre eux */
    atomic_store(&g->pret, g->fils == OUVRIERS ? g->prepare : 0);
    pthread_cond_broadcast(&g->reveil);
    pthread_mutex_unlock(&g->verrou);
    for (int k = 0; k < g->fils; k++) pthread_join(g->ouvriers[k].fil, NULL);
    pthread_mutex_destroy(&g->verrou);
    pthread_cond_destroy(&g->reveil);
    free(g->points);
    free(atomic_load(&g->neuve.points));
    free(g->fond);
    free(g->file);
    free(g->exacts);
    free(g);
}

/* Prête, mais pas en marche. Rend NULL s'il n'y a pas la place. */
static Grand *grand_neuf(void (*montrer)(void *hote, const Ecran *e, const uint16_t *points, uint32_t fois), void *hote) {
    Grand *g = calloc(1, sizeof *g);
    if (!g) return NULL;
    pthread_mutex_init(&g->verrou, NULL);
    pthread_cond_init(&g->reveil, NULL);
    g->montrer = montrer;
    g->hote = hote;
    g->fois = 1;
    g->points = calloc(IL * IH, 2);
    g->fond = calloc(IL * IH, 2);
    g->file = malloc(FILE_ * sizeof *g->file);
    /* Partout une photo jamais prise : rien n'y est */
    g->demandees = MEMOIRE + 1;
    atomic_store(&g->photos, g->demandees);
    g->exacts = calloc(EXACTS, sizeof *g->exacts);
    if (g->points && g->fond && g->file && g->exacts) for (; g->fils < OUVRIERS; g->fils++) {
        Ouvrier *o = &g->ouvriers[g->fils];
        o->g = g;
        o->rang = (uint32_t)g->fils;
        if (pthread_create(&o->fil, NULL, grand_travailler, o)) break;
    }
    if (g->fils == OUVRIERS) return g;
    grand_rendre(g);
    return NULL;
}
