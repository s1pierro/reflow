/* La pièce `niveaux` : lit les cartes écrites dans `niveaux/`, un fichier texte chacune.
 *
 * Le jeu la rappelle chaque seconde : un fichier enregistré change l'île pendant la partie, sans
 * rien compiler. Une carte fautive laisse l'ancienne en place, et le menu dit pourquoi. */
#include "../commun.h"
#include <dirent.h>
#include <stdarg.h>
#include <stdio.h>
#include <sys/stat.h>

#define DOSSIER "/sdcard/Reflow/modules/jeu/niveaux"
/* Un fichier plus gros n'est pas un niveau */
#define GROS 16384

static bool dire(Niveau *n, int ligne, const char *quoi, ...) {
    va_list a;
    va_start(a, quoi);
    int l = ligne ? snprintf(n->faute, sizeof n->faute, "%s, ligne %d : ", n->fichier, ligne) : snprintf(n->faute, sizeof n->faute, "%s : ", n->fichier);
    if (l > 0 && (size_t)l < sizeof n->faute) vsnprintf(n->faute + l, sizeof n->faute - (size_t)l, quoi, a);
    va_end(a);
    return false;
}

/* Les octets du signe qui commence en `p` : une lettre accentuée en a plusieurs */
static int signe(const char *p) {
    int n = 1;
    while (n < 4 && ((unsigned char)p[n] & 0xC0) == 0x80) n++;
    return n;
}

static bool de_carte(char c) { return c == '~' || c == '@' || c == '*' || (c >= '0' && c <= '9') || (c >= 'a' && c <= 'i'); }

/* `cle = valeur` */
static bool reglage(Niveau *n, int ligne, char *l, char *egal) {
    char *fin = egal, *v = egal + 1;
    while (fin > l && fin[-1] == ' ') fin--;
    *fin = 0;
    while (*v == ' ') v++;
    if (strcmp(l, "nom") == 0) {
        size_t t = strlen(v);
        if (!t) return dire(n, ligne, "le nom est vide");
        if (t >= sizeof n->nom) return dire(n, ligne, "le nom est trop long");
        memcpy(n->nom, v, t + 1);
        return true;
    }
    if (strcmp(l, "ciel") == 0) {
        if (strlen(v) != 6 || strspn(v, "0123456789abcdefABCDEF") != 6) return dire(n, ligne, "le ciel est une couleur comme 8cbfeb");
        const unsigned long c = strtoul(v, NULL, 16);
        for (int k = 0; k < 3; k++) n->ciel[k] = (float)(c >> (16 - 8 * k) & 255) / 255;
        return true;
    }
    return dire(n, ligne, "« %.40s » n'est pas un réglage ; il y a nom et ciel", l);
}

/* Lit `t` dans `n`, qui garde son fichier et ses étoiles prises */
static bool lire(Niveau *n, char *t) {
    int ligne = 0, departs = 0, etoiles = 0;
    bool finie = false;
    n->large = n->haut = 0;
    memset(n->cases, '~', sizeof n->cases);
    const float clair[4] = { 0.55f, 0.75f, 0.92f, 1 };
    memcpy(n->ciel, clair, sizeof clair);
    /* Sans nom, celui du fichier */
    snprintf(n->nom, sizeof n->nom, "%.*s", (int)(strlen(n->fichier) - 4), n->fichier);
    for (char *l = t, *suite; l; l = suite) {
        suite = strchr(l, '\n');
        if (suite) *suite++ = 0;
        ligne++;
        size_t bout = strlen(l);
        while (bout && (l[bout - 1] == ' ' || l[bout - 1] == '\r' || l[bout - 1] == '\t')) l[--bout] = 0;
        if (*l == '#') continue;
        if (!*l) {
            finie = n->haut > 0;
            continue;
        }
        char *egal = strchr(l, '=');
        if (egal) {
            if (!reglage(n, ligne, l, egal)) return false;
            continue;
        }
        if (finie) return dire(n, ligne, "la carte est coupée par une ligne vide");
        if (n->haut == COTE) return dire(n, ligne, "la carte dépasse %d lignes", COTE);
        int i = 0;
        for (char *p = l; *p; p++, i++) {
            if (i == COTE) return dire(n, ligne, "la carte dépasse %d cases de large", COTE);
            if (!de_carte(*p)) return dire(n, ligne, "« %.*s » n'est pas une case", signe(p), p);
            if (*p == '@') {
                if (departs++) return dire(n, ligne, "il y a déjà un départ, « @ »");
                n->depart_i = i;
                n->depart_k = n->haut;
            }
            etoiles += *p == '*' || (*p >= 'a' && *p <= 'i');
            n->cases[n->haut][i] = *p;
        }
        if (i > n->large) n->large = i;
        n->haut++;
    }
    if (!n->haut) return dire(n, 0, "il n'y a pas de carte");
    if (!departs) return dire(n, 0, "il manque le départ, « @ »");
    if (!etoiles) return dire(n, 0, "il n'y a pas d'étoile");
    return true;
}

static void charger(Niveau *n, const char *chemin) {
    char *t = malloc(GROS + 1);
    FILE *f = t ? fopen(chemin, "rb") : NULL;
    size_t lus = f ? fread(t, 1, GROS + 1, f) : 0;
    if (f) fclose(f);
    Niveau *neuf = malloc(sizeof *neuf);
    if (t && neuf) {
        *neuf = *n;
        neuf->faute[0] = 0;
        bool bon;
        if (!f) bon = dire(neuf, 0, "impossible de l'ouvrir");
        else if (lus > GROS) bon = dire(neuf, 0, "trop gros pour un niveau");
        else {
            t[lus] = 0;
            bon = lire(neuf, t);
        }
        if (bon) {
            *n = *neuf;
            n->lisible = true;
        } else {
            memcpy(n->faute, neuf->faute, sizeof n->faute);
            if (!n->lisible) snprintf(n->nom, sizeof n->nom, "%s", n->fichier);
        }
    }
    free(neuf);
    free(t);
}

static int ranger(const void *a, const void *b) { return strcmp(((const Niveau *)a)->fichier, ((const Niveau *)b)->fichier); }

static bool relire(Jeu *j) {
    bool change = false, la[NIVEAUX] = { false };
    char chemin[sizeof DOSSIER + 90];
    DIR *d = opendir(DOSSIER);
    for (struct dirent *e; d && (e = readdir(d));) {
        const size_t t = strlen(e->d_name);
        struct stat s;
        if (e->d_name[0] == '.' || t < 5 || t >= sizeof j->niveaux[0].fichier || strcmp(e->d_name + t - 4, ".txt")) continue;
        snprintf(chemin, sizeof chemin, "%s/%s", DOSSIER, e->d_name);
        if (stat(chemin, &s) || !S_ISREG(s.st_mode)) continue;
        int k = 0;
        while (k < j->combien && strcmp(j->niveaux[k].fichier, e->d_name)) k++;
        if (k == NIVEAUX) continue;
        Niveau *n = &j->niveaux[k];
        if (k == j->combien) {
            memset(n, 0, sizeof *n);
            memcpy(n->fichier, e->d_name, t + 1);
            j->combien++;
        }
        la[k] = true;
        const long long date = (long long)s.st_mtim.tv_sec * 1000000000LL + s.st_mtim.tv_nsec;
        if (n->date == date && n->taille == s.st_size) continue;
        n->date = date;
        n->taille = s.st_size;
        charger(n, chemin);
        change = true;
    }
    if (d) closedir(d);
    /* Un fichier disparu garde ses étoiles : il peut revenir, le temps qu'on l'enregistre */
    for (int k = 0; k < j->combien; k++) {
        change |= j->niveaux[k].la != la[k];
        j->niveaux[k].la = la[k];
    }
    if (change) {
        char ici[sizeof j->niveaux[0].fichier] = "";
        if (j->actuel >= 0) memcpy(ici, j->niveaux[j->actuel].fichier, sizeof ici);
        qsort(j->niveaux, (size_t)j->combien, sizeof j->niveaux[0], ranger);
        for (int k = 0; j->actuel >= 0 && k < j->combien; k++) {
            if (strcmp(j->niveaux[k].fichier, ici) == 0) j->actuel = k;
        }
    }
    return change;
}

static const Niveaux FONCTIONS = { relire };
static const ReflowPiece PIECE = { REFLOW_CONTRAT, sizeof PIECE, REFLOW_T("niveaux"), &FONCTIONS };
const ReflowPiece *reflow_piece(void) { return &PIECE; }
