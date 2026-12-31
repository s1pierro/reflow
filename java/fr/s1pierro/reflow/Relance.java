package fr.s1pierro.reflow;

import android.app.Activity;
import android.content.Intent;
import android.os.Bundle;
import android.os.Process;

/**
 * Un écran vide, dans son propre programme (android:process dans le manifeste) : il arrête
 * l'ancienne Reflow, en ouvre une neuve à la même place, et disparaît.
 */
public class Relance extends Activity {
    @Override
    protected void onCreate(Bundle b) {
        super.onCreate(b);
        int ancien = getIntent().getIntExtra("programme", 0);
        if (ancien > 0) Process.killProcess(ancien);
        Intent i = getPackageManager().getLaunchIntentForPackage(getPackageName());
        if (i != null) startActivity(i.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_CLEAR_TASK));
        finish();
        Runtime.getRuntime().exit(0);
    }
}
