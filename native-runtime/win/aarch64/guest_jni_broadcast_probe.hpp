#pragma once

#include <cstdint>
#include <initializer_list>
#include <stdexcept>

// Reuse the SDK-free framework smoke's real import-registry driver, so the
// Windows and Linux gates both exercise Rust's JNI behavior without any
// Google services, host broadcast listener, proprietary APK, GPU or network.
template <class Host>
void CheckBroadcastRegistry(Host& h) {
    using Word = std::uint64_t;
    const auto require = [](bool ok, const char* why) {
        if (!ok) throw std::runtime_error(why);
    };
    const auto ctx = h.Class("android/content/Context");
    const auto activity = h.Object("Landroid/app/Activity;");
    const auto fc = h.Class("android/content/IntentFilter");
    const auto filter = h.Object("Landroid/content/IntentFilter;");
    const auto receiver = h.Object("Landroid/app/admin/DeviceAdminReceiver;");
    const auto npe = h.Class("java/lang/NullPointerException");
    const auto iae = h.Class("java/lang/IllegalArgumentException");
    const auto uns = h.Class("java/lang/UnsupportedOperationException");
    const auto action = h.String("dev.armr.test.OWNED_NO_STICKY");
    const auto basic = h.Method(ctx, "registerReceiver",
        "(Landroid/content/BroadcastReceiver;Landroid/content/IntentFilter;)Landroid/content/Intent;");
    const auto flagged = h.Method(ctx, "registerReceiver",
        "(Landroid/content/BroadcastReceiver;Landroid/content/IntentFilter;I)Landroid/content/Intent;");
    const auto permission = h.Method(ctx, "registerReceiver",
        "(Landroid/content/BroadcastReceiver;Landroid/content/IntentFilter;Ljava/lang/String;Landroid/os/Handler;)Landroid/content/Intent;");
    const auto full = h.Method(ctx, "registerReceiver",
        "(Landroid/content/BroadcastReceiver;Landroid/content/IntentFilter;Ljava/lang/String;Landroid/os/Handler;I)Landroid/content/Intent;");
    h.Invoke("void", filter, h.Method(fc, "addAction", "(Ljava/lang/String;)V"), {action});
    const auto query = [&](Word method, std::initializer_list<Word> args) {
        return !h.Invoke("object", activity, method, args) &&
               !h.Dispatch("exception_check");
    };
    require(query(basic, {0, filter}), "native sticky query manufactured an Intent");
    require(query(flagged, {0, filter, 0}), "flagged sticky query");
    require(query(permission, {0, filter, 0, 0}), "permission sticky query");
    require(query(full, {0, filter, 0, 0, 4}), "full sticky query");
    const auto raises = [&](Word method, std::initializer_list<Word> args, Word expected) {
        const auto result = h.Invoke("object", activity, method, args);
        const auto pending = h.Dispatch("exception_check");
        const auto thrown = h.Dispatch("exception_occurred");
        h.Dispatch("exception_clear");
        require(!result && pending && thrown && h.Dispatch("is_instance_of", thrown, expected) &&
                    !h.Dispatch("exception_check"), "broadcast query did not raise the expected exception");
        h.Dispatch("delete_local_ref", thrown);
    };
    raises(basic, {0, 0}, npe);
    raises(flagged, {0, filter, 6}, iae);
    raises(basic, {receiver, filter}, uns);
    require(query(basic, {0, filter}), "failed registration changed sticky state");
}
