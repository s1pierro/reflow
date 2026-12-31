package fr.s1pierro.reflow;

import android.app.Activity;
import java.io.IOException;
import java.io.InputStream;
import java.net.HttpURLConnection;
import java.net.SocketTimeoutException;
import java.net.URL;
import java.net.UnknownHostException;
import java.util.concurrent.ConcurrentHashMap;
import javax.net.ssl.SSLException;

/**
 * Les connexions des modules, tenues par Android : c'est lui qui chiffre et vérifie les
 * adresses https. Chacune a son fil, qui donne à reseau.rs ce qui arrive ; quand la réserve du
 * module est pleine, `recu` attend, et le serveur avec lui.
 */
public class Reseau implements Runnable {
    static {
        // Déjà en mémoire ; c'est ce chargement qui lie les méthodes natives
        System.loadLibrary("reflow");
    }

    private static final ConcurrentHashMap<Integer, Reseau> OUVERTS = new ConcurrentHashMap<>();

    /** Le serveur a répondu : ses en-têtes, un par ligne. Faux : la connexion n'intéresse plus. */
    static native boolean reponse(int numero, String entetes);
    static native boolean recu(int numero, byte[] donnees, int combien);
    /** Tout est arrivé, ou ce qui a manqué. */
    static native void fini(int numero, String erreur);

    private final int numero;
    /** Le numéro, l'adresse, puis les en-têtes à envoyer. */
    private final String[] lignes;
    private volatile HttpURLConnection lien;
    private volatile boolean ferme;

    private Reseau(String[] lignes) {
        this.lignes = lignes;
        numero = Integer.parseInt(lignes[0]);
    }

    static void ouvrir(Activity a, String demande) {
        Reseau r = new Reseau(demande.split("\n"));
        OUVERTS.put(r.numero, r);
        new Thread(r, "reseau").start();
    }

    static void fermer(Activity a, String numero) {
        Reseau r = OUVERTS.remove(Integer.valueOf(numero));
        if (r == null) return;
        r.ferme = true;
        HttpURLConnection c = r.lien;
        if (c != null) c.disconnect();
    }

    public void run() {
        String erreur = null;
        try {
            suivre();
        } catch (UnknownHostException e) {
            erreur = "adresse introuvable, ou pas de réseau";
        } catch (SocketTimeoutException e) {
            erreur = "le serveur ne répond pas";
        } catch (SSLException e) {
            erreur = "la connexion chiffrée a échoué : " + e.getMessage();
        } catch (Exception e) {
            erreur = e.getMessage() == null ? e.toString() : e.getMessage();
        }
        OUVERTS.remove(numero);
        fini(numero, erreur);
    }

    private void suivre() throws IOException {
        URL premiere = new URL(lignes[1]), u = premiere;
        // Android ne suit pas de lui-même un renvoi de http à https
        for (int renvois = 0; renvois < 8; renvois++) {
            if (!u.getProtocol().equals("http") && !u.getProtocol().equals("https")) throw new IOException("renvoi vers une adresse " + u.getProtocol());
            HttpURLConnection c = (HttpURLConnection) u.openConnection();
            lien = c;
            try {
                if (ferme) return;
                c.setInstanceFollowRedirects(false);
                c.setConnectTimeout(10000);
                c.setReadTimeout(20000);
                // Celui d'Android dirait le modèle de l'appareil
                c.setRequestProperty("User-Agent", "Mozilla/5.0 (Android)");
                for (int i = 2; i < lignes.length; i++) {
                    int p = lignes[i].indexOf(':');
                    if (p <= 0) continue;
                    String nom = lignes[i].substring(0, p).trim();
                    // Un mot de passe ne suit pas un renvoi vers un autre serveur
                    boolean secret = nom.equalsIgnoreCase("Authorization") || nom.equalsIgnoreCase("Cookie");
                    boolean meme = u.getHost().equals(premiere.getHost()) && u.getProtocol().equals(premiere.getProtocol());
                    if (!secret || meme) c.setRequestProperty(nom, lignes[i].substring(p + 1).trim());
                }
                int code = c.getResponseCode();
                String ailleurs = c.getHeaderField("Location");
                if (code >= 300 && code < 400 && ailleurs != null) {
                    u = new URL(u, ailleurs);
                    continue;
                }
                if (code < 200 || code >= 300) throw new IOException("le serveur refuse, code " + code);
                recevoir(c);
                return;
            } finally {
                c.disconnect();
            }
        }
        throw new IOException("trop de renvois");
    }

    private void recevoir(HttpURLConnection c) throws IOException {
        StringBuilder t = new StringBuilder();
        for (int i = 0; c.getHeaderField(i) != null; i++) {
            if (c.getHeaderFieldKey(i) != null) t.append(c.getHeaderFieldKey(i)).append(": ").append(c.getHeaderField(i)).append('\n');
        }
        if (!reponse(numero, t.toString())) return;
        try (InputStream s = c.getInputStream()) {
            byte[] b = new byte[16384];
            for (int n; (n = s.read(b)) >= 0; ) {
                if (n > 0 && !recu(numero, b, n)) return;
            }
        }
    }
}
