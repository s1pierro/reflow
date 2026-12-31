/* Ce que le module et ses pièces partagent : la forme des données, et les fonctions de
 * chaque pièce. Changer ce fichier recompile tout, et le compteur repart de son état sauvé. */
#ifndef COMMUN_H
#define COMMUN_H
#include "contrat.h"

typedef struct {
    int64_t valeur, touches;
    /* Combien de pas à chaque touche, et dans quel sens */
    int64_t fois;
    bool recule;
} Compte;

/* La pièce pieces/pas.cpp */
typedef struct {
    void (*avancer)(const ReflowNoyau *noyau, Compte *compte);
} Pas;

#endif
