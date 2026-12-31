package fr.s1pierro.reflow;

import android.app.Activity;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Context;
import java.nio.charset.StandardCharsets;

/** Le presse-papiers, pour presse.rs. */
class PressePapier {
    private static ClipboardManager presse(Activity a) {
        return (ClipboardManager) a.getSystemService(Context.CLIPBOARD_SERVICE);
    }

    static void copier(Activity a, String texte) {
        presse(a).setPrimaryClip(ClipData.newPlainText("Reflow", texte));
    }

    /** Le texte en UTF-8 ; nul s'il est vide, ou si Android ne le montre pas. */
    static byte[] lire(Activity a) {
        ClipData c = presse(a).getPrimaryClip();
        if (c == null || c.getItemCount() == 0) return null;
        CharSequence t = c.getItemAt(0).coerceToText(a);
        return t == null || t.length() == 0 ? null : t.toString().getBytes(StandardCharsets.UTF_8);
    }
}
