/* Un minuteur : des molettes, un menu d'actions, et un fil qui met à jour l'applet chaque
 * seconde, même si la fenêtre est réduite.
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
};

/* Le temps qui reste avant `fin` */
static void ecrire_reste(int64_t fin, char *t, size_t n) {
    const int64_t reste = fin - (int64_t)time(NULL);
    if (reste > 0) snprintf(t, n, "%" PRId64 ":%02" PRId64, reste / 60, reste % 60);
    else snprintf(t, n, "Terminé");
}

/* La ligne d'état et l'applet */
static void dire(const ReflowExemplaire *e) {
    char t[40] = "";
    if (e->fin) ecrire_reste(e->fin, t, sizeof t);
    e->noyau->ligne(e->noyau, T(t));
    if (e->fin) reflow_applet(e->noyau)->montrer(e->noyau, T("horloge"), T(t));
    else reflow_applet(e->noyau)->retirer(e->noyau);
    e->noyau->reveiller();
}

static void *compter(void *p) {
    ReflowExemplaire *e = p;
    pthread_mutex_lock(&e->verrou);
    while (!e->quitter) {
        dire(e);
        if (e->fin > (int64_t)time(NULL)) {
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
        ui->section(s, T("Il reste"));
        ui->paragraphe(s, T(t));
        if (ui->bouton(s, T(fin > (int64_t)time(NULL) ? "Arrêter" : "Recommencer"))) fin = 0;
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
        if (ui->bouton_icone(s, T("lecture"), T("Démarrer")) && duree > 0) fin = (int64_t)time(NULL) + duree;
    }
    if (fin != avant) {
        pthread_mutex_lock(&e->verrou);
        e->fin = fin;
        pthread_cond_signal(&e->signal);
        pthread_mutex_unlock(&e->verrou);
    }
}

static const ReflowModule MODULE = {
    REFLOW_CONTRAT, sizeof MODULE,
    REFLOW_T("minuteur"), REFLOW_T("Minuteur"), REFLOW_T("1"),
    creer, sauver, detruire, dessiner,
};

const ReflowModule *reflow_module(void) { return &MODULE; }
