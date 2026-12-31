// Original interaction demo. The APK, not the host, chooses all colors and transitions.
package dev.armr.paperlantern;
import android.app.Activity;
import android.os.Bundle;
import android.util.Log;
import android.view.View;
public final class LanternActivity extends Activity implements View.OnClickListener {
    private int station;
    private View lamp;
    private int frequency(int start) {
        switch(start) {
            case -2000:return 0; case -41:return 1; case 27:return 2;
            case 459:return 3; case 30000:return 4;
            default:return 5;
        }
    }
    private void show() {
        switch(station) {
            case 0:lamp.setBackgroundColor(0xff344a69);Log.i("DIAL","night");break;
            case 1:lamp.setBackgroundColor(0xffde7a35);Log.i("DIAL","dawn");break;
            case 2:lamp.setBackgroundColor(0xff4e8968);Log.i("DIAL","garden");break;
            case 3:lamp.setBackgroundColor(0xff7b54ad);Log.i("DIAL","violet");break;
            case 4:lamp.setBackgroundColor(0xff50b8c1);Log.i("DIAL","harbor");break;
            case 5:lamp.setBackgroundColor(0xff25282e);Log.i("DIAL","no signal");break;
            default:Log.i("DIAL","closed");finish();break;
        }
    }
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        station=frequency(getIntent().getIntExtra("frequency",-2000));
        lamp=new View(this);lamp.setOnClickListener(this);setContentView(lamp);show();
    }
    public void onClick(View v){ if(v==lamp){station++;show();} }
}
