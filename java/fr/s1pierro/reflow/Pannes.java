package fr.s1pierro.reflow;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.DialogInterface;
import android.content.Intent;
import android.os.Process;

/**
 * Ce que Reflow demande à Android quand un module tombe en panne. L'interface de Reflow est
 * alors figée : le message est celui d'Android, dans le fil principal, qui lui reste libre.
 * Appelé par pannes.rs, depuis le fil du surveillant.
 */
public class Pannes {
    static {
        // Déjà en mémoire ; c'est ce chargement qui lie la méthode native
        System.loadLibrary("reflow");
    }

    private static AlertDialog boite;

    /** Le bouton touché : attendre encore, ou relancer sans le module en cause. */
    static native void choix(boolean sansLui);

    static void montrer(final Activity a, final String texte) {
        a.runOnUiThread(new Runnable() {
            public void run() {
                fermer();
                try {
                    boite = new AlertDialog.Builder(a, android.R.style.Theme_DeviceDefault_Dialog_Alert)
                        .setTitle("Un module ne répond plus")
                        .setMessage(texte)
                        .setCancelable(false)
                        .setNegativeButton("Attendre", new DialogInterface.OnClickListener() {
                            public void onClick(DialogInterface d, int n) { choix(false); }
                        })
                        .setPositiveButton("Relancer sans lui", new DialogInterface.OnClickListener() {
                            public void onClick(DialogInterface d, int n) { choix(true); }
                        })
                        .show();
                } catch (RuntimeException e) {
                    // Reflow n'est plus à l'écran : le surveillant redemandera
                    boite = null;
                    choix(false);
                }
            }
        });
    }

    static void cacher(Activity a, String rien) {
        a.runOnUiThread(new Runnable() {
            public void run() { fermer(); }
        });
    }

    private static void fermer() {
        try {
            if (boite != null) boite.dismiss();
        } catch (RuntimeException e) {
            // Son écran n'existe plus : elle non plus
        }
        boite = null;
    }

    /** Ouvre l'écran, dans un autre programme, qui arrête celui-ci et en lance un neuf. */
    static void relancer(Activity a, String rien) {
        a.startActivity(new Intent(a, Relance.class).putExtra("programme", Process.myPid()));
    }
}
