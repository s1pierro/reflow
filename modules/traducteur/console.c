/* Ce que le code traduit demande à la console, et ce qu'on lui répond. Écrit par le Traducteur PS1,
 * qui le remplace à chaque traduction ; `module.c` l'inclut.
 *
 * Il n'y a encore ni image, ni son, ni manettes, ni disque, ni interruptions. Le programme tourne
 * dans un fil, et chaque demande est notée : la première fois qu'elle vient d'un endroit, et trois
 * fois encore, dans `donnees/journal.txt` ; toutes, dans un compte. Une demande « sans effet »
 * a reçu une réponse plausible, mais rien n'a été fait. */
#include <pthread.h>
#include <setjmp.h>
#include <stdarg.h>
#include <stdatomic.h>
#include <stdio.h>
#include <time.h>

#define MEMOIRE 0x200000
/* Retours en arrière entre deux regards à l'horloge */
#define TOURS 1000000
/* En secondes : sans rien de neuf, puis en tout */
#define PATIENCE 5.0
#define DUREE 60.0
#define VUES 32768
#define DEMANDES 160
#define LIGNES 4000
#define DERNIERES 60
#define EVENEMENTS 32

enum { SYSTEME_ = 1, SERVICE, LECTURE, ECRITURE, CALCUL };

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
    uint32_t trame;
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
        for (int i = 0; i < EVENEMENTS; i++) {
            Evenement *x = &m->evenements[i];
            if (!x->pris || !x->permis || x->classe != c->r[a0] || x->genre != c->r[a1]) continue;
            if (x->mode == 0x1000 && x->fonction) appeler(c, x->fonction);
            else x->arrive = true;
        }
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
    case 0xb032: case 0xb042: avec_texte = true; v = n == 0x32 ? 0xffffffffu : 0; fait = false; break;
    case 0xb033: case 0xb034: case 0xb036: v = 0xffffffffu; fait = false; break;
    case 0xb035:
        /* Ce que le programme écrit pour qui le met au point */
        fait = x == 1;
        v = fait ? z : 0xffffffffu;
        break;
    /* Les tables du système, là où elles sont sur la console : des programmes vont y corriger le
     * système lui-même. Sans lui, leurs corrections tombent dans une mémoire que rien ne lit. */
    case 0xb056: v = 0x674; break;
    case 0xb057: v = 0x874; break;
    case 0xa072: break;
    default: fait = false;
    }
    if (table == 0xb0 && n >= 0x07 && n <= 0x0d) v = evenement(m, x, n, c);
    const uint32_t retour = r[ra];
    if (demander(c, SYSTEME_, table << 8 | n, table << 8 | n, !fait)) {
        if (n == 0x35 && fait) noter(m, "il écrit « %s »", texte_en(c, y, z, t, sizeof t));
        else if (avec_texte) noter(m, "%s(\"%s\", %x) = %x, depuis %08x, dans f_%08x%s", nom, texte_en(c, x, 80, t, sizeof t), y, v, retour - 8, dans(c, retour - 8), fait ? "" : " ; sans effet");
        else noter(m, "%s(%x, %x, %x, %x) = %x, depuis %08x, dans f_%08x%s", nom, x, y, z, r[a3], v, retour - 8, dans(c, retour - 8), fait ? "" : " ; sans effet");
    }
    if (table == 0xb0 && (n == 0x17 || n == 0x38)) FINIR(n == 0x38 ? "Il a demandé à s'arrêter." : "Il revient d'une interruption qui n'a pas eu lieu.");
    r[v0] = v;
}

static void inconnue(Console *c, uint32_t a) {
    const uint32_t p = a & 0x1fffffff;
    if (p == 0xa0 || p == 0xb0 || p == 0xc0) du_systeme(c, p, c->r[t1]);
    else FINIR("Il appelle %08x, qui n'est pas traduite. Retour prévu : %08x.", a, c->r[ra]);
}

static void systeme(Console *c) {
    const uint32_t n = c->r[a0], etat = c->cop0[12];
    if (n == 1) {
        c->r[v0] = (etat & 0x401) == 0x401;
        c->cop0[12] = etat & ~0x401u;
    } else if (n == 2) c->cop0[12] = etat | 0x401;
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

static uint32_t lire_circuit(Console *c, uint32_t a, int n) {
    Machine *m = c->hote;
    const uint32_t p = a & 0x1fffffff, k = circuit(p), mot = p & ~3u;
    const uint8_t *g = registre(m, p, n);
    uint32_t v = 0;
    if (g) memcpy(&v, g, (size_t)n);
    /* Ce que répondrait un circuit qui a tout fini aussitôt */
    if (k == TRANSFERTS && (mot & 15) == 8 && mot < 0x1f8010f0) v &= ~(0x01000000u >> (p & 3) * 8);
    else if (mot == 0x1f801814) v = (0x1c000000u | (m->trame ^= 0x80000000u)) >> (p & 3) * 8;
    else if (mot == 0x1f801810) v = 0;
    else if (k == MINUTEURS && (p & 15) == 0) {
        const double s = horloge() - m->debut, par_seconde = p == 0x1f801110 ? 15625 : 33868800;
        v = (uint32_t)(uint64_t)(s * par_seconde) & 0xffff;
    } else if (p == 0x1f801800) v = (v & 3) | 0x18;
    else if (k == DISQUE) v = 0;
    else if (p == 0x1f801dae) v = m->circuits[0xdaa] & 0x3f;
    else if (p == 0x1f801040) v = 0xff;
    else if (p == 0x1f801044) v = 5;
    if (n < 4) v &= (1u << n * 8) - 1;
    if (demander(c, LECTURE, k, p, k != MEMOIRES && k != INTERRUPTIONS)) noter(m, "lit %08x, %s : %x, après %08x, dans f_%08x", a, CIRCUITS[k], v, c->r[ra] - 8, dans(c, c->r[ra] - 8));
    return v;
}

static void ecrire_circuit(Console *c, uint32_t a, uint32_t v, int n) {
    Machine *m = c->hote;
    const uint32_t p = a & 0x1fffffff, k = circuit(p);
    uint8_t *g = registre(m, p, n);
    if (g) {
        uint32_t avant = 0;
        memcpy(&avant, g, (size_t)n);
        /* Écrire dans les demandes d'interruption efface celles dont le bit est à 0 */
        const uint32_t w = (p & ~3u) == 0x1f801070 ? avant & v : v;
        memcpy(g, &w, (size_t)n);
    }
    if (demander(c, ECRITURE, k, p, k != MEMOIRES && k != INTERRUPTIONS)) noter(m, "écrit %08x, %s : %x, après %08x, dans f_%08x", a, CIRCUITS[k], v, c->r[ra] - 8, dans(c, c->r[ra] - 8));
}

static const char *calcul_nom(uint32_t n) {
    static const char *const NOMS[64] = {
        [0x01] = "RTPS", [0x06] = "NCLIP", [0x0c] = "OP", [0x10] = "DPCS", [0x11] = "INTPL", [0x12] = "MVMVA", [0x13] = "NCDS", [0x14] = "CDP", [0x16] = "NCDT", [0x1b] = "NCCS", [0x1c] = "CC",
        [0x1e] = "NCS", [0x20] = "NCT", [0x28] = "SQR", [0x29] = "DCPL", [0x2a] = "DPCT", [0x2d] = "AVSZ3", [0x2e] = "AVSZ4", [0x30] = "RTPT", [0x3d] = "GPF", [0x3e] = "GPL", [0x3f] = "NCCT",
    };
    return NOMS[n & 63] ? NOMS[n & 63] : "inconnu";
}

static void gte(Console *c, uint32_t mot) {
    if (demander(c, CALCUL, mot & 63, mot & 0x1ffffff, true)) noter(c->hote, "calcul 3D %s (%x), après %08x, dans f_%08x ; sans effet", calcul_nom(mot), mot & 0x1ffffff, c->r[ra] - 8, dans(c, c->r[ra] - 8));
}

static void perdu(Console *c, uint32_t de, uint32_t vers) { FINIR("De %08x, il va à %08x : ce chemin n'est pas traduit.", de, vers); }
static void rupture(Console *c, uint32_t ou, uint32_t code) { FINIR("Il s'est arrêté lui-même en %08x, code %u.", ou, code >> 10 ? code >> 10 : code); }

/* Appelée de temps en temps par les boucles du programme */
static void pause_(Console *c) {
    Machine *m = c->hote;
    const double ici = horloge();
    c->tours = TOURS;
    if (atomic_load_explicit(&m->arret, memory_order_relaxed)) FINIR("Arrêté.");
    if (ici - m->neuf > PATIENCE) FINIR("Il tourne en rond : rien de neuf depuis %d secondes. Il en était après %08x, dans f_%08x.", (int)PATIENCE, c->r[ra] - 8, dans(c, c->r[ra] - 8));
    if (ici - m->debut > DUREE) FINIR("Arrêté après %d secondes. Il en était après %08x, dans f_%08x.", (int)DUREE, c->r[ra] - 8, dans(c, c->r[ra] - 8));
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
        m->debut = m->neuf = horloge();
        char t[200];
        snprintf(t, sizeof t, "%s, lancé en %08x", TITRE, entree);
        ecrire_ligne(m, t);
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
    memset(m->evenements, 0, sizeof m->evenements);
    memset(m->vues, 0, sizeof m->vues);
    memset(m->vues_fois, 0, sizeof m->vues_fois);
    m->vues_nombre = m->lignes = m->demandes_nombre = 0;
    m->fini = false;
    m->dit[0] = 0;
    m->reveil = m->ms = 0;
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
    if (m->c) {
        free(m->c->memoire);
        free(m->c->fonctions);
    }
    free(m->c);
    pthread_mutex_destroy(&m->verrou);
    free(m);
}

static Machine *machine_neuve(const ReflowNoyau *noyau) {
    Machine *m = calloc(1, sizeof *m);
    if (!m) return NULL;
    m->noyau = noyau;
    pthread_mutex_init(&m->verrou, NULL);
    m->c = calloc(1, sizeof *m->c);
    if (m->c) {
        m->c->memoire = malloc(MEMOIRE + 8);
        m->c->fonctions = malloc(MEMOIRE / 4 * sizeof(Fonction));
    }
    if (m->c && m->c->memoire && m->c->fonctions) return m;
    machine_rendre(m);
    return NULL;
}
