// A nested screen binds a label by ID after constructing the hierarchy.
package dev.armr.paperlantern;
import android.app.Activity;
import android.os.Bundle;
import android.widget.FrameLayout;
import android.widget.TextView;
import android.view.View;
import android.util.Log;
public final class LanternActivity extends Activity implements View.OnClickListener {
  public void onClick(View badge){ ((TextView)badge).setText("Boarding now");Log.i("BIND","boarding selected"); }
  protected void onCreate(Bundle state){
    super.onCreate(state);
    FrameLayout stage=new FrameLayout(this), aisle=new FrameLayout(this);
    TextView first=new TextView(this), second=new TextView(this);
    first.setId(17); second.setId(17); first.setOnClickListener(this); second.setOnClickListener(this); stage.setId(3); aisle.setId(8);
    stage.setBackgroundColor(0xff182537); first.setBackgroundColor(0xffb7d9bf);second.setBackgroundColor(0xffffcf96);
    stage.addView(aisle,new FrameLayout.LayoutParams(320,180,17));
    aisle.addView(first,new FrameLayout.LayoutParams(200,64,3|48));
    stage.addView(second,new FrameLayout.LayoutParams(200,64,5|80));
    setContentView(stage);
    TextView badge=findViewById(17); badge.setText("Platform one");
    if(aisle.findViewById(8)!=aisle || findViewById(91)!=null || aisle.findViewById(3)!=null || findViewById(-1)!=null) return;
    View result=stage.findViewById(8);
    if(!(result instanceof FrameLayout) || result instanceof TextView) return;
    try { TextView wrong=(TextView)result; wrong.setText("Incorrect");return; }
    catch(ClassCastException expected){ Log.i("BIND","invalid cast caught");}
    TextView absent=findViewById(44);
    try {absent.setText("Missing");return;} catch(NullPointerException expected){Log.i("BIND","missing view caught");}
    if(getIntent().getIntExtra("depart",0)!=0) {
        aisle.removeView(first);
        TextView next=findViewById(17); next.setText("Platform two");
        if(aisle.findViewById(17)!=null) return;
    }
    Log.i("BIND","board ready");
  }
}
