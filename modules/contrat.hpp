// Le contrat en C++ : contrat.h, et de quoi rattraper les exceptions. Une exception ne doit
// jamais sortir d'une fonction appelée par le noyau ou par un autre morceau : elle
// arrêterait tout Reflow. Reflow réécrit ce fichier.
#ifndef REFLOW_CONTRAT_HPP
#define REFLOW_CONTRAT_HPP
#include "contrat.h"
#include <exception>

namespace reflow {

// Fait `f` ; si elle lance une exception, déclare la panne au noyau et rend une valeur vide.
template <class F> auto garder(const ReflowNoyau *noyau, F f) -> decltype(f()) {
    try {
        return f();
    } catch (const std::exception &e) {
        noyau->panne(noyau, reflow_texte(e.what()));
    } catch (...) {
        noyau->panne(noyau, reflow_texte("exception inconnue"));
    }
    return decltype(f())();
}

} // namespace reflow
#endif
