package dev.armr.testgame;

import android.app.Activity;
import android.os.Bundle;
import android.util.Log;

/** Authored DEX declarations for a native-only metadata observation. */
public final class OwnedActivity extends Activity implements Runnable {
    @Override public void onCreate(Bundle state) {
        super.onCreate(state);
        Log.i("ARMR_DEX_OWNED", "onCreate executed");
        finish();
    }
    @Override public void run() {}
    public native int nativePing(int value);
    public static native long nativeStaticPing(long value);
}
