package fr.s1pierro.reflow;

import android.app.Activity;
import android.content.Context;
import android.hardware.input.InputManager;
import android.os.Handler;
import android.os.Looper;
import android.view.InputDevice;
import android.view.KeyEvent;
import android.view.MotionEvent;

/**
 * Les manettes branchées, pour entrees.rs : Android dit quand l'une arrive ou s'en va. Leurs boutons
 * et leurs sticks n'arrivent pas ici, mais avec les doigts, dans android.rs.
 */
class Manettes implements InputManager.InputDeviceListener {
    static {
        // Comme Pilote : ce chargement lie la méthode native
        System.loadLibrary("reflow");
    }

    private static Manettes seule;

    /** Une ligne par manette : numéro, empreinte, particularités et nom, séparés par des tabulations. */
    static native void liste(String lignes);

    /** À chaque retour au premier plan ; ne s'abonne qu'une fois. */
    static void suivre(Activity a, String rien) {
        if (seule == null) {
            seule = new Manettes();
            InputManager m = (InputManager) a.getApplicationContext().getSystemService(Context.INPUT_SERVICE);
            m.registerInputDeviceListener(seule, new Handler(Looper.getMainLooper()));
        }
        dire();
    }

    private static boolean a(InputDevice d, int axe) {
        return d.getMotionRange(axe) != null;
    }

    private static void dire() {
        StringBuilder t = new StringBuilder();
        for (int n : InputDevice.getDeviceIds()) {
            InputDevice d = InputDevice.getDevice(n);
            if (d == null || d.isVirtual()) continue;
            int s = d.getSources();
            boolean manette = (s & InputDevice.SOURCE_GAMEPAD) == InputDevice.SOURCE_GAMEPAD
                    || (s & InputDevice.SOURCE_JOYSTICK) == InputDevice.SOURCE_JOYSTICK;
            // Un lecteur d'empreintes se dit parfois manette : il n'a pas le premier bouton
            if (!manette || !d.hasKeys(KeyEvent.KEYCODE_BUTTON_A)[0]) continue;
            // z : stick droit sur Z et RZ, comme presque toutes ; g : gâchettes progressives
            boolean z = a(d, MotionEvent.AXIS_Z) && a(d, MotionEvent.AXIS_RZ);
            boolean g = a(d, MotionEvent.AXIS_LTRIGGER) || a(d, MotionEvent.AXIS_BRAKE);
            t.append(n).append('\t').append(d.getDescriptor()).append('\t').append(z ? "z" : "").append(g ? "g" : "")
                    .append('\t').append(d.getName().replaceAll("\\s+", " ")).append('\n');
        }
        liste(t.toString());
    }

    @Override
    public void onInputDeviceAdded(int n) {
        dire();
    }

    @Override
    public void onInputDeviceRemoved(int n) {
        dire();
    }

    @Override
    public void onInputDeviceChanged(int n) {
        dire();
    }
}
