package dev.armr.paperlantern;

import android.app.Activity;
import android.util.Log;

public class BaseActivity extends Activity {
    public BaseActivity() {
        super();
        Log.i("INHERITED_PARENT", "parent constructor executed");
    }
}
