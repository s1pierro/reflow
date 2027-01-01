/* Fait tourner un programme de PlayStation traduit : charge sa mémoire, appelle son entrée, et dit
 * ce qui s'est passé. Écrit par le Traducteur PS1, qui le remplace à chaque traduction.
 *
 * L'image, le son, les manettes et le disque ne sont pas encore là : seul l'essai se lance. */
#include "commun.h"
#include "programme.h"
#include <setjmp.h>
#include <stdio.h>
#include <time.h>

#define T reflow_texte
#define MEMOIRE 0x200000
/* De quoi finir l'essai, et s'arrêter bientôt si la traduction boucle */
#define TOURS 50000000
/* Où l'essai range ses résultats : leur nombre, puis les nombres */
#define RESULTATS 0x100000
#define CAS 64

struct ReflowExemplaire {
    const ReflowNoyau *noyau;
    Console *c;
    jmp_buf sortie;
    char dit[240];
    bool fait, fini;
    double ms, ms_attendu;
    uint32_t attendus[CAS];
};

static double horloge(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (double)t.tv_sec * 1e3 + (double)t.tv_nsec / 1e6;
}

/* ---- Ce que le code traduit demande à la console ---- */
#define FINIR(...) do { \
        ReflowExemplaire *e = c->hote; \
        snprintf(e->dit, sizeof e->dit, __VA_ARGS__); \
        longjmp(e->sortie, 1); \
    } while (0)

static void pause_(Console *c) { FINIR("Il tourne sans fin : arrêté après %d retours en arrière.", TOURS); }
static void inconnue(Console *c, uint32_t a) {
    if (a == 0xa0 || a == 0xb0 || a == 0xc0) FINIR("Il appelle le système de la console, %X:%02X, qui n'est pas encore là.", a, c->r[t1]);
    FINIR("Il appelle %08x, qui n'est pas traduite. Retour prévu : %08x.", a, c->r[ra]);
}
static void perdu(Console *c, uint32_t de, uint32_t vers) { FINIR("De %08x, il va à %08x : ce chemin n'est pas traduit.", de, vers); }
static void systeme(Console *c) { FINIR("Il demande au système le service %u, qui n'est pas encore là.", c->r[a0]); }
static void rupture(Console *c, uint32_t ou, uint32_t code) { FINIR("Il s'est arrêté lui-même en %08x, code %u.", ou, code >> 10 ? code >> 10 : code); }
static uint32_t lire_circuit(Console *c, uint32_t a, int n) { FINIR("Il lit %d octets en %08x : ce circuit n'est pas encore là.", n, a); }
static void ecrire_circuit(Console *c, uint32_t a, uint32_t v, int n) { FINIR("Il écrit %x, sur %d octets, en %08x : ce circuit n'est pas encore là.", v, n, a); }
static void gte(Console *c, uint32_t mot) { FINIR("Il demande un calcul 3D, %02x, qui n'est pas encore là.", mot & 63); }

static uint32_t u32le(const uint8_t *p) { return (uint32_t)p[0] | (uint32_t)p[1] << 8 | (uint32_t)p[2] << 16 | (uint32_t)p[3] << 24; }

/* Met l'exécutable en mémoire, comme le ferait la console. Rend son entrée, ou 0. */
static uint32_t charger(ReflowExemplaire *e) {
    Console *c = e->c;
    uint8_t tete[2048];
    FILE *f = fopen(DOSSIER "/donnees/programme.exe", "rb");
    if (!f || fread(tete, 1, sizeof tete, f) != sizeof tete) {
        if (f) fclose(f);
        snprintf(e->dit, sizeof e->dit, "Son programme ne se lit pas : traduisez-le encore.");
        return 0;
    }
    const uint32_t ou = u32le(tete + 24) & 0x1fffffff, taille = u32le(tete + 28);
    if (ou < MEMOIRE && taille <= MEMOIRE - ou) {
        const size_t lus = fread(c->memoire + ou, 1, taille, f);
        (void)lus;
    }
    fclose(f);
    c->r[gp] = u32le(tete + 20);
    c->r[sp] = c->r[fp] = u32le(tete + 48) + u32le(tete + 52);
    return u32le(tete + 16);
}

static void lancer(ReflowExemplaire *e) {
    Console *c = e->c;
    uint8_t *m = c->memoire;
    Fonction *f = c->fonctions;
    memset(c, 0, sizeof *c);
    memset(m, 0, MEMOIRE);
    memset(f, 0, MEMOIRE / 4 * sizeof *f);
    *c = (Console){ .memoire = m, .fonctions = f, .tours = TOURS, .pause = pause_, .inconnue = inconnue, .perdu = perdu, .systeme = systeme, .rupture = rupture,
        .lire_circuit = lire_circuit, .ecrire_circuit = ecrire_circuit, .gte = gte, .hote = e };
    e->fini = false;
    for (int i = 0; PIECES[i]; i++) {
        const Code *p = e->noyau->piece(e->noyau, T(PIECES[i]));
        for (uint32_t k = 0; p && k < p->combien; k++) f[(p->fonctions[k].adresse & 0x1fffff) >> 2] = p->fonctions[k].f;
    }
    const uint32_t entree = charger(e);
    if (!entree) return;
    const double debut = horloge();
    if (!setjmp(e->sortie)) {
        appeler(c, entree);
        e->fini = true;
    }
    e->ms = horloge() - debut;
}

/* ---- Le module ---- */
static ReflowExemplaire *creer(const ReflowNoyau *noyau, ReflowTexte etat) {
    (void)etat;
    ReflowExemplaire *e = calloc(1, sizeof *e);
    if (!e) return NULL;
    e->noyau = noyau;
    e->c = calloc(1, sizeof *e->c);
    if (e->c) {
        e->c->memoire = malloc(MEMOIRE + 8);
        e->c->fonctions = malloc(MEMOIRE / 4 * sizeof(Fonction));
    }
    reflow_surfaces(noyau)->decouper(noyau, T("page interface"));
    return e;
}

static void sauver(ReflowExemplaire *e, void (*ecrire)(void *sortie, ReflowTexte t), void *sortie) {
    (void)e;
    ecrire(sortie, T(""));
}

static void detruire(ReflowExemplaire *e) {
    if (e->c) {
        free(e->c->memoire);
        free(e->c->fonctions);
    }
    free(e->c);
    free(e);
}

static void dessiner(ReflowExemplaire *e, const ReflowSurface *s) {
    const ReflowInterface *ui = reflow_interface(e->noyau);
    char t[400];
    if (!SE_LANCE) {
        snprintf(t, sizeof t, "%s est traduit et compilé : %d fonctions. Il ne se lance pas encore : il lui manque l'image, le son, les manettes et le disque.", TITRE, FONCTIONS);
        ui->paragraphe(s, T(t));
        return;
    }
    if (!e->c || !e->c->memoire || !e->c->fonctions) {
        ui->paragraphe(s, T("Il n'y a pas assez de mémoire."));
        return;
    }
    const Attendu *a = e->noyau->piece(e->noyau, T("attendu"));
    if (!e->fait) {
        e->fait = true;
        lancer(e);
        if (a) {
            const double debut = horloge();
            a->calculer(e->attendus);
            e->ms_attendu = horloge() - debut;
        }
    }
    if (!e->fini) ui->paragraphe(s, T(e->dit));
    if (a) {
        const uint8_t *r = e->c->memoire + RESULTATS;
        int bons = 0;
        for (int i = 0; i < a->combien; i++) bons += u32le(r + 4 + 4 * i) == e->attendus[i];
        snprintf(t, sizeof t, "%d sur %d", bons, a->combien);
        ui->grand_texte(s, T(t), REFLOW_CENTRE);
        snprintf(t, sizeof t, "Code traduit : %.1f ms. Le même, compilé pour la tablette : %.1f ms.", e->ms, e->ms_attendu);
        for (char *p = t; *p; p++) if (*p == '.' && p[1] >= '0' && p[1] <= '9') *p = ',';
        ui->paragraphe(s, T(t));
        ui->section(s, T("Obtenu, et attendu"));
        for (int i = 0; i < a->combien; i++) {
            const uint32_t o = u32le(r + 4 + 4 * i);
            snprintf(t, sizeof t, o == e->attendus[i] ? "%08x = %08x" : "%08x, et non %08x", o, e->attendus[i]);
            ui->ligne_icone(s, T(""), T(a->titres[i]), T(t), o != e->attendus[i]);
        }
    } else if (e->fini) {
        snprintf(t, sizeof t, "Il a fini, en %.1f ms.", e->ms);
        ui->paragraphe(s, T(t));
    }
    if (ui->bouton(s, T("Relancer"))) e->fait = false;
}

static const ReflowModule MODULE = {
    .contrat = REFLOW_CONTRAT, .taille = sizeof MODULE,
    .creer = creer, .sauver = sauver, .detruire = detruire, .dessiner = dessiner,
};

const ReflowModule *reflow_module(void) { return &MODULE; }
