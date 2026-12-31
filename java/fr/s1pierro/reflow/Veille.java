package fr.s1pierro.reflow;

import android.app.Activity;
import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.Service;
import android.content.Context;
import android.content.Intent;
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

    /** Le titre, puis le texte ; nul s'il n'y a plus de travail : il faudra redemander. */
    static native String etat();
    /** 1 : ne pas laisser dormir le processeur ; 2 : ni le Wi-Fi. */
    static native int besoins();

    private final Handler fil = new Handler(Looper.getMainLooper());
    private PowerManager.WakeLock eveil;
    private WifiManager.WifiLock wifi;
    /** Le numéro de la dernière demande : s'arrêter ne doit pas en perdre une plus récente. */
    private int demande;
    private String montre;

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
        startForeground(NUMERO, notification(montre == null ? "Reflow\n" : montre));
        fil.removeCallbacks(this);
        run();
        return START_NOT_STICKY;
    }

    public void run() {
        String t = etat();
        if (t == null) {
            stopForeground(true);
            montre = null;
            lacher();
            stopSelf(demande);
            return;
        }
        if (!t.equals(montre)) {
            montre = t;
            gestion().notify(NUMERO, notification(t));
        }
        int b = besoins();
        if ((b & 1) == 0) eveil.release();
        else if (!eveil.isHeld()) eveil.acquire();
        if ((b & 2) == 0) wifi.release();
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

    private Notification notification(String t) {
        int p = t.indexOf('\n');
        String texte = t.substring(p + 1);
        // Comme depuis l'écran d'accueil : la même Reflow revient devant
        Intent ouvrir = new Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER)
            .setClassName(this, "android.app.NativeActivity")
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_SINGLE_TOP);
        return new Notification.Builder(this, CANAL)
            .setSmallIcon(R.drawable.ic_veille)
            .setContentTitle(t.substring(0, p))
            .setContentText(texte)
            .setStyle(new Notification.BigTextStyle().bigText(texte))
            .setContentIntent(PendingIntent.getActivity(this, 0, ouvrir, PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE))
            .setCategory(Notification.CATEGORY_SERVICE)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setShowWhen(false)
            .build();
    }
}
