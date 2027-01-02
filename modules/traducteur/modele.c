/* La fenêtre d'un programme de PlayStation traduit : le lance, et dit ce qu'il demande à la console.
 * Écrit par le Traducteur PS1, qui le remplace à chaque traduction. */
#include "commun.h"
#include "programme.h"
#include "console.c"

#define T reflow_texte
/* Où l'essai range ses résultats : leur nombre, puis les nombres */
#define RESULTATS 0x100000
#define CAS 64
/* Ce que la fenêtre retient : combien de fois plus fine est l'image, et si la vue est élargie, et porte plus loin */
#define DEFINITION "definition = "
#define LARGE ", 16/9"
#define LOIN ", loin"
#define PHARES ", phares"

struct ReflowExemplaire {
    const ReflowNoyau *noyau;
    Machine *m;
    /* L'essai se lance tout seul ; un jeu, quand on le demande */
    bool demande, compare;
    /* La définition choisie : 0 pour l'origine, puis 2, 3 et 4 fois */
    size_t definition;
    /* 0 : 4/3 ; 1 : 16/9 */
    size_t format;
    /* 0 : celle du jeu ; 1 : plus loin */
    size_t distance;
    /* 0 : la nuit du jeu ; 1 : de vrais phares */
    size_t nuit;
    char retenu[40];
    /* L'écran de la console : un carré, et l'image qu'on y pose */
    uint32_t carre;
    size_t onglet;
    double ms_attendu;
    uint32_t attendus[CAS];
};

static ReflowExemplaire *creer(const ReflowNoyau *noyau, ReflowTexte etat) {
    ReflowExemplaire *e = calloc(1, sizeof *e);
    if (!e) return NULL;
    e->noyau = noyau;
    e->m = machine_neuve(noyau);
    e->demande = !JEU;
    const ReflowTexte d = T(DEFINITION);
    e->definition = 1;
    if (etat.taille > d.taille && !memcmp(etat.debut, d.debut, d.taille)) {
        const int n = etat.debut[d.taille] - '1';
        if (n >= 0 && n < FOIS) e->definition = (size_t)n;
        char reste[40] = "";
        const size_t r = etat.taille - d.taille - 1;
        if (r && r < sizeof reste) memcpy(reste, etat.debut + d.taille + 1, r);
        e->format = strstr(reste, LARGE) != NULL;
        e->distance = strstr(reste, LOIN) != NULL;
        e->nuit = strstr(reste, PHARES) != NULL;
    }
    if (e->m) {
        atomic_store(&e->m->definition, (int)e->definition + 1);
        atomic_store(&e->m->large, e->format == 1);
        atomic_store(&e->m->loin, e->distance == 1);
        atomic_store(&e->m->nuit, e->nuit == 1);
    }
    if (JEU) {
        ReflowPoint p[4];
        for (int k = 0; k < 4; k++) {
            const float u = (float)(k & 1), v = (float)(k >> 1);
            p[k] = (ReflowPoint){ u, v, 0, 0, 0, 0, u, v, 255, 255, 255, 255 };
        }
        static const uint32_t N[6] = { 0, 1, 2, 2, 1, 3 };
        e->carre = reflow_graphique(noyau)->maillage(noyau, 0, p, 4, N, 6);
    }
    reflow_surfaces(noyau)->decouper(noyau, T(JEU ? "lignes(ecran graphique 3, page interface 2)" : "page interface"));
    return e;
}

static ReflowTexte retenu(ReflowExemplaire *e) {
    snprintf(e->retenu, sizeof e->retenu, DEFINITION "%d%s%s%s", (int)e->definition + 1, e->format ? LARGE : "", e->distance ? LOIN : "", e->nuit ? PHARES : "");
    return T(e->retenu);
}

static void sauver(ReflowExemplaire *e, void (*ecrire)(void *sortie, ReflowTexte t), void *sortie) {
    ecrire(sortie, retenu(e));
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

/* L'écran de la console, aussi grand que possible sans le déformer */
static void montrer_ecran(ReflowExemplaire *e, const ReflowSurface *s) {
    const ReflowGraphique *g = reflow_graphique(e->noyau);
    static const float NOIR[4] = { 0, 0, 0, 1 };
    Machine *m = e->m;
    float vue[16], ou[16], rapport = 0;
    uint32_t ecran = 0;
    if (m) {
        pthread_mutex_lock(&m->vitre);
        m->photo_donnee = false;
        if (m->photo_attend) donner_photo(m, m->photo);
        if (m->photo_l) rapport = m->photo_rapport;
        ecran = m->photo_ecran;
        pthread_mutex_unlock(&m->vitre);
    }
    reflow_camera_plate(vue, s->largeur, s->hauteur);
    if (!g->commencer(s, vue, NOIR, 1) || !ecran || !(rapport > 0)) return;
    const float l = fminf(s->largeur, s->hauteur * rapport), h = l / rapport;
    reflow_origine(ou);
    reflow_deplacer(ou, (s->largeur - l) / 2, (s->hauteur - h) / 2, 0);
    reflow_agrandir(ou, l, h, 1);
    g->dessiner(s, e->carre, REFLOW_NUANCEUR_TEXTURE, ou, NULL, ecran, NULL);
}

static void dessiner(ReflowExemplaire *e, const ReflowSurface *s) {
    if (reflow_est(s, "ecran")) {
        montrer_ecran(e, s);
        return;
    }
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
    if (JEU) {
        static const float PARTS[3] = { 1, 2, 1 };
        const ReflowTexte noms[FOIS] = { REFLOW_T("Origine"), REFLOW_T("2×"), REFLOW_T("3×"), REFLOW_T("4×") };
        const ReflowTexte formats[2] = { REFLOW_T("4/3"), REFLOW_T("16/9") };
        ui->rangee(s, PARTS, 3);
        ui->paragraphe(s, T("Définition"));
        if (ui->onglets(s, noms, FOIS, &e->definition)) {
            atomic_store(&m->definition, (int)e->definition + 1);
            e->noyau->retenir(e->noyau, retenu(e));
        }
        if (ui->onglets(s, formats, 2, &e->format)) {
            atomic_store(&m->large, e->format == 1);
            e->noyau->retenir(e->noyau, retenu(e));
        }
        if (distance_connue()) {
            const ReflowTexte distances[2] = { REFLOW_T("Origine"), REFLOW_T("Loin") }, nuits[2] = { REFLOW_T("Origine"), REFLOW_T("Phares") };
            ui->rangee(s, PARTS, 3);
            ui->paragraphe(s, T("Distance"));
            if (ui->onglets(s, distances, 2, &e->distance)) {
                atomic_store(&m->loin, e->distance == 1);
                e->noyau->retenir(e->noyau, retenu(e));
            }
            ui->paragraphe(s, T(""));
            ui->rangee(s, PARTS, 3);
            ui->paragraphe(s, T("Nuit"));
            if (ui->onglets(s, nuits, 2, &e->nuit)) {
                atomic_store(&m->nuit, e->nuit == 1);
                e->noyau->retenir(e->noyau, retenu(e));
            }
            ui->paragraphe(s, T(""));
        }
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
        snprintf(t, sizeof t, "%d fonctions traduites. Il se joue avec une manette.", FONCTIONS);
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
