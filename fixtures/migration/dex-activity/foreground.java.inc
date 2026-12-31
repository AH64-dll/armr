@Override protected void onStart() {
    super.onStart();
    Log.i("SCENE", "started");
    if(getIntent().getIntExtra("close", 0)==2) finish();
}
@Override protected void onResume() {
    super.onResume();
    Log.i("SCENE", "resumed");
    android.view.View board=new android.view.View(this);
    board.setBackgroundColor(0xff3257a5);
    setContentView(board);
    if(getIntent().getIntExtra("close", 0)==3) finish();
}
@Override protected void onPause() {
    super.onPause(); if(isFinishing()) Log.i("SCENE","paused while finishing");
}
@Override protected void onStop() {
    super.onStop(); if(isFinishing()) Log.i("SCENE","stopped while finishing");
}
@Override protected void onDestroy() {
    super.onDestroy(); if(isDestroyed()) Log.i("SCENE","destroyed");
}
