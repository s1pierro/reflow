/* Le lecteur de disque de la console : ses commandes, ses réponses et ses secteurs, lus dans
 * l'image au rythme du vrai. Écrit par le Traducteur PS1, qui le remplace à chaque traduction ;
 * `console.c` l'inclut.
 *
 * Il répond en deux temps : « compris », puis « fait ». Chaque réponse attend que le programme ait
 * pris la précédente. Le son mêlé aux données va au circuit du son ; les pistes de musique, que lit
 * la commande Play, ne se jouent pas encore. */
#include <fcntl.h>
#include <unistd.h>

enum { DONNEES_ = 1, FAIT, COMPRIS, FINI_, ERREUR };
#define ATTENTES 8
#define SECTEUR 2352

typedef struct {
    double quand;
    uint8_t type, n, d[8];
} Reponse;

typedef struct {
    int image;
    Son *son;
    uint8_t choix, permis, drapeau;
    uint8_t parametres[16], reponse[8];
    int parametres_n, reponse_n, reponse_i;
    Reponse attentes[ATTENTES];
    int attentes_n;
    uint8_t mode, filtre_fichier, filtre_canal;
    /* Où aller, et où il en est, en secteurs depuis le début de l'image */
    uint32_t cible, ici;
    bool a_chercher, lit, joue;
    double prochain;
    uint8_t brut[SECTEUR];
    /* Ce que le programme est en train de prendre */
    uint8_t tampon[SECTEUR];
    uint32_t tampon_n, tampon_i;
    uint64_t secteurs, sons;
} Lecteur;

static uint32_t bcd(uint32_t n) { return n / 10 << 4 | n % 10; }
static uint32_t de_bcd(uint32_t n) { return (n >> 4) * 10 + (n & 15); }

/* Minutes, secondes et secteurs ; l'image commence à la deuxième seconde */
static void en_temps(uint32_t secteur, uint8_t *t) {
    t[0] = (uint8_t)bcd(secteur / 4500);
    t[1] = (uint8_t)bcd(secteur / 75 % 60);
    t[2] = (uint8_t)bcd(secteur % 75);
}

static uint8_t lecteur_etat(const Lecteur *l) { return 2 | (l->lit ? 0x20 : 0) | (l->joue ? 0x80 : 0); }

static void repondre(Lecteur *l, double quand, uint8_t type, int n, const uint8_t *d) {
    if (l->attentes_n >= ATTENTES) return;
    Reponse *r = &l->attentes[l->attentes_n++];
    *r = (Reponse){ .quand = quand, .type = type, .n = (uint8_t)n };
    memcpy(r->d, d, (size_t)n);
}

static void etat_dans(Lecteur *l, double quand, uint8_t type) {
    const uint8_t e = lecteur_etat(l);
    repondre(l, quand, type, 1, &e);
}

/* Le fichier du disque où se trouve ce secteur */
static const char *fichier_en(uint32_t s) {
    for (int i = 0; FICHIERS[i].nom; i++) if (s >= FICHIERS[i].secteur && s - FICHIERS[i].secteur < (FICHIERS[i].taille + 2047) / 2048) return FICHIERS[i].nom;
    return "un dossier, ou hors des fichiers";
}

static const char *const COMMANDES[0x20] = {
    [0x01] = "GetStat", [0x02] = "SetLoc", [0x03] = "Play", [0x06] = "ReadN", [0x07] = "MotorOn", [0x08] = "Stop", [0x09] = "Pause", [0x0a] = "Init", [0x0b] = "Mute", [0x0c] = "Demute",
    [0x0d] = "SetFilter", [0x0e] = "SetMode", [0x0f] = "GetParam", [0x10] = "GetLocL", [0x11] = "GetLocP", [0x13] = "GetTN", [0x14] = "GetTD", [0x15] = "SeekL", [0x16] = "SeekP",
    [0x19] = "Test", [0x1a] = "GetID", [0x1b] = "ReadS", [0x1e] = "ReadTOC",
};

/* Combien de pistes ; PISTES donne leurs débuts, puis la fin du disque */
static uint32_t pistes(void) {
    uint32_t n = 0;
    while (PISTES[n + 1]) n++;
    return n;
}

static void commander(Lecteur *l, uint8_t commande, double ici) {
    const double bientot = ici + 0.0003;
    const uint8_t *p = l->parametres;
    uint8_t d[8] = { lecteur_etat(l) };
    switch (commande) {
    case 0x02:
        l->cible = (de_bcd(p[0]) * 60 + de_bcd(p[1])) * 75 + de_bcd(p[2]);
        l->cible = l->cible < 150 ? 0 : l->cible - 150;
        l->a_chercher = true;
        etat_dans(l, bientot, COMPRIS);
        break;
    case 0x03: {
        const uint32_t n = l->parametres_n ? de_bcd(p[0]) : 0;
        if (n && n <= pistes()) l->ici = PISTES[n - 1];
        else if (l->a_chercher) l->ici = l->cible;
        l->a_chercher = l->lit = false;
        l->joue = true;
        l->prochain = ici + 0.02;
        etat_dans(l, bientot, COMPRIS);
        break;
    }
    case 0x06: case 0x1b:
        /* « Compris » dit l'état d'avant ; puis il cherche, et les secteurs arrivent */
        etat_dans(l, bientot, COMPRIS);
        l->prochain = ici + (l->a_chercher ? 0.02 : 0.007);
        if (l->a_chercher) l->ici = l->cible;
        l->a_chercher = l->joue = false;
        l->lit = true;
        break;
    case 0x07: case 0x1e:
        etat_dans(l, bientot, COMPRIS);
        etat_dans(l, ici + 0.02, FAIT);
        break;
    case 0x08: case 0x09:
        etat_dans(l, bientot, COMPRIS);
        disque_vider(l->son);
        l->lit = l->joue = false;
        etat_dans(l, ici + 0.01, FAIT);
        break;
    case 0x0a:
        l->lit = l->joue = l->a_chercher = false;
        l->mode = 0x20;
        l->attentes_n = 0;
        l->son->muet = false;
        disque_vider(l->son);
        etat_dans(l, bientot, COMPRIS);
        etat_dans(l, ici + 0.02, FAIT);
        break;
    case 0x0d:
        l->filtre_fichier = p[0];
        l->filtre_canal = p[1];
        etat_dans(l, bientot, COMPRIS);
        break;
    case 0x0e:
        l->mode = p[0];
        etat_dans(l, bientot, COMPRIS);
        break;
    case 0x0b: case 0x0c:
        l->son->muet = commande == 0x0b;
        etat_dans(l, bientot, COMPRIS);
        break;
    case 0x01: etat_dans(l, bientot, COMPRIS); break;
    case 0x0f:
        d[1] = l->mode;
        d[3] = l->filtre_fichier;
        d[4] = l->filtre_canal;
        repondre(l, bientot, COMPRIS, 5, d);
        break;
    case 0x10: repondre(l, bientot, COMPRIS, 8, l->brut + 12); break;
    case 0x11: {
        uint32_t n = 1;
        while (n < pistes() && l->ici >= PISTES[n]) n++;
        d[0] = (uint8_t)bcd(n);
        d[1] = 1;
        en_temps(l->ici - PISTES[n - 1], d + 2);
        en_temps(l->ici + 150, d + 5);
        repondre(l, bientot, COMPRIS, 8, d);
        break;
    }
    case 0x13:
        d[1] = 1;
        d[2] = (uint8_t)bcd(pistes());
        repondre(l, bientot, COMPRIS, 3, d);
        break;
    case 0x14: {
        /* La piste 0 est la fin du disque */
        const uint32_t n = de_bcd(p[0]);
        uint8_t t[3];
        if (n > pistes()) goto refus;
        en_temps(PISTES[n ? n - 1 : pistes()] + 150, t);
        d[1] = t[0];
        d[2] = t[1];
        repondre(l, bientot, COMPRIS, 3, d);
        break;
    }
    case 0x15: case 0x16:
        l->lit = l->joue = false;
        etat_dans(l, bientot, COMPRIS);
        l->ici = l->cible;
        l->a_chercher = false;
        etat_dans(l, ici + 0.02, FAIT);
        break;
    case 0x19:
        if (p[0] != 0x20) goto refus;
        repondre(l, bientot, COMPRIS, 4, (const uint8_t[]){ 0x94, 0x09, 0x19, 0xc0 });
        break;
    case 0x1a:
        etat_dans(l, bientot, COMPRIS);
        repondre(l, ici + 0.01, FAIT, 8, (const uint8_t[]){ 0x02, 0x00, 0x20, 0x00, 'S', 'C', 'E', 'E' });
        break;
    default:
    refus:
        d[0] |= 1;
        d[1] = 0x40;
        repondre(l, bientot, ERREUR, 2, d);
    }
    l->parametres_n = 0;
    memset(l->parametres, 0, sizeof l->parametres);
}

/* Lit le secteur où il en est, toujours sous sa forme entière */
static bool lire_secteur(Lecteur *l) {
    if (PISTES[1] > 0 && l->ici >= PISTES[1]) return false;
    if (PAS == SECTEUR) return pread(l->image, l->brut, SECTEUR, (off_t)l->ici * PAS) == SECTEUR;
    memset(l->brut, 0, SECTEUR);
    en_temps(l->ici + 150, l->brut + 12);
    l->brut[15] = 2;
    l->brut[18] = l->brut[22] = 8;
    return pread(l->image, l->brut + 24, 2048, (off_t)l->ici * PAS) == 2048;
}

static void prevenir(Lecteur *l, uint8_t type, int n, const uint8_t *d) {
    l->drapeau = type;
    l->reponse_n = n;
    l->reponse_i = 0;
    memset(l->reponse, 0, sizeof l->reponse);
    memcpy(l->reponse, d, (size_t)n);
}

/* Fait passer le temps. Rend true s'il vient de prévenir le programme. */
static bool lecteur_avancer(Lecteur *l, double ici) {
    if (l->drapeau) return false;
    if (l->attentes_n && l->attentes[0].quand <= ici) {
        const Reponse r = l->attentes[0];
        memmove(l->attentes, l->attentes + 1, (size_t)--l->attentes_n * sizeof r);
        prevenir(l, r.type, r.n, r.d);
        return true;
    }
    if (!l->lit || l->attentes_n || l->prochain > ici) return false;
    uint8_t e = lecteur_etat(l);
    if (!lire_secteur(l)) {
        l->lit = false;
        e = lecteur_etat(l);
        prevenir(l, FINI_, 1, &e);
        return true;
    }
    l->ici++;
    l->secteurs++;
    l->prochain += l->mode & 0x80 ? 1.0 / 150 : 1.0 / 75;
    /* Un peu de retard se rattrape : le son du disque n'attend pas */
    if (l->prochain < ici - 0.1) l->prochain = ici - 0.1;
    /* Le son mêlé aux données va au circuit du son, sans passer par le programme */
    const bool son = (l->brut[18] & 0x44) == 0x44, voulu = l->brut[16] == l->filtre_fichier && l->brut[17] == l->filtre_canal;
    if (l->brut[15] == 2 && son && (l->mode & 0x48) && ((l->mode & 0x40) || !voulu)) {
        l->sons++;
        if (l->mode & 0x40 && (voulu || !(l->mode & 0x08))) son_secteur(l->son, l->brut);
        return false;
    }
    prevenir(l, DONNEES_, 1, &e);
    return true;
}

static uint32_t lecteur_octet(Lecteur *l) { return l->tampon_i < l->tampon_n ? l->tampon[l->tampon_i++] : 0; }

static uint32_t lecteur_lire(Lecteur *l, uint32_t p) {
    switch (p & 3) {
    case 0: return l->choix | (l->parametres_n ? 0 : 0x08) | 0x10 | (l->reponse_i < l->reponse_n ? 0x20 : 0) | (l->tampon_i < l->tampon_n ? 0x40 : 0);
    case 1: return l->reponse_i < l->reponse_n ? l->reponse[l->reponse_i++] : 0;
    case 2: return lecteur_octet(l);
    default: return (l->choix & 1 ? l->drapeau : l->permis) | 0xe0u;
    }
}

/* Rend la commande reçue, ou 0 */
static uint8_t lecteur_ecrire(Lecteur *l, uint32_t p, uint8_t v) {
    if (!(p & 3)) {
        l->choix = v & 3;
        return 0;
    }
    switch ((p & 3) << 4 | l->choix) {
    case 0x10: return v;
    case 0x20:
        if (l->parametres_n < 16) l->parametres[l->parametres_n++] = v;
        break;
    case 0x21: l->permis = v & 31; break;
    /* Le volume du son du disque : de gauche à gauche, à droite, puis de droite à droite, à gauche */
    case 0x22: l->son->melange_voulu[0] = v; break;
    case 0x32: l->son->melange_voulu[1] = v; break;
    case 0x13: l->son->melange_voulu[2] = v; break;
    case 0x23: l->son->melange_voulu[3] = v; break;
    case 0x33:
        l->son->muet = v & 1;
        if (v & 0x20) memcpy(l->son->melange, l->son->melange_voulu, 4);
        break;
    case 0x30:
        if (v & 0x80) {
            /* Le programme veut le dernier secteur : ses données, ou presque tout */
            if (l->tampon_i >= l->tampon_n) {
                const uint32_t debut = l->mode & 0x20 ? 12 : l->brut[15] == 1 ? 16 : 24;
                l->tampon_n = l->mode & 0x20 ? 2340 : 2048;
                l->tampon_i = 0;
                memcpy(l->tampon, l->brut + debut, l->tampon_n);
            }
        } else l->tampon_n = l->tampon_i = 0;
        break;
    case 0x31:
        l->drapeau &= (uint8_t)~(v & 7);
        if (v & 0x40) l->parametres_n = 0;
        break;
    }
    return 0;
}

static void lecteur_neuf(Lecteur *l) {
    const int image = l->image;
    Son *son = l->son;
    memset(l, 0, sizeof *l);
    l->image = image;
    l->son = son;
    l->permis = 0x1f;
    l->mode = 0x20;
}
