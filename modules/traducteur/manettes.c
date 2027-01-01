/* Les manettes de la console, branchées sur celles de Reflow. Écrit par le Traducteur PS1. Le
 * programme leur parle octet par octet : il en envoie un, en reçoit un, et attend un accusé. Elles
 * se présentent comme des DualShock, sticks allumés. */

/* Les signaux d'interruption et les registres de la prise */
#define S_MANETTE 0x80u

typedef struct {
    /* Où en est l'échange, avec quelle prise, et ce que le programme y a dit */
    uint32_t rang;
    int prise;
    uint8_t ordre, choix;
    uint8_t reponse[8];
    /* L'octet reçu ; l'accusé, qui vient un peu plus tard, puis reste levé */
    uint8_t octet;
    bool recu, bientot, leve;
    /* Les réglages de chaque manette */
    struct { bool reglage, entre, sticks; uint8_t moteurs[6]; } m[2];
} Prises;

static void prises_neuves(Prises *p) {
    memset(p, 0, sizeof *p);
    for (int i = 0; i < 2; i++) {
        p->m[i].sticks = true;
        memset(p->m[i].moteurs, 0xff, 6);
    }
}

static uint8_t prises_stick(float v) { return (uint8_t)borner(128 + (int32_t)lrintf(v * 127.5f), 0, 255); }

/* Les boutons et les sticks tels que la console les lit : un bouton tenu vaut 0 */
static void prises_etat(const ReflowManette *m, bool sticks, uint8_t *o) {
    static const uint32_t ORDRE[16] = {
        REFLOW_SELECT, REFLOW_STICK_GAUCHE, REFLOW_STICK_DROIT, REFLOW_START, REFLOW_CROIX_HAUT, REFLOW_CROIX_DROITE, REFLOW_CROIX_BAS, REFLOW_CROIX_GAUCHE,
        REFLOW_GACHETTE_GAUCHE, REFLOW_GACHETTE_DROITE, REFLOW_EPAULE_GAUCHE, REFLOW_EPAULE_DROITE, REFLOW_BOUTON_HAUT, REFLOW_BOUTON_DROITE, REFLOW_BOUTON_BAS, REFLOW_BOUTON_GAUCHE,
    };
    uint32_t tenus = m->boutons, v = 0xffff;
    /* Sans ses sticks, la manette garde la croix : le stick gauche la remplace */
    if (!sticks) tenus |= (m->gy < -0.5f ? REFLOW_CROIX_HAUT : 0u) | (m->gy > 0.5f ? REFLOW_CROIX_BAS : 0u) | (m->gx < -0.5f ? REFLOW_CROIX_GAUCHE : 0u) | (m->gx > 0.5f ? REFLOW_CROIX_DROITE : 0u);
    for (int i = 0; i < 16; i++) if (tenus & ORDRE[i]) v &= ~(1u << i);
    if (!sticks) v |= 6;
    o[0] = (uint8_t)v;
    o[1] = (uint8_t)(v >> 8);
    o[2] = prises_stick(m->dx);
    o[3] = prises_stick(m->dy);
    o[4] = prises_stick(m->gx);
    o[5] = prises_stick(m->gy);
}

/* Les prises se remplissent avec les manettes branchées, dans l'ordre des joueurs : Reflow garde la
 * place d'une manette partie, et le joueur 2 peut être seul. */
static bool prises_manette(const ReflowNoyau *noyau, int prise, ReflowManette *m) {
    for (uint32_t n = 1; n <= 8; n++) if (reflow_manette(noyau, n, m) && !prise--) return true;
    return false;
}

/* Le programme envoie un octet */
static void prises_envoyer(Prises *p, const ReflowNoyau *noyau, uint8_t v, bool choisie, int prise) {
    const uint32_t n = p->rang++;
    p->octet = 0xff;
    p->recu = true;
    p->bientot = false;
    if (!choisie) {
        p->rang = 0;
        return;
    }
    if (n == 0) {
        /* 01 appelle la manette de cette prise ; 81, la carte mémoire, n'a personne */
        ReflowManette m;
        p->prise = prise;
        if (v != 0x01 || !prises_manette(noyau, prise, &m)) p->rang = 99;
        else prises_etat(&m, p->m[prise].sticks, p->reponse);
        p->bientot = p->rang == 1;
        return;
    }
    if (n >= 99 || p->prise != prise) {
        p->rang = 99;
        return;
    }
    const bool reglage = p->m[prise].reglage, sticks = p->m[prise].sticks;
    const uint32_t longueur = reglage || sticks ? 9 : 5;
    if (n == 1) {
        if (v != 0x42 && v != 0x43 && !(reglage && v >= 0x40 && v < 0x50)) {
            p->rang = 99;
            return;
        }
        p->ordre = v;
        p->octet = reglage ? 0xf3 : sticks ? 0x73 : 0x41;
        if (reglage && v != 0x42) {
            static const uint8_t ETAT[6] = { 1, 2, 0, 2, 1, 0 };
            memset(p->reponse, 0, 6);
            if (v == 0x45) memcpy(p->reponse, ETAT, 6);
            if (v == 0x45) p->reponse[2] = sticks;
            if (v == 0x47) p->reponse[2] = 2;
            if (v == 0x47) p->reponse[4] = 1;
            if (v == 0x4d) memcpy(p->reponse, p->m[prise].moteurs, 6);
        }
        p->bientot = true;
        return;
    }
    if (n == 2) {
        p->octet = 0x5a;
        p->bientot = true;
        return;
    }
    if (n >= longueur) {
        p->rang = 99;
        return;
    }
    p->octet = p->reponse[n - 3];
    if (n == 3) {
        p->choix = v;
        if (p->ordre == 0x43) p->m[prise].entre = v == 1;
        if (reglage && p->ordre == 0x46) {
            static const uint8_t A[2][6] = { { 0, 0, 1, 2, 0, 10 }, { 0, 0, 1, 1, 1, 20 } };
            if (v < 2) memcpy(p->reponse, A[v], 6);
        }
        if (reglage && p->ordre == 0x4c && v < 2) p->reponse[3] = v ? 7 : 4;
        if (reglage && p->ordre == 0x44 && v < 2) p->m[prise].sticks = v;
    }
    if (reglage && p->ordre == 0x4d) p->m[prise].moteurs[n - 3] = v;
    /* Le dernier octet n'a pas d'accusé */
    if (n + 1 < longueur) p->bientot = true;
    else if (p->ordre == 0x43) p->m[prise].reglage = p->m[prise].entre;
}

/* Le registre qui choisit la prise, et remet l'accusé à zéro */
static void prises_regler(Prises *p, uint32_t v) {
    if (v & 0x10) p->leve = false;
    if (v & 0x40) p->leve = p->recu = p->bientot = false;
    if (!(v & 2)) {
        p->rang = 0;
        p->bientot = false;
    }
}
