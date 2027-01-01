int mode=getIntent().getIntExtra("mode",0);
android.content.Context app=getApplicationContext();
android.content.Context again=app==null ? null : app.getApplicationContext();
if(app==null || app!=again || app==this) {
    Log.i("CATALOG","application context mismatch");
    finish();
} else {
    Log.i("CATALOG","distinct stable application context");
    String packageName=app.getPackageName();
    android.content.pm.PackageManager pm=app.getPackageManager();
    try {
        android.content.pm.PackageInfo me = pm.getPackageInfo(packageName,0);
        String resolved=me.packageName;
        String versionName=me.versionName;
        android.content.pm.PackageInfo verified=pm.getPackageInfo(resolved,0);
        if(me.versionCode==41 && me.getLongVersionCode()==41L
                && verified.versionCode==41 && verified.getLongVersionCode()==41L) {
            Log.i("identity",resolved);
            Log.i("CATALOG","my manifest version is 41");
            if(versionName==null) Log.i("CATALOG","no manifest version name");
            else Log.i("CATALOG",versionName);
        } else { Log.i("CATALOG","wrong app version"); }
        if(mode==1 || mode==3) {
            int id=mode==1 ? 0x7f010bad : 0x0104000a;
            try { getResources().getString(id); Log.i("CATALOG","unexpected resource"); }
            catch(android.content.res.Resources.NotFoundException e){Log.i("CATALOG","missing app resource");}
        }
        try {
            pm.getPackageInfo("com.google.android.gms",mode==2 ? 64 : 0);
            Log.i("CATALOG","unexpected provider");
        } catch (android.content.pm.PackageManager.NameNotFoundException missing) {
            Log.i("CATALOG","Play services not installed"); throw missing;
        }
    } catch(RuntimeException unexpected){Log.i("CATALOG","wrong exception category");}
    catch(android.util.AndroidException missing){Log.i("CATALOG","app chose offline mode");}
    finish();
}
