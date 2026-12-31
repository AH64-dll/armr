package dev.armr.dexfixture;

import android.app.Activity;
import android.os.Bundle;
import android.util.Log;

/** Original offline ARMR diagnostic. Requires a genuine Android runtime. */
public final class OwnedActivity extends Activity {
    @Override public void onCreate(Bundle state) {
        super.onCreate(state);
        Log.i("ARMR_DEX_OWNED", "onCreate executed");
        finish();
    }
}
