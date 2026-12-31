// Deliberately no host-provided coordinate extras or scripted click handlers.
android.widget.FrameLayout stage=new android.widget.FrameLayout(this);
stage.setBackgroundColor(0xff142439);
android.view.View back=new android.view.View(this);
back.setId(42); back.setBackgroundColor(0xff2b5544); back.setOnClickListener(this);
stage.addView(back,new android.widget.FrameLayout.LayoutParams(240,160,17));
android.view.View top=new android.view.View(this);
top.setId(73); top.setBackgroundColor(0xff943953); top.setOnClickListener(this);
stage.addView(top,new android.widget.FrameLayout.LayoutParams(90,60,17));
android.widget.FrameLayout clip=new android.widget.FrameLayout(this);
stage.addView(clip,new android.widget.FrameLayout.LayoutParams(70,50,3|48));
android.view.View leaf=new android.view.View(this);
leaf.setId(17); leaf.setOnClickListener(this); leaf.setBackgroundColor(0xff4653a0);
clip.addView(leaf,new android.widget.FrameLayout.LayoutParams(120,50,3|48));
setContentView(stage);
if(getIntent().getIntExtra("disable",0)==1) top.setOnClickListener(null);
Log.i("BOARD","ready");
