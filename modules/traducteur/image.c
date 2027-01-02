/* Le circuit d'image de la console : sa mémoire, ses copies, et ce que montre l'écran. Écrit par le
 * Traducteur PS1. Comme sur la console, tout se passe point par point, dans 1024 × 512 points de
 * 16 bits ; `tracer.c` y trace les formes. */

#define IL 1024
#define IH 512
#define ECRAN_L 720
#define ECRAN_H 512

typedef struct { uint32_t x, y, l, h, n; } Zone;
/* Ce que montre l'écran : où, et comment */
typedef struct { uint32_t depart, colonnes, lignes, mode; bool eteint; } Ecran;

typedef struct {
    uint16_t points[IL * IH];
    /* La commande qui arrive, mot par mot */
    uint32_t mots[16], recus, besoin;
    /* Une ligne brisée finit par un mot convenu ; son dernier point, et la couleur du suivant */
    bool brisee, teinte_lue;
    uint32_t brisee_op;
    struct { uint32_t teinte, place; } dernier;
    /* Une image qui entre, une autre qui sort */
    Zone entre, sort;
    /* Les réglages du dessin (e1 à e6), et ceux de l'écran */
    uint32_t reglages[8], sens, info;
    Ecran ecran;
    /* La vue est élargie : ce qui se calcule en 3D est resserré, et l'image montrée en 16/9 */
    bool large;
    /* Quelque chose a changé depuis la dernière photo de l'écran */
    bool change;
    /* La haute définition, si elle est là (`grand.c`) */
    struct Grand *grand;
} Image;

enum { D_RIEN, D_REMPLIR, D_COPIER, D_RECEVOIR, D_RENDRE, D_TRIANGLES, D_TRAITS, D_RECTANGLES, D_INCONNU };
static const char *const DESSINS[] = { "rien", "remplir une zone", "copier une zone", "recevoir une image", "rendre une image", "tracer des triangles", "tracer des traits", "tracer des rectangles", "commande inconnue" };

static void image_neuve(Image *i) {
    memset(i, 0, sizeof *i);
    i->ecran = (Ecran){ .colonnes = 0xc60260, .lignes = 0x49c28, .eteint = true };
    i->change = true;
}

/* Combien de mots a cette commande, le premier compris */
static uint32_t image_besoin(uint32_t op) {
    const uint32_t lisse = op >> 4 & 1, texture = op >> 2 & 1;
    switch (op >> 5) {
    case 0: return op == 2 ? 3 : 1;
    case 1: {
        const uint32_t coins = op & 8 ? 4 : 3;
        return 1 + coins + (texture ? coins : 0) + (lisse ? coins - 1 : 0);
    }
    case 2: return lisse ? 4 : 3;
    case 3: return 2 + texture + !(op >> 3 & 3);
    case 4: return 4;
    case 5: case 6: return 3;
    default: return 1;
    }
}

/* Un point reçu ou copié : les points protégés restent, si le programme l'a demandé */
static void image_poser(Image *i, uint32_t x, uint32_t y, uint16_t v) {
    uint16_t *p = &i->points[(y & (IH - 1)) * IL + (x & (IL - 1))];
    if (!(i->reglages[6] & 2 && *p & 0x8000)) *p = (uint16_t)(v | (i->reglages[6] & 1) << 15);
}

static Zone image_zone(uint32_t ou, uint32_t taille) {
    return (Zone){ ou & 1023, ou >> 16 & 511, ((taille & 0xffff) - 1 & 1023) + 1, ((taille >> 16) - 1 & 511) + 1, 0 };
}

#include "tracer.c"
#include "grand.c"

/* Combien de points montre l'écran. Rend false s'il est éteint. */
static bool image_taille(const Ecran *i, uint32_t *large, uint32_t *haut) {
    static const uint32_t PAS_[4] = { 10, 8, 5, 4 };
    const uint32_t x1 = i->colonnes & 0xfff, x2 = i->colonnes >> 12 & 0xfff, y1 = i->lignes & 0x3ff, y2 = i->lignes >> 10 & 0x3ff;
    if (i->eteint || x2 <= x1 || y2 <= y1) return false;
    const bool entrelace = (i->mode & 0x24) == 0x24;
    const uint32_t l = ((x2 - x1) / (i->mode & 0x40 ? 7 : PAS_[i->mode & 3]) + 2) & ~3u, h = (y2 - y1) << entrelace;
    *large = l > ECRAN_L ? ECRAN_L : l;
    *haut = h > ECRAN_H ? ECRAN_H : h;
    return l > 0;
}

/* Cet écran peut-il s'élargir ? Ni une vidéo, ni un menu, tracé avec deux fois plus de lignes. */
static bool image_elargie(const Ecran *i) { return !(i->mode & 0x10) && (i->mode & 0x24) != 0x24; }

/* On a dessiné dans cette zone : il faut une nouvelle photo si l'écran la montre. D'habitude le
 * programme dessine à côté, et ne montre son image qu'une fois finie. */
static void image_toucher(Image *i, uint32_t x1, uint32_t y1, uint32_t x2, uint32_t y2) {
    uint32_t l, h;
    if (i->change || !image_taille(&i->ecran, &l, &h)) return;
    /* Une vidéo range trois octets par point */
    if (i->ecran.mode & 0x10) l = l * 3 / 2 + 1;
    const uint32_t x = i->ecran.depart & 1023, y = i->ecran.depart >> 10 & 511;
    i->change = x + l > IL || y + h > IH || x2 >= IL || y2 >= IH || (x1 < x + l && x2 >= x && y1 < y + h && y2 >= y);
}
/* Une forme ne sort pas de la zone permise */
static void image_toucher_zone(Image *i) { image_toucher(i, i->reglages[3] & 1023, i->reglages[3] >> 10 & 511, i->reglages[4] & 1023, i->reglages[4] >> 10 & 511); }

static Toile image_toile(Image *i) { return (Toile){ i->points, i->points, i->reglages, 0, 1, 1, NULL }; }
/* La haute définition, si elle est en marche */
static Grand *image_grand(const Image *i) { return i->grand && i->grand->actif ? i->grand : NULL; }

/* Un trait, de son dernier point à celui-ci */
static void image_trait(Image *i, uint32_t op, uint32_t teinte, uint32_t place_) {
    Coin a = { 0 }, b = { 0 };
    const Toile o = image_toile(i);
    Grand *g = image_grand(i);
    t_teinte(&a, i->dernier.teinte);
    t_place(&o, &a, i->dernier.place);
    t_teinte(&b, teinte);
    t_place(&o, &b, place_);
    tracer_trait(&o, op, a, b);
    if (g) grand_trait(g, i->reglages, op, i->dernier.teinte, i->dernier.place, teinte, place_);
    i->dernier.teinte = teinte;
    i->dernier.place = place_;
    image_toucher_zone(i);
}

static int image_faire(Image *i) {
    const uint32_t *const t = i->mots, op = t[0] >> 24;
    const Toile o = image_toile(i);
    Grand *g = image_grand(i);
    switch (op >> 5) {
    case 0:
        if (op != 2) return D_RIEN;
        {
            const uint32_t x = t[1] & 0x3f0, y = t[1] >> 16 & 511, l = ((t[2] & 1023) + 15) & ~15u, h = t[2] >> 16 & 511;
            const uint16_t v = (uint16_t)((t[0] >> 3 & 31) | (t[0] >> 11 & 31) << 5 | (t[0] >> 19 & 31) << 10);
            for (uint32_t b = 0; b < h; b++) for (uint32_t a = 0; a < l; a++) i->points[((y + b) & (IH - 1)) * IL + ((x + a) & (IL - 1))] = v;
            if (g) grand_remplir(g, x, y, l, h, v);
            if (l && h) image_toucher(i, x, y, x + l - 1, y + h - 1);
        }
        return D_REMPLIR;
    case 1:
        if (g) grand_polygone(g, i->reglages, t, i->besoin);
        tracer_polygone(&o, t, NULL, NULL, false);
        image_toucher_zone(i);
        return D_TRIANGLES;
    case 2:
        i->dernier.teinte = t[0];
        i->dernier.place = t[1];
        image_trait(i, op, op & 16 ? t[2] : t[0], t[op & 16 ? 3 : 2]);
        return D_TRAITS;
    case 3:
        if (g) grand_rectangle(g, i->reglages, t, i->besoin);
        tracer_rectangle(&o, t);
        image_toucher_zone(i);
        return D_RECTANGLES;
    case 4: {
        const Zone de = image_zone(t[1], t[3]), vers = image_zone(t[2], t[3]);
        uint16_t ligne[IL];
        for (uint32_t b = 0; b < de.h; b++) {
            for (uint32_t a = 0; a < de.l; a++) ligne[a] = i->points[((de.y + b) & (IH - 1)) * IL + ((de.x + a) & (IL - 1))];
            for (uint32_t a = 0; a < de.l; a++) image_poser(i, vers.x + a, vers.y + b, ligne[a]);
        }
        if (g) grand_mots(g, G_COPIER, t + 1, 3);
        image_toucher(i, vers.x, vers.y, vers.x + vers.l - 1, vers.y + vers.h - 1);
        return D_COPIER;
    }
    case 5:
        i->entre = image_zone(t[1], t[2]);
        i->entre.n = i->entre.l * i->entre.h;
        return D_RECEVOIR;
    case 6:
        i->sort = image_zone(t[1], t[2]);
        i->sort.n = i->sort.l * i->sort.h;
        return D_RENDRE;
    default:
        if (op >= 0xe1 && op <= 0xe6) {
            i->reglages[op - 0xe0] = t[0] & 0xffffff;
            if (g) grand_mots(g, G_REGLAGE, (const uint32_t[]){ op - 0xe0, t[0] & 0xffffff }, 2);
            return D_RIEN;
        }
        return D_INCONNU;
    }
}

/* Un mot pour le dessin. Rend ce qu'il vient de commander, ou D_RIEN. */
static int image_dessin(Image *i, uint32_t v) {
    if (i->entre.n) {
        Zone *z = &i->entre;
        for (int k = 0; k < 2 && z->n; k++, v >>= 16) {
            const uint32_t rang = z->l * z->h - z->n--;
            image_poser(i, z->x + rang % z->l, z->y + rang / z->l, (uint16_t)v);
        }
        if (!z->n) {
            if (image_grand(i)) grand_recu(i->grand, i->points, z);
            image_toucher(i, z->x, z->y, z->x + z->l - 1, z->y + z->h - 1);
        }
        return D_RIEN;
    }
    if (i->brisee) {
        const bool lisse = i->brisee_op & 16;
        if (!i->teinte_lue && (v & 0xf000f000) == 0x50005000) i->brisee = false;
        else if (lisse && !i->teinte_lue) {
            i->mots[0] = v;
            i->teinte_lue = true;
        } else {
            image_trait(i, i->brisee_op, lisse ? i->mots[0] : i->dernier.teinte, v);
            i->teinte_lue = false;
        }
        return D_RIEN;
    }
    if (!i->recus) i->besoin = image_besoin(v >> 24);
    i->mots[i->recus++] = v;
    if (i->recus < i->besoin) return D_RIEN;
    i->recus = 0;
    const uint32_t op = i->mots[0] >> 24;
    i->brisee = op >> 5 == 2 && op & 8;
    i->brisee_op = op;
    i->teinte_lue = false;
    return image_faire(i);
}

/* Un mot pour l'écran */
static void image_ecran(Image *i, uint32_t v) {
    const uint32_t x = v & 0xffffff;
    switch (v >> 24 & 0x3f) {
    case 0x00:
        i->recus = i->entre.n = i->sort.n = i->sens = 0;
        i->brisee = false;
        memset(i->reglages, 0, sizeof i->reglages);
        for (uint32_t k = 0; k < 8 && image_grand(i); k++) grand_mots(i->grand, G_REGLAGE, (const uint32_t[]){ k, 0 }, 2);
        i->ecran = (Ecran){ .colonnes = 0xc60260, .lignes = 0x49c28, .eteint = true };
        break;
    case 0x01:
        i->recus = i->entre.n = 0;
        i->brisee = false;
        break;
    case 0x03: i->ecran.eteint = x & 1; break;
    case 0x04: i->sens = x & 3; return;
    case 0x05: i->ecran.depart = x; break;
    case 0x06: i->ecran.colonnes = x; break;
    case 0x07: i->ecran.lignes = x; break;
    case 0x08: i->ecran.mode = x; break;
    case 0x10:
        /* Ce que le circuit dit de lui-même ; 7 : sa version */
        i->info = (x & 7) == 7 ? 2 : (x & 7) >= 2 && (x & 7) <= 5 ? i->reglages[x & 7] & 0xfffff : i->info;
        return;
    default: return;
    }
    i->change = true;
}

static uint32_t image_etat(const Image *i) {
    const uint32_t e = i->reglages[1], m = i->ecran.mode;
    return (e & 0x7ff) | (i->reglages[6] & 3) << 11 | (m & 0x20 ? 0 : 1u << 13) | (e >> 11 & 1) << 15 | (m >> 6 & 1) << 16 | (m & 0x3f) << 17 | (uint32_t)i->ecran.eteint << 23
         | (i->sens ? 1u << 25 : 0) | 0x1c000000u | i->sens << 29;
}

static uint32_t image_lire(Image *i) {
    Zone *z = &i->sort;
    if (!z->n) return i->info;
    uint32_t v = 0;
    for (int k = 0; k < 2 && z->n; k++) {
        const uint32_t rang = z->l * z->h - z->n--;
        v |= (uint32_t)i->points[((z->y + rang / z->l) & (IH - 1)) * IL + ((z->x + rang % z->l) & (IL - 1))] << 16 * k;
    }
    return v;
}

/* La photo de l'écran : rouge, vert, bleu, opacité. `rapport` : sa largeur sur sa hauteur, telle
 * qu'un téléviseur la montrerait. Rend false si l'écran est éteint. `fois` : ces points
 * sont ceux de la haute définition, en tant de fois plus grand. */
static bool image_photo(const Ecran *i, const uint16_t *points, uint32_t fois, uint8_t *pixels, uint32_t *large, uint32_t *haut, float *rapport) {
    uint32_t l, h;
    if (!image_taille(i, &l, &h)) return false;
    const uint32_t x1 = i->colonnes & 0xfff, x2 = i->colonnes >> 12 & 0xfff, y1 = i->lignes & 0x3ff, y2 = i->lignes >> 10 & 0x3ff;
    const uint32_t il = IL * fois, ih = IH * fois, x0 = (i->depart & 1023) * fois, y0 = (i->depart >> 10 & 511) * fois;
    l *= fois;
    h *= fois;
    for (uint32_t y = 0; y < h; y++, pixels += 4 * l) {
        const uint16_t *s = points + (y0 + y) % ih * il;
        if (i->mode & 0x10) {
            /* Trois octets par point, à cheval sur ceux de 16 bits */
            for (uint32_t x = 0; x < l; x++) {
                for (uint32_t k = 0; k < 3; k++) {
                    const uint32_t o = x * 3 + k;
                    pixels[4 * x + k] = (uint8_t)(s[(x0 + (o >> 1)) % il] >> (o & 1) * 8);
                }
                pixels[4 * x + 3] = 255;
            }
            continue;
        }
        /* En deux morceaux, si la ligne passe le bout de la mémoire. Les quatre octets se font d'un
         * coup : le compilateur en traite plusieurs à la fois. */
        for (uint32_t x = 0; x < l;) {
            const uint32_t debut = (x0 + x) % il, n = l - x < il - debut ? l - x : il - debut;
            const uint16_t *restrict de = s + debut;
            uint32_t *restrict vers = (uint32_t *)(void *)pixels + x;
            for (uint32_t k = 0; k < n; k++) {
                const uint32_t v = de[k], c = (v & 31) | (v & 0x3e0) << 3 | (v & 0x7c00) << 6;
                vers[k] = 0xff000000u | c << 3 | (c >> 2 & 0x070707);
            }
            x += n;
        }
    }
    *large = l;
    *haut = h;
    *rapport = 4.0f / 3 * ((float)(x2 - x1) / 2560) / ((float)(y2 - y1) / (i->mode & 8 ? 256 : 240));
    return true;
}
