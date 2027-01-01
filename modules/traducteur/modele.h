/* Ce que partagent les morceaux de code traduits et le module qui les fait tourner : l'état de la
 * console, et le sens de chaque instruction. Écrit par le Traducteur PS1. */
#ifndef COMMUN_H
#define COMMUN_H
#include "contrat.h"
#pragma clang diagnostic ignored "-Wunused-label"
#pragma clang diagnostic ignored "-Wunused-variable"
#pragma clang diagnostic ignored "-Wunused-function"

/* Les registres, par leur nom */
enum { zero, at, v0, v1, a0, a1, a2, a3, t0, t1, t2, t3, t4, t5, t6, t7, s0, s1, s2, s3, s4, s5, s6, s7, t8, t9, k0, k1, gp, sp, fp, ra };

typedef struct Console Console;
typedef void (*Fonction)(Console *c);

struct Console {
    uint32_t r[32], hi, lo;
    /* Les registres du système, puis du GTE : ses données et ses réglages */
    uint32_t cop0[32], gd[32], gc[32];
    /* 2 Mo, et un peu plus : une lecture à cheval sur la fin ne déborde pas */
    uint8_t *memoire;
    uint8_t rapide[1024 + 8];
    /* La fonction traduite qui commence à chaque adresse, ou NULL */
    Fonction *fonctions;
    /* Combien de retours en arrière avant d'appeler `pause` : rien ne tourne sans fin */
    int64_t tours;
    void (*pause)(Console *c);
    /* Une adresse sans fonction traduite : le système de la console, ou un oubli */
    void (*inconnue)(Console *c, uint32_t adresse);
    /* Un chemin que la traduction n'a pas */
    void (*perdu)(Console *c, uint32_t de, uint32_t vers);
    void (*systeme)(Console *c);
    void (*rupture)(Console *c, uint32_t ou, uint32_t code);
    /* Les circuits de la console ; `n` octets */
    uint32_t (*lire_circuit)(Console *c, uint32_t adresse, int n);
    void (*ecrire_circuit)(Console *c, uint32_t adresse, uint32_t v, int n);
    void (*gte)(Console *c, uint32_t mot);
    void *hote;
};

static inline void appeler(Console *c, uint32_t a) {
    const uint32_t p = a & 0x1fffffff;
    const Fonction f = p < 0x200000 ? c->fonctions[p >> 2] : NULL;
    if (f) f(c);
    else c->inconnue(c, a);
}

/* ---- La mémoire : la même à 00000000, 80000000 et a0000000 ---- */
static inline uint8_t *place(Console *c, uint32_t a) {
    const uint32_t p = a & 0x1fffffff;
    if (p < 0x800000) return c->memoire + (p & 0x1fffff);
    if (p >= 0x1f800000 && p < 0x1f800400) return c->rapide + (p & 0x3ff);
    return NULL;
}
#define LIRE(nom, type) \
    static inline type nom(Console *c, uint32_t a) { \
        const uint8_t *p = place(c, a); \
        type v; \
        if (!p) return (type)c->lire_circuit(c, a, sizeof v); \
        memcpy(&v, p, sizeof v); \
        return v; \
    }
#define ECRIRE(nom, type) \
    static inline void nom(Console *c, uint32_t a, uint32_t x) { \
        uint8_t *p = place(c, a); \
        const type v = (type)x; \
        if (!p) c->ecrire_circuit(c, a, v, sizeof v); \
        else memcpy(p, &v, sizeof v); \
    }
LIRE(lire8, uint8_t)
LIRE(lire16, uint16_t)
LIRE(lire32, uint32_t)
ECRIRE(ecrire8, uint8_t)
ECRIRE(ecrire16, uint16_t)
ECRIRE(ecrire32, uint32_t)

/* Un mot à cheval sur deux adresses se lit et s'écrit en deux fois */
static inline uint32_t lwl(Console *c, uint32_t a, uint32_t v) {
    const uint32_t d = (a & 3) * 8;
    return (v & 0x00ffffffu >> d) | lire32(c, a & ~3u) << (24 - d);
}
static inline uint32_t lwr(Console *c, uint32_t a, uint32_t v) {
    const uint32_t d = (a & 3) * 8;
    return (v & ~(0xffffffffu >> d)) | lire32(c, a & ~3u) >> d;
}
static inline void swl(Console *c, uint32_t a, uint32_t v) {
    const uint32_t d = (a & 3) * 8;
    ecrire32(c, a & ~3u, (lire32(c, a & ~3u) & 0xffffff00u << d) | v >> (24 - d));
}
static inline void swr(Console *c, uint32_t a, uint32_t v) {
    const uint32_t d = (a & 3) * 8;
    ecrire32(c, a & ~3u, (lire32(c, a & ~3u) & ((1u << d) - 1)) | v << d);
}

/* ---- Calculer ---- */
static inline uint32_t sra(uint32_t v, uint32_t n) { return (uint32_t)((int32_t)v >> n); }
static inline uint32_t slt(uint32_t a, uint32_t b) { return (int32_t)a < (int32_t)b; }

/* Une instruction que le programme réécrit en marche se relit à chaque passage. `mot` : ce qu'elle
   était. Son nombre a pu changer, mais pas ce qu'elle fait. */
static inline uint32_t nombre_relu(Console *c, uint32_t a, uint32_t mot) {
    const uint32_t m = lire32(c, a);
    if ((m ^ mot) >> 16) c->perdu(c, a, a);
    return m & 0xffff;
}
/* Un saut garde sa destination et ce qu'il compare ; son test a pu changer */
static inline int test_relu(Console *c, uint32_t a, uint32_t mot, uint32_t s, uint32_t t) {
    const uint32_t m = lire32(c, a), rt = m >> 16 & 31;
    if (!m) return 0;
    if (!((m ^ mot) & 0x03e0ffffu)) {
        switch (m >> 26) {
        case 1: if (rt < 2) return rt ? (int32_t)s >= 0 : (int32_t)s < 0; break;
        case 4: if (rt == (mot >> 16 & 31)) return s == t; break;
        case 5: if (rt == (mot >> 16 & 31)) return s != t; break;
        case 6: return (int32_t)s <= 0;
        case 7: return (int32_t)s > 0;
        }
    }
    c->perdu(c, a, a);
    return 0;
}
static inline void mult(Console *c, uint32_t a, uint32_t b) {
    const uint64_t x = (uint64_t)((int64_t)(int32_t)a * (int32_t)b);
    c->lo = (uint32_t)x;
    c->hi = (uint32_t)(x >> 32);
}
static inline void multu(Console *c, uint32_t a, uint32_t b) {
    const uint64_t x = (uint64_t)a * b;
    c->lo = (uint32_t)x;
    c->hi = (uint32_t)(x >> 32);
}
/* Diviser par zéro n'arrête pas ce processeur : il rend des nombres convenus */
static inline void divs(Console *c, uint32_t a, uint32_t b) {
    if (b == 0) {
        c->lo = (int32_t)a < 0 ? 1 : 0xffffffffu;
        c->hi = a;
    } else if (a == 0x80000000u && b == 0xffffffffu) {
        c->lo = a;
        c->hi = 0;
    } else {
        c->lo = (uint32_t)((int32_t)a / (int32_t)b);
        c->hi = (uint32_t)((int32_t)a % (int32_t)b);
    }
}
static inline void divu(Console *c, uint32_t a, uint32_t b) {
    c->lo = b ? a / b : 0xffffffffu;
    c->hi = b ? a % b : a;
}
/* Le retour d'une interruption */
static inline void rfe(Console *c) { c->cop0[12] = (c->cop0[12] & ~0xfu) | (c->cop0[12] >> 2 & 0xf); }

/* ---- Les registres du GTE, dont certains se transforment au passage ---- */
static inline uint32_t gte_5bits(uint32_t v) {
    const int32_t x = (int32_t)v >> 7;
    return (uint32_t)(x < 0 ? 0 : x > 31 ? 31 : x);
}
static inline uint32_t gte_lire(Console *c, int n) {
    switch (n) {
    case 1: case 3: case 5: case 8: case 9: case 10: case 11: return (uint32_t)(int32_t)(int16_t)c->gd[n];
    case 7: case 16: case 17: case 18: case 19: return c->gd[n] & 0xffff;
    case 15: return c->gd[14];
    case 28: case 29: return gte_5bits(gte_lire(c, 9)) | gte_5bits(gte_lire(c, 10)) << 5 | gte_5bits(gte_lire(c, 11)) << 10;
    default: return c->gd[n];
    }
}
static inline void gte_ecrire(Console *c, int n, uint32_t v) {
    switch (n) {
    case 15:
        c->gd[12] = c->gd[13];
        c->gd[13] = c->gd[14];
        c->gd[14] = v;
        break;
    case 28:
        c->gd[9] = (v & 31) << 7;
        c->gd[10] = (v >> 5 & 31) << 7;
        c->gd[11] = (v >> 10 & 31) << 7;
        break;
    case 30: {
        const uint32_t x = (int32_t)v < 0 ? ~v : v;
        c->gd[30] = v;
        c->gd[31] = x ? (uint32_t)__builtin_clz(x) : 32;
        break;
    }
    case 29: case 31: break;
    default: c->gd[n] = v;
    }
}
static inline uint32_t gte_reglage(Console *c, int n) {
    switch (n) {
    case 4: case 12: case 20: case 26: case 27: case 29: case 30: return (uint32_t)(int32_t)(int16_t)c->gc[n];
    default: return c->gc[n];
    }
}

/* ---- Une pièce de code traduit ---- */
typedef struct {
    uint32_t adresse;
    Fonction f;
} Traduite;
typedef struct {
    const Traduite *fonctions;
    uint32_t combien;
} Code;

/* La pièce `attendu`, pour l'essai : les mêmes calculs, faits par la tablette */
typedef struct {
    int combien;
    const char *const *titres;
    void (*calculer)(uint32_t *r);
} Attendu;
#endif
