/* Contrat d'ESSAI entre le noyau de Reflow et un module (0.3).
 *
 * Il ne sert qu'à prouver que Reflow compile et charge un module elle-même : le vrai
 * contrat (fenêtre, dessin, gestes, état) viendra après et le remplacera.
 * Ce fichier est réécrit par Reflow ; les sources des modules, jamais. */
#ifndef REFLOW_CONTRAT_H
#define REFLOW_CONTRAT_H
#include <stddef.h>
#include <stdint.h>

#define REFLOW_CONTRAT 1u

typedef struct {
    /* REFLOW_CONTRAT : le noyau refuse un module d'un autre numéro */
    uint32_t contrat;
    /* Écrit une phrase en UTF-8 dans `tampon` (au plus `place` octets), rend sa longueur */
    size_t (*repondre)(int32_t tour, uint8_t *tampon, size_t place);
    /* Appelée avant que le noyau oublie le module */
    void (*arreter)(void);
} ReflowModule;

/* Le seul symbole que le noyau cherche */
const ReflowModule *reflow_module(void);

#endif
