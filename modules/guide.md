# Écrire un module pour Reflow

Un module est un programme en Rust, en C ou en C++ que Reflow compile elle-même et remplace
sans s'arrêter. Il faut pour cela un éditeur de texte et ce dossier.

Reflow réécrit ce guide et les fichiers `contrat.*` à chaque version ; vos dossiers, jamais.

## Le premier module

Le plus court : dans l'Éditeur, menu Fichier, « Nouveau module ». Il écrit le dossier et un module
qui marche, l'ouvre et le compile. À la main :

1. Créez un dossier à côté de ce fichier : `bonjour`. Son nom n'a que des lettres sans accent,
   des chiffres, `-` et `_`.
2. Mettez-y un seul fichier `module.rs`, ou `module.c`, ou `module.cpp`, et son descriptif,
   `module.json`.
3. Dans Reflow, menu démarrer, ouvrez Modules et touchez « Compiler et charger ». La fenêtre s'ouvre.
4. Changez le fichier, touchez encore : le module est remplacé et reprend de son état.

### Le descriptif : `bonjour/module.json`

```json
{
  "titre": "Bonjour",
  "version": "1",
  "description": "Dire bonjour, et compter.",
  "reflow": "2.7"
}
```

Tout y est facultatif ; les autres clés sont plus bas, dans « Le descriptif ».

### En Rust : `bonjour/module.rs`

```rust
#[path = "../contrat.rs"]
mod contrat;
use contrat::*;

struct Bonjour {
    noyau: Noyau,
    nom: String,
    fois: i64,
}

impl Module for Bonjour {
    fn creer(noyau: Noyau, etat: &Etat) -> Option<Bonjour> {
        noyau.decouper("page interface");
        Some(Bonjour { noyau, nom: etat.lire("nom", String::new()), fois: etat.lire("fois", 0) })
    }

    fn sauver(&self, etat: &mut Etat) {
        etat.ecrire("nom", &self.nom);
        etat.ecrire("fois", self.fois);
    }

    fn dessiner(&mut self, s: &Surface) {
        let ui = s.interface();
        ui.champ("Votre nom", &mut self.nom);
        if ui.bouton("Saluer") {
            self.fois += 1;
            self.noyau.ligne(&format!("{} fois", self.fois));
        }
        ui.paragraphe(&format!("Bonjour {}, {} fois.", self.nom, self.fois));
    }
}

module!(Bonjour);
```

### En C : `bonjour/module.c`

```c
#include "contrat.h"
#include <stdio.h>

#define T reflow_texte

struct ReflowExemplaire {
    const ReflowNoyau *noyau;
    char nom[80];
    long long fois;
};

static ReflowExemplaire *creer(const ReflowNoyau *noyau, ReflowTexte etat) {
    ReflowExemplaire *e = calloc(1, sizeof *e);
    if (!e) return NULL;
    e->noyau = noyau;
    reflow_copier(reflow_lire(etat, "nom"), e->nom, sizeof e->nom);
    e->fois = reflow_lire_entier(etat, "fois", 0);
    reflow_surfaces(noyau)->decouper(noyau, T("page interface"));
    return e;
}

static void sauver(ReflowExemplaire *e, void (*ecrire)(void *sortie, ReflowTexte t), void *sortie) {
    char t[160];
    snprintf(t, sizeof t, "nom = %s\nfois = %lld\n", e->nom, e->fois);
    ecrire(sortie, T(t));
}

static void detruire(ReflowExemplaire *e) { free(e); }

static void dessiner(ReflowExemplaire *e, const ReflowSurface *s) {
    const ReflowInterface *ui = reflow_interface(e->noyau);
    char t[160];
    reflow_champ(ui, s, T("Votre nom"), e->nom, sizeof e->nom);
    if (ui->bouton(s, T("Saluer"))) e->fois++;
    snprintf(t, sizeof t, "Bonjour %s, %lld fois.", e->nom, e->fois);
    ui->paragraphe(s, T(t));
}

static const ReflowModule MODULE = {
    .contrat = REFLOW_CONTRAT, .taille = sizeof MODULE,
    .creer = creer, .sauver = sauver, .detruire = detruire, .dessiner = dessiner,
};

const ReflowModule *reflow_module(void) { return &MODULE; }
```

En C++, incluez `contrat.hpp`, et entourez de `reflow::garder(noyau, [&] { … })` ce qui peut
lancer une exception. En Rust, un `panic` est déjà rattrapé.

## Le descriptif

`module.json` présente le module. Le nom n'y est pas : c'est celui du dossier.

| Clé | Ce qu'elle dit |
|---|---|
| `"titre"` | le nom montré partout ; sans lui, c'est celui du dossier |
| `"version"` | sa version, à votre façon : `"3"`, `"1.2"` |
| `"description"` | ce qu'il fait, en une phrase ; l'Accueil la montre |
| `"categorie"` | où le ranger dans le menu démarrer et l'Accueil : `"Outils"`, `"Son"`, `"Jeux"`, ou la vôtre ; sans elle, c'est « Autres » |
| `"auteur"`, `"licence"` | montrés dans le panneau Modules |
| `"reflow"` | la plus ancienne version de Reflow qui lui convient ; une plus ancienne ne le compile pas, et dit pourquoi |
| `"unique"` | `true` : un seul exemplaire à la fois |
| `"ouvre"` | les types de fichiers qu'il ouvre : `["png", "jpg"]`, ou `["*"]` pour tous |

Un changement se voit en quelques secondes, sans compiler. Sauf la version : elle est lue à
« Compiler et charger », pour que Reflow montre celle qui tourne. Une clé inconnue est ignorée.

Une faute dans ce fichier n'arrête pas le module : ce qu'il disait avant reste en place, et le
panneau Modules dit la ligne à corriger.

Sans ce fichier, ou pour une clé qui n'y est pas, c'est le code qui compte : `NOM`, `TITRE`,
`VERSION`, `UNIQUE` et `OUVRE` dans `impl Module`, ou la table en C. Les modules écrits avant la 2.7
marchent donc comme avant.

## Quand Reflow appelle le module

| Fonction | Quand | Ce qu'on y fait |
|---|---|---|
| `creer` | à l'ouverture, au lancement de Reflow, après un remplacement | relire l'état, demander une fenêtre |
| `dessiner` | quand sa fenêtre doit changer, une fois par surface | montrer, et répondre aux touches |
| `sauver` | quand le doigt se lève, avant un remplacement, à l'arrière-plan | écrire l'état |
| `arreter` | au bouton « Arrêter » de la notification | finir le travail en cours, et rendre vrai ; facultative |
| `detruire` | à la fermeture, ou une fois remplacé | arrêter ses fils ; en Rust, c'est `Drop` |

L'état est du texte, une ligne `clé = valeur` par donnée. Écrivez-y tout ce qui doit survivre à
un remplacement. Reflow le range dans `espace.txt`.

Fermer la fenêtre oublie l'état. Pour retrouver un réglage à la prochaine ouverture, donnez-le
quand il est choisi ; `creer` le relira comme un état :

```rust
noyau.retenir(|r| r.ecrire("timbre", 2));
```

En C, `noyau->retenir(noyau, reflow_texte("timbre = 2\n"))`. Donnez tous les réglages à la fois :
ils remplacent les précédents.

## La fenêtre

`decouper` ouvre la fenêtre et la partage en surfaces :

```
lignes(outils interface 56dp, colonnes(monde graphique 3, reglages interface 1))
```

- `lignes` les met l'une sous l'autre, `colonnes` côte à côte ; elles s'emboîtent.
- `interface` : boutons et textes. `graphique` : une image et des gestes.
- Le nombre est la part de chacune ; `56dp`, une taille qui ne change pas ; `fixe`, une limite
  que le doigt ne déplace pas.
- `dessiner` reçoit chaque surface : regardez son nom pour savoir laquelle remplir.

Un module peut aussi donner une taille minimale, demander le plein écran en réponse à une
touche, ou dire que son travail n'est pas enregistré. Le geste Retour sort toujours du plein
écran.

## Les éléments

Ils s'empilent de haut en bas, et répondent aussitôt : `true` s'il vient d'être touché ou si sa
valeur vient de changer.

| Élément | Ce qu'il fait |
|---|---|
| `section`, `paragraphe` | un titre, un texte |
| `grand_texte` | un résultat, une heure : ce qui se lit de loin, à gauche, au centre ou à droite |
| `bouton`, `bouton_icone` | une action |
| `ligne` | une ligne de liste, choisie ou non |
| `ligne_icone` | la même, avec une icône devant et un détail à droite |
| `interrupteur` | oui ou non |
| `onglets`, `menu` | un choix : tous visibles, ou dans une liste qui se déplie |
| `menu_actions`, `menu_icones` | des actions dans une liste qui se déplie, sans ou avec icônes |
| `curseur`, `curseur_entier` | une valeur entre deux bornes |
| `potentiometre` | une valeur sur plusieurs ordres de grandeur |
| `molettes` | une valeur exacte, chiffre par chiffre |
| `champ` | un texte d'une ligne ; il ouvre le clavier |
| `texte_long` | un texte de plusieurs lignes, avec sélection, copier et coller |
| `rangee` | met les suivants côte à côte |
| `rubrique` | un titre qui se déplie ; rend `true` tant qu'il est déplié |
| `confirmer` | une question avant une action qu'on ne peut pas défaire |

- Un élément se reconnaît à son libellé. Ne mettez pas une valeur qui change dans le nom d'un
  bouton : le geste en cours serait perdu.
- Reflow choisit les couleurs et les tailles, d'après les réglages de l'utilisateur.
- Un champ vide montre son libellé ; rempli, il ne montre plus que son texte.
- `ui.texte_long("Notes", &mut self.texte, 0, 0)` prend toute la place qui reste,
  jusqu'aux bords : mettez-le en dernier. Le troisième nombre est sa hauteur en lignes, le quatrième ses options : `NUMEROS`,
  `CHASSE_FIXE`, ou les deux. En C, `reflow_texte_long`, dans un tampon.

## Un seul exemplaire

Un module s'ouvre autant de fois qu'on veut, chacun avec son état. Pour qu'il n'y en ait
qu'un : `"unique": true` dans `module.json`. L'ouvrir encore ramène alors sa fenêtre.

## Ouvrir des fichiers

Un module qui sait ouvrir des fichiers le dit dans `module.json` : `"ouvre": ["png", "jpg"]`, ou
`["*"]` pour tous. L'explorateur le propose alors. Le fichier arrive dans `dessiner` :

```rust
if let Some(chemin) = self.noyau.fichier_recu() {
    self.ouvrir(&chemin);
    self.noyau.fichier_montre(&chemin); // pour ne pas l'ouvrir deux fois
}
```

En C, `recu` et `montre` de `reflow_fichiers(noyau)`.

Pour en faire ouvrir un par un autre module, `noyau.ouvreurs(&chemin)` rend le nom et le titre de
ceux qui le peuvent, et `noyau.ouvrir(&chemin, &nom)` l'ouvre, en réponse à une touche.

## Compiler depuis un module

L'éditeur compile le module dont il montre un fichier : en grande fenêtre, la roue dentée ; en
petite, le menu « Fichier ». Il enregistre d'abord. En cas d'erreur, « Y aller » met le curseur
dessus.

Un autre module peut faire de même : `noyau.module_de(&chemin)` rend le module d'un fichier,
`noyau.compiler(&module)` le compile, en réponse à une touche, et `noyau.compilation(&module)` dit
où il en est, avec ses erreurs. `ui.texte_aller(debut, fin)`, juste avant `texte_long`, y place le
curseur. `ui.texte_endroit()`, juste après, dit ce qui est choisi et ce qu'on voit. En C,
`reflow_atelier(noyau)`, `ui->texte_aller` et `ui->texte_endroit`.

## Les icônes

Elles sont dans `Reflow/icones`, en SVG, et `usages.txt` dit laquelle sert à quoi. Un module donne
un usage, `enregistrer`, ou un nom, `actions/copier` :

```rust
ui.bouton_icone("enregistrer", "Enregistrer");
let icone = noyau.icone_de("/storage/emulated/0/Music/chant.mp3", false);
ui.ligne_icone(&icone, "chant.mp3", "4,2 Mo", false);
let choix = ui.menu_icones("Actions", &[("copier", "Copier"), ("", "Renommer")]);
```

Votre module peut apporter les siennes, dans son dossier. Elles le suivent quand on le copie :

- `icone.svg` : la sienne, à la place de la mosaïque ;
- `icones/antenne.svg` : celle d'un bouton, `ui.bouton_icone("antenne", "Chercher")`. Aucun autre
  module ne la voit.

Celles de `Reflow/icones` passent avant : chacun peut changer l'icône d'un module sans toucher à son
dossier, en posant `modules/radio.svg`. C'est à préférer pour les modules fournis avec Reflow : un
dossier modifié ne suit plus les nouvelles versions. Changer une icône ne demande pas de recompiler.

## Continuer sans fenêtre

Fermer la fenêtre arrête l'exemplaire, sauf s'il a dit `noyau.arriere_plan(true)` ; en C,
`reflow_fenetre(noyau)->arriere_plan(noyau, true)`. Dites-le quand un travail commence, et `false`
quand il finit : sans fenêtre, Reflow ferme alors l'exemplaire. Montrez un applet pendant ce temps :
son volet porte le lien qui rouvre la fenêtre.

Le travail se fait dans un fil du module : sans fenêtre, `dessiner` n'est appelée que pour le volet.

Avec ou sans fenêtre, il continue aussi quand Reflow n'est plus à l'écran, et une notification
d'Android montre le mot de l'applet et la ligne d'état. Tenez celle-ci à jour (`noyau.ligne`, puis
`noyau.reveiller`) : après dix minutes sans son, sans connexion et sans rien de neuf, la tablette
peut s'endormir.

La notification porte aussi un bouton « Arrêter », qui appelle `arreter` : finissez-y le travail,
dites `arriere_plan(false)`, et rendez vrai. Sans cette fonction, Reflow ferme l'exemplaire.

## Un applet dans la barre du bas

`noyau.applet("horloge", "2:30")` montre une icône et un mot dans la barre, même sans fenêtre.
Le toucher ouvre un volet : `dessiner` reçoit alors une surface nommée `applet`. En C,
`reflow_applet(noyau)->montrer(…)` et `REFLOW_APPLET`.

## Se faire entendre

`noyau.son()` donne le mixeur ; en C, `reflow_son(noyau)`. Le module y ouvre une ou plusieurs
entrées, que l'utilisateur retrouve dans la table de mixage, derrière le haut-parleur de la barre
du bas :

```rust
// dans `creer`
let effets = noyau.son().entree("Effets");
let ding = noyau.son().fichier("ding"); // sons/ding.wav
// quand il le faut, depuis n'importe quel fil
noyau.son().jouer(effets, ding, 1.0, 1.0, false);
```

- **Un son préparé** vient d'un fichier `sons/<nom>.wav`, ou d'un calcul (`preparer`). Il se joue
  une fois ou en boucle, à la vitesse voulue ; `arreter` l'éteint.
- **Un son continu** se calcule au fur et à mesure : un fil du module le verse d'avance
  (`verser`), et regarde ce qui attend (`reste`). S'il est en retard, seule son entrée se tait.
- Le son continue quand la fenêtre est réduite, et s'arrête avec l'exemplaire. Hors de
  l'écran, Android peut l'endormir, sauf si le module a dit `arriere_plan(true)`.
- Changer un fichier `.wav` ne demande pas de recompiler le module, seulement de toucher
  « Compiler et charger ».

## Lire une adresse d'Internet

`noyau.reseau()` ; en C, `reflow_reseau(noyau)`. Dans un fil du module :

```rust
let r = noyau.reseau();
let lien = r.ouvrir("https://exemple.org/liste.txt", "");
let (mut texte, mut morceau) = (Vec::new(), [0u8; 4096]);
loop {
    let etat = r.etat(lien); // avant de lire : ce qui arrive entre les deux n'est pas perdu
    let n = r.lire(lien, &mut morceau, Duration::from_millis(200));
    texte.extend_from_slice(&morceau[..n]);
    if n == 0 && matches!(etat, Reception::Finie | Reception::Echec) {
        break;
    }
}
r.fermer(lien);
```

`erreur` dit pourquoi une connexion a échoué, `entete` lit un en-tête de la réponse. Vérifiez entre
deux lectures si le module s'arrête.

## Lire et créer des archives

`noyau.archives()` ; en C, `reflow_archives(noyau)`. Il lit les `.zip`, `.tar` et `.tar.gz`, et crée
des `.zip`. Le travail se fait dans un fil de Reflow : lancez-le, puis regardez où il en est à
chaque dessin.

```rust
// Sur une touche ; 0 : il y en a déjà quatre
self.travail = self.noyau.archives().extraire("/sdcard/Download/a.zip", "/sdcard/Download/a");

// Dans `dessiner`
let a = self.noyau.archives();
match a.etat(self.travail) {
    Avancement::EnCours => ui.paragraphe(&format!("{:.0} %", a.avance(self.travail).0 * 100.0)),
    Avancement::Fini => ui.paragraphe("C'est fait."),
    Avancement::Echec => ui.paragraphe(&a.message(self.travail)),
}
```

`fermer` oublie un travail, et l'arrête s'il n'est pas fini : ce qu'il avait commencé est effacé. Le
dossier ou l'archive à créer ne doit pas exister. Pour continuer sans fenêtre, dites-le par
`arriere_plan(true)`.

## Lire une manette

`noyau.manette(1)` ; en C, `reflow_manette(noyau, 1, &m)`. Les joueurs se comptent à partir de 1.

```rust
// Dans `dessiner`
if let Some(m) = self.noyau.manette(1) {
    self.x += m.gx as f64 * 4.0;
    if m.appuye(bouton::BAS) {
        self.sauter();
    }
    self.accelere = m.gachette_droite;
}
```

`boutons` dit ce qui est tenu, `appuis` ce qui vient d'être enfoncé. Les boutons se nomment par leur
place : `BAS` est le A d'une manette Xbox et la croix d'une PlayStation. Seule la fenêtre active
reçoit les manettes ; elle se redessine quand l'une change. Un jeu qui avance tant qu'un stick est
tenu appelle `animer`. Dès qu'un module lit une manette, le bouton droit n'y fait plus « Retour ».

## Quand la fenêtre se redessine

Après un doigt sur elle, un changement de taille ou d'apparence, et quand le module appelle
`reveiller`. Sinon, Reflow repose son dernier dessin sans appeler `dessiner`. Un module qui change
tout seul, une horloge par exemple, appelle donc `reveiller` à chaque changement ; un jeu appelle
plutôt `animer`, qui demande l'image suivante. Panneau Préférences, onglet Système, « Mesurer les
images » dit ce que coûte chaque fenêtre.

## Un travail long

`dessiner` doit rendre la main tout de suite : au-delà de quelques secondes, Reflow propose
d'arrêter le module. Faites le travail dans un fil, puis appelez `reveiller` pour demander une
image. Le fil doit s'arrêter dans `detruire` (en Rust, dans `Drop`) avant de rendre la mémoire
dont il se sert.

## Les pièces

Une pièce est un morceau compilé à part, dans `pieces/`. La changer ne touche pas aux données :
c'est commode pour ce qu'on retouche sans cesse. Ce que le module et ses pièces partagent est
dans `commun.rs` ou `commun.h`. Demandez la pièce au noyau à chaque usage, sans la garder.

## En cas d'erreur

- **Ne compile pas** : le message est dans l'éditeur si vous compilez de là, en tête du panneau
  Modules, et dans `atelier.txt` ; l'ancienne version continue.
- **En panne** : la fenêtre dit où. On peut relancer, repartir sans l'état, ou revenir à la
  version précédente. Les autres modules continuent.

## Où regarder

| Dossier | Ce qu'il montre |
|---|---|
| `calculatrice` | grand texte, rangées de boutons, deux surfaces découpées, état gardé |
| `editeur` | texte long, annuler et rétablir, menus, questions, texte gardé dans l'état, fichier reçu, compiler un module (Rust) |
| `explorateur` | fichiers, les ouvrir ailleurs, archives, surfaces qui changent, actions, questions, travail dans un fil (Rust) |
| `radio` | réseau, décodeur d'Android, son continu, sans fenêtre, liste (Rust) |
| `minuteur` | grand texte, molettes, menu d'actions, fil, applet, sonnerie, sans fenêtre, unique (C) |
| `gestes` | les gestes, sur une surface graphique |
| `manettes` | les manettes, dessinées en direct |
| `notes` | un son continu, versé par un fil ; plusieurs doigts à la fois |
| `jeu` | des maillages, des images, un nuanceur, le plein écran, un son préparé, plusieurs pièces, un menu, des niveaux lus dans des fichiers texte |
| `pannes` | toutes les façons de tomber en panne |

La liste complète des fonctions, avec leur mode d'emploi, est dans `contrat.rs` et `contrat.h`.
