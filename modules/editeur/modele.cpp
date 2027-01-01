// Dites ici ce que fait le module.
//
// Changez ce fichier, puis touchez la roue dentée de l'Éditeur : la fenêtre se met à jour et
// garde son état. Tout ce qu'un module sait faire est dans `../guide.md`.
//
// Une exception ne doit pas sortir d'ici : `reflow::garder` la rattrape, et la montre.
//
// Pour lui donner une icône, posez un dessin nommé `icone.svg` à côté de ce fichier.
#include "contrat.hpp"
#include <string>

static constexpr auto T = reflow_texte;

struct ReflowExemplaire {
    const ReflowNoyau *noyau;
    char nom[80];
    long long fois;
};

// À l'ouverture, et après chaque compilation : relire l'état, demander la fenêtre
static ReflowExemplaire *creer(const ReflowNoyau *noyau, ReflowTexte etat) {
    return reflow::garder(noyau, [&] {
        auto *e = new ReflowExemplaire{noyau, "", reflow_lire_entier(etat, "fois", 0)};
        reflow_copier(reflow_lire(etat, "nom"), e->nom, sizeof e->nom);
        reflow_surfaces(noyau)->decouper(noyau, T("page interface"));
        return e;
    });
}

// Ce qui doit survivre à une compilation ou à un redémarrage
static void sauver(ReflowExemplaire *e, void (*ecrire)(void *sortie, ReflowTexte t), void *sortie) {
    reflow::garder(e->noyau, [&] {
        const std::string t = "nom = " + std::string(e->nom) + "\nfois = " + std::to_string(e->fois) + "\n";
        ecrire(sortie, T(t.c_str()));
    });
}

static void detruire(ReflowExemplaire *e) { delete e; }

// La fenêtre : les éléments s'empilent de haut en bas, et chacun répond sur place
static void dessiner(ReflowExemplaire *e, const ReflowSurface *s) {
    reflow::garder(e->noyau, [&] {
        const ReflowInterface *ui = reflow_interface(e->noyau);
        reflow_champ(ui, s, T("Votre nom"), e->nom, sizeof e->nom);
        if (ui->bouton(s, T("Saluer"))) {
            e->fois++;
            // La ligne d'état, dans la barre de la fenêtre
            e->noyau->ligne(e->noyau, T((std::to_string(e->fois) + " fois").c_str()));
        }
        ui->paragraphe(s, T((std::to_string(e->fois) + " fois bonjour " + e->nom).c_str()));
    });
}

// Le premier nom est celui de son dossier ; puis son titre et sa version
static const ReflowModule MODULE = {
    REFLOW_CONTRAT, sizeof MODULE,
    REFLOW_T("LE_DOSSIER"), REFLOW_T("LE_TITRE"), REFLOW_T("1"),
    creer, sauver, detruire, dessiner,
};

const ReflowModule *reflow_module(void) { return &MODULE; }
