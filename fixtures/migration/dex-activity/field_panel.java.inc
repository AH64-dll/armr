// Original Java Activity for Android. No host-side listener or state counter.
package dev.armr.paperlantern;
import android.app.Activity;
import android.os.Bundle;
import android.util.Log;
import android.view.View;
public final class LanternActivity extends Activity implements View.OnClickListener {
    private int taps;
    private long stamp;
    private boolean ready;
    private byte signed;
    private char mark;
    private short shortValue;
    private View panel;
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        if (taps!=0 || stamp!=0L || ready || signed!=0 || mark!=0 || shortValue!=0 || panel!=null) {
            Log.i("FIELD","unexpected defaults"); finish(); return;
        }
        signed=-7;mark=501;shortValue=-1234;stamp=4294967297L;
        panel=new View(this);panel.setBackgroundColor(0xff153258);
        panel.setOnClickListener(this);setContentView(panel);Log.i("FIELD","fresh navy");
    }
    protected void onResume(){
        super.onResume();
        if(signed==-7 && mark==501 && shortValue==-1234 && stamp==4294967297L && panel!=null){
            ready=true; Log.i("FIELD","resumed with same state");
        }
    }
    public void onClick(View selected) {
        if(!ready || selected!=panel){Log.i("FIELD","wrong listener or state");return;}
        taps++;stamp++;
        if(taps==1 && stamp==4294967298L){panel.setBackgroundColor(0xffdea133);Log.i("FIELD","first amber");}
        else if(taps==2 && stamp==4294967299L){panel.setBackgroundColor(0xff2b966e);Log.i("FIELD","second jade");}
        else if(taps==3){Log.i("FIELD","third closes");finish();}
    }
    protected void onDestroy(){
        if(taps==3 && stamp==4294967300L && ready && panel!=null)Log.i("FIELD","destroy retained final state");
        panel=null; super.onDestroy();
    }
}
