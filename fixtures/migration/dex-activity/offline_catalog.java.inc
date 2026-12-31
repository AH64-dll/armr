int mode=getIntent().getIntExtra("mode",0);
android.content.pm.PackageManager pm=getPackageManager();
try {
    android.content.pm.PackageInfo me = pm.getPackageInfo(getPackageName(),0);
    if(me.versionCode==41 && me.getLongVersionCode()==41L) Log.i("CATALOG","my manifest version is 41");
    else Log.i("CATALOG","wrong app version");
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
