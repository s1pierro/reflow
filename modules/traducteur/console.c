/* Ce que le code traduit demande à la console, et ce qu'on lui répond. Écrit par le Traducteur PS1,
 * qui le remplace à chaque traduction ; `module.c` l'inclut.
 *
 * Le programme tourne dans un fil, et chaque demande est notée : la
 * première fois qu'elle vient d'un endroit, et trois fois encore, dans `donnees/journal.txt` ;
 * toutes, dans un compte. Une demande « sans effet » a reçu une réponse plausible, mais rien n'a
 * été fait. */
#include <pthread.h>
#include <setjmp.h>
#include <stdarg.h>
#include <stdatomic.h>
#include <stdio.h>
#include <time.h>
#include "son.c"
#include "lecteur.c"
#include "video.c"
#include "image.c"
#include "calcul.c"
#include "manettes.c"
#include "cartes.c"

#define MEMOIRE 0x200000
/* Retours en arrière entre deux regards à l'horloge : c'est là qu'arrivent les interruptions */
#define TOURS 2000
/* En secondes : sans rien de neuf */
#define PATIENCE 5.0
#define VUES 32768
#define DEMANDES 160
#define LIGNES 4000
#define DERNIERES 60
#define EVENEMENTS 32
/* Une place libre, dans la mémoire du système */
#define PERIPHERIQUES 0x80001000u

enum { SYSTEME_ = 1, SERVICE, LECTURE, ECRITURE, CALCUL, COMMANDE, TRANSFERT, MORCEAU, DESSIN };

/* Les signaux d'interruption, par leur bit */
enum { S_IMAGE = 1, S_DISQUE = 4, S_TRANSFERT = 8, S_SON = 0x200 };

typedef struct {
    uint32_t genre, quoi;
    uint64_t fois;
    bool sans_effet;
} Demande;

typedef struct {
    bool pris, permis, arrive;
    uint32_t classe, genre, mode, fonction;
} Evenement;

typedef struct {
    const ReflowNoyau *noyau;
    Console *c;
    jmp_buf sortie;
    pthread_t fil;
    bool lance;
    atomic_bool arret, tourne;
    double debut, neuf, reveil;
    /* Les registres des circuits, tels qu'écrits */
    uint8_t circuits[0x2000];
    uint32_t trame, attente[32];
    Image image;
    Video video;
    Son son;
    /* La dernière photo de l'écran : sous le verrou `vitre`. Celui qui la prend la donne lui-même à
     * Reflow, qui redessine alors la fenêtre : la donner pendant un dessin en demanderait un autre.
     * Mais si la précédente n'a pas encore été montrée, celle-ci attend : fenêtre cachée, elles
     * s'empileraient. */
    pthread_mutex_t vitre;
    uint8_t *photo, *brouillon;
    size_t photo_place, brouillon_place;
    uint32_t photo_l, photo_h;
    float photo_rapport;
    bool photo_attend, photo_donnee;
    uint32_t photo_ecran;
    uint64_t photos;
    /* La définition voulue par la fenêtre, de 1 (l'origine) à FOIS, et ce qui la trace */
    atomic_int definition;
    /* Élargir la vue en 16/9 */
    atomic_bool large;
    /* Voir plus loin que le jeu d'origine ; les distances voulues par le jeu, et celles mises à leur place */
    atomic_bool loin;
    struct { uint32_t origine[2], mise[2]; } distance;
    /* De vrais phares la nuit ; où ils sont, et combien de points ont été calculés */
    atomic_bool nuit;
    Phares phares;
    uint32_t points_vus;
    /* La voiture et la vue qui la suit, et le dernier objet regardé : est-il hors des phares ? */
    uint32_t suivie, fiche, objet[8];
    uint32_t hors;
    int montree;
    Grand *grand;
    Carte carte;
    /* La dernière interruption dont le programme s'est occupé */
    double servie;
    Prises prises;
    double image_suivante, image_duree, minuteurs[3];
    Lecteur lecteur;
    /* Une interruption est en cours ; `retour` la quitte */
    bool dedans;
    jmp_buf retour;
    /* Où le programme veut reprendre à chaque interruption, et ce qu'il fait passer avant */
    uint32_t reprise, chaines[4], efface[4];
    int morceau;
    Evenement evenements[EVENEMENTS];
    /* Le journal : ce que lit la fenêtre est sous le verrou */
    pthread_mutex_t verrou;
    FILE *journal;
    uint64_t vues[VUES];
    uint8_t vues_fois[VUES];
    int vues_nombre, lignes;
    Demande demandes[DEMANDES];
    int demandes_nombre;
    char dernieres[DERNIERES][160];
    char dit[280];
    bool fini;
    double ms;
} Machine;

static double horloge(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (double)t.tv_sec + (double)t.tv_nsec / 1e9;
}

static uint32_t u32le(const uint8_t *p) { return (uint32_t)p[0] | (uint32_t)p[1] << 8 | (uint32_t)p[2] << 16 | (uint32_t)p[3] << 24; }

/* ---- Le journal ---- */
/* Le début de la fonction traduite où se trouve cette adresse, ou 0 */
static uint32_t dans(Console *c, uint32_t a) {
    const uint32_t p = a & 0x1fffffff;
    if (p >= MEMOIRE) return 0;
    for (uint32_t k = p >> 2, n = 0; n < 0x4000; k--, n++) {
        if (c->fonctions[k]) return k << 2 | 0x80000000u;
        if (!k) break;
    }
    return 0;
}

static void ecrire_ligne(Machine *m, const char *t) {
    pthread_mutex_lock(&m->verrou);
    snprintf(m->dernieres[m->lignes % DERNIERES], sizeof m->dernieres[0], "%s", t);
    m->lignes++;
    pthread_mutex_unlock(&m->verrou);
    if (m->journal && m->lignes <= LIGNES) {
        fprintf(m->journal, "%s\n", m->lignes < LIGNES ? t : "… le journal s'arrête là : il est plein.");
        /* Écrit aussitôt : si le programme tombe, on saura où */
        fflush(m->journal);
    }
}

static void noter(Machine *m, const char *format, ...) {
    char t[400];
    int n = snprintf(t, sizeof t, "%8.3f s  ", horloge() - m->debut);
    va_list l;
    va_start(l, format);
    vsnprintf(t + n, sizeof t - (size_t)n, format, l);
    va_end(l);
    ecrire_ligne(m, t);
}

/* Compte une demande : `genre` et `quoi` pour le compte, `precis` et l'endroit pour le journal.
 * Rend true si elle mérite une ligne. */
static bool demander(Console *c, uint32_t genre, uint32_t quoi, uint32_t precis, bool sans_effet) {
    Machine *m = c->hote;
    if (atomic_load_explicit(&m->arret, memory_order_relaxed)) {
        snprintf(m->dit, sizeof m->dit, "Arrêté.");
        longjmp(m->sortie, 1);
    }
    pthread_mutex_lock(&m->verrou);
    int i = 0;
    while (i < m->demandes_nombre && (m->demandes[i].genre != genre || m->demandes[i].quoi != quoi)) i++;
    if (i < DEMANDES) {
        if (i == m->demandes_nombre) m->demandes[m->demandes_nombre++] = (Demande){ genre, quoi, 0, sans_effet };
        m->demandes[i].fois++;
    }
    pthread_mutex_unlock(&m->verrou);
    const uint64_t cle = ((uint64_t)precis << 32 | c->r[ra]) * 0x9e3779b97f4a7c15u ^ (uint64_t)genre << 1 | 1;
    uint32_t k = (uint32_t)(cle >> 40) % VUES;
    while (m->vues[k] && m->vues[k] != cle) k = (k + 1) % VUES;
    const double ici = horloge();
    if (!m->vues[k]) {
        if (m->vues_nombre >= VUES * 3 / 4) return false;
        m->vues[k] = cle;
        m->vues_nombre++;
        m->neuf = ici;
    }
    if (ici - m->reveil > 0.25) {
        m->reveil = ici;
        m->noyau->reveiller();
    }
    if (m->vues_fois[k] >= 4) return false;
    return ++m->vues_fois[k] <= 4;
}

#define FINIR(...) do { \
        Machine *m_ = c->hote; \
        snprintf(m_->dit, sizeof m_->dit, __VA_ARGS__); \
        longjmp(m_->sortie, 1); \
    } while (0)

/* ---- Lire ce que le programme montre du doigt ---- */
/* Un texte de la mémoire de la console, rendu lisible */
static const char *texte_en(Console *c, uint32_t a, uint32_t max, char *t, size_t place_) {
    size_t n = 0;
    for (uint32_t k = 0; k < max && n + 5 < place_; k++) {
        const uint8_t *p = place(c, a + k);
        if (!p || !*p) break;
        if (*p == '\n') n += (size_t)snprintf(t + n, place_ - n, "\\n");
        else t[n++] = *p < 32 || *p > 126 ? '.' : (char)*p;
    }
    t[n] = 0;
    return t;
}

/* ---- Le système de la console ---- */
#define EVENEMENT 0xf1000000u

static void livrer(Console *c, uint32_t classe, uint32_t genre) {
    Machine *m = c->hote;
    for (int i = 0; i < EVENEMENTS; i++) {
        Evenement *x = &m->evenements[i];
        if (!x->pris || !x->permis || x->classe != classe || x->genre != genre) continue;
        if (x->mode == 0x1000 && x->fonction) appeler(c, x->fonction);
        else x->arrive = true;
    }
}

static uint32_t evenement(Machine *m, uint32_t n, uint32_t quoi, Console *c) {
    Evenement *const e = (n & 0xffff0000u) == EVENEMENT && (n & 0xffff) < EVENEMENTS ? &m->evenements[n & 0xffff] : NULL;
    if (quoi == 0x08) {
        for (uint32_t i = 0; i < EVENEMENTS; i++) if (!m->evenements[i].pris) {
            m->evenements[i] = (Evenement){ true, false, false, c->r[a0], c->r[a1], c->r[a2], c->r[a3] };
            return EVENEMENT | i;
        }
        return 0xffffffffu;
    }
    if (quoi == 0x07) {
        livrer(c, c->r[a0], c->r[a1]);
        return 0;
    }
    if (!e || !e->pris) return 0;
    switch (quoi) {
    case 0x09: e->pris = false; return 1;
    case 0x0b: {
        const bool oui = e->permis && e->arrive;
        if (oui) e->arrive = false;
        return oui;
    }
    case 0x0c: e->permis = true; e->arrive = false; return 1;
    default: e->permis = false; return 1;
    }
}

static void du_systeme(Console *c, uint32_t table, uint32_t n) {
    Machine *m = c->hote;
    uint32_t *const r = c->r;
    const uint32_t x = r[a0], y = r[a1], z = r[a2];
    const char *nom = n < 256 ? SYSTEME[(table - 0xa0) >> 4][n] : NULL;
    char t[120], inconnu[16];
    if (!nom) {
        snprintf(inconnu, sizeof inconnu, "%X:%02X", table, n);
        nom = inconnu;
    }
    uint32_t v = 0;
    bool fait = true, avec_texte = false;
    switch (table << 8 | n) {
    /* Les caches n'existent pas ici, et la réserve de mémoire reste au programme */
    case 0xa039: case 0xa044: break;
    case 0xb007: case 0xb008: case 0xb009: case 0xb00b: case 0xb00c: case 0xb00d: break;
    /* Les fichiers : seules les cartes mémoire en ont, le disque se lit par ses circuits */
    case 0xb032: avec_texte = true; v = carte_ouvrir(&m->carte, c, x, y); fait = ~v; break;
    case 0xb033: v = carte_placer(&m->carte, x, y, z); fait = ~v; break;
    case 0xb034: v = carte_passer(&m->carte, c, x, y, z, false); fait = ~v; break;
    case 0xb035:
        /* En 1, ce que le programme écrit pour qui le met au point */
        v = x == 1 ? z : carte_passer(&m->carte, c, x, y, z, true);
        fait = ~v;
        break;
    case 0xb036: v = carte_lacher(&m->carte, x); fait = ~v; break;
    case 0xb041: avec_texte = true; v = carte_refaire(&m->carte, c, x); break;
    case 0xb042: avec_texte = true; v = carte_premier(&m->carte, c, x, y); break;
    case 0xb043: v = carte_suivant(&m->carte, c, x); break;
    case 0xb045: avec_texte = true; v = carte_effacer(&m->carte, c, x); break;
    /* Les tables du système, là où elles sont sur la console : des programmes vont y corriger le
     * système lui-même. Sans lui, leurs corrections tombent dans une mémoire que rien ne lit. */
    case 0xb056: v = 0x674; break;
    case 0xb057: v = 0x874; break;
    case 0xa072: break;
    case 0xb017:
        if (m->dedans) longjmp(m->retour, 1);
        break;
    case 0xb018: m->reprise = 0; break;
    case 0xb019: m->reprise = x; break;
    /* Ce qui passe avant, par priorité : une liste dont chaque maillon dit le suivant */
    case 0xc002:
        ecrire32(c, y, m->chaines[x & 3]);
        m->chaines[x & 3] = y;
        break;
    case 0xc003: {
        uint32_t *tete = &m->chaines[x & 3], avant = 0;
        for (uint32_t k = *tete, n_ = 0; k && n_ < 64; avant = k, k = lire32(c, k), n_++) if (k == y) {
            if (avant) ecrire32(c, avant, lire32(c, k));
            else *tete = lire32(c, k);
            v = k;
            break;
        }
        break;
    }
    case 0xc00a:
        v = m->efface[x & 3];
        m->efface[x & 3] = y;
        break;
    case 0xb05b: break;
    /* Une carte mémoire : la réponse arrive plus tard */
    case 0xa070: case 0xb04a: case 0xb04b: case 0xb04c: case 0xb050: break;
    case 0xa0ab: case 0xa0ac: carte_demander(&m->carte, x); v = 1; break;
    case 0xb04e: case 0xb04f: carte_secteur(&m->carte, c, x, y, z, n == 0x4e); v = 1; break;
    default: fait = false;
    }
    if (table == 0xb0 && n >= 0x07 && n <= 0x0d) v = evenement(m, x, n, c);
    const uint32_t retour = r[ra];
    if (demander(c, SYSTEME_, table << 8 | n, table << 8 | n, !fait)) {
        if (n == 0x35 && x == 1) noter(m, "il écrit « %s »", texte_en(c, y, z, t, sizeof t));
        else if (avec_texte) noter(m, "%s(\"%s\", %x) = %x, depuis %08x, dans f_%08x%s", nom, texte_en(c, x, 80, t, sizeof t), y, v, retour - 8, dans(c, retour - 8), fait ? "" : " ; sans effet");
        else noter(m, "%s(%x, %x, %x, %x) = %x, depuis %08x, dans f_%08x%s", nom, x, y, z, r[a3], v, retour - 8, dans(c, retour - 8), fait ? "" : " ; sans effet");
    }
    if (table == 0xb0 && (n == 0x17 || n == 0x38)) FINIR(n == 0x38 ? "Il a demandé à s'arrêter." : "Il revient d'une interruption qui n'a pas eu lieu.");
    r[v0] = v;
}

/* ---- Les morceaux de code qui se chargent à la même place ---- */
/* Met en place les fonctions du morceau qui se trouve en mémoire. Rend false s'il n'est pas connu. */
static bool installer(Console *c) {
    Machine *m = c->hote;
    for (int i = 0; MORCEAUX[i].nom; i++) {
        const MorceauConnu *x = &MORCEAUX[i];
        int bons = 0, tous = 0;
        for (const uint32_t *t = x->traces; *t; t += 2, tous++) bons += lire32(c, t[0]) == t[1];
        if (!tous || bons * 20 < tous * 19) continue;
        memset(c->fonctions + ((RECOUVERT & 0x1fffff) >> 2), 0, (MEMOIRE - (RECOUVERT & 0x1fffff)) / 4 * sizeof(Fonction));
        for (int k = 0; x->pieces[k]; k++) {
            const Code *p = m->noyau->piece(m->noyau, reflow_texte(x->pieces[k]));
            for (uint32_t j = 0; p && j < p->combien; j++) c->fonctions[(p->fonctions[j].adresse & 0x1fffff) >> 2] = p->fonctions[j].f;
        }
        m->morceau = i;
        if (demander(c, MORCEAU, (uint32_t)i, (uint32_t)i, false)) noter(m, "==== le code de %s est en place", x->nom);
        return true;
    }
    return false;
}

static void inconnue(Console *c, uint32_t a) {
    const uint32_t p = a & 0x1fffffff;
    if (p == 0xa0 || p == 0xb0 || p == 0xc0) {
        du_systeme(c, p, c->r[t1]);
        return;
    }
    if (RECOUVERT && p >= (RECOUVERT & 0x1fffffff) && p < MEMOIRE && installer(c) && c->fonctions[p >> 2]) c->fonctions[p >> 2](c);
    else FINIR("Il appelle %08x, qui n'est pas traduite. Retour prévu : %08x.", a, c->r[ra]);
}

static void systeme(Console *c) {
    const uint32_t n = c->r[a0], etat = c->cop0[12];
    if (n == 1) {
        c->r[v0] = (etat & 0x401) == 0x401;
        c->cop0[12] = etat & ~0x401u;
    } else if (n == 2) {
        c->cop0[12] = etat | 0x401;
        c->tours = 0;
    }
    if (demander(c, SERVICE, n, n, n != 1 && n != 2)) noter(c->hote, "service %u, %s, depuis %08x", n, n == 1 ? "interdire les interruptions" : n == 2 ? "permettre les interruptions" : "inconnu", c->r[ra] - 8);
}

/* ---- Les circuits ---- */
enum { MEMOIRES, PORTS, INTERRUPTIONS, TRANSFERTS, MINUTEURS, DISQUE, IMAGE, VIDEO, SON, AILLEURS };
static const char *const CIRCUITS[] = { "les réglages de la mémoire", "les manettes et cartes mémoire", "les interruptions", "les transferts directs", "les minuteurs", "le lecteur de disque", "l'image", "le décodeur de vidéo", "le son", "une adresse sans circuit" };

static uint32_t circuit(uint32_t p) {
    const uint32_t n = p - 0x1f801000u;
    if (n >= 0x1000) return AILLEURS;
    return n < 0x40 || n == 0x60 ? MEMOIRES : n < 0x60 ? PORTS : n < 0x78 ? INTERRUPTIONS : n < 0x80 ? AILLEURS : n < 0x100 ? TRANSFERTS : n < 0x130 ? MINUTEURS
         : n >= 0x800 && n < 0x804 ? DISQUE : n >= 0x810 && n < 0x818 ? IMAGE : n >= 0x820 && n < 0x828 ? VIDEO : n >= 0xc00 ? SON : AILLEURS;
}

/* Où est rangé ce registre, ou NULL. 1ffe0130 règle le cache. */
static uint8_t *registre(Machine *m, uint32_t p, int n) {
    return p >= 0x1f801000 && p + (uint32_t)n <= 0x1f803000 ? m->circuits + (p - 0x1f801000) : NULL;
}

/* Un signal : il attend dans le registre des interruptions que le programme soit prêt */
static void signaler(Machine *m, uint32_t s) {
    m->circuits[0x70] |= (uint8_t)s;
    m->circuits[0x71] |= (uint8_t)(s >> 8);
}

/* La photo part dans la fenêtre ; sous le verrou `vitre` */
static void donner_photo(Machine *m, const uint8_t *pixels) {
    m->photo_attend = false;
    if (!m->photo_l) {
        m->noyau->reveiller();
        return;
    }
    m->photo_donnee = true;
    m->photo_ecran = reflow_graphique(m->noyau)->image(m->noyau, m->photo_ecran, m->photo_l, m->photo_h, pixels, REFLOW_BORD);
}

/* Met une photo de l'écran à la vitre. Le fil du programme s'en sert, ou un ouvrier de la haute
 * définition : jamais les deux à la fois. */
static void poser_photo(void *hote, const Ecran *e, const uint16_t *points, uint32_t fois) {
    Machine *m = hote;
    uint32_t l = 0, h = 0;
    float rapport = 0;
    const size_t place_ = (size_t)(fois * fois) * ECRAN_L * ECRAN_H * 4;
    if (m->brouillon_place < place_) {
        free(m->brouillon);
        m->brouillon = malloc(place_);
        m->brouillon_place = m->brouillon ? place_ : 0;
    }
    if (!m->brouillon || !image_photo(e, points, fois, m->brouillon, &l, &h, &rapport)) l = 0;
    pthread_mutex_lock(&m->vitre);
    m->photo_l = l;
    m->photo_h = h;
    m->photo_rapport = rapport * (atomic_load_explicit(&m->large, memory_order_relaxed) && image_elargie(e) ? 4.0f / 3 : 1);
    m->photos++;
    if (!m->photo_donnee) donner_photo(m, m->brouillon);
    else {
        uint8_t *p = m->photo;
        m->photo = m->brouillon;
        m->brouillon = p;
        const size_t n = m->photo_place;
        m->photo_place = m->brouillon_place;
        m->brouillon_place = n;
        m->photo_attend = true;
    }
    pthread_mutex_unlock(&m->vitre);
}

/* La plus grande hauteur utile, en points : celle d'une tablette */
#define HAUTEUR 1080

/* L'écran a fini une image : la fenêtre la montrera, si elle a changé */
static void photographier(Machine *m) {
    Image *i = &m->image;
    Grand *g = i->grand;
    int fois = atomic_load_explicit(&m->definition, memory_order_relaxed);
    /* Les menus ont souvent deux fois plus de lignes : inutile d'en tracer plus que la tablette n'en a */
    uint32_t l, h;
    if (fois > 1) {
        if (!image_taille(&i->ecran, &l, &h)) fois = m->montree > 1 ? m->montree : fois;
        else if (h * (uint32_t)fois > HAUTEUR) fois = (int)(HAUTEUR / h);
    }
    if (g && fois != m->montree) {
        i->change = true;
        m->montree = fois;
        if (fois > 1) grand_reprendre(g, i->points, i->reglages, fois);
        else if (g->actif) grand_arreter(g);
    }
    const bool large = atomic_load_explicit(&m->large, memory_order_relaxed) && image_elargie(&i->ecran);
    if (large != i->large) i->change = true;
    i->large = large;
    if (!i->change) return;
    i->change = false;
    if (g && g->actif) grand_photo(g, &i->ecran);
    else poser_photo(m, &i->ecran, i->points, 1);
}

#include "distance.c"
#include "phares.c"

static void avancer(Machine *m) {
    if (JEU && distance_connue()) distance_suivre(m);
    const double ici = horloge();
    if (ici >= m->image_suivante) {
        photographier(m);
        signaler(m, S_IMAGE);
        m->image_suivante += m->image_duree;
        if (m->image_suivante < ici) m->image_suivante = ici + m->image_duree;
    }
    const uint64_t avant = m->lecteur.secteurs;
    if (lecteur_avancer(&m->lecteur, ici) && m->lecteur.permis & m->lecteur.drapeau) signaler(m, S_DISQUE);
    if (m->lecteur.secteurs != avant) m->neuf = ici;
    son_avancer(&m->son, m->noyau, ici, 0.001);
    if (m->son.signal) {
        m->son.signal = false;
        signaler(m, S_SON);
    }
}

static uint32_t mot_circuit(Machine *m, uint32_t p) { return u32le(m->circuits + (p - 0x1f801000)); }
static void poser_circuit(Machine *m, uint32_t p, uint32_t v) { memcpy(m->circuits + (p - 0x1f801000), &v, 4); }

/* Un transfert direct entre la mémoire et un circuit, fait d'un coup */
static const char *const VOIES[] = { "vers le décodeur de vidéo", "depuis le décodeur de vidéo", "de l'image", "du disque", "du son", "libre", "qui vide une liste d'affichage" };

/* Un mot pour le dessin, noté s'il commande quelque chose */
static void dessin(Console *c, uint32_t v) {
    Machine *m = c->hote;
    const int quoi = image_dessin(&m->image, v);
    if (!quoi) return;
    const uint32_t *t = m->image.mots;
    const bool rien = quoi == D_INCONNU;
    if (demander(c, DESSIN, (uint32_t)quoi, t[0] >> 24, rien)) noter(m, "image : %s (%08x %08x %08x)%s", DESSINS[quoi], t[0], t[1], t[2], rien ? " ; sans effet" : "");
}

/* Un transfert est fini : il le dit, et demande une interruption si le programme en veut une */
static void transfert_fini(Machine *m, uint32_t voie) {
    const uint32_t r8 = 0x1f801088 + voie * 16, d = mot_circuit(m, 0x1f8010f4);
    poser_circuit(m, r8, mot_circuit(m, r8) & ~0x11000000u);
    if (d >> (16 + voie) & 1) {
        const bool signal = d >> 23 & 1 && !(d & 0x7f000000);
        poser_circuit(m, 0x1f8010f4, d | 0x1000000u << voie);
        if (signal) signaler(m, S_TRANSFERT);
    }
}

/* Ce que le décodeur a fini va en mémoire, si le programme l'a demandé ; sinon, cela attend */
static void sortir_video(Console *c) {
    Machine *m = c->hote;
    const uint32_t taille = mot_circuit(m, 0x1f801094), a = mot_circuit(m, 0x1f801090) & 0x1ffffc;
    if (!(mot_circuit(m, 0x1f801098) & 0x01000000)) return;
    const uint32_t n = (taille & 0xffff ? taille & 0xffff : 0x10000) * (taille >> 16 ? taille >> 16 : 1);
    if (video_reste(&m->video) < n) return;
    for (uint32_t k = 0; k < n; k++) {
        const uint32_t v = video_lire(&m->video);
        memcpy(c->memoire + ((a + 4 * k) & 0x1ffffc), &v, 4);
    }
    transfert_fini(m, 1);
}

static void transferer(Console *c, uint32_t voie) {
    Machine *m = c->hote;
    const uint32_t r0 = 0x1f801080 + voie * 16, commande = mot_circuit(m, r0 + 8), taille = mot_circuit(m, r0 + 4), genre = commande >> 9 & 3;
    uint32_t a = mot_circuit(m, r0) & 0x1ffffc, n = taille & 0xffff;
    if (!n) n = 0x10000;
    if (genre == 1) n *= taille >> 16 ? taille >> 16 : 1;
    if (genre == 2) n = 0;
    if (n > MEMOIRE / 4) n = MEMOIRE / 4;
    const bool fait = voie <= 4 || voie == 6;
    const uint32_t depart = a;
    if (voie == 3) {
        /* Ce qu'un morceau de code avait mis là n'y est plus */
        const uint32_t d = RECOUVERT & 0x1fffff;
        for (uint32_t k = 0; k < n; k++) {
            uint32_t v = 0;
            for (int o = 0; o < 32; o += 8) v |= lecteur_octet(&m->lecteur) << o;
            const uint32_t ou = (a + 4 * k) & 0x1ffffc;
            memcpy(c->memoire + ou, &v, 4);
            if (d && ou >= d) c->fonctions[ou >> 2] = NULL;
        }
    } else if (voie == 0) {
        for (uint32_t k = 0; k < n; k++) video_ecrire(&m->video, lire32(c, (a + 4 * k) & 0x1ffffc));
    } else if (voie == 2 && genre == 2) {
        /* Une liste d'affichage : chaque maillon dit sa taille et le suivant. Elle vient d'être calculée. */
        if (image_grand(&m->image)) grand_phares(image_grand(&m->image), &m->phares);
        for (uint32_t k = 0; k < 0x40000; k++) {
            const uint32_t tete = lire32(c, a);
            for (uint32_t j = 1; j <= tete >> 24; j++, n++) dessin(c, lire32(c, (a + 4 * j) & 0x1ffffc));
            if (tete & 0x800000) break;
            a = tete & 0x1ffffc;
        }
    } else if (voie == 2) {
        for (uint32_t k = 0; k < n; k++) {
            const uint32_t ou = (a + 4 * k) & 0x1ffffc;
            if (commande & 1) dessin(c, lire32(c, ou));
            else {
                const uint32_t v = image_lire(&m->image);
                memcpy(c->memoire + ou, &v, 4);
            }
        }
    } else if (voie == 4) {
        for (uint32_t k = 0; k < 2 * n; k++) {
            uint8_t *o = c->memoire + ((a + 2 * k) & 0x1ffffe);
            uint16_t v;
            if (commande & 1) {
                memcpy(&v, o, 2);
                son_mot(&m->son, v);
            } else {
                v = son_rendre(&m->son);
                memcpy(o, &v, 2);
            }
        }
    } else if (voie == 6) {
        for (uint32_t k = 0; k < n; k++, a = (a - 4) & 0x1ffffc) {
            const uint32_t v = k + 1 == n ? 0xffffff : (a - 4) & 0x1ffffc;
            memcpy(c->memoire + a, &v, 4);
        }
    } else if (voie != 1 && !(commande & 1)) for (uint32_t k = 0; k < n; k++) memset(c->memoire + ((a + 4 * k) & 0x1ffffc), 0, 4);
    if (demander(c, TRANSFERT, voie, voie, !fait)) noter(m, "transfert %s : %u mots en %08x, après %08x, dans f_%08x%s", VOIES[voie], n, depart | 0x80000000u, c->r[ra] - 8, dans(c, c->r[ra] - 8), fait ? "" : " ; sans effet");
    if (voie != 1) transfert_fini(m, voie);
    if (voie <= 1) sortir_video(c);
}

static uint32_t lire_circuit(Console *c, uint32_t a, int n) {
    Machine *m = c->hote;
    const uint32_t p = a & 0x1fffffff, k = circuit(p), mot = p & ~3u;
    const uint8_t *g = registre(m, p, n);
    uint32_t v = 0;
    if (k == INTERRUPTIONS || k == DISQUE) avancer(m);
    if (k == INTERRUPTIONS && m->prises.bientot) {
        /* L'accusé d'une manette : jamais aussitôt, le programme vient d'effacer le précédent */
        m->prises.bientot = false;
        m->prises.leve = true;
        if (mot_circuit(m, 0x1f801048) >> 16 & 0x1000) signaler(m, S_MANETTE);
    }
    if (g) memcpy(&v, g, (size_t)n);
    /* Ce que répondrait un circuit qui a tout fini aussitôt */
    if (mot == 0x1f8010f4) {
        /* Son dernier bit résume les autres */
        const uint32_t d = mot_circuit(m, mot);
        v = (d | (d & 0x8000 || (d & 0x800000 && d & 0x7f000000) ? 0x80000000u : 0)) >> (p & 3) * 8;
    } else if (mot == 0x1f801814) v = (image_etat(&m->image) | (m->trame ^= 0x80000000u)) >> (p & 3) * 8;
    else if (mot == 0x1f801810) v = image_lire(&m->image);
    else if (mot == 0x1f801820) v = video_lire(&m->video);
    else if (mot == 0x1f801824) v = video_etat(&m->video) >> (p & 3) * 8;
    else if (k == MINUTEURS && (p & 15) == 0) {
        const double s = horloge() - m->minuteurs[(p >> 4 & 3) % 3], par_seconde = p == 0x1f801110 ? 15625 : p == 0x1f801120 && m->circuits[0x125] & 2 ? 33868800 / 8 : 33868800;
        v = (uint32_t)(uint64_t)(s * par_seconde) & 0xffff;
    } else if (k == DISQUE) v = lecteur_lire(&m->lecteur, p);
    else if (k == SON) {
        const uint32_t o = p & 0x3fe;
        v = (son_lire(&m->son, o) | (n == 4 ? (uint32_t)son_lire(&m->son, o + 2) << 16 : 0)) >> (p & 1) * 8;
    }
    else if (p == 0x1f801040) {
        v = m->prises.octet;
        m->prises.recu = false;
    } else if (p == 0x1f801044) v = 5u | (uint32_t)m->prises.recu << 1 | (uint32_t)m->prises.leve << 9;
    if (n < 4) v &= (1u << n * 8) - 1;
    if (demander(c, LECTURE, k, p, k > SON)) noter(m, "lit %08x, %s : %x, après %08x, dans f_%08x", a, CIRCUITS[k], v, c->r[ra] - 8, dans(c, c->r[ra] - 8));
    return v;
}

static void ecrire_circuit(Console *c, uint32_t a, uint32_t v, int n) {
    Machine *m = c->hote;
    const uint32_t p = a & 0x1fffffff, k = circuit(p);
    uint8_t *g = registre(m, p, n);
    if (k == DISQUE) {
        const uint8_t commande = lecteur_ecrire(&m->lecteur, p, (uint8_t)v);
        if (commande) {
            Lecteur *l = &m->lecteur;
            const bool lit = commande == 0x06 || commande == 0x1b;
            const uint32_t ou = l->a_chercher ? l->cible : l->ici;
            if (demander(c, COMMANDE, commande, lit ? ou : (uint32_t)commande << 24 | l->parametres[0], commande == 0x03)) {
                char t[40] = "";
                for (int i = 0, o = 0; i < l->parametres_n && i < 8; i++) o += snprintf(t + o, sizeof t - (size_t)o, " %02x", l->parametres[i]);
                noter(m, "disque : %s%s%s%s", commande < 0x20 && COMMANDES[commande] ? COMMANDES[commande] : "commande inconnue", t, lit ? ", " : "", lit ? fichier_en(ou) : "");
            }
            commander(l, commande, horloge());
        }
    } else if (p == 0x1f8010f4) {
        /* Écrire 1 dans les témoins de fin les efface */
        const uint32_t d = mot_circuit(m, p);
        uint32_t w = d;
        memcpy(&w, &v, (size_t)n);
        poser_circuit(m, p, (w & 0xffffff) | (d & ~w & 0x7f000000));
    } else if (g) {
        uint32_t avant = 0;
        memcpy(&avant, g, (size_t)n);
        /* Écrire dans les demandes d'interruption efface celles dont le bit est à 0 */
        const uint32_t w = (p & ~3u) == 0x1f801070 ? avant & v : v;
        memcpy(g, &w, (size_t)n);
        if (k == INTERRUPTIONS) c->tours = 0;
        if (k == SON) {
            const uint32_t o = p & 0x3fe;
            /* Une voix s'allume ou s'éteint à son moment, pas au prochain regard à l'horloge */
            if (o >= 0x188 && o < 0x190) son_avancer(&m->son, m->noyau, horloge(), 0);
            son_regler(&m->son, o, (uint16_t)v);
            if (n == 4) son_regler(&m->son, o + 2, (uint16_t)(v >> 16));
        }
        if (p == 0x1f801040) {
            const uint32_t reglage = mot_circuit(m, 0x1f801048) >> 16;
            prises_envoyer(&m->prises, m->noyau, (uint8_t)v, reglage & 2, reglage >> 13 & 1);
        }
        if (p == 0x1f80104a) {
            prises_regler(&m->prises, v);
            m->circuits[0x4a] &= (uint8_t)~0x50;
        }
        if (k == MINUTEURS && (p & 15) < 8) m->minuteurs[(p >> 4 & 3) % 3] = horloge();
        /* L'image est à 50 ou à 60 par seconde */
        if (p == 0x1f801814 && v >> 24 == 8) m->image_duree = v & 8 ? 1 / 50.0 : 1 / 60.0;
        if (p == 0x1f801814) image_ecran(&m->image, v);
        if (p == 0x1f801810) dessin(c, v);
        if (p == 0x1f801824) video_regler(&m->video, v);
        if (p == 0x1f801820) {
            video_ecrire(&m->video, v);
            sortir_video(c);
        }
        if (k == TRANSFERTS && (p & 15) == 8 && p < 0x1f8010f0 && v & 0x01000000) {
            transferer(c, (p >> 4 & 15) - 8);
            return;
        }
    }
    if (demander(c, ECRITURE, k, p, k > SON)) noter(m, "écrit %08x, %s : %x, après %08x, dans f_%08x", a, CIRCUITS[k], v, c->r[ra] - 8, dans(c, c->r[ra] - 8));
}

static const char *const NOMS_CALCULS[64] = {
    [0x01] = "RTPS", [0x06] = "NCLIP", [0x0c] = "OP", [0x10] = "DPCS", [0x11] = "INTPL", [0x12] = "MVMVA", [0x13] = "NCDS", [0x14] = "CDP", [0x16] = "NCDT", [0x1b] = "NCCS", [0x1c] = "CC",
    [0x1e] = "NCS", [0x20] = "NCT", [0x28] = "SQR", [0x29] = "DCPL", [0x2a] = "DPCT", [0x2d] = "AVSZ3", [0x2e] = "AVSZ4", [0x30] = "RTPT", [0x3d] = "GPF", [0x3e] = "GPL", [0x3f] = "NCCT",
};
static const char *calcul_nom(uint32_t n) { return NOMS_CALCULS[n & 63] ? NOMS_CALCULS[n & 63] : "inconnu"; }

static bool calcul_large(const Console *c) { return ((Machine *)c->hote)->image.large; }
static Grand *calcul_grand(const Console *c) { return image_grand(&((Machine *)c->hote)->image); }
static uint32_t calcul_hors(const Console *c, const int32_t *m) { return phares_hors(c->hote, m); }
static void calcul_compter(const Console *c) {
    Machine *m = c->hote;
    if (!(++m->points_vus & 63) && distance_connue()) phares_lire(m);
}

static void gte(Console *c, uint32_t mot) {
    calculer(c, mot);
    const bool rien = !NOMS_CALCULS[mot & 63];
    if (demander(c, CALCUL, mot & 63, mot & 0x1ffffff, rien)) noter(c->hote, "calcul 3D %s (%x), après %08x, dans f_%08x%s", calcul_nom(mot), mot & 0x1ffffff, c->r[ra] - 8, dans(c, c->r[ra] - 8), rien ? " ; sans effet" : "");
}

static void perdu(Console *c, uint32_t de, uint32_t vers) { FINIR("De %08x, il va à %08x : ce chemin n'est pas traduit.", de, vers); }
static void rupture(Console *c, uint32_t ou, uint32_t code) { FINIR("Il s'est arrêté lui-même en %08x, code %u.", ou, code >> 10 ? code >> 10 : code); }

/* ---- Les interruptions ---- */
/* Le programme a noté où reprendre au milieu d'une fonction, juste après un appel qui a l'air de
 * revenir une deuxième fois, avec 1. On suit ses quelques instructions : des tests, puis un appel. */
static void reprendre(Console *c, uint32_t a) {
    for (int n = 0; n < 16; n++) {
        const uint32_t mot = lire32(c, a), op = mot >> 26, s = c->r[mot >> 21 & 31], t = c->r[mot >> 16 & 31];
        if (!mot) {
            a += 4;
            continue;
        }
        if (lire32(c, a + 4)) break;
        if (op == 4 || op == 5) a = (op == 4) == (s == t) ? a + 4 + (uint32_t)(int32_t)(int16_t)mot * 4 : a + 8;
        else if (op == 3) {
            c->r[ra] = a + 8;
            appeler(c, (a & 0xf0000000) | (mot & 0x3ffffff) << 2);
            a += 8;
        } else break;
    }
    FINIR("Ses interruptions reprennent en %08x, d'une façon inconnue.", a);
}

static void interruption(Console *c) {
    Machine *m = c->hote;
    const uint32_t la = mot_circuit(m, 0x1f801070) & mot_circuit(m, 0x1f801074) & 0x7ff;
    if (m->dedans || !la || (c->cop0[12] & 0x401) != 0x401) return;
    uint32_t garde[32];
    memcpy(garde, c->r, sizeof garde);
    const uint32_t hi = c->hi, lo = c->lo, etat = c->cop0[12];
    m->dedans = true;
    m->servie = horloge();
    c->cop0[12] = (etat & ~0x3fu) | (etat << 2 & 0x3f);
    c->cop0[13] = 0x400;
    if (!setjmp(m->retour)) {
        /* La pile du système */
        c->r[sp] = 0x80009000;
        for (int i = 0; i < 4; i++) for (uint32_t k = m->chaines[i], n = 0; k && n < 64; k = lire32(c, k), n++) {
            const uint32_t test = lire32(c, k + 8), suite = lire32(c, k + 4);
            c->r[v0] = 0;
            if (test) appeler(c, test);
            if (c->r[v0] && suite) {
                c->r[a0] = c->r[v0];
                appeler(c, suite);
            }
        }
        if (la & S_IMAGE) {
            livrer(c, 0xf2000003, 2);
            for (int i = 0; i < 2; i++) if (m->carte.reponses[i]) {
                const uint32_t genre = m->carte.reponses[i];
                m->carte.reponses[i] = 0;
                livrer(c, i ? 0xf0000011 : 0xf4000001, genre);
            }
            if (m->carte.panne) noter(m, "la carte mémoire ne se range pas sur la tablette");
            m->carte.panne = false;
            if (m->efface[3]) m->circuits[0x70] &= (uint8_t)~S_IMAGE;
        }
        if (m->reprise) {
            static const uint8_t REGISTRES[] = { ra, sp, fp, s0, s1, s2, s3, s4, s5, s6, s7, gp };
            for (uint32_t i = 0; i < 12; i++) c->r[REGISTRES[i]] = lire32(c, m->reprise + 4 * i);
            c->r[v0] = 1;
            reprendre(c, c->r[ra]);
        }
        /* Personne ne s'en occupe : sans cela, elle reviendrait sans fin */
        poser_circuit(m, 0x1f801070, mot_circuit(m, 0x1f801070) & ~la);
    }
    m->dedans = false;
    memcpy(c->r, garde, sizeof garde);
    c->hi = hi;
    c->lo = lo;
    c->cop0[12] = etat;
}

/* Appelée de temps en temps par les boucles du programme */
static void pause_(Console *c) {
    Machine *m = c->hote;
    const double ici = horloge();
    c->tours = TOURS;
    if (atomic_load_explicit(&m->arret, memory_order_relaxed)) FINIR("Arrêté.");
    if (ici - m->neuf > PATIENCE) {
        /* Tant qu'il reçoit ses interruptions, il attend peut-être quelqu'un : on le note seulement */
        if (ici - m->servie > PATIENCE) FINIR("Il tourne en rond : rien de neuf depuis %d secondes. Il en était après %08x, dans f_%08x.", (int)PATIENCE, c->r[ra] - 8, dans(c, c->r[ra] - 8));
        m->neuf = ici;
        noter(m, "rien de neuf depuis %d secondes ; il en est après %08x, dans f_%08x", (int)PATIENCE, c->r[ra] - 8, dans(c, c->r[ra] - 8));
    }
    /* Deux regards de suite sans que rien n'ait bougé, sauf ce qui compte les tours : il attend un
     * signal. Il dort donc jusque-là, au lieu de compter bien plus vite que la console. */
    if (!m->dedans) {
        const bool pareil = !memcmp(m->attente + a0, c->r + a0, 4 * sizeof(uint32_t)) && !memcmp(m->attente + s0, c->r + s0, 8 * sizeof(uint32_t)) && m->attente[sp] == c->r[sp] && m->attente[ra] == c->r[ra];
        memcpy(m->attente, c->r, sizeof m->attente);
        if (pareil) {
            const double reste = fmin(m->image_suivante - ici, 0.002);
            if (reste > 0) nanosleep(&(struct timespec){ .tv_nsec = (long)(reste * 1e9) }, NULL);
        }
    }
    avancer(m);
    interruption(c);
}

/* Le nom d'une demande, pour le compte */
static const char *demande_nom(const Demande *d, char *t, size_t n) {
    switch (d->genre) {
    case SYSTEME_: {
        const char *nom = SYSTEME[((d->quoi >> 8) - 0xa0) >> 4][d->quoi & 0xff];
        if (nom) snprintf(t, n, "Système : %s", nom);
        else snprintf(t, n, "Système : %X:%02X", d->quoi >> 8, d->quoi & 0xff);
        break;
    }
    case SERVICE: snprintf(t, n, d->quoi == 1 ? "Interdire les interruptions" : d->quoi == 2 ? "Permettre les interruptions" : "Service %u", d->quoi); break;
    case LECTURE: snprintf(t, n, "Lire %s", CIRCUITS[d->quoi]); break;
    case ECRITURE: snprintf(t, n, "Régler %s", CIRCUITS[d->quoi]); break;
    case COMMANDE: snprintf(t, n, "Disque : %s", d->quoi < 0x20 && COMMANDES[d->quoi] ? COMMANDES[d->quoi] : "commande inconnue"); break;
    case TRANSFERT: snprintf(t, n, "Transfert %s", VOIES[d->quoi]); break;
    case MORCEAU: snprintf(t, n, "Charger %s", MORCEAUX[d->quoi].nom); break;
    case DESSIN: snprintf(t, n, "Image : %s", DESSINS[d->quoi]); break;
    default: snprintf(t, n, "Calcul 3D : %s", calcul_nom(d->quoi)); break;
    }
    return t;
}

/* ---- Lancer ---- */
/* Met l'exécutable en mémoire, comme le ferait la console. Rend son entrée, ou 0. */
static uint32_t charger(Machine *m) {
    Console *c = m->c;
    uint8_t tete[2048];
    FILE *f = fopen(DOSSIER "/donnees/programme.exe", "rb");
    if (!f || fread(tete, 1, sizeof tete, f) != sizeof tete) {
        if (f) fclose(f);
        snprintf(m->dit, sizeof m->dit, "Son programme ne se lit pas : traduisez-le encore.");
        return 0;
    }
    const uint32_t ou = u32le(tete + 24) & 0x1fffffff, taille = u32le(tete + 28);
    size_t lus = 0;
    if (ou < MEMOIRE && taille <= MEMOIRE - ou) lus = fread(c->memoire + ou, 1, taille, f);
    fclose(f);
    if (!taille || lus != taille) {
        snprintf(m->dit, sizeof m->dit, "Son programme n'est pas complet : traduisez-le encore.");
        return 0;
    }
    c->r[gp] = u32le(tete + 20);
    c->r[sp] = c->r[fp] = u32le(tete + 48) + u32le(tete + 52);
    return u32le(tete + 16);
}

static void *tourner(void *x) {
    Machine *m = x;
    Console *c = m->c;
    const uint32_t entree = charger(m);
    if (entree) {
        m->journal = fopen(DOSSIER "/donnees/journal.txt", "w");
        m->debut = m->neuf = m->servie = horloge();
        m->image_duree = 1 / 50.0;
        m->image_suivante = m->debut + m->image_duree;
        for (int i = 0; i < 3; i++) m->minuteurs[i] = m->debut;
        lecteur_neuf(&m->lecteur);
        if (IMAGE_DISQUE[0] && m->lecteur.image < 0) m->lecteur.image = open(IMAGE_DISQUE, O_RDONLY | O_CLOEXEC);
        char t[200];
        snprintf(t, sizeof t, "%s, lancé en %08x", TITRE, entree);
        ecrire_ligne(m, t);
        if (IMAGE_DISQUE[0] && m->lecteur.image < 0) ecrire_ligne(m, "L'image du disque ne s'ouvre pas.");
        const char *const souci = JEU ? carte_mettre(&m->carte, DOSSIER "/donnees/carte1.mcr") : NULL;
        if (souci) ecrire_ligne(m, souci);
        /* La liste des périphériques du système : des programmes y cherchent celui des cartes */
        ecrire32(c, 0x150, PERIPHERIQUES);
        ecrire32(c, 0x154, 0x50);
        ecrire32(c, PERIPHERIQUES, PERIPHERIQUES + 0x50);
        memcpy(c->memoire + (PERIPHERIQUES & 0x1fffff) + 0x50, "bu", 3);
        if (!setjmp(m->sortie)) {
            appeler(c, entree);
            m->fini = true;
            snprintf(m->dit, sizeof m->dit, "Il a fini.");
        }
        m->ms = (horloge() - m->debut) * 1e3;
        noter(m, "%s", m->dit);
        if (m->journal) {
            fprintf(m->journal, "\nEn tout, dans l'ordre des premières fois :\n");
            for (int i = 0; i < m->demandes_nombre; i++) {
                const Demande *d = &m->demandes[i];
                fprintf(m->journal, "%10llu  %s%s\n", (unsigned long long)d->fois, demande_nom(d, t, sizeof t), d->sans_effet ? " ; sans effet" : "");
            }
            fprintf(m->journal, "%10llu  secteurs lus, dont %llu de son\n", (unsigned long long)m->lecteur.secteurs, (unsigned long long)m->lecteur.sons);
            fprintf(m->journal, "%10llu  carrés de vidéo décodés\n%10llu  images montrées\n", (unsigned long long)m->video.carres, (unsigned long long)m->photos);
            fprintf(m->journal, "%10llu  trames de son, avec %llu silences imprévus\n", (unsigned long long)m->son.trames, (unsigned long long)(m->son.trous ? m->son.trous - 1 : 0));
            fclose(m->journal);
            m->journal = NULL;
        }
    }
    atomic_store(&m->tourne, false);
    m->noyau->reveiller();
    return NULL;
}

static void machine_arreter(Machine *m) {
    if (!m->lance) return;
    atomic_store(&m->arret, true);
    pthread_join(m->fil, NULL);
    m->lance = false;
}

static void machine_lancer(Machine *m) {
    machine_arreter(m);
    Console *c = m->c;
    uint8_t *me = c->memoire;
    Fonction *f = c->fonctions;
    memset(c, 0, sizeof *c);
    memset(me, 0, MEMOIRE);
    memset(f, 0, MEMOIRE / 4 * sizeof *f);
    *c = (Console){ .memoire = me, .fonctions = f, .tours = TOURS, .pause = pause_, .inconnue = inconnue, .perdu = perdu, .systeme = systeme, .rupture = rupture,
        .lire_circuit = lire_circuit, .ecrire_circuit = ecrire_circuit, .gte = gte, .hote = m };
    c->cop0[12] = 0x40000401;
    memset(m->circuits, 0, sizeof m->circuits);
    image_neuve(&m->image);
    grand_rendre(m->grand);
    m->grand = JEU ? grand_neuf(poser_photo, m) : NULL;
    m->image.grand = m->grand;
    m->montree = 1;
    prises_neuves(&m->prises);
    memset(&m->video, 0, sizeof m->video);
    son_neuf(&m->son);
    m->photos = 0;
    memset(m->evenements, 0, sizeof m->evenements);
    memset(m->vues, 0, sizeof m->vues);
    memset(m->vues_fois, 0, sizeof m->vues_fois);
    m->vues_nombre = m->lignes = m->demandes_nombre = 0;
    m->fini = false;
    m->dit[0] = 0;
    m->reveil = m->ms = 0;
    m->dedans = false;
    m->reprise = 0;
    memset(m->chaines, 0, sizeof m->chaines);
    for (int i = 0; i < 4; i++) m->efface[i] = 1;
    for (int i = 0; PIECES[i]; i++) {
        const Code *p = m->noyau->piece(m->noyau, reflow_texte(PIECES[i]));
        for (uint32_t k = 0; p && k < p->combien; k++) f[(p->fonctions[k].adresse & 0x1fffff) >> 2] = p->fonctions[k].f;
    }
    atomic_store(&m->arret, false);
    atomic_store(&m->tourne, true);
    /* Les appels du programme s'empilent aussi ici : une pile large */
    pthread_attr_t reglages;
    pthread_attr_init(&reglages);
    pthread_attr_setstacksize(&reglages, 32 << 20);
    m->lance = !pthread_create(&m->fil, &reglages, tourner, m);
    pthread_attr_destroy(&reglages);
    if (!m->lance) {
        atomic_store(&m->tourne, false);
        snprintf(m->dit, sizeof m->dit, "Il n'a pas pu être lancé.");
    }
}

static void machine_rendre(Machine *m) {
    machine_arreter(m);
    grand_rendre(m->grand);
    if (m->lecteur.image >= 0) close(m->lecteur.image);
    carte_fermer(&m->carte);
    if (m->c) {
        free(m->c->memoire);
        free(m->c->fonctions);
    }
    free(m->c);
    pthread_mutex_destroy(&m->verrou);
    pthread_mutex_destroy(&m->vitre);
    free(m->photo);
    free(m->brouillon);
    free(m);
}

static Machine *machine_neuve(const ReflowNoyau *noyau) {
    Machine *m = calloc(1, sizeof *m);
    if (!m) return NULL;
    m->noyau = noyau;
    m->lecteur.image = m->carte.fichier = -1;
    m->lecteur.son = &m->son;
    if (JEU) m->son.entree = reflow_son(noyau)->entree(noyau, reflow_texte("Console"));
    pthread_mutex_init(&m->verrou, NULL);
    pthread_mutex_init(&m->vitre, NULL);
    m->c = calloc(1, sizeof *m->c);
    if (m->c) {
        m->c->memoire = malloc(MEMOIRE + 8);
        m->c->fonctions = malloc(MEMOIRE / 4 * sizeof(Fonction));
    }
    if (m->c && m->c->memoire && m->c->fonctions) return m;
    machine_rendre(m);
    return NULL;
}
