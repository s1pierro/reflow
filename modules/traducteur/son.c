/* Le circuit de son de la console : vingt-quatre voix, leurs enveloppes, l'écho, et le son qui vient
 * du disque. Écrit par le Traducteur PS1 ; `console.c` l'inclut.
 *
 * Il calcule 44 100 trames par seconde, dans le fil du programme, à mesure que le temps passe : ce
 * que le programme règle prend donc effet à sa place. Le mixeur de Reflow en veut 48 000. */

#define SON_MEMOIRE 0x80000
#define SON_TRAMES 44100
/* Ce qu'on garde d'avance au mixeur, en trames : il couvre les moments où le programme calcule */
#define SON_AVANCE 2880
/* Au-delà, le mixeur ne prend plus rien : inutile d'insister */
#define SON_TROP 14400
#define SON_LOT 480
/* Le son du disque en attente, en trames ; une puissance de deux */
#define DISQUE_TRAMES 16384

enum { V_ETEINTE, V_ATTAQUE, V_DECLIN, V_TENUE, V_FIN };

/* Ce qui monte ou descend par pas : une enveloppe, ou un volume qui glisse */
typedef struct { int32_t niveau, attente; } Pente;

typedef struct {
    uint32_t phase, ou;
    /* Les trois derniers échantillons du bloc d'avant, puis ceux du bloc */
    int16_t bloc[31];
    int32_t vieux[2];
    uint32_t place;
    /* Le programme a choisi lui-même où la boucle reprend */
    bool reprise_a_lui, neuf;
    Pente enveloppe, gauche, droite;
    int32_t dernier;
} Voix;

typedef struct {
    uint8_t memoire[SON_MEMOIRE];
    /* Ses registres, de 1f801c00 à 1f801fff */
    uint16_t r[0x200];
    Voix voix[24];
    Pente gauche, droite;
    uint32_t finies, transfert, capture;
    bool alerte, signal;
    int32_t bruit, bruit_temps;
    /* L'écho : où il en est, et une trame sur deux */
    uint32_t echo;
    int32_t echo_entre[2], echo_sort[2], echo_avant[2];
    bool impair;
    /* Le son du disque, et le volume que lui donne le lecteur : gauche vers gauche, vers droite… */
    int16_t disque[DISQUE_TRAMES][2];
    uint32_t disque_ecrit, disque_lu, disque_part, disque_pas;
    bool disque_joue, muet;
    int32_t disque_vieux[2][2];
    uint8_t melange[4], melange_voulu[4];
    /* Vers le mixeur */
    uint32_t entree;
    double ici, part;
    float derniers[4][2];
    uint64_t trames, trous;
} Son;

static int32_t ecreter(int32_t v) { return v < -0x8000 ? -0x8000 : v > 0x7fff ? 0x7fff : v; }

/* Le registre à cette adresse, comptée depuis 1f801c00 */
#define RS(a) (s->r[(a) >> 1])
#define RVOIX(n, a) (s->r[((n) * 16 + (a)) >> 1])

/* La console adoucit entre quatre échantillons par une courbe en cloche. Celle-ci est calculée, et
 * non copiée de la sienne : très proche, sans être la même. */
static int16_t CLOCHE[256][4];
static void cloche(void) {
    double t[512];
    if (CLOCHE[0][1]) return;
    for (int n = 0; n < 512; n++) {
        const double k = 0.5 + n, pi = 3.14159265358979;
        t[511 - n] = sin(pi * k * 1.280 / 1024) * ((cos(pi * k * 2 / 1023) - 1) * 0.50 + (cos(pi * k * 4 / 1023) - 1) * 0.08 + 1) / k;
    }
    for (int p = 0; p < 256; p++) {
        const double c[4] = { t[255 - p], t[511 - p], t[256 + p], t[p] }, somme = c[0] + c[1] + c[2] + c[3];
        for (int k = 0; k < 4; k++) CLOCHE[p][k] = (int16_t)lrint(c[k] / somme * 32640);
    }
}

static void son_neuf(Son *s) {
    const uint32_t entree = s->entree;
    memset(s, 0, sizeof *s);
    s->entree = entree;
    s->bruit = 1;
    s->melange[0] = s->melange[2] = s->melange_voulu[0] = s->melange_voulu[2] = 0x80;
    cloche();
}

/* Le programme veut être prévenu quand on touche à cet endroit de la mémoire */
static void son_touche(Son *s, uint32_t de, uint32_t n) {
    const uint32_t a = (uint32_t)RS(0x1a4) * 8;
    if (RS(0x1aa) & 0x40 && !s->alerte && a >= de && a < de + n) s->alerte = s->signal = true;
}

/* ---- Les pentes ---- */
static void pente(Pente *p, bool courbe, bool descend, uint32_t rythme, int32_t pas) {
    if (p->attente > 0 && --p->attente > 0) return;
    int32_t attente = rythme > 11 ? 1 << (rythme - 11) : 1;
    pas = rythme < 11 ? pas * (1 << (11 - rythme)) : pas;
    if (courbe && descend) pas = (pas * p->niveau) >> 15;
    else if (courbe && p->niveau > 0x6000) {
        if (rythme < 10) pas >>= 2;
        else if (rythme > 10) attente *= 4;
        else {
            pas >>= 1;
            attente *= 2;
        }
    }
    p->attente = attente;
    p->niveau += pas;
    if (p->niveau < 0) p->niveau = 0;
    if (p->niveau > 0x7fff) p->niveau = 0x7fff;
}

static void enveloppe(Son *s, Voix *v, uint32_t n) {
    const uint32_t bas = RVOIX(n, 8), haut = RVOIX(n, 10);
    Pente *e = &v->enveloppe;
    switch (v->phase) {
    case V_ATTAQUE:
        pente(e, bas >> 15, false, bas >> 10 & 31, 7 - (int32_t)(bas >> 8 & 3));
        if (e->niveau >= 0x7fff) {
            v->phase = V_DECLIN;
            e->attente = 0;
        }
        break;
    case V_DECLIN:
        pente(e, true, true, bas >> 4 & 15, -8);
        if (e->niveau <= (int32_t)((bas & 15) + 1) * 0x800) {
            v->phase = V_TENUE;
            e->attente = 0;
        }
        break;
    case V_TENUE: {
        const int32_t k = (int32_t)(haut >> 6 & 3);
        const bool descend = haut >> 14 & 1;
        pente(e, haut >> 15, descend, haut >> 8 & 31, descend ? k - 8 : 7 - k);
        break;
    }
    case V_FIN:
        pente(e, haut >> 5 & 1, true, haut & 31, -8);
        if (!e->niveau) v->phase = V_ETEINTE;
        break;
    }
}

/* Un volume : fixe, ou qui glisse tout seul */
static int32_t volume(Pente *p, uint32_t r) {
    if (!(r & 0x8000)) return p->niveau = (int16_t)(r << 1);
    if (p->niveau < 0) p->niveau = 0;
    const int32_t k = (int32_t)(r & 3);
    const bool descend = r >> 13 & 1;
    pente(p, r >> 14 & 1, descend, r >> 2 & 31, descend ? k - 8 : 7 - k);
    return r & 0x1000 ? -p->niveau : p->niveau;
}

/* ---- Les voix ---- */
/* Déplie les échantillons d'un demi-octet : chacun part des deux d'avant */
static const int32_t GAIN1[5] = { 0, 60, 115, 98, 122 }, GAIN2[5] = { 0, 0, -52, -55, -60 };
static int16_t deplier(int32_t brut, uint32_t filtre, int32_t *vieux) {
    const int32_t x = ecreter(brut + ((vieux[0] * GAIN1[filtre] + vieux[1] * GAIN2[filtre] + 32) >> 6));
    vieux[1] = vieux[0];
    vieux[0] = x;
    return (int16_t)x;
}

static void voix_bloc(Son *s, Voix *v, uint32_t n) {
    const uint8_t *b = s->memoire + v->ou;
    son_touche(s, v->ou, 16);
    memmove(v->bloc, v->bloc + 28, 3 * sizeof *v->bloc);
    const uint32_t decalage = (b[0] & 15) > 12 ? 9 : b[0] & 15, filtre = (b[0] >> 4 & 7) > 4 ? 4 : b[0] >> 4 & 7;
    for (uint32_t k = 0; k < 28; k++) v->bloc[3 + k] = deplier((int16_t)((uint32_t)(b[2 + k / 2] >> (k & 1) * 4) << 12) >> decalage, filtre, v->vieux);
    if (b[1] & 4 && !v->reprise_a_lui) RVOIX(n, 14) = (uint16_t)(v->ou >> 3);
    if (b[1] & 1) {
        /* Le dernier bloc : la suite, ou le silence */
        v->ou = (uint32_t)RVOIX(n, 14) * 8 & (SON_MEMOIRE - 16);
        s->finies |= 1u << n;
        if (!(b[1] & 2) && !((RS(0x194) | (uint32_t)RS(0x196) << 16) >> n & 1)) {
            v->phase = V_ETEINTE;
            v->enveloppe = (Pente){ 0 };
        }
    } else v->ou = (v->ou + 16) & (SON_MEMOIRE - 16);
}

static void voix_allumer(Son *s, uint32_t lesquelles) {
    for (uint32_t n = 0; n < 24; n++) if (lesquelles >> n & 1) {
        Voix *v = &s->voix[n];
        const Pente g = v->gauche, d = v->droite;
        *v = (Voix){ .phase = V_ATTAQUE, .ou = (uint32_t)RVOIX(n, 6) * 8 & (SON_MEMOIRE - 16), .neuf = true, .gauche = g, .droite = d };
    }
    s->finies &= ~lesquelles;
}

static void voix_eteindre(Son *s, uint32_t lesquelles) {
    for (uint32_t n = 0; n < 24; n++) if (lesquelles >> n & 1 && s->voix[n].phase) {
        s->voix[n].phase = V_FIN;
        s->voix[n].enveloppe.attente = 0;
    }
}

static int32_t voix_trame(Son *s, Voix *v, uint32_t n, bool bruit, bool modulee) {
    if (v->neuf) {
        v->neuf = false;
        voix_bloc(s, v, n);
        if (!v->phase) return 0;
    }
    const uint32_t k = v->place >> 12;
    const int16_t *e = v->bloc + k, *c = CLOCHE[v->place >> 4 & 255];
    int32_t x = bruit ? (int16_t)s->bruit : (e[0] * c[0] + e[1] * c[1] + e[2] * c[2] + e[3] * c[3]) >> 15;
    x = (x * v->enveloppe.niveau) >> 15;
    enveloppe(s, v, n);
    int32_t pas = RVOIX(n, 4);
    if (modulee) pas = (((int16_t)pas * (s->voix[n - 1].dernier + 0x8000)) >> 15) & 0xffff;
    v->place += (uint32_t)(pas > 0x3fff ? 0x4000 : pas);
    if (v->place >= 28 << 12) {
        v->place -= 28 << 12;
        voix_bloc(s, v, n);
    }
    return x;
}

static void bruit_avancer(Son *s) {
    const uint32_t c = RS(0x1aa);
    s->bruit_temps -= (int32_t)(c >> 8 & 3) + 4;
    if (s->bruit_temps >= 0) return;
    const int32_t b = s->bruit;
    s->bruit = (b << 1 | (((b >> 15 ^ b >> 12 ^ b >> 11 ^ b >> 10) & 1) ^ 1)) & 0xffff;
    for (int i = 0; i < 2 && s->bruit_temps < 0; i++) s->bruit_temps += 0x20000 >> (c >> 10 & 15);
}

/* ---- L'écho ---- */
static uint8_t *echo_place(Son *s, uint32_t a) {
    const uint32_t base = (uint32_t)RS(0x1a2) * 8, taille = SON_MEMOIRE - base;
    return s->memoire + base + (s->echo - base + a) % taille;
}
static int32_t echo_lire(Son *s, uint32_t a) {
    int16_t v;
    memcpy(&v, echo_place(s, a), 2);
    return v;
}
static void echo_ecrire(Son *s, uint32_t a, int32_t v) {
    const int16_t x = (int16_t)ecreter(v);
    if (RS(0x1aa) & 0x80) memcpy(echo_place(s, a), &x, 2);
}

/* Ses registres, dans leur ordre : des distances, puis des gains, à partir de 1f801dc0 */
enum { DAPF1, DAPF2, VIIR, VCOMB1, VCOMB2, VCOMB3, VCOMB4, VWALL, VAPF1, VAPF2, MSAME, MCOMB1 = 12, MCOMB2 = 14, DSAME = 16, MDIFF = 18, MCOMB3 = 20, MCOMB4 = 22, DDIFF = 24, MAPF1 = 26, MAPF2 = 28, VIN = 30 };

/* Vingt-deux mille fois par seconde : des murs qui renvoient, puis deux filtres qui étalent */
static void echo_avancer(Son *s) {
    const uint16_t *r = &RS(0x1c0);
    const uint32_t base = (uint32_t)RS(0x1a2) * 8;
    if (s->echo < base) s->echo = base;
#define GAIN(x, g) ((int32_t)((int64_t)(x) * (int16_t)r[g] >> 15))
#define OU(q) ((uint32_t)r[q] * 8)
    for (uint32_t k = 0; k < 2; k++) {
        const int32_t entre = GAIN(s->echo_entre[k], VIN + k);
        for (int autre = 0; autre < 2; autre++) {
            /* Le même côté, puis l'autre */
            const uint32_t m = OU((autre ? MDIFF : MSAME) + k), d = OU(autre ? DDIFF + (k ^ 1) : DSAME + k);
            const int32_t avant = echo_lire(s, m + SON_MEMOIRE - base - 2);
            echo_ecrire(s, m, GAIN(ecreter(entre + GAIN(echo_lire(s, d), VWALL)) - avant, VIIR) + avant);
        }
        int32_t x = GAIN(echo_lire(s, OU(MCOMB1 + k)), VCOMB1) + GAIN(echo_lire(s, OU(MCOMB2 + k)), VCOMB2) + GAIN(echo_lire(s, OU(MCOMB3 + k)), VCOMB3) + GAIN(echo_lire(s, OU(MCOMB4 + k)), VCOMB4);
        for (uint32_t f = 0; f < 2; f++) {
            const uint32_t m = OU((f ? MAPF2 : MAPF1) + k);
            const int32_t loin = echo_lire(s, m + SON_MEMOIRE - base - OU(DAPF1 + f));
            x = ecreter(x - GAIN(loin, VAPF1 + f));
            echo_ecrire(s, m, x);
            x = ecreter(GAIN(x, VAPF1 + f) + loin);
        }
        s->echo_avant[k] = s->echo_sort[k];
        s->echo_sort[k] = (x * (int16_t)RS(0x184 + 2 * k)) >> 15;
    }
#undef GAIN
#undef OU
    s->echo += 2;
    if (s->echo >= SON_MEMOIRE) s->echo = base;
}

/* ---- Le son du disque ---- */
/* Un secteur de son : dix-huit groupes, de huit suites de vingt-huit échantillons sur un demi-octet,
 * ou de quatre sur un octet ; une suite sur deux pour chaque côté, ou une seule voix */
static void son_secteur(Son *s, const uint8_t *secteur) {
    const uint32_t sorte = secteur[19], voies = sorte & 1 ? 2 : 1, large = sorte >> 4 & 1, suites = large ? 4 : 8;
    s->disque_pas = (sorte >> 2 & 1 ? 18900u : 37800u) * 65536u / SON_TRAMES;
    for (uint32_t g = 0; g < 18; g++) {
        const uint8_t *b = secteur + 24 + g * 128;
        for (uint32_t u = 0; u < suites; u++) {
            const uint32_t h = b[4 + u], decalage = (h & 15) > 12 ? 9 : h & 15, cote = voies == 2 ? u & 1 : 0, debut = s->disque_ecrit + u / voies * 28;
            for (uint32_t k = 0; k < 28; k++) {
                const uint8_t o = b[16 + k * 4 + (large ? u : u / 2)];
                const int16_t x = deplier((int16_t)(large ? (uint32_t)o << 8 : (uint32_t)(o >> (u & 1) * 4) << 12) >> decalage, h >> 4 & 3, s->disque_vieux[cote]);
                int16_t *t = s->disque[(debut + k) % DISQUE_TRAMES];
                t[cote] = x;
                if (voies == 1) t[1] = x;
            }
        }
        s->disque_ecrit += suites / voies * 28;
    }
    /* Trop d'avance : le plus vieux se perd */
    if (s->disque_ecrit - s->disque_lu > DISQUE_TRAMES - 4096) s->disque_lu = s->disque_ecrit - DISQUE_TRAMES / 2;
}

static void disque_vider(Son *s) {
    s->disque_lu = s->disque_ecrit;
    s->disque_part = 0;
    s->disque_joue = false;
    memset(s->disque_vieux, 0, sizeof s->disque_vieux);
}

static void disque_trame(Son *s, int32_t *g, int32_t *d) {
    const uint32_t reste = s->disque_ecrit - s->disque_lu;
    /* Il attend un peu d'avance avant de commencer : les secteurs n'arrivent pas un par un */
    if (!s->disque_joue && reste < 4032) return;
    s->disque_joue = reste >= 3;
    if (!s->disque_joue) return;
    const int16_t *a = s->disque[s->disque_lu % DISQUE_TRAMES], *b = s->disque[(s->disque_lu + 1) % DISQUE_TRAMES];
    const int32_t p = (int32_t)(s->disque_part >> 2), x = a[0] + ((b[0] - a[0]) * p >> 14), y = a[1] + ((b[1] - a[1]) * p >> 14);
    s->disque_part += s->disque_pas;
    s->disque_lu += s->disque_part >> 16;
    s->disque_part &= 0xffff;
    if (s->muet) return;
    *g = ecreter((x * s->melange[0] + y * s->melange[3]) >> 7);
    *d = ecreter((y * s->melange[2] + x * s->melange[1]) >> 7);
}

/* ---- Une trame ---- */
static void son_capture(Son *s, uint32_t ou, int32_t v) {
    const int16_t x = (int16_t)v;
    son_touche(s, ou + s->capture, 2);
    memcpy(s->memoire + ou + s->capture, &x, 2);
}

static void son_trame(Son *s, float *sort) {
    const uint32_t c = RS(0x1aa), module = RS(0x190) | (uint32_t)RS(0x192) << 16, bruits = RS(0x194) | (uint32_t)RS(0x196) << 16, echos = RS(0x198) | (uint32_t)RS(0x19a) << 16;
    int32_t g = 0, d = 0, eg = 0, ed = 0, dg = 0, dd = 0;
    bruit_avancer(s);
    for (uint32_t n = 0; n < 24; n++) {
        Voix *v = &s->voix[n];
        v->dernier = 0;
        if (!v->phase) continue;
        const int32_t x = v->dernier = voix_trame(s, v, n, bruits >> n & 1, n && module >> n & 1);
        const int32_t a = (x * volume(&v->gauche, RVOIX(n, 0))) >> 15, b = (x * volume(&v->droite, RVOIX(n, 2))) >> 15;
        g += a;
        d += b;
        if (echos >> n & 1) {
            eg += a;
            ed += b;
        }
    }
    if (!(c & 0x4000)) g = d = eg = ed = 0;
    disque_trame(s, &dg, &dd);
    son_capture(s, 0, dg);
    son_capture(s, 0x400, dd);
    son_capture(s, 0x800, s->voix[1].dernier);
    son_capture(s, 0xc00, s->voix[3].dernier);
    s->capture = (s->capture + 2) & 0x3ff;
    if (c & 1) {
        dg = (dg * (int16_t)RS(0x1b0)) >> 15;
        dd = (dd * (int16_t)RS(0x1b2)) >> 15;
        g += dg;
        d += dd;
        if (c & 4) {
            eg += dg;
            ed += dd;
        }
    }
    /* L'écho va deux fois moins vite : la moyenne de deux trames entre, et la sortie se complète */
    s->impair = !s->impair;
    if (s->impair) {
        s->echo_entre[0] = ecreter(eg);
        s->echo_entre[1] = ecreter(ed);
        g += (s->echo_avant[0] + s->echo_sort[0]) >> 1;
        d += (s->echo_avant[1] + s->echo_sort[1]) >> 1;
    } else {
        s->echo_entre[0] = (s->echo_entre[0] + ecreter(eg)) >> 1;
        s->echo_entre[1] = (s->echo_entre[1] + ecreter(ed)) >> 1;
        g += s->echo_sort[0];
        d += s->echo_sort[1];
        echo_avancer(s);
    }
    const int32_t vg = volume(&s->gauche, RS(0x180)), vd = volume(&s->droite, RS(0x182));
    const bool allume = c & 0x8000;
    sort[0] = allume ? (float)((ecreter(g) * vg) >> 15) / 32768 : 0;
    sort[1] = allume ? (float)((ecreter(d) * vd) >> 15) / 32768 : 0;
    s->trames++;
}

/* Calcule ce qui s'est joué depuis la dernière fois, et le verse au mixeur */
static void son_avancer(Son *s, const ReflowNoyau *noyau, double ici, double au_moins) {
    if (!s->entree) return;
    if (!s->ici || ici - s->ici > 0.25) s->ici = ici - 1.0 / SON_TRAMES;
    if (ici - s->ici < au_moins) return;
    const ReflowSon *mixeur = reflow_son(noyau);
    const size_t reste = mixeur->reste(noyau, s->entree);
    float lot[SON_LOT][2];
    size_t n = 0;
    if (!reste) {
        /* La réserve est vide, au départ ou après un trou : un peu de silence la refait */
        memset(lot, 0, sizeof lot);
        for (int k = 0; k < SON_AVANCE / SON_LOT; k++) mixeur->verser(noyau, s->entree, lot[0], SON_LOT);
        s->trous++;
    }
    /* L'horloge du haut-parleur n'est pas tout à fait la nôtre : un pas un rien plus court ou plus
     * long tient la réserve à son niveau */
    const double ecart = fmax(-1, fmin(1, ((double)reste - SON_AVANCE) / SON_AVANCE)), pas = (double)SON_TRAMES / REFLOW_FREQUENCE * (1 + (reste ? ecart * 0.004 : 0));
    while (s->ici + 1.0 / SON_TRAMES <= ici) {
        memmove(s->derniers[0], s->derniers[1], 3 * sizeof s->derniers[0]);
        son_trame(s, s->derniers[3]);
        s->ici += 1.0 / SON_TRAMES;
        for (; s->part < 1; s->part += pas) {
            /* Une courbe qui passe par les deux trames du milieu */
            const float t = (float)s->part;
            for (int k = 0; k < 2; k++) {
                const float a = s->derniers[0][k], b = s->derniers[1][k], c = s->derniers[2][k], d = s->derniers[3][k];
                lot[n][k] = b + 0.5f * t * (c - a + t * (2 * a - 5 * b + 4 * c - d + t * (3 * (b - c) + d - a)));
            }
            if (++n == SON_LOT) {
                if (reste < SON_TROP) mixeur->verser(noyau, s->entree, lot[0], n);
                n = 0;
            }
        }
        s->part -= 1;
    }
    if (n && reste < SON_TROP) mixeur->verser(noyau, s->entree, lot[0], n);
}

/* ---- Ce que voit le programme ---- */
static void son_mot(Son *s, uint16_t v) {
    son_touche(s, s->transfert, 2);
    memcpy(s->memoire + s->transfert, &v, 2);
    s->transfert = (s->transfert + 2) & (SON_MEMOIRE - 2);
}

static uint16_t son_rendre(Son *s) {
    uint16_t v;
    son_touche(s, s->transfert, 2);
    memcpy(&v, s->memoire + s->transfert, 2);
    s->transfert = (s->transfert + 2) & (SON_MEMOIRE - 2);
    return v;
}

/* `a` : depuis 1f801c00, paire */
static uint16_t son_lire(Son *s, uint32_t a) {
    if (a < 0x180 && (a & 15) == 12) return (uint16_t)s->voix[a >> 4].enveloppe.niveau;
    if (a >= 0x200 && a < 0x260) return (uint16_t)(a & 2 ? s->voix[(a >> 2) & 31].droite : s->voix[(a >> 2) & 31].gauche).niveau;
    switch (a) {
    case 0x19c: return (uint16_t)s->finies;
    case 0x19e: return (uint16_t)(s->finies >> 16);
    case 0x1a8: return son_rendre(s);
    case 0x1ae: {
        const uint32_t c = RS(0x1aa), sens = c >> 4 & 3;
        return (uint16_t)((c & 0x3f) | (uint32_t)s->alerte << 6 | (c >> 5 & 1) << 7 | (uint32_t)(sens == 2) << 8 | (uint32_t)(sens == 3) << 9 | (uint32_t)(s->capture >= 0x200) << 11);
    }
    case 0x1b8: return (uint16_t)s->gauche.niveau;
    case 0x1ba: return (uint16_t)s->droite.niveau;
    default: return s->r[a >> 1 & 0x1ff];
    }
}

static void son_regler(Son *s, uint32_t a, uint16_t v) {
    s->r[a >> 1 & 0x1ff] = v;
    if (a < 0x180) {
        Voix *x = &s->voix[a >> 4];
        if ((a & 15) == 12) x->enveloppe.niveau = v & 0x7fff;
        if ((a & 15) == 14 && x->phase) x->reprise_a_lui = true;
        return;
    }
    switch (a) {
    case 0x188: voix_allumer(s, v); break;
    case 0x18a: voix_allumer(s, (uint32_t)(v & 0xff) << 16); break;
    case 0x18c: voix_eteindre(s, v); break;
    case 0x18e: voix_eteindre(s, (uint32_t)(v & 0xff) << 16); break;
    case 0x1a2: s->echo = (uint32_t)v * 8; break;
    case 0x1a6: s->transfert = (uint32_t)v * 8; break;
    case 0x1a8: son_mot(s, v); break;
    case 0x1aa:
        if (!(v & 0x40)) s->alerte = false;
        if (!(v & 0x8000)) for (int n = 0; n < 24; n++) {
            s->voix[n].phase = V_ETEINTE;
            s->voix[n].enveloppe.niveau = 0;
        }
        break;
    }
}
