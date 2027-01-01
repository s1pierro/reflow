/* Le contrat entre le noyau de Reflow et un module, en C et en C++ (docs/contrat.md).
 *
 * Reflow réécrit ce fichier ; vos sources, jamais. Depuis la version 1.0 de Reflow, le
 * contrat ne fait que grandir : ce qui marche continue de marcher. Pour commencer :
 * guide.md, à côté de ce fichier. */
#ifndef REFLOW_CONTRAT_H
#define REFLOW_CONTRAT_H
#include <math.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#define REFLOW_CONTRAT 5u

#ifdef __cplusplus
extern "C" {
#endif

/* Un texte UTF-8, sans zéro final, valable le temps de l'appel */
typedef struct {
    const char *debut;
    size_t taille;
} ReflowTexte;

/* À l'exemplaire du module : le noyau n'en connaît que l'adresse */
typedef struct ReflowExemplaire ReflowExemplaire;

/* Ce que le noyau offre à un exemplaire. Tout est permis depuis n'importe quel fil. */
typedef struct ReflowNoyau ReflowNoyau;
struct ReflowNoyau {
    uint32_t contrat, taille;
    /* Demande une nouvelle image */
    void (*reveiller)(void);
    /* La table de fonctions de la pièce en place, ou NULL. À redemander à chaque fois :
     * gardée, elle resterait celle de l'ancienne version. Les pièces du système ont un nom
     * en `reflow.` ; voir plus bas `reflow_surfaces`, `reflow_fenetre`, `reflow_applet`,
     * `reflow_interface`, `reflow_tnt`, `reflow_graphique`, `reflow_son`,
     * `reflow_reseau`, `reflow_fichiers`, `reflow_atelier`, `reflow_archives` et
     * `reflow_entrees`. */
    const void *(*piece)(const ReflowNoyau *noyau, ReflowTexte nom);
    /* La ligne d'état de l'exemplaire */
    void (*ligne)(const ReflowNoyau *noyau, ReflowTexte texte);
    /* Déclare l'exemplaire en panne : le noyau l'abandonne dès que l'appel en cours finit */
    void (*panne)(const ReflowNoyau *noyau, ReflowTexte raison);
    /* Donne les réglages de départ : l'état que recevra `creer` la prochaine fois qu'on ouvrira
     * ce module, même après une fermeture. Des lignes `clé = valeur`, comme dans `sauver`. Ils
     * remplacent les précédents, et sont communs à tous ses exemplaires. */
    void (*retenir)(const ReflowNoyau *noyau, ReflowTexte reglages);
};

/* Une surface de la fenêtre, à dessiner ; valable le temps de l'appel de `dessiner` */
typedef struct {
    uint32_t contrat, taille;
    /* Son nom dans l'arbre */
    ReflowTexte nom;
    /* En dp */
    float largeur, hauteur;
} ReflowSurface;

typedef struct {
    uint32_t contrat, taille;
    /* Ces trois-là, les options et les types se disent plutôt dans `module.json`, à côté du code,
     * qui l'emporte sur eux (`guide.md`) : laissez-les vides. `nom`, s'il est donné, est celui du
     * dossier du module. */
    ReflowTexte nom, titre, version;
    /* Rend NULL pour refuser */
    ReflowExemplaire *(*creer)(const ReflowNoyau *noyau, ReflowTexte etat);
    /* Donne l'état en appelant `ecrire`, en une ou plusieurs fois */
    void (*sauver)(ReflowExemplaire *e, void (*ecrire)(void *sortie, ReflowTexte t), void *sortie);
    void (*detruire)(ReflowExemplaire *e);
    /* Remplit une surface de la fenêtre. Appelée à chaque image, pour chaque surface ; NULL
     * pour un module sans fenêtre. */
    void (*dessiner)(ReflowExemplaire *e, const ReflowSurface *s);
    /* REFLOW_UNIQUE, ou rien */
    uint32_t options;
    /* Les types de fichiers qu'il ouvre : REFLOW_T("png jpg"), ou "*" pour tous ; ou rien */
    ReflowTexte ouvre;
    /* Le bouton « Arrêter » de la notification : met fin au travail annoncé par `arriere_plan`, et
     * le dit en le rappelant avec false. Rend false s'il ne sait pas le faire : Reflow ferme alors
     * l'exemplaire, comme si la fonction est NULL. */
    bool (*arreter)(ReflowExemplaire *e);
} ReflowModule;

/* Un seul exemplaire à la fois : l'ouvrir encore ramène sa fenêtre */
enum { REFLOW_UNIQUE = 1 };

/* `nom` est celui du fichier de la pièce ; `fonctions`, une table décrite dans `commun`,
 * dont chaque fonction reçoit d'abord le noyau */
typedef struct {
    uint32_t contrat, taille;
    ReflowTexte nom;
    const void *fonctions;
} ReflowPiece;

/* ---- Les pièces du système ---- */

/* `reflow.surfaces` */
typedef struct {
    uint32_t contrat, taille;
    /* Découpe la fenêtre de l'exemplaire en surfaces, et l'ouvre si elle ne l'est pas :
     * `colonnes(page interface 2, reglages interface)`. Rend false si l'arbre est illisible :
     * l'ancien reste en place, et le panneau Modules dit pourquoi. */
    bool (*decouper)(const ReflowNoyau *noyau, ReflowTexte arbre);
} ReflowSurfaces;

/* Comment se montre une fenêtre. Cachée : réduite, derrière un plein écran, ou Reflow n'est
 * pas à l'écran. */
enum { REFLOW_CACHEE = 0, REFLOW_VISIBLE, REFLOW_PLEIN_ECRAN };

/* `reflow.fenetre` */
typedef struct {
    uint32_t contrat, taille;
    /* La taille en dessous de laquelle la fenêtre n'est plus utilisable, en dp. Un souhait :
     * si la place manque, le noyau fait au mieux. */
    void (*minimum)(const ReflowNoyau *noyau, float largeur, float hauteur);
    /* Demande tout l'écran, ou le rend. La demande n'est écoutée que pendant un appel de
     * `dessiner` qui répond à une touche dans cette fenêtre ; le geste Retour en sort toujours. */
    void (*plein_ecran)(const ReflowNoyau *noyau, bool oui);
    /* Dit s'il y a un travail que fermer la fenêtre perdrait : Reflow demande confirmation */
    void (*non_enregistre)(const ReflowNoyau *noyau, bool oui);
    /* REFLOW_CACHEE, REFLOW_VISIBLE ou REFLOW_PLEIN_ECRAN */
    uint32_t (*vue)(const ReflowNoyau *noyau);
    /* Dit s'il y a un travail à continuer sans fenêtre : la fermer n'arrête alors pas
     * l'exemplaire. Peut changer à tout moment ; sans fenêtre, dire non le ferme. Montrez un
     * applet, pour qu'on le retrouve. */
    void (*arriere_plan)(const ReflowNoyau *noyau, bool oui);
} ReflowFenetre;

/* `reflow.applet` : une icône et un mot dans la barre du bas, même sans fenêtre, et depuis
 * n'importe quel fil. Les toucher ouvre un volet : la surface REFLOW_APPLET, que `dessiner`
 * remplit comme les autres. */
#define REFLOW_APPLET "applet"
typedef struct {
    uint32_t contrat, taille;
    /* Montre l'applet, ou le change. Les icônes sont celles de `bouton_icone` ; sans nom
     * d'icône, c'est celle du module. */
    void (*montrer)(const ReflowNoyau *noyau, ReflowTexte icone, ReflowTexte mot);
    void (*retirer)(const ReflowNoyau *noyau);
} ReflowApplet;

/* De quel côté se range un grand texte */
enum { REFLOW_GAUCHE = 0, REFLOW_CENTRE, REFLOW_DROITE };

/* Ce que rend un champ de texte : rien, le texte vient de changer, la touche Entrée */
enum { REFLOW_RIEN = 0, REFLOW_CHANGE, REFLOW_VALIDE };

/* Où l'on en est dans un texte long, en octets : ce qui est choisi, ou le curseur s'ils sont
 * égaux ; puis le début de la première ligne à l'écran et la fin de la dernière */
typedef struct {
    size_t debut, fin, haut, bas;
} ReflowEndroit;

/* `reflow.interface` : les éléments s'empilent de haut en bas, la surface défile s'ils
 * dépassent. Chacun répond sur place : true s'il vient d'être touché, ou si sa valeur vient
 * de changer. Il se reconnaît à son libellé, d'une image à l'autre. */
typedef struct {
    uint32_t contrat, taille;
    void (*section)(const ReflowSurface *s, ReflowTexte titre);
    void (*paragraphe)(const ReflowSurface *s, ReflowTexte texte);
    bool (*bouton)(const ReflowSurface *s, ReflowTexte libelle);
    /* Une icône est celle d'un usage, enregistrer, ou un fichier de Reflow/icones, actions/copier.
     * Toujours là : liste, reglages, aide, fermer, menu, plus, dossier, fichier, haut, modules,
     * horloge, lecture, pause, son, muet. Un nom inconnu montre un point d'interrogation. */
    bool (*bouton_icone)(const ReflowSurface *s, ReflowTexte icone, ReflowTexte libelle);
    bool (*interrupteur)(const ReflowSurface *s, ReflowTexte libelle, bool *valeur);
    bool (*curseur)(const ReflowSurface *s, ReflowTexte libelle, double *valeur, double min, double max);
    bool (*curseur_entier)(const ReflowSurface *s, ReflowTexte libelle, int64_t *valeur, int64_t min, int64_t max);
    /* Une ligne de liste, mise en évidence si elle est choisie */
    bool (*ligne)(const ReflowSurface *s, ReflowTexte libelle, bool choisie);
    bool (*onglets)(const ReflowSurface *s, const ReflowTexte *noms, size_t nombre, size_t *choisi);
    /* Un bouton rond qu'on saisit au centre, puis autour duquel on tourne : un anneau par
     * puissance de dix, dix crans par tour. `palier` est le plus petit (0.1 par exemple),
     * `nombre` combien il y en a. Sans bornes : -INFINITY, INFINITY (math.h). */
    bool (*potentiometre)(const ReflowSurface *s, ReflowTexte libelle, double *valeur, double palier, uint32_t nombre, double min, double max);
    /* Dans une surface graphique seulement, où les éléments se posent par-dessus l'image :
     * l'endroit des suivants, en dp, et leur largeur. */
    void (*placer)(const ReflowSurface *s, float x, float y, float largeur);
    /* Met les `nombre` éléments suivants côte à côte. `parts` : la largeur de chacun par rapport
     * aux autres ; NULL, toutes égales. */
    void (*rangee)(const ReflowSurface *s, const float *parts, size_t nombre);
    /* Un champ de texte d'une ligne ; voir `reflow_champ`, plus simple */
    uint32_t (*champ)(const ReflowSurface *s, ReflowTexte libelle, ReflowTexte texte, void (*ecrire)(void *sortie, ReflowTexte t), void *sortie);
    /* Un choix dans une liste qui se déplie. Pour des actions, où rien ne reste choisi, mettre
     * SIZE_MAX dans `choisi` à chaque appel ; true, il dit laquelle vient d'être touchée. */
    bool (*menu)(const ReflowSurface *s, ReflowTexte libelle, const ReflowTexte *noms, size_t nombre, size_t *choisi);
    /* Une valeur positive réglée chiffre par chiffre, comme un cadenas à code : `entiers`
     * chiffres, puis `decimales` après la virgule, neuf en tout au plus */
    bool (*molettes)(const ReflowSurface *s, ReflowTexte libelle, ReflowTexte unite, double *valeur, uint32_t entiers, uint32_t decimales);
    /* Un titre qui se déplie. Rend true tant qu'il est déplié, pas seulement à la touche */
    bool (*rubrique)(const ReflowSurface *s, ReflowTexte titre, bool *ouverte);
    /* Pose une question par-dessus tout tant que `demandee` est vrai, avec « Annuler » et `oui`.
     * Une réponse remet `demandee` à faux ; rend true si c'est oui. À appeler à chaque image,
     * hors d'une rubrique repliée. */
    bool (*confirmer)(const ReflowSurface *s, ReflowTexte question, ReflowTexte oui, bool *demandee);
    /* Un texte à lire de loin, deux fois et demie le texte courant : un résultat, une heure.
     * `alignement` : REFLOW_GAUCHE, REFLOW_CENTRE ou REFLOW_DROITE. Trop long pour la largeur, il
     * rétrécit, puis passe à la ligne. Vide, il garde sa place. */
    void (*grand_texte)(const ReflowSurface *s, ReflowTexte texte, uint32_t alignement);
    /* Un texte de plusieurs lignes ; voir `reflow_texte_long`, plus simple */
    bool (*texte_long)(const ReflowSurface *s, ReflowTexte libelle, ReflowTexte texte, uint32_t lignes, uint32_t options, void (*ecrire)(void *sortie, ReflowTexte t), void *sortie);
    /* Choisit ce qui est entre ces deux endroits du prochain `texte_long` de la surface, en
     * octets, et l'amène à l'écran. Égaux, le curseur s'y met et sa ligne se voit. À appeler une
     * fois, pas à chaque image. */
    void (*texte_aller)(const ReflowSurface *s, size_t debut, size_t fin);
    /* Une `ligne` avec une icône devant et un détail à droite ; vides, rien. Trop long, le libellé
     * finit par « … ». */
    bool (*ligne_icone)(const ReflowSurface *s, ReflowTexte icone, ReflowTexte libelle, ReflowTexte detail, bool choisie);
    /* Un `menu` avec une icône devant chaque nom ; vide, sa place reste. Autant d'icônes que de
     * noms. */
    bool (*menu_icones)(const ReflowSurface *s, ReflowTexte libelle, const ReflowTexte *icones, const ReflowTexte *noms, size_t nombre, size_t *choisi);
    /* Où l'on en est dans le dernier `texte_long` de la surface. À demander juste après lui ;
     * false s'il n'y en a pas. */
    bool (*texte_endroit)(const ReflowSurface *s, ReflowEndroit *endroit);
} ReflowInterface;

/* Les options d'un texte long, à additionner : numéroter les lignes ; des lettres toutes de même
 * largeur, pour du code. Entrée garde alors les espaces du début de la ligne. */
enum { REFLOW_NUMEROS = 1, REFLOW_CHASSE_FIXE = 2 };

/* `nature` d'un geste. Tap, appui et appui long : au lever, selon la durée du contact.
 * Annulation : le geste en cours ne compte pas (cinq doigts, ou module remplacé). */
enum {
    REFLOW_TAP = 1,
    REFLOW_APPUI,
    REFLOW_APPUI_LONG,
    REFLOW_SAISIE,    /* un doigt glisse */
    REFLOW_PINCEMENT, /* deux doigts */
    REFLOW_ANNULATION
};

/* `phase` d'un geste. Un tap, un appui, une annulation arrivent d'un coup, à leur fin. */
enum { REFLOW_DEBUT = 1, REFLOW_SUITE, REFLOW_FIN };

/* Les longueurs sont en dp, depuis le coin haut gauche de la surface ; les durées, en
 * secondes. `dx`, `dy`, `echelle` et `angle` disent ce qui a changé depuis le geste
 * précédent : il suffit de les ajouter, ou de multiplier. */
typedef struct {
    uint32_t nature, phase;
    float x, y;       /* le doigt, le curseur déporté, ou le milieu des deux doigts */
    float dx, dy;
    float vx, vy;     /* la vitesse d'une saisie, par seconde ; à la fin, celle du lancer */
    float x0, y0;     /* où il a commencé */
    float duree;
    float intensite;  /* d'un tap ou d'un appui : de 0 à 1, sa durée entre ses deux seuils */
    float precision;  /* le plus grand écart à son départ */
    float echelle;    /* le facteur d'un pincement ; 1 sinon */
    float angle;      /* en degrés, dans le sens des aiguilles d'une montre */
} ReflowGeste;

/* Un doigt posé ; `numero` est le même tant qu'il le reste */
typedef struct {
    int32_t numero;
    float x, y;
} ReflowDoigt;

/* Les options d'une zone : le curseur déporté, que le doigt ne cache pas ; ou les doigts tels
 * quels, sans gestes */
#define REFLOW_DEPORTE 1u
#define REFLOW_BRUTS 2u

/* `reflow.tnt` : les gestes d'une surface graphique, par zone. Chaque zone suit ses propres
 * doigts, et un doigt reste à celle où il s'est posé. À lire à chaque image : un geste non lu
 * est perdu. */
typedef struct {
    uint32_t contrat, taille;
    /* Déclare une zone, à chaque image ; la dernière déclarée est au-dessus. Sans aucune
     * déclaration, la zone 0 est la surface entière. */
    bool (*zone)(const ReflowSurface *s, uint32_t numero, float x, float y, float largeur, float hauteur, uint32_t options);
    /* Le geste suivant reçu par cette zone ; false s'il n'y en a plus */
    bool (*suivant)(const ReflowSurface *s, uint32_t numero, ReflowGeste *geste);
    /* Les doigts posés sur cette zone, `max` au plus ; rend leur nombre */
    size_t (*doigts)(const ReflowSurface *s, uint32_t numero, ReflowDoigt *doigts, size_t max);
} ReflowTnt;

/* Un point d'un maillage */
typedef struct {
    float x, y, z;
    float nx, ny, nz;   /* sa normale, vers l'extérieur ; nulle, il est en pleine lumière */
    float u, v;         /* sa place dans l'image : 0, 0 en haut à gauche, 1, 1 en bas à droite */
    uint8_t r, g, b, a; /* sa teinte, multipliée par la couleur du dessin ; 255 partout : blanc */
} ReflowPoint;

/* Les nuanceurs tout prêts : la couleur telle quelle ; éclairée ; éclairée, avec l'image */
#define REFLOW_NUANCEUR_UNI 1u
#define REFLOW_NUANCEUR_ECLAIRE 2u
#define REFLOW_NUANCEUR_TEXTURE 3u

/* Les options d'une image : des pixels nets, sans les adoucir ; et le bord étiré au lieu de
 * répéter l'image */
#define REFLOW_NET 1u
#define REFLOW_BORD 2u

/* `reflow.graphique` : le processeur graphique.
 *
 * Les quatre premières fonctions lui confient des choses, gardées sous un numéro. Elles servent
 * depuis n'importe quel fil. Un numéro de 0 en crée un nouveau, sinon il remplace le contenu
 * de celui donné. Elles rendent 0 en cas de refus ; la fenêtre dit pourquoi. À faire dans
 * `creer` : un exemplaire remplacé redonne tout, le noyau rend ce qu'avait l'ancien.
 *
 * Les autres décrivent l'image d'une surface, en entier à chaque appel : une ou plusieurs
 * passes, et dans chacune des maillages. Si rien n'a changé, elle n'est pas recalculée. */
typedef struct {
    uint32_t contrat, taille;
    /* `indices` : trois par triangle ; NULL, les points se suivent trois par trois */
    uint32_t (*maillage)(const ReflowNoyau *noyau, uint32_t numero, const ReflowPoint *points, size_t nombre, const uint32_t *indices, size_t combien);
    /* `pixels` : rouge, vert, bleu, opacité, ligne par ligne depuis le haut ; NULL pour une
     * image que `commencer_image` remplira */
    uint32_t (*image)(const ReflowNoyau *noyau, uint32_t numero, uint32_t largeur, uint32_t hauteur, const uint8_t *pixels, uint32_t options);
    /* Le nuanceur écrit dans `nuanceurs/<nom>.glsl`. Le fichier changé, « Compiler et charger »
     * le met en place sous le même numéro ; s'il est faux, l'ancien reste. */
    uint32_t (*nuanceur)(const ReflowNoyau *noyau, ReflowTexte nom);
    /* Rend un maillage, une image ou un nuanceur avant la fin de l'exemplaire */
    void (*liberer)(const ReflowNoyau *noyau, uint32_t numero);

    /* Commence l'image de la surface, vue par `camera` (16 nombres), sur un fond `ciel` (4).
     * Sans fond (NULL), la passe se dessine par-dessus la précédente : un viseur, une petite
     * carte. `finesse` : 1, ou moins pour une image plus petite, agrandie et plus rapide. */
    bool (*commencer)(const ReflowSurface *s, const float *camera, const float *ciel, float finesse);
    /* Commence une image calculée, qui servira ensuite comme n'importe quelle image */
    bool (*commencer_image)(const ReflowSurface *s, uint32_t image, const float *camera, const float *ciel);
    /* Dessine un maillage dans la passe commencée. `place` : 16 nombres, NULL pour l'origine ;
     * `couleur` : 4, NULL pour blanc ; `image` : 0 sans image ; `nombres` : 4, pour un nuanceur
     * du module, ou NULL. Ce qui est transparent se dessine en dernier. */
    bool (*dessiner)(const ReflowSurface *s, uint32_t maillage, uint32_t nuanceur, const float *place, const float *couleur, uint32_t image, const float *nombres);
    /* Demande l'image suivante sans attendre, et rend le temps écoulé depuis la précédente, en
     * secondes : 0 au début, 0,1 au plus. Une fois par image. */
    float (*animer)(const ReflowSurface *s);
} ReflowGraphique;

/* Trames par seconde d'un son continu. Une trame : deux nombres de -1 à 1, à gauche et à
 * droite. */
#define REFLOW_FREQUENCE 48000u

/* `reflow.son` : le mixeur. Un module y ouvre des entrées, que l'utilisateur règle dans la table
 * de mixage, et y joue des sons préparés ou y verse un son continu. Tout sert depuis n'importe
 * quel fil. En cas de refus, chaque fonction rend 0 et la fenêtre dit pourquoi ; jouer le
 * numéro 0 ne fait rien.
 *
 * Les entrées et les sons s'ouvrent dans `creer`, et se ferment avec l'exemplaire. Le son
 * continue quand la fenêtre est réduite. */
typedef struct {
    uint32_t contrat, taille;
    /* L'entrée de ce nom (« Musique », « Effets »), ouverte au premier appel ; seize au plus */
    uint32_t (*entree)(const ReflowNoyau *noyau, ReflowTexte nom);
    /* Le volume d'une entrée, de 0 à 1, et son équilibre, de -1 (à gauche) à 1 (à droite). Ceux
     * de l'utilisateur s'y ajoutent. */
    void (*regler)(const ReflowNoyau *noyau, uint32_t entree, float volume, float equilibre);
    /* Un son court, 60 secondes au plus, calculé par le module : des nombres de -1 à 1.
     * `voies` : 1, ou 2 pour gauche et droite tour à tour. `frequence` : trames par seconde.
     * `numero` : 0 en crée un, sinon il est remplacé. */
    uint32_t (*preparer)(const ReflowNoyau *noyau, uint32_t numero, const float *echantillons, size_t trames, uint32_t voies, uint32_t frequence);
    /* Le son du fichier `sons/<nom>.wav`. Le fichier changé, « Compiler et charger » le remplace
     * sous le même numéro ; s'il est faux, l'ancien reste. */
    uint32_t (*fichier)(const ReflowNoyau *noyau, ReflowTexte nom);
    /* Rend un son avant la fin de l'exemplaire ; s'il se joue, il va à son bout */
    void (*liberer)(const ReflowNoyau *noyau, uint32_t son);
    /* Joue un son préparé, une fois ou en boucle ; `volume`, de 0 à 1 ; `vitesse`, 1 pour tel
     * quel, 2 pour une octave plus haut. Rend de quoi l'arrêter. */
    uint32_t (*jouer)(const ReflowNoyau *noyau, uint32_t entree, uint32_t son, float volume, float vitesse, bool boucle);
    /* Éteint ce que `jouer` a commencé */
    void (*arreter)(const ReflowNoyau *noyau, uint32_t lecture);
    /* Verse la suite d'un son continu, sans attendre ; rend combien de trames ont tenu dans la
     * réserve d'une seconde. Un fil du module la garde un peu remplie : plus il y en a, moins il
     * risque un trou, et plus le son répond tard. */
    size_t (*verser)(const ReflowNoyau *noyau, uint32_t entree, const float *trames, size_t nombre);
    /* Ce qui attend encore dans cette réserve, en trames */
    size_t (*reste)(const ReflowNoyau *noyau, uint32_t entree);
} ReflowSon;

/* Où en est une connexion : le serveur n'a pas répondu ; ses données arrivent ; tout est arrivé,
 * il reste à lire jusqu'à zéro ; elle a échoué, ou s'est coupée */
enum { REFLOW_ATTEND = 0, REFLOW_RECOIT, REFLOW_FINIE, REFLOW_ECHEC };

/* `reflow.reseau` : lire une adresse d'Internet. Tout sert depuis n'importe quel fil. Une
 * connexion se ferme avec l'exemplaire, au plus tard. */
typedef struct {
    uint32_t contrat, taille;
    /* Demande une adresse `http://` ou `https://`, sans attendre ; rend le numéro de la
     * connexion, ou 0 si seize sont déjà ouvertes. `entetes` : des lignes `Nom: valeur` à
     * envoyer, ou rien. Les renvois sont suivis. */
    uint32_t (*ouvrir)(const ReflowNoyau *noyau, ReflowTexte adresse, ReflowTexte entetes);
    uint32_t (*etat)(const ReflowNoyau *noyau, uint32_t lien);
    /* Pourquoi elle a échoué */
    void (*erreur)(const ReflowNoyau *noyau, uint32_t lien, void (*ecrire)(void *sortie, ReflowTexte t), void *sortie);
    /* Un en-tête de la réponse, comme `Content-Type` ; majuscules ou non. false s'il manque. */
    bool (*entete)(const ReflowNoyau *noyau, uint32_t lien, ReflowTexte nom, void (*ecrire)(void *sortie, ReflowTexte t), void *sortie);
    /* Copie dans `tampon` la suite de ce qui est arrivé, et rend combien d'octets. S'il n'y a
     * rien, attend au plus `attente` millisecondes, 10000 au plus ; dans `dessiner`, donnez 0. */
    size_t (*lire)(const ReflowNoyau *noyau, uint32_t lien, uint8_t *tampon, size_t capacite, uint32_t attente);
    void (*fermer)(const ReflowNoyau *noyau, uint32_t lien);
} ReflowReseau;

/* `reflow.fichiers` : faire ouvrir un fichier par un autre module, ou en recevoir un */
typedef struct {
    uint32_t contrat, taille;
    /* Les modules qui ouvrent ce fichier, d'après son type : une ligne `nom = titre` pour
     * chacun, le plus précis d'abord. `ecrire` est appelée une fois. */
    void (*ouvreurs)(const ReflowNoyau *noyau, ReflowTexte chemin, void (*ecrire)(void *sortie, ReflowTexte t), void *sortie);
    /* Ouvre ce fichier avec ce module : sa fenêtre qui le montre déjà passe devant, sinon il en
     * ouvre une. La demande n'est écoutée que pendant un appel de `dessiner` qui répond à une
     * touche dans cette fenêtre. false si ce module ne l'ouvre pas. */
    bool (*ouvrir)(const ReflowNoyau *noyau, ReflowTexte chemin, ReflowTexte module);
    /* Le fichier qu'un autre module lui demande d'ouvrir, une seule fois ; false s'il n'y en a
     * pas. À lire dans `dessiner` : la fenêtre peut être neuve, ou déjà ouverte. */
    bool (*recu)(const ReflowNoyau *noyau, void (*ecrire)(void *sortie, ReflowTexte t), void *sortie);
    /* Dit quel fichier montre la fenêtre, à chaque fois qu'il change ; vide pour aucun. C'est ce
     * qui évite d'ouvrir deux fois le même. */
    void (*montre)(const ReflowNoyau *noyau, ReflowTexte chemin);
} ReflowFichiers;

enum { REFLOW_TRAVAILLE = 0, REFLOW_TRAVAIL_FINI, REFLOW_TRAVAIL_ECHEC };

/* `reflow.archives` : les archives `.zip`, `.tar` et `.tar.gz`, depuis Reflow 2.13. Tout sert
 * depuis n'importe quel fil. Chaque travail se fait dans un fil de Reflow : il rend aussitôt un
 * numéro, ou 0 si quatre sont déjà ouverts. Rien n'est jamais écrasé, et un travail qui échoue ou
 * qu'on ferme efface ce qu'il avait commencé. Il se ferme avec l'exemplaire, au plus tard. Les
 * chemins sont entiers. */
typedef struct {
    uint32_t contrat, taille;
    /* Lit les noms de tout ce que contient l'archive, sans rien écrire ; voir `contenu` */
    uint32_t (*lister)(const ReflowNoyau *noyau, ReflowTexte archive);
    /* Déplie l'archive dans ce dossier, qui ne doit pas exister. Il ne prend son nom qu'une fois
     * complet. Une archive dont un fichier sortirait du dossier est refusée. */
    uint32_t (*extraire)(const ReflowNoyau *noyau, ReflowTexte archive, ReflowTexte dossier);
    /* Met un fichier ou un dossier dans un `.zip`, qui ne doit pas exister */
    uint32_t (*compresser)(const ReflowNoyau *noyau, ReflowTexte quoi, ReflowTexte archive);
    uint32_t (*etat)(const ReflowNoyau *noyau, uint32_t travail);
    /* Rend la part faite, de 0 à 1 ; écrit les fichiers et les octets traités, sauf dans NULL */
    float (*avance)(const ReflowNoyau *noyau, uint32_t travail, uint32_t *fichiers, uint64_t *octets);
    /* Pourquoi il a échoué ; fini, ce qu'il a laissé de côté, ou rien */
    void (*message)(const ReflowNoyau *noyau, uint32_t travail, void (*ecrire)(void *sortie, ReflowTexte t), void *sortie);
    /* Ce que `lister` a trouvé jusqu'ici : une ligne `taille nom` pour chacun. Le nom d'un dossier
     * finit par `/`. `ecrire` est appelée une fois. */
    void (*contenu)(const ReflowNoyau *noyau, uint32_t travail, void (*ecrire)(void *sortie, ReflowTexte t), void *sortie);
    /* Oublie ce travail, et l'arrête s'il n'est pas fini */
    void (*fermer)(const ReflowNoyau *noyau, uint32_t travail);
} ReflowArchives;

/* Les boutons d'une manette, par leur place : A, B, X et Y en changent selon les marques. Chacun est
 * un bit de `boutons`. */
enum {
    REFLOW_CROIX_HAUT = 1,
    REFLOW_CROIX_BAS = 1 << 1,
    REFLOW_CROIX_GAUCHE = 1 << 2,
    REFLOW_CROIX_DROITE = 1 << 3,
    /* Les quatre boutons de droite : A, B, X, Y, ou croix, rond, carré, triangle */
    REFLOW_BOUTON_BAS = 1 << 4,
    REFLOW_BOUTON_DROITE = 1 << 5,
    REFLOW_BOUTON_GAUCHE = 1 << 6,
    REFLOW_BOUTON_HAUT = 1 << 7,
    /* L1 et R1, puis L2 et R2, enfoncées à moitié au moins */
    REFLOW_EPAULE_GAUCHE = 1 << 8,
    REFLOW_EPAULE_DROITE = 1 << 9,
    REFLOW_GACHETTE_GAUCHE = 1 << 10,
    REFLOW_GACHETTE_DROITE = 1 << 11,
    /* Les sticks s'enfoncent aussi */
    REFLOW_STICK_GAUCHE = 1 << 12,
    REFLOW_STICK_DROIT = 1 << 13,
    REFLOW_SELECT = 1 << 14,
    REFLOW_START = 1 << 15,
    /* Android le garde souvent pour lui */
    REFLOW_ACCUEIL = 1 << 16
};

/* Une manette, telle qu'elle est à cette image */
typedef struct {
    uint32_t boutons; /* tenus */
    uint32_t appuis;  /* enfoncés depuis l'image précédente, même déjà lâchés */
    /* Le stick gauche, puis le droit : de -1 à 1, vers la droite et vers le bas ; au repos,
     * exactement 0 */
    float gx, gy, dx, dy;
    float gachette_gauche, gachette_droite; /* de 0 à 1 */
} ReflowManette;

/* `reflow.entrees` : les manettes, depuis Reflow 2.14. Sert depuis n'importe quel fil. Les joueurs
 * se comptent à partir de 1. Seule la fenêtre active reçoit les manettes ; les autres les voient au
 * repos. Elle se redessine quand l'une change. Dès qu'un module en lit une, son bouton droit ne fait
 * plus « Retour ». */
typedef struct {
    uint32_t contrat, taille;
    /* Le plus grand numéro de joueur dont la manette est branchée, ou 0. Une manette garde le sien
     * quand elle revient : il peut en manquer entre deux. */
    uint32_t (*manettes)(const ReflowNoyau *noyau);
    /* Lit la manette de ce joueur ; false si elle n'est pas branchée. `taille` : sizeof *m. Voir
     * `reflow_manette`. */
    bool (*manette)(const ReflowNoyau *noyau, uint32_t numero, ReflowManette *m, size_t taille);
    /* Le nom que se donne cette manette, ou rien. `ecrire` est appelée une fois. */
    void (*nom)(const ReflowNoyau *noyau, uint32_t numero, void (*ecrire)(void *sortie, ReflowTexte t), void *sortie);
} ReflowEntrees;

enum { REFLOW_PAS_COMPILE, REFLOW_EN_COURS, REFLOW_COMPILE, REFLOW_ERREUR };

/* `reflow.atelier` : compiler un module */
typedef struct {
    uint32_t contrat, taille;
    /* Le module auquel appartient ce fichier ; false s'il n'est pas dans le dossier des modules */
    bool (*module)(const ReflowNoyau *noyau, ReflowTexte chemin, void (*ecrire)(void *sortie, ReflowTexte t), void *sortie);
    /* Compile ce module, et lui seul, puis le remplace à chaud. La demande n'est écoutée que
     * pendant un appel de `dessiner` qui répond à une touche dans cette fenêtre. false s'il
     * n'existe pas. */
    bool (*compiler)(const ReflowNoyau *noyau, ReflowTexte module);
    /* Où en est sa dernière compilation : REFLOW_EN_COURS… `passage` change à chacune ; il peut
     * être NULL. `ecrire` est appelée une fois : compilé, de quoi le dire ; en erreur, une ligne
     * par erreur, `chemin`, `ligne`, `colonne` et `message` séparés par des tabulations. Ligne et
     * colonne partent de 1, en caractères ; 0 et un chemin vide si l'endroit est inconnu. La
     * fenêtre se redessine quand cela change. */
    uint32_t (*resultat)(const ReflowNoyau *noyau, ReflowTexte module, uint32_t *passage, void (*ecrire)(void *sortie, ReflowTexte t), void *sortie);
} ReflowAtelier;

/* `reflow.icones` : quelle icône pour un fichier */
typedef struct {
    uint32_t contrat, taille;
    /* Le nom de l'icône d'un fichier, d'après son type, ou d'un dossier, à donner à `ligne_icone`
     * ou à `bouton_icone`. Le fichier n'est pas ouvert, et peut ne pas exister. `ecrire` est
     * appelée une fois. */
    void (*fichier)(const ReflowNoyau *noyau, ReflowTexte chemin, bool dossier, void (*ecrire)(void *sortie, ReflowTexte t), void *sortie);
} ReflowIcones;

/* Le seul symbole cherché : l'un dans un module, l'autre dans une pièce */
const ReflowModule *reflow_module(void);
const ReflowPiece *reflow_piece(void);

/* ---- Commodités ---- */

/* Un texte écrit entre guillemets, dans une table */
#define REFLOW_T(s) { s, sizeof(s) - 1 }

static inline ReflowTexte reflow_texte(const char *s) {
    ReflowTexte t = { s, strlen(s) };
    return t;
}

static inline const ReflowSurfaces *reflow_surfaces(const ReflowNoyau *noyau) {
    return (const ReflowSurfaces *)noyau->piece(noyau, reflow_texte("reflow.surfaces"));
}

static inline const ReflowFenetre *reflow_fenetre(const ReflowNoyau *noyau) {
    return (const ReflowFenetre *)noyau->piece(noyau, reflow_texte("reflow.fenetre"));
}

static inline const ReflowApplet *reflow_applet(const ReflowNoyau *noyau) {
    return (const ReflowApplet *)noyau->piece(noyau, reflow_texte("reflow.applet"));
}

static inline const ReflowInterface *reflow_interface(const ReflowNoyau *noyau) {
    return (const ReflowInterface *)noyau->piece(noyau, reflow_texte("reflow.interface"));
}

static inline const ReflowTnt *reflow_tnt(const ReflowNoyau *noyau) {
    return (const ReflowTnt *)noyau->piece(noyau, reflow_texte("reflow.tnt"));
}

static inline const ReflowGraphique *reflow_graphique(const ReflowNoyau *noyau) {
    return (const ReflowGraphique *)noyau->piece(noyau, reflow_texte("reflow.graphique"));
}

static inline const ReflowSon *reflow_son(const ReflowNoyau *noyau) {
    return (const ReflowSon *)noyau->piece(noyau, reflow_texte("reflow.son"));
}

static inline const ReflowReseau *reflow_reseau(const ReflowNoyau *noyau) {
    return (const ReflowReseau *)noyau->piece(noyau, reflow_texte("reflow.reseau"));
}

static inline const ReflowFichiers *reflow_fichiers(const ReflowNoyau *noyau) {
    return (const ReflowFichiers *)noyau->piece(noyau, reflow_texte("reflow.fichiers"));
}

static inline const ReflowArchives *reflow_archives(const ReflowNoyau *noyau) {
    return (const ReflowArchives *)noyau->piece(noyau, reflow_texte("reflow.archives"));
}

/* NULL avant Reflow 2.14 */
static inline const ReflowEntrees *reflow_entrees(const ReflowNoyau *noyau) {
    return (const ReflowEntrees *)noyau->piece(noyau, reflow_texte("reflow.entrees"));
}

/* La manette de ce joueur, à partir de 1 ; au repos, et false, si elle n'est pas branchée */
static inline bool reflow_manette(const ReflowNoyau *noyau, uint32_t numero, ReflowManette *m) {
    const ReflowEntrees *e = reflow_entrees(noyau);
    memset(m, 0, sizeof *m);
    return e && e->manette(noyau, numero, m, sizeof *m);
}

static inline const ReflowAtelier *reflow_atelier(const ReflowNoyau *noyau) {
    return (const ReflowAtelier *)noyau->piece(noyau, reflow_texte("reflow.atelier"));
}

static inline const ReflowIcones *reflow_icones(const ReflowNoyau *noyau) {
    return (const ReflowIcones *)noyau->piece(noyau, reflow_texte("reflow.icones"));
}

/* Copie un texte dans `tampon`, avec un zéro final ; trop long, il est coupé entre deux
 * caractères */
static inline void reflow_copier(ReflowTexte t, char *tampon, size_t capacite) {
    if (!capacite) return;
    size_t n = t.taille < capacite ? t.taille : capacite - 1;
    while (n && n < t.taille && ((unsigned char)t.debut[n] & 0xC0) == 0x80) n--;
    if (n) memcpy(tampon, t.debut, n);
    tampon[n] = 0;
}

typedef struct {
    char *debut;
    size_t capacite;
} ReflowTampon;

static inline void reflow_recevoir(void *sortie, ReflowTexte t) {
    const ReflowTampon *b = (const ReflowTampon *)sortie;
    reflow_copier(t, b->debut, b->capacite);
}

/* Un champ de texte d'une ligne, gardé dans `tampon` : char nom[80]. Le toucher ouvre le
 * clavier ; vide, il montre son libellé. Rend REFLOW_RIEN, REFLOW_CHANGE ou REFLOW_VALIDE. */
static inline uint32_t reflow_champ(const ReflowInterface *ui, const ReflowSurface *s, ReflowTexte libelle, char *tampon, size_t capacite) {
    ReflowTampon b = { tampon, capacite };
    return ui->champ(s, libelle, reflow_texte(tampon), reflow_recevoir, &b);
}

/* Un texte de plusieurs lignes, gardé dans `tampon`, avec sélection, copier et coller. Ce qui
 * dépasse la capacité du tampon est perdu. `lignes` : sa hauteur ; 0, tout ce qui reste de la
 * surface. Rend true si le texte vient de changer. */
static inline bool reflow_texte_long(const ReflowInterface *ui, const ReflowSurface *s, ReflowTexte libelle, char *tampon, size_t capacite, uint32_t lignes, uint32_t options) {
    ReflowTampon b = { tampon, capacite };
    return ui->texte_long(s, libelle, reflow_texte(tampon), lignes, options, reflow_recevoir, &b);
}

/* Les places et les caméras : seize nombres, colonne par colonne. On part de l'origine, puis
 * chaque appel ajoute un mouvement, dans le repère où l'on est arrivé. */
static inline void reflow_origine(float m[16]) {
    for (int i = 0; i < 16; i++) m[i] = i % 5 == 0;
}

/* m = m × b */
static inline void reflow_multiplier(float m[16], const float b[16]) {
    float r[16];
    for (int i = 0; i < 16; i++) {
        r[i] = 0;
        for (int k = 0; k < 4; k++) r[i] += m[k * 4 + i % 4] * b[i / 4 * 4 + k];
    }
    memcpy(m, r, sizeof r);
}

static inline void reflow_deplacer(float m[16], float x, float y, float z) {
    const float b[16] = { 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, x, y, z, 1 };
    reflow_multiplier(m, b);
}

static inline void reflow_agrandir(float m[16], float x, float y, float z) {
    const float b[16] = { x, 0, 0, 0, 0, y, 0, 0, 0, 0, z, 0, 0, 0, 0, 1 };
    reflow_multiplier(m, b);
}

/* Autour de l'axe x, y, z, de longueur 1 ; en degrés */
static inline void reflow_tourner(float m[16], float x, float y, float z, float degres) {
    const float a = degres * 0.017453293f, s = sinf(a), c = cosf(a), k = 1 - c;
    const float b[16] = {
        x * x * k + c, y * x * k + z * s, z * x * k - y * s, 0,
        x * y * k - z * s, y * y * k + c, z * y * k + x * s, 0,
        x * z * k + y * s, y * z * k - x * s, z * z * k + c, 0,
        0, 0, 0, 1,
    };
    reflow_multiplier(m, b);
}

/* Une caméra placée en `oeil`, qui regarde `cible`, le haut vers +y. `ouverture` : l'angle vu
 * de haut en bas, en degrés ; `rapport` : largeur sur hauteur ; et ce qu'elle voit, de `pres`
 * à `loin`. */
static inline void reflow_camera(float m[16], const float oeil[3], const float cible[3], float ouverture, float rapport, float pres, float loin) {
    float f[3], d[3], h[3], l = 0;
    for (int i = 0; i < 3; i++) { f[i] = cible[i] - oeil[i]; l += f[i] * f[i]; }
    l = fmaxf(sqrtf(l), 1e-6f);
    for (int i = 0; i < 3; i++) f[i] /= l;
    /* La droite, puis le haut */
    l = fmaxf(sqrtf(f[0] * f[0] + f[2] * f[2]), 1e-6f);
    d[0] = -f[2] / l; d[1] = 0; d[2] = f[0] / l;
    h[0] = d[1] * f[2] - d[2] * f[1]; h[1] = d[2] * f[0] - d[0] * f[2]; h[2] = d[0] * f[1] - d[1] * f[0];
    const float vue[16] = {
        d[0], h[0], -f[0], 0, d[1], h[1], -f[1], 0, d[2], h[2], -f[2], 0,
        -(d[0] * oeil[0] + d[1] * oeil[1] + d[2] * oeil[2]),
        -(h[0] * oeil[0] + h[1] * oeil[1] + h[2] * oeil[2]),
        f[0] * oeil[0] + f[1] * oeil[1] + f[2] * oeil[2], 1,
    };
    const float t = 1 / tanf(ouverture * 0.017453293f / 2), p = 1 / (pres - loin);
    const float b[16] = { t / rapport, 0, 0, 0, 0, t, 0, 0, 0, 0, (loin + pres) * p, -1, 0, 0, 2 * loin * pres * p, 0 };
    memcpy(m, b, sizeof b);
    reflow_multiplier(m, vue);
}

/* Pour dessiner à plat, dans les mesures de la surface : 0, 0 en haut à gauche, y vers le bas.
 * Un z plus grand passe devant, de -1000 à 1000. */
static inline void reflow_camera_plate(float m[16], float largeur, float hauteur) {
    const float b[16] = { 2 / largeur, 0, 0, 0, 0, -2 / hauteur, 0, 0, 0, 0, -0.001f, 0, -1, 1, 0, 1 };
    memcpy(m, b, sizeof b);
}

/* La surface `s` est-elle celle de ce nom ? */
static inline bool reflow_est(const ReflowSurface *s, const char *nom) {
    return s->nom.taille == strlen(nom) && memcmp(s->nom.debut, nom, s->nom.taille) == 0;
}

/* La valeur de la ligne `cle = valeur` d'un état ; `debut` est NULL si la clé manque */
static inline ReflowTexte reflow_lire(ReflowTexte etat, const char *cle) {
    const char *p = etat.debut, *fin = etat.debut + etat.taille;
    size_t n = strlen(cle);
    while (p < fin) {
        const char *bout = (const char *)memchr(p, '\n', (size_t)(fin - p));
        if (!bout) bout = fin;
        if ((size_t)(bout - p) > n && memcmp(p, cle, n) == 0) {
            const char *q = p + n;
            while (q < bout && *q == ' ') q++;
            if (q < bout && *q == '=') {
                q++;
                while (q < bout && *q == ' ') q++;
                ReflowTexte v = { q, (size_t)(bout - q) };
                return v;
            }
        }
        p = bout + 1;
    }
    ReflowTexte rien = { NULL, 0 };
    return rien;
}

/* La même, en nombre entier, ou `defaut` */
static inline long long reflow_lire_entier(ReflowTexte etat, const char *cle, long long defaut) {
    char nombre[32], *apres;
    const ReflowTexte v = reflow_lire(etat, cle);
    if (!v.debut) return defaut;
    reflow_copier(v, nombre, sizeof nombre);
    const long long n = strtoll(nombre, &apres, 10);
    return apres == nombre ? defaut : n;
}

#ifdef __cplusplus
}
#endif
#endif
