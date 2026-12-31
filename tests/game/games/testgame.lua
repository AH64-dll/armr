-- Lifecycle of ARMR's own test game: create, resize, draw for
-- ARMR_TEST_FRAMES frames, one scripted tap, finish.

local HERE = debug.getinfo(1, "S").source:gsub("^@", ""):match("^(.*)[/\\]")
package.path = HERE .. "/../../../games/?.lua;" .. package.path
local frame = require("lib.frame")

local W, H = 1280, 720
local FRAMES = armr.env_int("ARMR_TEST_FRAMES", 180)

local saved_lookup
local metadata = "dev/armr/testgame/Metadata"
armr.jni{kind="long", class=metadata, name="length", sig="()J",
    fn=function(ctx)
        saved_lookup = ctx.file_size
        assert(ctx.file_size("/app/assets/missing") == nil)
        assert(ctx.file_size("/app/assets/../assets/hello.txt") == nil)
        return ctx.file_size("/app/assets/hello.txt")
    end}
armr.jni{kind="string", class=metadata, name="describe",
    sig="(Ljava/lang/String;[J)Ljava/lang/String;", fn=function(ctx)
        assert(not pcall(saved_lookup, "/app/assets/hello.txt"))
        local array = ctx.arg(1)
        assert(not ctx.set_longs(array, 1, 2, 3, 4))
        assert(ctx.set_longs(array, ctx.file_size("/app/assets/hello.txt"), 7))
        return "hello"
    end}

function main()
    local class = armr.new_class("dev/armr/testgame/Game")
    local function call(name, ...)
        local result, err = armr.call_export(
            "Java_dev_armr_testgame_Game_" .. name, {class, ...})
        if not result then error(name .. ": " .. tostring(err)) end
        return result
    end

    call("create", armr.new_string("/data"))
    call("checkMetadata", armr.new_object(metadata))
    call("checkFramework", armr.new_object("java/io/File"),
         armr.new_object("android/os/StatFs"), armr.new_object("android/content/Intent"))
    call("checkPreferences", armr.new_object("android/content/Context"))
    call("checkFilePath", armr.new_object("android/content/Context"))
    -- Only the optional mixed fixture declares these native methods. Inspect
    -- actual registry metadata and original ELF addresses, never call DEX.
    local dexclass = "dev/armr/testgame/OwnedActivity"
    local bindings = armr.registered_natives(dexclass)
    if #bindings > 0 then
        assert(#bindings == 2, "unexpected DEX native registrations")
        local observed = {}
        for _, binding in ipairs(bindings) do
            assert(binding.class == dexclass and binding.package == "dev.armr.testgame")
            assert(binding.provenance == "dex-declaration")
            observed[binding.name] = binding
        end
        assert(observed.nativePing and observed.nativePing.sig == "(I)I" and observed.nativePing.is_static == false)
        assert(observed.nativeStaticPing and observed.nativeStaticPing.sig == "(J)J" and observed.nativeStaticPing.is_static == true)
        local ping_target = armr.find_export("armr_owned_native_ping")
        local static_target = armr.find_export("armr_owned_native_static_ping")
        assert(ping_target and static_target, "owned JNI ELF test functions were not exported")
        assert(armr.native_addr(dexclass, "nativePing", "(I)I") == ping_target)
        assert(armr.native_addr(dexclass, "nativeStaticPing", "(J)J") == static_target)
        assert(armr.native_addr(dexclass, "nativePing", "(I)I", "dev.armr.testgame") == ping_target)
        assert(armr.native_addr(dexclass, "nativePing", "(I)I", "dev.armr.testgame", false) == ping_target)
        assert(armr.native_addr(dexclass, "nativePing", "(I)I", "dev.armr.testgame", true) == nil)
        assert(armr.native_addr(dexclass, "nativePing", "(I)I", "wrong.package") == nil)
        assert(armr.native_addr(dexclass, "nativeStaticPing", "(J)J", "dev.armr.testgame") == static_target)
        assert(armr.native_addr(dexclass, "nativeStaticPing", "(J)J", "dev.armr.testgame", true) == static_target)
        assert(armr.native_addr(dexclass, "nativeStaticPing", "(J)J", "dev.armr.testgame", false) == nil)
        assert(armr.native_addr(dexclass, "nativeStaticPing", "(J)J", "wrong.package") == nil)
        assert(not pcall(armr.native_addr, dexclass, "nativeStaticPing", "(J)J", "dev.armr.testgame", "true"))
        assert(not pcall(armr.native_addr, dexclass, "nativeStaticPing", "(J)J", 42))
        assert(not armr.find_native(dexclass, "run", "()V"))
        assert(not armr.find_native(dexclass, "nativePing", "(J)I"))
        print("ARMR_DEX_NATIVE_PROOF package=dev.armr.testgame instance=(I)I static=(J)J original_elf_targets=pass rejected_batch=preserved managed_execution=not_attempted")
    end
    call("checkMotion", armr.new_motion_event(2, 12.25, 36.5, 12345678901))
    call("checkBuilder", armr.new_object("java/lang/StringBuilder"))
    local mixed, err = armr.call_export_entry("armr_test_arguments", {
        1, {f64=2.5}, 3, {f32=4.5}, 5, {f64=6.5}, 7, {f32=8.5},
        9, {f64=10.5}, 11, {f32=12.5}, 13, {f64=14.5}, 15, {f32=16.5},
        {f64=17.5}, 18, {f32=19.5},
    })
    if mixed ~= 42 then error(err or "mixed register and stack call failed") end
    local failures_seen, message_seen = 0, 0
    for _, task in ipairs(armr.take_ui_tasks()) do
        if task.handle == 7101 then error("offline consent must not signal success") end
        if task.handle == 7103 then
            assert(task.class == "android/os/Handler$Callback" and task.name == "handleMessage")
            assert(task.sig == "(Landroid/os/Message;)Z" and task.arg ~= 0)
            call("checkMessageArgument", task.arg, 1)
            local ok, why = armr.invoke_peer(task.handle,task.class,task.name,task.sig,task.arg)
            assert(ok,why)
            call("checkMessageArgument", task.arg, 0)
            message_seen = message_seen + 1
        end
        if task.handle == 7102 then
            assert(task.class == "com/google/android/ump/ConsentInformation$OnConsentInfoUpdateFailureListener")
            assert(task.name == "onConsentInfoUpdateFailure" and task.sig == "(Lcom/google/android/ump/FormError;)V")
            assert(task.arg ~= 0)
            call("checkOfflineFormError", task.arg)
            failures_seen = failures_seen + 1
        end
    end
    assert(failures_seen == 1, "expected exactly one offline consent failure")
    assert(message_seen == 1, "expected exactly one retained Handler Message")
    call("resize", W, H)
    armr.show_window()

    local status = frame.run({
        draw = function() call("draw"); return true end,
        on_events = function(events)
            for _, pointer in ipairs(events.pointers) do
                call("touch", pointer.action,
                     math.floor(pointer.x * W / pointer.w),
                     math.floor(pointer.y * H / pointer.h))
                armr.ack_pointer(pointer)
            end
            for _, key in ipairs(events.keys) do call("key", key.code) end
        end,
        on_tick = function(count)
            if count == 60 then
                call("touch", 0, 320, 180)
                call("touch", 1, 320, 180)
            end
            if count >= FRAMES then armr.request_stop() end
        end,
    })
    if status ~= "stopped" then error("frame loop ended: " .. status) end
    call("draw")
    local failures = call("finish")
    if failures ~= 0 then error(failures .. " checks failed") end
end
