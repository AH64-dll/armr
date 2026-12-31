package dev.armr.paperlantern;

import android.os.Bundle;
import android.util.Log;

public final class LanternActivity extends BaseActivity {
    public LanternActivity() {
        super();
    }

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        Log.i("INHERITED_CHILD", "child activity reached");
        finish();
    }
}
