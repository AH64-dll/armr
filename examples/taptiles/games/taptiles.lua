-- Thin ARMR lifecycle adapter. Rules, drawing, board and preferences live in the native Android application.
local here=debug.getinfo(1,"S").source:gsub("^@",""):match("^(.*)[/\\]")
package.path=here.."/../../../games/?.lua;"..package.path
local frame=require("lib.frame")
function main()
    local class=armr.new_class("dev/armr/taptiles/Game")
    local function call(name,...)
        local n,err=armr.call_export("Java_dev_armr_taptiles_Game_"..name,{class,...})
        assert(n,err or name)
        return n
    end
    assert(call("open",armr.new_object("android/content/Context"))==1,"cannot open board")
    armr.show_window()
    local ticks=armr.env_int("ARMR_TAPTILES_FRAMES",0)
    local cell=armr.env_int("ARMR_TAPTILES_MOVE",0)
    local ran,status=pcall(frame.run,{
        draw=function() return call("draw")==1 end,
        on_events=function(ev)
            for _,p in ipairs(ev.pointers) do
                if p.action==0 and p.w>0 and p.h>0 then
                    assert(call("tap",math.floor(p.x*1280/p.w),math.floor(p.y*720/p.h))==1,"save failed")
                end
                armr.ack_pointer(p)
            end
        end,
        on_tick=function(n)
            if n==10 and cell>=1 and cell<=9 then assert(call("move",cell-1)==1,"save failed") end
            if ticks>0 and n>=ticks then armr.request_stop() end
        end,
    })
    -- Closing the desktop window, an explicit stop, or the configured session
    -- time budget are ordinary ways to finish. Always release native resources,
    -- but never turn a draw/save/callback failure into a successful launch.
    local cleaned,cleanup_error=pcall(call,"close")
    if not ran then error(status,0) end
    if status~="stopped" and status~="closed" and status~="timeout" then
        error("frame loop failed: "..tostring(status),0)
    end
    if not cleaned then error(cleanup_error,0) end
    print("taptiles exit="..status)
end
