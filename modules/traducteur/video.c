/* Le décodeur de vidéo de la console : des carrés de 16 × 16 points, comprimés un peu comme dans une
 * photo JPEG. Écrit par le Traducteur PS1. Il décode dès qu'il a tout reçu, et garde le résultat
 * jusqu'à ce que le programme le prenne. */

#define SORTIE (4u << 20)

typedef struct {
    uint32_t commande, reste, recus, reglage;
    /* Ce qui est entré, en moitiés de mots, et ce qui attend de sortir */
    uint16_t entree[0x20000];
    uint8_t sortie[SORTIE];
    uint32_t pris, faits;
    uint8_t quantites[128];
    int16_t echelle[64];
    uint64_t carres;
} Video;

static const uint8_t ZIGZAG[64] = {
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20, 13, 6, 7, 14, 21, 28,
    35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59, 52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63,
};

static int32_t borner(int32_t v, int32_t bas, int32_t haut) { return v < bas ? bas : v > haut ? haut : v; }
static int32_t signe10(uint32_t n) { return (int32_t)(n << 22) >> 22; }

/* Un bloc de 8 × 8. Rend où il finit, ou NULL s'il manque des données. */
static const uint16_t *video_bloc(const Video *v, const uint16_t *p, const uint16_t *fin, const uint8_t *q, int32_t *b) {
    int32_t a[64] = { 0 };
    while (p < fin && *p == 0xfe00) p++;
    if (p >= fin) return NULL;
    uint32_t n = *p++, k = 0;
    const int32_t force = n >> 10;
    int32_t x = signe10(n) * (force ? q[0] : 2);
    for (;;) {
        a[force ? ZIGZAG[k] : k] = borner(x, -0x400, 0x3ff);
        if (p >= fin) return NULL;
        n = *p++;
        k += (n >> 10) + 1;
        if (k > 63) break;
        x = force ? (signe10(n) * q[k] * force + 4) >> 3 : signe10(n) * 2;
    }
    /* Des fréquences aux points : les colonnes, puis les lignes */
    int32_t c[64];
    for (int passe = 0; passe < 2; passe++) {
        const int32_t *s = passe ? c : a;
        int32_t *d = passe ? b : c;
        for (int y = 0; y < 8; y++) for (int i = 0; i < 8; i++) {
            int32_t somme = 0;
            for (int z = 0; z < 8; z++) somme += s[y + z * 8] * (v->echelle[i + z * 8] >> 3);
            d[i + y * 8] = (somme + 0xfff) >> 13;
        }
    }
    return p;
}

static void video_decoder(Video *v) {
    const uint32_t genre = v->commande >> 27 & 3;
    const uint8_t inverse = v->commande & 1u << 26 ? 0 : 0x80;
    const uint16_t *p = v->entree, *const fin = p + v->recus;
    if (v->pris) {
        memmove(v->sortie, v->sortie + v->pris, v->faits - v->pris);
        v->faits -= v->pris;
        v->pris = 0;
    }
    int32_t b[6][64];
    if (genre < 2) {
        /* En gris : des blocs de 8 × 8, à 4 ou 8 bits par point */
        while (v->faits + 64 <= SORTIE && (p = video_bloc(v, p, fin, v->quantites, b[0]))) {
            for (int i = 0; i < 64; i++) {
                const uint8_t y = (uint8_t)borner(b[0][i], -128, 127) ^ inverse;
                if (genre) v->sortie[v->faits++] = y;
                else if (i & 1) v->sortie[v->faits++] |= y & 0xf0;
                else v->sortie[v->faits] = y >> 4;
            }
            v->carres++;
        }
        return;
    }
    while (v->faits + 768 <= SORTIE) {
        /* Le rouge, le bleu, puis quatre blocs de lumière */
        for (int k = 0; k < 6; k++) if (!(p = video_bloc(v, p, fin, k < 2 ? v->quantites + 64 : v->quantites, b[k]))) return;
        uint8_t *d = v->sortie + v->faits;
        for (int y = 0; y < 16; y++) for (int x = 0; x < 16; x++) {
            const int o = (y >> 1) * 8 + (x >> 1);
            const int32_t rouge = b[0][o], bleu = b[1][o], l = b[2 + (y >> 3) * 2 + (x >> 3)][(y & 7) * 8 + (x & 7)];
            /* En 65536es : 1,402 ; 0,3437 et 0,7143 ; 1,772 */
            const uint8_t r = (uint8_t)borner(l + (rouge * 91881 >> 16), -128, 127) ^ inverse;
            const uint8_t g = (uint8_t)borner(l + ((bleu * -22525 - rouge * 46812) >> 16), -128, 127) ^ inverse;
            const uint8_t u = (uint8_t)borner(l + (bleu * 116130 >> 16), -128, 127) ^ inverse;
            if (genre == 2) {
                *d++ = r;
                *d++ = g;
                *d++ = u;
            } else {
                const uint32_t m = r >> 3 | (uint32_t)(g >> 3) << 5 | (uint32_t)(u >> 3) << 10 | (v->commande >> 25 & 1) << 15;
                *d++ = (uint8_t)m;
                *d++ = (uint8_t)(m >> 8);
            }
        }
        v->faits = (uint32_t)(d - v->sortie);
        v->carres++;
    }
}

/* Un mot : une commande, ou la suite de celle en cours */
static void video_ecrire(Video *v, uint32_t x) {
    if (!v->reste) {
        v->commande = x;
        v->recus = 0;
        const uint32_t quoi = x >> 29;
        v->reste = quoi == 1 ? x & 0xffff : quoi == 2 ? (x & 1 ? 32 : 16) : quoi == 3 ? 32 : 0;
        return;
    }
    v->entree[v->recus++] = (uint16_t)x;
    v->entree[v->recus++] = (uint16_t)(x >> 16);
    if (--v->reste) return;
    switch (v->commande >> 29) {
    case 1: video_decoder(v); break;
    case 2: memcpy(v->quantites, v->entree, v->recus * 2); break;
    case 3: memcpy(v->echelle, v->entree, sizeof v->echelle); break;
    }
}

static void video_regler(Video *v, uint32_t x) {
    if (x >> 31) v->reste = v->recus = v->pris = v->faits = v->commande = 0;
    v->reglage = x;
}

static uint32_t video_reste(const Video *v) { return (v->faits - v->pris) / 4; }

static uint32_t video_lire(Video *v) {
    uint32_t x = 0;
    if (!video_reste(v)) return 0;
    memcpy(&x, v->sortie + v->pris, 4);
    v->pris += 4;
    return x;
}

static uint32_t video_etat(const Video *v) {
    const bool pret = video_reste(v) > 0;
    return (pret ? 0 : 1u << 31) | (v->reste ? 1u << 29 : 0) | (v->reglage >> 30 & 1) << 28 | (v->reglage >> 29 & 1 && pret ? 1u << 27 : 0) | (v->commande >> 25 & 15) << 23 | 4u << 16 | ((v->reste - 1) & 0xffff);
}
