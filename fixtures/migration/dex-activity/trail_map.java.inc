// Android app chooses navigation colors using its own compiled primitive tables.
package dev.armr.paperlantern;
import android.app.Activity;
import android.os.Bundle;
import android.util.Log;
import android.view.View;
public final class LanternActivity extends Activity {
  protected void onCreate(Bundle state) {
    super.onCreate(state);
    int tile = getIntent().getIntExtra("tile", 0);
    byte[] shift = {-121, 11, 85, -5, 95, 4, 77, 56, -33};
    short[] elevation = {-28000, 32000, 590, 462, -777, 61, 5, 8192, 35};
    char[] legend = {0xfa03, 'E', 'N', 0xfac3, 0x067e, 'T', 'S', 0xf001, 0x67};
    boolean[] walk = {true,false,true,false,false,true,true,true,true};
    int[] colors = {0xff263e51,0xffa4d17e,0xff4e8495,0xffe3c579,0xff52603c,0xffd57455,0xff475e88,0xffcb5e6c,0xff609490};
    int color=0xff742d48;
    try {
      byte[] route=new byte[shift.length];
      System.arraycopy(shift,0,route,0,shift.length);
      System.arraycopy(route,0,route,1,3);
      route[4]=(byte)tile; elevation[5]=(short)tile; legend[5]=(char)tile; walk[5]=tile!=0;
      if(route[0]==-121 && route[1]==-121 && elevation[0]==-28000 && legend[0]==0xfa03
          && route[4]==(byte)tile && elevation[5]==(short)tile && legend[5]==(char)tile) {
        color=colors[tile];
        if(walk[tile]) Log.i("TRAIL","open"); else Log.i("TRAIL","closed");
      }
    } catch (IndexOutOfBoundsException outside) { Log.i("TRAIL","outside the trail"); }
    View map=new View(this);map.setBackgroundColor(color);setContentView(map);
  }
}
