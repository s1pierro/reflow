package fr.s1pierro.reflow;

import android.app.Activity;
import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.Service;
import android.content.Context;
import android.content.Intent;
import android.graphics.drawable.Icon;
import android.net.wifi.WifiManager;
import android.os.Handler;
import android.os.IBinder;
import android.os.Looper;
import android.os.PowerManager;
import android.os.Process;

/**
 * La notification permanente, tant qu'un module a un travail en cours : c'est la condition
 * d'Android pour ne pas endormir une application qui n'est plus à l'écran. veille.rs la demande ;
 * ensuite elle regarde d'elle-même, chaque seconde, ce qu'il y a à dire, et se retire quand il
 * n'y a plus rien.
 */
public class Veille extends Service implements Runnable {
    static {
        // Déjà en mémoire ; c'est ce chargement qui lie les méthodes natives
        System.loadLibrary("reflow");
    }

    private static final String CANAL = "travail";
    private static final int NUMERO = 1;
    /** Le fond des fenêtres de Reflow. */
    private static final int FOND = 0xFF1E1E28;
    /** Ce qui commence l'action d'un bouton ; la suite dit quoi arrêter. */
    private static final String ARRETER = "arreter:";

    /** Le titre, puis le texte ; nul s'il n'y a plus de travail : il faudra redemander. */
    static native String etat();
    /** Les boutons, un par ligne : ce qu'il arrête, une tabulation, son libellé. */
    static native String boutons();
    /** Un bouton touché. */
    static native void arreter(String quoi);
    /** 1 : ne pas laisser dormir le processeur ; 2 : ni le Wi-Fi. */
    static native int besoins();

    private final Handler fil = new Handler(Looper.getMainLooper());
    private PowerManager.WakeLock eveil;
    private WifiManager.WifiLock wifi;
    /** Le numéro de la dernière demande : s'arrêter ne doit pas en perdre une plus récente. */
    private int demande;
    /** Le texte et les boutons de la notification en place. */
    private String montre, montres = "";

    static void commencer(Activity a, String rien) {
        a.startForegroundService(new Intent(a, Veille.class));
    }

    @Override
    public void onCreate() {
        // Au premier canal, Android 13 et plus demande l'autorisation de notifier. Refusée,
        // Reflow continue quand même, sans notification
        NotificationChannel c = new NotificationChannel(CANAL, "Travail en cours", NotificationManager.IMPORTANCE_LOW);
        c.setDescription("Ce que font les modules quand Reflow n'est pas à l'écran");
        c.setShowBadge(false);
        gestion().createNotificationChannel(c);
        eveil = ((PowerManager) getSystemService(POWER_SERVICE)).newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "reflow:travail");
        eveil.setReferenceCounted(false);
        wifi = ((WifiManager) getApplicationContext().getSystemService(Context.WIFI_SERVICE)).createWifiLock(WifiManager.WIFI_MODE_FULL_HIGH_PERF, "reflow:reseau");
        wifi.setReferenceCounted(false);
    }

    @Override
    public int onStartCommand(Intent i, int drapeaux, int numero) {
        demande = numero;
        // Android l'exige aussitôt, même si le travail vient de finir
        startForeground(NUMERO, notification(montre == null ? "Reflow\n" : montre, montres));
        String action = i == null ? null : i.getAction();
        boolean arret = action != null && action.startsWith(ARRETER);
        if (arret) arreter(action.substring(ARRETER.length()));
        fil.removeCallbacks(this);
        // Après un arrêt, le temps que Reflow le fasse
        if (arret) fil.postDelayed(this, 250);
        else run();
        return START_NOT_STICKY;
    }

    public void run() {
        String t = etat();
        if (t == null) {
            stopForeground(true);
            montre = null;
            montres = "";
            lacher();
            stopSelf(demande);
            return;
        }
        String b = boutons();
        if (!t.equals(montre) || !b.equals(montres)) {
            montre = t;
            montres = b;
            gestion().notify(NUMERO, notification(t, b));
        }
        int besoins = besoins();
        if ((besoins & 1) == 0) eveil.release();
        else if (!eveil.isHeld()) eveil.acquire();
        if ((besoins & 2) == 0) wifi.release();
        else if (!wifi.isHeld()) wifi.acquire();
        fil.postDelayed(this, 1000);
    }

    /** Reflow écartée des applications récentes : c'est la quitter, travail compris. */
    @Override
    public void onTaskRemoved(Intent i) {
        stopForeground(true);
        stopSelf();
        Process.killProcess(Process.myPid());
    }

    @Override
    public void onDestroy() {
        fil.removeCallbacks(this);
        lacher();
    }

    @Override
    public IBinder onBind(Intent i) {
        return null;
    }

    private void lacher() {
        eveil.release();
        wifi.release();
    }

    private NotificationManager gestion() {
        return (NotificationManager) getSystemService(NOTIFICATION_SERVICE);
    }

    private Notification notification(String t, String boutons) {
        int p = t.indexOf('\n');
        String texte = t.substring(p + 1);
        // Comme depuis l'écran d'accueil : la même Reflow revient devant
        Intent ouvrir = new Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER)
            .setClassName(this, "android.app.NativeActivity")
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_SINGLE_TOP);
        Notification.Builder n = new Notification.Builder(this, CANAL)
            .setSmallIcon(R.drawable.ic_veille)
            .setContentTitle(t.substring(0, p))
            .setContentText(texte)
            .setStyle(new Notification.BigTextStyle().bigText(texte))
            .setContentIntent(PendingIntent.getActivity(this, 0, ouvrir, PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE))
            .setCategory(Notification.CATEGORY_SERVICE)
            .setOngoing(true)
            // En couleur, Android la range avec les travaux en cours, au-dessus des conversations ;
            // silencieuse, elle serait sinon repliée tout en bas, et ses boutons avec elle
            .setColorized(true)
            .setColor(FOND)
            .setOnlyAlertOnce(true)
            .setShowWhen(false);
        for (String l : boutons.split("\n")) {
            int q = l.indexOf('\t');
            if (q < 0) continue;
            // L'action change avec ce qu'elle arrête : Android confondrait sinon les boutons
            Intent arret = new Intent(this, Veille.class).setAction(ARRETER + l.substring(0, q));
            PendingIntent arreter = PendingIntent.getService(this, 0, arret, PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE);
            n.addAction(new Notification.Action.Builder((Icon) null, l.substring(q + 1), arreter).build());
        }
        return n.build();
    }
}
