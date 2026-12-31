package dev.armr.paperlantern;
import android.app.Activity;
import android.os.Bundle;
import android.util.Log;
import android.widget.TextView;
public final class LanternActivity extends Activity {
    private int route;
    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        route=getIntent().getIntExtra("route",0);
        TextView line=new TextView(this);
        int color=Swatches.color(route);
        line.setBackgroundColor(color);
        if (Choices.warm(route)!=0) line.setText("Saffron route");
        else line.setText("Harbour route");
        setContentView(line);
        Log.i("DISPATCH","Route display ready");
    }
}
