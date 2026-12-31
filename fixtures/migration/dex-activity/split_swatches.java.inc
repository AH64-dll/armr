package dev.armr.paperlantern;
import android.util.Log;
public final class Swatches {
    private Swatches() {}
    public static int color(int route) {
        if (Choices.warm(route)!=0) {
            Log.i("PALETTE","Loaded amber transfer");
            return 0xffc68139;
        }
        Log.i("PALETTE","Loaded harbour transfer");
        return 0xff295e78;
    }
}
