package dev.armr.paperlantern;
import android.app.Activity;
import android.os.Bundle;
import android.widget.FrameLayout;
import android.widget.TextView;
public final class LanternActivity extends Activity {
    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        FrameLayout board = new FrameLayout(this);
        board.setBackgroundColor(0xffdce5ed);
        TextView label = new TextView(this);
        label.setBackgroundColor(0xfff9fafc);
        int mode=getIntent().getIntExtra("mode",0);
        if(mode==1) label.setText("Harbour\n\nLantern");
        else if(mode==2) label.setText("مرحبا\nالميناء");
        else if(mode==3) label.setText("Harbour");
        else if(mode==4) label.setText("Lantern");
        else if(mode==5) label.setText("مرحبا");
        else if(mode==6) label.setText("الميناء");
        else if(mode==7) label.setText("A\r\nB");
        else if(mode==8) label.setText("A\nB");
        else if(mode==9) label.setText("Supercalifragilisticexpialidocious");
        else if(mode==10) label.setText("مرحبا الميناء");
        else if(mode==11 || mode==12) label.setText("Lantern ABC");
        else label.setText("Harbour Lantern");
        if(mode==11) {
            FrameLayout cropped = new FrameLayout(this);
            cropped.addView(label,new FrameLayout.LayoutParams(95,140,51));
            board.addView(cropped,new FrameLayout.LayoutParams(65,140,51));
        } else {
            board.addView(label,new FrameLayout.LayoutParams(mode==10?58:95,140,51));
        }
        setContentView(board);
    }
}
