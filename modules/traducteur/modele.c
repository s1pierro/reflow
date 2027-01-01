/* La fenêtre d'un programme de PlayStation traduit : le lance, et dit ce qu'il demande à la console.
 * Écrit par le Traducteur PS1, qui le remplace à chaque traduction. */
#include "commun.h"
#include "programme.h"
#include "console.c"

#define T reflow_texte
/* Où l'essai range ses résultats : leur nombre, puis les nombres */
#define RESULTATS 0x100000
#define CAS 64

struct ReflowExemplaire {
    const ReflowNoyau *noyau;
    Machine *m;
    /* L'essai se lance tout seul ; un jeu, quand on le demande */
    bool demande, compare;
    size_t onglet;
    double ms_attendu;
    uint32_t attendus[CAS];
};

static ReflowExemplaire *creer(const ReflowNoyau *noyau, ReflowTexte etat) {
    (void)etat;
    ReflowExemplaire *e = calloc(1, sizeof *e);
    if (!e) return NULL;
    e->noyau = noyau;
    e->m = machine_neuve(noyau);
    e->demande = !JEU;
    reflow_surfaces(noyau)->decouper(noyau, T("page interface"));
    return e;
}

static void sauver(ReflowExemplaire *e, void (*ecrire)(void *sortie, ReflowTexte t), void *sortie) {
    (void)e;
    ecrire(sortie, T(""));
}

static void detruire(ReflowExemplaire *e) {
    if (e->m) machine_rendre(e->m);
    free(e);
}

static void virgules(char *t) {
    for (char *p = t; *p; p++) if (*p == '.' && p[1] >= '0' && p[1] <= '9') *p = ',';
}

static void comparer(ReflowExemplaire *e, const ReflowSurface *s, const ReflowInterface *ui, const Attendu *a) {
    if (!e->compare) {
        const double debut = horloge();
        a->calculer(e->attendus);
        e->ms_attendu = (horloge() - debut) * 1e3;
        e->compare = true;
    }
    char t[200];
    const uint8_t *r = e->m->c->memoire + RESULTATS;
    int bons = 0;
    for (int i = 0; i < a->combien; i++) bons += u32le(r + 4 + 4 * i) == e->attendus[i];
    snprintf(t, sizeof t, "%d sur %d", bons, a->combien);
    ui->grand_texte(s, T(t), REFLOW_CENTRE);
    snprintf(t, sizeof t, "Code traduit : %.1f ms. Le même, compilé pour la tablette : %.1f ms.", e->m->ms, e->ms_attendu);
    virgules(t);
    ui->paragraphe(s, T(t));
    ui->section(s, T("Obtenu, et attendu"));
    for (int i = 0; i < a->combien; i++) {
        const uint32_t o = u32le(r + 4 + 4 * i);
        snprintf(t, sizeof t, o == e->attendus[i] ? "%08x = %08x" : "%08x, et non %08x", o, e->attendus[i]);
        ui->ligne_icone(s, T(""), T(a->titres[i]), T(t), o != e->attendus[i]);
    }
}

/* Ce qu'il a demandé, et les dernières lignes du journal */
static void montrer(ReflowExemplaire *e, const ReflowSurface *s, const ReflowInterface *ui) {
    Machine *m = e->m;
    char t[200], d[80];
    const ReflowTexte noms[] = { REFLOW_T("Demandes"), REFLOW_T("Journal") };
    ui->onglets(s, noms, 2, &e->onglet);
    pthread_mutex_lock(&m->verrou);
    if (e->onglet == 0) {
        for (int i = 0; i < m->demandes_nombre; i++) {
            const Demande *x = &m->demandes[i];
            snprintf(d, sizeof d, "%llu fois%s", (unsigned long long)x->fois, x->sans_effet ? ", sans effet" : "");
            ui->ligne_icone(s, T(""), T(demande_nom(x, t, sizeof t)), T(d), false);
        }
    } else {
        ui->paragraphe(s, T("Les dernières lignes ; tout est dans donnees/journal.txt, dans le dossier de ce module."));
        for (int i = m->lignes > DERNIERES ? m->lignes - DERNIERES : 0; i < m->lignes; i++) ui->paragraphe(s, T(m->dernieres[i % DERNIERES]));
    }
    pthread_mutex_unlock(&m->verrou);
}

static void dessiner(ReflowExemplaire *e, const ReflowSurface *s) {
    const ReflowInterface *ui = reflow_interface(e->noyau);
    Machine *m = e->m;
    if (!m) {
        ui->paragraphe(s, T("Il n'y a pas assez de mémoire."));
        return;
    }
    if (e->demande) {
        e->demande = false;
        machine_lancer(m);
    }
    if (atomic_load(&m->tourne)) {
        ui->paragraphe(s, T("Il tourne…"));
        if (ui->bouton(s, T("Arrêter"))) atomic_store(&m->arret, true);
        if (JEU) montrer(e, s, ui);
        return;
    }
    const Attendu *a = e->noyau->piece(e->noyau, T("attendu"));
    if (!m->dit[0]) {
        char t[400];
        snprintf(t, sizeof t, "%d fonctions traduites. L'image, le son, les manettes et le disque ne sont pas encore là : le lancer montre seulement ce qu'il demande à la console.", FONCTIONS);
        ui->paragraphe(s, T(t));
    } else if (!a || !m->fini) ui->paragraphe(s, T(m->dit));
    if (a && m->fini) comparer(e, s, ui, a);
    if (ui->bouton(s, T(m->dit[0] ? "Relancer" : "Lancer"))) {
        e->demande = true;
        e->noyau->reveiller();
    }
    if (JEU && m->dit[0]) montrer(e, s, ui);
}

static const ReflowModule MODULE = {
    .contrat = REFLOW_CONTRAT, .taille = sizeof MODULE,
    .creer = creer, .sauver = sauver, .detruire = detruire, .dessiner = dessiner,
};

const ReflowModule *reflow_module(void) { return &MODULE; }
