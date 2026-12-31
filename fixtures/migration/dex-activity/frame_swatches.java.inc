android.widget.FrameLayout root=new android.widget.FrameLayout(this);
root.setBackgroundColor(0xff12263a);
setContentView(root);
android.widget.FrameLayout panel=new android.widget.FrameLayout(this);
panel.setBackgroundColor(0xff0b8590);
android.widget.FrameLayout.LayoutParams center=new android.widget.FrameLayout.LayoutParams(200,120,17);
root.addView(panel,center);
android.view.View tile=new android.view.View(this);tile.setBackgroundColor(0xffc44130);
android.widget.FrameLayout.LayoutParams corner=new android.widget.FrameLayout.LayoutParams(80,50,85);
panel.addView(tile,corner);
android.view.View wash=new android.view.View(this);wash.setBackgroundColor(0x80eecc60);
android.widget.FrameLayout.LayoutParams stripe=new android.widget.FrameLayout.LayoutParams(100,140,17);
root.addView(wash,stripe);
int mode=getIntent().getIntExtra("mode",0);
if(mode==1) {root.removeView(panel);root.addView(panel,center);}
if(mode==2) {panel.removeView(tile);}
if(mode==3) {root.addView(tile,corner);}
if(mode==4) {
 root.removeView(panel);
 android.widget.FrameLayout link=new android.widget.FrameLayout(this);
 panel.addView(link,center); link.addView(panel,center);
}
if(mode==5) {
 android.view.View bleed=new android.view.View(this);bleed.setBackgroundColor(0xff34be59);
 panel.addView(bleed,new android.widget.FrameLayout.LayoutParams(270,20,53));
}
if(mode==6) {
 android.view.View unsupported=new android.view.View(this);unsupported.setBackgroundColor(0xff123456);
 panel.addView(unsupported,new android.widget.FrameLayout.LayoutParams(-2,10,3));
}
android.util.Log.i("TILES","composition ready");
