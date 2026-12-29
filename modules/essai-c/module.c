/* Module d'essai en C : changez la phrase, puis « Compiler et charger ». */
#include "contrat.h"
#include <math.h>
#include <stdio.h>

static size_t repondre(int32_t tour, uint8_t *tampon, size_t place) {
    int n = snprintf((char *)tampon, place, "Bonjour du C ! Tour %d, racine de 1764 = %.0f", (int)tour, sqrt(1764.0));
    if (n < 0) return 0;
    return (size_t)n < place ? (size_t)n : place - 1;
}

static void arreter(void) {}

static const ReflowModule MODULE = {REFLOW_CONTRAT, repondre, arreter};

const ReflowModule *reflow_module(void) { return &MODULE; }
