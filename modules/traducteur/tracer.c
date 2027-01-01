/* Le tracé des formes, point par point, comme sur la console. Écrit par le Traducteur PS1. */

typedef struct { int32_t x, y, r, v, b, u, w; } Coin;

/* Ce qui ne change pas d'un point à l'autre d'une forme */
typedef struct {
    Image *i;
    int32_t gauche, haut, droite, bas;
    uint32_t page_x, page_y, palette_x, palette_y, profondeur, melange;
    uint32_t garde_u, garde_w, pose_u, pose_w;
    bool texture, brute, transparent, trame, protege;
    uint16_t marque;
} Trace;

static const int8_t TRAME[4][4] = { { -4, 0, -3, 1 }, { 2, -2, 3, -1 }, { -3, 1, -4, 0 }, { 3, -1, 2, -2 } };

static inline int32_t t_11bits(uint32_t v) { return (int32_t)(v << 21) >> 21; }

static Trace tracer_regler(Image *i, uint32_t op, uint32_t palette) {
    const uint32_t *e = i->reglages, page = e[1], f = e[2];
    Trace t = { .i = i, .gauche = e[3] & 1023, .haut = e[3] >> 10 & 511, .droite = e[4] & 1023, .bas = e[4] >> 10 & 511 };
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
    const uint16_t *m = t->i->points;
    u = ((u & t->garde_u) | t->pose_u) & 255;
    w = ((w & t->garde_w) | t->pose_w) & 255;
    const uint16_t *l = m + ((t->page_y + w) & (IH - 1)) * IL;
    if (t->profondeur >= 2) return l[(t->page_x + u) & (IL - 1)];
    const uint32_t n = t->profondeur ? l[(t->page_x + u / 2) & (IL - 1)] >> (u & 1) * 8 & 255 : l[(t->page_x + u / 4) & (IL - 1)] >> (u & 3) * 4 & 15;
    return m[t->palette_y * IL + ((t->palette_x + n) & (IL - 1))];
}

static inline uint32_t t_255(int32_t v) { return v < 0 ? 0 : v > 255 ? 255 : (uint32_t)v; }

/* Un point, dont on sait déjà qu'il est dans la zone permise */
static inline void t_point(const Trace *t, int32_t x, int32_t y, int32_t r, int32_t v, int32_t b, uint32_t u, uint32_t w) {
    uint16_t *ou = &t->i->points[y * IL + x];
    if (t->protege && *ou & 0x8000) return;
    bool melange = t->transparent;
    uint32_t marque = t->marque, rr, vv, bb;
    if (t->texture) {
        const uint32_t p = t_texture(t, u, w);
        /* Le noir sans marque ne se dessine pas */
        if (!p) return;
        marque |= p & 0x8000;
        melange = melange && p & 0x8000;
        if (t->brute) {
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
    if (t->trame) {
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

/* Le premier x entier à droite d'un côté, sur la ligne y */
static inline int32_t t_bord(const Coin *a, const Coin *b, int32_t y) {
    const int64_t n = (int64_t)(b->x - a->x) * (y - a->y), d = b->y - a->y;
    return a->x + (int32_t)(n >= 0 ? (n + d - 1) / d : -(-n / d));
}

static void tracer_triangle(const Trace *t, const Coin *a, const Coin *b, const Coin *c) {
    const Coin *x;
    if (b->y < a->y) { x = a; a = b; b = x; }
    if (c->y < b->y) { x = b; b = c; c = x; }
    if (b->y < a->y) { x = a; a = b; b = x; }
    const int32_t gauche = a->x < b->x ? (a->x < c->x ? a->x : c->x) : (b->x < c->x ? b->x : c->x), droite = a->x > b->x ? (a->x > c->x ? a->x : c->x) : (b->x > c->x ? b->x : c->x);
    /* La console renonce aux formes trop grandes */
    if (c->y == a->y || c->y - a->y > 511 || droite - gauche > 1023) return;
    const int64_t aire = (int64_t)(b->x - a->x) * (c->y - a->y) - (int64_t)(c->x - a->x) * (b->y - a->y);
    if (!aire) return;
    /* Comment chaque nombre change, d'un point à l'autre et d'une ligne à l'autre, en 65536es */
    int64_t dx[5], dy[5], de[5];
    const int32_t A[5] = { a->r, a->v, a->b, a->u, a->w }, B[5] = { b->r, b->v, b->b, b->u, b->w }, C[5] = { c->r, c->v, c->b, c->u, c->w };
    for (int n = 0; n < 5; n++) {
        dx[n] = ((int64_t)(B[n] - A[n]) * (c->y - a->y) - (int64_t)(C[n] - A[n]) * (b->y - a->y)) * 65536 / aire;
        dy[n] = ((int64_t)(C[n] - A[n]) * (b->x - a->x) - (int64_t)(B[n] - A[n]) * (c->x - a->x)) * 65536 / aire;
        de[n] = (int64_t)A[n] * 65536 + 32768;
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
        int64_t v[5];
        for (int n = 0; n < 5; n++) v[n] = de[n] + dx[n] * (x1 - a->x) + dy[n] * (y - a->y);
        for (int32_t k = x1; k <= x2; k++) {
            t_point(t, k, y, (int32_t)(v[0] >> 16), (int32_t)(v[1] >> 16), (int32_t)(v[2] >> 16), (uint32_t)(v[3] >> 16), (uint32_t)(v[4] >> 16));
            for (int n = 0; n < 5; n++) v[n] += dx[n];
        }
    }
}

static void t_teinte(Coin *c, uint32_t v) {
    c->r = v & 255;
    c->v = v >> 8 & 255;
    c->b = v >> 16 & 255;
}

static void t_place(const Image *i, Coin *c, uint32_t v) {
    c->x = t_11bits(v) + t_11bits(i->reglages[5]);
    c->y = t_11bits(v >> 16) + t_11bits(i->reglages[5] >> 11);
}

static void tracer_polygone(Image *i, const uint32_t *m) {
    const uint32_t op = m[0] >> 24;
    const int combien = op & 8 ? 4 : 3;
    const bool lisse = op & 16, texture = op & 4;
    Coin c[4] = { 0 };
    uint32_t palette = 0, teinte = *m++;
    for (int n = 0; n < combien; n++) {
        if (n && lisse) teinte = *m++;
        t_teinte(&c[n], teinte);
        t_place(i, &c[n], *m++);
        if (!texture) continue;
        c[n].u = *m & 255;
        c[n].w = *m >> 8 & 255;
        if (n == 0) palette = *m >> 16;
        /* La page de texture reste ensuite celle des rectangles */
        if (n == 1) i->reglages[1] = (i->reglages[1] & ~0x9ffu) | (*m >> 16 & 0x9ff);
        m++;
    }
    Trace t = tracer_regler(i, op, palette);
    t.trame = i->reglages[1] >> 9 & 1 && (lisse || (texture && !t.brute));
    tracer_triangle(&t, &c[0], &c[1], &c[2]);
    if (combien == 4) tracer_triangle(&t, &c[1], &c[2], &c[3]);
}

static void tracer_rectangle(Image *i, const uint32_t *m) {
    const uint32_t op = m[0] >> 24;
    Coin c = { 0 };
    uint32_t palette = 0, l, h;
    t_teinte(&c, *m++);
    t_place(i, &c, *m++);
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
    const Trace t = tracer_regler(i, op, palette);
    const int32_t pas_u = i->reglages[1] >> 12 & 1 ? -1 : 1, pas_w = i->reglages[1] >> 13 & 1 ? -1 : 1;
    const int32_t x1 = c.x > t.gauche ? c.x : t.gauche, y1 = c.y > t.haut ? c.y : t.haut;
    const int32_t x2 = c.x + (int32_t)l - 1 < t.droite ? c.x + (int32_t)l - 1 : t.droite, y2 = c.y + (int32_t)h - 1 < t.bas ? c.y + (int32_t)h - 1 : t.bas;
    for (int32_t y = y1; y <= y2; y++) for (int32_t x = x1; x <= x2; x++)
        t_point(&t, x, y, c.r, c.v, c.b, (uint32_t)(c.u + (x - c.x) * pas_u), (uint32_t)(c.w + (y - c.y) * pas_w));
}

static void tracer_trait(Image *i, uint32_t op, Coin a, Coin b) {
    Trace t = tracer_regler(i, op, 0);
    t.trame = i->reglages[1] >> 9 & 1 && op & 16;
    /* Toujours de gauche à droite, comme la console */
    if (b.x < a.x) {
        const Coin x = a;
        a = b;
        b = x;
    }
    const int32_t dx = b.x - a.x, dy = b.y - a.y, n = dx > abs(dy) ? dx : abs(dy);
    if (dx > 1023 || abs(dy) > 511) return;
    for (int32_t k = 0; k <= n; k++) {
        const int64_t p = n ? ((int64_t)k << 16) / n : 0;
        const int32_t x = a.x + (int32_t)((dx * p + 32767) >> 16), y = a.y + (int32_t)((dy * p + 32767) >> 16);
        if (x < t.gauche || x > t.droite || y < t.haut || y > t.bas) continue;
        t_point(&t, x, y, a.r + (int32_t)((b.r - a.r) * p >> 16), a.v + (int32_t)((b.v - a.v) * p >> 16), a.b + (int32_t)((b.b - a.b) * p >> 16), 0, 0);
    }
}
