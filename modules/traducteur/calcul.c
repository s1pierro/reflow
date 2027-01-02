/* Le calculateur 3D de la console (GTE) : il place des points à l'écran et calcule leur lumière, en
 * nombres entiers. Écrit par le Traducteur PS1. Ses arrondis, ses limites et ses témoins de
 * débordement sont ceux de la console : les programmes s'en servent. */

/* Données et réglages, par leur numéro */
enum { G_CODE = 6, G_OTZ = 7, G_IR = 8, G_SXY = 12, G_SZ = 16, G_RVB = 20, G_MAC = 24 };
enum { G_PLACE = 5, G_FOND = 13, G_LOIN = 21, G_OFX = 24, G_OFY, G_H, G_DQA, G_DQB, G_ZSF3, G_ZSF4, G_TEMOINS };

typedef struct {
    Console *c;
    uint32_t temoins;
    int decale;
    bool positif;
} Calcul;

static inline int32_t bas16(uint32_t v) { return (int16_t)v; }
static inline int32_t haut16(uint32_t v) { return (int16_t)(v >> 16); }
static inline int32_t g_ir(const Console *c, int i) { return bas16(c->gd[G_IR + i]); }

static inline int32_t g_borner(Calcul *k, int64_t v, int32_t bas, int32_t haut, int temoin) {
    if (v >= bas && v <= haut) return (int32_t)v;
    k->temoins |= 1u << temoin;
    return v < bas ? bas : haut;
}

/* Les sommes tiennent sur 44 bits, et reprennent par l'autre bout quand elles débordent */
static inline int64_t g_somme(Calcul *k, int i, int64_t v) {
    if (v >= 1ll << 43) k->temoins |= 1u << (31 - i);
    else if (v < -(1ll << 43)) k->temoins |= 1u << (28 - i);
    return (int64_t)((uint64_t)v << 20) >> 20;
}

static inline int64_t g_mac0(Calcul *k, int64_t v) {
    if (v > 0x7fffffff) k->temoins |= 1u << 16;
    else if (v < -0x80000000ll) k->temoins |= 1u << 15;
    k->c->gd[G_MAC] = (uint32_t)v;
    return v;
}

static inline void g_ranger_ir(Calcul *k, int i, int32_t v, bool positif) {
    k->c->gd[G_IR + i] = (uint32_t)g_borner(k, v, positif ? 0 : -0x8000, 0x7fff, 25 - i);
}

/* Un résultat, dans MACi puis IRi */
static inline void g_ranger(Calcul *k, int i, int64_t v) {
    const int32_t m = (int32_t)(g_somme(k, i, v) >> k->decale);
    k->c->gd[G_MAC + i] = (uint32_t)m;
    g_ranger_ir(k, i, m, k->positif);
}

/* Les neuf nombres d'une matrice : 0 rotation, 1 lumières, 2 couleurs */
static void g_matrice(const Console *c, int laquelle, int32_t m[9]) {
    const uint32_t *r = c->gc + 8 * laquelle;
    for (int i = 0; i < 9; i++) m[i] = i & 1 ? haut16(r[i / 2]) : bas16(r[i / 2]);
}

static void g_vecteur(const Console *c, int lequel, int32_t v[3]) {
    if (lequel == 3) for (int i = 0; i < 3; i++) v[i] = g_ir(c, i + 1);
    else {
        v[0] = bas16(c->gd[2 * lequel]);
        v[1] = haut16(c->gd[2 * lequel]);
        v[2] = bas16(c->gd[2 * lequel + 1]);
    }
}

/* ajout + matrice × vecteur, une ligne */
static inline int64_t g_ligne(Calcul *k, int i, const int32_t *ajout, const int32_t m[9], const int32_t v[3]) {
    const int32_t *l = m + 3 * (i - 1);
    int64_t s = ajout ? (int64_t)ajout[i - 1] * 4096 : 0;
    s = g_somme(k, i, s + (int64_t)l[0] * v[0]);
    s = g_somme(k, i, s + (int64_t)l[1] * v[1]);
    return g_somme(k, i, s + (int64_t)l[2] * v[2]);
}

static void g_multiplier(Calcul *k, const int32_t *ajout, const int32_t m[9], const int32_t v[3]) {
    for (int i = 1; i <= 3; i++) g_ranger(k, i, g_ligne(k, i, ajout, m, v));
}

static void g_mvmva(Calcul *k, uint32_t mot) {
    Console *c = k->c;
    const int laquelle = mot >> 17 & 3, ajout = mot >> 13 & 3;
    int32_t m[9], v[3];
    if (laquelle < 3) g_matrice(c, laquelle, m);
    else {
        /* Cette matrice n'existe pas : la console y lit d'autres registres */
        const int32_t r = (int32_t)(c->gd[G_CODE] & 255) << 4;
        const int32_t x[9] = { -r, r, g_ir(c, 0), bas16(c->gc[1]), bas16(c->gc[1]), bas16(c->gc[1]), bas16(c->gc[2]), bas16(c->gc[2]), bas16(c->gc[2]) };
        memcpy(m, x, sizeof m);
    }
    g_vecteur(c, mot >> 15 & 3, v);
    if (ajout == 2) {
        /* Un défaut de la console : elle perd le début de la somme */
        const int32_t *loin = (const int32_t *)c->gc + G_LOIN;
        for (int i = 1; i <= 3; i++) {
            const int32_t *l = m + 3 * (i - 1);
            g_ranger_ir(k, i, (int32_t)(g_somme(k, i, (int64_t)loin[i - 1] * 4096 + (int64_t)l[0] * v[0]) >> k->decale), false);
            g_ranger(k, i, g_somme(k, i, (int64_t)l[1] * v[1]) + (int64_t)l[2] * v[2]);
        }
        return;
    }
    g_multiplier(k, ajout == 3 ? NULL : (const int32_t *)c->gc + (ajout ? G_FOND : G_PLACE), m, v);
}

/* h / z, sur 17 bits, par la méthode de la console : une table, puis deux corrections */
static uint32_t g_diviser(Calcul *k, uint32_t h, uint32_t z) {
    if (h >= z * 2) {
        k->temoins |= 1u << 17;
        return 0x1ffff;
    }
    const int n = __builtin_clz(z) - 16;
    const uint32_t d = z << n, i = (d - 0x7fc0) >> 7;
    const int32_t t = (int32_t)((0x40000 / (i + 0x100) + 1) / 2) - 0x101, u = (t < 0 ? 0 : t) + 0x101;
    const uint32_t e = (0x2000080 - d * (uint32_t)u) >> 8, f = (0x80 + e * (uint32_t)u) >> 8;
    const uint64_t q = ((uint64_t)(h << n) * f + 0x8000) >> 16;
    return q > 0x1ffff ? 0x1ffff : (uint32_t)q;
}

/* La haute définition, si elle est en marche */
static Grand *calcul_grand(const Console *c);
/* Le ciel et l'horizon suivent la vue : ils ne sont décalés que vers le haut ou le bas, le long de
 * leur propre axe. `m` : la matrice du moment. */
static bool g_ciel(const Console *c, const int32_t *m) {
    const double t[3] = { (int32_t)c->gc[G_PLACE], (int32_t)c->gc[G_PLACE + 1], (int32_t)c->gc[G_PLACE + 2] }, a[3] = { m[1], m[4], m[7] };
    const double x = t[1] * a[2] - t[2] * a[1], y = t[2] * a[0] - t[0] * a[2], z = t[0] * a[1] - t[1] * a[0];
    return x * x + y * y + z * z <= 1e-4 * (t[0] * t[0] + t[1] * t[1] + t[2] * t[2]) * (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]);
}

/* La vue est-elle élargie en 16/9 ? Ce qui est large de 4 n'occupe alors plus que 3. */
static bool calcul_large(const Console *c);

/* Les phares laissent-ils cet objet tel quel ? */
static bool calcul_hors(const Console *c, const int32_t *m);

/* Un point de plus est calculé : l'occasion de voir où sont les phares */
static void calcul_compter(const Console *c);

/* Place un point à l'écran ; le dernier donne aussi la part de brume */
static void g_projeter(Calcul *k, int lequel, bool dernier) {
    Console *c = k->c;
    int32_t m[9], v[3];
    int64_t s[4];
    g_matrice(c, 0, m);
    g_vecteur(c, lequel, v);
    for (int i = 1; i <= 3; i++) s[i] = g_ligne(k, i, (const int32_t *)c->gc + G_PLACE, m, v);
    g_ranger(k, 1, s[1]);
    g_ranger(k, 2, s[2]);
    /* Le témoin de la profondeur regarde toujours le nombre décalé */
    const int32_t m3 = (int32_t)(s[3] >> k->decale), fond = (int32_t)(s[3] >> 12);
    c->gd[G_MAC + 3] = (uint32_t)m3;
    g_borner(k, fond, -0x8000, 0x7fff, 22);
    c->gd[G_IR + 3] = (uint32_t)borner(m3, k->positif ? 0 : -0x8000, 0x7fff);
    for (int i = 0; i < 3; i++) c->gd[G_SZ + i] = c->gd[G_SZ + i + 1];
    c->gd[G_SZ + 3] = (uint32_t)g_borner(k, fond, 0, 0xffff, 18);
    const int64_t q = g_diviser(k, c->gc[G_H] & 0xffff, c->gd[G_SZ + 3]);
    const bool large = calcul_large(c);
    const int64_t cote = q * g_ir(c, 1);
    const int32_t x = g_borner(k, g_mac0(k, (large ? cote * 3 >> 2 : cote) + (int32_t)c->gc[G_OFX]) >> 16, -0x400, 0x3ff, 14);
    const int32_t y = g_borner(k, g_mac0(k, q * g_ir(c, 2) + (int32_t)c->gc[G_OFY]) >> 16, -0x400, 0x3ff, 13);
    c->gd[G_SXY] = c->gd[G_SXY + 1];
    c->gd[G_SXY + 1] = c->gd[G_SXY + 2];
    c->gd[G_SXY + 2] = ((uint32_t)x & 0xffff) | (uint32_t)y << 16;
    /* La même place, sans aucun arrondi ; trop près, la console ne calcule plus juste */
    Grand *g = calcul_grand(c);
    if (g) {
        const double p = s[3] > 0 ? (double)(c->gc[G_H] & 0xffff) / (double)s[3] : 0;
        grand_noter(g, c->gd[G_SXY + 2], (int32_t)c->gc[G_OFX] / 65536.0 + p * (double)s[1] * (large ? 0.75 : 1), (int32_t)c->gc[G_OFY] / 65536.0 + p * (double)s[2], (double)s[3], calcul_hors(c, m));
        calcul_compter(c);
    }
    if (dernier) c->gd[G_IR] = (uint32_t)g_borner(k, g_mac0(k, q * bas16(c->gc[G_DQA]) + (int32_t)c->gc[G_DQB]) >> 12, 0, 0x1000, 12);
}

/* La couleur obtenue entre dans la file */
static void g_couleur(Calcul *k) {
    Console *c = k->c;
    uint32_t v = c->gd[G_CODE] & 0xff000000;
    for (int i = 0; i < 3; i++) v |= (uint32_t)g_borner(k, (int32_t)c->gd[G_MAC + 1 + i] >> 4, 0, 255, 21 - i) << 8 * i;
    c->gd[G_RVB] = c->gd[G_RVB + 1];
    c->gd[G_RVB + 1] = c->gd[G_RVB + 2];
    c->gd[G_RVB + 2] = v;
}

/* Rapproche une couleur de celle du lointain, selon la part de brume */
static void g_brume(Calcul *k, const int64_t de[3]) {
    Console *c = k->c;
    for (int i = 1; i <= 3; i++) {
        g_ranger_ir(k, i, (int32_t)(g_somme(k, i, (int64_t)(int32_t)c->gc[G_LOIN + i - 1] * 4096 - de[i - 1]) >> k->decale), false);
        g_ranger(k, i, (int64_t)g_ir(c, i) * g_ir(c, 0) + de[i - 1]);
    }
}

/* La lumière reçue par une normale, puis la couleur de cette lumière. `teinte` : 0, telle quelle ;
 * 1, avec celle du point ; 2, avec la brume en plus. */
static void g_teindre(Calcul *k, int teinte) {
    Console *c = k->c;
    if (teinte) {
        int64_t t[3];
        for (int i = 0; i < 3; i++) t[i] = (int64_t)(c->gd[G_CODE] >> 8 * i & 255) * g_ir(c, i + 1) * 16;
        if (teinte == 2) g_brume(k, t);
        else for (int i = 0; i < 3; i++) g_ranger(k, i + 1, t[i]);
    }
    g_couleur(k);
}

static void g_eclairer(Calcul *k, int lequel, int teinte) {
    Console *c = k->c;
    int32_t m[9], v[3];
    if (lequel >= 0) {
        g_matrice(c, 1, m);
        g_vecteur(c, lequel, v);
        g_multiplier(k, NULL, m, v);
    }
    g_matrice(c, 2, m);
    g_vecteur(c, 3, v);
    g_multiplier(k, (const int32_t *)c->gc + G_FOND, m, v);
    g_teindre(k, teinte);
}

static void calculer(Console *c, uint32_t mot) {
    Calcul k_ = { c, 0, mot >> 19 & 1 ? 12 : 0, mot >> 10 & 1 }, *const k = &k_;
    uint32_t *const d = c->gd;
    int64_t t[3];
    switch (mot & 63) {
    case 0x01: g_projeter(k, 0, true); break;
    case 0x30: for (int i = 0; i < 3; i++) g_projeter(k, i, i == 2); break;
    case 0x06: {
        /* De quel côté tourne le triangle */
        const int64_t x0 = bas16(d[12]), y0 = haut16(d[12]), x1 = bas16(d[13]), y1 = haut16(d[13]), x2 = bas16(d[14]), y2 = haut16(d[14]);
        g_mac0(k, x0 * (y1 - y2) + x1 * (y2 - y0) + x2 * (y0 - y1));
        break;
    }
    case 0x2d: case 0x2e: {
        /* La profondeur moyenne de trois ou quatre points */
        const bool quatre = (mot & 63) == 0x2e;
        int64_t s = quatre ? d[G_SZ] & 0xffff : 0;
        for (int i = 1; i < 4; i++) s += d[G_SZ + i] & 0xffff;
        d[G_OTZ] = (uint32_t)g_borner(k, g_mac0(k, s * bas16(c->gc[quatre ? G_ZSF4 : G_ZSF3])) >> 12, 0, 0xffff, 18);
        break;
    }
    case 0x0c: {
        const int64_t a = bas16(c->gc[0]), b = bas16(c->gc[2]), e = bas16(c->gc[4]), x = g_ir(c, 1), y = g_ir(c, 2), z = g_ir(c, 3);
        g_ranger(k, 1, z * b - y * e);
        g_ranger(k, 2, x * e - z * a);
        g_ranger(k, 3, y * a - x * b);
        break;
    }
    case 0x28: for (int i = 1; i <= 3; i++) g_ranger(k, i, (int64_t)g_ir(c, i) * g_ir(c, i)); break;
    case 0x12: g_mvmva(k, mot); break;
    case 0x1e: g_eclairer(k, 0, 0); break;
    case 0x20: for (int i = 0; i < 3; i++) g_eclairer(k, i, 0); break;
    case 0x1b: g_eclairer(k, 0, 1); break;
    case 0x3f: for (int i = 0; i < 3; i++) g_eclairer(k, i, 1); break;
    case 0x13: g_eclairer(k, 0, 2); break;
    case 0x16: for (int i = 0; i < 3; i++) g_eclairer(k, i, 2); break;
    case 0x1c: g_eclairer(k, -1, 1); break;
    case 0x14: g_eclairer(k, -1, 2); break;
    case 0x29: g_teindre(k, 2); break;
    case 0x10: case 0x2a:
        for (int n = (mot & 63) == 0x2a ? 3 : 1; n; n--) {
            const uint32_t v = (mot & 63) == 0x2a ? d[G_RVB] : d[G_CODE];
            for (int i = 0; i < 3; i++) t[i] = (int64_t)(v >> 8 * i & 255) << 16;
            g_brume(k, t);
            g_couleur(k);
        }
        break;
    case 0x11:
        for (int i = 0; i < 3; i++) t[i] = (int64_t)g_ir(c, i + 1) * 4096;
        g_brume(k, t);
        g_couleur(k);
        break;
    case 0x3d: case 0x3e:
        for (int i = 1; i <= 3; i++) g_ranger(k, i, ((mot & 63) == 0x3e ? (int64_t)(int32_t)d[G_MAC + i] << k->decale : 0) + (int64_t)g_ir(c, i) * g_ir(c, 0));
        g_couleur(k);
        break;
    }
    /* Le dernier témoin résume les plus graves */
    c->gc[G_TEMOINS] = k->temoins | (k->temoins & 0x7f87e000 ? 1u << 31 : 0);
}
