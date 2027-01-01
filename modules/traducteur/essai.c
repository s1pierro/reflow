/* L'essai du traducteur : des calculs dont on connaît le résultat.
 *
 * Il se compile deux fois. Pour la PlayStation, puis traduit : c'est `essai.exe`. Et tel quel pour
 * la tablette : c'est `attendu.c`. Les deux doivent donner les mêmes nombres. Les derniers cas, en
 * assembleur, touchent à ce qu'un compilateur n'écrit jamais ; leur résultat vient des documents
 * sur le R3000A.
 *
 * Pour refaire `essai.exe` après un changement : `faire-essai.sh`, à côté. */
#include <stdint.h>

#define CAS \
    X(additions, "Additions qui débordent") \
    X(produits, "Produits sur 64 bits") \
    X(divisions, "Divisions") \
    X(decalages, "Décalages") \
    X(comparaisons, "Comparaisons, avec et sans signe") \
    X(boucles, "Boucles imbriquées") \
    X(crc, "Somme de contrôle par une table") \
    X(tri, "Tri de nombres de 16 bits") \
    X(textes, "Texte, octet par octet") \
    X(recursion, "Fonction qui s'appelle elle-même") \
    X(aiguillage, "Aiguillage par une table de sauts") \
    X(pointeurs, "Fonctions appelées par leur adresse") \
    X(decales, "Mots à cheval sur deux adresses") \
    X(rapide, "Mémoire rapide") \
    X(rotation, "Rotation 3D en virgule fixe") \
    X(hasard, "Mélange de 20 000 tours") \
    X(zero, "Diviser par zéro") \
    X(extreme, "Diviser le plus petit nombre par -1") \
    X(retard, "Lire un registre trop tôt") \
    X(creneau, "Instruction exécutée pendant un saut") \
    X(arrivee, "Sauter dans le créneau d'un autre saut") \
    X(lien, "Appel sous condition")

enum {
#define X(nom, titre) CAS_##nom,
    CAS
#undef X
    COMBIEN
};

#define SEUL __attribute__((noinline))
typedef uint32_t u32;
typedef int32_t s32;

static u32 graine;
static SEUL u32 tirer(void) {
    graine ^= graine << 13;
    graine ^= graine >> 17;
    return graine ^= graine << 5;
}
static SEUL u32 meler(u32 a, u32 b) { return (a << 5 | a >> 27) ^ (b * 0x9e3779b1u); }

static SEUL u32 additions(void) {
    u32 r = 0, a = 0x7ffffff0u;
    for (int i = 0; i < 40; i++) {
        a += 0x01234567u;
        r = meler(r, a - (u32)i);
    }
    return r;
}

static SEUL u32 produits(void) {
    u32 r = 0;
    graine = 1;
    for (int i = 0; i < 50; i++) {
        const u32 a = tirer(), b = tirer();
        const uint64_t u = (uint64_t)a * b;
        const int64_t s = (int64_t)(s32)a * (s32)b;
        r = meler(r, (u32)(u >> 32) ^ (u32)u);
        r = meler(r, (u32)((uint64_t)s >> 32) + (u32)s);
    }
    return r;
}

static SEUL u32 divisions(void) {
    u32 r = 0;
    graine = 2;
    for (int i = 0; i < 50; i++) {
        const u32 a = tirer(), b = (tirer() >> (i % 30)) | 1;
        r = meler(r, a / b);
        r = meler(r, a % b);
        const s32 c = (s32)a >> 1, d = (s32)(b >> 2) - 0x08000000;
        if (d) {
            r = meler(r, (u32)(c / d));
            r = meler(r, (u32)(c % d));
        }
    }
    return r;
}

static SEUL u32 decalages(void) {
    u32 r = 0x80000001u;
    for (u32 i = 0; i < 64; i++) {
        const u32 n = i & 31;
        r ^= (u32)((s32)r >> n) + (r >> n) + (r << n);
        r += (u32)((s32)r >> 7) ^ r >> 3;
    }
    return r;
}

static SEUL u32 comparaisons(void) {
    static const u32 v[] = { 0, 1, 0x7fffffffu, 0x80000000u, 0xffffffffu, 0xffff8000u, 32768, 5 };
    u32 r = 0;
    for (int i = 0; i < 8; i++) {
        for (int k = 0; k < 8; k++) {
            r = meler(r, (u32)(v[i] < v[k]) | (u32)((s32)v[i] < (s32)v[k]) << 1 | (u32)((s32)v[i] < -32768) << 2 | (u32)(v[i] < 0xffff8000u) << 3);
            if ((s32)v[i] <= 0) r++;
            if ((s32)v[k] > 0) r += 3;
            if ((s32)v[i] >= 0) r ^= 0x100;
        }
    }
    return r;
}

static SEUL u32 boucles(void) {
    u32 r = 0;
    for (u32 i = 2; i < 400; i++) {
        u32 d = 2;
        while (d * d <= i && i % d) d++;
        if (d * d > i) r += i;
    }
    return r;
}

static u32 table[256];
static SEUL u32 crc(void) {
    for (u32 i = 0; i < 256; i++) {
        u32 x = i;
        for (int k = 0; k < 8; k++) x = x & 1 ? x >> 1 ^ 0xedb88320u : x >> 1;
        table[i] = x;
    }
    u32 r = 0xffffffffu;
    for (const char *p = "123456789"; *p; p++) r = table[(r ^ (uint8_t)*p) & 255] ^ r >> 8;
    return ~r;
}

static int16_t nombres[64];
static SEUL u32 tri(void) {
    graine = 3;
    for (int i = 0; i < 64; i++) nombres[i] = (int16_t)tirer();
    for (int i = 1; i < 64; i++) {
        const int16_t x = nombres[i];
        int k = i;
        for (; k > 0 && nombres[k - 1] > x; k--) nombres[k] = nombres[k - 1];
        nombres[k] = x;
    }
    u32 r = 0;
    for (int i = 0; i < 64; i++) r = meler(r, (u32)nombres[i] + (uint16_t)nombres[63 - i]);
    return r;
}

static int8_t lettres[40];
static SEUL u32 textes(void) {
    const char *s = "Reflow traduit ce programme";
    int n = 0;
    for (; s[n]; n++) lettres[n] = (int8_t)(s[n] >= 'a' && s[n] <= 'z' ? s[n] - 32 : s[n] - 200);
    u32 r = (u32)n;
    for (int i = 0; i < n; i++) r = meler(r, (u32)lettres[i]);
    return r;
}

static SEUL u32 fibo(u32 n) { return n < 2 ? n : fibo(n - 1) + fibo(n - 2); }
static SEUL u32 recursion(void) { return fibo(17); }

static SEUL u32 choisir(u32 n, u32 r) {
    switch (n) {
    case 0: return r + 11;
    case 1: return r * 7;
    case 2: r ^= 0x55aa; /* et la suite */
    case 3: return r << 3 | r >> 29;
    case 4: return ~r;
    case 5: return meler(r, 5);
    case 6: return r - 0x1234567;
    case 9: return r ^ r >> 9;
    default: return r + n;
    }
}
static SEUL u32 aiguillage(void) {
    u32 r = 1;
    for (u32 i = 0; i < 60; i++) r = choisir(i % 12, r);
    return r;
}

static SEUL u32 plus(u32 a) { return a + 3; }
static SEUL u32 fois(u32 a) { return a * 5; }
static SEUL u32 moitie(u32 a) { return a >> 1 ^ 0x40000000u; }
static u32 (*volatile const QUOI[])(u32) = { plus, fois, moitie };
static SEUL u32 pointeurs(void) {
    u32 r = 9;
    for (int i = 0; i < 30; i++) r = QUOI[i % 3](r);
    return r;
}

typedef struct __attribute__((packed)) { uint8_t a; u32 b; uint16_t c; u32 d; } Serre;
static Serre serres[4];
static SEUL void ranger(Serre *s, u32 v) { s->a = (uint8_t)v; s->b = v * 3; s->c = (uint16_t)(v >> 5); s->d = ~v; }
static SEUL u32 decales(void) {
    graine = 4;
    for (int i = 0; i < 4; i++) ranger(&serres[i], tirer());
    u32 r = 0;
    for (int i = 0; i < 4; i++) r = meler(meler(r, serres[i].b + serres[i].a), serres[i].d ^ serres[i].c);
    return r;
}

#ifdef __mips__
#define RAPIDE ((volatile u32 *)0x1f800000)
#else
static volatile u32 RAPIDE[256];
#endif
static SEUL u32 rapide(void) {
    u32 r = 0;
    for (u32 i = 0; i < 256; i++) RAPIDE[i] = i * i + 7;
    for (u32 i = 0; i < 256; i++) r = meler(r, RAPIDE[255 - i]);
    return r;
}

static SEUL u32 rotation(void) {
    s32 x = 4096 * 9, y = -4096 * 4, z = 4096 * 2;
    for (int i = 0; i < 200; i++) {
        /* cosinus et sinus d'un petit angle, sur 12 bits */
        const s32 c = 4091, s = 201;
        const s32 a = (c * x - s * y) >> 12, b = (s * x + c * y) >> 12;
        x = a;
        y = (c * b - s * z) >> 12;
        z = (s * b + c * z) >> 12;
    }
    return meler(meler((u32)x, (u32)y), (u32)z);
}

static SEUL u32 hasard(void) {
    u32 r = 0;
    graine = 5;
    for (int i = 0; i < 20000; i++) {
        const u32 a = tirer();
        r = a & 64 ? meler(r, a) : r + (a >> (a & 15)) - (r ^ a) * 3;
    }
    return r;
}

/* ---- Ce qu'un compilateur n'écrit jamais ---- */
#ifdef __mips__
#define ASM(...) __asm__ volatile(".set push\n.set noreorder\n.set noat\n" __VA_ARGS__ "\n.set pop"
static SEUL u32 zero(void) {
    u32 a, b, c, d;
    ASM("li $8, 77\n div $0, $8, $0\n mflo %0\n mfhi %1\n nop\n nop\n li $8, -77\n div $0, $8, $0\n mflo %2\n nop\n nop\n divu $0, $8, $0\n mflo %3") : "=&r"(a), "=&r"(b), "=&r"(c), "=&r"(d) : : "$8", "hi", "lo");
    return meler(meler(a, b), meler(c, d));
}
static SEUL u32 extreme(void) {
    u32 a, b;
    ASM("lui $8, 0x8000\n li $9, -1\n div $0, $8, $9\n mflo %0\n mfhi %1") : "=&r"(a), "=&r"(b) : : "$8", "$9", "hi", "lo");
    return a + b;
}
static u32 mots[2] = { 1000, 2000 };
static SEUL u32 retard(void) {
    u32 a;
    /* L'addition voit encore l'ancienne valeur ; le saut aussi */
    ASM("li $8, 5\n lw $8, 0(%1)\n addiu %0, $8, 1\n sll %0, %0, 16\n addu %0, %0, $8\n"
        "li $9, 0\n lw $9, 4(%1)\n beq $9, $0, 1f\n nop\n addiu %0, %0, 64\n 1:") : "=&r"(a) : "r"(mots) : "$8", "$9", "memory");
    return a;
}
static SEUL u32 creneau(void) {
    u32 a;
    /* Le compteur baisse après le test, et une fois de plus à la sortie */
    ASM("li $8, 10\n li %0, 0\n 1: addiu %0, %0, 3\n bgtz $8, 1b\n addiu $8, $8, -1\n sll %0, %0, 8\n subu %0, %0, $8") : "=&r"(a) : : "$8");
    return a;
}
static SEUL u32 arrivee(void) {
    u32 a;
    ASM("li %0, 1\n li $8, 3\n b 2f\n nop\n 1: b 3f\n 2: sll %0, %0, 2\n addiu %0, %0, 1\n addiu $8, $8, -1\n bgtz $8, 2b\n nop\n b 1b\n nop\n 3:") : "=&r"(a) : : "$8");
    return a;
}
static SEUL u32 lien(void) {
    u32 a;
    ASM("move $10, $31\n li %0, 7\n li $8, -1\n bltzal $8, 1f\n addiu %0, %0, 1\n b 2f\n nop\n .globl doubler\n doubler:\n 1: jr $31\n sll %0, %0, 1\n 2: bgezal $8, 1b\n addiu %0, %0, 5\n move $31, $10") : "=&r"(a) : : "$8", "$10", "$31");
    return a;
}
#else
static u32 zero(void) { return meler(meler(0xffffffffu, 77), meler(1, 0xffffffffu)); }
static u32 extreme(void) { return 0x80000000u; }
static u32 retard(void) { return (6u << 16) + 1000; }
static u32 creneau(void) { return (33u << 8) + 1; }
static u32 arrivee(void) { return ((((1u << 2 | 1) << 2 | 1) << 2) + 1) << 2; }
static u32 lien(void) { return (7 + 1) * 2 + 5; }
#endif

static void essayer(u32 *r) {
#define X(nom, titre) r[CAS_##nom] = nom();
    CAS
#undef X
}

#ifdef __mips__
/* Le module lit les résultats là, et commence par compter les cas */
void __start(void) {
    u32 *const r = (u32 *)0x80100000;
    essayer(r + 1);
    r[0] = COMBIEN;
}
#endif
