/* La carte mémoire de la fente 1. La fente 2 est vide. Écrit par le Traducteur PS1.
 *
 * C'est une image brute de 128 Ko, `donnees/carte1.mcr` : la forme que lisent aussi les émulateurs.
 * Elle naît formatée, et son fichier à la première écriture. Traduire encore le jeu n'y touche pas.
 *
 * Seize blocs de 64 secteurs de 128 octets. Le bloc 0 est le répertoire : ses secteurs 1 à 15
 * décrivent chacun un bloc (état, taille du fichier, bloc suivant, nom). */
#include <errno.h>
#include <fcntl.h>
#include <string.h>
#include <unistd.h>
#include "commun.h"

#define CARTE 0x20000
#define BLOC 0x2000
#define SECTEUR 128
#define OUVERTS 8
/* Les numéros des fichiers ouverts : 0 et 1 sont au texte */
#define PREMIER_OUVERT 2

/* Ce que le système annonce : fini, raté, ou personne */
enum { CARTE_BIEN = 4, CARTE_RATE = 0x8000, CARTE_ABSENTE = 0x100 };

typedef struct {
    uint8_t octets[CARTE];
    bool la;
    int fichier;
    const char *chemin;
    /* Le bloc où commence chaque fichier ouvert, ou 0 ; où l'on en est, et comment */
    struct { uint32_t bloc, ou, mode; } ouverts[OUVERTS];
    /* La recherche en cours : le nom voulu, et le prochain bloc à regarder */
    char voulu[24];
    uint32_t suivant;
    /* Les réponses attendues : des fichiers, et des secteurs. Elles arrivent plus tard. */
    uint32_t reponses[2];
    bool panne;
} Carte;

static uint32_t carte_u32(const uint8_t *p) { return (uint32_t)p[0] | (uint32_t)p[1] << 8 | (uint32_t)p[2] << 16 | (uint32_t)p[3] << 24; }
static void carte_poser32(uint8_t *p, uint32_t v) { for (int i = 0; i < 4; i++) p[i] = (uint8_t)(v >> 8 * i); }
static uint8_t *fiche(Carte *k, uint32_t bloc) { return k->octets + bloc * SECTEUR; }
static bool bloc_libre(Carte *k, uint32_t bloc) { return (fiche(k, bloc)[0] & 0xf0) == 0xa0; }
/* Le bloc qui suit dans le fichier, ou 0 */
static uint32_t bloc_suivant(Carte *k, uint32_t bloc) {
    const uint32_t n = (uint32_t)fiche(k, bloc)[8] | (uint32_t)fiche(k, bloc)[9] << 8;
    return n < 15 ? n + 1 : 0;
}

/* La somme de contrôle d'un secteur du répertoire */
static void carte_signer(uint8_t *s) {
    s[127] = 0;
    for (int i = 0; i < 127; i++) s[127] ^= s[i];
}

static void carte_formater(Carte *k) {
    memset(k->octets, 0, sizeof k->octets);
    for (uint32_t i = 0; i < 64; i++) {
        uint8_t *s = k->octets + i * SECTEUR;
        if (i == 0 || i == 63) memcpy(s, "MC", 2);
        else if (i < 16) s[0] = 0xa0, s[8] = s[9] = 0xff;
        else if (i < 36) memset(s, 0xff, 4), s[8] = s[9] = 0xff;
        carte_signer(s);
    }
}

/* Range sur la tablette ce qui vient de changer */
static bool carte_ranger(Carte *k, uint32_t ou, uint32_t taille) {
    if (k->fichier < 0) {
        k->fichier = open(k->chemin, O_RDWR | O_CREAT | O_EXCL | O_CLOEXEC, 0660);
        ou = 0;
        taille = CARTE;
    }
    const bool bien = k->fichier >= 0 && pwrite(k->fichier, k->octets + ou, taille, ou) == (ssize_t)taille;
    if (!bien) k->panne = true;
    return bien;
}

static void carte_fermer(Carte *k) {
    if (k->fichier >= 0) close(k->fichier);
    k->fichier = -1;
}

/* Prépare la carte pour un lancement. Rend ce qui ne va pas, ou NULL : un fichier qui n'est pas une
 * carte reste tel quel, et la fente paraît vide. */
static const char *carte_mettre(Carte *k, const char *chemin) {
    carte_fermer(k);
    memset(k->ouverts, 0, sizeof k->ouverts);
    memset(k->reponses, 0, sizeof k->reponses);
    k->suivant = 16;
    k->panne = k->la = false;
    k->chemin = chemin;
    k->fichier = open(chemin, O_RDWR | O_CLOEXEC);
    if (k->fichier < 0) {
        if (errno != ENOENT) return "La carte mémoire ne s'ouvre pas.";
        carte_formater(k);
    } else if (lseek(k->fichier, 0, SEEK_END) != CARTE || pread(k->fichier, k->octets, CARTE, 0) != CARTE || memcmp(k->octets, "MC", 2)) {
        carte_fermer(k);
        return "Le fichier carte1.mcr n'est pas une carte mémoire de 128 Ko.";
    }
    k->la = true;
    return NULL;
}

/* « bu00:NOM » : rend vrai pour la fente 1, et garde le nom */
static bool carte_nom(Console *c, uint32_t a, char nom[24]) {
    char t[32] = { 0 };
    for (uint32_t i = 0; i < 31 && (t[i] = (char)lire8(c, a + i)); i++) {}
    const char *fin = strchr(t, ':');
    if (strncmp(t, "bu0", 3) || !fin) return false;
    snprintf(nom, 24, "%.20s", fin + 1);
    return true;
}

/* « ? » vaut une lettre, « * » tout le reste */
static bool convient(const char *voulu, const uint8_t *nom) {
    for (int i = 0; i < 20; i++) {
        if (voulu[i] == '*') return true;
        if (voulu[i] != '?' && (uint8_t)voulu[i] != nom[i]) return false;
        if (!nom[i]) return !voulu[i];
    }
    return true;
}

static uint32_t carte_chercher(Carte *k, const char *voulu, uint32_t bloc) {
    for (; bloc < 16; bloc++) if (fiche(k, bloc)[0] == 0x51 && convient(voulu, fiche(k, bloc) + 10)) return bloc;
    return 0;
}

static uint32_t carte_creer(Carte *k, const char *nom, uint32_t blocs) {
    uint32_t libres[15], n = 0;
    for (uint32_t b = 1; b < 16 && n < blocs; b++) if (bloc_libre(k, b)) libres[n++] = b;
    if (!blocs || n < blocs || !nom[0]) return 0;
    for (uint32_t i = 0; i < n; i++) {
        uint8_t *s = fiche(k, libres[i]);
        memset(s, 0, SECTEUR);
        s[0] = i == 0 ? 0x51 : i + 1 < n ? 0x52 : 0x53;
        if (i == 0) {
            carte_poser32(s + 4, n * BLOC);
            memcpy(s + 10, nom, strlen(nom));
        }
        const uint32_t suite = i + 1 < n ? libres[i + 1] - 1 : 0xffff;
        s[8] = (uint8_t)suite;
        s[9] = (uint8_t)(suite >> 8);
        carte_signer(s);
    }
    return carte_ranger(k, 0, BLOC) ? libres[0] : 0;
}

/* Ouvre un fichier, ou le crée : son numéro, ou -1 */
static uint32_t carte_ouvrir(Carte *k, Console *c, uint32_t a, uint32_t mode) {
    char nom[24];
    if (!k->la || !carte_nom(c, a, nom)) return 0xffffffffu;
    for (uint32_t i = 0; i < OUVERTS; i++) if (!k->ouverts[i].bloc) {
        uint32_t b = carte_chercher(k, nom, 1);
        if (mode & 0x200) b = b ? 0 : carte_creer(k, nom, mode >> 16);
        if (!b) return 0xffffffffu;
        k->ouverts[i].bloc = b;
        k->ouverts[i].ou = 0;
        k->ouverts[i].mode = mode;
        return PREMIER_OUVERT + i;
    }
    return 0xffffffffu;
}

static bool carte_ouvert(Carte *k, uint32_t n) { return n - PREMIER_OUVERT < OUVERTS && k->ouverts[n - PREMIER_OUVERT].bloc; }

static uint32_t carte_placer(Carte *k, uint32_t n, uint32_t ou, uint32_t depuis) {
    if (!carte_ouvert(k, n)) return 0xffffffffu;
    uint32_t *o = &k->ouverts[n - PREMIER_OUVERT].ou;
    return *o = depuis == 1 ? *o + ou : ou;
}

/* Lit ou écrit un fichier. Ouvert « sans attendre », il rend 0 et la réponse arrive plus tard. */
static uint32_t carte_passer(Carte *k, Console *c, uint32_t n, uint32_t a, uint32_t taille, bool ecrit) {
    if (!carte_ouvert(k, n)) return 0xffffffffu;
    uint32_t b = k->ouverts[n - PREMIER_OUVERT].bloc, *o = &k->ouverts[n - PREMIER_OUVERT].ou;
    const uint32_t total = carte_u32(fiche(k, b) + 4);
    bool bien = !(taille % SECTEUR) && !(*o % SECTEUR) && *o <= total && taille <= total - *o;
    for (uint32_t i = *o / BLOC; bien && i; i--) bien = (b = bloc_suivant(k, b));
    for (uint32_t fait = 0; bien && fait < taille;) {
        const uint32_t dedans = (*o + fait) % BLOC, pas = taille - fait < BLOC - dedans ? taille - fait : BLOC - dedans;
        uint8_t *p = k->octets + b * BLOC + dedans;
        for (uint32_t i = 0; i < pas; i++) {
            if (ecrit) p[i] = (uint8_t)lire8(c, a + fait + i);
            else ecrire8(c, a + fait + i, p[i]);
        }
        if (ecrit) bien = carte_ranger(k, b * BLOC + dedans, pas);
        fait += pas;
        if (fait < taille) bien = bien && (b = bloc_suivant(k, b));
    }
    if (bien) *o += taille;
    if (k->ouverts[n - PREMIER_OUVERT].mode & 0x8000) {
        k->reponses[0] = bien ? CARTE_BIEN : CARTE_RATE;
        return 0;
    }
    return bien ? taille : 0xffffffffu;
}

static uint32_t carte_lacher(Carte *k, uint32_t n) {
    if (!carte_ouvert(k, n)) return 0xffffffffu;
    k->ouverts[n - PREMIER_OUVERT].bloc = 0;
    return n;
}

/* Le fichier suivant de la recherche, décrit en `a` : rend `a`, ou 0 */
static uint32_t carte_suivant(Carte *k, Console *c, uint32_t a) {
    const uint32_t b = k->la ? carte_chercher(k, k->voulu, k->suivant) : 0;
    k->suivant = b ? b + 1 : 16;
    if (!b) return 0;
    const uint8_t *s = fiche(k, b);
    for (uint32_t i = 0; i < 20; i++) ecrire8(c, a + i, s[10 + i]);
    ecrire32(c, a + 20, s[0] & 0xf0);
    ecrire32(c, a + 24, carte_u32(s + 4));
    ecrire32(c, a + 32, b * 64);
    return a;
}

static uint32_t carte_premier(Carte *k, Console *c, uint32_t nom, uint32_t a) {
    k->suivant = carte_nom(c, nom, k->voulu) ? 1 : 16;
    return carte_suivant(k, c, a);
}

static uint32_t carte_effacer(Carte *k, Console *c, uint32_t a) {
    char nom[24];
    uint32_t b = k->la && carte_nom(c, a, nom) ? carte_chercher(k, nom, 1) : 0;
    if (!b) return 0;
    for (uint32_t n = 0; b && n < 15; n++) {
        uint8_t *s = fiche(k, b);
        b = bloc_suivant(k, b);
        s[0] = (uint8_t)(0xa0 | (s[0] & 15));
        carte_signer(s);
    }
    return carte_ranger(k, 0, BLOC);
}

static uint32_t carte_refaire(Carte *k, Console *c, uint32_t a) {
    char nom[24];
    if (!k->la || !carte_nom(c, a, nom)) return 0;
    carte_formater(k);
    return carte_ranger(k, 0, CARTE);
}

/* Un secteur, sans passer par les fichiers. Sans adresse, l'écriture ne sert qu'à reconnaître la
 * carte : elle ne change rien. */
static void carte_secteur(Carte *k, Console *c, uint32_t fente, uint32_t n, uint32_t a, bool ecrit) {
    bool bien = n < CARTE / SECTEUR;
    if (k->la && fente < 16 && bien && a) {
        uint8_t *p = k->octets + n * SECTEUR;
        for (uint32_t i = 0; i < SECTEUR; i++) {
            if (ecrit) p[i] = (uint8_t)lire8(c, a + i);
            else ecrire8(c, a + i, p[i]);
        }
        if (ecrit) bien = carte_ranger(k, n * SECTEUR, SECTEUR);
    }
    k->reponses[1] = !k->la || fente >= 16 ? CARTE_ABSENTE : bien ? CARTE_BIEN : CARTE_RATE;
}

/* Y a-t-il une carte ? */
static void carte_demander(Carte *k, uint32_t fente) { k->reponses[0] = k->la && fente < 16 ? CARTE_BIEN : CARTE_ABSENTE; }
