//! Le relais de l'éditeur de liens : `rustc` veut lancer lui-même un programme pour
//! lier, mais Android interdit d'exécuter un fichier du dossier privé de l'application.
//! Ce petit programme est livré dans l'APK, sous le nom `librelais.so`, avec les
//! bibliothèques natives, d'où l'exécution est permise ; il passe la main au chargeur
//! du système, qui ouvre le vrai éditeur de liens (`REFLOW_LIEUR`).

use std::os::unix::process::CommandExt;

fn main() {
    let Some(lieur) = std::env::var_os("REFLOW_LIEUR") else {
        eprintln!("relais : REFLOW_LIEUR n'est pas défini");
        std::process::exit(2);
    };
    let e = std::process::Command::new("/system/bin/linker64").arg(lieur).args(std::env::args_os().skip(1)).exec();
    eprintln!("relais : {e}");
    std::process::exit(2);
}
