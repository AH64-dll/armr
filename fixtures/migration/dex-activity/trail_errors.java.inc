// Four real Java exception paths; no host fixtures decide the application's choice.
package dev.armr.paperlantern;
import android.app.Activity;
import android.os.Bundle;
import android.util.Log;
public final class LanternActivity extends Activity{
    protected void onCreate(Bundle b){
        super.onCreate(b);
        int n=getIntent().getIntExtra("case",0);
        byte[] sample=new byte[2]; byte[] dest= n==3 ? null : new byte[2];
        try{
            if(n==1){System.arraycopy(sample,0,new char[2],0,0);}
            else if(n==2){int size=getIntent().getIntExtra("size",1);byte[] panel=new byte[size];Log.i("FAULT",panel.length==2?"two":"other");}
            else if(n==3 || n==4){System.arraycopy(sample,0,dest,0,n==4?3:1);}
            else{System.arraycopy(sample,0,dest,0,2);Log.i("FAULT","copied");}
        }catch(ArrayStoreException ex){Log.i("FAULT","different component");}
         catch(NegativeArraySizeException ex){Log.i("FAULT","negative dimension");}
         catch(NullPointerException ex){Log.i("FAULT","missing destination");}
         catch(IndexOutOfBoundsException ex){Log.i("FAULT","outside destination");}
        finish();
    }
}
