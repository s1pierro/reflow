// La pièce `pas`, en C++ : de combien le compteur avance à chaque touche.
//
// À essayer : changez PAS, puis « Compiler et charger ». Seule cette pièce est recompilée,
// et le compteur garde sa valeur.
#include "../commun.h"
#include "contrat.hpp"
#include <stdexcept>
#include <string>

static const long long PAS = 1;

static void avancer(const ReflowNoyau *noyau, Compte *compte) {
    reflow::garder(noyau, [&] {
        // Pour essayer une panne, ôtez les deux barres de la ligne suivante :
        // throw std::runtime_error("panne essayée à la valeur " + std::to_string(compte->valeur));
        const long long combien = PAS * compte->fois;
        compte->valeur += compte->recule ? -combien : combien;
    });
}

static const Pas FONCTIONS = { avancer };
static const ReflowPiece PIECE = { REFLOW_CONTRAT, sizeof PIECE, REFLOW_T("pas"), &FONCTIONS };

const ReflowPiece *reflow_piece(void) { return &PIECE; }
