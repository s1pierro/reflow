/* Le tracé des formes, point par point, comme sur la console. Écrit par le Traducteur PS1.
 *
 * Il se fait sur une « toile » : la mémoire d'image de la console, ou la même en plusieurs fois plus
 * large et plus haut (`grand.c`), où chaque point d'origine devient un carré de points. */

/* `fx`, `fy` : la place en 128es de point, pour la haute définition. `p` : l'inverse de la profondeur. */
typedef struct { int32_t x, y, r, v, b, u, w, fx, fy; float p; } Coin;

/* Les phares d'une voiture. Un point de l'écran (X, Y), à la profondeur z, est à z·(k0·X + k1·Y + k2) - k3
 * d'elle : vers l'avant, sur le côté, et vers le haut. `feu` : la force d'une flamme, de 0 à 1, et où elle est,
 * à partir de la voiture elle aussi. */
typedef struct { uint32_t actifs; float axes[3][4], feu, lieu[3]; } Phares;

/* Le vrai plan d'un triangle : en un point de l'écran, l'inverse de sa profondeur est x·X + y·Y + un,
 * toujours entre `bas` et `haut`. Il reste juste même si un coin est derrière la vue. */
typedef struct { float x, y, un, bas, haut; } Plan;

/* Où l'on trace, et les réglages du moment. `textures` est toujours à la taille d'origine. À
 * plusieurs, chacun ne trace que ses bandes de 16 lignes. */
typedef struct {
    uint16_t *points;
    const uint16_t *textures;
    uint32_t *reglages;
    int32_t rang, combien, fois;
    const Phares *phares;
} Toile;

/* Ce qui ne change pas d'un point à l'autre d'une forme */
typedef struct {
    uint16_t *points;
    const uint16_t *textures;
    int32_t large, rang, combien, fois;
    int32_t gauche, haut, droite, bas;
    uint32_t page_x, page_y, palette_x, palette_y, profondeur, melange;
    uint32_t garde_u, garde_w, pose_u, pose_w;
    bool texture, brute, transparent, trame, protege;
    uint16_t marque;
    /* Ce qui l'éclaire, ou NULL ; et où est le premier point de l'écran */
    const Phares *phares;
    Plan plan;
    int32_t ecran_x, ecran_y;
} Trace;

static const int8_t TRAME[4][4] = { { -4, 0, -3, 1 }, { 2, -2, 3, -1 }, { -3, 1, -4, 0 }, { 3, -1, 2, -2 } };

static inline int32_t t_11bits(uint32_t v) { return (int32_t)(v << 21) >> 21; }

static Trace tracer_regler(const Toile *o, uint32_t op, uint32_t palette) {
    const uint32_t *e = o->reglages, page = e[1], f = e[2];
    Trace t = { .points = o->points, .textures = o->textures, .large = IL * o->fois, .rang = o->rang, .combien = o->combien, .fois = o->fois,
        .gauche = (int32_t)(e[3] & 1023) * o->fois, .haut = (int32_t)(e[3] >> 10 & 511) * o->fois,
        .droite = (int32_t)(e[4] & 1023) * o->fois + o->fois - 1, .bas = (int32_t)(e[4] >> 10 & 511) * o->fois + o->fois - 1 };
    t.page_x = (page & 15) * 64;
    t.page_y = (page >> 4 & 1) * 256;
    t.melange = page >> 5 & 3;
    t.profondeur = page >> 7 & 3;
    t.palette_x = (palette & 63) * 16;
    t.palette_y = palette >> 6 & 511;
    t.garde_u = ~((f & 31) * 8);
    t.garde_w = ~((f >> 5 & 31) * 8);
    t.pose_u = (f >> 10 & f & 31) * 8;
    t.pose_w = (f >> 15 & f >> 5 & 31) * 8;
    t.texture = op >> 2 & 1 && op >> 5 != 2;
    t.brute = t.texture && op & 1;
    t.transparent = op >> 1 & 1;
    t.marque = (uint16_t)((e[6] & 1) << 15);
    t.protege = e[6] >> 1 & 1;
    return t;
}

static inline uint32_t t_texture(const Trace *t, uint32_t u, uint32_t w) {
    const uint16_t *m = t->textures;
    u = ((u & t->garde_u) | t->pose_u) & 255;
    w = ((w & t->garde_w) | t->pose_w) & 255;
    const uint16_t *l = m + ((t->page_y + w) & (IH - 1)) * IL;
    if (t->profondeur >= 2) return l[(t->page_x + u) & (IL - 1)];
    const uint32_t n = t->profondeur ? l[(t->page_x + u / 2) & (IL - 1)] >> (u & 1) * 8 & 255 : l[(t->page_x + u / 4) & (IL - 1)] >> (u & 3) * 4 & 15;
    return m[t->palette_y * IL + ((t->palette_x + n) & (IL - 1))];
}

static inline uint32_t t_255(int32_t v) { return v < 0 ? 0 : v > 255 ? 255 : (uint32_t)v; }

/* Cette ligne est-elle à quelqu'un d'autre ? */
static inline bool t_ailleurs(const Trace *t, int32_t y) { return t->combien > 1 && (y >> 4) % t->combien != t->rang; }

#define T_DEDANS static inline __attribute__((always_inline))

/* Un point, dont on sait déjà qu'il est dans la zone permise. `p` : celui de sa texture. Ce qui le distingue est donné à part :
 * le compilateur en tire une boucle pour chaque sorte de forme. */
T_DEDANS void t_point(const Trace *t, uint16_t *ou, int32_t x, int32_t y, int32_t r, int32_t v, int32_t b, uint32_t p, bool texture, bool brute, bool transparent, bool trame, bool protege) {
    if (protege && *ou & 0x8000) return;
    bool melange = transparent;
    uint32_t marque = t->marque, rr, vv, bb;
    if (texture) {
        /* Le noir sans marque ne se dessine pas */
        if (!p) return;
        marque |= p & 0x8000;
        melange = melange && p & 0x8000;
        if (brute) {
            rr = p & 31;
            vv = p >> 5 & 31;
            bb = p >> 10 & 31;
            goto couleur;
        }
        /* 128 laisse la texture telle quelle */
        r = r * (int32_t)(p & 31) >> 4;
        v = v * (int32_t)(p >> 5 & 31) >> 4;
        b = b * (int32_t)(p >> 10 & 31) >> 4;
    }
    if (trame) {
        const int32_t d = TRAME[y & 3][x & 3];
        r += d;
        v += d;
        b += d;
    }
    rr = t_255(r) >> 3;
    vv = t_255(v) >> 3;
    bb = t_255(b) >> 3;
couleur:
    if (melange) {
        const uint32_t f = *ou;
        const int32_t a[3] = { f & 31, f >> 5 & 31, f >> 10 & 31 };
        int32_t c[3] = { (int32_t)rr, (int32_t)vv, (int32_t)bb };
        for (int n = 0; n < 3; n++) {
            const int32_t s = t->melange == 0 ? (a[n] + c[n]) >> 1 : t->melange == 1 ? a[n] + c[n] : t->melange == 2 ? a[n] - c[n] : a[n] + (c[n] >> 2);
            c[n] = borner(s, 0, 31);
        }
        rr = (uint32_t)c[0];
        vv = (uint32_t)c[1];
        bb = (uint32_t)c[2];
    }
    *ou = (uint16_t)(rr | vv << 5 | bb << 10 | marque);
}

/* Des points qui se suivent. Les nombres sont en 65536es, et débordent sans dommage : seul compte
 * ce qu'ils valent sur la forme. */
T_DEDANS void t_suite(const Trace *t, int32_t y, int32_t x1, int32_t x2, const uint32_t v[5], const uint32_t dx[5], bool texture, bool brute, bool transparent, bool trame, bool protege) {
    uint16_t *ou = t->points + y * t->large + x1;
    uint32_t r = v[0], g = v[1], b = v[2], u = v[3], w = v[4];
    /* En haute définition, le même point de texture sert plusieurs fois de suite */
    uint32_t p = 0, lu_u = u >> 16, lu_w = w >> 16;
    if (texture) p = t_texture(t, lu_u, lu_w);
    for (int32_t x = x1; x <= x2; x++, ou++) {
        if (texture && ((u >> 16 ^ lu_u) | (w >> 16 ^ lu_w))) {
            lu_u = u >> 16;
            lu_w = w >> 16;
            p = t_texture(t, lu_u, lu_w);
        }
        t_point(t, ou, x, y, (int32_t)r >> 16, (int32_t)g >> 16, (int32_t)b >> 16, p, texture, brute, transparent, trame, protege);
        r += dx[0];
        g += dx[1];
        b += dx[2];
        u += dx[3];
        w += dx[4];
    }
}

static void t_ligne(const Trace *t, int32_t y, int32_t x1, int32_t x2, const uint32_t v[5], const uint32_t dx[5]) {
#define SORTE(n) case n: t_suite(t, y, x1, x2, v, dx, n & 1, n & 2, n & 4, n & 8, n & 16); break;
#define SORTES(n) SORTE(n) SORTE(n + 1) SORTE(n + 2) SORTE(n + 3) SORTE(n + 4) SORTE(n + 5) SORTE(n + 6) SORTE(n + 7)
    switch (t->texture | t->brute << 1 | t->transparent << 2 | t->trame << 3 | t->protege << 4) { SORTES(0) SORTES(8) SORTES(16) SORTES(24) }
#undef SORTES
#undef SORTE
}

/* Le premier x entier à droite d'un côté, sur la ligne y */
static inline int32_t t_bord(const Coin *a, const Coin *b, int32_t y) {
    const int64_t n = (int64_t)(b->x - a->x) * (y - a->y), d = b->y - a->y;
    return a->x + (int32_t)(n >= 0 ? (n + d - 1) / d : -(-n / d));
}

static inline int32_t petit3(int32_t a, int32_t b, int32_t c) { return a < b ? (a < c ? a : c) : (b < c ? b : c); }
static inline int32_t grand3(int32_t a, int32_t b, int32_t c) { return a > b ? (a > c ? a : c) : (b > c ? b : c); }

static void tracer_triangle(const Trace *t, const Coin *a, const Coin *b, const Coin *c) {
    const Coin *x;
    if (b->y < a->y) { x = a; a = b; b = x; }
    if (c->y < b->y) { x = b; b = c; c = x; }
    if (b->y < a->y) { x = a; a = b; b = x; }
    const int32_t gauche = petit3(a->x, b->x, c->x), droite = grand3(a->x, b->x, c->x);
    /* La console renonce aux formes trop grandes */
    if (c->y == a->y || c->y - a->y > 511 || droite - gauche > 1023) return;
    const int64_t aire = (int64_t)(b->x - a->x) * (c->y - a->y) - (int64_t)(c->x - a->x) * (b->y - a->y);
    if (!aire) return;
    /* Comment chaque nombre change, d'un point à l'autre et d'une ligne à l'autre, en 65536es */
    int64_t dx[5], dy[5];
    uint32_t pas[5];
    const int32_t A[5] = { a->r, a->v, a->b, a->u, a->w }, B[5] = { b->r, b->v, b->b, b->u, b->w }, C[5] = { c->r, c->v, c->b, c->u, c->w };
    for (int n = 0; n < 5; n++) {
        dx[n] = ((int64_t)(B[n] - A[n]) * (c->y - a->y) - (int64_t)(C[n] - A[n]) * (b->y - a->y)) * 65536 / aire;
        dy[n] = ((int64_t)(C[n] - A[n]) * (b->x - a->x) - (int64_t)(B[n] - A[n]) * (c->x - a->x)) * 65536 / aire;
        pas[n] = (uint32_t)dx[n];
    }
    /* Le coin du milieu est-il à gauche du grand côté ? */
    const bool coude = aire < 0;
    const int32_t debut = a->y > t->haut ? a->y : t->haut, fin = c->y - 1 < t->bas ? c->y - 1 : t->bas;
    for (int32_t y = debut; y <= fin; y++) {
        const int32_t grand = t_bord(a, c, y), petit = y < b->y ? t_bord(a, b, y) : t_bord(b, c, y);
        int32_t x1 = coude ? petit : grand, x2 = (coude ? grand : petit) - 1;
        if (x1 < t->gauche) x1 = t->gauche;
        if (x2 > t->droite) x2 = t->droite;
        if (x1 > x2) continue;
        uint32_t v[5];
        for (int n = 0; n < 5; n++) v[n] = (uint32_t)((int64_t)A[n] * 65536 + 32768 + dx[n] * (x1 - a->x) + dy[n] * (y - a->y));
        t_ligne(t, y, x1, x2, v, pas);
    }
}

/* ---- Le même, en haute définition ---- */
/* Ses coins sont en 128es de point : ils peuvent tomber entre deux. Un point est tracé si son milieu
 * est dans la forme ; deux formes qui partagent un côté ne laissent donc ni trou ni double. */
static inline int32_t t_plafond(int64_t n, int64_t d) { return (int32_t)(n >= 0 ? (n + d - 1) / d : -(-n / d)); }
/* Le premier point à droite d'un côté, sur la ligne y */
static inline int32_t t_bord_fin(const Coin *a, const Coin *b, int32_t y) {
    const int64_t h = b->fy - a->fy;
    return t_plafond((int64_t)(b->fx - a->fx) * (y * 128 + 64 - a->fy) + (a->fx - 64) * h, 128 * h);
}

/* ---- Les phares ---- */
/* En unités du jeu. Ils sont à l'avant de la voiture, à cette distance de son milieu. */
#define P_NEZ 1.8f
#define P_ENTRE 0.7f
/* Deux faisceaux, comme de vrais phares. Le premier, étroit, porte loin. Son ouverture sur les côtés et
 * en hauteur : là où la lumière commence à baisser, et là où il n'y en a plus. */
#define P_ROUTE 0.60f
#define P_COTE1 0.20f
#define P_COTE2 0.34f
#define P_HAUT1 0.30f
#define P_HAUT2 0.60f
/* Au loin, le jeu assombrit tout lui-même : ce faisceau y ajoute sa propre lumière. Elle monte entre les
 * deux premières distances et se perd entre les deux autres. */
#define P_PORTEE 0.32f
#define P_PORTEE1 12.0f
#define P_PORTEE2 38.0f
#define P_PORTEE3 50.0f
#define P_PORTEE4 88.0f
/* Le second, faible, éclaire presque tout ce qui est devant, et s'épuise vite : de là à là. Tout près,
 * il est plus fort. */
#define P_LARGE 0.40f
#define P_PRES 0.22f
#define P_PRES2 16.0f
#define P_BOUT1 8.0f
#define P_BOUT2 45.0f
/* Ce qui reste sans eux. Les deux ensemble dépassent un peu la lumière du jeu, sans aller plus haut. */
#define P_OMBRE 0.20f
#define P_PLEIN 1.2f
/* Au-delà, le jeu ne dessine plus que l'horizon : il garde sa couleur */
#define P_LOIN1 95.0f
#define P_LOIN2 120.0f

/* La flamme de l'échappement : sa force tout contre elle, la distance où il en reste la moitié, celle où
 * il n'y a plus rien, et sa couleur */
#define P_FEU 1.15f
#define P_FEU1 1.1f
#define P_FEU2 8.0f
#define BLANC (128 * 65536.0f)
static const float FEU[3] = { 128 * 65536.0f, 76 * 65536.0f, 26 * 65536.0f };

static inline float t_monter(float a, float b, float v) {
    v = (v - a) / (b - a);
    v = v < 0 ? 0 : v > 1 ? 1 : v;
    return v * v * (3 - 2 * v);
}

/* `part` : celle de la lumière du jeu qu'un point garde, 1 étant le tout. `feu`, `blanc` : ce que
 * la flamme et les phares ajoutent, là où le jeu, lui, n'éclaire presque pas : derrière la voiture, et au loin. */
typedef struct { float part, feu, blanc; } Lueur;

static Lueur t_eclairer(const Trace *t, float x, float y) {
    const float X = (x + 0.5f) / (float)t->fois - (float)t->ecran_x, Y = (y + 0.5f) / (float)t->fois - (float)t->ecran_y;
    const float z = 1 / fminf(fmaxf(t->plan.x * X + t->plan.y * Y + t->plan.un, t->plan.bas), t->plan.haut);
    float d[3];
    for (int k = 0; k < 3; k++) {
        const float *a = t->phares->axes[k];
        d[k] = z * (a[0] * X + a[1] * Y + a[2]) - a[3];
    }
    Lueur r = { .feu = 0, .blanc = 0 };
    if (t->phares->feu > 0) {
        const float *f = t->phares->lieu, a = d[0] - f[0], b = d[1] - f[1], c = d[2] - f[2];
        const float w = a * a + b * b + c * c, reste = 1 - w / (P_FEU2 * P_FEU2);
        if (reste > 0) r.feu = t->phares->feu * P_FEU * reste * reste / (1 + w / (P_FEU1 * P_FEU1));
    }
    const float cote = fabsf(d[1]), haut = fabsf(d[2]), s = d[0] - P_NEZ;
    const float l = P_OMBRE + (1 - P_OMBRE) * t_monter(P_LOIN1, P_LOIN2, sqrtf(d[0] * d[0] + d[1] * d[1]));
    r.part = l;
    if (s <= -4 || l >= P_PLEIN) return r;
    const float bord = fmaxf(cote - P_ENTRE, 0), loin = sqrtf(s * s + bord * bord);
    const float route = s <= 0 ? 0 : t_monter(0, 1.5f, s) * (1 - t_monter(P_COTE1, P_COTE2, bord / (s + 1))) * (1 - t_monter(P_HAUT1, P_HAUT2, haut / (s + 3)));
    /* Un peu plus d'un demi-tour : il baisse doucement en passant sur les côtés */
    const float large = t_monter(-0.3f, 0.45f, s / (loin + 0.3f)) * (1 - t_monter(P_BOUT1, P_BOUT2, loin)) * (1 - t_monter(0.5f, 1.1f, haut / (loin + 3)));
    const float force = P_LARGE + P_PRES * (1 - t_monter(0, P_PRES2, loin));
    r.blanc = P_PORTEE * route * t_monter(P_PORTEE1, P_PORTEE2, loin) * (1 - t_monter(P_PORTEE3, P_PORTEE4, loin));
    r.part = fmaxf(l, fminf(P_OMBRE + P_ROUTE * route + force * large, P_PLEIN));
    return r;
}

/* Un bout de ligne, éclairé de `a` à `b`, `l` points plus loin. `p` : le pas de la texture. */
static void t_bout(const Trace *t, int32_t y, int32_t x1, int32_t x2, int32_t l, const uint32_t v[5], const uint32_t pas[5], const uint32_t p[5], Lueur a, Lueur b) {
    uint32_t e[5] = { 0, 0, 0, v[3], v[4] }, d[5] = { 0, 0, 0, p[3], p[4] };
    for (int k = 0; k < 3; k++) {
        const float ici = (float)(int32_t)v[k] * a.part + FEU[k] * a.feu + BLANC * a.blanc, la = (float)(int32_t)(v[k] + pas[k] * (uint32_t)l) * b.part + FEU[k] * b.feu + BLANC * b.blanc;
        e[k] = (uint32_t)(int32_t)ici;
        d[k] = l ? (uint32_t)(int32_t)((la - ici) / (float)l) : 0;
    }
    t_ligne(t, y, x1, x2, e, d);
}

/* Une ligne dont la texture va tout droit, éclairée s'il le faut */
static void t_ligne_droite(const Trace *t, int32_t y, int32_t x1, int32_t x2, const uint32_t v[5], const uint32_t pas[5]) {
    if (!t->phares) {
        t_ligne(t, y, x1, x2, v, pas);
        return;
    }
    const int32_t n = 4 * t->fois;
    uint32_t ici[5] = { v[0], v[1], v[2], v[3], v[4] };
    Lueur a = t_eclairer(t, (float)x1, (float)y);
    for (int32_t x = x1; x <= x2; x += n) {
        const int32_t f = x + n - 1 < x2 ? x + n - 1 : x2, l = x + n <= x2 ? n : f - x;
        const Lueur b = l ? t_eclairer(t, (float)(x + l), (float)y) : a;
        t_bout(t, y, x, f, l, ici, pas, pas, a, b);
        for (int k = 0; k < 5; k++) ici[k] += pas[k] * (uint32_t)n;
        a = b;
    }
}

/* Une ligne dont la texture suit la perspective : la place dans la texture ne change pas du même
 * pas partout. Elle est calculée tous les quelques points, et va tout droit entre deux. */
static void t_ligne_profonde(const Trace *t, int32_t y, int32_t x1, int32_t x2, uint32_t v[5], const uint32_t pas[5], const double q[3], const double qx[3], const int32_t bornes[4]) {
    const int32_t n = 4 * t->fois;
    uint32_t p[5] = { pas[0], pas[1], pas[2] };
    int32_t ici[2], la[2];
#define PLACE(vers, k) do { \
        const double z = 65536 / (q[0] + qx[0] * (k)); \
        vers[0] = borner((int32_t)((q[1] + qx[1] * (k)) * z) + 32768, bornes[0], bornes[1]); \
        vers[1] = borner((int32_t)((q[2] + qx[2] * (k)) * z) + 32768, bornes[2], bornes[3]); \
    } while (0)
    PLACE(ici, 0);
    Lueur lueur = { 1, 0, 0 };
    if (t->phares) lueur = t_eclairer(t, (float)x1, (float)y);
    for (int32_t x = x1; x <= x2; x += n) {
        const int32_t f = x + n - 1 < x2 ? x + n - 1 : x2, l = x + n <= x2 ? n : f - x;
        PLACE(la, x - x1 + l);
        v[3] = (uint32_t)ici[0];
        v[4] = (uint32_t)ici[1];
        p[3] = l ? (uint32_t)((la[0] - ici[0]) / l) : 0;
        p[4] = l ? (uint32_t)((la[1] - ici[1]) / l) : 0;
        if (t->phares) {
            /* La lumière aussi va tout droit entre deux places */
            const Lueur suite = t_eclairer(t, (float)(x + l), (float)y);
            t_bout(t, y, x, f, l, v, pas, p, lueur, suite);
            lueur = suite;
        } else t_ligne(t, y, x, f, v, p);
        for (int k = 0; k < 3; k++) v[k] += pas[k] * (uint32_t)n;
        ici[0] = la[0];
        ici[1] = la[1];
    }
#undef PLACE
}

/* `exact` : au moins un de ses coins n'est pas arrondi. `profond` : la profondeur de tous est connue. */
static void tracer_triangle_fin(const Trace *t, const Coin *a, const Coin *b, const Coin *c, bool exact, bool profond) {
    /* La console renonce aux formes trop grandes : c'est elle qui juge, sur ses coins à elle */
    if (grand3(a->y, b->y, c->y) - petit3(a->y, b->y, c->y) > 511 * t->fois || grand3(a->x, b->x, c->x) - petit3(a->x, b->x, c->x) > 1023 * t->fois) return;
    const Coin *x;
    if (b->fy < a->fy) { x = a; a = b; b = x; }
    if (c->fy < b->fy) { x = b; b = c; c = x; }
    if (b->fy < a->fy) { x = a; a = b; b = x; }
    const int64_t aire = (int64_t)(b->fx - a->fx) * (c->fy - a->fy) - (int64_t)(c->fx - a->fx) * (b->fy - a->fy);
    if (!aire) return;
    double dx[5], dy[5];
    uint32_t pas[5];
    const int32_t A[5] = { a->r, a->v, a->b, a->u, a->w }, B[5] = { b->r, b->v, b->b, b->u, b->w }, C[5] = { c->r, c->v, c->b, c->u, c->w };
    for (int n = 0; n < 5; n++) {
        dx[n] = ((double)(B[n] - A[n]) * (c->fy - a->fy) - (double)(C[n] - A[n]) * (b->fy - a->fy)) * (65536.0 * 128) / (double)aire;
        dy[n] = ((double)(C[n] - A[n]) * (b->fx - a->fx) - (double)(B[n] - A[n]) * (c->fx - a->fx)) * (65536.0 * 128) / (double)aire;
        pas[n] = (uint32_t)(int64_t)dx[n];
    }
    /* Un coin arrondi est en moyenne un demi-point d'origine trop haut et trop à gauche : la texture
     * en tient compte. Si tous le sont, le milieu du carré prend la couleur du point d'origine. */
    const double decale = exact ? 0.5 : -(t->fois - 1) / 2.0;
    const int32_t u1 = petit3(a->u, b->u, c->u) * 65536, u2 = grand3(a->u, b->u, c->u) * 65536 + 65535, w1 = petit3(a->w, b->w, c->w) * 65536, w2 = grand3(a->w, b->w, c->w) * 65536 + 65535;
    /* À l'écran, l'inverse de la profondeur change du même pas partout, et la texture multipliée par lui aussi */
    double qx[3] = { 0 }, qy[3] = { 0 };
    const double QA[3] = { a->p, (double)a->u * a->p, (double)a->w * a->p }, QB[3] = { b->p, (double)b->u * b->p, (double)b->w * b->p }, QC[3] = { c->p, (double)c->u * c->p, (double)c->w * c->p };
    if (profond) for (int n = 0; n < 3; n++) {
        qx[n] = ((QB[n] - QA[n]) * (c->fy - a->fy) - (QC[n] - QA[n]) * (b->fy - a->fy)) * 128 / (double)aire;
        qy[n] = ((QC[n] - QA[n]) * (b->fx - a->fx) - (QB[n] - QA[n]) * (c->fx - a->fx)) * 128 / (double)aire;
    }
    const float loin = fminf(a->p, fminf(b->p, c->p)), pres = fmaxf(a->p, fmaxf(b->p, c->p));
    const bool coude = aire < 0;
    int32_t debut = t_plafond(a->fy - 64, 128), fin = t_plafond(c->fy - 64, 128) - 1;
    if (debut < t->haut) debut = t->haut;
    if (fin > t->bas) fin = t->bas;
    for (int32_t y = debut; y <= fin; y++) {
        if (t_ailleurs(t, y)) {
            y |= 15;
            continue;
        }
        const int32_t grand = t_bord_fin(a, c, y), petit = y * 128 + 64 < b->fy ? t_bord_fin(a, b, y) : t_bord_fin(b, c, y);
        int32_t x1 = coude ? petit : grand, x2 = (coude ? grand : petit) - 1;
        if (x1 < t->gauche) x1 = t->gauche;
        if (x2 > t->droite) x2 = t->droite;
        if (x1 > x2) continue;
        uint32_t v[5];
        const double ex = x1 + decale - a->fx / 128.0, ey = y + decale - a->fy / 128.0;
        for (int n = 0; n < 5; n++) v[n] = (uint32_t)(int64_t)(A[n] * 65536.0 + 32768 + dx[n] * ex + dy[n] * ey);
        if (profond) {
            double q[3];
            for (int n = 0; n < 3; n++) q[n] = QA[n] + qx[n] * ex + qy[n] * ey;
            /* Au bord, un point peut tomber juste à côté de la forme : jamais plus près ni plus loin que ses coins */
            if (q[0] >= loin * 0.5f && q[0] + qx[0] * (x2 - x1) >= loin * 0.5f && q[0] <= pres * 2 && q[0] + qx[0] * (x2 - x1) <= pres * 2) {
                t_ligne_profonde(t, y, x1, x2, v, pas, q, qx, (const int32_t[]){ u1, u2, w1, w2 });
                continue;
            }
        }
        /* Au bord d'une forme, un point peut tomber hors de sa texture : il prend celui d'à côté */
        if (t->texture) {
            while (x1 < x2 && ((int32_t)v[3] < u1 || (int32_t)v[3] > u2 || (int32_t)v[4] < w1 || (int32_t)v[4] > w2)) {
                const uint32_t ici[5] = { v[0], v[1], v[2], (uint32_t)borner((int32_t)v[3], u1, u2), (uint32_t)borner((int32_t)v[4], w1, w2) };
                t_ligne_droite(t, y, x1, x1, ici, pas);
                x1++;
                for (int n = 0; n < 5; n++) v[n] += pas[n];
            }
            int32_t f = x2;
            while (f >= x1) {
                const int32_t u = (int32_t)(v[3] + pas[3] * (uint32_t)(f - x1)), w = (int32_t)(v[4] + pas[4] * (uint32_t)(f - x1));
                if (u >= u1 && u <= u2 && w >= w1 && w <= w2) break;
                const uint32_t ici[5] = { v[0] + pas[0] * (uint32_t)(f - x1), v[1] + pas[1] * (uint32_t)(f - x1), v[2] + pas[2] * (uint32_t)(f - x1), (uint32_t)borner(u, u1, u2), (uint32_t)borner(w, w1, w2) };
                t_ligne_droite(t, y, f, f, ici, pas);
                f--;
            }
            x2 = f;
            if (x1 > x2) continue;
        }
        t_ligne_droite(t, y, x1, x2, v, pas);
    }
}

static void t_teinte(Coin *c, uint32_t v) {
    c->r = v & 255;
    c->v = v >> 8 & 255;
    c->b = v >> 16 & 255;
}

static void t_place(const Toile *o, Coin *c, uint32_t v) {
    c->x = (t_11bits(v) + t_11bits(o->reglages[5])) * o->fois;
    c->y = (t_11bits(v >> 16) + t_11bits(o->reglages[5] >> 11)) * o->fois;
}

/* `ecarts` : ce qui manque à chaque coin, en 256es de point, ou NULL. `proches` : l'inverse de la
 * profondeur de chacun, ou NULL. `plans` : ceux de ses triangles, si les phares
 * comptent, ou NULL. */
static void tracer_polygone(const Toile *o, const uint32_t *m, const uint32_t *ecarts, const uint32_t *proches, const uint32_t *plans) {
    const uint32_t op = m[0] >> 24;
    const int combien = op & 8 ? 4 : 3;
    const bool lisse = op & 16, texture = op & 4;
    Coin c[4] = { 0 };
    uint32_t palette = 0, teinte = *m++;
    for (int n = 0; n < combien; n++) {
        if (n && lisse) teinte = *m++;
        t_teinte(&c[n], teinte);
        t_place(o, &c[n], *m++);
        c[n].fx = c[n].x * 128 + (ecarts ? (int32_t)ecarts[2 * n] * o->fois / 2 : 0);
        c[n].fy = c[n].y * 128 + (ecarts ? (int32_t)ecarts[2 * n + 1] * o->fois / 2 : 0);
        if (proches) memcpy(&c[n].p, &proches[n], 4);
        if (!texture) continue;
        c[n].u = *m & 255;
        c[n].w = *m >> 8 & 255;
        if (n == 0) palette = *m >> 16;
        /* La page de texture reste ensuite celle des rectangles */
        if (n == 1) o->reglages[1] = (o->reglages[1] & ~0x9ffu) | (*m >> 16 & 0x9ff);
        m++;
    }
    Trace t = tracer_regler(o, op, palette);
    t.trame = o->reglages[1] >> 9 & 1 && (lisse || (texture && !t.brute));
    if (plans && o->phares && o->phares->actifs && t.fois > 1) {
        t.phares = o->phares;
        t.ecran_x = t_11bits(o->reglages[5]);
        t.ecran_y = t_11bits(o->reglages[5] >> 11);
        /* Une texture telle quelle n'a pas de teinte à assombrir : elle en prend une neutre */
        if (t.brute) for (int n = 0; n < combien; n++) c[n].r = c[n].v = c[n].b = 128;
        t.brute = false;
    }
    for (int n = 0; n < combien - 2; n++) {
        if (t.phares) memcpy(&t.plan, plans + 5 * n, sizeof t.plan);
        if (t.fois > 1) tracer_triangle_fin(&t, &c[n], &c[n + 1], &c[n + 2], ecarts, proches);
        else tracer_triangle(&t, &c[n], &c[n + 1], &c[n + 2]);
    }
}

static void tracer_rectangle(const Toile *o, const uint32_t *m) {
    const uint32_t op = m[0] >> 24;
    Coin c = { 0 };
    uint32_t palette = 0, l, h;
    t_teinte(&c, *m++);
    t_place(o, &c, *m++);
    if (op & 4) {
        c.u = *m & 255;
        c.w = *m >> 8 & 255;
        palette = *m++ >> 16;
    }
    switch (op >> 3 & 3) {
    case 0: l = *m & 1023; h = *m >> 16 & 511; break;
    case 1: l = h = 1; break;
    case 2: l = h = 8; break;
    default: l = h = 16;
    }
    const Trace t = tracer_regler(o, op, palette);
    const int32_t pas_u = o->reglages[1] >> 12 & 1 ? -1 : 1, pas_w = o->reglages[1] >> 13 & 1 ? -1 : 1;
    const int32_t z = t.fois;
    l *= (uint32_t)z;
    h *= (uint32_t)z;
    const int32_t x1 = c.x > t.gauche ? c.x : t.gauche, y1 = c.y > t.haut ? c.y : t.haut;
    const int32_t x2 = c.x + (int32_t)l - 1 < t.droite ? c.x + (int32_t)l - 1 : t.droite, y2 = c.y + (int32_t)h - 1 < t.bas ? c.y + (int32_t)h - 1 : t.bas;
    if (x1 > x2) return;
    /* À l'envers, on part de la fin d'un point de texture. Le pas s'arrondit vers le haut : au bout
     * de `z` points, on est bien au suivant. */
    const uint32_t pas[5] = { 0, 0, 0, (uint32_t)(pas_u * ((65536 + z - 1) / z)), 0 };
    uint32_t v[5] = { (uint32_t)c.r << 16, (uint32_t)c.v << 16, (uint32_t)c.b << 16, (uint32_t)((c.u + (x1 - c.x) / z * pas_u) * 65536 + (pas_u < 0 ? 65535 : 0)), 0 };
    for (int32_t y = y1; y <= y2; y++) {
        if (t_ailleurs(&t, y)) {
            y |= 15;
            continue;
        }
        v[4] = (uint32_t)((c.w + (y - c.y) / z * pas_w) * 65536);
        t_ligne(&t, y, x1, x2, v, pas);
    }
}

static void tracer_trait(const Toile *o, uint32_t op, Coin a, Coin b) {
    Trace t = tracer_regler(o, op, 0);
    t.trame = o->reglages[1] >> 9 & 1 && op & 16;
    /* Toujours de gauche à droite, comme la console */
    if (b.x < a.x) {
        const Coin x = a;
        a = b;
        b = x;
    }
    const int32_t dx = b.x - a.x, dy = b.y - a.y, n = dx > abs(dy) ? dx : abs(dy);
    const int32_t z = t.fois;
    if (dx > 1023 * z || abs(dy) > 511 * z) return;
    if (z > 1) {
        /* Il garde l'épaisseur d'un point d'origine : on avance dans la longueur, et on répète dans la largeur */
        const bool couche = dx >= abs(dy);
        for (int32_t k = 0; k < n + z; k++) {
            const int64_t p = n ? borner((int32_t)((2 * k - z + 1) * (int64_t)32768 / n), 0, 65536) : 0;
            const int32_t x = couche ? a.x + k : a.x + (int32_t)((dx * p + 32767) >> 16), y = !couche ? a.y + (dy < 0 ? z - 1 - k : k) : a.y + (int32_t)((dy * p + 32767) >> 16);
            for (int32_t d = 0; d < z; d++) {
                const int32_t xx = x + (couche ? 0 : d), yy = y + (couche ? d : 0);
                if (xx < t.gauche || xx > t.droite || yy < t.haut || yy > t.bas || t_ailleurs(&t, yy)) continue;
                t_point(&t, t.points + yy * t.large + xx, xx, yy, a.r + (int32_t)((b.r - a.r) * p >> 16), a.v + (int32_t)((b.v - a.v) * p >> 16), a.b + (int32_t)((b.b - a.b) * p >> 16), 0, false, false, t.transparent, t.trame, t.protege);
            }
        }
        return;
    }
    for (int32_t k = 0; k <= n; k++) {
        const int64_t p = n ? ((int64_t)k << 16) / n : 0;
        const int32_t x = a.x + (int32_t)((dx * p + 32767) >> 16), y = a.y + (int32_t)((dy * p + 32767) >> 16);
        if (x < t.gauche || x > t.droite || y < t.haut || y > t.bas) continue;
        t_point(&t, t.points + y * t.large + x, x, y, a.r + (int32_t)((b.r - a.r) * p >> 16), a.v + (int32_t)((b.v - a.v) * p >> 16), a.b + (int32_t)((b.b - a.b) * p >> 16), 0, false, false, t.transparent, t.trame, t.protege);
    }
}
