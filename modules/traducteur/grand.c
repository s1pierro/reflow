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
/* Les places exactes : une par point de 1024 × 512, oubliées au bout de quelques photos */
#define EXACTS (IL * IH)
#define MEMOIRE 3
/* Plus loin de l'arrondie, en points, ce n'est plus un arrondi */
#define ECART 8
/* En deçà de ce rapport entre ses coins, la profondeur d'une forme ne change rien de visible */
#define RELIEF 1.01f

enum { G_FORME, G_EXACTE, G_PROFONDE, G_TRAIT, G_REGLAGE, G_REMPLIR, G_COPIER, G_RECU, G_REGARDER, G_PHOTO, G_TOUT };

typedef struct { int32_t x1, y1, x2, y2; } Cadre;

/* `place` : l'arrondie. Les écarts sont en 256es de point. `proches` : l'inverse de la profondeur, de
 * la dernière notée à la plus ancienne ; plusieurs objets peuvent passer par le même point. */
#define OBJETS 3
typedef struct { uint32_t place; int16_t x, y; float proches[OBJETS]; uint32_t photos[OBJETS]; } Exact;

typedef struct Grand Grand;
typedef struct { Grand *g; pthread_t fil; uint32_t rang, reglages[8]; _Atomic uint32_t lu; } Ouvrier;
struct Grand {
    /* `fois` : en combien de fois plus grand. Un ouvrier change de toile quand la file y arrive. */
    uint16_t *points, *fond;
    int32_t fois;
    struct { uint16_t *_Atomic points; int32_t fois; } neuve;
    uint32_t *file;
    Exact *exacts;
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

static Exact *grand_exact(Grand *g, uint32_t place) { return &g->exacts[(place >> 16 & (IH - 1)) * IL + (place & (IL - 1))]; }

/* Un coin vient d'être calculé : sa place arrondie, et l'exacte. Hors de portée, rien n'est exact. */
static void grand_noter(Grand *g, uint32_t place, double x, double y, double fond) {
    place &= 0x07ff07ff;
    Exact *e = grand_exact(g, place);
    x -= t_11bits(place);
    y -= t_11bits(place >> 16);
    if (!(fabs(x) < ECART && fabs(y) < ECART)) {
        if (e->place == place) e->photos[0] = g->demandees - MEMOIRE - 1;
        return;
    }
    const float p = (float)(1 / fond);
    int k = 0;
    if (e->place != place) for (int q = 0; q < OBJETS; q++) e->photos[q] = g->demandees - MEMOIRE - 1;
    /* Le même coin revient souvent : il reprend sa ligne. Un autre prend celle du plus ancien. */
    while (k < OBJETS - 1 && !(fabsf(e->proches[k] - p) < p * 0.01f)) k++;
    for (; k; k--) {
        e->proches[k] = e->proches[k - 1];
        e->photos[k] = e->photos[k - 1];
    }
    e->proches[0] = p;
    e->photos[0] = g->demandees;
    e->place = place;
    e->x = (int16_t)lrint(x * 256);
    e->y = (int16_t)lrint(y * 256);
}

/* Parmi les profondeurs possibles de chaque coin, celles qui vont ensemble : les moins éloignées les
 * unes des autres. Rend la plus lointaine et la plus proche. */
static void grand_choisir(const Grand *g, const Exact *const *coins, uint32_t n, float *proches, float *loin, float *pres) {
    *loin = 1;
    *pres = INFINITY;
    for (uint32_t a = 0; a < n; a++) for (int b = 0; b < OBJETS; b++) {
        /* Si celle-ci était la plus lointaine */
        if (g->demandees - coins[a]->photos[b] > MEMOIRE) continue;
        const float bas = coins[a]->proches[b];
        float haut = bas, choix[4] = { 0 };
        for (uint32_t k = 0; k < n && haut < INFINITY; k++) {
            float c = INFINITY;
            for (int q = 0; q < OBJETS; q++) {
                const float p = coins[k]->proches[q];
                if (g->demandees - coins[k]->photos[q] <= MEMOIRE && p >= bas && p < c) c = p;
            }
            choix[k] = c;
            haut = fmaxf(haut, c);
        }
        if (haut / bas >= *pres / *loin) continue;
        *loin = bas;
        *pres = haut;
        memcpy(proches, choix, sizeof choix);
    }
}

static void grand_polygone(Grand *g, const uint32_t *e, const uint32_t *m, uint32_t n) {
    const uint32_t op = m[0] >> 24, coins = op & 8 ? 4 : 3, texture = op >> 2 & 1, pas = 1 + texture + (op >> 4 & 1);
    Cadre c = { 4096, 4096, -4096, -4096 }, t = { 255, 255, 0, 0 };
    uint32_t ecarts[4] = { 0 };
    bool exact = false, profonde = texture;
    float proches[4] = { 0 }, loin = 1, pres = 1;
    const Exact *connus[4];
    for (uint32_t k = 0; k < coins; k++) {
        const uint32_t v = m[1 + k * pas], s = texture ? m[2 + k * pas] : 0;
        const int32_t x = t_11bits(v) + t_11bits(e[5]), y = t_11bits(v >> 16) + t_11bits(e[5] >> 11), u = (int32_t)(s & 255), w = (int32_t)(s >> 8 & 255);
        const Exact *f = grand_exact(g, v);
        if (f->place == (v & 0x07ff07ff) && g->demandees - f->photos[0] <= MEMOIRE) {
            ecarts[k] = (uint16_t)f->x | (uint32_t)(uint16_t)f->y << 16;
            exact = true;
            connus[k] = f;
        } else profonde = false;
        c = (Cadre){ x < c.x1 ? x : c.x1, y < c.y1 ? y : c.y1, x > c.x2 ? x : c.x2, y > c.y2 ? y : c.y2 };
        t = (Cadre){ u < t.x1 ? u : t.x1, w < t.y1 ? w : t.y1, u > t.x2 ? u : t.x2, w > t.y2 ? w : t.y2 };
    }
    if (texture) grand_texture(g, e, m[2 + pas] >> 16, m[2] >> 16, t.x1, t.y1, t.x2, t.y2);
    if (exact) {
        if (profonde) grand_choisir(g, connus, coins, proches, &loin, &pres);
        profonde = profonde && pres > loin * RELIEF;
        grand_ouvrir(g, profonde ? G_PROFONDE : G_EXACTE, n + (profonde ? 8 : 4));
        for (uint32_t k = 0; k < n; k++) grand_mot(g, m[k]);
        for (uint32_t k = 0; k < 4; k++) grand_mot(g, ecarts[k]);
        if (profonde) for (uint32_t k = 0; k < 4; k++) {
            uint32_t v;
            memcpy(&v, &proches[k], 4);
            grand_mot(g, v);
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
    const Toile t = { g->points, g->fond, o->reglages, (int32_t)o->rang, equipe, g->fois };
    uint32_t m[20] = { 0 };
    for (uint32_t k = 0; k < n && k < 20; k++) m[k] = g->file[(ou + k) & (FILE_ - 1)];
    switch (sorte) {
    case G_FORME:
        if (m[0] >> 29 == 1) tracer_polygone(&t, m, NULL, NULL);
        else tracer_rectangle(&t, m);
        break;
    case G_EXACTE: tracer_polygone(&t, m, m + n - 4, NULL); break;
    case G_PROFONDE: tracer_polygone(&t, m, m + n - 8, m + n - 4); break;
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
