#pragma once
#include <android/configuration.h>

// Exercise the actual Android NDK ABI from our ARM64 app, not native unit
// stand-ins. These are app-owned snapshots, not host/device overrides.
template<class Report>
void ProbeConfigurationEdits(Report report) {
    AConfiguration* const src=AConfiguration_new(), *const fork=AConfiguration_new();
    if(!src||!fork) { report("android-config-allocation",false); return; }
    AConfiguration_setLanguage(src,"ar"); AConfiguration_setCountry(src,"EG");
    AConfiguration_setOrientation(src,ACONFIGURATION_ORIENTATION_LAND);
    AConfiguration_setDensity(src,320); AConfiguration_setScreenWidthDp(src,800);
    AConfiguration_setScreenHeightDp(src,480); AConfiguration_setSmallestScreenWidthDp(src,480);
    AConfiguration_setLayoutDirection(src,ACONFIGURATION_LAYOUTDIR_RTL);
    AConfiguration_setUiModeNight(src,ACONFIGURATION_UI_MODE_NIGHT_YES);
    AConfiguration_copy(fork,src); AConfiguration_copy(fork,fork);
    char language[3]={0,0,'!'},country[3]={0,0,'?'};
    AConfiguration_getLanguage(fork,language); AConfiguration_getCountry(fork,country);
    report("android-config-independent-copy",AConfiguration_diff(src,fork)==0 &&
        language[0]=='a'&&language[1]=='r'&&language[2]=='!'&&country[0]=='E'&&country[1]=='G'&&country[2]=='?' &&
        AConfiguration_getOrientation(fork)==ACONFIGURATION_ORIENTATION_LAND && AConfiguration_getDensity(fork)==320 &&
        AConfiguration_getScreenWidthDp(fork)==800&&AConfiguration_getLayoutDirection(fork)==ACONFIGURATION_LAYOUTDIR_RTL);
    AConfiguration_setCountry(fork,"FR"); AConfiguration_setDensity(fork,160);
    AConfiguration_setScreenHeightDp(fork,720); AConfiguration_setUiModeNight(fork,ACONFIGURATION_UI_MODE_NIGHT_NO);
    const int expected=ACONFIGURATION_LOCALE|ACONFIGURATION_DENSITY|ACONFIGURATION_SCREEN_SIZE|ACONFIGURATION_UI_MODE;
    report("android-config-diff-exact",AConfiguration_diff(src,fork)==expected&&
        AConfiguration_diff(fork,src)==expected&&AConfiguration_getDensity(src)==320&&
        AConfiguration_getScreenHeightDp(src)==480);
    AConfiguration_setKeysHidden(fork,ACONFIGURATION_KEYSHIDDEN_SOFT); AConfiguration_setNavHidden(fork,ACONFIGURATION_NAVHIDDEN_YES);
    AConfiguration_setScreenWidthDp(fork,0x10000+375); AConfiguration_setLayoutDirection(fork,0x10+ACONFIGURATION_LAYOUTDIR_RTL);
    report("android-config-packed-widths",AConfiguration_getKeysHidden(fork)==ACONFIGURATION_KEYSHIDDEN_SOFT&&
        AConfiguration_getNavHidden(fork)==ACONFIGURATION_NAVHIDDEN_YES&&AConfiguration_getScreenWidthDp(fork)==375&&
        AConfiguration_getLayoutDirection(fork)==ACONFIGURATION_LAYOUTDIR_RTL&&
        AConfiguration_diff(src,fork)==(expected|ACONFIGURATION_KEYBOARD_HIDDEN));
    AConfiguration_delete(src); report("android-config-copy-survives-source",AConfiguration_getSmallestScreenWidthDp(fork)==480);
    AConfiguration_delete(fork);
}
