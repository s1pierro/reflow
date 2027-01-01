/* Un minuteur : des molettes, un menu d'actions, et un fil qui met à jour l'applet chaque
 * seconde. À la fin, il sonne.
 *
 * Tant qu'il compte, il continue sans fenêtre : l'applet la rouvre. Il n'y en a qu'un à la fois.
 *
 * La durée démarrée est retenue : elle revient la prochaine fois qu'on l'ouvre.
 *
 * L'état garde l'heure de la fin, pas le temps qui reste : le minuteur continue si Reflow est
 * fermée puis relancée. */
#include "contrat.h"
#include <inttypes.h>
#include <pthread.h>
#include <stdio.h>
#include <time.h>

#define T reflow_texte

struct ReflowExemplaire {
    const ReflowNoyau *noyau;
    double minutes, secondes;
    pthread_t fil;
    pthread_mutex_t verrou;
    pthread_cond_t signal;
    /* Partagés avec le fil, sous le verrou : l'heure de la fin, 0 à l'arrêt ; et s'il doit
     * s'arrêter */
    int64_t fin;
    bool quitter;
    /* L'entrée et le son de la sonnerie ; et la sonnerie en cours, au fil seul */
    uint32_t entree, son, sonne;
};

/* La sonnerie s'arrête d'elle-même après ce temps, en secondes */
#define SONNERIE 30

/* Trois notes de cloche, puis un silence : de quoi se répéter */
static uint32_t faire_sonnerie(const ReflowNoyau *noyau) {
    enum { F = 24000, N = F * 2 };
    float *v = calloc(N, sizeof *v);
    if (!v) return 0;
    for (int k = 0; k < 3; k++) {
        const float hauteur = k == 2 ? 1318.5f : 1046.5f;
        for (int i = 0, j = k * F / 5; j < N; i++, j++) {
            const float t = (float)i / F, a = 6.2831853f * hauteur * t;
            /* Une cloche : des sons voisins qui ne s'accordent pas tout à fait, vite éteints */
            v[j] += 0.3f * fminf(t * 400, 1) * (expf(-5 * t) * sinf(a) + 0.5f * expf(-8 * t) * sinf(2.76f * a) + 0.25f * expf(-12 * t) * sinf(5.4f * a));
        }
    }
    const uint32_t son = reflow_son(noyau)->preparer(noyau, 0, v, N, 1, F);
    free(v);
    return son;
}

/* Le temps qui reste avant `fin` */
static void ecrire_reste(int64_t fin, char *t, size_t n) {
    const int64_t reste = fin - (int64_t)time(NULL);
    if (reste > 0) snprintf(t, n, "%" PRId64 ":%02" PRId64, reste / 60, reste % 60);
    else snprintf(t, n, "Terminé");
}

/* La ligne d'état, l'applet, et s'il continue sans fenêtre */
static void dire(const ReflowExemplaire *e) {
    char t[40] = "";
    if (e->fin) ecrire_reste(e->fin, t, sizeof t);
    e->noyau->ligne(e->noyau, T(t));
    if (e->fin) reflow_applet(e->noyau)->montrer(e->noyau, T("horloge"), T(t));
    else reflow_applet(e->noyau)->retirer(e->noyau);
    reflow_fenetre(e->noyau)->arriere_plan(e->noyau, e->fin != 0);
    e->noyau->reveiller();
}

static void *compter(void *p) {
    ReflowExemplaire *e = p;
    const ReflowSon *son = reflow_son(e->noyau);
    /* La fin attendue : déjà passée quand Reflow se relance, elle ne sonne pas */
    int64_t attendue = 0;
    pthread_mutex_lock(&e->verrou);
    while (!e->quitter) {
        dire(e);
        const int64_t ici = (int64_t)time(NULL);
        if (e->fin > ici) attendue = e->fin;
        const bool sonner = e->fin && e->fin == attendue && ici >= e->fin && ici < e->fin + SONNERIE;
        if (sonner && !e->sonne) e->sonne = son->jouer(e->noyau, e->entree, e->son, 1, 1, true);
        if (!sonner && e->sonne) {
            son->arreter(e->noyau, e->sonne);
            e->sonne = 0;
        }
        if (e->fin > ici || sonner) {
            /* Jusqu'à la seconde suivante, ou un signal */
            struct timespec t;
            clock_gettime(CLOCK_REALTIME, &t);
            t.tv_sec++;
            t.tv_nsec = 0;
            pthread_cond_timedwait(&e->signal, &e->verrou, &t);
        } else {
            pthread_cond_wait(&e->signal, &e->verrou);
        }
    }
    pthread_mutex_unlock(&e->verrou);
    return NULL;
}

static ReflowExemplaire *creer(const ReflowNoyau *noyau, ReflowTexte etat) {
    ReflowExemplaire *e = calloc(1, sizeof *e);
    if (!e) return NULL;
    e->noyau = noyau;
    e->minutes = (double)reflow_lire_entier(etat, "minutes", 3);
    e->secondes = (double)reflow_lire_entier(etat, "secondes", 0);
    e->fin = reflow_lire_entier(etat, "fin", 0);
    e->entree = reflow_son(noyau)->entree(noyau, T("Sonnerie"));
    e->son = faire_sonnerie(noyau);
    pthread_mutex_init(&e->verrou, NULL);
    pthread_cond_init(&e->signal, NULL);
    if (pthread_create(&e->fil, NULL, compter, e)) {
        free(e);
        return NULL;
    }
    reflow_fenetre(noyau)->minimum(noyau, 260, 160);
    reflow_surfaces(noyau)->decouper(noyau, T("page interface"));
    return e;
}

static void sauver(ReflowExemplaire *e, void (*ecrire)(void *sortie, ReflowTexte t), void *sortie) {
    char t[120];
    pthread_mutex_lock(&e->verrou);
    const int64_t fin = e->fin;
    pthread_mutex_unlock(&e->verrou);
    snprintf(t, sizeof t, "minutes = %.0f\nsecondes = %.0f\nfin = %" PRId64 "\n", e->minutes, e->secondes, fin);
    ecrire(sortie, T(t));
}

/* Le fil s'arrête avant que la mémoire ne soit rendue */
static void detruire(ReflowExemplaire *e) {
    pthread_mutex_lock(&e->verrou);
    e->quitter = true;
    pthread_cond_signal(&e->signal);
    pthread_mutex_unlock(&e->verrou);
    pthread_join(e->fil, NULL);
    pthread_cond_destroy(&e->signal);
    pthread_mutex_destroy(&e->verrou);
    free(e);
}

/* Depuis la notification */
static bool arreter(ReflowExemplaire *e) {
    pthread_mutex_lock(&e->verrou);
    e->fin = 0;
    /* Le fil le dira, et fera taire la sonnerie */
    pthread_cond_signal(&e->signal);
    pthread_mutex_unlock(&e->verrou);
    return true;
}

/* La fenêtre et le volet de l'applet montrent la même chose */
static void dessiner(ReflowExemplaire *e, const ReflowSurface *s) {
    static const ReflowTexte DUREES[] = { REFLOW_T("1 minute"), REFLOW_T("5 minutes"), REFLOW_T("10 minutes"), REFLOW_T("25 minutes") };
    static const double MINUTES[] = { 1, 5, 10, 25 };
    const ReflowInterface *ui = reflow_interface(e->noyau);
    pthread_mutex_lock(&e->verrou);
    const int64_t avant = e->fin;
    pthread_mutex_unlock(&e->verrou);
    int64_t fin = avant;
    if (fin) {
        char t[40];
        ecrire_reste(fin, t, sizeof t);
        ui->grand_texte(s, T(t), REFLOW_CENTRE);
        if (ui->bouton(s, T(fin > (int64_t)time(NULL) ? "Arrêter" : "D'accord"))) fin = 0;
    } else {
        ui->rangee(s, NULL, 2);
        ui->molettes(s, T("Durée"), T("min"), &e->minutes, 2, 0);
        ui->molettes(s, T(""), T("s"), &e->secondes, 2, 0);
        size_t choix = SIZE_MAX;
        if (ui->menu(s, T("Durées toutes prêtes"), DUREES, 4, &choix)) {
            e->minutes = MINUTES[choix];
            e->secondes = 0;
        }
        const int64_t duree = (int64_t)(e->minutes * 60 + e->secondes);
        if (ui->bouton_icone(s, T("lecture"), T("Démarrer")) && duree > 0) {
            fin = (int64_t)time(NULL) + duree;
            char t[60];
            snprintf(t, sizeof t, "minutes = %.0f\nsecondes = %.0f\n", e->minutes, e->secondes);
            e->noyau->retenir(e->noyau, T(t));
        }
    }
    if (fin != avant) {
        pthread_mutex_lock(&e->verrou);
        e->fin = fin;
        pthread_cond_signal(&e->signal);
        pthread_mutex_unlock(&e->verrou);
    }
}

static const ReflowModule MODULE = {
    .contrat = REFLOW_CONTRAT, .taille = sizeof MODULE,
    .creer = creer, .sauver = sauver, .detruire = detruire, .dessiner = dessiner, .arreter = arreter,
};

const ReflowModule *reflow_module(void) { return &MODULE; }
